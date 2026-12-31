use std::{collections::HashMap, fmt, sync::Arc};

use crate::domain::{
    ConnectionEpoch, DialogListState, DialogRecord, FolderId, HistoryKey, MessageKey,
    MessageRecord, PeerId, PeerRecord, SnapshotRevision,
};

use super::{HistoryWindow, ServerStore};

struct SnapshotData {
    epoch: ConnectionEpoch,
    revision: SnapshotRevision,
    peers: HashMap<PeerId, Arc<PeerRecord>>,
    dialogs: HashMap<PeerId, Arc<DialogRecord>>,
    messages: HashMap<MessageKey, Arc<MessageRecord>>,
    histories: HashMap<HistoryKey, HistoryWindow>,
    dialog_lists: HashMap<FolderId, DialogListState>,
}

#[derive(Clone)]
pub struct UiSnapshot {
    data: Arc<SnapshotData>,
}

impl UiSnapshot {
    pub fn epoch(&self) -> ConnectionEpoch {
        self.data.epoch
    }

    pub fn revision(&self) -> SnapshotRevision {
        self.data.revision
    }

    pub fn peer(&self, id: PeerId) -> Option<&PeerRecord> {
        self.data.peers.get(&id).map(Arc::as_ref)
    }

    pub fn dialog(&self, id: PeerId) -> Option<&DialogRecord> {
        self.data.dialogs.get(&id).map(Arc::as_ref)
    }

    pub fn message(&self, key: MessageKey) -> Option<&MessageRecord> {
        self.data.messages.get(&key).map(Arc::as_ref)
    }

    pub fn history(&self, key: HistoryKey) -> Option<&HistoryWindow> {
        self.data.histories.get(&key)
    }

    pub fn dialog_list(&self, folder: FolderId) -> Option<&DialogListState> {
        self.data.dialog_lists.get(&folder)
    }

    pub fn dialog_ids(&self, folder: FolderId) -> &[PeerId] {
        self.dialog_list(folder)
            .map(DialogListState::ids)
            .unwrap_or(&[])
    }

    pub fn peers(&self) -> impl Iterator<Item = &PeerRecord> {
        self.data.peers.values().map(Arc::as_ref)
    }

    pub fn dialogs(&self) -> impl Iterator<Item = &DialogRecord> {
        self.data.dialogs.values().map(Arc::as_ref)
    }

    pub fn messages(&self) -> impl Iterator<Item = &MessageRecord> {
        self.data.messages.values().map(Arc::as_ref)
    }
}

impl fmt::Debug for UiSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UiSnapshot")
            .field("epoch", &self.epoch())
            .field("revision", &self.revision())
            .field("peers", &self.data.peers.len())
            .field("dialogs", &self.data.dialogs.len())
            .field("messages", &self.data.messages.len())
            .field("histories", &self.data.histories.len())
            .finish()
    }
}

impl ServerStore {
    pub fn snapshot(&self) -> UiSnapshot {
        UiSnapshot {
            data: Arc::new(SnapshotData {
                epoch: self.epoch,
                revision: self.revision,
                peers: self.peers.clone(),
                dialogs: self.dialogs.clone(),
                messages: self.messages.clone(),
                histories: self.histories.clone(),
                dialog_lists: self.dialog_lists.clone(),
            }),
        }
    }
}
