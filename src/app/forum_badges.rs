//! Unread state shared by the dialog row, filters, archive and window.
//! Like Data::Forum::preloadTopics, request the first page when a forum enters
//! a list. Visible rows can also refresh their eight latest topic titles.
use super::*;
use crate::telegram::forum_preview::{Page, Preview, TopicState};

impl RAyugramApp {
    pub(super) fn update_forum_badges(&mut self, now: i64, expiry: &mut Option<i64>) {
        // Account for off-screen forums without firing off a request per frame.
        // Work is bounded both here and by the worker's forum semaphore.
        let outstanding = self
            .forum_previews
            .values()
            .filter(|p| p.pending.is_some())
            .count();
        let slots = if self.worker.is_some() && !self.ayu.streamer_mode {
            3usize.saturating_sub(outstanding)
        } else {
            0
        };
        let mut preload = Vec::with_capacity(slots);
        let stamp = Instant::now();
        for chat in self.chats.iter().chain(&self.archived_chats) {
            let Some(dialog) = self.filter_dialogs.get_mut(&chat.id) else {
                continue;
            };
            if !chat.forum {
                dialog.forum_badge = None;
                continue;
            }
            let preview = self.forum_previews.get(&chat.id);
            dialog.forum_badge =
                Some(preview.map_or_else(Default::default, |p| p.badge(dialog.muted, now, expiry)));
            if preload.len() < slots
                && match preview {
                    Some(p) if p.pending.is_some() => false,
                    Some(p) => {
                        let due = p.next_request();
                        if due > stamp {
                            // Hidden rows never paint. Schedule the retry even
                            // if no new dialog update arrives after a read.
                            let at = now + (due - stamp).as_secs() as i64 + 1;
                            *expiry = Some(expiry.map_or(at, |old| old.min(at)));
                            false
                        } else {
                            true
                        }
                    }
                    None => self.forum_previews.len() + preload.len() < 512,
                }
            {
                preload.push((chat.id, chat.top_message, chat.unread));
            }
        }
        for (chat, top, unread) in preload {
            self.request_forum_preview(chat, top, unread);
        }
    }

    pub(super) fn received_forum_preview(&mut self, chat: i64, token: u64, page: Option<Page>) {
        let Some(preview) = self.forum_previews.get_mut(&chat) else {
            return;
        };
        if preview.pending != Some(token) {
            return;
        }
        preview.pending = None;
        let seconds = if let Some(page) = page {
            for topic in &page.topics {
                self.alerts.seed_topic(chat, topic.id, topic.notify);
            }
            preview.topics = Some(page.topics);
            preview.merge(page.counters, page.complete);
            300
        } else {
            // A transient network error must not erase a previously loaded page.
            45
        };
        preview.refresh_after = Instant::now() + Duration::from_secs(seconds);
        self.filter_dirty = true;
    }

    pub(super) fn sync_topic_count(&self, chat: i64, topic: &mut crate::telegram::forum::Topic) {
        if let Some(current) = self
            .forum_previews
            .get(&chat)
            .and_then(|preview| preview.counter_for(topic.id))
        {
            topic.unread = current.displayed();
            topic.counters = Some(current);
        }
    }

    pub(super) fn merge_topic_counts(
        &mut self,
        chat: i64,
        rows: impl IntoIterator<Item = TopicState>,
        complete: bool,
    ) {
        let preview = self
            .forum_previews
            .entry(chat)
            .or_insert_with(|| Preview::new(Instant::now()));
        preview.merge(rows, complete);
        self.filter_dirty = true;
    }

