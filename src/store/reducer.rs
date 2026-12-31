use std::{cmp::Ordering, collections::HashSet, sync::Arc};

use crate::domain::{
    ConnectionEpoch, DialogListState, DialogPage, DialogRecord, FolderId, HistoryKey, MessageKey,
    MessageRecord, PeerId, PeerRecord,
};

use super::{HistoryPage, HistoryWindow, ServerBatch, ServerStore};

impl ServerStore {
    pub fn apply_batch(&mut self, batch: ServerBatch) -> bool {
        if batch.epoch != self.epoch {
            return false;
        }

        let mut changed = false;
        let mut folders = HashSet::new();
        for peer in batch.peers {
            changed |= self.upsert_peer(peer);
        }
        for message in batch.messages {
            changed |= self.upsert_message(message);
        }
        for dialog in batch.dialogs {
            changed |= self.apply_dialog_record(dialog, &mut folders);
        }
        changed |= self.sort_folders(folders);
        self.finish(changed)
    }

    pub fn apply_dialog_page(&mut self, page: DialogPage) -> bool {
        if page.epoch != self.epoch
            || page
                .dialogs
                .iter()
                .any(|dialog| dialog.folder != page.folder)
        {
            return false;
        }
        let current_generation = self
            .dialog_lists
            .get(&page.folder)
            .and_then(|list| list.generation);
        if current_generation.is_some_and(|current| page.generation < current)
            || (current_generation.is_some_and(|current| page.generation > current)
                && !page.reset_list)
        {
            return false;
        }

        let mut changed = false;
        let mut folders = HashSet::from([page.folder]);
        if page.reset_list && current_generation != Some(page.generation) {
            let list = self.dialog_lists.entry(page.folder).or_default();
            changed |= !list.order.is_empty();
            list.order.clear();
        }
        for peer in page.peers {
            changed |= self.upsert_peer(peer);
        }
        for message in page.messages {
            changed |= self.upsert_message(message);
        }
        for dialog in page.dialogs {
            changed |= self.apply_dialog_record(dialog, &mut folders);
        }
        {
            let list = self.dialog_lists.entry(page.folder).or_default();
            if list.generation != Some(page.generation) {
                list.generation = Some(page.generation);
                changed = true;
            }
            if list.next_cursor != page.next_cursor {
                list.next_cursor = page.next_cursor;
                changed = true;
            }
            if list.exhausted != page.exhausted {
                list.exhausted = page.exhausted;
                changed = true;
            }
        }
        changed |= self.sort_folders(folders);
        self.finish(changed)
    }

    pub fn apply_history_page(&mut self, page: HistoryPage) -> bool {
        if page.epoch != self.epoch {
            return false;
        }
        let HistoryPage {
            history,
            direction,
            peers,
            messages,
            next_cursor,
            exhausted,
            ..
        } = page;

        let mut changed = false;
        for peer in peers {
            changed |= self.upsert_peer(peer);
        }
        for message in &messages {
            changed |= self.upsert_message(message.clone());
        }
        let window = self
            .histories
            .entry(history)
            .or_insert_with(|| HistoryWindow::new(history, self.max_history_messages));
        changed |= window.merge(direction, &messages, next_cursor, exhausted);
        self.finish(changed)
    }

    pub fn apply_live_message(
        &mut self,
        epoch: ConnectionEpoch,
        history: HistoryKey,
        peers: Vec<PeerRecord>,
        message: MessageRecord,
    ) -> bool {
        if epoch != self.epoch || history.peer != message.key.peer || !message.is_valid() {
            return false;
        }

        let mut changed = false;
        for peer in peers {
            changed |= self.upsert_peer(peer);
        }
        let key = message.key;
        changed |= self.upsert_message(message);
        let mut affected_folder = None;
        if let Some(dialog) = self.dialogs.get_mut(&key.peer)
            && dialog.top_message.is_none_or(|current| current.id < key.id)
        {
            affected_folder = Some(dialog.folder);
            Arc::make_mut(dialog).top_message = Some(key);
            changed = true;
        }
        if let Some(folder) = affected_folder {
            changed |= self.sort_folders(HashSet::from([folder]));
        }
        let window = self
            .histories
            .entry(history)
            .or_insert_with(|| HistoryWindow::new(history, self.max_history_messages));
        changed |= window.insert_live(key);
        self.finish(changed)
    }

    pub fn apply_message_edit(&mut self, epoch: ConnectionEpoch, message: MessageRecord) -> bool {
        if epoch != self.epoch || !message.is_valid() {
            return false;
        }
        let changed = self.upsert_message(message);
        self.finish(changed)
    }

    pub fn delete_messages(
        &mut self,
        epoch: ConnectionEpoch,
        keys: impl IntoIterator<Item = MessageKey>,
    ) -> bool {
        if epoch != self.epoch {
            return false;
        }

        let mut changed = false;
        let mut folders = HashSet::new();
        for key in keys {
            if self.messages.remove(&key).is_some() {
                changed = true;
            }
            for history in self.histories.values_mut() {
                changed |= history.remove(key);
            }
            for dialog in self.dialogs.values_mut() {
                if dialog.top_message == Some(key) {
                    folders.insert(dialog.folder);
                    Arc::make_mut(dialog).top_message = None;
                    changed = true;
                }
            }
        }
        changed |= self.sort_folders(folders);
        self.finish(changed)
    }

