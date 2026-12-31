//! Telegram scheduled-message ids are local to one queue, even in Saved
//! Messages. Keep them separate from regular history, its read state and
//! server-side drafts. See data/components/scheduled_messages.cpp.
use super::{Client, LoadedHistory, PeerRef, SqliteSession, channel_settings, forum, saved, tl};
use crate::text::entities::TextWithEntities;
use std::collections::HashMap;
use tl::{enums as e, functions::messages as f};

pub(crate) const ONLINE: i32 = 0x7ffffffe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub account: i64,
    pub generation: u64,
    pub chat: i64,
}

#[derive(Clone, Debug)]
pub(crate) enum Body {
    Text(TextWithEntities, Option<super::web_page::Selection>),
    Poll(channel_settings::PollDraft),
    Checklist(channel_settings::ChecklistDraft),
    Media(e::InputMedia, TextWithEntities),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Date {
    pub at: i32,
    pub repeat: Option<i32>,
    pub silent: bool,
}

impl Date {
    pub fn valid(self, now: i64) -> bool {
        if self.at == ONLINE {
            return self.repeat.is_none();
        }
        i64::from(self.at) > now && self.repeat.is_none_or(|n| n > 0 && n % 86400 == 0)
    }
    fn verify(self) -> Result<(), String> {
        self.valid(chrono::Utc::now().timestamp())
            .then_some(())
            .ok_or_else(|| "Выберите время отправки в будущем.".into())
    }
}

// Negative ids are a local display key for the i32 history renderer. Only
// this module changes them back to Telegram's positive scheduled ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id(i32);
impl Id {
    pub fn local(id: i32) -> Option<Self> {
        id.checked_neg().filter(|n| *n > 0).map(Self)
    }
    fn display(self) -> i32 {
        -self.0
    }
    fn remote(id: i32) -> Option<Self> {
        (id > 0).then_some(Self(id))
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Change {
    Read,
    Post {
        author: Option<super::channel_tools::send_as::Author>,
        date: Date,
        topic: Option<i32>,
        body: Box<Body>,
    },
    Now(Vec<Id>),
    Delete(Vec<Id>),
    Edit {
        id: Id,
        date: Date,
        text: Option<TextWithEntities>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub target: Target,
    pub token: u64,
    pub change: Change,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Info {
    pub repeat: Option<i32>,
    pub paid: bool,
    pub processing: bool,
    pub rich: bool,
    pub silent: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Rows {
    pub messages: Vec<crate::model::Message>,
    pub info: HashMap<i32, Info>,
}
pub(super) struct Batch {
    pub history: LoadedHistory,
    pub info: HashMap<i32, Info>,
}
#[derive(Clone, Debug)]
pub(crate) struct Completion {
    pub target: Target,
    pub token: u64,
    // A committed change invalidates the cache. Refresh separately, so that
    // a later read failure cannot cause a second submission.
    pub result: Result<Option<Rows>, String>,
}
pub(super) fn changed(update: &e::Update) -> Option<i64> {
    let peer = match update {
        e::Update::NewScheduledMessage(u) => match &u.message {
            e::Message::Message(m) => &m.peer_id,
            e::Message::Service(m) => &m.peer_id,
            e::Message::Empty(m) => m.peer_id.as_ref()?,
        },
        e::Update::DeleteScheduledMessages(u) => &u.peer,
        _ => return None,
    };
    Some(super::peer_id(peer))
}

fn group(ids: &[Id]) -> Result<Vec<i32>, String> {
    let mut result = Vec::with_capacity(ids.len());
    for id in ids {
        if !result.contains(&id.0) {
            result.push(id.0);
        }
    }
    if result.is_empty() {
        return Err("Не выбраны сообщения".into());
    }
    Ok(result)
}
fn edit(
    peer: e::InputPeer,
    id: Id,
    date: Date,
    text: Option<TextWithEntities>,
    invert: bool,
) -> f::EditMessage {
    let entities = text.as_ref().and_then(super::entities::to_tl);
    f::EditMessage {
        no_webpage: false,
        invert_media: invert,
        peer,
        id: id.0,
        message: text.map(|t| t.text),
        media: None,
        reply_markup: None,
        entities,
        schedule_date: Some(date.at),
        schedule_repeat_period: date.repeat,
        quick_reply_shortcut_id: None,
        rich_message: None,
    }
}

fn text_input(
    peer: e::InputPeer,
    reply: Option<e::InputReplyTo>,
    text: TextWithEntities,
    date: Date,
    disabled: bool,
) -> f::SendMessage {
    let entities = super::entities::to_tl(&text);
    let mut r = saved::text_request(
        peer,
        reply,
        text.text,
        entities,
        date.silent,
        Some(date.at),
        date.repeat,
        uuid::Uuid::new_v4().as_u64_pair().1 as i64,
        false,
    );
    r.no_webpage = disabled;
    r
}
fn media_input(
    peer: e::InputPeer,
    reply: Option<e::InputReplyTo>,
    media: e::InputMedia,
    text: TextWithEntities,
    date: Date,
    invert: bool,
) -> f::SendMedia {
    f::SendMedia {
        peer,
        reply_to: reply,
        media,
        entities: super::entities::to_tl(&text),
        message: text.text,
        random_id: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
        silent: date.silent,
        schedule_date: Some(date.at),
        background: false,
        clear_draft: false,
        reply_markup: None,
        schedule_repeat_period: date.repeat,
        send_as: None,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: invert,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_floodskip: false,
        allow_paid_stars: None,
        suggested_post: None,
    }
}
pub(super) async fn post(
    client: &Client,
    peer: PeerRef,
    date: Date,
    topic: Option<i32>,
    send_as: Option<e::InputPeer>,
    body: Body,
) -> Result<(), String> {
    date.verify()?;
    let reply = topic.and_then(|topic| forum::reply(topic, None));
    let (media, text, invert) = match body {
        Body::Text(text, preview) => {
            if text.text.trim().is_empty() || text.validate().is_err() {
                return Err("Проверьте текст сообщения".into());
            }
            if let Some((media, above)) =
                preview.as_ref().and_then(super::web_page::Selection::media)
            {
                (media, text, above)
            } else {
                let mut q = text_input(
                    peer.into(),
                    reply,
                    text,
                    date,
                    matches!(preview, Some(super::web_page::Selection::Disabled)),
                );
                q.send_as = send_as;
                client.invoke(&q).await.map_err(|e| super::rpc_error(&e))?;
                return Ok(());
            }
        }
        Body::Poll(draft) => {
            let input = channel_settings::poll_input(client, peer, &draft)
                .await
                .map_err(|e| e.to_string())?;
            (
                input.into(),
                draft.caption(),
                false,
            )
        }
        Body::Checklist(draft) => {
            let input = draft.media().map_err(|e| e.to_string())?;
            (input.into(), TextWithEntities::default(), false)
        }
        Body::Media(media, caption) => (media, caption, false),
    };
    date.verify()?;
    let mut q = media_input(peer.into(), reply, media, text, date, invert);
    q.send_as = send_as;
    client.invoke(&q).await.map_err(|e| super::rpc_error(&e))?;
    Ok(())
}

fn rows(response: &e::messages::Messages) -> &[e::Message] {
    use e::messages::Messages::*;
    match response {
        Messages(r) => &r.messages,
        Slice(r) => &r.messages,
        ChannelMessages(r) => &r.messages,
        NotModified(_) => &[],
    }
}
fn parse(client: &Client, peer: PeerRef, response: e::messages::Messages) -> Result<Batch, String> {
    if matches!(response, e::messages::Messages::NotModified(_)) {
        return Err("Не удалось обновить отложенные сообщения".into());
    }
    let info = rows(&response)
        .iter()
        .filter_map(|raw| {
            let e::Message::Message(m) = raw else {
                return None;
            };
            let key = Id::remote(m.id)?.display();
            Some((
                key,
                Info {
                    repeat: m.schedule_repeat_period,
                    processing: m.video_processing_pending,
                    rich: m.rich_message.is_some(),
                    silent: m.silent,
                    paid: m.paid_suggested_post_stars
                        || m.paid_suggested_post_ton
                        || m.paid_message_stars.unwrap_or(0) > 0,
                },
            ))
        })
        .collect();
    let (mut history, _) = saved::convert_thread_page(client, peer, response, false);
    history.messages.retain_mut(|m| {
        let Some(id) = Id::remote(m.id) else {
            return false;
        };
        m.id = id.display();
        true
    });
    history.messages.sort_by_key(|m| (m.timestamp, -m.id));
    history.media.retain_mut(|(n, _)| {
        Id::remote(*n).is_some_and(|id| {
            *n = id.display();
            true
        })
    });
    history.authors.retain_mut(|(_, n)| {
        Id::remote(*n).is_some_and(|id| {
            *n = id.display();
            true
        })
    });
    Ok(Batch { history, info })
}
pub(super) async fn load_item(
    client: &Client,
    peer: PeerRef,
    local: i32,
) -> Result<e::messages::Messages, String> {
    let id = Id::local(local).ok_or("Неверный номер отложенного сообщения")?;
    client
        .invoke(&f::GetScheduledMessages {
            peer: peer.into(),
            id: vec![id.0],
        })
        .await
        .map_err(|e| super::rpc_error(&e))
}
pub(super) async fn media(
    client: &Client,
    peer: PeerRef,
    local: i32,
) -> Result<Option<grammers_client::media::Media>, String> {
    let result = load_item(client, peer, local).await?;
    Ok(rows(&result).iter().find_map(|m| match m {
        e::Message::Message(m) if m.id.checked_neg() == Some(local) => m
            .media
            .clone()
            .and_then(grammers_client::media::Media::from_raw),
        _ => None,
    }))
}
pub(super) async fn run(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    target: Target,
    change: Change,
) -> Result<Option<Batch>, String> {
    let peer = super::story_peer(session, cached, target.chat)
        .await
        .map_err(|_| "Чат недоступен".to_string())?;
    match change {
        Change::Read => {
            let result = client
                .invoke(&f::GetScheduledHistory {
                    peer: peer.into(),
                    hash: 0,
                })
                .await
                .map_err(|e| super::rpc_error(&e))?;
            return parse(client, peer, result).map(Some);
        }
        Change::Now(ids) => {
            client
                .invoke(&f::SendScheduledMessages {
                    peer: peer.into(),
                    id: group(&ids)?,
                })
                .await
                .map_err(|e| super::rpc_error(&e))?;
        }
        Change::Delete(ids) => {
            client
                .invoke(&f::DeleteScheduledMessages {
                    peer: peer.into(),
                    id: group(&ids)?,
                })
                .await
                .map_err(|e| super::rpc_error(&e))?;
        }
        Change::Edit { id, date, text } => {
            let item = load_item(client, peer, id.display()).await?;
            let Some(m) = rows(&item).iter().find_map(|m| match m {
                e::Message::Message(m) if m.id == id.0 => Some(m),
                _ => None,
            }) else {
                return Err("Отложенное сообщение уже отправлено или удалено.".into());
            };
            date.verify()?;
            let request = edit(peer.into(), id, date, text, m.invert_media);
            client
                .invoke(&request)
                .await
                .map_err(|e| super::rpc_error(&e))?;
        }
        Change::Post { date, topic, body, author } => {
            let send_as = super::channel_tools::send_as::input(
                author, target.account, target.generation, target.chat, false)?;
            post(client, peer, date, topic, send_as, *body).await?;
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduled_remote_id_never_accepts_regular_history() {
        assert_eq!(Id::local(7), None);
        assert_eq!(Id::local(0), None);
        assert_eq!(Id::local(i32::MIN), None);
        assert_eq!(Id::remote(7).unwrap().display(), -7);
        assert!(group(&[]).is_err());
        assert_eq!(group(&[Id(2), Id(1), Id(2)]).unwrap(), vec![2, 1]);
    }
    #[test]
    fn scheduled_requests_are_dated_and_do_not_clear_or_charge() {
        let date = Date {
            at: 2_000_000_000,
            repeat: Some(86400),
            silent: true,
        };
        let input = e::InputPeer::PeerSelf;
        let text = TextWithEntities::plain("Привет");
        let request = text_input(input.clone(), None, text.clone(), date, true);
        assert_eq!(request.schedule_date, Some(date.at));
        assert!(
            request.no_webpage
                && request.silent
                && !request.clear_draft
                && request.allow_paid_stars.is_none()
        );
        assert_eq!(request.schedule_repeat_period, date.repeat);
        let attachment = media_input(input.clone(), None, e::InputMedia::Empty, text, date, false);
        assert!(!attachment.clear_draft && attachment.allow_paid_stars.is_none());
        assert_eq!(attachment.schedule_date, Some(date.at));
        let edited = edit(input, Id::local(-8).unwrap(), date, None, true);
        assert!(edited.message.is_none() && edited.media.is_none() && edited.invert_media);
        assert_eq!(edited.schedule_date, Some(date.at));
        assert_eq!(edited.id, 8);
        assert!(!date.valid(2_000_000_001));
        assert!(!Date { at: ONLINE, ..date }.valid(1_900_000_000));
    }
}
