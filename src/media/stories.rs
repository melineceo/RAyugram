use std::collections::HashMap;

use grammers_client::{Client, peer::Peer};
use grammers_mtsender::InvocationError;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;

const SERVICE_NOTIFICATIONS_ID: i64 = 777000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoryCounts {
    pub total: usize,
    pub unread: usize,
    pub live: bool,
}

#[derive(Clone, Debug)]
struct ActiveStory {
    id: i32,
    date: i32,
    expiry: i32,
    live: bool,
}

#[derive(Clone, Debug)]
pub struct StoriesEntry {
    pub chat_id: i64,
    pub title: String,
    pub peer: Peer,
    pub hidden: bool,
    pub in_strip: bool,
    pub is_self: bool,
    max_read: i32,
    items: Vec<ActiveStory>,
}

impl StoriesEntry {
    pub fn story_ids(&self) -> Vec<i32> {
        let mut ids: Vec<_> = self.items.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        ids
    }

    pub fn contains(&self, id: i32) -> bool {
        self.items.iter().any(|story| story.id == id)
    }

    pub fn unread(&self, id: i32) -> bool {
        !self.is_self && id > self.max_read && self.contains(id)
    }

    pub fn first_to_show(&self) -> Option<i32> {
        self.items
            .iter()
            .map(|item| item.id)
            .min_by_key(|&id| (id <= self.max_read, id))
    }
    pub fn counts(&self) -> StoryCounts {
        StoryCounts {
            total: self.items.len(),
            unread: self
                .items
                .iter()
                .filter(|item| !self.is_self && item.id > self.max_read)
                .count(),
            live: self.items.iter().any(|item| item.live),
        }
    }

    pub fn mark_read(&mut self, id: i32) {
        self.max_read = self.max_read.max(id);
    }

    pub fn update(&mut self, story: &tl::enums::StoryItem) {
        let id = match story {
            tl::enums::StoryItem::Item(s) => s.id,
            tl::enums::StoryItem::Skipped(s) => s.id,
            tl::enums::StoryItem::Deleted(s) => s.id,
        };
        self.items.retain(|item| item.id != id);
        if let Some(item) = active_story(story) {
            self.items.push(item);
        }
    }

    pub fn expire(&mut self, now: i64) -> Option<i64> {
        self.items.retain(|item| i64::from(item.expiry) > now);
        self.items.iter().map(|item| i64::from(item.expiry)).min()
    }

    pub fn rank(&self) -> i64 {
        let premium = matches!(&self.peer, Peer::User(u) if matches!(&u.raw, tl::enums::User::User(r) if r.premium));
        i64::from(self.items.iter().max_by_key(|s| s.id).map_or(0, |s| s.date))
            + if premium { 1_i64 << 47 } else { 0 }
            + if self.chat_id == SERVICE_NOTIFICATIONS_ID {
                1_i64 << 47
            } else {
                0
            }
            + if self.counts().unread > 0 {
                1_i64 << 49
            } else {
                0
            }
            + if self.is_self { 1_i64 << 50 } else { 0 }
    }
}

fn active_story(story: &tl::enums::StoryItem) -> Option<ActiveStory> {
    match story {
        tl::enums::StoryItem::Item(s) => Some(ActiveStory {
            id: s.id,
            date: s.date,
            expiry: s.expire_date,
            live: matches!(&s.media, tl::enums::MessageMedia::VideoStream(_)),
        }),
        tl::enums::StoryItem::Skipped(s) => Some(ActiveStory {
            id: s.id,
            date: s.date,
            expiry: s.expire_date,
            live: s.live,
        }),
        tl::enums::StoryItem::Deleted(_) => None,
    }
}

