use std::{collections::HashMap, sync::Arc};

use crate::domain::{
    ConnectionEpoch, DialogListState, DialogRecord, FolderId, HistoryKey, MessageKey,
    MessageRecord, PeerId, PeerRecord, SnapshotRevision,
};

pub mod history;
mod reducer;
mod snapshot;

pub use history::{HistoryCursor, HistoryDirection, HistoryPage, HistoryWindow};
pub use snapshot::UiSnapshot;

pub const DEFAULT_HISTORY_CAPACITY: usize = 500;

#[derive(Clone, Debug)]
pub struct ServerBatch {
    pub epoch: ConnectionEpoch,
    pub peers: Vec<PeerRecord>,
    pub messages: Vec<MessageRecord>,
    pub dialogs: Vec<DialogRecord>,
}

impl ServerBatch {
    pub fn new(epoch: ConnectionEpoch) -> Self {
        Self {
            epoch,
            peers: Vec::new(),
            messages: Vec::new(),
            dialogs: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct ServerStore {
    epoch: ConnectionEpoch,
    revision: SnapshotRevision,
    peers: HashMap<PeerId, Arc<PeerRecord>>,
    dialogs: HashMap<PeerId, Arc<DialogRecord>>,
    messages: HashMap<MessageKey, Arc<MessageRecord>>,
    histories: HashMap<HistoryKey, HistoryWindow>,
    dialog_lists: HashMap<FolderId, DialogListState>,
    max_history_messages: usize,
}

impl ServerStore {
    pub fn new(epoch: ConnectionEpoch, max_history_messages: usize) -> Self {
        Self {
            epoch,
            revision: SnapshotRevision::default(),
            peers: HashMap::new(),
            dialogs: HashMap::new(),
            messages: HashMap::new(),
            histories: HashMap::new(),
            dialog_lists: HashMap::new(),
            max_history_messages: max_history_messages.max(1),
        }
    }

    pub fn epoch(&self) -> ConnectionEpoch {
        self.epoch
    }

    pub fn revision(&self) -> SnapshotRevision {
        self.revision
    }

    pub fn peer(&self, id: PeerId) -> Option<&PeerRecord> {
        self.peers.get(&id).map(Arc::as_ref)
    }

    pub fn dialog(&self, id: PeerId) -> Option<&DialogRecord> {
        self.dialogs.get(&id).map(Arc::as_ref)
    }

    pub fn message(&self, key: MessageKey) -> Option<&MessageRecord> {
        self.messages.get(&key).map(Arc::as_ref)
    }

    pub fn history(&self, key: HistoryKey) -> Option<&HistoryWindow> {
        self.histories.get(&key)
    }

    pub fn dialog_list(&self, folder: FolderId) -> Option<&DialogListState> {
        self.dialog_lists.get(&folder)
    }

    pub fn reset(&mut self, epoch: ConnectionEpoch) -> bool {
        if self.epoch == epoch {
            return false;
        }
        self.epoch = epoch;
        self.peers.clear();
        self.dialogs.clear();
        self.messages.clear();
        self.histories.clear();
        self.dialog_lists.clear();
        self.bump_revision();
        true
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.next();
    }
}

impl Default for ServerStore {
    fn default() -> Self {
        Self::new(ConnectionEpoch::default(), DEFAULT_HISTORY_CAPACITY)
    }
}
