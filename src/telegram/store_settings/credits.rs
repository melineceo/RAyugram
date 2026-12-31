use std::collections::HashMap;

use grammers_client::peer::{Peer, User};
use grammers_session::{Session, storages::SqliteSession, types::PeerInfo};
use tl::{enums, functions, types};

use super::*;

pub(in crate::telegram) async fn cache_names(
    client: &Client,
    session: &SqliteSession,
    users: Vec<enums::User>,
    chats: Vec<enums::Chat>,
) -> HashMap<i64, String> {
    let peers = users
        .into_iter()
        .map(|raw| Peer::User(User::from_raw(client, raw)))
        .chain(chats.into_iter().map(|raw| Peer::from_raw(client, raw)));
    let mut names = HashMap::new();
    for peer in peers {
        let Some(id) = peer.id().bot_api_dialog_id() else {
            continue;
        };
        let name = match &peer {
            Peer::User(user) => user.full_name(),
            _ => peer.name().unwrap_or_default().to_owned(),
        };
        if !name.is_empty() {
            names.insert(id, name);
        }
        let _ = session.cache_peer(PeerInfo::from(&peer)).await;
    }
    names
}

pub(super) async fn history(
    client: &Client,
    session: &SqliteSession,
    offset: String,
    filter: Flow,
) -> Result<Reply> {
    let request = functions::payments::GetStarsTransactions {
        inbound: filter == Flow::In,
        outbound: filter == Flow::Out,
        ascending: false,
        ton: false,
        subscription_id: None,
        peer: enums::InputPeer::PeerSelf,
        offset: offset.clone(),
        limit: 30,
    };
    let (history, _) = tokio::join!(
        client.invoke(&request),
        super::bot_payments::load_labels(client)
    );
    let enums::payments::StarsStatus::Status(response) = history?;
    // CreateMessageLink in boxes/gift_premium_box.cpp only links broadcasts.
    let broadcasts: HashMap<_, _> = response
        .chats
        .iter()
        .filter_map(|raw| {
            let enums::Chat::Channel(channel) = raw else {
                return None;
            };
            if !channel.broadcast {
                return None;
            }
            let peer = crate::telegram::peer_id(
                &types::PeerChannel {
                    channel_id: channel.id,
                }
                .into(),
            );
            let path = channel
                .username
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("c/{}", channel.id));
            Some((peer, path))
        })
        .collect();
    let names = cache_names(client, session, response.users, response.chats).await;
    let rows = response
        .history
        .unwrap_or_default()
        .into_iter()
        .map(|enums::StarsTransaction::Transaction(item)| transaction(item, &names, &broadcasts))
        .collect();
    Ok(Reply::History(History {
        balance: stars_number(&response.balance, false),
        rows,
        next: next_offset(response.next_offset, &offset),
    }))
}

