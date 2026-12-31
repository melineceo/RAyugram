//! Keep the preview, per-chat unread count and filter membership on the same
//! revision when Telegram returns an older dialog page after a push.
use super::{Chat, FilterDialog, RAyugramApp};
use crate::telegram::{Command, ReadSnapshot};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

impl RAyugramApp {
    /// History::unknownMessageDeleted requests a dialog even for a non-top
    /// message if it could have contributed to the unread count. Never guess
    /// who sent an unloaded message or decrement the counter twice.
    pub(super) fn refresh_after_deletion(&mut self, peer: Option<i64>, ids: &HashSet<i32>) {
        let mut affected = Vec::new();
        for chat in self.chats.iter().chain(&self.archived_chats) {
            let matches = peer.map_or_else(
                || crate::telegram::non_channel_dialog(chat.id),
                |id| id == chat.id,
            );
            if !matches {
                continue;
            }
            // Account-wide deletion ids must be resolved to an actual chat
            // before using its read position. The caller also routes loaded
            // non-channel messages through this handler with a known peer.
            // AyuGram marks an already loaded incoming item as deleted in
            // place (processMessagesDeleted / processMessageDelete). Replacing
            // that preview with a server page here would jump back a post and
            // change the counter. An explicit refresh is still authoritative.
            let top = chat.top_message;
            let retained = top > 0
                && ids.contains(&top)
                && !chat.outgoing
                && !chat.forum
                && !chat.direct_messages
                && self.ayu.save_deleted_messages
                && (!chat.bot || self.ayu.save_for_bots)
                && !self.pending_message_actions.contains(&(chat.id, top))
                && self
                    .filter_dialogs
                    .get(&chat.id)
                    .is_some_and(|d| d.unread_mentions_count == 0)
                && self.histories.get(&chat.id).is_some_and(|history| {
                    history.messages.iter().any(|m| {
                        m.id == top && !m.outgoing && !m.is_service && m.grouped_id.is_none()
                    })
                });
            let unread = peer.is_some()
                && self.filter_dialogs.get(&chat.id).is_some_and(|d| {
                    (d.unread_count > 0 || d.unread_mentions_count > 0)
                        && ids.iter().any(|&id| {
                            id > d.read_inbox_max_id && id <= top && !(id == top && retained)
                        })
                });
            let topic = peer.is_some()
                && chat.forum
                && self
                    .forum_previews
                    .get_mut(&chat.id)
                    .is_some_and(|preview| preview.deleted(ids));
            if topic {
                self.filter_dirty = true;
                if self.forum.chat == Some(chat.id) {
                    self.forum.needs_refresh = true;
                }
            }
            if topic || unread || (!retained && top > 0 && ids.contains(&top)) {
                affected.push(chat.id);
            }
        }
        if !affected.is_empty() {
            self.queue_dialog_refresh(affected);
        }
    }

    pub(super) fn queue_dialog_refresh(&mut self, affected: impl IntoIterator<Item = i64>) {
        // Do not push back the deadline in a busy chat. A membership update
        // and a deletion within this window need only one getPeerDialogs.
        let now = Instant::now();
        let (deadline, peers) = self
            .pending_dialog_refresh
            .get_or_insert_with(|| (now + Duration::from_millis(250), HashSet::new()));
        peers.extend(affected);
        self.context
            .request_repaint_after(deadline.saturating_duration_since(now));
    }

    // History::shouldBeInChatList and ChannelData::setFlags. A channel
    // can still have a top message after we have left. Don't delete any
    // stored history or remove it from the server's list of filter peers.
    pub(super) fn withdraw_dialog(&mut self, id: i64) {
        if self.selected_chat == Some(id) {
            self.close_chat();
        }
        self.chats.retain(|chat| chat.id != id);
        self.archived_chats.retain(|chat| chat.id != id);
        self.stale_main_dialogs.remove(&id);
        self.filter_dialogs.remove(&id);
        self.refresh_linked_access(id, false);
        self.forum_previews.remove(&id);
        self.direct_channels.remove(&id);
        self.direct_previews.invalidate(id);
        self.alerts.read(id);
        self.filter_dirty = true;
        if self.show_archive && self.archived_chats.is_empty() && self.archive_story_counts().0 == 0
        {
            self.show_archive = false;
        }
    }

