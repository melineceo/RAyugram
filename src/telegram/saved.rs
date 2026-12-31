use crate::text::entities::TextWithEntities;
use grammers_client::{
    Client,
    media::Media,
    peer::{Peer, User},
};
use grammers_tl_types as tl;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    pub date: i32,
    pub message: i32,
    pub peer: tl::enums::InputPeer,
}
#[derive(Clone, Debug)]
pub struct Source {
    pub avatar_peer: Option<Peer>,
    pub deleted: bool,
    pub id: i64,
    pub title: String,
    pub peer: tl::enums::InputPeer,
    pub pinned: bool,
    pub top_message: i32,
    pub unread: bool,
    pub short_title: Option<String>,
    pub preview: String,
    pub date: i32,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub id: i32,
    pub date: i32,
    pub sender: Option<String>,
    pub body: TextWithEntities,
    pub media: Option<String>,
    pub attachment: Option<crate::model::MediaPreview>,
    pub raw_media: Option<Media>,
    pub thumbnail: Option<crate::model::ChatPreviewThumbnail>,
}
#[derive(Clone, Debug)]
pub enum Request {
    Sources(Option<Cursor>),
    History {
        source: i64,
        peer: tl::enums::InputPeer,
        before: i32,
    },
}
#[derive(Clone, Debug)]
pub enum Page {
    Sources {
        rows: Vec<Source>,
        next: Option<Cursor>,
    },
    History {
        source: i64,
        rows: Vec<Item>,
        next: Option<i32>,
    },
}

impl Source {
    // An inputPeer*FromMessage is scoped to that message. It must not
    // replace the full authorization of an existing dialog in the cache.
    pub(super) fn direct_reference(&self) -> Option<grammers_session::types::PeerRef> {
        use tl::enums::InputPeer;
        let reference = match &self.peer {
            InputPeer::User(user) if user.access_hash != 0 => grammers_session::types::PeerRef::from(user),
            InputPeer::Channel(channel) if channel.access_hash != 0 => grammers_session::types::PeerRef::from(channel),
            _ => return None,
        };
        (reference.id.bot_api_dialog_id() == Some(self.id)).then_some(reference)
    }
}

pub(super) fn peer_map(
    client: &Client,
    users: Vec<tl::enums::User>,
    chats: Vec<tl::enums::Chat>,
) -> HashMap<i64, Peer> {
    users
        .into_iter()
        .map(|u| Peer::User(User::from_raw(client, u)))
        .chain(chats.into_iter().map(|c| Peer::from_raw(client, c)))
        .filter_map(|p| Some((p.id().bot_api_dialog_id()?, p)))
        .collect()
}
fn title(peer: &Peer) -> Option<String> {
    match peer {
        Peer::User(u) => Some(u.full_name()),
        other => other.name().map(str::to_owned),
    }
}
fn input_peer(raw: &tl::enums::Peer, account: i64, top: i32) -> tl::enums::InputPeer {
    let context = tl::enums::InputPeer::PeerSelf;
    match raw {
        tl::enums::Peer::User(p) if p.user_id == account => context,
        tl::enums::Peer::User(p) => tl::types::InputPeerUserFromMessage {
            user_id: p.user_id,
            msg_id: top,
            peer: context,
        }
        .into(),
        tl::enums::Peer::Channel(p) => tl::types::InputPeerChannelFromMessage {
            channel_id: p.channel_id,
            msg_id: top,
            peer: context,
        }
        .into(),
        tl::enums::Peer::Chat(p) => tl::types::InputPeerChat { chat_id: p.chat_id }.into(),
    }
}

pub type DirectSources = Result<(Vec<Source>, Option<Cursor>, usize), String>;

