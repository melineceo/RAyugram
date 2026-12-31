//! Parse one bounded TL slice. Only the fields actually present in the
//! export format cross this boundary, never access hashes or file references.
mod content;
use super::Dialog;
use crate::{
    telegram::{entities::from_tl, peer_id},
    text::{
        entities::{EntityKind, TextWithEntities},
        offsets::Utf16Map,
    },
};
use chrono::{DateTime, Local};
use grammers_tl_types::{enums as e, types as t};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Names {
    pub names: HashMap<i64, String>,
    bots: HashMap<i64, String>,
}

impl Names {
    pub fn load(dialog: &Dialog, users: Vec<e::User>, chats: Vec<e::Chat>) -> Self {
        let mut result = Self::default();
        result.names.insert(dialog.chat, dialog.title.clone());
        for user in users {
            if let e::User::User(u) = user {
                let name = [u.first_name, u.last_name]
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !name.is_empty() {
                    result.names.insert(u.id, name);
                }
                if u.bot
                    && let Some(name) = u.username
                {
                    result.bots.insert(u.id, name);
                }
            }
        }
        for chat in chats {
            let (id, name) = match chat {
                e::Chat::Chat(g) => (-g.id, g.title),
                e::Chat::Channel(c) => (-1_000_000_000_000 - c.id, c.title),
                _ => continue,
            };
            result.names.insert(id, name);
        }
        result
    }
}

pub(super) struct Record {
    pub id: i32,
    pub date: i32,
    pub sender: i64,
    pub value: Value,
    pub service: Option<String>,
}