    // A channel's direct-message inbox can keep the same avatar and last
    // message across an admin change. Do not wait for a new avatar request.
    fn refresh_linked_access(&mut self, broadcast: i64, allowed: bool) {
        let Some((&id, link)) = self
            .direct_channels
            .iter_mut()
            .find(|(_, link)| link.id == broadcast)
        else {
            return;
        };
        if link.manage_direct != Some(allowed) {
            link.manage_direct = Some(allowed);
            self.reset_direct_access(id);
        }
    }

    pub(super) fn reset_direct_access(&mut self, id: i64) {
        self.direct_previews.invalidate(id);
        self.forget_closed_senders(id, None);
        let reset = |app: &mut Self| {
            if app.direct_topics.chat == Some(id) {
                app.pending_media_send = None;
                app.voice.cancel_draft();
                app.close_emoji_panel();
                app.cancel_compose();
                app.leave_direct_topics();
            }
        };
        self.for_each_child(reset);
        reset(self);
    }

    pub(super) fn flush_pending_dialog_refresh(&mut self, now: Instant) {
        if let Some((at, _)) = &self.pending_dialog_refresh {
            if *at > now {
                self.context.request_repaint_after(*at - now);
                return;
            }
            if let Some((_, mut peers)) = self.pending_dialog_refresh.take() {
                peers.retain(|id| {
                    self.chats
                        .iter()
                        .chain(&self.archived_chats)
                        .any(|c| c.id == *id)
                });
                if !peers.is_empty() {
                    self.send(Command::RefreshDialogPeers(peers));
                }
            }
        }
    }

    pub(super) fn apply_join_notice(&mut self, update: crate::telegram::joined::Update) {
        use crate::telegram::joined::ResultRow;
        let Some(chat) = self
            .chats
            .iter_mut()
            .chain(&mut self.archived_chats)
            .find(|c| update.eligible(self.account.id, c))
        else {
            return;
        };
        match update.row {
            ResultRow::Forbidden if !chat.pinned && chat.pin_order.is_none() => {
                let id = chat.id;
                self.withdraw_dialog(id);
            }
            ResultRow::Joined(notice) if notice.date >= chat.timestamp => {
                chat.preview_style.joined = Some(notice);
                self.sort_chats();
            }
            _ => {}
        }
    }

    /// ApplyInboxReadUpdate checks the folder even on a duplicate receipt.
    /// A count from a different channel pts is not authoritative. Use the
    /// loaded slice only if it covers the read interval or the entire tail.
    pub(super) fn reconcile_inbox_receipt(
        &mut self,
        id: i64,
        folder: Option<i32>,
        through: i32,
        count: &mut Option<i32>,
    ) {
        let dialog = self.filter_dialogs.get(&id);
        let local_folder = dialog.and_then(|d| d.folder_id);
        let moved = folder.is_some_and(|f| f != 0 && local_folder != Some(f));
        let mut refresh = moved;
        if dialog.is_none_or(|d| through > d.read_inbox_max_id)
            && (count.is_none() || local_folder.is_none())
        {
            *count = dialog.and_then(|d| {
                d.folder_id?;
                let history = self.histories.get(&id).filter(|h| h.initialized)?;
                let server = history
                    .messages
                    .iter()
                    .filter(|m| m.id > 0 && !m.local_deleted);
                let oldest = server.clone().map(|m| m.id).min()?;
                let newest = server.clone().map(|m| m.id).max()?;
                let previous = d.read_inbox_max_id;
                if oldest <= previous.saturating_add(1) && newest >= through {
                    let read = server
                        .filter(|m| m.counts_for_inbox() && previous < m.id && m.id <= through)
                        .count();
                    return Some((d.unread_count - read as i32).max(0));
                }
                if history.has_newer || oldest > through {
                    return None;
                }
                let top = self
                    .chats
                    .iter()
                    .chain(&self.archived_chats)
                    .find(|chat| chat.id == id)?
                    .top_message;
                if newest < top {
                    return None;
                }
                Some(server.filter(|m| !m.outgoing && m.id > through).count() as i32)
            });
            refresh |= count.is_none();
        }
        if refresh {
            self.queue_dialog_refresh([id]);
        }
    }

