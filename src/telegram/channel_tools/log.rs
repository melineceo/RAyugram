//! Recent actions are an independent, permission-checked history. A removed or
//! edited message in this log must never replace the copy in the ordinary chat.
use super::{Loaded, Page, peer_list, peer_name};
use crate::{
    model::PeerNameColor,
    telegram::{
        self,
        settings_security::labels::{counted, tr},
    },
    text::{
        entities::{Entity, EntityKind, MentionData, TextWithEntities as Text},
        offsets::Utf16Range,
    },
};
use anyhow::{Result, ensure};
use grammers_client::{Client, media::Media, peer::Peer};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::{collections::HashMap, sync::Arc};

mod actions;
mod permissions;
#[cfg(test)]
mod tests;

pub const LIMIT: i32 = 100;

// One toggle in history_admin_log_filter.cpp may control several TL flags.
pub const ADMIN: u32 = (1 << 7) | (1 << 8);
pub const TAGS: u32 = 1 << 19;
pub const RESTRICTIONS: u32 = (1 << 3) | (1 << 4) | (1 << 5) | (1 << 6);
pub const JOIN: u32 = (1 << 0) | (1 << 2);
pub const LEAVE: u32 = 1 << 1;
pub const INFO: u32 = (1 << 9) | (1 << 10);
pub const INVITES: u32 = 1 << 15;
pub const CALLS: u32 = 1 << 14;
pub const EXTEND: u32 = 1 << 18;
pub const TOPICS: u32 = 1 << 17;
pub const DELETED: u32 = 1 << 13;
pub const EDITED: u32 = 1 << 12;
pub const PINS: u32 = 1 << 11;

pub fn flags(broadcast: bool) -> u32 {
    ADMIN
        | TAGS
        | RESTRICTIONS
        | JOIN
        | LEAVE
        | INFO
        | INVITES
        | CALLS
        | EXTEND
        | DELETED
        | EDITED
        | if broadcast { 0 } else { TOPICS | PINS }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub selected: Option<u32>,
    pub admins: Option<Vec<PeerRef>>,
}

#[derive(Clone, Debug)]
pub struct Query {
    pub before: i64,
    pub after: i64,
    pub broadcast: bool,
    pub search: String,
    pub filter: Filter,
}

