//! The edit history belongs to the original dialog, not to a particular
//! window of messages. A pin can be the only loaded copy of the post.
use super::{Message, RAyugramApp};
use crate::{
    ayu::database::{KeyReceiver, RevisionReceiver, ayu_edits::Key},
    model::MessageRevision,
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Index {
    ids: HashSet<i32>,
    imported: HashSet<Key>,
    ready: bool,
    pending: Option<KeyReceiver>,
    retry: Option<std::time::Instant>,
    // Preserve session-only history when no storage is open or the writer's
    // bounded queue is full. Normal operation retains only row keys here.
    transient: HashMap<i32, Vec<MessageRevision>>,
}

impl Index {
    pub(super) fn merge(&mut self, ids: Vec<i32>) {
        self.ids.extend(ids);
    }
}

impl RAyugramApp {
    #[cfg(windows)]
    pub(super) fn offer_ayu_history(&mut self, frame: &eframe::Frame) {
        if self.ayu.streamer_enabled() || self.passcode.locked() || self.account.id <= 0 {
            return;
        }
        let Some(local) = self
            .local_history
            .as_ref()
            .filter(|_| self.ayu.save_messages_history)
        else {
            self.global_error =
                Some("Сначала включите сохранение истории правок в настройках AyuGram.".into());
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("Выберите ayudata.db из папки tdata AyuGram")
            .add_filter("База AyuGram", &["db"])
            .pick_file()
        else {
            return;
        };
        if rfd::MessageDialog::new()
            .set_parent(frame)
            .set_title("История правок")
            .set_description(format!(
                "Перенести сохранённые версии сообщений для аккаунта {} ({}) в локальную историю RAyugram?\n\nБаза AyuGram останется без изменений.",
                self.account.name, self.account.id))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show() != rfd::MessageDialogResult::Yes {
            return;
        }
        let private = (!self.ayu.save_for_bots).then(|| {
            self.chats
                .iter()
                .chain(&self.archived_chats)
                .filter(|chat| chat.id > 0 && !chat.bot)
                .map(|chat| chat.id)
                .collect()
        });
        if local.import_edits(self.account.id, path, private) {
            self.status_notice =
                Some(("Перенос истории правок…".into(), std::time::Instant::now()));
        } else {
            self.global_error = Some("Локальная история сейчас недоступна.".into());
        }
    }

    // Pins, comments, topics and secondary windows may display the first
    // copy of a post without ever requesting the dialog's deleted messages.
    pub(crate) fn ensure_revision_index(&mut self, chat: i64) {
        if self.account.id <= 0 || self.ayu.streamer_mode || !self.ayu.save_messages_history {
            return;
        }
        let Some(local) = &self.local_history else {
            return;
        };
        let index = &mut self.histories.entry(chat).or_default().revisions;
        if index.ready || index.retry.is_some_and(|t| t > std::time::Instant::now()) {
            return;
        }
        let pending = index
            .pending
            .get_or_insert_with(|| local.revision_keys(self.account.id, chat));
        match pending.try_recv() {
            Ok(Ok(keys)) => {
                index.merge(keys.local);
                index.imported = keys.imported;
                index.ready = true;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            _ => {
                let wait = std::time::Duration::from_secs(3);
                index.retry = Some(std::time::Instant::now() + wait);
                self.context.request_repaint_after(wait);
            }
        }
        index.pending = None;
    }

    pub(super) fn invalidate_imported_edits(&mut self) {
        for history in self.histories.values_mut() {
            let index = &mut history.revisions;
            index.ready = false;
            index.pending = None;
            index.retry = None;
        }
    }

    // A successful refresh after a disconnect may be our only notification
    // of an edit. Never infer a missing version from the new text alone.
    pub(super) fn capture_refreshed_edits(&mut self, chat: i64, incoming: &[Message]) {
        if !self.ayu.save_messages_history {
            return;
        }
        let Some(h) = self.histories.get(&chat) else {
            return;
        };
        let edits = incoming
            .iter()
            .filter(|m| m.edit_date.is_some() && !m.edit_hide && !h.deleted.contains(&m.id))
            .map(|m| (m.id, m))
            .collect::<HashMap<_, _>>();
        if edits.is_empty() {
            return;
        }
        let changed = h
            .messages
            .iter()
            .filter_map(|old| {
                let new = *edits.get(&old.id)?;
                (new.edit_date > old.edit_date && old.formatted != new.formatted)
                    .then(|| (old.clone(), new))
            })
            .collect::<Vec<_>>();
        for (old, new) in changed {
            self.capture_revision(chat, Some(&old), new);
        }
    }

    pub(super) fn capture_revision(&mut self, chat: i64, old: Option<&Message>, new: &Message) {
        if !self.ayu.save_messages_history
            || new.is_service
            || new.edit_hide
            || new.id <= 0
            || new.edit_date.is_none()
        {
            return;
        }
        let previous = old
            .or_else(|| self.channel_tools.pins.cached(chat, new.id))
            .or_else(|| {
                self.discussion(chat)?
                    .history
                    .messages
                    .iter()
                    .find(|m| m.id == new.id)
            });
        let Some(previous) = previous else { return };
        // data_session.cpp checks the author, not the alignment of the
        // bubble. A channel post may be out even though the author is a peer.
        if previous.id != new.id
            || previous.timestamp != new.timestamp
            || previous.local_deleted
            || previous.is_service
            || previous
                .sender_id
                .map_or(previous.outgoing, |id| id == self.account.id)
            || previous.edit_date > new.edit_date
            || previous.formatted.text.is_empty()
            || previous.formatted == new.formatted
            || !self.can_archive_chat(chat)
        {
            return;
        }
        let row = MessageRevision::capture(previous);
        let result = match &self.local_history {
            Some(store) => store.save_revision(self.account.id, chat, new.id, row),
            None => Err(row),
        };
        let index = &mut self.histories.entry(chat).or_default().revisions;
        if let Err(row) = result {
            index.transient.entry(new.id).or_default().push(row);
        } else {
            index.ids.insert(new.id);
        }
    }

    pub(crate) fn has_revisions(&self, chat: i64, m: &Message) -> bool {
        if self.ayu.streamer_mode
            || !self.ayu.save_messages_history
            || m.id <= 0
            || m.edit_hide
            || m.edit_date.is_none()
        {
            return false;
        }
        self.histories.get(&chat).is_some_and(|history| {
            let index = &history.revisions;
            index.ids.contains(&m.id)
                || index.transient.contains_key(&m.id)
                || index.imported.contains(&Key::of(chat, m))
        }) && self.can_archive_chat(chat)
    }

    pub(crate) fn unsaved_revisions(&self, chat: i64, id: i32) -> &[MessageRevision] {
        self.histories
            .get(&chat)
            .and_then(|history| history.revisions.transient.get(&id))
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn revision_page(
        &self,
        chat: i64,
        id: i32,
        before: Option<i64>,
    ) -> Option<RevisionReceiver> {
        let message = self.message(chat, id)?;
        let index = &self.histories.get(&chat)?.revisions;
        let key = Key::of(chat, message);
        let imported = index.imported.contains(&key).then_some(key);
        if !self.has_revisions(chat, message) || (!index.ids.contains(&id) && imported.is_none()) {
            return None;
        }
        Some(
            self.local_history
                .as_ref()?
                .revisions(self.account.id, chat, id, before, imported),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{history_test_message, test_dialog},
        ayu::database::LocalHistoryEvent,
        text::entities::TextWithEntities,
    };

    #[test]
    fn pins_are_archived_before_invalidation_and_stale_edits_do_not_rewind_history() {
        let mut app = RAyugramApp::isolated(&Default::default());
        app.account.id = 8;
        app.ayu.save_messages_history = true;
        let chat = -1000000000088;
        app.selected_chat = Some(chat);
        let mut original = history_test_message(7);
        original.pinned = true;
        original.sender_id = Some(chat);
        let mut edited = original.clone();
        edited.pinned = false;
        edited.edit_date = Some(22);
        edited.formatted = TextWithEntities::plain("Новая версия");
        app.channel_tools.cache_test_pin(chat, original.clone());
        app.handle_event(crate::telegram::Event::MessageEdited {
            chat_id: chat,
            message: edited.clone(),
        });
        assert_eq!(app.unsaved_revisions(chat, 7).len(), 1);
        assert_eq!(
            app.unsaved_revisions(chat, 7)[0].formatted,
            original.formatted
        );
        assert!(app.channel_tools.pins.cached(chat, 7).is_none());
        original.edit_date = Some(21);
        app.handle_event(crate::telegram::Event::MessageEdited {
            chat_id: chat,
            message: original,
        });
        assert_eq!(app.message(chat, 7).unwrap().formatted, edited.formatted);
        assert_eq!(app.unsaved_revisions(chat, 7).len(), 1);
    }

    #[test]
    fn reconnect_records_only_observed_changes_and_imports_require_matching_metadata() {
        let mut app = RAyugramApp::isolated(&Default::default());
        app.account.id = 8;
        app.ayu.save_messages_history = true;
        let chat = -1000000000088;
        let mut original = history_test_message(7);
        original.sender_id = Some(chat);
        let mut edited = original.clone();
        edited.edit_date = Some(22);
        edited.formatted = TextWithEntities::plain("Новая версия");
        let history = app.histories.entry(chat).or_default();
        history.insert_initial(vec![original], false);
        history.revisions.imported.insert(Key::of(chat, &edited));
        assert!(app.has_revisions(chat, &edited));
        let mut other = edited.clone();
        other.timestamp += 1;
        assert!(!app.has_revisions(chat, &other));
        app.capture_refreshed_edits(chat, &[other]);
        other = edited.clone();
        other.sender_id = Some(99);
        assert!(!app.has_revisions(chat, &other));
        assert!(app.unsaved_revisions(chat, 7).is_empty());
        app.capture_refreshed_edits(chat, std::slice::from_ref(&edited));
        app.histories
            .get_mut(&chat)
            .unwrap()
            .reconcile_latest(vec![edited.clone()], false, 7);
        app.capture_refreshed_edits(chat, &[edited]);
        assert_eq!(app.unsaved_revisions(chat, 7).len(), 1);
    }

    #[test]
    fn revisions_survive_either_arrival_order_and_only_match_the_active_account() {
        for local_first in [false, true] {
            let mut app = RAyugramApp::isolated(&Default::default());
            app.account.id = 22;
            app.ayu.save_messages_history = true;
            let mut message = history_test_message(6);
            message.edit_date = Some(10);
            let local = |id| LocalHistoryEvent::Loaded {
                account_id: id,
                chat_id: 5,
                messages: Vec::new(),
                revisions: vec![6],
            };
            app.handle_local_history_event(local(23));
            assert!(!app.has_revisions(5, &message));
            if local_first {
                app.handle_local_history_event(local(22));
            }
            app.histories
                .entry(5)
                .or_default()
                .insert_initial(vec![message.clone()], false);
            if !local_first {
                app.handle_local_history_event(local(22));
            }
            assert!(app.has_revisions(5, &message));
            assert!(!app.has_revisions(4, &message));
            app.histories
                .get_mut(&5)
                .unwrap()
                .reconcile_latest(vec![message.clone()], false, 6);
            assert!(app.has_revisions(5, &message));
            app.ayu.streamer_mode = true;
            assert!(!app.has_revisions(5, &message));
            app.ayu.streamer_mode = false;
            app.ayu.save_messages_history = false;
            assert!(!app.has_revisions(5, &message));
        }
    }

    #[test]
    fn revisions_skip_hidden_unchanged_self_and_excluded_bots_but_allow_channel_authors() {
        let mut app = RAyugramApp::isolated(&Default::default());
        app.account.id = 8;
        app.ayu.save_messages_history = true;
        app.ayu.save_for_bots = false;
        let mut bot = test_dialog(12);
        bot.bot = true;
        app.chats.push(bot);
        let mut old = history_test_message(8);
        old.outgoing = true;
        old.sender_id = Some(8);
        let mut changed = old.clone();
        changed.edit_date = Some(12);
        changed.formatted = TextWithEntities::plain("Правка");
        app.capture_revision(-40, Some(&old), &changed);
        assert!(!app.has_revisions(-40, &changed));
        old.sender_id = Some(-40);
        app.capture_revision(12, Some(&old), &changed);
        assert!(!app.histories.contains_key(&12));
        changed.sender_id = Some(-40);
        changed.edit_hide = true;
        app.capture_revision(-40, Some(&old), &changed);
        changed.edit_hide = false;
        app.capture_revision(-40, Some(&changed), &changed);
        assert!(!app.has_revisions(-40, &changed));
        app.capture_revision(-40, Some(&old), &changed);
        assert!(app.has_revisions(-40, &changed));
        let rows = app.unsaved_revisions(-40, 8);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].formatted, old.formatted);
        assert!(rows[0].saved_at > old.timestamp);
        changed.edit_hide = true;
        assert!(!app.has_revisions(-40, &changed));
    }
}
