use std::collections::{HashSet, VecDeque};

use crate::domain::{
    ConnectionEpoch, HistoryKey, MessageKey, MessageRecord, PeerRecord, RequestId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistoryDirection {
    Initial,
    Older,
    Newer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HistoryCursor {
    pub offset_id: i32,
    pub offset_date: i64,
}

impl HistoryCursor {
    pub const fn new(offset_id: i32) -> Self {
        Self {
            offset_id,
            offset_date: 0,
        }
    }

    pub fn from_message(message: &MessageRecord) -> Self {
        Self {
            offset_id: message.key.id,
            offset_date: message.timestamp,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HistoryPage {
    pub epoch: ConnectionEpoch,
    pub history: HistoryKey,
    pub request_id: RequestId,
    pub direction: HistoryDirection,
    pub peers: Vec<PeerRecord>,
    pub messages: Vec<MessageRecord>,
    pub next_cursor: Option<HistoryCursor>,
    pub exhausted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryWindow {
    key: HistoryKey,
    ids: VecDeque<MessageKey>,
    before: Option<HistoryCursor>,
    after: Option<HistoryCursor>,
    initialized: bool,
    start_reached: bool,
    end_reached: bool,
    max_messages: usize,
}

impl HistoryWindow {
    pub fn new(key: HistoryKey, max_messages: usize) -> Self {
        Self {
            key,
            ids: VecDeque::new(),
            before: None,
            after: None,
            initialized: false,
            start_reached: false,
            end_reached: false,
            max_messages: max_messages.max(1),
        }
    }

    pub fn key(&self) -> HistoryKey {
        self.key
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn initialized(&self) -> bool {
        self.initialized
    }

    pub fn start_reached(&self) -> bool {
        self.start_reached
    }

    pub fn end_reached(&self) -> bool {
        self.end_reached
    }

    pub fn before(&self) -> Option<HistoryCursor> {
        self.before
    }

    pub fn after(&self) -> Option<HistoryCursor> {
        self.after
    }

    pub fn front(&self) -> Option<MessageKey> {
        self.ids.front().copied()
    }

    pub fn back(&self) -> Option<MessageKey> {
        self.ids.back().copied()
    }

    pub fn contains(&self, key: MessageKey) -> bool {
        self.ids.contains(&key)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &MessageKey> {
        self.ids.iter()
    }

    pub(super) fn merge(
        &mut self,
        direction: HistoryDirection,
        messages: &[MessageRecord],
        next_cursor: Option<HistoryCursor>,
        exhausted: bool,
    ) -> bool {
        let previous = self.clone();
        let protected: HashSet<i32> = messages
            .iter()
            .filter(|message| message.is_valid() && message.key.peer == self.key.peer)
            .map(|message| message.key.id)
            .collect();
        self.ids.extend(
            messages
                .iter()
                .filter(|message| message.is_valid() && message.key.peer == self.key.peer)
                .map(|message| message.key),
        );
        self.ids.make_contiguous().sort_by_key(|key| key.id);
        let mut seen = HashSet::with_capacity(self.ids.len());
        self.ids.retain(|key| seen.insert(*key));

        match direction {
            HistoryDirection::Initial => {
                self.initialized = true;
                self.before = if exhausted {
                    None
                } else {
                    next_cursor.or_else(|| {
                        messages
                            .iter()
                            .filter(|message| {
                                message.is_valid() && message.key.peer == self.key.peer
                            })
                            .min_by_key(|message| message.key.id)
                            .map(HistoryCursor::from_message)
                    })
                };
                self.after = None;
                self.start_reached = exhausted;
                self.end_reached = true;
            }
            HistoryDirection::Older => {
                self.before = if exhausted {
                    None
                } else {
                    next_cursor.or_else(|| {
                        messages
                            .iter()
                            .filter(|message| {
                                message.is_valid() && message.key.peer == self.key.peer
                            })
                            .min_by_key(|message| message.key.id)
                            .map(HistoryCursor::from_message)
                    })
                };
                self.start_reached = exhausted;
            }
            HistoryDirection::Newer => {
                self.after = if exhausted {
                    None
                } else {
                    next_cursor.or_else(|| {
                        messages
                            .iter()
                            .filter(|message| {
                                message.is_valid() && message.key.peer == self.key.peer
                            })
                            .max_by_key(|message| message.key.id)
                            .map(HistoryCursor::from_message)
                    })
                };
                self.end_reached = exhausted;
            }
        }

        match direction {
            HistoryDirection::Older => self.trim_newer(&protected),
            HistoryDirection::Initial | HistoryDirection::Newer => {
                self.trim_older(&protected);
            }
        }
        *self != previous
    }

    pub(super) fn insert_live(&mut self, key: MessageKey) -> bool {
        if !key.is_valid() || self.ids.contains(&key) {
            return false;
        }
        if self.after.is_some() && self.ids.back().is_none_or(|last| key.id > last.id) {
            return false;
        }

        let previous = self.clone();
        if let Some(index) = self.ids.iter().position(|item| item.id > key.id) {
            self.ids.insert(index, key);
        } else {
            self.ids.push_back(key);
        }
        self.trim_older(&HashSet::new());
        *self != previous
    }

    pub(super) fn remove(&mut self, key: MessageKey) -> bool {
        let old_len = self.ids.len();
        self.ids.retain(|item| *item != key);
        self.ids.len() != old_len
    }

    fn trim_newer(&mut self, protected: &HashSet<i32>) {
        let mut evicted = false;
        while self.ids.len() > self.max_messages {
            let Some(index) = self
                .ids
                .iter()
                .rposition(|key| !protected.contains(&key.id))
            else {
                break;
            };
            self.ids.remove(index);
            evicted = true;
        }
        if evicted {
            self.end_reached = false;
            self.after = self.ids.back().map(|key| HistoryCursor::new(key.id));
        }
    }

    fn trim_older(&mut self, protected: &HashSet<i32>) {
        let mut evicted = false;
        while self.ids.len() > self.max_messages {
            let Some(index) = self.ids.iter().position(|key| !protected.contains(&key.id)) else {
                break;
            };
            self.ids.remove(index);
            evicted = true;
        }
        if evicted {
            self.start_reached = false;
            self.before = self.ids.front().map(|key| HistoryCursor::new(key.id));
        }
    }
}
