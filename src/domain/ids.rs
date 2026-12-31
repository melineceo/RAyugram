pub use grammers_session::types::PeerId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ConnectionEpoch(pub u64);

impl ConnectionEpoch {
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SnapshotRevision(pub u64);

impl SnapshotRevision {
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RequestId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MessageKey {
    pub peer: PeerId,
    pub id: i32,
}

impl MessageKey {
    pub const fn new(peer: PeerId, id: i32) -> Self {
        Self { peer, id }
    }

    pub const fn is_valid(self) -> bool {
        self.id > 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TopicId {
    #[default]
    Root,
    ForumTopic(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HistoryKey {
    pub peer: PeerId,
    pub topic: TopicId,
    pub saved_peer: Option<PeerId>,
}

impl HistoryKey {
    pub const fn root(peer: PeerId) -> Self {
        Self {
            peer,
            topic: TopicId::Root,
            saved_peer: None,
        }
    }

    pub const fn forum(peer: PeerId, topic_id: i32) -> Self {
        Self {
            peer,
            topic: TopicId::ForumTopic(topic_id),
            saved_peer: None,
        }
    }

    pub const fn saved(peer: PeerId, saved_peer: PeerId) -> Self {
        Self {
            peer,
            topic: TopicId::Root,
            saved_peer: Some(saved_peer),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaVariant {
    Preview,
    Original,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MediaKey {
    pub message: MessageKey,
    pub media_id: i64,
    pub variant: MediaVariant,
}

impl MediaKey {
    pub const fn new(message: MessageKey, media_id: i64, variant: MediaVariant) -> Self {
        Self {
            message,
            media_id,
            variant,
        }
    }
}
