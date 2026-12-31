use std::{collections::HashMap, error::Error, fmt};

use crate::domain::PeerId;

use super::ids::{FullMsgId, IdReassignment};

pub const MAX_ALBUM_ITEMS: usize = 10;
pub const VISUAL_GROUP_MAX_SECONDS: u64 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlbumId {
    pub peer: PeerId,
    pub grouped_id: i64,
    pub scheduled: bool,
}

impl AlbumId {
    pub const fn new(peer: PeerId, grouped_id: i64, scheduled: bool) -> Self {
        Self {
            peer,
            grouped_id,
            scheduled,
        }
    }
}

#[derive(Clone, Debug)]
struct Album {
    id: AlbumId,
    messages: Vec<FullMsgId>,
}

impl Album {
    fn new(id: AlbumId) -> Self {
        Self {
            id,
            messages: Vec::new(),
        }
    }

    fn insert(&mut self, key: FullMsgId) {
        let index = self
            .messages
            .binary_search_by_key(&key.msg, |message| message.msg)
            .unwrap_or_else(|index| index);
        self.messages.insert(index, key);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlbumSelectionMode {
    Message,
    WholeAlbum,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumSelection {
    pub album: Option<AlbumId>,
    pub messages: Vec<FullMsgId>,
    pub whole_album: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlbumError {
    EmptyGroupedId,
    NotGroupable(FullMsgId),
    AlbumFull(AlbumId),
    ConflictingMembership {
        key: FullMsgId,
        previous: AlbumId,
        next: AlbumId,
    },
    DuplicateMessage(FullMsgId),
}

impl fmt::Display for AlbumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGroupedId => f.write_str("grouped_id must be nonzero"),
            Self::NotGroupable(key) => write!(f, "message is not groupable: {}", key.msg),
            Self::AlbumFull(id) => write!(
                f,
                "album already contains {MAX_ALBUM_ITEMS} messages: {}",
                id.grouped_id
            ),
            Self::ConflictingMembership {
                key,
                previous,
                next,
            } => write!(
                f,
                "message {} already belongs to album {}, not {}",
                key.msg, previous.grouped_id, next.grouped_id
            ),
            Self::DuplicateMessage(key) => {
                write!(f, "message is already present in the album: {}", key.msg)
            }
        }
    }
}

impl Error for AlbumError {}

#[derive(Clone, Debug, Default)]
pub struct AlbumRegistry {
    albums: HashMap<AlbumId, Album>,
    membership: HashMap<FullMsgId, AlbumId>,
}

impl AlbumRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.albums.len()
    }

    pub fn is_empty(&self) -> bool {
        self.albums.is_empty()
    }

    pub fn register(
        &mut self,
        key: FullMsgId,
        grouped_id: i64,
        scheduled: bool,
        groupable: bool,
    ) -> Result<AlbumId, AlbumError> {
        if grouped_id == 0 {
            return Err(AlbumError::EmptyGroupedId);
        }
        if !groupable {
            return Err(AlbumError::NotGroupable(key));
        }
        let id = AlbumId::new(key.peer, grouped_id, scheduled);
        if let Some(previous) = self.membership.get(&key).copied()
            && previous != id
        {
            return Err(AlbumError::ConflictingMembership {
                key,
                previous,
                next: id,
            });
        }
        if self.membership.contains_key(&key) {
            return Ok(id);
        }
        let album = self.albums.entry(id).or_insert_with(|| Album::new(id));
        if album.messages.len() >= MAX_ALBUM_ITEMS {
            return Err(AlbumError::AlbumFull(id));
        }
        album.insert(key);
        self.membership.insert(key, id);
        Ok(id)
    }

    pub fn unregister(&mut self, key: FullMsgId) -> Option<AlbumId> {
        let id = self.membership.remove(&key)?;
        let remove_album = if let Some(album) = self.albums.get_mut(&id) {
            album.messages.retain(|message| *message != key);
            album.messages.is_empty()
        } else {
            false
        };
        if remove_album {
            self.albums.remove(&id);
        }
        Some(id)
    }

    pub fn membership(&self, key: FullMsgId) -> Option<AlbumId> {
        self.membership.get(&key).copied()
    }

    pub fn find(&self, key: FullMsgId) -> Option<&[FullMsgId]> {
        let id = self.membership(key)?;
        let messages = &self.albums.get(&id)?.messages;
        (messages.len() > 1).then_some(messages.as_slice())
    }

    pub fn is_group_of_one(&self, key: FullMsgId) -> bool {
        let Some(id) = self.membership(key) else {
            return false;
        };
        self.albums
            .get(&id)
            .is_some_and(|album| album.messages.len() == 1)
    }

    pub fn leader(&self, key: FullMsgId) -> FullMsgId {
        self.find(key)
            .and_then(|messages| messages.first().copied())
            .unwrap_or(key)
    }

    pub fn edit_target(&self, key: FullMsgId, has_text: impl Fn(FullMsgId) -> bool) -> FullMsgId {
        let Some(messages) = self.find(key) else {
            return key;
        };
        messages
            .iter()
            .copied()
            .find(|message| has_text(*message))
            .or_else(|| messages.first().copied())
            .expect("a nonempty album must have a leader")
    }

    pub fn selection(&self, key: FullMsgId, mode: AlbumSelectionMode) -> AlbumSelection {
        let whole = mode == AlbumSelectionMode::WholeAlbum
            && self.find(key).is_some_and(|messages| messages.len() > 1);
        let album = whole.then(|| self.membership(key)).flatten();
        let messages = if whole {
            self.find(key)
                .map(<[FullMsgId]>::to_vec)
                .unwrap_or_else(|| vec![key])
        } else {
            vec![key]
        };
        AlbumSelection {
            album,
            messages,
            whole_album: whole,
        }
    }

    pub fn rekey(&mut self, change: &IdReassignment) -> Result<Option<AlbumId>, AlbumError> {
        let old = change.local();
        let new = change.server();
        if old == new {
            return Ok(self.membership(old));
        }
        let Some(id) = self.membership(old) else {
            return Ok(None);
        };
        let album = self
            .albums
            .get_mut(&id)
            .expect("album membership and album storage must stay consistent");
        if album.messages.contains(&new) {
            return Err(AlbumError::DuplicateMessage(new));
        }
        self.membership.remove(&old);
        album.messages.retain(|message| *message != old);
        album.insert(new);
        self.membership.insert(new, id);
        Ok(Some(id))
    }

    pub fn clear(&mut self) {
        self.albums.clear();
        self.membership.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisualGroupingInput {
    pub same_sender: bool,
    pub same_topic: bool,
    pub attach_allowed: bool,
    pub separated_by_bar: bool,
    pub seconds_apart: i64,
}

impl VisualGroupingInput {
    pub fn attaches_to_previous(self) -> bool {
        self.same_sender
            && self.same_topic
            && self.attach_allowed
            && !self.separated_by_bar
            && self.seconds_apart.unsigned_abs() < VISUAL_GROUP_MAX_SECONDS
    }
}
