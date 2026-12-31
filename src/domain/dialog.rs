use super::{
    ids::{ConnectionEpoch, MessageKey, PeerId},
    message::MessageRecord,
    peer::PeerRecord,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FolderId(pub i32);

impl FolderId {
    pub const MAIN: Self = Self(0);
    pub const ARCHIVE: Self = Self(1);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DialogCursor {
    pub offset_date: i64,
    pub offset_id: i32,
    pub peer: PeerId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogRecord {
    pub peer: PeerId,
    pub folder: FolderId,
    pub top_message: Option<MessageKey>,
    pub unread_count: i32,
    pub unread_mentions: i32,
    pub unread_reactions: i32,
    pub read_inbox_max_id: i32,
    pub read_outbox_max_id: i32,
    pub pinned: bool,
    pub pin_order: Option<u32>,
    pub unread_mark: bool,
    pub muted_until: Option<i64>,
}

impl DialogRecord {
    pub fn new(peer: PeerId, folder: FolderId) -> Self {
        Self {
            peer,
            folder,
            top_message: None,
            unread_count: 0,
            unread_mentions: 0,
            unread_reactions: 0,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            pinned: false,
            pin_order: None,
            unread_mark: false,
            muted_until: None,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.top_message
            .is_none_or(|key| key.peer == self.peer && key.is_valid())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogListState {
    pub(crate) order: Vec<PeerId>,
    pub(crate) next_cursor: Option<DialogCursor>,
    pub(crate) exhausted: bool,
    pub(crate) generation: Option<u64>,
}

impl DialogListState {
    pub fn ids(&self) -> &[PeerId] {
        &self.order
    }

    pub fn next_cursor(&self) -> Option<DialogCursor> {
        self.next_cursor
    }

    pub fn exhausted(&self) -> bool {
        self.exhausted
    }

    pub fn generation(&self) -> Option<u64> {
        self.generation
    }
}

#[derive(Clone, Debug)]
pub struct DialogPage {
    pub epoch: ConnectionEpoch,
    pub folder: FolderId,
    pub generation: u64,
    pub reset_list: bool,
    pub peers: Vec<PeerRecord>,
    pub messages: Vec<MessageRecord>,
    pub dialogs: Vec<DialogRecord>,
    pub next_cursor: Option<DialogCursor>,
    pub exhausted: bool,
}