impl Query {
    fn request(&self, peer: PeerRef) -> Result<f::channels::GetAdminLog> {
        ensure!(
            peer.id.kind() == PeerKind::Channel,
            "Журнал доступен только в каналах и супергруппах"
        );
        let selected = self.filter.selected;
        let events_filter = selected.map(|mask| {
            let on = |bit| mask & bit != 0;
            t::ChannelAdminLogEventsFilter {
                join: on(JOIN),
                leave: on(LEAVE),
                invite: on(JOIN),
                ban: on(RESTRICTIONS),
                unban: on(RESTRICTIONS),
                kick: on(RESTRICTIONS),
                unkick: on(RESTRICTIONS),
                promote: on(ADMIN),
                demote: on(ADMIN),
                info: on(INFO),
                settings: on(INFO),
                pinned: on(PINS),
                edit: on(EDITED),
                delete: on(DELETED),
                group_call: on(CALLS),
                invites: on(INVITES),
                send: false,
                forums: on(TOPICS),
                sub_extend: on(EXTEND),
                edit_rank: on(TAGS),
            }
            .into()
        });
        if let Some(users) = &self.filter.admins {
            ensure!(
                users.iter().all(|p| p.id.kind() == PeerKind::User),
                "Неверный тип администратора"
            );
        }
        Ok(f::channels::GetAdminLog {
            channel: peer.into(),
            q: self.search.clone(),
            events_filter,
            admins: self
                .filter
                .admins
                .as_ref()
                .map(|users| users.iter().copied().map(Into::into).collect()),
            max_id: self.before,
            min_id: self.after,
            limit: LIMIT,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub username: Option<String>,
    pub color: Option<PeerNameColor>,
    pub background_emoji: Option<i64>,
    pub hash: i64,
    pub is_self: bool,
}

impl Person {
    fn from_peer(peer: &Peer) -> Option<Self> {
        let id = peer.id().bot_api_dialog_id()?;
        let mut name = peer_name(peer);
        if name.trim().is_empty() {
            name = tr("lng_deleted", "Удалённый аккаунт").to_owned();
        }
        let (hash, is_self) = match peer {
            Peer::User(user) => {
                let hash = match &user.raw {
                    e::User::User(u) if !u.min => u.access_hash.unwrap_or_default(),
                    _ => 0,
                };
                (hash, user.is_self())
            }
            _ => (
                super::raw_channel(peer)
                    .filter(|c| !c.min)
                    .and_then(|c| c.access_hash)
                    .unwrap_or_default(),
                false,
            ),
        };
        Some(Self {
            id,
            name,
            username: peer.username().map(str::to_owned),
            color: telegram::name_color::peer_name_color(peer),
            background_emoji: telegram::name_color::background_emoji(peer),
            hash,
            is_self,
        })
    }

    fn link(&self, with_username: bool) -> Text {
        let mut value = Text::plain(self.name.clone());
        if self.id > 0 {
            mark(
                &mut value,
                EntityKind::MentionName(MentionData {
                    self_id: 0,
                    user_id: self.id,
                    access_hash: self.hash,
                }),
            );
        } else if let Some(username) = &self.username {
            mark(
                &mut value,
                EntityKind::TextUrl {
                    url: format!("https://t.me/{username}"),
                },
            );
        }
        if with_username && let Some(username) = &self.username {
            let mut mention = Text::plain(format!("@{username}"));
            mark(&mut mention, EntityKind::Mention);
            return format(
                tr("lng_admin_log_user_with_username", "{name} ({mention})"),
                &[("name", value), ("mention", mention)],
            );
        }
        value
    }
}

#[derive(Clone, Debug)]
pub struct Batch {
    pub members: Option<i32>,
    pub events: Vec<Event>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub full: bool,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub id: i64,
    pub date: i32,
    pub actor: Arc<Person>,
    pub notice: Text,
    pub part: Option<Part>,
    pub deleted: bool,
}

/// Snapshot only. Never use a journal id for a poll vote or a task update.
#[derive(Clone, Debug)]
pub enum Form {
    Poll {
        poll: Box<crate::model::MessagePoll>,
        options: Vec<Text>,
        description: Text,
    },
    Checklist {
        tasks: Vec<(Text, Option<Arc<Person>>)>,
        shared: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Part {
    pub form: Option<Box<Form>>,
    pub author: Arc<Person>,
    pub text: Text,
    pub original: Option<(&'static str, Text)>,
    pub media: Option<Media>,
    pub giveaway: Option<Box<telegram::giveaway::Giveaway>>,
    /// Original Telegram id, distinct from a 64-bit log event or UI entry.
    pub message_id: Option<i32>,
    pub topic: Option<i32>,
    pub reply: Option<crate::model::ReplyTo>,
    pub keyboard: Option<Arc<crate::telegram::bots::Keyboard>>,
    pub sent: Option<i32>,
    pub protected: bool,
}

pub(super) async fn load(client: &Client, peer: PeerRef, query: Query) -> Result<Loaded> {
    let e::channels::AdminLogResults::Results(result) =
        client.invoke(&query.request(peer)?).await?;
    let peers = peer_list(client, result.users, result.chats);
    let ctx = Context {
        people: peers
            .iter()
            .filter_map(Person::from_peer)
            .map(|p| (p.id, Arc::new(p)))
            .collect(),
        default_color: peer.id.bare_id().unwrap_or_default().rem_euclid(7) as i32,
        broadcast: query.broadcast,
    };
    let mut batch = ctx.convert(result.events);
    // The source may be missing from filtered pages. A related chat or
    // actor is not a substitute for the channel being inspected.
    batch.members = peers.iter().find(|p| p.id() == peer.id)
        .and_then(super::raw_channel)
        .and_then(|channel| channel.participants_count);
    Ok(Loaded {
        page: Page::Log(batch),
        peers,
    })
}

struct Context {
    people: HashMap<i64, Arc<Person>>,
    broadcast: bool,
    default_color: i32,
}

impl Context {
    fn person(&self, id: i64) -> Arc<Person> {
        self.people.get(&id).cloned().unwrap_or_else(|| {
            Arc::new(Person {
                id,
                name: tr("lng_deleted", "Удалённый аккаунт").into(),
                username: None,
                color: None,
                background_emoji: None,
                hash: 0,
                is_self: false,
            })
        })
    }
    fn convert(&self, events: Vec<e::ChannelAdminLogEvent>) -> Batch {
        let mut batch = Batch {
            members: None,
            min: None,
            max: None,
            full: events.len() >= LIMIT as usize,
            events: Vec::with_capacity(events.len()),
        };
        for e::ChannelAdminLogEvent::Event(raw) in events {
            batch.min = Some(batch.min.map_or(raw.id, |id| id.min(raw.id)));
            batch.max = Some(batch.max.map_or(raw.id, |id| id.max(raw.id)));
            if let Some(row) = self.convert_one(raw) {
                batch.events.push(row)
            }
        }
        batch
    }
}

fn mark(text: &mut Text, kind: EntityKind) {
    let n = text.text.encode_utf16().count();
    if n > 0 {
        text.entities.push(Entity::new(kind, Utf16Range::new(0, n)))
    }
}

fn custom_emoji(id: i64) -> Text {
    let mut t = Text::plain("⭐");
    mark(&mut t, EntityKind::CustomEmoji { document_id: id });
    t
}

// Substitute into the template once. Names and old message text may themselves
// contain braces. Entity ranges count UTF-16 units, including surrogate pairs.
fn format(template: &str, args: &[(&str, Text)]) -> Text {
    let mut out = Text::plain("");
    let mut left = template;
    while let Some((prefix, tail)) = left.split_once('{') {
        let Some((key, suffix)) = tail.split_once('}') else {
            break;
        };
        out.text.push_str(prefix);
        if let Some((_, piece)) = args.iter().find(|(k, _)| *k == key) {
            if out.append(piece).is_err() {
                out.text.push_str(&piece.text);
            }
        } else {
            out.text.push('{');
            out.text.push_str(key);
            out.text.push('}');
        }
        left = suffix;
    }
    out.text.push_str(left);
    out
}

fn when(ts: i32) -> String {
    telegram::clock::local_time(i64::from(ts))
        .map(|dt| dt.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_default()
}
fn period(seconds: i32) -> String {
    let n = seconds.max(0) as usize;
    for (size, key, forms) in [
        (
            7 * 86400,
            "lng_weeks",
            ["{count} неделю", "{count} недели", "{count} недель"],
        ),
        (
            86400,
            "lng_days",
            ["{count} день", "{count} дня", "{count} дней"],
        ),
        (
            3600,
            "lng_hours",
            ["{count} час", "{count} часа", "{count} часов"],
        ),
        (
            60,
            "lng_minutes",
            ["{count} минуту", "{count} минуты", "{count} минут"],
        ),
        (
            1,
            "lng_seconds",
            ["{count} секунду", "{count} секунды", "{count} секунд"],
        ),
    ] {
        if n > 0 && n % size == 0 {
            return counted(key, n / size, forms);
        }
    }
    String::new()
}