pub async fn load_sources(
    client: &Client,
    hidden: bool,
) -> Result<(Vec<StoriesEntry>, crate::telegram::stories::stealth::Mode), InvocationError> {
    let mut entries = HashMap::new();
    let mut state = None;
    let mode = loop {
        let response = client
            .invoke(&tl::functions::stories::GetAllStories {
                next: state.is_some(),
                hidden,
                state: state.clone(),
            })
            .await?;
        let response = match response {
            tl::enums::stories::AllStories::Stories(list) => list,
            tl::enums::stories::AllStories::NotModified(list) => break (&list.stealth_mode).into(),
        };
        let peers = peer_map(client, response.users, response.chats);
        for source in response.peer_stories {
            if let Some(entry) = from_source(&peers, source, Some(hidden)) {
                entries.insert(entry.chat_id, entry);
            }
        }
        if !response.has_more || state.as_ref() == Some(&response.state) {
            break (&response.stealth_mode).into();
        }
        state = Some(response.state);
    };
    Ok((entries.into_values().collect(), mode))
}
pub fn has_recent_stories(peer: &Peer) -> bool {
    match peer {
        Peer::User(user) => {
            matches!(&user.raw, tl::enums::User::User(u) if !u.stories_unavailable && u.stories_max_id.is_some())
        }
        Peer::Channel(c) => !c.raw.stories_unavailable && c.raw.stories_max_id.is_some(),
        Peer::Group(g) => {
            matches!(&g.raw, tl::enums::Chat::Channel(c) if !c.stories_unavailable && c.stories_max_id.is_some())
        }
        Peer::Community(_) => false,
    }
}

pub async fn load_peer(
    client: &Client,
    peer: grammers_session::types::PeerRef,
) -> Result<Option<StoriesEntry>, InvocationError> {
    let tl::enums::stories::PeerStories::Stories(data) = client
        .invoke(&tl::functions::stories::GetPeerStories { peer: peer.into() })
        .await?;
    Ok(from_source(
        &peer_map(client, data.users, data.chats),
        data.stories,
        None,
    ))
}

fn from_source(
    peers: &HashMap<PeerId, Peer>,
    source: tl::enums::PeerStories,
    list_hidden: Option<bool>,
) -> Option<StoriesEntry> {
    let tl::enums::PeerStories::Stories(source) = source;
    let id = PeerId::from(source.peer);
    let peer = peers.get(&id)?;
    let chat_id = id.bot_api_dialog_id()?;
    let is_self = matches!(peer,Peer::User(user) if user.is_self());
    let (hidden, subscribed) = match peer {
        Peer::User(user) => match &user.raw {
            tl::enums::User::User(u) => (
                u.stories_hidden,
                is_self || u.contact || u.bot || chat_id == SERVICE_NOTIFICATIONS_ID,
            ),
            _ => (false, false),
        },
        Peer::Channel(c) => (c.raw.stories_hidden, !c.raw.left),
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Channel(c) => (c.stories_hidden, !c.left),
            _ => (false, false),
        },
        _ => (false, false),
    };
    let mut entry = StoriesEntry {
        chat_id,
        title: short_name(peer),
        peer: peer.clone(),
        hidden: list_hidden.unwrap_or(hidden),
        in_strip: list_hidden.is_some() || subscribed,
        is_self,
        max_read: source.max_read_id.unwrap_or(0),
        items: Vec::with_capacity(source.stories.len()),
    };
    for story in source.stories {
        entry.update(&story);
    }
    entry.expire(chrono::Utc::now().timestamp())?;
    Some(entry)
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

fn short_name(peer: &Peer) -> String {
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
pub(crate) fn test_source(
    client: &Client,
    id: i64,
    hidden: bool,
    max_read: i32,
    ids: &[i32],
) -> StoriesEntry {
    let now = chrono::Utc::now().timestamp() as i32;
    let peers = peer_map(client, vec![tl::types::UserEmpty { id }.into()], vec![]);
    let source = tl::types::PeerStories {
        peer: tl::types::PeerUser { user_id: id }.into(),
        max_read_id: Some(max_read),
        stories: ids
            .iter()
            .map(|&id| {
                tl::types::StoryItemSkipped {
                    close_friends: false,
                    live: false,
                    id,
                    date: now,
                    expire_date: now + 60,
                }
                .into()
            })
            .collect(),
    };
    from_source(&peers, source.into(), Some(hidden)).unwrap()
}