    pub(super) fn merge_dialog_fields(
        &mut self,
        chats: &mut [Chat],
        mut fields: Vec<FilterDialog>,
    ) {
        // Lookup by peer, since getPeerDialogs can omit inaccessible peers.
        let mut incoming: HashMap<_, _> = fields.iter_mut().map(|d| (d.chat_id, d)).collect();
        let current: HashMap<_, _> = self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .map(|c| (c.id, c))
            .collect();
        for chat in chats.iter_mut() {
            // Session::processChat keeps CallNotEmpty when the full call has
            // participants. A late dialogs page can predate the call update.
            // Consult only open panes of this session, never an old row.
            if chat.id < 0
                && !chat.marks.inaccessible
                && ((self.selected_chat == Some(chat.id)
                    && self.channel_tools.live.occupied_in(chat.id))
                    || self.chat_windows.has_occupied_call(
                        (self.account.id, self.auth_generation),
                        chat.id,
                    ))
            {
                let menu = incoming
                    .get_mut(&chat.id)
                    .and_then(|d| d.channel_menu.as_mut());
                if menu.as_ref().is_none_or(|m| m.joined) {
                    chat.marks.call_not_empty = true;
                    if let Some(m) = menu {
                        m.active_call = true;
                        m.call_not_empty = true;
                        m.empty_call = false;
                    }
                }
            }
            let Some(live) = current.get(&chat.id) else {
                continue;
            };
            chat.read_outbox_max_id = chat.read_outbox_max_id.max(live.read_outbox_max_id);
            let Some(dialog) = incoming.get_mut(&chat.id) else {
                continue;
            };
            let old = self.filter_dialogs.get(&chat.id);
            if let Some(old) = old {
                // The filter's temporary "unread while open" flag is local to
                // the pane. Only leaving that dialog should clear it.
                dialog.fake_unread_while_opened = old.fake_unread_while_opened;
            }
            // A cached preview alone is not evidence of a new message:
            // a deleted top message can legitimately move the id backwards.
            let push = if live.top_message > chat.top_message {
                self.histories.get(&chat.id).and_then(|history| {
                    history
                        .messages
                        .iter()
                        .find(|m| m.id == live.top_message && !m.local_deleted)
                })
            } else {
                None
            };
            if push.is_some() {
                crate::chat_ordering::merge_live_chat(chat, live);
            }
            let old_read = old.map_or(0, |d| d.read_inbox_max_id);
            // History::applyDialogFields accepts the server count at the
            // same read position (e.g. after a deletion), never an older one.
            if old_read > dialog.read_inbox_max_id
                || (push.is_some() && old_read == dialog.read_inbox_max_id)
            {
                if let Some(old) = old {
                    dialog.read_inbox_max_id = old_read;
                    dialog.unread_mark = old.unread_mark;
                    dialog.unread_mentions_count = old.unread_mentions_count;
                }
                chat.unread = live.unread;
            } else if push.is_some_and(|m| m.counts_for_inbox() && m.id > dialog.read_inbox_max_id)
            {
                // The page confirmed a newer read, but predates this delivery.
                chat.unread = chat.unread.max(1);
            }
            dialog.unread_count = chat.unread;
        }
        if !self.direct_channels.is_empty() {
            for row in &fields {
                if row.class == crate::telegram::filters::PeerClass::Broadcast
                    && let Some(rights) = row.channel_menu
                {
                    self.refresh_linked_access(row.chat_id, rights.manage_direct);
                }
            }
        }
        self.notification_settings.update_dialogs(chats, &fields);
        self.filter_dialogs
            .extend(fields.into_iter().map(|d| (d.chat_id, d)));
    }

    pub(crate) fn mark_chat_read(&self, chat_id: i64) {
        let snapshot = self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .find(|chat| chat.id == chat_id)
            .map(ReadSnapshot::from)
            .unwrap_or_default();
        self.send(Command::MarkRead { chat_id, snapshot });
    }

    pub(crate) fn mark_all_chats_read(&self) {
        let dialogs = self
            .chats
            .iter()
            .chain(&self.archived_chats)
            .map(|chat| (chat.id, ReadSnapshot::from(chat)))
            .collect();
        self.send(Command::MarkAllRead(dialogs));
    }