    pub fn apply_read_outbox(&mut self, epoch: ConnectionEpoch, peer: PeerId, max_id: i32) -> bool {
        if epoch != self.epoch {
            return false;
        }
        let Some(dialog) = self.dialogs.get_mut(&peer) else {
            return false;
        };
        if dialog.read_outbox_max_id >= max_id {
            return false;
        }
        Arc::make_mut(dialog).read_outbox_max_id = max_id;
        self.finish(true)
    }

    pub fn apply_read_inbox(
        &mut self,
        epoch: ConnectionEpoch,
        peer: PeerId,
        max_id: i32,
        unread_count: Option<i32>,
    ) -> bool {
        if epoch != self.epoch {
            return false;
        }
        let Some(dialog) = self.dialogs.get_mut(&peer) else {
            return false;
        };
        let mut changed = false;
        let dialog = Arc::make_mut(dialog);
        if dialog.read_inbox_max_id < max_id {
            dialog.read_inbox_max_id = max_id;
            changed = true;
        }
        if unread_count.is_some_and(|count| dialog.unread_count != count) {
            dialog.unread_count = unread_count.unwrap_or(dialog.unread_count);
            changed = true;
        }
        self.finish(changed)
    }

    fn upsert_peer(&mut self, peer: PeerRecord) -> bool {
        if self
            .peers
            .get(&peer.id)
            .is_some_and(|old| old.as_ref() == &peer)
        {
            return false;
        }
        self.peers.insert(peer.id, Arc::new(peer));
        true
    }

    fn upsert_message(&mut self, message: MessageRecord) -> bool {
        if !message.is_valid() {
            return false;
        }
        if self.messages.get(&message.key).is_some_and(|old| {
            old.edit_timestamp > message.edit_timestamp || old.as_ref() == &message
        }) {
            return false;
        }
        self.messages.insert(message.key, Arc::new(message));
        true
    }

    fn apply_dialog_record(
        &mut self,
        dialog: DialogRecord,
        folders: &mut HashSet<FolderId>,
    ) -> bool {
        if !dialog.is_valid() {
            return false;
        }
        let peer = dialog.peer;
        let new_folder = dialog.folder;
        let old_folder = self.dialogs.get(&peer).map(|old| old.folder);
        let mut dialog = dialog;
        if let Some(old) = self.dialogs.get(&peer) {
            dialog.read_inbox_max_id = dialog.read_inbox_max_id.max(old.read_inbox_max_id);
            dialog.read_outbox_max_id = dialog.read_outbox_max_id.max(old.read_outbox_max_id);
        }
        let changed = if self
            .dialogs
            .get(&peer)
            .is_some_and(|old| old.as_ref() == &dialog)
        {
            false
        } else {
            self.dialogs.insert(peer, Arc::new(dialog));
            true
        };
        let mut membership_changed = false;
        if let Some(old_folder) = old_folder
            && old_folder != new_folder
            && let Some(list) = self.dialog_lists.get_mut(&old_folder)
        {
            let old_len = list.order.len();
            list.order.retain(|id| *id != peer);
            membership_changed |= list.order.len() != old_len;
            folders.insert(old_folder);
        }
        let list = self.dialog_lists.entry(new_folder).or_default();
        if !list.order.contains(&peer) {
            list.order.push(peer);
            membership_changed = true;
        }
        folders.insert(new_folder);
        changed || membership_changed
    }

    fn sort_folders(&mut self, folders: HashSet<FolderId>) -> bool {
        let mut changed = false;
        for folder in folders {
            let Some(list) = self.dialog_lists.get_mut(&folder) else {
                continue;
            };
            changed |= sort_dialog_list(&self.dialogs, &self.messages, list);
        }
        changed
    }

    fn finish(&mut self, changed: bool) -> bool {
        if changed {
            self.bump_revision();
        }
        changed
    }
}

fn sort_dialog_list(
    dialogs: &std::collections::HashMap<PeerId, Arc<DialogRecord>>,
    messages: &std::collections::HashMap<MessageKey, Arc<MessageRecord>>,
    list: &mut DialogListState,
) -> bool {
    let previous = list.order.clone();
    list.order.sort_by(|left, right| {
        let left_dialog = &dialogs[left];
        let right_dialog = &dialogs[right];
        let left_pin = left_dialog
            .pin_order
            .or_else(|| left_dialog.pinned.then_some(u32::MAX));
        let right_pin = right_dialog
            .pin_order
            .or_else(|| right_dialog.pinned.then_some(u32::MAX));
        match (left_pin, right_pin) {
            (Some(left), Some(right)) => left.cmp(&right),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
        .then_with(|| {
            let timestamp = |dialog: &DialogRecord| {
                dialog
                    .top_message
                    .and_then(|key| messages.get(&key))
                    .map_or(0, |message| message.timestamp)
            };
            timestamp(right_dialog).cmp(&timestamp(left_dialog))
        })
        .then_with(|| {
            left.bot_api_dialog_id()
                .unwrap_or(i64::MIN)
                .cmp(&right.bot_api_dialog_id().unwrap_or(i64::MIN))
        })
    });
    previous != list.order
}