pub(super) fn direct_reply(topic:tl::enums::InputPeer,reply:Option<i32>)->tl::enums::InputReplyTo{
    match reply {
        Some(id) => tl::types::InputReplyToMessage {
            reply_to_msg_id: id,
            top_msg_id: None,
            reply_to_peer_id: None,
            quote_text: None,
            quote_entities: None,
            quote_offset: None,
            monoforum_peer_id: Some(topic),
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
        .into(),
        None => tl::types::InputReplyToMonoForum {
            monoforum_peer_id: topic,
        }
        .into(),
    }
}

pub(crate) async fn send_direct_text(
    client: &Client,
    parent: grammers_session::types::PeerRef,
    chat:i64,
    topic: tl::enums::InputPeer,
    formatted: crate::text::entities::TextWithEntities,
    reply: Option<i32>,
    details: Option<super::reply::Details>,
    schedule: Option<std::time::SystemTime>,
    silent: bool,
    preview: Option<super::web_page::Selection>,
    repeat: Option<i32>,
) -> Result<Option<grammers_client::message::Message>, String> {
    let mut reply_to=Some(direct_reply(topic,reply));
    super::reply::Details::apply(details.as_ref(),chat,&mut reply_to)?;
    send_thread_text_with_repeat(client, parent, formatted, reply_to, schedule, silent, preview,repeat,None).await
}

pub(super) async fn send_thread_text_with_repeat(
    client: &Client,
    parent: grammers_session::types::PeerRef,
    formatted: crate::text::entities::TextWithEntities,
    reply_to: Option<tl::enums::InputReplyTo>,
    schedule: Option<std::time::SystemTime>,
    silent: bool,
    preview: Option<super::web_page::Selection>,
    schedule_repeat_period: Option<i32>,
    send_as: Option<tl::enums::InputPeer>,
) -> Result<Option<grammers_client::message::Message>, String> {
    let entities = super::entities::to_tl(&formatted);
    let scheduled = schedule
        .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|date| i32::try_from(date.as_secs()).ok());
    let random_id = uuid::Uuid::new_v4().as_u64_pair().1 as i64;
    if let Some((media,invert_media)) = preview.as_ref().and_then(super::web_page::Selection::media) {
        let updates = client.invoke(&tl::functions::messages::SendMedia {
            peer:parent.into(), reply_to, media, message:formatted.text,
            random_id, entities, silent, schedule_date:scheduled, background:false,
            clear_draft:true, reply_markup:None, schedule_repeat_period,
            send_as, noforwards:false, update_stickersets_order:false,
            invert_media,quick_reply_shortcut:None,effect:None,allow_paid_floodskip:false,
            allow_paid_stars:None,suggested_post:None
        }).await.map_err(|error|super::rpc_error(&error))?;
        // Scheduled ids use a separate namespace; never fetch them from normal history.
        if scheduled.is_some() { return Ok(None); }
        return sent_from_updates(client,parent,updates,random_id).await;
    }
    let mut request=text_request(parent.into(),reply_to,formatted.text,entities,silent,scheduled,schedule_repeat_period,random_id,true);
    request.send_as = send_as;
    request.no_webpage=matches!(preview,Some(super::web_page::Selection::Disabled));
    let updates = client
        .invoke(&request)
        .await
        .map_err(|error| super::rpc_error(&error))?;
    if scheduled.is_some() { return Ok(None); }
    sent_from_updates(client, parent, updates, random_id).await
}

// A reply from a notification must never clear the chat composer's draft.
pub(super) fn text_request(
    peer:tl::enums::InputPeer,reply_to:Option<tl::enums::InputReplyTo>,message:String,
    entities:Option<Vec<tl::enums::MessageEntity>>, silent:bool,schedule_date:Option<i32>,
    schedule_repeat_period:Option<i32>,random_id:i64,clear_draft:bool,
)->tl::functions::messages::SendMessage{
    tl::functions::messages::SendMessage {
        peer,reply_to,message,entities,silent,schedule_date,schedule_repeat_period,random_id,clear_draft,
        no_webpage:false,background:false,reply_markup:None,send_as:None,noforwards:false,
        update_stickersets_order:false,invert_media:false,quick_reply_shortcut:None,effect:None,
        allow_paid_floodskip:false,allow_paid_stars:None,suggested_post:None,rich_message:None,
    }
}

pub(super) async fn sent_from_updates(
    client: &Client, parent: grammers_session::types::PeerRef, updates: tl::enums::Updates, random_id: i64,
) -> Result<Option<grammers_client::message::Message>, String> {
    use tl::enums::{Update, Updates};
    let list = match updates {
        Updates::Updates(x) => x.updates,
        Updates::Combined(x) => x.updates,
        Updates::UpdateShort(x) => vec![x.update],
        Updates::UpdateShortSentMessage(x) => vec![t_message_id(random_id, x.id)],
        _ => Vec::new(),
    };
    let id = list.into_iter().find_map(|update| match update {
        Update::MessageId(value) if value.random_id == random_id => Some(value.id),
        _ => None,
    });
    if let Some(id) = id {
        return Ok(client
            .get_messages_by_id(parent, &[id])
            .await
            .ok()
            .and_then(|mut rows| rows.pop().flatten()));
    }
    Ok(None)
}

fn t_message_id(random_id: i64, id: i32) -> tl::enums::Update {
    tl::types::UpdateMessageId { random_id, id }.into()
}