    pub(super) fn confirm_read(&mut self, chat_id: i64, snapshot: ReadSnapshot) {
        let Some(chat) = self
            .chats
            .iter_mut()
            .chain(&mut self.archived_chats)
            .find(|chat| chat.id == chat_id)
        else {
            return;
        };
        let newer = chat.top_message > snapshot.top;
        let previous = self
            .filter_dialogs
            .get(&chat_id)
            .map_or(0, |d| d.read_inbox_max_id);
        if previous > snapshot.top || (newer && previous == snapshot.top) {
            return;
        }
        // A read can complete after another message has arrived. Only clear
        // the part covered by this request, and only once.
        let unread = if newer {
            (chat.unread - snapshot.unread.max(0)).max(i32::from(!chat.outgoing && chat.unread > 0))
        } else {
            0
        };
        chat.unread = unread;
        if let Some(dialog) = self.filter_dialogs.get_mut(&chat_id) {
            dialog.read_inbox_max_id = snapshot.top;
        }
        self.update_topic_read(chat_id, None, snapshot.top);
        self.sync_filter_unread(chat_id, unread);
        self.filter_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{history_test_message, test_dialog};
    use crate::telegram::{
        Event,
        filters::{ChatFilter, FilterKind, FilterRules, FolderUnread, test_filter_dialog},
    };

    const PEER: i64 = 42;
    #[test]
    fn dialog_joined_sorts_current_top_preserves_server_cursor_and_unread() {
        use crate::telegram::joined::{ResultRow, test_update};
        const CHANNEL: i64 = -1000000000042;
        let mut app = RAyugramApp::isolated(&eframe::egui::Context::default());
        app.account.id = 7;
        app.auth_generation = 9;
        let mut chat = test_dialog(CHANNEL);
        chat.timestamp = 110;
        chat.top_message = 17;
        chat.unread = 3;
        chat.preview = "пост".into();
        let mut other = test_dialog(31);
        other.timestamp = 120;
        app.chats = vec![other, chat];
        let event = |generation, row| Event::DialogJoined {
            generation,
            update: test_update(CHANNEL, row),
        };
        app.handle_event(event(8, ResultRow::Forbidden));
        assert_eq!(app.chats.len(), 2);
        app.handle_event(event(
            9,
            ResultRow::Joined(std::sync::Arc::new(crate::model::JoinNotice {
                date: 160,
                text: "Вы подписались на канал".into(),
                link: None,
            })),
        ));
        let chat = &mut app.chats[0];
        assert_eq!((chat.id, chat.dialog_timestamp()), (CHANNEL, 160));
        assert_eq!(
            (chat.timestamp, chat.top_message, chat.unread),
            (110, 17, 3)
        );
        assert_eq!(chat.preview, "пост");
        let restored: Chat = serde_json::from_str(&serde_json::to_string(chat).unwrap()).unwrap();
        assert_eq!(restored.dialog_timestamp(), 110);
        chat.timestamp = 161;
        assert!(chat.join_notice().is_none());
        chat.timestamp = 110;
        chat.preview_style.join_service = true;
        assert!(chat.join_notice().is_none());
        chat.pinned = true;
        app.handle_event(event(9, ResultRow::Forbidden));
        assert_eq!(app.chats.len(), 2);
        app.chats[0].pinned = false;
        app.handle_event(event(9, ResultRow::Forbidden));
        assert_eq!(app.chats.len(), 1);
        assert_eq!(app.chats[0].id, 31);
    }

    fn pair(top: i32, read: i32, unread: i32) -> (Chat, FilterDialog) {
        let mut chat = test_dialog(PEER);
        chat.top_message = top;
        chat.preview = format!("message {top}");
        chat.unread = unread;
        let mut fields = test_filter_dialog(PEER);
        fields.unread_count = unread;
        fields.unread_mark = false;
        fields.read_inbox_max_id = read;
        fields.folder_id = Some(0);
        (chat, fields)
    }

    fn loaded(top: i32, read: i32, unread: i32) -> RAyugramApp {
        let mut app = RAyugramApp::isolated(&eframe::egui::Context::default());
        let (chat, fields) = pair(top, read, unread);
        app.chats.push(chat);
        app.filter_dialogs.insert(PEER, fields);
        app
    }

    fn push(app: &mut RAyugramApp, id: i32) {
        app.handle_event(Event::NewMessage {
            chat: pair(id, 0, 1).0,
            message: history_test_message(id),
            notification: None,
        });
    }

    fn received(app: &mut RAyugramApp, id: i32, count: i32) {
        app.handle_event(Event::DialogUnread {
            chat_id: PEER,
            count: Some(count),
            mark: None,
            folder_id: None,
            read_through: Some(id),
        });
    }

    fn check(app: &RAyugramApp, top: i32, read: i32, count: i32) {
        let d = &app.filter_dialogs[&PEER];
        let chat = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == PEER)
            .unwrap();
        assert_eq!(
            (
                chat.top_message,
                d.read_inbox_max_id,
                chat.unread,
                d.unread_count
            ),
            (top, read, count, count)
        );
        let mut filter = ChatFilter::default_filter();
        filter.id = 8;
        filter.kind = FilterKind::Rules(FilterRules {
            groups: true,
            exclude_read: true,
            ..Default::default()
        });
        let mut counts = FolderUnread::default();
        counts.record(&filter, d.folder_id == Some(1), chat.unread, Some(d));
        assert_eq!(
            counts.dialogs,
            usize::from(count > 0 || d.unread_mark || d.fake_unread_while_opened)
        );
        assert_eq!(
            counts.badge(true, false).0,
            usize::from(count > 0 || d.unread_mark)
        );
    }

