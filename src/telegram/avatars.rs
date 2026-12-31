use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use grammers_client::{
    Client,
    media::{ChatPhoto, Downloadable},
    peer::Peer,
};
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;
use tokio::{sync::Semaphore, task::JoinSet};
use tracing::warn;

use super::{Event, EventSender, TaskOutput, media, startup_cache::Cache};

const MAX_AVATAR_BYTES: u64 = 4 * 1024 * 1024;

pub(super) struct AvatarCache {
    pub storage: Cache,
    pub account: i64,
}

impl AvatarCache {
    async fn read(&self, peer: i64, photo: i64) -> Option<image::RgbaImage> {
        let storage = self.storage.clone();
        let account = self.account;
        tokio::task::spawn_blocking(move || {
            crate::media::decode_avatar(&storage.read_avatar(account, peer, photo)?)
        })
        .await
        .ok()
        .flatten()
    }
}

/// Message ids are local to their channel. Never treat a channel post
/// as a Saved Messages reference, even when the message numbers coincide.
#[derive(Debug, Clone, Copy)]
pub(super) enum ForwardOrigin {
    Saved,
    Dialog(PeerRef),
}

impl ForwardOrigin {
    pub(super) fn resolve(account: i64, chat: i64, parent: Option<PeerRef>) -> Option<Self> {
        if account <= 0 || chat == 0 {
            return None;
        }
        if chat == account {
            Some(Self::Saved)
        } else {
            parent
                .filter(|p| p.id.bot_api_dialog_id() == Some(chat))
                .map(Self::Dialog)
        }
    }

