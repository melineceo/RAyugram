use grammers_client::Client;
use grammers_client::peer::{Peer, User};
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions::messages as f, types as t};
use std::collections::HashMap;

pub const GENERAL: i32 = 1;
#[derive(Clone, Copy, Debug)]
pub enum HistoryOffset {
    Latest,
    Before(i32),
    After(i32),
    Around(i32),
}
// Data::Forum::requestTopics and Dialogs::Widget use separate limits.
fn topics_page_size(search: bool, offset: Cursor) -> i32 {
    if search {
        50
    } else if offset.date == 0 {
        super::forum_preview::FIRST_PAGE
    } else {
        500
    }
}

#[test]
fn forum_topics_page_sizes_follow_the_list_and_search_paths() {
    let first = Cursor::default();
    let next = Cursor { date: 100, message: 50, topic: 5 };
    assert_eq!(topics_page_size(false, first), 20);
    assert_eq!(topics_page_size(false, next), 500);
    assert_eq!(topics_page_size(true, first), 50);
    assert_eq!(topics_page_size(true, next), 50);
}
pub const ICON_COLORS: [i32; 6] = [0x6fb9f0, 0xffd67e, 0xcb86db, 0x8eee98, 0xff93b2, 0xfb6f5f];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    date: i32,
    message: i32,
    topic: i32,
}

#[derive(Clone, Debug)]
pub struct Topic {
    pub id: i32,
    pub notify: Option<super::settings_notifications::PeerValues>,
    pub(crate) counters: Option<super::forum_preview::TopicState>,
    pub title: String,
    pub icon: Option<super::stickers::Item>,
    pub icon_color: i32,
    pub closed: bool,
    pub pinned: bool,
    pub hidden: bool,
    pub mine: bool,
    pub unread: i32,
    pub date: i32,
    pub preview: String,
    pub preview_sender: Option<String>,
    pub read_outbox: Option<bool>,
}

#[derive(Default)]
struct Preview {
    date: i32,
    text: String,
    sender: Option<String>,
    outgoing: bool,
}

#[derive(Clone, Debug)]
pub struct Page {
    pub topics: Vec<Topic>,
    pub next: Option<Cursor>,
}

pub enum Change {
    Create {
        title: String,
        color: i32,
        icon: Option<i64>,
    },
    Title {
        id: i32,
        title: String,
        icon: Option<i64>,
    },
    Closed {
        id: i32,
        closed: bool,
    },
    Hidden {
        hidden: bool,
    },
    Pinned {
        id: i32,
        pinned: bool,
    },
    Delete {
        id: i32,
    },
}

pub enum Request {
    Community,
    List {
        query: String,
        cursor: Option<Cursor>,
    },
    Topic(i32),
    Icons,
    IconPack {
        id: i64,
        access_hash: i64,
    },
    SearchIcons(IconQuery),
    Edit(Change),
}

