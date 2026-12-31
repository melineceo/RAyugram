//! Retain only compact, session-local dialog previews. A page of dialogs
//! can be refreshed many times without changing its top message.
use super::RAyugramApp;
use crate::{
    model::Chat,
    telegram::{
        Command,
        dialog_album::{Key, Preview},
    },
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

const CAPACITY: usize = 192;
const IN_FLIGHT: usize = 3;
const RETRY: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(25);

struct Entry {
    key: Key,
    token: Option<u64>,
    preview: Option<Preview>,
    checked_at: Instant,
}

#[derive(Default)]
pub(crate) struct State(HashMap<i64, Entry>);

impl State {
    pub fn get(&self, chat: &Chat) -> Option<&Preview> {
        let key = Key::for_chat(chat)?;
        self.0
            .get(&key.chat)
            .filter(|e| e.key == key)?
            .preview
            .as_ref()
    }

    fn ready(&self, key: Key, now: Instant) -> bool {
        if let Some(old) = self.0.get(&key.chat)
            && old.key == key
            && (old.preview.is_some() || now.duration_since(old.checked_at) < RETRY)
        {
            return false;
        }
        self.0
            .values()
            .filter(|e| e.token.is_some() && now.duration_since(e.checked_at) < TIMEOUT)
            .take(IN_FLIGHT)
            .count()
            < IN_FLIGHT
    }

    fn begin(&mut self, key: Key, token: u64, now: Instant) {
        if self.0.len() >= CAPACITY
            && !self.0.contains_key(&key.chat)
            && let Some(oldest) = self
                .0
                .values()
                .filter(|e| e.token.is_none() || now.duration_since(e.checked_at) >= TIMEOUT)
                .min_by_key(|e| e.checked_at)
                .map(|e| e.key.chat)
        {
            self.0.remove(&oldest);
        }
        self.0.insert(
            key.chat,
            Entry {
                key,
                token: Some(token),
                preview: None,
                checked_at: now,
            },
        );
    }

    pub(super) fn receive(&mut self, key: Key, token: u64, preview: Option<Preview>) {
        if let Some(e) = self.0.get_mut(&key.chat)
            && e.key == key
            && e.token == Some(token)
        {
            e.token = None;
            e.preview = preview;
            e.checked_at = Instant::now();
        }
    }

    pub(super) fn edited(&mut self, chat: i64, id: i32, group: Option<i64>) {
        if let Some(e) = self.0.get(&chat)
            && (Some(e.key.group) == group
                || e.key.top == id
                || e.preview.as_ref().is_some_and(|p| p.members.contains(&id)))
        {
            self.0.remove(&chat);
        }
    }

    pub(super) fn deleted(&mut self, chat: Option<i64>, ids: &HashSet<i32>) {
        self.0.retain(|&peer, e| {
            let same = chat.map_or_else(
                || crate::telegram::non_channel_dialog(peer),
                |id| peer == id,
            );
            !same
                || (!ids.contains(&e.key.top)
                    && e.preview
                        .as_ref()
                        .is_some_and(|p| !p.members.iter().any(|id| ids.contains(id))))
        });
    }
}

impl RAyugramApp {
    pub(crate) fn request_dialog_album(&mut self, key: Key) {
        let now = Instant::now();
        if self.worker.is_none() || self.ayu.streamer_mode || !self.dialog_albums.ready(key, now) {
            return;
        }
        let token = self.next_request_id();
        self.dialog_albums.begin(key, token, now);
        self.send(Command::LoadDialogAlbum {
            account: self.account.id,
            generation: self.auth_generation,
            key,
            token,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_answers_cannot_replace_the_current_album_or_survive_member_edits() {
        let mut row = crate::app::test_dialog(42);
        row.preview_style.album_id = Some(64);
        row.top_message = 9;
        let key = Key::for_chat(&row).unwrap();
        let mut state = State::default();
        let now = Instant::now();
        state.begin(key, 10, now);
        assert!(!state.ready(key, now));
        row.top_message += 1;
        let next = Key::for_chat(&row).unwrap();
        assert!(state.ready(next, now));
        state.begin(next, 11, now);
        state.receive(key, 10, Some(Preview::default()));
        state.receive(next, 10, Some(Preview::default()));
        assert!(state.get(&row).is_none());
        state.receive(
            next,
            11,
            Some(Preview {
                members: vec![6, 9, 10],
                ..Default::default()
            }),
        );
        state.deleted(Some(43), &HashSet::from([6]));
        state.edited(42, 2, Some(4));
        assert!(state.get(&row).is_some());
        state.edited(42, 6, None);
        assert!(state.get(&row).is_none());
        state.begin(next, 12, now);
        state.deleted(None, &HashSet::from([6]));
        state.receive(next, 12, Some(Preview::default()));
        assert!(state.get(&row).is_none());
    }

    #[test]
    fn visible_groups_share_a_limit_and_do_not_spin_on_missing_history() {
        let mut state = State::default();
        let now = Instant::now();
        let key = |chat| Key {
            chat,
            group: 34,
            top: 6,
        };
        for id in 1..=IN_FLIGHT as i64 {
            state.begin(key(id), id as u64, now);
        }
        assert!(!state.ready(key(4), now));
        state.receive(key(1), 1, None);
        assert!(state.ready(key(4), now));
        assert!(!state.ready(key(1), now));
        assert!(state.ready(key(1), now + RETRY + Duration::from_secs(1)));
        for i in 4..=CAPACITY as i64 + 20 {
            state.begin(key(i), 9, now);
            state.receive(key(i), 9, Some(Preview::default()));
        }
        assert_eq!(state.0.len(), CAPACITY);
        assert_eq!(state.0[&2].token, Some(2));
    }
}