    #[test]
    fn fresh_push_survives_first_page_next_page_archive_and_filter_refresh() {
        for page in 0..4 {
            let mut app = loaded(101, 101, 0);
            app.loading_chats = page == 0;
            app.chats[0].read_outbox_max_id = 70;
            push(&mut app, 102);
            check(&app, 102, 101, 1);
            let (chat, mut fields) = pair(101, 101, 0);
            if page == 2 {
                fields.folder_id = Some(1);
            }
            let chats = vec![chat];
            // Filter metadata isn't necessarily in the same order as dialogs.
            let filter_dialogs = vec![test_filter_dialog(88), fields];
            app.handle_event(match page {
                2 => Event::ArchiveLoaded {
                    chats,
                    filter_dialogs,
                },
                3 => Event::FilterDialogsLoaded {
                    chats,
                    filter_dialogs,
                    editor_only: vec![],
                },
                _ => Event::DialogsLoaded {
                    chats,
                    filter_dialogs,
                    append: page == 1,
                    has_more: false,
                },
            });
            check(&app, 102, 101, 1);
            let kept = app.chats.first().or(app.archived_chats.first()).unwrap();
            assert_eq!(kept.preview, "message 102");
            assert_eq!(kept.read_outbox_max_id, 70);
        }
    }

    #[test]
    fn delivered_schedule_counts_once_even_after_outbox_receipts_and_late_pages() {
        let send = |app: &mut RAyugramApp, id, scheduled| {
            let mut chat = pair(id, 0, 0).0;
            chat.outgoing = true;
            let mut message = history_test_message(id);
            message.outgoing = true;
            message.filter_meta.from_scheduled = scheduled;
            app.handle_event(Event::NewMessage {
                chat,
                message,
                notification: None,
            });
        };
        let mut app = loaded(100, 100, 0);
        send(&mut app, 101, false);
        check(&app, 101, 100, 0);
        send(&mut app, 102, true);
        send(&mut app, 102, true);
        app.handle_event(Event::ChatReadOutbox {
            chat_id: PEER,
            max_id: 102,
        });
        check(&app, 102, 100, 1);
        assert!(app.chats[0].outgoing);
        let (chat, fields) = pair(101, 101, 0);
        app.handle_event(Event::FilterDialogsLoaded {
            chats: vec![chat],
            filter_dialogs: vec![fields],
            editor_only: vec![],
        });
        check(&app, 102, 101, 1);
        received(&mut app, 102, 0);
        send(&mut app, 102, true);
        check(&app, 102, 102, 0);
    }

    #[test]
    fn covered_inbox_receipt_subtracts_delivered_schedules_but_not_normal_replies() {
        let mut app = loaded(104, 100, 3);
        let mut own = history_test_message(102);
        own.outgoing = true;
        let mut delivered = history_test_message(103);
        delivered.outgoing = true;
        delivered.filter_meta.from_scheduled = true;
        app.histories.entry(PEER).or_default().insert_initial(
            vec![
                history_test_message(101),
                own,
                delivered,
                history_test_message(104),
            ],
            true,
        );
        app.handle_event(receipt(103, None, None));
        check(&app, 104, 103, 1);
        assert!(app.pending_dialog_refresh.is_none());
    }