#[derive(Clone, Debug)]
pub enum Response {
    Community(Community),
    List(Page),
    Topic(Option<Topic>),
    Icons(IconCatalog),
    IconPack(i64, Vec<IconChoice>),
    IconSearch(IconSearch),
    Edited {
        deleted: Option<i32>,
        created: Option<i32>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct IconCatalog {
    pub defaults: Vec<IconChoice>,
    pub packs: Vec<IconPack>,
    pub groups: Vec<IconGroup>,
}

#[derive(Clone, Debug)]
pub struct IconPack {
    pub set: t::StickerSet,
    pub cover: Option<super::stickers::Item>,
}

#[derive(Clone, Debug)]
pub struct IconGroup {
    pub id: i64,
    pub title: String,
    pub icon: Option<super::stickers::Item>,
    pub emoticons: Vec<String>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct IconQuery {
    pub stickers: bool,
    pub text: String,
    pub emoticon: String,
    pub offset: i32,
}

#[derive(Clone, Debug, Default)]
pub struct IconSearch {
    pub items: Vec<IconChoice>,
    pub packs: Vec<IconPack>,
    pub next: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct IconChoice {
    pub item: super::stickers::Item,
    pub keywords: Vec<String>,
}

async fn topic_icons(
    client: &Client,
    stickerset: e::InputStickerSet,
) -> Result<Vec<IconChoice>, String> {
    let result = client
        .invoke(&f::GetStickerSet {
            stickerset,
            hash: 0,
        })
        .await
        .map_err(|error| super::rpc_error(&error))?;
    let e::messages::StickerSet::Set(result) = result else {
        return Ok(Vec::new());
    };
    let mut keywords = result
        .keywords
        .into_iter()
        .map(|e::StickerKeyword::Keyword(row)| (row.document_id, row.keyword))
        .collect::<HashMap<_, _>>();
    for e::StickerPack::Pack(pack) in result.packs {
        for id in pack.documents {
            keywords.entry(id).or_default().push(pack.emoticon.clone());
        }
    }
    Ok(result
        .documents
        .into_iter()
        .filter_map(super::stickers::Item::from_raw)
        .map(|item| IconChoice {
            keywords: keywords.remove(&item.doc.id()).unwrap_or_default(),
            item,
        })
        .collect())
}

pub(crate) async fn icon_groups(client: &Client) -> Vec<IconGroup> {
    decode_icon_groups(client, client.invoke(&f::GetEmojiGroups { hash: 0 }).await).await
}

pub(crate) async fn sticker_icon_groups(client: &Client) -> Vec<IconGroup> {
    decode_icon_groups(client, client.invoke(&f::GetEmojiStickerGroups { hash: 0 }).await).await
}

pub(crate) async fn status_icon_groups(client: &Client) -> Vec<IconGroup> {
    decode_icon_groups(client, client.invoke(&f::GetEmojiStatusGroups { hash: 0 }).await).await
}

pub(crate) async fn photo_icon_groups(client: &Client) -> Vec<IconGroup> {
    decode_icon_groups(
        client,
        client
            .invoke(&f::GetEmojiProfilePhotoGroups { hash: 0 })
            .await,
    )
    .await
}

async fn decode_icon_groups(
    client: &Client,
    response: Result<e::messages::EmojiGroups, grammers_mtsender::InvocationError>,
) -> Vec<IconGroup> {
    let page = match response {
        Ok(e::messages::EmojiGroups::Groups(page)) => page,
        Ok(_) => return Vec::new(),
        Err(error) => {
            tracing::warn!("Unable to load Telegram emoji groups: {error}");
            return Vec::new();
        }
    };
    let rows: Vec<_> = page
        .groups
        .into_iter()
        .filter_map(|group| match group {
            e::EmojiGroup::Group(group) => {
                Some((group.title, group.icon_emoji_id, group.emoticons))
            }
            e::EmojiGroup::Greeting(group) => {
                Some((group.title, group.icon_emoji_id, group.emoticons))
            }
            e::EmojiGroup::Premium(_) => None,
        })
        .collect();
    let icons = super::forum_preview::icon_documents(client, rows.iter().map(|row| row.1)).await;
    rows.into_iter()
        .map(|(title, id, emoticons)| IconGroup {
            id,
            title,
            icon: icons.get(&id).cloned(),
            emoticons,
        })
        .collect()
}

pub(crate) async fn installed_icon_packs(client:&Client)->Vec<IconPack>{
    try_installed_icon_packs(client).await.unwrap_or_default()
}

pub(crate) async fn try_installed_icon_packs(client: &Client) -> Option<Vec<IconPack>> {
    let e::messages::AllStickers::Stickers(page) =
        client.invoke(&f::GetEmojiStickers { hash: 0 }).await.ok()?
    else {return None;};
    let sets: Vec<_> = page
        .sets
        .into_iter()
        .map(|e::StickerSet::Set(set)| set)
        .filter(|set| !set.archived)
        .collect();
    let mut covers = HashMap::new();
    let ids: Vec<_> = sets
        .iter()
        .filter_map(|set| set.thumb_document_id)
        .collect();
    for batch in ids.chunks(100) {
        covers.extend(super::forum_preview::icon_documents(client, batch.iter().copied()).await);
    }
    Some(sets.into_iter()
        .map(|set| IconPack {
            cover: set
                .thumb_document_id
                .and_then(|id| covers.get(&id).cloned()),
            set,
        })
        .collect())
}

async fn search_icon_packs(client: &Client, query: &IconQuery) -> Vec<IconPack> {
    if query.offset != 0 { return Vec::new(); }
    let result=if query.stickers {
        client.invoke(&f::SearchStickerSets {exclude_featured:false,q:query.text.clone(),hash:0}).await
    }else{
        client.invoke(&f::SearchEmojiStickerSets {exclude_featured:false,q:query.text.clone(),hash:0}).await
    };
    let Ok(e::messages::FoundStickerSets::Sets(page)) = result else {return Vec::new();};
    page.sets.into_iter().map(super::stickers::packs::covered).collect()
}

pub(crate) async fn search_icons(client: &Client, query: IconQuery) -> Result<IconSearch, String> {
    let request = f::SearchStickers {
        emojis: !query.stickers,
        q: query.text.clone(),
        emoticon: query.emoticon.clone(),
        lang_code: vec!["ru".into(), "en".into()],
        offset: query.offset,
        limit: 50,
        hash: 0,
    };
    let (stickers, packs) =
        tokio::join!(client.invoke(&request), search_icon_packs(client, &query),);
    let e::messages::FoundStickers::Stickers(page) =
        stickers.map_err(|error| super::rpc_error(&error))?
    else {
        return Ok(IconSearch {
            packs,
            ..Default::default()
        });
    };
    let items = page
        .stickers
        .into_iter()
        .filter_map(super::stickers::Item::from_raw)
        .map(|item| IconChoice {
            item,
            keywords: Vec::new(),
        })
        .collect();
    Ok(IconSearch {
        items,
        packs,
        next: page.next_offset.filter(|offset| *offset != query.offset),
    })
}

#[derive(Clone, Debug)]
pub struct Community {
    pub about: String,
    pub peers: Vec<LinkedPeer>,
}

#[derive(Clone, Debug)]
pub struct LinkedPeer {
    pub peer: Peer,
    pub joined: bool,
}

pub(super) async fn run(
    client: &Client,
    peer: PeerRef,
    request: Request,
) -> Result<Response, String> {
    match request {
        Request::Community => community(client, peer).await.map(Response::Community),
        Request::List { query, cursor } => {
            let offset = cursor.unwrap_or_default();
            let limit = topics_page_size(!query.is_empty(), offset);
            let response = client
                .invoke(&f::GetForumTopics {
                    peer: peer.into(),
                    q: (!query.is_empty()).then_some(query),
                    offset_date: offset.date,
                    offset_id: offset.message,
                    offset_topic: offset.topic,
                    limit,
                })
                .await
                .map_err(|error| super::rpc_error(&error))?;
            let mut page = unpack(client, response, true).await;
            page.next = page.next.filter(|next| Some(*next) != cursor);
            Ok(Response::List(page))
        }
        Request::Topic(id) => {
            Ok(Response::Topic(by_id(client, peer, vec![id]).await?.pop()))
        }
        Request::Edit(change) => edit(client, peer, change).await,
        Request::Icons => {
            let (defaults, packs, groups) = tokio::join!(
                topic_icons(client, e::InputStickerSet::EmojiDefaultTopicIcons),
                installed_icon_packs(client),
                icon_groups(client),
            );
            Ok(Response::Icons(IconCatalog {
                defaults: defaults?,
                packs,
                groups,
            }))
        }
        Request::IconPack { id, access_hash } => {
            topic_icons(client, t::InputStickerSetId { id, access_hash }.into())
                .await
                .map(|items| Response::IconPack(id, items))
        }
        Request::SearchIcons(query) => search_icons(client, query).await.map(Response::IconSearch),
    }
}

async fn community(client: &Client, peer: PeerRef) -> Result<Community, String> {
    let e::messages::ChatFull::Full(response) = client
        .invoke(&grammers_tl_types::functions::channels::GetFullChannel {
            channel: peer.into(),
        })
        .await
        .map_err(|error| super::rpc_error(&error))?;
    let e::ChatFull::CommunityFull(full) = response.full_chat else {
        return Err("Telegram не вернул данные сообщества".into());
    };
    let peers: HashMap<_, _> = response
        .chats
        .into_iter()
        .map(|chat| Peer::from_raw(client, chat))
        .chain(
            response
                .users
                .into_iter()
                .map(|user| Peer::User(User::from_raw(client, user))),
        )
        .filter_map(|peer| Some((peer.id().bot_api_dialog_id()?, peer)))
        .collect();
    let linked = full
        .linked_peers
        .into_iter()
        .filter_map(|e::CommunityPeer::Peer(linked)| {
            let peer = peers.get(&super::peer_id(&linked.peer))?.clone();
            let joined = match &peer {
                Peer::User(_) => true,
                _ => super::channel_tools::menu_rights(&peer).is_some_and(|rights| rights.joined),
            };
            let viewable = linked.can_view_history || linked.visible == Some(true);
            (joined || viewable).then_some(LinkedPeer { peer, joined })
        })
        .collect();
    Ok(Community {
        about: full.about,
        peers: linked,
    })
}

pub(super) async fn by_id(client: &Client, peer: PeerRef, topics: Vec<i32>) -> Result<Vec<Topic>, String> {
    let response = client
        .invoke(&f::GetForumTopicsById { peer: peer.into(), topics })
        .await
        .map_err(|error| super::rpc_error(&error))?;
    Ok(unpack(client, response, false).await.topics)
}

async fn unpack(client: &Client, response: e::messages::ForumTopics, paginate: bool) -> Page {
    let e::messages::ForumTopics::Topics(response) = response;
    let peers = super::saved::peer_map(client, response.users, response.chats);
    let mut messages = response
        .messages
        .into_iter()
        .filter_map(|message| match message {
            e::Message::Message(message) => {
                let sender_id = message.from_id.as_ref().unwrap_or(&message.peer_id);
                let sender = peers
                    .get(&super::peer_id(sender_id))
                    .and_then(|peer| match peer {
                        Peer::User(user) if user.is_self() => Some("Вы".into()),
                        _ => peer_name(peer),
                    });
                let line = super::preview::line(&message).0;
                let preview = message
                    .media
                    .filter(|_| line.is_empty())
                    .and_then(grammers_client::media::Media::from_raw)
                    .map_or(line, |media| super::dialog_attachment(&media).0);
                Some((
                    message.id,
                    Preview {
                        date: message.date,
                        text: preview,
                        sender,
                        outgoing: message.out,
                    },
                ))
            }
            e::Message::Service(message) => Some((
                message.id,
                Preview {
                    date: message.date,
                    text: service_text(&message, &peers),
                    ..Default::default()
                },
            )),
            e::Message::Empty(_) => None,
        })
        .collect::<HashMap<_, _>>();
    let topics = response
        .topics
        .into_iter()
        .filter_map(|topic| match topic {
            e::ForumTopic::Topic(topic) if !topic.title_missing => Some(topic),
            _ => None,
        })
        .collect::<Vec<_>>();
    let next = if paginate && response.count > topics.len() as i32 {
        topics.last().map(|topic| Cursor {
            date: if response.order_by_create_date {
                topic.date
            } else {
                messages
                    .get(&topic.top_message)
                    .map_or(topic.date, |message| message.date)
            },
            message: topic.top_message,
            topic: topic.id,
        })
    } else {
        None
    };
    let icons = super::forum_preview::icon_documents(
        client,
        topics.iter().filter_map(|topic| topic.icon_emoji_id),
    )
    .await;
    Page {
        next,
        topics: topics
            .into_iter()
            .map(|topic| {
                let preview = messages.remove(&topic.top_message).unwrap_or_default();
                let counters = super::forum_preview::TopicState::from_topic(&topic);
                Topic {
                    id: topic.id,
                    notify: (!topic.short).then(|| super::settings_notifications::PeerValues::parse(&topic.notify_settings)),
                    title: topic.title,
                    icon: topic.icon_emoji_id.and_then(|id| icons.get(&id).cloned()),
                    icon_color: topic.icon_color,
                    closed: topic.closed,
                    pinned: topic.pinned,
                    hidden: topic.hidden,
                    mine: topic.my,
                    unread: counters.map_or(0, |row| row.displayed()),
                    counters,
                    date: if preview.date == 0 {
                        topic.date
                    } else {
                        preview.date
                    },
                    preview: preview.text,
                    preview_sender: preview.sender,
                    read_outbox: preview
                        .outgoing
                        .then_some(topic.read_outbox_max_id >= topic.top_message),
                }
            })
            .collect(),
    }
}

fn peer_name(peer: &Peer) -> Option<String> {
    match peer {
        Peer::User(user) if matches!(&user.raw, e::User::User(raw) if raw.deleted) => {
            Some("Удалённый аккаунт".into())
        }
        Peer::User(user) => Some(user.full_name()).filter(|name| !name.is_empty()),
        other => other.name().map(str::to_owned),
    }
}

pub(super) fn hides_service_action(action: &e::MessageAction) -> bool {
    matches!(
        action,
        e::MessageAction::ChatMigrateTo(_)
            | e::MessageAction::ChannelMigrateFrom(_)
            | e::MessageAction::HistoryClear
    )
}

pub(super) fn service_text(message: &t::MessageService, peers: &HashMap<i64, Peer>) -> String {
    let name = |id| peers.get(&id).and_then(peer_name);
    let author_id = super::service_actor(message).map(super::peer_id);
    let author = author_id.and_then(name);
    match (&message.action, author) {
        (e::MessageAction::ChatAddUser(action), _) if action.users.len() == 1 => {
            if let Some(user) = name(action.users[0]) {
                return format!("{user} теперь в группе");
            }
        }
        (e::MessageAction::ChatJoinedByLink(_), Some(author)) => {
            return format!("{author} вступил(а) в группу по ссылке");
        }
        (e::MessageAction::ChatJoinedByRequest, Some(author)) => {
            return format!("{author} теперь в группе");
        }
        (e::MessageAction::ChatDeleteUser(action), Some(author)) => {
            if author_id == Some(action.user_id) {
                return format!("{author} покинул(а) группу");
            }
            if let Some(user) = name(action.user_id) {
                return format!("{author} удалил(а) {user}");
            }
        }
        (e::MessageAction::TopicEdit(_), author) => {
            let text = super::service_text(message);
            if let Some(name) = author.or_else(|| name(super::peer_id(&message.peer_id))) {
                return format!("{name} {text}");
            }
        }
        _ => {}
    }
    super::service_text_from(message, author_id.and_then(|id| peers.get(&id)))
}

async fn edit(client: &Client, peer: PeerRef, change: Change) -> Result<Response, String> {
    let mut request = f::EditForumTopic {
        peer: peer.into(),
        topic_id: GENERAL,
        title: None,
        icon_emoji_id: None,
        closed: None,
        hidden: None,
    };
    let mut deleted = None;
    let mut created = None;
    match change {
        Change::Create { title, color, icon } => {
            let random_id = uuid::Uuid::new_v4().as_u64_pair().1 as i64;
            let updates = client
                .invoke(&f::CreateForumTopic {
                    title_missing: false,
                    peer: peer.into(),
                    title,
                    icon_color: Some(color),
                    icon_emoji_id: icon,
                    random_id,
                    send_as: None,
                })
                .await
                .map_err(|error| super::rpc_error(&error))?;
            let updates = match updates {
                e::Updates::Updates(value) => value.updates,
                e::Updates::Combined(value) => value.updates,
                _ => Vec::new(),
            };
            created = updates.into_iter().find_map(|update| match update {
                e::Update::MessageId(value) if value.random_id == random_id => Some(value.id),
                _ => None,
            });
        }
        Change::Pinned { id, pinned } => {
            client
                .invoke(&f::UpdatePinnedForumTopic {
                    peer: peer.into(),
                    topic_id: id,
                    pinned,
                })
                .await
                .map_err(|error| super::rpc_error(&error))?;
        }
        Change::Delete { id } => {
            loop {
                let e::messages::AffectedHistory::History(result) = client
                    .invoke(&f::DeleteTopicHistory {
                        peer: peer.into(),
                        top_msg_id: id,
                    })
                    .await
                    .map_err(|error| super::rpc_error(&error))?;
                if result.offset == 0 {
                    break;
                }
            }
            deleted = Some(id);
        }
        change => {
            match change {
                Change::Title { id, title, icon } => {
                    request.topic_id = id;
                    request.title = Some(title);
                    request.icon_emoji_id = icon;
                }
                Change::Closed { id, closed } => {
                    request.topic_id = id;
                    request.closed = Some(closed);
                }
                Change::Hidden { hidden } => request.hidden = Some(hidden),
                _ => unreachable!(),
            }
            client
                .invoke(&request)
                .await
                .map_err(|error| super::rpc_error(&error))?;
        }
    }
    Ok(Response::Edited { deleted, created })
}

pub(super) async fn history(
    client: &Client,
    peer: PeerRef,
    topic: i32,
    offset: HistoryOffset,
    mark_read: bool,
) -> Result<(super::LoadedHistory, i32, Option<i32>), grammers_mtsender::InvocationError> {
    let limit = super::MESSAGE_PAGE_SIZE as i32;
    let (offset_id, add_offset, min_id) = match offset {
        HistoryOffset::Latest => (0, 0, 0),
        HistoryOffset::Before(id) => (id, 0, 0),
        HistoryOffset::After(id) => (id, -limit, id),
        HistoryOffset::Around(id) => (id, -(limit / 2), 0),
    };
    let page = client
        .invoke(&f::GetReplies {
            peer: peer.into(),
            msg_id: topic,
            offset_id,
            offset_date: 0,
            add_offset,
            limit,
            max_id: 0,
            min_id,
            hash: 0,
        })
        .await?;
    let (mut history, count) = super::saved::convert_thread_page(client, peer, page, true);
    let is_regular = topic != GENERAL;
    let before_filter = history.messages.len();
    history.messages.retain(|message| {
        (!is_regular || message.id != topic) && message.forum_topic_id.is_none_or(|id| id == topic)
    });
    let skipped = (before_filter - history.messages.len()) as i32;
    for message in &mut history.messages {
        message.forum_topic_id = Some(topic);
        if is_regular
            && message.reply_to.as_ref().is_some_and(|reply| {
                reply.message_id == topic && reply.peer_id.is_none() && reply.quote_text.is_none()
            })
        {
            message.reply_to = None;
        }
    }
    let confirmed = if mark_read && let Some(last) = history.messages.last() {
        read(client, peer, topic, last.id).await.then_some(last.id)
    } else {
        None
    };
    Ok((history, count.saturating_sub(skipped).max(0), confirmed))
}

pub(super) async fn read(client: &Client, peer: PeerRef, topic: i32, id: i32) -> bool {
    match client
        .invoke(&f::ReadDiscussion {
            peer: peer.into(),
            msg_id: topic,
            read_max_id: id,
        })
        .await
    {
        Ok(confirmed) => confirmed,
        Err(error) => {
            tracing::warn!("Failed to mark forum topic as read: {error}");
            false
        }
    }
}

pub(super) fn message_topic(message: &e::Message) -> Option<i32> {
    let reply = match message {
        e::Message::Message(message) => message.reply_to.as_ref(),
        e::Message::Service(message) => {
            if matches!(message.action, e::MessageAction::TopicCreate(_)) {
                return Some(message.id);
            }
            message.reply_to.as_ref()
        }
        e::Message::Empty(_) => None,
    };
    match reply {
        Some(e::MessageReplyHeader::Header(reply)) if reply.forum_topic => {
            reply.reply_to_top_id.or(reply.reply_to_msg_id)
        }
        _ => None,
    }
}

pub(super) fn reply(topic: i32, reply: Option<i32>) -> Option<e::InputReplyTo> {
    let message = reply.or((topic != GENERAL).then_some(topic))?;
    Some(
        t::InputReplyToMessage {
            reply_to_msg_id: message,
            top_msg_id: (topic != GENERAL && message != topic).then_some(topic),
            reply_to_peer_id: None,
            quote_text: None,
            quote_entities: None,
            quote_offset: None,
            monoforum_peer_id: None,
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
        .into(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn send_media(
    client: &Client,
    peer: PeerRef,
    reply_to: Option<e::InputReplyTo>,
    media: e::InputMedia,
    text: &crate::text::entities::TextWithEntities,
    scheduled: Option<std::time::SystemTime>,
    silent: bool,
    send_as: Option<e::InputPeer>,
) -> Result<Option<grammers_client::message::Message>, String> {
    let schedule_date = scheduled
        .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|date| i32::try_from(date.as_secs()).ok());
    let mut request=media_request(peer,reply_to,media,text,schedule_date,silent);
    request.send_as = send_as;
    send_media_request(client,peer,request).await
}

pub(super) fn media_request(
    peer:PeerRef,reply_to:Option<e::InputReplyTo>,media:e::InputMedia,
    text:&crate::text::entities::TextWithEntities,schedule_date:Option<i32>,silent:bool
)->f::SendMedia{
    let random_id=uuid::Uuid::new_v4().as_u64_pair().1 as i64;
    f::SendMedia {
            silent,
            background: false,
            clear_draft: true,
            noforwards: false,
            update_stickersets_order: false,
            invert_media: false,
            allow_paid_floodskip: false,
            peer: peer.into(),
            reply_to,
            media,
            message: text.text.clone(),
            random_id,
            reply_markup: None,
            entities: super::entities::to_tl(text),
            schedule_date,
            schedule_repeat_period: None,
            send_as: None,
            quick_reply_shortcut: None,
            effect: None,
            allow_paid_stars: None,
            suggested_post: None,
    }
}

pub(super) async fn send_media_request(
    client:&Client,peer:PeerRef,request:f::SendMedia
)->Result<Option<grammers_client::message::Message>, String>{
    let random_id=request.random_id;
    let updates=client.invoke(&request).await.map_err(|error|super::rpc_error(&error))?;
    if request.schedule_date.is_some() {
        return Ok(None);
    }
    super::saved::sent_from_updates(client, peer, updates, random_id).await
}

#[test]
fn builds_reply_targets_for_general_and_forum_threads() {
    assert!(reply(GENERAL, None).is_none());
    let unpack = |target| match target {
        Some(e::InputReplyTo::Message(target)) => (target.reply_to_msg_id, target.top_msg_id),
        _ => panic!("expected an input reply to a message"),
    };
    assert_eq!(unpack(reply(GENERAL, Some(42))), (42, None));
    assert_eq!(unpack(reply(17, None)), (17, None));
    assert_eq!(unpack(reply(17, Some(42))), (42, Some(17)));
}