pub(crate) async fn direct_sources(
    client: &Client,
    parent: grammers_session::types::PeerRef,
    cursor: Option<Cursor>,
) -> DirectSources {
    let parent = tl::enums::InputPeer::from(parent);
    let req = tl::functions::messages::GetSavedDialogs {
        exclude_pinned: false,
        parent_peer: Some(parent.clone()),
        offset_date: cursor.as_ref().map_or(0, |c| c.date),
        offset_id: cursor.as_ref().map_or(0, |c| c.message),
        offset_peer: cursor
            .as_ref()
            .map_or(tl::enums::InputPeer::Empty, |c| c.peer.clone()),
        limit: if cursor.is_none() { 20 } else { 100 },
        hash: 0,
    };
    let response = client
        .invoke(&req)
        .await
        .map_err(|error| super::rpc_error(&error))?;
    let count = match &response {
        tl::enums::messages::SavedDialogs::Dialogs(value) => value.dialogs.len(),
        tl::enums::messages::SavedDialogs::Slice(value) => value.count.max(0) as usize,
        tl::enums::messages::SavedDialogs::NotModified(_) => 0,
    };
    let (rows, next) = unpack(client, 0, response, false, Some(parent)).await?;
    let next = next.filter(|next| Some(next) != cursor.as_ref());
    Ok((rows, next, count))
}