    #[test]
    fn stale_reads_and_identical_receipts_do_not_undo_new_messages_or_revive_read_chats() {
        let mut app = loaded(100, 95, 5);
        received(&mut app, 100, 0);
        received(&mut app, 98, 2);
        let (chat, fields) = pair(100, 98, 2);
        app.handle_event(Event::FilterDialogsLoaded {
            chats: vec![chat],
            filter_dialogs: vec![fields],
            editor_only: vec![],
        });
        check(&app, 100, 100, 0);
        push(&mut app, 101);
        received(&mut app, 100, 0);
        check(&app, 101, 100, 1);
        received(&mut app, 102, 0);
        push(&mut app, 102);
        check(&app, 102, 102, 0);
        app.handle_event(Event::DialogUnread {
            chat_id: PEER,
            count: None,
            mark: Some(true),
            folder_id: None,
            read_through: None,
        });
        assert!(app.filter_dialogs[&PEER].unread_mark);
        check(&app, 102, 102, 0);
    }

    fn receipt(through: i32, count: Option<i32>, folder: Option<i32>) -> Event {
        Event::DialogUnread {
            chat_id: PEER,
            read_through: Some(through),
            mark: None,
            count,
            folder_id: folder,
        }
    }

    #[test]
    fn mismatched_channel_receipts_use_covered_rows_or_wait_for_the_dialog() {
        // Loaded from the read boundary, with later rows not yet loaded.
        let mut app = loaded(109, 100, 7);
        let mut outgoing = history_test_message(102);
        outgoing.outgoing = true;
        let mut removed = history_test_message(103);
        removed.local_deleted = true;
        let history = app.histories.entry(PEER).or_default();
        history.insert_initial(
            vec![
                history_test_message(101),
                outgoing,
                removed,
                history_test_message(104),
            ],
            true,
        );
        history.has_newer = true;
        app.handle_event(receipt(104, None, None));
        check(&app, 109, 104, 5);
        assert!(app.pending_dialog_refresh.is_none());
        // A second read exceeds the cached range. Keep the count until refreshed.
        app.handle_event(receipt(106, None, None));
        check(&app, 109, 106, 5);
        assert_eq!(
            app.pending_dialog_refresh.as_ref().unwrap().1,
            HashSet::from([PEER])
        );
        let (chat, fields) = pair(109, 106, 3);
        app.handle_event(Event::FilterDialogsLoaded {
            chats: vec![chat],
            filter_dialogs: vec![fields],
            editor_only: vec![],
        });
        check(&app, 109, 106, 3);
    }

    #[test]
    fn receipts_can_recount_a_complete_tail_but_not_an_isolated_push_or_a_stale_page() {
        for (initialized, top, expected) in [(true, 105, 1), (false, 105, 4), (true, 106, 4)] {
            let mut app = loaded(top, 99, 4);
            let mut outgoing = history_test_message(104);
            outgoing.outgoing = true;
            let history = app.histories.entry(PEER).or_default();
            history.insert_initial(
                vec![
                    history_test_message(103),
                    outgoing,
                    history_test_message(105),
                ],
                true,
            );
            history.initialized = initialized;
            app.handle_event(receipt(103, None, None));
            check(&app, top, 103, expected);
            assert_eq!(app.pending_dialog_refresh.is_none(), expected == 1);
        }
    }

    #[test]
    fn duplicate_read_can_signal_an_archive_move_without_overwriting_the_count() {
        let mut app = loaded(107, 105, 2);
        app.handle_event(receipt(105, Some(0), Some(0)));
        assert!(app.pending_dialog_refresh.is_none());
        app.handle_event(receipt(105, Some(0), Some(1)));
        check(&app, 107, 105, 2);
        assert!(app.archived_chats.is_empty());
        let (deadline, ids) = app.pending_dialog_refresh.clone().unwrap();
        assert_eq!(ids, HashSet::from([PEER]));
        let (worker, mut commands) = crate::telegram::TelegramHandle::capture();
        app.worker = Some(worker);
        app.flush_pending_dialog_refresh(deadline);
        assert!(matches!(commands.try_recv(),Ok(Command::RefreshDialogPeers(set)) if set==ids));
        assert!(commands.try_recv().is_err());
        let (chat, mut dialog) = pair(107, 105, 2);
        dialog.folder_id = Some(1);
        app.handle_event(Event::FilterDialogsLoaded {
            chats: vec![chat],
            filter_dialogs: vec![dialog],
            editor_only: vec![],
        });
        check(&app, 107, 105, 2);
        assert!(app.chats.is_empty());
        assert_eq!(app.archived_chats.len(), 1);
        app.handle_event(receipt(106, Some(1), Some(1)));
        check(&app, 107, 106, 1);
        assert!(app.pending_dialog_refresh.is_none());
    }