    fn channel(self) -> Option<PeerRef> {
        match self {
            Self::Dialog(peer) if peer.id.kind() == grammers_session::types::PeerKind::Channel => {
                Some(peer)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct AvatarRegistry {
    peers: HashMap<i64, Peer>,
    requested: HashSet<i64>,
    saved_sources: HashMap<i64, i32>,
    resolving: HashSet<i64>,
    missing: HashSet<i64>,
    contexts: HashMap<i64, (PeerRef, i32)>,
}

impl AvatarRegistry {
    pub(super) fn peer(&self, chat_id: i64) -> Option<&Peer> {
        self.peers.get(&chat_id)
    }

    pub fn register(&mut self, peer: &Peer) {
        if let Some(chat_id) = peer.id().bot_api_dialog_id() {
            if self
                .peers
                .get(&chat_id)
                .is_none_or(|stored| is_minimal(stored) || !is_minimal(peer))
            {
                self.peers.insert(chat_id, peer.clone());
            }
        }
    }

    pub(super) fn register_history(&mut self, peer: &Peer, parent: PeerRef, message: i32) {
        self.register(peer);
        if let Some(id) = peer.id().bot_api_dialog_id()
            && is_minimal(peer)
        {
            self.contexts.insert(id, (parent, message));
        }
    }

    pub fn request(
        &mut self,
        tasks: &mut JoinSet<TaskOutput>,
        client: Client,
        chat_id: i64,
        reference: Option<PeerRef>,
        semaphore: Arc<Semaphore>,
        cache: AvatarCache,
        events: EventSender,
    ) {
        let peer = self.peers.get(&chat_id).cloned();
        if peer.is_none() && reference.is_none() && chat_id != super::RELEASES_CHANNEL {
            events.send(Event::AvatarResolved {
                chat_id,
                channel: None,
                result: AvatarResult::Retry,
            });
            return;
        }
        if !self.requested.insert(chat_id) {
            return;
        }
        let linked = peer.as_ref().and_then(linked_broadcast);
        let broadcast = linked
            .and_then(|id| id.bot_api_dialog_id())
            .and_then(|id| self.peers.get(&id))
            .filter(|peer| matches!(peer, Peer::Channel(channel) if !channel.raw.min))
            .cloned();
        let saved_msg_id = self.saved_sources.get(&chat_id).copied();
        let context = self.contexts.get(&chat_id).copied();
        tasks.spawn(async move {
            let source = if linked.is_some() {
                broadcast.as_ref()
            } else {
                peer.as_ref()
            };
            if let Some((source_id, photo_id)) = source.and_then(|source| {
                Some((
                    source.id().bot_api_dialog_id()?,
                    photo_descriptor(source)?.0,
                ))
            }) && let Some(image) = cache.read(source_id, photo_id).await
            {
                return TaskOutput::Avatar {
                    chat_id,
                    image: AvatarResult::Loaded(image),
                    discovered: None,
                };
            }
            let (image, discovered) = match semaphore.acquire().await {
                Ok(_permit) => {
                    if let Some(peer) = peer {
                        avatar(
                            &client,
                            &peer,
                            reference,
                            linked,
                            broadcast,
                            saved_msg_id,
                            context,
                            &cache,
                        )
                        .await
                    } else if let Some(reference) = reference {
                        match tokio::time::timeout(
                            Duration::from_secs(8),
                            super::resolve::peer(&client, reference),
                        )
                        .await
                        {
                            Ok(Ok(peer)) => {
                                let (loaded, _) = avatar(
                                    &client,
                                    &peer,
                                    Some(reference),
                                    None,
                                    None,
                                    None,
                                    None,
                                    &cache,
                                )
                                .await;
                                (loaded, Some(peer))
                            }
                            _ => (AvatarResult::Retry, None),
                        }
                    } else if chat_id == super::RELEASES_CHANNEL {
                        match tokio::time::timeout(
                            Duration::from_secs(8),
                            client.resolve_username("AyuGramReleases"),
                        )
                        .await
                        {
                            Ok(Ok(Some(peer)))
                                if peer.id().bot_api_dialog_id() == Some(chat_id) =>
                            {
                                let (loaded, _) =
                                    avatar(&client, &peer, None, None, None, None, None, &cache)
                                        .await;
                                (loaded, Some(peer))
                            }
                            _ => (AvatarResult::Retry, None),
                        }
                    } else {
                        (AvatarResult::Retry, None)
                    }
                }
                Err(_) => (AvatarResult::Retry, None),
            };
            TaskOutput::Avatar {
                chat_id,
                image,
                discovered,
            }
        });
    }

    pub(super) fn complete(
        &mut self,
        chat_id: i64,
        result: AvatarResult,
        discovered: Option<Peer>,
        events: &EventSender,
    ) {
        self.requested.remove(&chat_id);
        if let Some(peer) = discovered {
            self.register(&peer);
        }
        let channel = self
            .peers
            .get(&chat_id)
            .and_then(linked_broadcast)
            .and_then(|id| id.bot_api_dialog_id())
            .and_then(|id| match self.peers.get(&id)? {
                Peer::Channel(channel) => Some(LinkedChannel {
                    id,
                    title: channel.raw.title.clone(),
                    manage_direct: (!channel.raw.min).then(|| channel.raw.creator ||
                        matches!(&channel.raw.admin_rights, Some(tl::enums::ChatAdminRights::Rights(rights)) if rights.manage_direct_messages)),
                }),
                _ => None,
            });
        events.send(Event::AvatarResolved {
            chat_id,
            channel,
            result,
        });
    }

    pub(super) fn resolve_forward_authors(
        &mut self,
        tasks: &mut JoinSet<TaskOutput>,
        client: Client,
        account_id: i64,
        generation: u64,
        origin: ForwardOrigin,
        sources: HashMap<i64, i32>,
        events: &EventSender,
    ) {
        let mut pending = HashMap::new();
        let mut known = Vec::new();
        for (id, message_id) in sources {
            if let Some(peer) = self.peers.get(&id) {
                match origin {
                    ForwardOrigin::Saved => {
                        self.saved_sources.entry(id).or_insert(message_id);
                    }
                    ForwardOrigin::Dialog(parent) if is_minimal(peer) => {
                        self.contexts.insert(id, (parent, message_id));
                    }
                    _ => {}
                }
                if let Some(author) = message_author(peer) {
                    known.push((id, author));
                }
            } else if (!matches!(origin, ForwardOrigin::Saved) || !self.missing.contains(&id))
                && self.resolving.insert(id)
            {
                pending.insert(id, message_id);
            }
        }
        if !known.is_empty() {
            events.send(Event::SavedAuthors {
                account_id,
                authors: known,
            });
        }
        if !pending.is_empty() {
            tasks.spawn(async move {
                let mut ids = pending.values().copied().collect::<Vec<_>>();
                ids.sort_unstable();
                ids.dedup();
                let result = async {
                    let mut authors = Vec::new();
                    for slice in ids.chunks(100) {
                        let id = slice
                            .iter()
                            .map(|&id| tl::types::InputMessageId { id }.into())
                            .collect();
                        let response = if let Some(peer) = origin.channel() {
                            client
                                .invoke(&tl::functions::channels::GetMessages {
                                    channel: peer.into(),
                                    id,
                                })
                                .await?
                        } else {
                            client
                                .invoke(&tl::functions::messages::GetMessages { id })
                                .await?
                        };
                        let (_, users, chats) = super::channel_tools::unpack(response);
                        authors.extend(
                            super::channel_tools::peer_list(&client, users, chats)
                                .into_iter()
                                .filter(|p| {
                                    p.id()
                                        .bot_api_dialog_id()
                                        .is_some_and(|id| pending.contains_key(&id))
                                }),
                        );
                    }
                    Ok(authors)
                }
                .await;
                TaskOutput::ForwardAuthors {
                    account_id,
                    generation,
                    origin,
                    sources: pending,
                    result,
                }
            });
        }
    }

    pub(super) fn complete_forward_authors(
        &mut self,
        account_id: i64,
        origin: ForwardOrigin,
        sources: HashMap<i64, i32>,
        result: Result<Vec<Peer>, grammers_mtsender::InvocationError>,
        events: &EventSender,
    ) {
        self.resolving.retain(|id| !sources.contains_key(id));
        let peers = match result {
            Ok(peers) => peers,
            Err(error) => {
                warn!("Forward author lookup failed: {error}");
                return;
            }
        };
        let mut authors = Vec::new();
        for peer in peers {
            let Some(id) = peer.id().bot_api_dialog_id() else {
                continue;
            };
            let Some(&message_id) = sources.get(&id) else {
                continue;
            };
            if let Some(author) = message_author(&peer) {
                authors.push((id, author));
                match origin {
                    ForwardOrigin::Saved => {
                        self.saved_sources.insert(id, message_id);
                        self.register(&peer);
                    }
                    ForwardOrigin::Dialog(parent) => {
                        self.register_history(&peer, parent, message_id)
                    }
                }
            }
        }
        if matches!(origin, ForwardOrigin::Saved) {
            self.missing.extend(
                sources
                    .keys()
                    .filter(|id| !self.peers.contains_key(id))
                    .copied(),
            );
        }
        if !authors.is_empty() {
            events.send(Event::SavedAuthors {
                account_id,
                authors,
            });
        }
    }

    pub fn reset_requests(&mut self) {
        self.missing.clear();
    }
}

pub(super) fn is_minimal(peer: &Peer) -> bool {
    use tl::enums::{Chat, User};
    match peer {
        Peer::User(user) => !matches!(&user.raw, User::User(user) if !user.min),
        Peer::Channel(channel) => channel.raw.min,
        Peer::Group(group) => matches!(&group.raw, Chat::Channel(channel) if channel.min),
        _ => false,
    }
}

fn contextual_photo(peer: &Peer, context: (PeerRef, i32), photo_id: i64) -> Option<ChatPhoto> {
    let (parent, msg_id) = context;
    let id = peer.id().bare_id()?;
    let peer = match peer.id().kind() {
        grammers_session::types::PeerKind::User => tl::types::InputPeerUserFromMessage {
            peer: parent.into(),
            msg_id,
            user_id: id,
        }
        .into(),
        grammers_session::types::PeerKind::Channel => tl::types::InputPeerChannelFromMessage {
            peer: parent.into(),
            msg_id,
            channel_id: id,
        }
        .into(),
        _ => return None,
    };
    Some(ChatPhoto {
        raw: tl::types::InputPeerPhotoFileLocation {
            big: false,
            peer,
            photo_id,
        }
        .into(),
    })
}

fn linked_broadcast(peer: &Peer) -> Option<PeerId> {
    let raw = match peer {
        Peer::Channel(channel) => &channel.raw,
        Peer::Group(group) => match &group.raw {
            tl::enums::Chat::Channel(channel) => channel,
            _ => return None,
        },
        _ => return None,
    };
    if !raw.monoforum {
        return None;
    }
    raw.linked_monoforum_id
        .filter(|id| *id > 0)
        .map(PeerId::channel_unchecked)
}

fn photo_descriptor(peer: &Peer) -> Option<(i64, i32)> {
    Some(match peer {
        Peer::User(user) => {
            let photo = user.photo()?;
            (photo.photo_id, photo.dc_id)
        }
        Peer::Channel(channel) => {
            let photo = channel.photo()?;
            (photo.photo_id, photo.dc_id)
        }
        Peer::Group(group) => {
            let photo = group.photo()?;
            (photo.photo_id, photo.dc_id)
        }
        Peer::Community(community) => {
            let photo = community.photo()?;
            (photo.photo_id, photo.dc_id)
        }
    })
}

pub(super) fn peer_title(peer: &Peer) -> Option<String> {
    let value = match peer {
        Peer::User(user) => user.full_name(),
        other => other.name()?.to_owned(),
    };
    (!value.is_empty()).then_some(value)
}

pub(super) fn author_status(peer: &Peer) -> Option<Arc<crate::model::AuthorStatus>> {
    use tl::enums as e;
    let (premium, status) = match peer {
        Peer::User(u) => match &u.raw {
            e::User::User(u) if u.premium && !u.deleted => (true, u.emoji_status.as_ref()),
            _ => return None,
        },
        Peer::Channel(c) => (false, c.raw.emoji_status.as_ref()),
        Peer::Group(g) => match &g.raw {
            e::Chat::Channel(c) => (false, c.emoji_status.as_ref()),
            _ => return None,
        },
        _ => return None,
    };
    let icon = status.and_then(super::emoji_status::current)
        .map(|(choice, until)| (choice.document, until));
    if !premium && icon.is_none() {
        return None;
    }
    let collectible = match status {
        Some(e::EmojiStatus::Collectible(item)) if !item.slug.is_empty() => Some(item.slug.clone()),
        _ => None,
    };
    Some(Arc::new(crate::model::AuthorStatus { premium, icon, collectible }))
}

pub(super) fn message_author(peer: &Peer) -> Option<crate::model::MessageAuthor> {
    Some(crate::model::MessageAuthor {
        name: peer_title(peer)?,
        color: super::name_color::peer_name_color(peer),
        status: author_status(peer),
    })
}


// Minimal TL users/channels may omit access hashes. Telegram accepts the
// identity in the context of the Saved Message that actually mentions it.
fn saved_author_photo(peer: &Peer, msg_id: i32, photo_id: i64) -> Option<ChatPhoto> {
    use grammers_session::types::PeerKind;
    let id = peer.id().bare_id()?;
    let input_peer = match peer.id().kind() {
        PeerKind::User => tl::types::InputPeerUserFromMessage {
            peer: tl::enums::InputPeer::PeerSelf,
            msg_id,
            user_id: id,
        }
        .into(),
        PeerKind::Channel => tl::types::InputPeerChannelFromMessage {
            peer: tl::enums::InputPeer::PeerSelf,
            msg_id,
            channel_id: id,
        }
        .into(),
        PeerKind::Chat => tl::types::InputPeerChat { chat_id: id }.into(),
    };
    Some(ChatPhoto {
        raw: tl::types::InputPeerPhotoFileLocation {
            big: false,
            peer: input_peer,
            photo_id,
        }
        .into(),
    })
}

#[derive(Clone, Debug)]
pub(crate) struct LinkedChannel {
    pub id: i64,
    pub title: String,
    pub manage_direct: Option<bool>,
}

#[derive(Clone, Debug)]
pub(crate) enum AvatarResult {
    Loaded(image::RgbaImage),
    Absent,
    Retry,
}

async fn avatar(
    client: &Client,
    peer: &Peer,
    reference: Option<PeerRef>,
    linked: Option<PeerId>,
    broadcast: Option<Peer>,
    saved_msg_id: Option<i32>,
    context: Option<(PeerRef, i32)>,
    cache: &AvatarCache,
) -> (AvatarResult, Option<Peer>) {
    let mut discovered = None;
    let result = tokio::time::timeout(Duration::from_secs(12), async {
        if let Some(linked) = linked.filter(|_| broadcast.is_none()) {
            let channel = match reference {
                Some(reference) => reference,
                None => peer
                    .to_ref()
                    .await
                    .map_err(anyhow::Error::from_boxed)?
                    .ok_or_else(|| anyhow::anyhow!("missing channel reference"))?,
            };
            let tl::enums::messages::ChatFull::Full(full) = client
                .invoke(&tl::functions::channels::GetFullChannel {
                    channel: channel.into(),
                })
                .await?;
            discovered = full.chats.into_iter().find_map(|chat| match &chat {
                tl::enums::Chat::Channel(raw)
                    if raw.broadcast && Some(raw.id) == linked.bare_id() =>
                {
                    Some(Peer::from_raw(client, chat))
                }
                _ => None,
            });
        }
        let parent = broadcast.as_ref().or(discovered.as_ref());
        if linked.is_some() && parent.is_none() {
            anyhow::bail!("linked broadcast returned without avatar metadata");
        }
        let source = parent.unwrap_or(peer);
        let Some((photo_id, dc_id)) = photo_descriptor(source) else {
            return Ok(if is_minimal(source) {
                AvatarResult::Retry
            } else {
                AvatarResult::Absent
            });
        };
        let photo = if let Some(peer) = reference.filter(|_| parent.is_none()) {
            Some(ChatPhoto {
                raw: tl::types::InputPeerPhotoFileLocation {
                    big: false,
                    peer: peer.into(),
                    photo_id,
                }
                .into(),
            })
        } else if let Some(photo) = context
            .filter(|_| parent.is_none() && is_minimal(source))
            .and_then(|context| contextual_photo(source, context, photo_id))
        {
            Some(photo)
        } else {
            source.photo(false).await?
        }
        .or_else(|| {
            saved_msg_id
                .filter(|_| parent.is_none())
                .and_then(|id| saved_author_photo(source, id, photo_id))
        })
        .ok_or_else(|| anyhow::anyhow!("missing photo location"))?;
        let bytes =
            media::download_with_limit(client, &AvatarDownload { photo, dc_id }, MAX_AVATAR_BYTES)
                .await?;
        let storage = cache.storage.clone();
        let account = cache.account;
        let source_id = source.id().bot_api_dialog_id();
        let image = tokio::task::spawn_blocking(move || {
            let image = crate::media::decode_avatar(&bytes)?;
            if let Some(id) = source_id {
                storage.write_avatar(account, id, photo_id, &bytes);
            }
            Some(image)
        })
        .await?
        .ok_or_else(|| anyhow::anyhow!("invalid avatar image"))?;
        Ok(AvatarResult::Loaded(image))
    })
    .await;
    let image = match result {
        Ok(Ok(image)) => image,
        Ok(Err(error)) => {
            warn!("Failed to load avatar for {:?}: {error}", peer.id());
            AvatarResult::Retry
        }
        Err(_) => {
            warn!("Timed out loading avatar for {:?}", peer.id());
            AvatarResult::Retry
        }
    };
    (image, discovered)
}

struct AvatarDownload {
    photo: ChatPhoto,
    dc_id: i32,
}

impl Downloadable for AvatarDownload {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(self.photo.raw.clone())
    }

    fn dc_id(&self) -> Option<i32> {
        (self.dc_id > 0).then_some(self.dc_id)
    }
}

#[test]
fn forwarded_author_lookup_scopes_message_ids_to_the_enclosing_chat() {
    let primary = 8;
    let target = -1000000000042;
    let channel = PeerId::channel(42).unwrap().to_ambient_ref();
    assert!(matches!(
        ForwardOrigin::resolve(primary, primary, None),
        Some(ForwardOrigin::Saved)
    ));
    assert!(ForwardOrigin::resolve(primary, target, None).is_none());
    assert!(ForwardOrigin::resolve(0, target, Some(channel)).is_none());
    assert!(ForwardOrigin::resolve(primary, target - 1, Some(channel)).is_none());
    assert_eq!(
        ForwardOrigin::resolve(primary, target, Some(channel))
            .unwrap()
            .channel()
            .unwrap()
            .id,
        channel.id
    );
    let group = PeerId::chat(42).unwrap().to_ambient_ref();
    assert!(
        ForwardOrigin::resolve(primary, -42, Some(group))
            .unwrap()
            .channel()
            .is_none()
    );
    assert!(ForwardOrigin::Saved.channel().is_none());
}
