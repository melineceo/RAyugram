//! Administrative boosts. Voting and transferring a personal slot are separate,
//! public actions handled in channel_settings.
use super::{Loaded, Page, peer_list};
use std::sync::Arc;
mod choices;
mod order;
use crate::telegram::channel_settings;
use anyhow::{Result, ensure};
pub use choices::{Choice, Matches, Search};
use grammers_client::{Client, peer::Peer};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
#[cfg(test)]
pub(crate) use order::tests::{
    catalog as sample_catalog, limits as sample_limits, reference as sample_peer,
};
pub use order::{Audience, Bundle, Catalog, Draw, Order, Premium, Prize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub enum Query {
    Overview,
    More { gifts: bool, offset: String },
    Catalog,
    Choices(Search),
    Launch(Arc<Order>),
}
#[derive(Clone, Debug)]
pub enum Reply {
    Overview(Box<Overview>),
    More(bool, List),
    Catalog(Catalog),
    Choices(Matches),
    Launched,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub purchase: bool,
    pub premium: i32,
    pub countries: usize,
    pub peers: usize,
    pub seconds: i32,
}
impl Limits {
    fn parse(config: &HashMap<String, i32>) -> Self {
        let value = |key: &str, fallback: i32| {
            config
                .get(key)
                .copied()
                .filter(|&i| i >= 0)
                .unwrap_or(fallback)
        };
        Self {
            purchase: value("giveaway_gifts_purchase_available", 0) == 1,
            premium: value("giveaway_boosts_per_premium", 4),
            countries: value("giveaway_countries_max", 10) as usize,
            peers: value("giveaway_add_peers_max", 10) as usize,
            seconds: value("giveaway_period_max", 7 * 86400),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prepaid {
    pub id: i64,
    pub months: i32,
    pub stars: i64,
    pub count: i32,
    pub boosts: i32,
    pub date: i32,
}
impl Prepaid {
    fn parse(input: e::PrepaidGiveaway, limits: Limits) -> Self {
        match input {
            e::PrepaidGiveaway::Giveaway(item) => Self {
                id: item.id,
                date: item.date,
                months: item.months,
                count: item.quantity,
                stars: 0,
                boosts: item.quantity.saturating_mul(limits.premium),
            },
            e::PrepaidGiveaway::PrepaidStarsGiveaway(item) => Self {
                id: item.id,
                date: item.date,
                months: 0,
                count: item.quantity,
                stars: item.stars,
                boosts: item.boosts,
            },
        }
    }
}
#[derive(Clone, Debug)]
pub struct Overview {
    pub level: i32,
    pub current: i32,
    pub next: i32,
    pub mine: bool,
    pub count: i32,
    pub premium: i32,
    pub percentage: f64,
    pub lists: [List; 2],
    pub link: String,
    pub limits: Limits,
    pub prepaid: Vec<Prepaid>,
}
impl Overview {
    fn new(s: t::premium::BoostsStatus, limits: Limits, lists: [List; 2]) -> Self {
        let (premium, total) = s
            .premium_audience
            .map(|e::StatsPercentValue::Value(v)| {
                let count = (v.part as i32).max(0);
                (count, (v.total as i32).max(count))
            })
            .unwrap_or_default();
        let current = s.current_level_boosts.max(0);
        Self {
            level: s.level.max(0),
            count: s.boosts.max(current),
            current,
            next: s.next_level_boosts.unwrap_or_default().max(0),
            mine: s.my_boost_slots.is_some_and(|v| !v.is_empty()),
            premium,
            percentage: if total > 0 {
                100. * f64::from(premium) / f64::from(total)
            } else {
                0.
            },
            lists,
            link: s.boost_url,
            limits,
            prepaid: s
                .prepaid_giveaways
                .into_iter()
                .flatten()
                .map(|p| Prepaid::parse(p, limits))
                .collect(),
        }
    }
}

// The overview keeps the attained level, while the meter celebrates a
// completed level for a contributor standing exactly at the threshold.
pub fn meter(level: i32, count: i32, start: i32, next: i32, mine: bool) -> (i32, i32, i32, i32) {
    let current = start.max(0);
    let count = count.max(current);
    if next <= 0 || (count == current && mine) {
        let n = count.max(1);
        (level.saturating_sub(1).max(0), n, 0, n)
    } else {
        (
            level.max(0),
            count,
            current,
            next.max(count.saturating_add(1)),
        )
    }
}
#[derive(Clone, Debug)]
pub struct Row {
    pub boost: t::Boost,
    pub user: Option<Box<Peer>>,
}
impl Row {
    pub fn months(&self) -> i32 {
        self.boost.expires.saturating_sub(self.boost.date).max(0) / (30 * 86400)
    }
    pub fn multiplier(&self) -> i32 {
        self.boost.multiplier.unwrap_or(1).max(1)
    }
}
#[derive(Clone, Debug, Default)]
pub struct List {
    pub rows: Vec<Row>,
    pub total: usize,
    pub next: Option<String>,
    seen: HashSet<String>,
}
impl List {
    pub fn remaining(&self) -> usize {
        self.rows.iter().fold(self.total, |rest, row| {
            rest.saturating_sub(row.multiplier() as usize)
        })
    }
    pub fn append(&mut self, mut other: List) {
        if let Some(offset) = self.next.take() {
            self.seen.insert(offset);
        }
        let mut known: HashSet<_> = self.rows.iter().map(|r| r.boost.id.clone()).collect();
        other.rows.retain(|row| known.insert(row.boost.id.clone()));
        self.rows.extend(other.rows);
        self.total = other.total;
        self.next = other
            .next
            .filter(|n| !n.is_empty() && !self.seen.contains(n) && self.remaining() > 0);
    }
}

async fn list(
    client: &Client,
    peer: PeerRef,
    gifts: bool,
    offset: String,
) -> Result<(List, Vec<Peer>)> {
    let limit = if offset.is_empty() { 10 } else { 40 };
    let e::premium::BoostsList::List(data) = client
        .invoke(&f::premium::GetBoostsList {
            gifts,
            peer: peer.into(),
            offset,
            limit,
        })
        .await?;
    let peers = peer_list(client, data.users, vec![]);
    let people: HashMap<_, _> = peers
        .iter()
        .map(|p| (p.id().bare_id_unchecked(), p))
        .collect();
    let rows = data
        .boosts
        .into_iter()
        .map(|e::Boost::Boost(boost)| {
            let user = boost
                .user_id
                .and_then(|id| people.get(&id).copied())
                .map(|p| Box::new(p.clone()));
            Row { boost, user }
        })
        .collect();
    let mut out = List::default();
    out.append(List {
        rows,
        total: data.count.max(0) as usize,
        next: data.next_offset,
        ..Default::default()
    });
    Ok((out, peers))
}

pub(super) async fn load(client: &Client, peer: PeerRef, query: Query) -> Result<Loaded> {
    ensure!(
        peer.id.kind() == PeerKind::Channel,
        "Голоса доступны только в каналах и супергруппах"
    );
    let (reply, peers) = match query {
        Query::Overview => {
            let status = f::premium::GetBoostsStatus { peer: peer.into() };
            let (status, config) = tokio::join!(
                client.invoke(&status),
                channel_settings::config_numbers(client)
            );
            let e::premium::BoostsStatus::Status(status) = status?;
            let (boosts, mut peers) = list(client, peer, false, String::new()).await?;
            let (gifts, other) = list(client, peer, true, String::new()).await?;
            peers.extend(other);
            let data = Overview::new(status, Limits::parse(&config), [boosts, gifts]);
            (Reply::Overview(Box::new(data)), peers)
        }
        Query::Catalog => (
            Reply::Catalog(Catalog::fetch(client, peer).await?),
            Vec::new(),
        ),
        Query::Choices(search) => choices::load(client, peer, search).await?,
        Query::Launch(order) => {
            order.launch(client, peer).await?;
            (Reply::Launched, Vec::new())
        }
        Query::More { gifts, offset } => {
            ensure!(!offset.is_empty(), "Список уже загружен");
            let (rows, peers) = list(client, peer, gifts, offset).await?;
            (Reply::More(gifts, rows), peers)
        }
    };
    Ok(Loaded {
        page: Page::Boosts(reply),
        peers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(pairs: &[(&str, i32)], next: &str) -> List {
        List {
            rows: pairs
                .iter()
                .map(|&(id, n)| Row {
                    user: None,
                    boost: t::Boost {
                        id: id.to_owned(),
                        multiplier: Some(n),
                        gift: true,
                        giveaway: true,
                        unclaimed: false,
                        date: 1,
                        expires: 365 * 86400 + 1,
                        user_id: None,
                        giveaway_msg_id: Some(7),
                        used_gift_slug: None,
                        stars: None,
                    },
                })
                .collect(),
            total: 12,
            next: Some(next.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn pagination_counts_multipliers_and_terminates_overlaps_and_cursor_loops() {
        let mut list = List::default();
        list.append(page(&[("a", 4), ("a", 4), ("b", 2)], "a"));
        assert_eq!(list.remaining(), 6);
        assert_eq!(list.rows.len(), 2);
        assert_eq!(list.rows[0].months(), 12);
        list.append(page(&[("b", 2), ("c", 2)], "b"));
        assert_eq!(list.remaining(), 4);
        assert_eq!(list.next.as_deref(), Some("b"));
        let mut cycle = list.clone();
        cycle.append(page(&[("c", 2)], "a"));
        assert_eq!(cycle.remaining(), 4);
        assert_eq!(cycle.next, None);
        list.append(page(&[("d", 3), ("e", 1)], "c"));
        assert_eq!(list.rows.len(), 5);
        assert_eq!(list.remaining(), 0);
        assert_eq!(list.next, None);
    }

    #[test]
    fn meter_distinguishes_personal_level_completion_and_admin_totals() {
        assert_eq!(meter(12, 12, 12, 13, true), (11, 12, 0, 12));
        assert_eq!(meter(12, 12, 12, 13, false), (12, 12, 12, 13));
        assert_eq!(meter(6, 22, 18, 26, true), (6, 22, 18, 26));
        assert_eq!(meter(50, 98, 96, 0, false), (49, 98, 0, 98));
        assert_eq!(meter(0, 0, 0, 1, false), (0, 0, 0, 1));
        let fallback = Limits::parse(&HashMap::default());
        assert!(!fallback.purchase);
        assert_eq!(fallback.premium, 4);
        assert_eq!(fallback.seconds, 604800);
        let custom = Limits::parse(&HashMap::from([
            ("giveaway_gifts_purchase_available".to_owned(), 1),
            ("giveaway_countries_max".to_owned(), 1),
            ("giveaway_add_peers_max".to_owned(), 0),
            ("giveaway_boosts_per_premium".to_owned(), 2),
            ("giveaway_period_max".to_owned(), 86400),
        ]));
        assert_eq!(
            custom,
            Limits {
                purchase: true,
                premium: 2,
                countries: 1,
                peers: 0,
                seconds: 86400
            }
        );
    }
}