    #[test]
    fn read_confirmation_does_not_clear_messages_received_while_waiting() {
        let mut app = loaded(100, 95, 5);
        let snapshot = ReadSnapshot::from(&app.chats[0]);
        push(&mut app, 101);
        push(&mut app, 102);
        for _ in 0..2 {
            app.handle_event(Event::ChatRead {
                chat_id: PEER,
                snapshot,
            });
            check(&app, 102, 100, 2);
        }
        received(&mut app, 102, 0);
        app.handle_event(Event::ChatRead {
            chat_id: PEER,
            snapshot,
        });
        check(&app, 102, 102, 0);
    }

    #[test]
    fn peer_change_batches_by_session_and_a_confirmed_departure_drops_the_unread_row() {
        use crate::telegram::filters::InactiveDialog;
        for archive in [false, true] {
            let mut app = loaded(105, 100, 5);
            app.account.id = 9;
            app.auth_generation = 7;
            if archive {
                app.archived_chats = std::mem::take(&mut app.chats);
                app.show_archive = true;
            }
            let changed = |account, generation, chat_id| Event::DialogPeerChanged {
                account,
                generation,
                chat_id,
            };
            app.handle_event(changed(10, 7, PEER));
            app.handle_event(changed(9, 6, PEER));
            app.handle_event(changed(9, 7, 99));
            assert!(app.pending_dialog_refresh.is_none());
            app.handle_event(changed(9, 7, PEER));
            let deadline = app.pending_dialog_refresh.as_ref().unwrap().0;
            app.handle_event(changed(9, 7, PEER));
            assert_eq!(
                app.pending_dialog_refresh,
                Some((deadline, HashSet::from([PEER])))
            );
            let status = |withdrawn| Event::FilterDialogsLoaded {
                chats: vec![],
                editor_only: vec![InactiveDialog {
                    chat: test_dialog(PEER),
                    withdrawn,
                }],
                filter_dialogs: vec![],
            };
            app.handle_event(status(false));
            check(&app, 105, 100, 5);
            app.handle_event(status(true));
            assert!(app.chats.is_empty() && app.archived_chats.is_empty());
            assert!(!app.filter_dialogs.contains_key(&PEER));
            assert!(!app.show_archive);
            app.flush_pending_dialog_refresh(deadline);
            assert!(app.pending_dialog_refresh.is_none());
        }
    }

    #[test]
    fn deleted_dialogs_resolve_account_wide_ids_before_refreshing_unread() {
        let mut app = loaded(115, 105, 10);
        let deletion = |chat_id, ids| Event::MessagesDeleted { chat_id, ids };
        app.handle_event(deletion(None, vec![107]));
        app.handle_event(deletion(Some(PEER), vec![105, 99]));
        assert!(app.pending_dialog_refresh.is_none());
        app.insert_message(PEER, history_test_message(108));
        app.handle_event(deletion(None, vec![108, 108]));
        let (start, ids) = app.pending_dialog_refresh.as_ref().unwrap();
        assert_eq!(ids, &HashSet::from([PEER]));
        let until = *start;
        app.handle_event(deletion(Some(PEER), vec![109, 111]));
        assert_eq!(
            app.pending_dialog_refresh,
            Some((until, HashSet::from([PEER])))
        );
        // The count is not decremented speculatively or twice on duplicates.
        check(&app, 115, 105, 10);
        app.flush_pending_dialog_refresh(until);
        assert!(app.pending_dialog_refresh.is_none());
        let (chat, fields) = pair(115, 105, 7);
        app.handle_event(Event::FilterDialogsLoaded {
            chats: vec![chat],
            filter_dialogs: vec![fields],
            editor_only: vec![],
        });
        check(&app, 115, 105, 7);
    }

    #[test]
    fn deleted_dialogs_batch_archive_and_main_but_do_not_guess_channels() {
        let mut app = loaded(115, 115, 0);
        let mut archived = test_dialog(-1000000000042);
        archived.top_message = 115;
        let channel = archived.id;
        app.archived_chats.push(archived);
        app.handle_event(Event::MessagesDeleted {
            chat_id: None,
            ids: vec![115],
        });
        assert_eq!(
            app.pending_dialog_refresh.as_ref().unwrap().1,
            HashSet::from([PEER])
        );
        app.handle_event(Event::MessagesDeleted {
            chat_id: Some(channel),
            ids: vec![115],
        });
        assert_eq!(
            app.pending_dialog_refresh.as_ref().unwrap().1,
            HashSet::from([PEER, channel])
        );
    }