pub(super) async fn direct_history(
    client: &Client,
    parent: grammers_session::types::PeerRef,
    topic: tl::enums::InputPeer,
    before: Option<i32>,
    mark_read: bool,
) -> Result<(super::LoadedHistory, i32, Option<i32>), grammers_mtsender::InvocationError> {
    let page = client
        .invoke(&tl::functions::messages::GetSavedHistory {
            parent_peer: Some(parent.into()),
            peer: topic.clone(),
            offset_id: before.unwrap_or(0),
            offset_date: 0,
            add_offset: 0,
            limit: super::MESSAGE_PAGE_SIZE as i32,
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let (history, count) = convert_thread_page(client, parent, page, false);
    let mut read = None;
    if mark_read && let Some(last) = history.messages.last() {
        let request = tl::functions::messages::ReadSavedHistory {
            parent_peer: parent.into(),
            peer: topic,
            max_id: last.id,
        };
        match client.invoke(&request).await {
            Ok(true) => read = Some(last.id),
            Ok(false) => {}
            Err(error) => tracing::warn!("Failed to mark direct topic as read: {error}"),
        }
    }
    Ok((history, count, read))
}

pub(super) fn convert_thread_page(
    client: &Client,
    parent: grammers_session::types::PeerRef,
    page: tl::enums::messages::Messages,
    default_sender: bool,
) -> (super::LoadedHistory, i32) {
    use tl::enums::{Message, messages::Messages};
    let (rows, users, chats, mut count) = match page {
        Messages::Messages(value) => {
            let count = value.messages.len() as i32;
            (value.messages, value.users, value.chats, count)
        }
        Messages::Slice(value) => (value.messages, value.users, value.chats, value.count),
        Messages::ChannelMessages(value) => (value.messages, value.users, value.chats, value.count),
        Messages::NotModified(value) => (Vec::new(), Vec::new(), Vec::new(), value.count),
    };
    let peers = peer_map(client, users, chats);
    let protected = parent
        .id
        .bot_api_dialog_id()
        .and_then(|id| peers.get(&id))
        .is_some_and(super::peer_forbids_forward);
    let has_more = rows.len() >= super::MESSAGE_PAGE_SIZE;
    let mut messages = Vec::with_capacity(rows.len());
    let mut media = Vec::new();
    let mut authors = HashMap::new();
    for raw in rows.into_iter().rev() {
        let (sender, outgoing, item) = match &raw {
            Message::Message(message) => (
                message.from_id.as_ref(),
                message.out,
                message.media.clone().and_then(Media::from_raw),
            ),
            Message::Service(message)
                if default_sender && super::forum::hides_service_action(&message.action) =>
            {
                count = count.saturating_sub(1);
                continue;
            }
            Message::Service(message) => (message.from_id.as_ref(), message.out, None),
            Message::Empty(_) => continue,
        };
        let sender = sender.map(super::peer_id).or_else(|| default_sender.then(|| parent.id.bot_api_dialog_id()).flatten());
        let identity = sender.and_then(|id| peers.get(&id));
        let mut converted =
            super::convert_raw_message(&raw, item.as_ref(), identity, sender, outgoing, protected);
        if default_sender && let Message::Service(service) = &raw {
            converted.text = super::forum::service_text(service, &peers);
            converted.formatted = crate::text::entities::TextWithEntities::plain(converted.text.clone());
        }
        if converted.media.is_some()
            && let Some(item) = item
        {
            media.push((converted.id, item));
        }
        if let Some(author) = identity {
            authors.entry(author.id()).or_insert_with(|| (author.clone(), converted.id));
        }
        messages.push(converted);
    }
    (super::LoadedHistory {
        messages,
        media,
        has_more,
        authors: authors.into_values().collect(),
    }, count)
}
fn saved_item(raw: &tl::enums::Message, peers: &HashMap<i64, Peer>) -> Option<Item> {
    match raw {
        tl::enums::Message::Message(m) => {
            let sender = m
                .fwd_from
                .as_ref()
                .and_then(|tl::enums::MessageFwdHeader::Header(f)| {
                    let (id, name) = if f.saved_from_id.is_some() || f.saved_from_name.is_some() {
                        (&f.saved_from_id, &f.saved_from_name)
                    } else {
                        (&f.from_id, &f.from_name)
                    };
                    id.as_ref()
                        .and_then(|p| peers.get(&super::peer_id(p)))
                        .and_then(title)
                        .or_else(|| name.clone())
                });
            let media = m.media.clone().and_then(Media::from_raw);
            let thumbnail = super::dialog_thumbnail(m.id, media.as_ref());
            let attachment = media.as_ref().and_then(super::media_preview);
            let label = media
                .as_ref()
                .filter(|m| !matches!(m, Media::WebPage(_)))
                .map(|media| super::dialog_attachment(media).0);
            Some(Item {
                id: m.id,
                date: m.date,
                sender,
                body: super::entities::from_tl(
                    &m.message,
                    m.entities.as_deref().unwrap_or_default(),
                ),
                media: label,
                attachment,
                raw_media: media,
                thumbnail,
            })
        }
        tl::enums::Message::Service(m) => Some(Item {
            id: m.id,
            date: m.date,
            sender: None,
            body: TextWithEntities::plain(super::service_text(m)),
            media: None,
            attachment: None,
            raw_media: None,
            thumbnail: None,
        }),
        tl::enums::Message::Empty(_) => None,
    }
}
async fn unpack(
    client: &Client,
    account: i64,
    response: tl::enums::messages::SavedDialogs,
    pinned: bool,
    parent: Option<tl::enums::InputPeer>,
) -> Result<(Vec<Source>, Option<Cursor>), String> {
    use tl::enums::messages::SavedDialogs;
    let (dialogs, messages, users, chats, slice) = match response {
        SavedDialogs::Dialogs(x) => (x.dialogs, x.messages, x.users, x.chats, false),
        SavedDialogs::Slice(x) => (x.dialogs, x.messages, x.users, x.chats, true),
        SavedDialogs::NotModified(_) => {
            return Err("Telegram не вернул запрошенную страницу.".into());
        }
    };
    let peers = peer_map(client, users, chats);
    let by_id = messages
        .iter()
        .filter_map(|m| match m {
            tl::enums::Message::Message(m) => Some((m.id, m)),
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let mut rows = vec![];
    let mut next = None;
    for d in dialogs {
        let (p, top, is_pinned, unread) = match d {
            tl::enums::SavedDialog::Dialog(d) => (d.peer, d.top_message, d.pinned || pinned, false),
            tl::enums::SavedDialog::MonoForumDialog(d) => {
                (d.peer, d.top_message, pinned, d.unread_count > 0 || d.unread_mark)
            }
        };
        next = None;
        let m = by_id.get(&top);
        if m.is_none() && parent.is_none() {
            continue;
        }
        let id = super::peer_id(&p);
        let info = peers.get(&id);
        let deleted = parent.is_some()
            && id != account
            && id != 2666000
            && info.is_none_or(|peer| {
                matches!(peer, Peer::User(user) if
                    matches!(&user.raw, tl::enums::User::Empty(_)) ||
                    matches!(&user.raw, tl::enums::User::User(raw) if raw.deleted))
            });
        let name = match id {
            id if id == account => "Мои заметки".into(),
            2666000 => "Скрытый автор".into(),
            _ if deleted => "Удалённый аккаунт".into(),
            _ => info.and_then(title).unwrap_or_else(|| id.to_string()),
        };
        let fallback_peer = || {
            let Some(context) = parent.clone() else {
                return input_peer(&p, account, top);
            };
            match &p {
                tl::enums::Peer::User(user) => tl::types::InputPeerUserFromMessage {
                    user_id: user.user_id,
                    msg_id: top,
                    peer: context,
                }
                .into(),
                tl::enums::Peer::Channel(channel) => tl::types::InputPeerChannelFromMessage {
                    channel_id: channel.channel_id,
                    msg_id: top,
                    peer: context,
                }
                .into(),
                tl::enums::Peer::Chat(chat) => tl::types::InputPeerChat {
                    chat_id: chat.chat_id,
                }
                .into(),
            }
        };
        let peer = if account != 0 && id == account {
            tl::enums::InputPeer::PeerSelf
        } else if let Some(info) = info {
            info.to_ref()
                .await
                .map_err(|e| e.to_string())?
                .map(Into::into)
                .unwrap_or_else(fallback_peer)
        } else {
            fallback_peer()
        };
        let preview = m.map_or_else(String::new, |m| {
            if m.message.is_empty() {
                m.media
                    .clone()
                    .and_then(Media::from_raw)
                    .as_ref()
                    .map(|media| super::dialog_attachment(media).0)
                    .unwrap_or_default()
            } else {
                super::preview::line(m).0
            }
        });
        let date = m.map_or(0, |m| m.date);
        next = Some(Cursor {
            date,
            message: top,
            peer: peer.clone(),
        });
        rows.push(Source {
            avatar_peer: info.cloned(),
            deleted,
            id,
            title: name,
            peer,
            pinned: is_pinned,
            top_message: top,
            unread,
            short_title: match info {
                Some(Peer::User(user)) if !deleted && parent.is_some() => user
                    .first_name()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                _ => None,
            },
            preview,
            date,
        });
    }
    Ok((rows, if slice { next } else { None }))
}
pub async fn run(client: &Client, account: i64, request: Request) -> Result<Page, String> {
    match request {
        Request::Sources(cursor) => {
            let first = cursor.is_none();
            let req = tl::functions::messages::GetSavedDialogs {
                exclude_pinned: true,
                parent_peer: None,
                offset_date: cursor.as_ref().map_or(0, |c| c.date),
                offset_id: cursor.as_ref().map_or(0, |c| c.message),
                offset_peer: cursor
                    .as_ref()
                    .map_or(tl::enums::InputPeer::Empty, |c| c.peer.clone()),
                limit: if first { 20 } else { 100 },
                hash: 0,
            };
            let (mut pinned, regular) = if first {
                let (a, b) = tokio::join!(
                    client.invoke(&tl::functions::messages::GetPinnedSavedDialogs {}),
                    client.invoke(&req)
                );
                (
                    unpack(
                        client,
                        account,
                        a.map_err(|e| super::rpc_error(&e))?,
                        true,
                        None,
                    )
                    .await?
                    .0,
                    b,
                )
            } else {
                (vec![], client.invoke(&req).await)
            };
            let (rows, next) = unpack(
                client,
                account,
                regular.map_err(|e| super::rpc_error(&e))?,
                false,
                None,
            )
            .await?;
            pinned.extend(rows);
            let next = next.filter(|c| {
                Some(c) != cursor.as_ref() && cursor.as_ref().is_none_or(|prev| c.date <= prev.date)
            });
            Ok(Page::Sources { rows: pinned, next })
        }
        Request::History {
            source,
            peer,
            before,
        } => {
            use tl::enums::messages::Messages;
            let result = client
                .invoke(&tl::functions::messages::GetSavedHistory {
                    parent_peer: None,
                    peer,
                    offset_id: before,
                    offset_date: 0,
                    add_offset: 0,
                    limit: 50,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                })
                .await
                .map_err(|e| super::rpc_error(&e))?;
            let (messages, users, chats, slice) = match result {
                Messages::Messages(x) => (x.messages, x.users, x.chats, false),
                Messages::Slice(x) => (x.messages, x.users, x.chats, true),
                Messages::ChannelMessages(x) => (x.messages, x.users, x.chats, true),
                Messages::NotModified(_) => {
                    return Err("Telegram не вернул историю источника.".into());
                }
            };
            let peers = peer_map(client, users, chats);
            let next = messages
                .iter()
                .map(|m| m.id())
                .filter(|id| *id > 0 && (before == 0 || *id < before))
                .min()
                .filter(|_| slice);
            let rows = messages
                .iter()
                .filter_map(|m| saved_item(m, &peers))
                .collect();
            Ok(Page::History { source, rows, next })
        }
    }
}