fn iso(date: i32) -> String {
    DateTime::from_timestamp(i64::from(date), 0)
        .unwrap()
        .with_timezone(&Local)
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

fn typed(id: i64) -> String {
    let prefix = if id > 0 {
        "user"
    } else if id < -1_000_000_000_000 {
        "channel"
    } else {
        "chat"
    };
    format!("{prefix}{}", crate::ayu::filters::ayu_id(id).unsigned_abs())
}

fn entity(text: &str, kind: &EntityKind) -> Value {
    use EntityKind as K;
    let typ = match kind {
        K::Mention => "mention",
        K::Hashtag => "hashtag",
        K::BotCommand => "bot_command",
        K::Url => "link",
        K::Email => "email",
        K::Bold | K::Heading(_) => "bold",
        K::Italic => "italic",
        K::Code => "code",
        K::Phone => "phone",
        K::Cashtag => "cashtag",
        K::Underline => "underline",
        K::Strike => "strikethrough",
        K::BankCard => "bank_card",
        K::Spoiler => "spoiler",
        K::Pre { language } => return json!({"type":"pre","text":text,"language":language}),
        K::TextUrl { url } => return json!({"type":"text_link","text":text,"href":url}),
        K::MentionName(data) => {
            return json!({"type":"mention_name","text":text,"user_id":data.user_id});
        }
        K::Blockquote { collapsed } => {
            return json!({"type":"blockquote","text":text,"collapsed":collapsed});
        }
        K::CustomEmoji { document_id } => {
            return json!({"type":"custom_emoji","text":text,"document_id":document_id.to_string()});
        }
        K::FormattedDate { .. } | K::TonAddress => "plain",
    };
    json!({"type":typ,"text":text})
}

// Export::Data::ParseText skips nested entities that overlap a preceding
// text part. Telegram's offsets count UTF-16 units, not Rust bytes.
fn parts(text: &TextWithEntities) -> Vec<Value> {
    let map = Utf16Map::new(&text.text);
    let mut at = 0;
    let mut items = Vec::new();
    let plain = |s: &str| json!({"type":"plain","text":s});
    for e in &text.entities {
        let Ok(range) = map.range_to_utf8(e.range) else {
            continue;
        };
        if range.start < at || range.is_empty() {
            continue;
        }
        if at != range.start {
            items.push(plain(&text.text[at..range.start]));
        }
        at = range.end;
        items.push(entity(&text.text[range], &e.kind));
    }
    if at < text.text.len() {
        items.push(plain(&text.text[at..]));
    }
    items
}

fn text_value(items: &[Value]) -> Value {
    if items.is_empty() {
        return json!("");
    }
    if items.len() == 1 && items[0]["type"] == "plain" {
        return items[0]["text"].clone();
    }
    Value::Array(
        items
            .iter()
            .map(|v| {
                if v["type"] == "plain" {
                    v["text"].clone()
                } else {
                    v.clone()
                }
            })
            .collect(),
    )
}

fn rich(text: &e::TextWithEntities) -> Value {
    let e::TextWithEntities::Entities(t) = text;
    text_value(&parts(&from_tl(&t.text, &t.entities)))
}

fn add_reply(v: &mut Value, header: Option<&e::MessageReplyHeader>) {
    if let Some(e::MessageReplyHeader::Header(reply)) = header
        && let Some(id) = reply.reply_to_msg_id
    {
        v["reply_to_message_id"] = json!(id);
        if let Some(peer) = &reply.reply_to_peer_id {
            v["reply_to_peer_id"] = json!(typed(peer_id(peer)));
        }
    }
}

fn add_reactions(v: &mut Value, reactions: Option<&e::MessageReactions>, names: &Names) {
    let Some(e::MessageReactions::Reactions(r)) = reactions else {
        return;
    };
    let mut results = vec![];
    for e::ReactionCount::Count(c) in &r.results {
        let mut item = match &c.reaction {
            e::Reaction::Emoji(a) => json!({"type":"emoji","emoji":a.emoticon}),
            e::Reaction::CustomEmoji(a) => {
                json!({"type":"custom_emoji","document_id":a.document_id.to_string()})
            }
            e::Reaction::Paid => json!({"type":"paid"}),
            e::Reaction::Empty => continue,
        };
        item["count"] = json!(c.count);
        let mut recent = vec![];
        for e::MessagePeerReaction::Reaction(peer) in r.recent_reactions.iter().flatten() {
            if peer.reaction == c.reaction {
                let id = peer_id(&peer.peer_id);
                recent.push(
                    json!({"from":names.names.get(&id),"from_id":typed(id),"date":iso(peer.date)}),
                );
            }
        }
        if !recent.is_empty() {
            item["recent"] = Value::Array(recent);
        }
        results.push(item);
    }
    if !results.is_empty() {
        v["reactions"] = Value::Array(results);
    }
}

impl Record {
    fn base(id: i32, date: i32, sender: i64, names: &Names, service: bool) -> Self {
        let mut value = json!({"id":id,"type":if service{"service"}else{"message"},"date":iso(date),
            "date_unixtime":date.to_string(),"text":"","text_entities":[]});
        let who = if service { "actor" } else { "from" };
        if sender != 0 {
            value[who] = json!(names.names.get(&sender));
            value[format!("{who}_id")] = json!(typed(sender));
        }
        Self {
            id,
            date,
            sender,
            value,
            service: None,
        }
    }

    pub fn message(m: &t::Message, names: &Names, dialog: &Dialog) -> Self {
        let sender = m.from_id.as_ref().map(peer_id).unwrap_or_else(|| {
            if m.out && !m.post && dialog.chat > 0 {
                dialog.account
            } else {
                dialog.chat
            }
        });
        let mut result = Self::base(m.id, m.date, sender, names, false);
        let v = &mut result.value;
        if let Some(date) = m.edit_date.filter(|_| !m.edit_hide) {
            v["edited"] = json!(iso(date));
            v["edited_unixtime"] = json!(date.to_string());
        }
        if let Some(name) = &m.post_author {
            v["author"] = json!(name);
        }
        if let Some(e::MessageFwdHeader::Header(f)) = &m.fwd_from {
            if let Some(id) = f.from_id.as_ref().map(peer_id) {
                v["forwarded_from"] = json!(names.names.get(&id).or(f.from_name.as_ref()));
                v["forwarded_from_id"] = json!(typed(id));
            } else if let Some(name) = &f.from_name {
                v["forwarded_from"] = json!(name);
            }
            if let Some(peer) = &f.saved_from_peer {
                v["saved_from"] = json!(names.names.get(&peer_id(peer)));
            }
        }
        if let Some(user) = m.via_bot_id.and_then(|id| names.bots.get(&id)) {
            v["via_bot"] = json!(format!("@{user}"));
        }
        add_reply(v, m.reply_to.as_ref());
        add_reactions(v, m.reactions.as_ref(), names);
        let body = m
            .rich_message
            .as_ref()
            .map(|page| crate::telegram::rich_message::parse(page).body)
            .filter(|t| !t.text.is_empty())
            .unwrap_or_else(|| from_tl(&m.message, m.entities.as_deref().unwrap_or_default()));
        let runs = parts(&body);
        v["text"] = text_value(&runs);
        v["text_entities"] = Value::Array(runs);
        if let Some(media) = &m.media {
            content::media(v, media);
        }
        result
    }

    pub fn service(m: &t::MessageService, names: &Names) -> Self {
        let id = m
            .from_id
            .as_ref()
            .map(peer_id)
            .unwrap_or_else(|| peer_id(&m.peer_id));
        let mut result = Self::base(m.id, m.date, id, names, true);
        let v = &mut result.value;
        add_reply(v, m.reply_to.as_ref());
        add_reactions(v, m.reactions.as_ref(), names);
        let text = crate::telegram::service_text(m);
        content::action(v, &m.action, names, &text);
        result.service = Some(text);
        result
    }
}