pub(in crate::telegram) fn transaction(
    item: types::StarsTransaction,
    names: &HashMap<i64, String>,
    broadcasts: &HashMap<i64, String>,
) -> Transaction {
    use enums::StarsTransactionPeer as P;
    let (peer, name) = match &item.peer {
        P::Peer(peer) => {
            let id = crate::telegram::peer_id(&peer.peer);
            (
                Some(id),
                names
                    .get(&id)
                    .map(String::as_str)
                    .unwrap_or("Перевод звёзд"),
            )
        }
        P::AppStore => (None, "App Store"),
        P::PlayMarket => (None, "Google Play"),
        P::PremiumBot => (None, "Premium Bot"),
        P::Fragment => (None, "Fragment"),
        P::Ads => (None, "Telegram Ads"),
        _ => (None, "Операция со звёздами"),
    };
    let amount = stars_number(&item.amount, true);
    let outgoing = amount.starts_with('−');
    let title = if item.paid_messages.is_some()
        || item.subscription_period.is_some()
        || item.stargift_resale
        || item.offer
    {
        name.to_owned()
    } else if item.posts_search {
        "Поиск публикаций".to_owned()
    } else {
        item.title
            .as_deref()
            .filter(|text| !text.is_empty())
            .unwrap_or(name)
            .to_owned()
    };
    let description = if let Some(count) = item.paid_messages {
        let noun = if count.rem_euclid(10) == 1 && count.rem_euclid(100) != 11 {
            "сообщения"
        } else {
            "сообщений"
        };
        format!("Оплата {count} {noun}")
    } else if item.refund {
        "Возврат".into()
    } else if item.pending {
        "Ожидает подтверждения".into()
    } else if item.failed {
        "Не выполнено".into()
    } else if item.subscription_period.is_some() {
        item.title
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Подписка".into())
    } else if item.stargift_upgrade {
        "Улучшение подарка".into()
    } else if item.gift || item.stargift.is_some() {
        if outgoing {
            "Подарок от Вас"
        } else {
            "Подарок для Вас"
        }
        .into()
    } else if item.reaction {
        "Платная реакция".into()
    } else if matches!(item.peer, P::PremiumBot) {
        "Через Premium Bot".into()
    } else if matches!(item.peer, P::Fragment) {
        "Через Fragment".into()
    } else if peer.is_some() && outgoing && !item.posts_search {
        "Покупка в приложении".into()
    } else {
        String::new()
    };
    let gift = match item.stargift {
        Some(enums::StarGift::Gift(gift)) => Some((gift.id, gift.sticker.into())),
        Some(enums::StarGift::Unique(gift)) => gift.attributes.into_iter().find_map(|attribute| {
            if let enums::StarGiftAttribute::Model(model) = attribute {
                Some((gift.id, model.document.into()))
            } else {
                None
            }
        }),
        None => None,
    };
    let post = peer
        .and_then(|id| broadcasts.get(&id))
        .zip(item.msg_id.filter(|id| *id > 0))
        .map(|(path, msg)| (msg, format!("t.me/{path}/{msg}"), item.reaction));
    let cover = item
        .extended_media
        .unwrap_or_default()
        .into_iter()
        .find_map(|raw| {
            use crate::telegram::media::ThumbnailLadder;
            use grammers_client::media::Media;
            let ladder = match Media::from_raw(raw)? {
                Media::Photo(p) if !p.raw.spoiler && p.raw.ttl_seconds.is_none() => {
                    ThumbnailLadder::from_photo(&p, 120)
                }
                Media::Document(d) if !d.raw.spoiler && d.raw.ttl_seconds.is_none() => {
                    ThumbnailLadder::from_document(&d, 120)
                }
                _ => return None,
            };
            ladder
                .preferred_image()
                .or_else(|| ladder.inline.first())
                .cloned()
                .map(|thumb| ReceiptCover::Thumbnail(thumb.into()))
        })
        .or_else(|| item.photo.map(|p| ReceiptCover::Web(p.into())));
    Transaction {
        partner: name.to_owned(),
        post,
        cover,
        id: item.id,
        peer,
        title,
        amount,
        outgoing,
        date: item.date,
        description,
        detail: item.description.unwrap_or_default(),
        url: item.transaction_url.as_deref().and_then(checkout_url),
        gift,
    }
}

fn next_offset(offset: Option<String>, previous: &str) -> Option<String> {
    offset.filter(|next| !next.is_empty() && next != previous)
}

