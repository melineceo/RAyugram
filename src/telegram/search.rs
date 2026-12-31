use std::collections::HashMap;

use grammers_client::{Client, peer::Peer};
use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

pub const TOP_PEERS_LIMIT: i32 = 64;
// Dialogs::Widget::kSearchPerPage for SearchGlobal, Search and SearchPosts.
const PAGE_SIZE: i32 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Chats,
    Channels,
    Apps,
    Posts,
    Archive,
    Pinned,
    Discussion { root: i32, author: Option<PeerRef> },
    Photos,
    Videos,
    Links,
    Files,
    Music,
    Voice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub scope: Scope,
    pub chat: Option<i64>,
    pub query: String,
    pub chat_type: ChatType,
    pub include_archived: bool,
    pub saved_tag: Option<Vec<crate::reactions::model::ReactionId>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChatType {
    #[default]
    All,
    Private,
    Groups,
    Channels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cursor {
    Messages { rate: i32, peer: PeerRef, id: i32 },
    Apps(String),
}

#[derive(Clone, Debug, Default)]
pub struct MessageHit {
    pub chat_id: i64,
    pub outgoing: bool,
    pub style: crate::model::ChatPreviewText,
    pub thumbnail: Option<crate::model::ChatPreviewThumbnail>,
    pub prefix: Option<String>,
    pub display_from: Option<i64>,
    pub hidden_from: Option<String>,
    pub highlights: Vec<std::ops::Range<usize>>,
    pub quote_end: Option<usize>,
    pub id: i32,
    pub timestamp: i64,
    pub preview: String,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub peers: HashMap<i64, Peer>,
    pub contacts_loaded: bool,
    pub my_chats: Vec<i64>,
    pub found_chats: Vec<i64>,
    pub messages: Vec<MessageHit>,
    pub message_count: Option<i32>,
    pub next: Option<Cursor>,
    pub notice: Option<String>,
}

#[derive(Default)]
pub struct SearchState {
    pub request: Option<Request>,
    pub pending: Option<u64>,
    pub page: Page,
    pub error: Option<String>,
    pub loading_more: bool,
}

impl SearchState {
    // Restricting message type or folder doesn't affect contacts.search.
    // Keep just the peer rows for this exact query while the messages reload.
    pub fn restart(&mut self, request: Option<Request>) {
        let reuse = self.page.contacts_loaded && self.request.as_ref().zip(request.as_ref())
            .is_some_and(|(a, b)| {
                a.scope == Scope::Chats && b.scope == Scope::Chats
                    && a.chat.is_none() && b.chat.is_none()
                    && !a.query.is_empty() && a.query == b.query && a.saved_tag == b.saved_tag
            });
        let mut page = Page::default();
        if reuse {
            page.contacts_loaded = true;
            page.my_chats = std::mem::take(&mut self.page.my_chats);
            page.found_chats = std::mem::take(&mut self.page.found_chats);
            for id in page.my_chats.iter().chain(&page.found_chats) {
                if let Some(peer) = self.page.peers.remove(id) {
                    page.peers.insert(*id, peer);
                }
            }
        }
        *self = Self { request, page, ..Self::default() };
    }

    pub fn finish(&mut self, id: u64, result: Result<Page, String>) {
        if self.pending != Some(id) {
            return;
        }
        self.pending = None;
        match result {
            Ok(mut page) if self.loading_more => {
                let mut ids: std::collections::HashSet<_> = self
                    .page
                    .messages
                    .iter()
                    .map(|hit| (hit.chat_id, hit.id))
                    .collect();
                self.page.messages.extend(
                    page.messages
                        .drain(..)
                        .filter(|hit| ids.insert((hit.chat_id, hit.id))),
                );
                self.page.peers.extend(page.peers);
                for chat in page.found_chats {
                    if !self.page.found_chats.contains(&chat) {
                        self.page.found_chats.push(chat);
                    }
                }
                self.page.next = page.next;
                self.page.message_count = page.message_count.or(self.page.message_count);
                self.page.notice = page.notice;
            }
            Ok(mut page) if self.page.contacts_loaded && !page.contacts_loaded => {
                page.contacts_loaded = true;
                page.my_chats = std::mem::take(&mut self.page.my_chats);
                page.found_chats = std::mem::take(&mut self.page.found_chats);
                for (id, peer) in self.page.peers.drain() {
                    page.peers.entry(id).or_insert(peer);
                }
                self.page = page;
            }
            Ok(page) => self.page = page,
            Err(error) => self.error = Some(error),
        }
        self.loading_more = false;
    }
}

impl Scope {
    fn filter(self) -> tl::enums::MessagesFilter {
        use tl::enums::MessagesFilter::*;
        match self {
            Self::Pinned => InputMessagesFilterPinned,
            Self::Photos => InputMessagesFilterPhotos,
            Self::Videos => InputMessagesFilterVideo,
            Self::Links => InputMessagesFilterUrl,
            Self::Files => InputMessagesFilterDocument,
            Self::Music => InputMessagesFilterMusic,
            Self::Voice => InputMessagesFilterRoundVoice,
            _ => InputMessagesFilterEmpty,
        }
    }
}

pub async fn fetch(
    client: &Client,
    request: &Request,
    cursor: Option<&Cursor>,
    peer: Option<PeerRef>,
    contacts_loaded: bool,
) -> Result<Page, InvocationError> {
    if request.chat.is_some() {
        let Some(peer) = peer else {
            return Ok(Page {
                notice: Some("Чат недоступен".into()),
                ..Default::default()
            });
        };
        return search_messages(client, request, cursor, Some(peer)).await;
    }
    let query = request.query.as_str();
    match request.scope {
        Scope::Channels if query.is_empty() => {
            let response = client
                .invoke(&tl::functions::channels::GetChannelRecommendations { channel: None })
                .await?;
            let chats = match response {
                tl::enums::messages::Chats::Chats(result) => result.chats,
                tl::enums::messages::Chats::Slice(result) => result.chats,
            };
            Ok(discovered_chats(
                chats.into_iter().map(|chat| Peer::from_raw(client, chat)),
            ))
        }
        Scope::Apps if query.is_empty() => {
            let offset = match cursor {
                Some(Cursor::Apps(offset)) => offset.clone(),
                _ => String::new(),
            };
            let popular = tl::functions::bots::GetPopularAppBots {
                offset: offset.clone(),
                limit: PAGE_SIZE,
            };
            let tl::enums::bots::PopularAppBots::Bots(result) = client.invoke(&popular).await?;
            let mut page = discovered_chats(
                result
                    .users
                    .into_iter()
                    .map(|user| Peer::User(grammers_client::peer::User::from_raw(client, user))),
            );
            page.next = result
                .next_offset
                .filter(|next| !next.is_empty() && *next != offset)
                .map(Cursor::Apps);
            if cursor.is_none()
                && let Ok(recent) =
                    load_top_category(client, tl::enums::TopPeerCategory::BotsApp).await
            {
                for entry in recent {
                    if !matches!(&entry.avatar_peer, Peer::User(user) if user.is_bot() && !user.deleted()) {
                        continue;
                    }
                    page.my_chats.push(entry.chat_id);
                    page.peers.insert(entry.chat_id, entry.avatar_peer);
                }
            }
            Ok(page)
        }
        Scope::Channels | Scope::Apps => search_peers(client, request).await,
        Scope::Chats if query.is_empty() => Ok(Page::default()),
        Scope::Chats if cursor.is_none() && !contacts_loaded => {
            let (peer_result, message_result) = tokio::join!(
                search_peers(client, request),
                search_messages(client, request, cursor, None),
            );
            match (peer_result, message_result) {
                (Ok(mut peers), Ok(messages)) => {
                    peers.peers.extend(messages.peers);
                    peers.messages = messages.messages;
                    peers.message_count = messages.message_count;
                    peers.next = messages.next;
                    Ok(peers)
                }
                (Ok(page), Err(_)) | (Err(_), Ok(page)) => Ok(page),
                (Err(error), Err(_)) => Err(error),
            }
        }
        Scope::Posts if query.is_empty() => Ok(Page::default()),
        _ => search_messages(client, request, cursor, None).await,
    }
}

pub(super) async fn search_peers(client: &Client, request: &Request) -> Result<Page, InvocationError> {
    // Api::PeerSearch / config.h. Hashtags search posts, not contacts.
    if request.scope==Scope::Chats && request.query.starts_with(['#','$'])
        && !request.query.chars().any(char::is_whitespace) {
        return Ok(Page::default());
    }
    contacts_search(client,request.scope,request.query.clone(),20).await
}

pub(super) async fn contacts_search(client:&Client,scope:Scope,query:String,limit:i32) -> Result<Page, InvocationError> {
    let tl::enums::contacts::Found::Found(result) = client
        .invoke(&tl::functions::contacts::Search {
            broadcasts: scope == Scope::Channels,
            bots: scope == Scope::Apps,
            q: query,
            limit,
        })
        .await?;
    let peers = peer_map(client, result.users, result.chats);
    let ids = |entries: Vec<tl::enums::Peer>| {
        entries.into_iter().filter_map(|peer| {
        let peer = peers.get(&PeerId::from(peer))?;
        if super::migrated_basic_group(peer) || (scope == Scope::Apps
            && !matches!(peer, Peer::User(user) if matches!(&user.raw, tl::enums::User::User(raw) if raw.bot_has_main_app))
        ) {
            return None;
        }
        peer.id().bot_api_dialog_id()
    }).collect()
    };
    let my_chats = ids(result.my_results);
    let found_chats = ids(result.results);
    Ok(Page {
        contacts_loaded: true,
        my_chats,
        found_chats,
        peers: peers
            .into_values()
            .filter_map(|peer| peer.id().bot_api_dialog_id().map(|id| (id, peer)))
            .collect(),
        ..Page::default()
    })
}

fn discovered_chats(peers: impl Iterator<Item = Peer>) -> Page {
    let mut page = Page::default();
    for peer in peers {
        if let Some(id) = peer.id().bot_api_dialog_id() {
            page.found_chats.push(id);
            page.peers.insert(id, peer);
        }
    }
    page
}

async fn search_messages(
    client: &Client,
    request: &Request,
    cursor: Option<&Cursor>,
    chat: Option<PeerRef>,
) -> Result<Page, InvocationError> {
    let (offset_rate, offset_peer, offset_id) = match cursor {
        Some(Cursor::Messages { rate, peer, id }) => (*rate, (*peer).into(), *id),
        _ => (0, tl::enums::InputPeer::Empty, 0),
    };
    let result = if let Some(peer) = chat {
        client
            .invoke(&tl::functions::messages::Search {
                peer: peer.into(),
                q: request.query.clone(),
                filter: request.scope.filter(),
                min_date: 0,
                max_date: 0,
                offset_id,
                add_offset: 0,
                limit: PAGE_SIZE,
                max_id: 0,
                min_id: 0,
                hash: 0,
                from_id: match request.scope { Scope::Discussion { author, .. } => author.map(Into::into), _ => None },
                saved_peer_id: None,
                saved_reaction: request.saved_tag.as_ref().filter(|tags|!tags.is_empty()).map(|tags|tags.iter().map(super::reactions::reaction_to_tl).collect()),
                top_msg_id: match request.scope { Scope::Discussion { root, .. } if root > 0 => Some(root), _ => None },
            })
            .await?
    } else if request.scope == Scope::Posts {
        let hashtag = request
            .query
            .strip_prefix('#')
            .or_else(|| request.query.strip_prefix('$'))
            .filter(|tag| !tag.is_empty() && !tag.chars().any(char::is_whitespace));
        if hashtag.is_none() && cursor.is_none() {
            let tl::enums::SearchPostsFlood::Flood(limit) = client
                .invoke(&tl::functions::channels::CheckSearchPostsFlood {
                    query: Some(request.query.clone()),
                })
                .await?;
            if !limit.query_is_free {
                return Ok(Page {
                    notice: Some(if limit.stars_amount > 0 {
                        "Бесплатные запросы закончились. Этот запрос требует Telegram Stars.".into()
                    } else {
                        "Достигнут лимит поиска публичных постов. Повторите позже.".into()
                    }),
                    ..Page::default()
                });
            }
        }
        client
            .invoke(&tl::functions::channels::SearchPosts {
                hashtag: hashtag.map(str::to_owned),
                query: hashtag.is_none().then(|| request.query.clone()),
                offset_rate,
                offset_peer,
                offset_id,
                limit: PAGE_SIZE,
                allow_paid_stars: None,
            })
            .await?
    } else {
        client
            .invoke(&tl::functions::messages::SearchGlobal {
                broadcasts_only: request.chat_type == ChatType::Channels,
                groups_only: request.chat_type == ChatType::Groups,
                users_only: request.chat_type == ChatType::Private,
                folder_id: if request.scope == Scope::Archive {
                    Some(1)
                } else {
                    (!request.include_archived).then_some(0)
                },
                community: None,
                q: request.query.clone(),
                filter: request.scope.filter(),
                min_date: 0,
                max_date: 0,
                offset_rate,
                offset_peer,
                offset_id,
                limit: PAGE_SIZE,
            })
            .await?
    };
    let scoped_slice = chat.is_some()
        && matches!(
            &result,
            tl::enums::messages::Messages::Slice(_)
                | tl::enums::messages::Messages::ChannelMessages(_)
        );
    let (messages, users, chats, next_rate, count) = match result {
        tl::enums::messages::Messages::Messages(data) => {
            let count = data.messages.len() as i32;
            (data.messages, data.users, data.chats, None, count)
        }
        tl::enums::messages::Messages::Slice(data) => (
            data.messages,
            data.users,
            data.chats,
            data.next_rate,
            data.count,
        ),
        tl::enums::messages::Messages::ChannelMessages(data) => {
            (data.messages, data.users, data.chats, None, data.count)
        }
        tl::enums::messages::Messages::NotModified(_) => return Ok(Page::default()),
    };
    let next_id = messages.last().map(tl::enums::Message::id);
    let mut page = discovered_chats(peer_map(client, users, chats).into_values());
    page.message_count = Some(count);
    page.found_chats.clear();
    page.messages = messages
        .into_iter()
        .filter_map(|raw| message_hit(raw, &page.peers, &request.query, request.chat.is_some()))
        .collect();
    if scoped_slice
        && let (Some(peer), Some(id)) = (chat, next_id)
        && id > 0
        && (offset_id == 0 || id < offset_id)
    {
        page.next = Some(Cursor::Messages { rate: 0, peer, id });
    } else if let (Some(rate), Some(hit)) = (next_rate, page.messages.last())
        && let Some(peer) = page.peers.get(&hit.chat_id)
        && let Some(reference) = peer.to_ref().await?
    {
        let next = Cursor::Messages {
            rate,
            peer: reference,
            id: hit.id,
        };
        if cursor != Some(&next) {
            page.next = Some(next);
        }
    }
    Ok(page)
}

mod excerpt;

fn message_hit(
    message: tl::enums::Message,
    peers: &HashMap<i64, Peer>,
    query: &str,
    scoped: bool,
) -> Option<MessageHit> {
    use tl::enums::Message;
    let (chat_id, sender, outgoing) = match &message {
        Message::Service(m) => (super::peer_id(&m.peer_id), m.from_id.as_ref(), m.out),
        Message::Message(m) => (super::peer_id(&m.peer_id), m.from_id.as_ref(), m.out),
        Message::Empty(_) => return None,
    };
    let sender = sender.map(super::peer_id);
    let mut hit = MessageHit {chat_id, outgoing, id: message.id(), ..Default::default()};
    // Use the same masked text, forward rules, minithumbs and service icons as
    // the dialog list. An access-limited response may omit the source peer.
    if let Some(peer) = peers.get(&chat_id) {
        let mut chat = super::discovery_chat(peer, String::new());
        super::set_dialog_preview(&mut chat, &message, |id| {
            peers.get(&id.bot_api_dialog_id()?)
        });
        hit.outgoing = chat.outgoing;
        hit.timestamp = chat.timestamp;
        hit.style = chat.preview_style;
        hit.thumbnail = chat.preview_thumbnail;
        hit.prefix = chat.preview_sender;
        hit.preview = chat.preview;
        hit.display_from = chat.preview_sender_id;
        if chat.kind == crate::model::ChatKind::Saved && hit.display_from.is_none() {
            hit.hidden_from = hit.prefix.clone();
        }
        if chat.broadcast && hit.display_from.is_none() {
            // An unsigned broadcast doesn't expose the post's author.
            hit.display_from = Some(chat_id);
        }
        if scoped && !chat.broadcast {
            hit.prefix = None;
        }
    } else {
        match &message {
            Message::Message(m) => {
                (hit.preview, hit.style) = super::preview::line(m);
                hit.timestamp = i64::from(m.date);
            }
            Message::Service(m) => {
                hit.preview = super::forum::service_text(m, peers);
                hit.style.service = true;
                hit.timestamp = i64::from(m.date);
            }
            Message::Empty(_) => return None,
        }
    }
    hit.display_from = hit.display_from.or(sender);
    excerpt::prepare(&mut hit, query, || {
        let reply = super::reply_to(&message)?;
        let text = reply.quote_text?;
        Some(super::preview::quote(&text, &reply.quote_entities))
    });
    Some(hit)
}

#[derive(Clone, Debug)]
pub struct TopPeerEntry {
    pub chat_id: i64,
    pub title: String,
    pub avatar_peer: Peer,
}

pub async fn load_top_peers(client: &Client) -> Result<Vec<TopPeerEntry>, InvocationError> {
    load_top_category(client, tl::enums::TopPeerCategory::Correspondents).await
}

pub(super) fn top_request(category:tl::enums::TopPeerCategory)->tl::functions::contacts::GetTopPeers {
    tl::functions::contacts::GetTopPeers {
    correspondents: category == tl::enums::TopPeerCategory::Correspondents,
    bots_pm: false,
    bots_inline: false,
    phone_calls: false,
    forward_users: false,
    forward_chats: false,
    groups: false,
    channels: false,
    bots_app: category == tl::enums::TopPeerCategory::BotsApp,
    bots_guestchat: false,
    offset: 0,
    limit: TOP_PEERS_LIMIT,
    hash: 0,
}
}

async fn load_top_category(
    client: &Client,
    category: tl::enums::TopPeerCategory,
) -> Result<Vec<TopPeerEntry>, InvocationError> {
    let response = client
        .invoke(&top_request(category.clone()))
        .await?;
    let tl::enums::contacts::TopPeers::Peers(response) = response else {
        return Ok(Vec::new());
    };
    let peers = peer_map(client, response.users, response.chats);
    let mut entries = Vec::new();
    for section in response.categories {
        let tl::enums::TopPeerCategoryPeers::Peers(section) = section;
        if section.category != category {
            continue;
        }
        for top in section.peers {
            let tl::enums::TopPeer::Peer(top) = top;
            let peer_id = PeerId::from(top.peer);
            let Some(chat_id) = peer_id.bot_api_dialog_id() else {
                continue;
            };
            let Some(peer) = peers.get(&peer_id).cloned() else {
                continue;
            };
            let title = match &peer {
                Peer::User(user) if user.is_self() => "Избранное".to_owned(),
                _ => short_name(&peer),
            };
            entries.push(TopPeerEntry {
                chat_id,
                title,
                avatar_peer: peer,
            });
        }
    }
    Ok(entries)
}

fn peer_map(
    client: &Client,
    users: Vec<tl::enums::User>,
    chats: Vec<tl::enums::Chat>,
) -> HashMap<PeerId, Peer> {
    users
        .into_iter()
        .map(|user| {
            let peer = Peer::User(grammers_client::peer::User::from_raw(client, user));
            (peer.id(), peer)
        })
        .chain(chats.into_iter().map(|chat| {
            let peer = Peer::from_raw(client, chat);
            (peer.id(), peer)
        }))
        .collect()
}

pub(crate) fn short_name(peer: &Peer) -> String {
    match peer {
        Peer::User(user) => user
            .first_name()
            .filter(|name| !name.is_empty())
            .or_else(|| user.last_name())
            .unwrap_or_default()
            .to_owned(),
        _ => peer.name().unwrap_or_default().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(chat_id: i64, id: i32) -> MessageHit {
        MessageHit {
            chat_id,
            outgoing: false,
            id,
            ..Default::default()
        }
    }

    #[test]
    fn search_discards_stale_results_and_deduplicates_pages_per_peer() {
        let mut state = SearchState {
            pending: Some(2),
            page: Page {
                messages: vec![hit(10, 1)],
                ..Page::default()
            },
            loading_more: true,
            ..SearchState::default()
        };
        state.finish(1, Err("stale result".into()));
        assert_eq!(state.pending, Some(2));
        assert!(state.error.is_none());
        state.finish(
            2,
            Ok(Page {
                messages: vec![hit(10, 1), hit(20, 1), hit(10, 2)],
                ..Page::default()
            }),
        );
        assert_eq!(state.pending, None);
        assert!(!state.loading_more);
        assert_eq!(
            state
                .page
                .messages
                .iter()
                .map(|hit| (hit.chat_id, hit.id))
                .collect::<Vec<_>>(),
            vec![(10, 1), (20, 1), (10, 2)],
        );
    }

    #[test]
    fn chat_type_reuses_only_contacts_for_the_same_query() {
        let mut q = Request {
            scope: Scope::Chats,
            chat: None,
            query: "example".into(),
            chat_type: ChatType::All,
            include_archived: true,
            saved_tag: None,
        };
        let mut state = SearchState::default();
        state.restart(Some(q.clone()));
        state.pending = Some(1);
        state.finish(1, Ok(Page {
            contacts_loaded: true, my_chats: vec![11], found_chats: vec![12],
            messages: vec![hit(10, 1)], message_count: Some(99),
            ..Default::default()
        }));
        q.chat_type = ChatType::Groups;
        state.restart(Some(q.clone()));
        assert!(state.page.contacts_loaded && state.page.messages.is_empty());
        assert_eq!(state.page.message_count, None);
        state.pending = Some(2);
        state.finish(1, Ok(Page::default()));
        state.finish(2, Ok(Page { messages: vec![hit(20, 1)], ..Default::default() }));
        assert_eq!(state.page.messages[0].chat_id, 20);
        assert_eq!(state.page.my_chats, [11]);
        assert_eq!(state.page.found_chats, [12]);
        for changed in [
            Request { query: "different".into(), ..q.clone() },
            Request { scope: Scope::Archive, ..q.clone() },
            Request { chat: Some(20), ..q.clone() },
        ] {
            state.request = Some(q.clone());
            state.page.contacts_loaded = true;
            state.restart(Some(changed));
            assert!(!state.page.contacts_loaded);
            assert!(state.page.my_chats.is_empty() && state.page.found_chats.is_empty());
        }
    }

    #[test]
    fn music_and_voice_use_distinct_server_filters() {
        use tl::enums::MessagesFilter::*;
        assert_eq!(Scope::Pinned.filter(), InputMessagesFilterPinned);
        assert_eq!(Scope::Music.filter(), InputMessagesFilterMusic);
        assert_eq!(Scope::Voice.filter(), InputMessagesFilterRoundVoice);
        assert_eq!(Scope::Links.filter(), InputMessagesFilterUrl);
        assert_eq!(Scope::Files.filter(), InputMessagesFilterDocument);
        assert_eq!(Scope::Photos.filter(), InputMessagesFilterPhotos);
        assert_eq!(Scope::Videos.filter(), InputMessagesFilterVideo);
    }
}
