//! MediaGiveawayStart/Results, HistoryItem::prepareGiveawayLaunch and
//! Stickers::GiftBoxPack. Only public message data goes into local history.
//! Eligibility and redeemable codes always come from a fresh, explicit click.
mod prize;
use super::{
    channel_tools::{self, Loaded, Page},
    settings_security::labels::{counted, tr},
    stickers,
};
use anyhow::{Context, Result};
use grammers_client::Client;
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
pub(crate) use prize::{Prize, Reward, duration};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Notice {
    Pin,
    Launch(Option<i64>),
    Results,
    Prize(Prize),
}

impl Notice {
    pub(super) fn from_action(action: &e::MessageAction) -> Option<Self> {
        match action {
            e::MessageAction::PinMessage => Some(Self::Pin),
            e::MessageAction::GiveawayLaunch(a) => Some(Self::Launch(a.stars)),
            e::MessageAction::GiveawayResults(_) => Some(Self::Results),
            _ => Prize::from_action(action).map(Self::Prize),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub launch: i32,
    pub unclaimed: i32,
    pub refunded: bool,
    pub winners: Vec<i64>,
    pub additional_peers: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Giveaway {
    pub only_new: bool,
    pub channels: Vec<i64>,
    pub countries: Vec<String>,
    pub extra: String,
    pub quantity: i32,
    pub months: i32,
    pub stars: i64,
    pub until: i32,
    pub results: Option<Results>,
}

pub(crate) fn channel_id(id: i64) -> Option<i64> {
    PeerId::channel(id)?.bot_api_dialog_id()
}

pub(crate) fn number(id: &str, n: i64, one: &str, few: &str, many: &str) -> String {
    counted(id, n.max(0) as usize, [one, few, many])
}

pub(crate) fn stars(id: &str, amount: i64) -> String {
    number(
        id,
        amount,
        "{count} звезда",
        "{count} звезды",
        "{count} звёзд",
    )
}

pub(crate) fn launch(from: &str, group: bool, prize: Option<i64>) -> String {
    let prize = prize.filter(|&n| n > 0);
    let pattern = match (prize.is_some(), group) {
        (false, false) => tr(
            "lng_action_giveaway_started",
            "{from} только что объявил о розыгрыше Telegram Premium среди своих подписчиков.",
        ),
        (false, true) => tr(
            "lng_action_giveaway_started_group",
            "{from} только что объявил о розыгрыше Telegram Premium среди участников группы.",
        ),
        (true, false) => tr(
            "lng_action_giveaway_credits_started",
            "{from} только что объявил о розыгрыше {amount} среди своих подписчиков.",
        ),
        (true, true) => tr(
            "lng_action_giveaway_credits_started_group",
            "{from} только что объявил о розыгрыше {amount} среди участников группы.",
        ),
    };
    pattern
        .replace(
            "{amount}",
            &stars(
                "lng_action_giveaway_credits_started_amount",
                prize.unwrap_or(0),
            ),
        )
        .replace("**", "")
        .replace("{from}", from)
}

pub(super) fn finished(a: &t::MessageActionGiveawayResults) -> String {
    let n = i64::from(a.winners_count);
    if n <= 0 {
        return tr(
            "lng_action_giveaway_results_none",
            "Победителей розыгрыша выбрать не удалось.",
        )
        .to_owned();
    }
    if a.unclaimed_count > 0 {
        return if a.stars {
            tr("lng_action_giveaway_results_credits_some","Telegram случайным образом выбрал часть победителей розыгрыша. Они получили свои призы.")
        } else {
            tr("lng_action_giveaway_results_some","Telegram случайным образом выбрал часть победителей розыгрыша и отправил им подарочные коды в личных сообщениях.")
        }.to_owned();
    }
    if a.stars {
        number(
            "lng_action_giveaway_results_credits",
            n,
            "Telegram случайным образом выбрал {count} победителя розыгрыша, который получил свой приз.",
            "Telegram случайным образом выбрал {count} победителей розыгрыша, которые получили свои призы.",
            "Telegram случайным образом выбрал {count} победителей розыгрыша, которые получили свои призы.",
        )
    } else {
        number(
            "lng_action_giveaway_results",
            n,
            "Telegram случайным образом выбрал {count} победителя розыгрыша и отправил ему подарочный код в личном сообщении.",
            "Telegram случайным образом выбрал {count} победителей розыгрыша и отправил им подарочные коды в личных сообщениях.",
            "Telegram случайным образом выбрал {count} победителей розыгрыша и отправил им подарочные коды в личных сообщениях.",
        )
    }
}

impl Giveaway {
    pub(super) fn parse(media: &e::MessageMedia) -> Option<Box<Self>> {
        Some(Box::new(match media {
            e::MessageMedia::Giveaway(m) => Self {
                channels: m.channels.iter().copied().filter_map(channel_id).collect(),
                only_new: m.only_new_subscribers,
                countries: m.countries_iso2.clone().unwrap_or_default(),
                quantity: m.quantity,
                months: m.months.unwrap_or_default(),
                stars: m.stars.unwrap_or_default(),
                extra: m.prize_description.clone().unwrap_or_default(),
                until: m.until_date,
                results: None,
            },
            e::MessageMedia::GiveawayResults(m) => Self {
                channels: channel_id(m.channel_id).into_iter().collect(),
                only_new: m.only_new_subscribers,
                countries: Vec::new(),
                quantity: m.winners_count,
                months: m.months.unwrap_or_default(),
                stars: m.stars.unwrap_or_default(),
                extra: m.prize_description.clone().unwrap_or_default(),
                until: m.until_date,
                results: Some(Results {
                    launch: m.launch_msg_id,
                    unclaimed: m.unclaimed_count,
                    refunded: m.refunded,
                    winners: m.winners.iter().copied().filter(|id| *id > 0).collect(),
                    additional_peers: m.additional_peers_count.unwrap_or_default(),
                }),
            },
            _ => return None,
        }))
    }

    pub fn title(&self) -> String {
        if self.results.is_none() {
            let title = "Розыгрыш призов";
            number(
                "lng_prizes_title",
                self.quantity.into(),
                title,
                title,
                title,
            )
        } else if self.quantity == 1 {
            tr("lng_prizes_results_title_one", "Победитель выбран!").into()
        } else {
            tr("lng_prizes_results_title", "Победители выбраны!").into()
        }
    }
    pub fn duration(&self) -> String {
        if self.months > 0 && self.months % 12 == 0 {
            number(
                "lng_premium_gift_duration_years",
                (self.months / 12).into(),
                "на {count} год",
                "на {count} года",
                "на {count} лет",
            )
        } else {
            number(
                "lng_premium_gift_duration_months",
                self.months.into(),
                "на {count} месяц",
                "на {count} месяца",
                "на {count} месяцев",
            )
        }
    }
    pub fn artwork(&self) -> Artwork {
        if self.results.is_some() {
            return Artwork::Party;
        }
        Artwork::for_months(self.months)
    }
}

impl Artwork {
    fn for_months(months: i32) -> Self {
        // GiftBoxPack::lookup chooses the upper sticker in a tie.
        const MONTHS: [i32; 5] = [1, 3, 6, 12, 24];
        let index = MONTHS
            .iter()
            .enumerate()
            .rev()
            .min_by_key(|(_, n)| months.abs_diff(**n))
            .unwrap()
            .0;
        Artwork::Gift(index as u8 + 1)
    }
}

#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
pub enum Artwork {
    Gift(u8),
    Party,
}

#[derive(Clone, Debug)]
pub enum Request {
    Picture(Artwork),
    Participants(i32, Vec<i64>),
    Info(i32),
    OpenPrize(i32, Prize),
    Examples,
    Check(String),
    Apply(String),
}

#[derive(Clone, Debug)]
pub enum Reply {
    Picture(Arc<crate::media::DecodedMedia>),
    Participants(Vec<crate::model::Chat>),
    Info(e::payments::GiveawayInfo),
    Gift(Gift),
    StarsReceipt(String),
    Examples(Vec<crate::model::Chat>),
    Applied,
}

#[derive(Clone, Debug)]
pub struct Gift {
    pub slug: String,
    pub used: Option<i32>,
    pub from: Option<(i64, String)>,
    pub to: Option<(i64, String)>,
    pub source: Option<(i64, i32)>,
    pub giveaway: bool,
    pub days: i32,
    pub date: i32,
}

fn valid_code(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 512
        && slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

async fn picture(client: &Client, key: Artwork) -> Result<Reply> {
    let stickerset = match key {
        Artwork::Gift(_) => e::InputStickerSet::PremiumGifts,
        Artwork::Party => t::InputStickerSetDice {
            emoticon: "🎉".into(),
        }
        .into(),
    };
    let e::messages::StickerSet::Set(set) = client
        .invoke(&f::messages::GetStickerSet {
            stickerset,
            hash: 0,
        })
        .await?
    else {
        anyhow::bail!("Нет данных набора стикеров")
    };
    let mut items = set
        .documents
        .into_iter()
        .filter_map(stickers::Item::from_raw)
        .collect::<Vec<_>>();
    let index = match key {
        Artwork::Party => 0,
        Artwork::Gift(value) => items
            .iter()
            .position(|i| i.emoji.as_bytes().first() == Some(&(b'0' + value)))
            .unwrap_or(0),
    };
    anyhow::ensure!(!items.is_empty(), "Набор стикеров пуст");
    let item = items.swap_remove(index);
    let size = if key == Artwork::Party { 112 } else { 140 };
    let decoded = stickers::original(client, &item.doc, size)
        .await
        .context("Не удалось загрузить стикер")?
        .1;
    Ok(Reply::Picture(Arc::new(decoded)))
}

async fn fetch_message(
    client: &Client,
    peer: PeerRef,
    message: i32,
) -> Result<e::messages::Messages> {
    anyhow::ensure!(message > 0, "Недействительное сообщение");
    let id = vec![t::InputMessageId { id: message }.into()];
    Ok(if peer.id.kind() == PeerKind::Channel {
        client
            .invoke(&f::channels::GetMessages {
                channel: peer.into(),
                id,
            })
            .await?
    } else {
        client.invoke(&f::messages::GetMessages { id }).await?
    })
}

async fn check_code(client: &Client, slug: String) -> Result<Loaded> {
    anyhow::ensure!(valid_code(&slug), "Недействительная ссылка");
    let e::payments::CheckedGiftCode::Code(code) = client
        .invoke(&f::payments::CheckGiftCode { slug: slug.clone() })
        .await?;
    let peers = channel_tools::peer_list(client, code.users, code.chats);
    let find = |id| {
        peers
            .iter()
            .find(|p| p.id().bot_api_dialog_id() == Some(id))
            .map(|p| (id, channel_tools::peer_name(p)))
    };
    let from = code.from_id.as_ref().map(super::peer_id);
    let gift = Gift {
        slug,
        used: code.used_date,
        from: from.and_then(find),
        to: code.to_id.and_then(find),
        source: from.zip(code.giveaway_msg_id),
        giveaway: code.via_giveaway,
        days: code.days,
        date: code.date,
    };
    Ok(Loaded {
        page: Page::Giveaway(Reply::Gift(gift)),
        peers,
    })
}

pub(super) async fn load(client: &Client, peer: PeerRef, req: Request) -> Result<Loaded> {
    let reply = match req {
        Request::Picture(key) => picture(client, key).await?,
        Request::Info(id) => {
            anyhow::ensure!(id > 0, "Недействительное сообщение");
            Reply::Info(
                client
                    .invoke(&f::payments::GetGiveawayInfo {
                        peer: peer.into(),
                        msg_id: id,
                    })
                    .await?,
            )
        }
        Request::Check(slug) => return check_code(client, slug).await,
        Request::Examples => {
            // AttachWebView::loadPopularAppBots uses a single page.
            let e::bots::PopularAppBots::Bots(page) = client
                .invoke(&f::bots::GetPopularAppBots {
                    offset: String::new(),
                    limit: 100,
                })
                .await?;
            let peers = channel_tools::peer_list(client, page.users, Vec::new())
                .into_iter()
                .filter(|peer| {
                    matches!(peer,
                    grammers_client::peer::Peer::User(user) if user.is_bot() && !user.deleted())
                })
                .collect::<Vec<_>>();
            let chats = peers
                .iter()
                .map(|p| super::discovery_chat(p, channel_tools::peer_name(p)))
                .collect();
            return Ok(Loaded {
                page: Page::Giveaway(Reply::Examples(chats)),
                peers,
            });
        }
        Request::OpenPrize(id, expected) => {
            let chat = peer.id.bot_api_dialog_id().context("Чат недоступен")?;
            let (rows, _, _) = channel_tools::unpack(fetch_message(client, peer, id).await?);
            match prize::matching(chat, id, expected, rows) {
                Some(e::MessageAction::GiftCode(code)) => {
                    return check_code(client, code.slug).await;
                }
                Some(e::MessageAction::PrizeStars(stars)) => {
                    Reply::StarsReceipt(stars.transaction_id)
                }
                _ => anyhow::bail!("Приз недоступен"),
            }
        }
        Request::Apply(slug) => {
            anyhow::ensure!(valid_code(&slug), "Недействительная ссылка");
            client.invoke(&f::payments::ApplyGiftCode { slug }).await?;
            Reply::Applied
        }
        Request::Participants(message, ids) => {
            // A high-level Message only exposes its sender. Use the enclosing
            // chats/users vector, including channels the reader hasn't joined.
            let data = fetch_message(client, peer, message).await?;
            let (_, users, chats) = channel_tools::unpack(data);
            let peers = channel_tools::peer_list(client, users, chats)
                .into_iter()
                .filter(|p| {
                    p.id()
                        .bot_api_dialog_id()
                        .is_some_and(|id| ids.contains(&id))
                })
                .collect::<Vec<_>>();
            let chats = peers
                .iter()
                .map(|p| super::discovery_chat(p, channel_tools::peer_name(p)))
                .collect();
            return Ok(Loaded {
                page: Page::Giveaway(Reply::Participants(chats)),
                peers,
            });
        }
    };
    Ok(Page::Giveaway(reply).into())
}