    #[test]
    fn clearing_local_deletions_drops_the_preview_for_its_owner_even_when_offline() {
        let mut app = loaded(100, 100, 0);
        app.account.id = 7;
        app.ayu.save_deleted_messages = true;
        push(&mut app, 101);
        app.handle_event(Event::MessagesDeleted {
            chat_id: Some(PEER),
            ids: vec![101],
        });
        let clear = |account_id| crate::ayu::database::LocalHistoryEvent::DeletedCleared {
            account_id,
            chat_id: PEER,
        };
        app.handle_local_history_event(clear(8));
        assert_eq!(app.chats[0].preview, "message 101");
        assert!(app.pending_dialog_refresh.is_none());
        app.handle_local_history_event(clear(7));
        assert!(app.chats[0].preview.is_empty());
        assert!(app.histories[&PEER].messages.is_empty());
        assert_eq!(
            app.pending_dialog_refresh.as_ref().unwrap().1,
            HashSet::from([PEER])
        );
    }

    #[test]
    fn saved_incoming_top_survives_unprompted_deletion_until_newer_post_or_dialog_sync() {
        for scoped in [false, true] {
            let mut app = loaded(100, 100, 0);
            app.ayu.save_deleted_messages = true;
            push(&mut app, 101);
            let delete = || Event::MessagesDeleted {
                chat_id: scoped.then_some(PEER),
                ids: vec![101],
            };
            app.handle_event(delete());
            app.handle_event(delete());
            assert!(app.histories[&PEER].messages[0].local_deleted);
            assert!(app.pending_dialog_refresh.is_none());
            assert_eq!(app.chats[0].preview, "message 101");
            check(&app, 101, 100, 1);
            if scoped {
                let (chat, fields) = pair(100, 100, 0);
                app.handle_event(Event::FilterDialogsLoaded {
                    chats: vec![chat],
                    filter_dialogs: vec![fields],
                    editor_only: vec![],
                });
                check(&app, 100, 100, 0);
            } else {
                push(&mut app, 102);
                check(&app, 102, 100, 2);
            }
        }
    }

    #[test]
    fn deletion_refresh_depends_on_existing_history_bot_policy_and_other_affected_ids() {
        for (save, bot, bots, pending, other, refresh) in [
            (true, true, true, false, false, false),
            (true, true, false, false, false, true),
            (false, false, false, false, false, true),
            (true, false, true, true, false, true),
            (true, false, true, false, true, true),
        ] {
            let mut app = loaded(101, 100, 1);
            app.ayu.save_deleted_messages = save;
            app.ayu.save_for_bots = bots;
            push(&mut app, 102);
            app.chats[0].bot = bot;
            if pending {
                app.pending_message_actions.insert((PEER, 102));
            }
            app.handle_event(Event::MessagesDeleted {
                chat_id: Some(PEER),
                ids: if other { vec![101, 102] } else { vec![102] },
            });
            assert_eq!(app.pending_dialog_refresh.is_some(), refresh);
        }
        let mut app = loaded(101, 100, 1);
        app.ayu.save_deleted_messages = true;
        app.handle_event(Event::MessagesDeleted {
            chat_id: Some(PEER),
            ids: vec![101],
        });
        assert!(app.pending_dialog_refresh.is_some());
    }

    #[test]
    fn removed_or_cached_preview_can_move_backwards_and_open_filter_stays_until_leave() {
        for local_deleted in [false, true] {
            let mut app = loaded(110, 105, 5);
            if local_deleted {
                let mut message = history_test_message(110);
                message.local_deleted = true;
                app.insert_message(PEER, message);
            }
            app.selected_chat = Some(PEER);
            app.filter_dialogs
                .get_mut(&PEER)
                .unwrap()
                .fake_unread_while_opened = true;
            let (chat, fields) = pair(105, 105, 0);
            app.handle_event(Event::DialogsLoaded {
                chats: vec![chat],
                filter_dialogs: vec![fields],
                append: false,
                has_more: false,
            });
            check(&app, 105, 105, 0);
            assert!(app.filter_dialogs[&PEER].fake_unread_while_opened);
        }
    }
}