    pub(super) fn update_topic_read(&mut self, chat: i64, topic: Option<i32>, max_id: i32) {
        if let Some(preview) = self.forum_previews.get_mut(&chat) {
            preview.read(topic, max_id);
            self.filter_dirty = true;
        }
        if self.forum.chat == Some(chat) {
            for item in self.forum.topics.iter_mut().chain(&mut self.forum.current) {
                if topic.is_none_or(|id| item.id == id)
                    && let Some(row) = &mut item.counters
                {
                    row.advance(max_id);
                    item.unread = row.displayed();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{history_test_message, test_dialog};
    use crate::telegram::{
        filters::{FilterKind, FilterRules, PeerClass, test_filter_dialog},
        forum_preview::Topic,
    };

    const PEER: i64 = -42;
    fn topic(id: i32, count: i32, until: Option<i32>) -> TopicState {
        TopicState {
            id,
            top: 200 + id,
            read: 100,
            unread: count,
            mention: false,
            until,
        }
    }

    fn app() -> RAyugramApp {
        let mut app = RAyugramApp::isolated(&eframe::egui::Context::default());
        app.screen = Screen::Main;
        app.settings.include_muted_counter_folders = true;
        app.settings.notifications.include_muted_counter = true;
        app.settings.notifications.count_unread_messages = true;
        let mut chat = test_dialog(PEER);
        chat.forum = true;
        chat.kind = crate::model::ChatKind::Group;
        chat.unread = 700_000;
        chat.top_message = 250;
        let mut d = test_filter_dialog(PEER);
        d.class = PeerClass::Group;
        d.folder_id = Some(0);
        d.unread_count = chat.unread;
        d.unread_mark = false;
        d.mute_until = Some(i32::MAX);
        app.filter_dialogs.insert(PEER, d);
        app.chats.push(chat);
        let mut unread = ChatFilter::default_filter();
        unread.id = 3;
        unread.kind = FilterKind::Rules(FilterRules {
            groups: true,
            exclude_read: true,
            ..Default::default()
        });
        app.filters.push(unread);
        app.filter_dirty = true;
        app
    }

    #[test]
    fn forum_unread_counts_all_loaded_topics_before_truncating_names() {
        let mut app = app();
        app.rebuild_filter();
        assert_eq!(app.folder_badge(0), (0, false));
        let mut preview = Preview::new(Instant::now());
        preview.pending = Some(99);
        app.forum_previews.insert(PEER, preview);
        let page = Page {
            topics: vec![],
            counters: (1..=19).map(|id| topic(id, 4, None)).collect(),
            complete: true,
        };
        app.received_forum_preview(PEER, 99, Some(page));
        app.rebuild_filter();
        assert_eq!(app.filter_dialogs[&PEER].display_unread(), 19);
        assert_eq!(app.folder_badge(0), (1, true));
        assert_eq!(app.folder_badge(3), (1, true));
        assert_eq!(app.window_badge(), (76, true));
        assert_eq!(app.archive_back_badge(), Some(("76".into(), true)));
        app.merge_topic_counts(PEER, [topic(20, 2, Some(0)), topic(21, 3, Some(0))], false);
        app.rebuild_filter();
        assert_eq!(app.filter_dialogs[&PEER].display_unread(), 2);
        assert_eq!(app.folder_badge(3), (1, false));
        assert_eq!(app.window_badge(), (81, false));
        app.settings.notifications.include_muted_counter = false;
        assert_eq!(app.window_badge(), (5, false));
        app.settings.notifications.count_unread_messages = false;
        assert_eq!(app.window_badge(), (1, false));
        app.settings.include_muted_counter_folders = false;
        app.update_topic_read(PEER, Some(20), 220);
        app.update_topic_read(PEER, Some(21), 221);
        app.rebuild_filter();
        assert_eq!(app.folder_badge(3), (0, false));
        assert_eq!(app.folder_chat_count(3), 1);
        assert_eq!(app.filter_dialogs[&PEER].display_unread(), 19);
    }

    #[test]
    fn forum_unread_read_and_push_overtake_stale_pages_without_cross_account_changes() {
        let mut app = app();
        let page = [topic(3, 2, None), topic(5, 1, Some(0))];
        app.merge_topic_counts(PEER, page, true);
        let read = |generation| Event::TopicRead {
            account: 0,
            generation,
            chat: PEER,
            topic: 5,
            max_id: 205,
        };
        app.account.id = 0;
        app.auth_generation = 5;
        app.handle_event(read(2));
        app.rebuild_filter();
        assert_eq!(app.window_badge(), (3, false));
        app.handle_event(read(5));
        app.handle_event(read(5));
        app.merge_topic_counts(PEER, page, true);
        app.rebuild_filter();
        assert_eq!(app.window_badge(), (2, true));
        let mut message = history_test_message(260);
        message.forum_topic_id = Some(5);
        let mut chat = app.chats[0].clone();
        chat.top_message = 260;
        let event = Event::NewMessage {
            chat,
            message,
            notification: None,
        };
        app.handle_event(event.clone());
        app.handle_event(event);
        app.merge_topic_counts(PEER, page, false);
        app.rebuild_filter();
        assert_eq!(app.window_badge(), (3, false));
        assert_eq!(app.filter_dialogs[&PEER].display_unread(), 1);
        app.update_topic_read(PEER, None, 260);
        app.rebuild_filter();
        assert_eq!(app.folder_chat_count(3), 0);
    }

    #[test]
    fn forum_unread_deleted_topic_top_can_move_back_without_replaying_old_page() {
        let mut app = app();
        let old = topic(3, 1, Some(0));
        app.merge_topic_counts(PEER, [old], true);
        {
            let preview = app.forum_previews.get_mut(&PEER).unwrap();
            preview.pending = Some(21);
            preview.checked_at = Instant::now();
        }
        app.handle_event(Event::MessagesDeleted {
            chat_id: Some(PEER),
            ids: vec![old.top],
        });
        assert!(app.pending_dialog_refresh.as_ref().unwrap().1.contains(&PEER));
        app.received_forum_preview(
            PEER,
            21,
            Some(Page {
                counters: vec![old],
                topics: vec![],
                complete: true,
            }),
        );
        let preview = &app.forum_previews[&PEER];
        assert_eq!(preview.counter_for(3).unwrap().top, 0);
        assert!(!preview.ready(preview.checked_at, preview.snapshot));
        assert!(preview.ready(preview.next_request(), preview.snapshot));
        let previous = TopicState {
            top: 99,
            unread: 0,
            ..old
        };
        app.merge_topic_counts(PEER, [previous], true);
        app.rebuild_filter();
        assert_eq!(app.folder_chat_count(3), 0);
        assert_eq!(app.forum_previews[&PEER].counter_for(3).unwrap().top, 99);
    }

    #[test]
    fn forum_unread_partial_read_and_mute_survive_inflight_counters() {
        let mut app = app();
        let a = topic(3, 7, Some(0));
        let b = topic(5, 3, None);
        app.merge_topic_counts(PEER, [a, b], true);
        let preview = app.forum_previews.get_mut(&PEER).unwrap();
        preview.pending = Some(20);
        preview.read(Some(3), 200);
        assert_eq!(preview.pending, None);
        preview.pending = Some(21);
        preview.set_until(5, Some(0));
        app.received_forum_preview(
            PEER,
            21,
            Some(Page {
                counters: vec![a, b],
                topics: vec![],
                complete: true,
            }),
        );
        let preview = &app.forum_previews[&PEER];
        assert_eq!(preview.counter_for(5).unwrap().until, Some(0));
        assert_eq!(preview.counter_for(3).unwrap().read, 200);
        app.merge_topic_counts(
            PEER,
            [TopicState {
                read: 200,
                unread: 2,
                ..a
            }],
            false,
        );
        app.merge_topic_counts(PEER, [a], false);
        assert_eq!(
            app.forum_previews[&PEER]
                .counter_for(3)
                .unwrap()
                .displayed(),
            2
        );
    }

    #[test]
    fn forum_unread_inherits_topic_mute_until_expiry_and_counts_mentions_separately() {
        let mut preview = Preview::new(Instant::now());
        preview.topics = Some(vec![Topic {
            id: 3,
            notify: None,
            title: "topic".into(),
            icon: None,
            top_message: 203,
            unread: false,
        }]);
        let mut invalid = topic(4, 77, None);
        invalid.read = 1;
        invalid.mention = true;
        preview.merge([topic(3, 7, Some(50)), invalid], true);
        let mut expiry = Some(60);
        let a = preview.badge(true, 42, &mut expiry);
        assert_eq!(
            (a.topics, a.messages, a.muted_topics, a.mention, expiry),
            (1, 7, 1, true, Some(50))
        );
        let b = preview.badge(true, 50, &mut None);
        assert_eq!((b.topics, b.muted_topics), (1, 0));
        assert!(preview.topics.as_ref().unwrap()[0].unread);
        preview.read(Some(3), 203);
        assert!(!preview.topics.as_ref().unwrap()[0].unread);
        let c = preview.badge(true, 50, &mut None);
        assert_eq!((c.topics, c.mention), (0, true));
    }

    #[test]
    fn archive_unread_contributes_to_title_but_not_all_chats_or_unmuted_badge() {
        let mut app = app();
        app.merge_topic_counts(PEER, [topic(1, 7, Some(0))], true);
        let mut chat = test_dialog(12);
        chat.unread = 100;
        let mut details = test_filter_dialog(12);
        details.unread_count = 100;
        details.folder_id = Some(1);
        details.mute_until = Some(0);
        app.filter_dialogs.insert(12, details);
        app.archived_chats.push(chat);
        app.archived_chats.push(test_dialog(13));
        app.filter_dialogs.insert(13, test_filter_dialog(13)); // manual mark
        app.rebuild_filter();
        assert_eq!(app.folder_badge(0), (1, false));
        assert_eq!(app.folder_chat_count(0), 1);
        assert_eq!(app.window_badge(), (108, false));
        assert_eq!(app.archive_back_badge(), Some(("7".into(), false)));
        assert!(app.window_title().contains("(108)"));
        app.settings.notifications.include_muted_counter = false;
        assert_eq!(app.window_badge(), (7, false));
        app.settings.notifications.count_unread_messages = false;
        assert_eq!(app.window_badge(), (1, false));
        app.settings.notifications.include_muted_counter = true;
        assert_eq!(app.window_badge(), (3, false));
        assert_eq!(app.archive_back_badge(), Some(("1".into(), false)));
    }

    #[test]
    fn archive_back_button_uses_notification_mode_and_never_counts_the_open_folder() {
        let mut app = app();
        app.settings.include_muted_counter_folders = false;
        app.merge_topic_counts(PEER, [topic(1, 1004, None)], true);
        app.rebuild_filter();
        assert_eq!(app.folder_badge(0), (0, false));
        assert_eq!(app.archive_back_badge(), Some(("..04".into(), true)));
        app.settings.notifications.include_muted_counter = false;
        assert_eq!(app.archive_back_badge(), None);
        app.merge_topic_counts(PEER, [topic(2, 8, Some(0))], false);
        app.rebuild_filter();
        assert_eq!(app.archive_back_badge(), Some(("8".into(), false)));
        app.settings.notifications.count_unread_messages = false;
        assert_eq!(app.archive_back_badge(), Some(("1".into(), false)));
        app.ayu.hide_notification_counters = true;
        assert_eq!(app.archive_back_badge(), None);
    }
}
