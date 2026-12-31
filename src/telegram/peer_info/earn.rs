//! Info::ChannelEarn and Info::BotEarn. No floating point arithmetic is
//! used for amounts sent to Telegram. The USD exchange rate is display-only.
use super::{Client, PeerKind, PeerRef, e, f};
use crate::telegram::{SqliteSession, channel_tools::statistics::Chart, store_settings::Flow};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

mod history;
mod withdraw;
pub use history::{Ledger, Record};
pub use withdraw::{Payout, Unavailable, Withdrawal};

pub const SCALE: i128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Stars,
    Ton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Stars(Flow),
    Ton,
}

impl Tab {
    pub fn unit(self) -> Unit {
        match self {
            Self::Stars(_) => Unit::Stars,
            Self::Ton => Unit::Ton,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub unit: Unit,
    pub current: i128,
    pub available: i128,
    pub overall: i128,
    pub enabled: bool,
    pub next: Option<i32>,
}

pub fn amount(a: &e::StarsAmount) -> (Unit, i128) {
    match a {
        e::StarsAmount::Amount(v) => (
            Unit::Stars,
            i128::from(v.amount) * SCALE + i128::from(v.nanos),
        ),
        e::StarsAmount::StarsTonAmount(v) => (Unit::Ton, i128::from(v.amount)),
    }
}

impl Status {
    pub fn read(raw: &e::StarsRevenueStatus) -> Result<Self> {
        let e::StarsRevenueStatus::Status(s) = raw;
        let (unit, current) = amount(&s.current_balance);
        let (a, available) = amount(&s.available_balance);
        let (b, overall) = amount(&s.overall_revenue);
        ensure!(a == unit && b == unit, "Несовместимые единицы баланса");
        Ok(Self {
            unit,
            current,
            available,
            overall,
            enabled: s.withdrawal_enabled,
            next: s.next_withdrawal_at.filter(|v| *v > 0),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Book {
    pub status: Status,
    pub rate: f64,
    pub hours: Option<Arc<Chart>>,
    pub graph: Option<Arc<Chart>>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Access {
    stars: bool,
    ton: bool,
    owner: bool,
    broadcast: bool,
    bot: bool,
    restricted: bool,
    level: i32,
}

#[derive(Clone)]
pub struct Report {
    pub peer: PeerRef,
    pub stars: Option<Book>,
    pub ton: Option<Book>,
    pub owner: bool,
    pub bot: bool,
    pub ad_setting: Option<AdSetting>,
    pub ads_url: Option<String>,
    pub limits: Limits,
    pub programs: bool,
    pub ledgers: Vec<Ledger>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct AdSetting {
    pub restricted: bool,
    pub level: i32,
    pub required: i32,
}

pub enum Query {
    Overview { dark: bool, bot_stars: bool },
    More { tab: Tab, offset: String },
    Refresh { tab: Tab, ads: bool },
    RestrictAds(bool),
    Withdraw(Withdrawal),
}

#[derive(Clone)]
pub enum Reply {
    Overview(Box<Report>),
    More(Ledger),
    Refreshed(Ledger, Option<String>),
    Restricted(AdSetting),
    Password(Option<String>),
    Unavailable(withdraw::Unavailable),
    Redirect(String),
}

// A profile page can be formatted for diagnostics. Never expose signed ads or
// withdrawal links, payment details, password hints or peer credentials there.
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Overview(_) => "EarnOverview",
            Self::More(_) => "EarnHistory",
            Self::Refreshed(..) => "EarnRefreshed",
            Self::Restricted(_) => "EarnAds",
            Self::Password(_) => "EarnPassword",
            Self::Unavailable(_) => "EarnUnavailable",
            Self::Redirect(_) => "EarnRedirect",
        })
    }
}

pub async fn run(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    query: Query,
) -> Result<Reply> {
    match query {
        Query::Overview { dark, bot_stars } => load(client, session, peer, dark, bot_stars)
            .await
            .map(Box::new)
            .map(Reply::Overview),
        Query::More { tab, offset } => history::fetch(client, session, peer, tab, offset)
            .await
            .map(Reply::More),
        Query::Refresh { tab, ads } => {
            let ledger = history::fetch(client, session, peer, tab, String::new()).await?;
            let url = if ads && tab.unit() == Unit::Stars {
                ads_url(client, peer).await
            } else {
                None
            };
            Ok(Reply::Refreshed(ledger, url))
        }
        Query::RestrictAds(value) => restrict(client, peer, value).await.map(Reply::Restricted),
        Query::Withdraw(request) => withdraw::run(client, peer, request).await,
    }
}

type Config = std::collections::HashMap<String, i32>;

#[derive(Clone, Debug, Copy)]
pub struct Limits {
    pub minimum: i64,
    pub maximum: i64,
    pub ton: bool,
}

impl Limits {
    fn read(config: &Config) -> Self {
        let read =
            |key: &str, default: i32| i64::from(config.get(key).copied().unwrap_or(default).max(1));
        Self {
            minimum: read("stars_revenue_withdrawal_min", 1000),
            maximum: read("stars_revenue_withdrawal_max", 100),
            ton: config.get("channel_revenue_withdrawal_enabled") == Some(&1),
        }
    }
}

impl Access {
    fn programs(self, config: &Config) -> bool {
        self.owner
            && (self.bot || self.broadcast)
            && config.get("starref_connect_allowed") == Some(&1)
    }

    fn ad_setting(self, config: &Config) -> Option<AdSetting> {
        (self.broadcast && self.owner).then(|| AdSetting {
            restricted: self.restricted,
            level: self.level,
            required: config
                .get("channel_restrict_sponsored_level_min")
                .copied()
                .unwrap_or(20)
                .max(0),
        })
    }

    fn permits(self, unit: Unit) -> bool {
        match unit {
            Unit::Ton => self.ton,
            Unit::Stars => self.stars,
        }
    }
}

// Read both the ownership flag and the revenue flags for this exact peer.
// Menus can remain open while an administrator's permissions change.
async fn access(client: &Client, peer: PeerRef) -> Result<Access> {
    let id = peer.id.bare_id_unchecked();
    match peer.id.kind() {
        PeerKind::User => {
            let e::users::UserFull::Full(data) = client
                .invoke(&f::users::GetFullUser { id: peer.into() })
                .await?;
            let e::UserFull::Full(full) = data.full_user;
            ensure!(
                full.id == id
                    && data.users.iter().any(|user| matches!(user,
                e::User::User(u) if u.id == id && u.bot && u.bot_can_edit)),
                "Нет прав на управление ботом"
            );
            Ok(Access {
                bot: true,
                owner: true,
                stars: full.can_view_revenue,
                ton: full.can_view_revenue,
                ..Default::default()
            })
        }
        PeerKind::Channel => {
            let e::messages::ChatFull::Full(data) = client
                .invoke(&f::channels::GetFullChannel {
                    channel: peer.into(),
                })
                .await?;
            let e::ChatFull::ChannelFull(full) = data.full_chat else {
                anyhow::bail!("Канал недоступен")
            };
            let channel = data
                .chats
                .iter()
                .find_map(|c| match c {
                    e::Chat::Channel(c) if c.id == id && full.id == id => Some(c),
                    _ => None,
                })
                .context("Канал недоступен")?;
            Ok(Access {
                stars: full.can_view_stars_revenue,
                ton: full.can_view_revenue,
                owner: channel.creator,
                bot: false,
                broadcast: channel.broadcast,
                restricted: full.restricted_sponsored,
                level: channel.level.unwrap_or_default(),
            })
        }
        _ => anyhow::bail!("Статистика недоступна"),
    }
}

async fn graph(client: &Client, graph: e::StatsGraph) -> Result<Option<Arc<Chart>>> {
    let raw = match graph {
        e::StatsGraph::Async(g) => {
            client
                .invoke(&f::stats::LoadAsyncGraph {
                    token: g.token,
                    x: None,
                })
                .await?
        }
        raw => raw,
    };
    match raw {
        e::StatsGraph::Graph(data) => {
            let e::DataJson::Json(json) = data.json;
            if matches!(json.data.trim(), "{}" | "null" | "") {
                return Ok(None);
            }
            Ok(Chart::parse(&json.data, data.zoom_token).map(Arc::new))
        }
        e::StatsGraph::Error(e) => anyhow::bail!("{}", e.error),
        _ => anyhow::bail!("Не удалось загрузить график"),
    }
}

async fn raw_stats(
    client: &Client,
    peer: PeerRef,
    unit: Unit,
    dark: bool,
) -> Result<grammers_tl_types::types::payments::StarsRevenueStats> {
    let e::payments::StarsRevenueStats::Stats(raw) = client
        .invoke(&f::payments::GetStarsRevenueStats {
            dark,
            ton: unit == Unit::Ton,
            peer: peer.into(),
        })
        .await?;
    Ok(raw)
}

async fn status(client: &Client, peer: PeerRef, unit: Unit, dark: bool) -> Result<Status> {
    let status = Status::read(&raw_stats(client, peer, unit, dark).await?.status)?;
    ensure!(status.unit == unit, "Некорректная валюта баланса");
    Ok(status)
}

pub(super) async fn ton_balance(client: &Client, peer: PeerRef, dark: bool) -> Result<i128> {
    Ok(status(client, peer, Unit::Ton, dark).await?.current)
}

async fn book(
    client: &Client,
    peer: PeerRef,
    unit: Unit,
    dark: bool,
    issues: &mut Vec<String>,
) -> Result<Book> {
    let raw = raw_stats(client, peer, unit, dark).await?;
    let status = Status::read(&raw.status)?;
    ensure!(status.unit == unit, "Некорректная валюта баланса");
    let mut chart = |result: Result<Option<Arc<Chart>>>| {
        result.unwrap_or_else(|error| {
            issues.push(error.to_string());
            None
        })
    };
    let hours = match raw.top_hours_graph {
        Some(g) if unit == Unit::Ton => chart(graph(client, g).await),
        _ => None,
    };
    let graph = chart(graph(client, raw.revenue_graph).await);
    Ok(Book {
        status,
        rate: raw.usd_rate,
        hours,
        graph,
    })
}

async fn ads_url(client: &Client, peer: PeerRef) -> Option<String> {
    let e::payments::StarsRevenueAdsAccountUrl::Url(result) = client
        .invoke(&f::payments::GetStarsRevenueAdsAccountUrl { peer: peer.into() })
        .await
        .ok()?;
    crate::telegram::store_settings::checkout_url(&result.url)
}

async fn config(client: &Client) -> Config {
    crate::telegram::channel_settings::config_numbers(client).await
}

async fn load(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    dark: bool,
    bot_stars: bool,
) -> Result<Report> {
    let (rights, config, ()) = tokio::join!(
        access(client, peer),
        config(client),
        crate::telegram::settings_security::labels::load_earn(client)
    );
    let rights = rights?;
    ensure!(rights.stars || rights.ton, "Нет доступа к статистике");
    let mut report = Report {
        peer,
        stars: None,
        ton: None,
        bot: rights.bot,
        owner: rights.owner,
        ad_setting: rights.ad_setting(&config),
        programs: rights.programs(&config),
        ads_url: None,
        limits: Limits::read(&config),
        ledgers: Vec::new(),
        issues: Vec::new(),
    };
    for unit in [Unit::Ton, Unit::Stars] {
        if !rights.permits(unit) || (rights.bot && bot_stars != (unit == Unit::Stars)) {
            continue;
        }
        match book(client, peer, unit, dark, &mut report.issues).await {
            Ok(book) => match unit {
                Unit::Stars => report.stars = Some(book),
                Unit::Ton => report.ton = Some(book),
            },
            Err(err) => {
                report.issues.push(err.to_string());
                continue;
            }
        }
        if !rights.owner {
            continue;
        }
        if unit == Unit::Stars
            && report
                .stars
                .as_ref()
                .is_some_and(|b| b.status.available > 0)
        {
            report.ads_url = ads_url(client, peer).await;
        }
        let tabs: &[Tab] = match unit {
            Unit::Ton => &[Tab::Ton],
            Unit::Stars if rights.bot => &[
                Tab::Stars(Flow::All),
                Tab::Stars(Flow::In),
                Tab::Stars(Flow::Out),
            ],
            Unit::Stars => &[Tab::Stars(Flow::All)],
        };
        for &tab in tabs {
            match history::fetch(client, session, peer, tab, String::new()).await {
                Ok(ledger) if !ledger.rows.is_empty() || ledger.next.is_some() => {
                    report.ledgers.push(ledger)
                }
                Ok(_) => {}
                Err(err) => report.issues.push(err.to_string()),
            }
        }
    }
    ensure!(
        report.stars.is_some() || report.ton.is_some(),
        "{}",
        report
            .issues
            .first()
            .map_or("Статистика недоступна", String::as_str)
    );
    Ok(report)
}

async fn restrict(client: &Client, peer: PeerRef, value: bool) -> Result<AdSetting> {
    let (rights, config) = tokio::join!(access(client, peer), config(client));
    ensure!(
        !config.is_empty(),
        "Не удалось загрузить ограничения канала"
    );
    let mut ad = rights?
        .ad_setting(&config)
        .context("Нет прав на управление рекламой")?;
    ensure!(
        ad.level >= ad.required,
        "Необходимо повысить уровень канала"
    );
    if ad.restricted != value {
        client
            .invoke(&f::channels::RestrictSponsoredMessages {
                channel: peer.into(),
                restricted: value,
            })
            .await?;
        ad.restricted = value;
    }
    Ok(ad)
}

#[cfg(test)]
mod tests;