#[derive(Clone, Debug)]
pub struct Revenue {
    pub graph: Option<RevenueGraph>,
    pub current: String,
    pub available: String,
    pub total: String,
    pub usd_rate: f64,
    pub withdrawal_enabled: bool,
    pub next_withdrawal_at: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct RevenueGraph {
    pub dates: Vec<i64>,
    pub series: Vec<RevenueSeries>,
}

#[derive(Clone, Debug)]
pub struct RevenueSeries {
    pub label: String,
    pub color: Option<String>,
    pub values: Vec<f64>,
}

fn decode_graph(raw: &str) -> Option<RevenueGraph> {
    use serde_json::Value;
    let graph: Value = serde_json::from_str(raw).ok()?;
    let columns = graph["columns"].as_array()?;
    let mut dates = Vec::new();
    let mut series = Vec::new();
    for column in columns.iter().filter_map(Value::as_array) {
        let Some(key) = column.first().and_then(Value::as_str) else {
            continue;
        };
        if graph["types"][key] == "x" || key == "x" {
            dates = column[1..]
                .iter()
                .map(|value| value.as_i64().unwrap_or_default())
                .collect();
        } else {
            series.push(RevenueSeries {
                label: graph["names"][key].as_str().unwrap_or(key).into(),
                color: graph["colors"][key].as_str().map(str::to_owned),
                values: column[1..]
                    .iter()
                    .map(|value| value.as_f64().unwrap_or_default())
                    .collect(),
            });
        }
    }
    series.retain(|item| item.values.len() == dates.len());
    (!dates.is_empty() && !series.is_empty()).then_some(RevenueGraph { dates, series })
}

pub(super) async fn revenue(client: &Client, dark: bool) -> Result<Reply> {
    peer_revenue(client, enums::InputPeer::PeerSelf, dark)
        .await
        .map(Reply::StarsRevenue)
}

async fn revenue_stats(
    client: &Client,
    peer: enums::InputPeer,
    dark: bool,
) -> Result<types::payments::StarsRevenueStats> {
    let enums::payments::StarsRevenueStats::Stats(data) = client
        .invoke(&functions::payments::GetStarsRevenueStats {
            dark,
            ton: false,
            peer,
        })
        .await?;
    Ok(data)
}

pub(crate) async fn peer_revenue_balance(
    client: &Client,
    peer: enums::InputPeer,
    dark: bool,
) -> Result<String> {
    let data = revenue_stats(client, peer, dark).await?;
    let enums::StarsRevenueStatus::Status(status) = data.status;
    Ok(stars_number(&status.current_balance, false))
}

pub(crate) async fn peer_revenue(
    client: &Client,
    peer: enums::InputPeer,
    dark: bool,
) -> Result<Revenue> {
    let data = revenue_stats(client, peer, dark).await?;
    let graph = match data.revenue_graph {
        enums::StatsGraph::Async(graph) => {
            client
                .invoke(&functions::stats::LoadAsyncGraph {
                    token: graph.token,
                    x: None,
                })
                .await?
        }
        graph => graph,
    };
    let graph = if let enums::StatsGraph::Graph(graph) = graph {
        let enums::DataJson::Json(json) = graph.json;
        decode_graph(&json.data)
    } else {
        None
    };
    let enums::StarsRevenueStatus::Status(status) = data.status;
    Ok(Revenue {
        graph,
        current: stars_number(&status.current_balance, false),
        available: stars_number(&status.available_balance, false),
        total: stars_number(&status.overall_revenue, false),
        withdrawal_enabled: status.withdrawal_enabled,
        next_withdrawal_at: status.next_withdrawal_at,
        usd_rate: data.usd_rate,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgramSort {
    #[default]
    Profit,
    Revenue,
    Date,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub peer: Recipient,
    pub commission: i32,
    pub duration: Option<i32>,
    pub daily_revenue: Option<String>,
}

#[derive(Clone, Debug)]
pub struct JoinedProgram {
    pub program: Program,
    pub link: String,
    pub participants: i64,
    pub revenue: i64,
}

#[derive(Clone, Debug)]
pub struct Programs {
    pub rows: Vec<Program>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct JoinedPrograms {
    pub rows: Vec<JoinedProgram>,
    pub next: Option<(i32, String)>,
}

async fn program_users(
    client: &Client,
    session: &SqliteSession,
    users: Vec<enums::User>,
) -> HashMap<i64, Recipient> {
    let mut result = HashMap::new();
    for raw in users {
        let user = User::from_raw(client, raw);
        let Some(id) = user.id().bot_api_dialog_id() else {
            continue;
        };
        let Ok(Some(reference)) = user.to_ref().await else {
            continue;
        };
        let title = user.full_name();
        let username = user.username().map(str::to_owned);
        let flags = match &user.raw {
            enums::User::User(raw) => crate::telegram::PeerFlags::from(raw),
            _ => Default::default(),
        };
        let _ = session.cache_peer(PeerInfo::from(&Peer::User(user))).await;
        result.insert(
            id,
            Recipient {
                flags,
                id,
                reference,
                title,
                username,
                online: false,
            },
        );
    }
    result
}

pub(in crate::telegram) async fn programs(
    client: &Client,
    session: &SqliteSession,
    peer: Option<PeerRef>,
    sort: ProgramSort,
    offset: String,
) -> Result<Reply> {
    let enums::payments::SuggestedStarRefBots::Bots(data) = client
        .invoke(&functions::payments::GetSuggestedStarRefBots {
            order_by_revenue: sort == ProgramSort::Revenue,
            order_by_date: sort == ProgramSort::Date,
            peer: peer.map(Into::into).unwrap_or(enums::InputPeer::PeerSelf),
            offset: offset.clone(),
            limit: 24,
        })
        .await?;
    let users = program_users(client, session, data.users).await;
    let rows = data
        .suggested_bots
        .into_iter()
        .filter_map(|enums::StarRefProgram::Program(item)| {
            Some(Program {
                peer: users.get(&item.bot_id)?.clone(),
                commission: item.commission_permille,
                duration: item.duration_months,
                daily_revenue: item.daily_revenue_per_user.as_ref()
                    .and_then(crate::telegram::peer_info::bot::rounded_average),
            })
        })
        .collect();
    Ok(Reply::StarsPrograms(Programs {
        rows,
        next: next_offset(data.next_offset, &offset),
    }))
}

pub(super) async fn joined(
    client: &Client,
    session: &SqliteSession,
    peer: Option<PeerRef>,
    offset: Option<(i32, String)>,
) -> Result<Reply> {
    let enums::payments::ConnectedStarRefBots::Bots(data) = client
        .invoke(&functions::payments::GetConnectedStarRefBots {
            peer: peer.map(Into::into).unwrap_or(enums::InputPeer::PeerSelf),
            offset_date: offset.as_ref().map(|(date, _)| *date),
            offset_link: offset.as_ref().map(|(_, link)| link.clone()),
            limit: 24,
        })
        .await?;
    let next = data
        .connected_bots
        .last()
        .and_then(|enums::ConnectedBotStarRef::Ref(item)| {
            let cursor = (item.date, item.url.clone());
            (data.connected_bots.len() >= 24 && offset.as_ref() != Some(&cursor)).then_some(cursor)
        });
    Ok(Reply::StarsJoined(JoinedPrograms {
        rows: connected_rows(client, session, data).await,
        next,
    }))
}

async fn connected_rows(
    client: &Client,
    session: &SqliteSession,
    data: types::payments::ConnectedStarRefBots,
) -> Vec<JoinedProgram> {
    let users = program_users(client, session, data.users).await;
    data.connected_bots
        .into_iter()
        .filter_map(|enums::ConnectedBotStarRef::Ref(item)| {
            if item.revoked {
                return None;
            }
            Some(JoinedProgram {
                program: Program {
                    peer: users.get(&item.bot_id)?.clone(),
                    commission: item.commission_permille,
                    duration: item.duration_months,
                    daily_revenue: None,
                },
                link: checkout_url(&item.url)?,
                participants: item.participants,
                revenue: item.revenue,
            })
        })
        .collect()
}

pub(super) async fn connect(
    client: &Client,
    session: &SqliteSession,
    peer: Option<PeerRef>,
    bot: PeerRef,
) -> Result<Reply> {
    let enums::payments::ConnectedStarRefBots::Bots(data) = client
        .invoke(&functions::payments::ConnectStarRefBot {
            peer: peer.map(Into::into).unwrap_or(enums::InputPeer::PeerSelf),
            bot: bot.into(),
        })
        .await?;
    let row = connected_rows(client, session, data)
        .await
        .into_iter()
        .find(|row| {
            grammers_session::types::PeerId::from_bot_api_dialog_id(row.program.peer.id)
                == Some(bot.id)
        })
        .context("Telegram не вернул партнёрскую ссылку")?;
    Ok(Reply::StarsProgramJoined(row))
}

pub(super) async fn gift_options(client: &Client, recipient: PeerRef) -> Result<Reply> {
    let items = client
        .invoke(&functions::payments::GetStarsGiftOptions {
            user_id: Some(recipient.into()),
        })
        .await?;
    Ok(Reply::StarsGiftOptions(
        items
            .into_iter()
            .filter_map(|enums::StarsGiftOption::Option(item)| {
                (item.stars > 0 && item.amount > 0).then_some(Quote {
                    stars: item.stars,
                    amount: item.amount,
                    currency: item.currency,
                    extended: item.extended,
                })
            })
            .collect(),
    ))
}
