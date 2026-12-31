//! An inbox belongs to a peer window. An individual sender may additionally
//! have their own window. Never key another peer or a Telegram request by
//! a synthetic chat id just to distinguish those two views.
use super::*;
use crate::ui::direct_topics::State;

pub(super) struct Route {
    chat: i64,
    list: State,
    separate: bool,
}

// Like SavedWindows, retain the identity, not the history or requests.
// Pending actions and confirmation dialogs must not come back on Ctrl+Shift+T.
pub(super) struct Closed {
    list: State,
    draft: Option<String>,
    formatting: Option<crate::text::composer::DraftEmoji>,
}

#[derive(Default)]
pub(super) struct DirectPane {
    pub(super) inbox: i64,
    pub(super) sender: i64,
    history: Option<History>,
    refresh: Option<HistoryRefresh>,
    requests: [Option<u64>; 3],
    loading: [bool; 3],
    draft: Option<String>,
    formatting: Option<crate::text::composer::DraftEmoji>,
    pub(super) owns_send: bool,
}

fn exchange_item<K: Copy + Eq + std::hash::Hash, V>(
    map: &mut HashMap<K, V>,
    key: K,
    other: &mut Option<V>,
) {
    *other = if let Some(value) = other.take() {
        map.insert(key, value)
    } else {
        map.remove(&key)
    };
}

const DIRECTIONS: [HistoryDirection; 3] = [
    HistoryDirection::Initial,
    HistoryDirection::Older,
    HistoryDirection::Newer,
];

impl DirectPane {
    pub(super) fn exchange(&mut self, app: &mut RAyugramApp) {
        let chat = self.inbox;
        exchange_item(&mut app.histories, chat, &mut self.history);
        exchange_item(&mut app.history_refreshes, chat, &mut self.refresh);
        exchange_item(&mut app.drafts, chat, &mut self.draft);
        exchange_item(&mut app.composer_emoji, (chat, None), &mut self.formatting);
        for (index, direction) in DIRECTIONS.into_iter().enumerate() {
            exchange_item(
                &mut app.history_requests,
                (chat, direction),
                &mut self.requests[index],
            );
        }
        for (flag, set) in self.loading.iter_mut().zip([
            &mut app.loading_messages,
            &mut app.loading_older,
            &mut app.loading_newer,
        ]) {
            *flag = if *flag {
                !set.insert(chat)
            } else {
                set.remove(&chat)
            };
        }
    }

    pub(super) fn owns(&self, pane: &Pane, event: &Event) -> bool {
        match event {
            Event::MessagesLoaded {
                chat_id,
                direction,
                request_id,
                ..
            }
            | Event::Error {
                scope:
                    ErrorScope::Messages {
                        chat_id,
                        direction,
                        request_id,
                    },
                ..
            } => {
                *chat_id == self.inbox
                    && DIRECTIONS
                        .iter()
                        .zip(&self.requests)
                        .any(|(d, v)| d == direction && *v == Some(*request_id))
            }
            Event::DirectCount { chat, token, .. }
            | Event::HistoryUnchanged {
                chat_id: chat,
                request_id: token,
            } => *chat == self.inbox && self.requests[0] == Some(*token),
            Event::DirectTopics { chat, token, .. } => {
                pane.direct_topics.loading_page(*chat, *token)
                    || pane.forwarding.awaiting(*chat, *token)
            }
            Event::AttachmentsFinished { target, .. } => {
                target.chat == self.inbox && self.owns_send && target.direct == Some(self.sender)
            }
            Event::MessageSent { chat_id, .. }
            | Event::SendFailed { chat_id, .. }
            | Event::DirectTextAccepted { chat: chat_id, .. } => {
                *chat_id == self.inbox && self.owns_send
            }
            // Live updates are mirrored into all matching copies. Only the
            // primary history processes notifications and dialog counters.
            Event::NewMessage { .. }
            | Event::MessageEdited { .. }
            | Event::MessagesDeleted { .. }
            | Event::LiveMessageWithoutPeer { .. }
            | Event::LiveHistoryGap(_)
            | Event::ChatReadOutbox { .. }
            | Event::ChatRead { .. }
            | Event::DiscussionReadOutbox { .. }
            | Event::PinnedMessagesChanged { .. }
            | Event::ChatAppearanceChanged(_)
            | Event::Extra(_, Ok(crate::telegram::extras::Reply::Author(..))) => false,
            _ => pane.owns(event),
        }
    }
}

impl RAyugramApp {
    pub(in crate::app) fn receive_direct_result(
        &mut self,
        token: u64,
        target: crate::telegram::direct_actions::Target,
        result: Result<crate::telegram::direct_actions::Effect, String>,
    ) {
        use crate::telegram::direct_actions::Effect;
        use crate::ui::direct_topics::{apply_effect, receive};
        let owner = (self.account.id, self.auth_generation);
        let index = self
            .chat_windows
            .entries
            .iter()
            .position(|w| w.owner == owner && w.pane.direct_topics.awaiting(token));
        let accept = |app: &mut Self| receive(app, token, target.clone(), result);
        let Some(effect) = (if let Some(i) = index {
            self.with_chat_window(i, |app, _| accept(app))
        } else {
            accept(self)
        }) else {
            return;
        };
        let chat = target.inbox;
        apply_effect(self, &target, effect);
        for i in 0..self.chat_windows.entries.len() {
            let w = &self.chat_windows.entries[i];
            if w.owner == owner && w.pane.direct_topics.chat == Some(chat) {
                self.with_chat_window(i, |app, _| apply_effect(app, &target, effect));
            }
        }
        if effect == Effect::Removed {
            self.forget_closed_senders(chat, Some(target.id));
            self.direct_topic_drafts.remove(&(chat, Some(target.id)));
            self.direct_formatting.remove(&(chat, Some(target.id)));
        }
        if !matches!(effect, Effect::Access(_)) {
            self.direct_previews.invalidate(chat);
            self.send(Command::RefreshDialog(chat));
        }
    }

    pub(crate) fn detached_inbox(&self) -> Option<i64> {
        self.chat_windows
            .rendering_sender
            .and(self.direct_topics.chat)
    }
    pub(crate) fn open_direct_window(&mut self, chat: i64, sender: Option<i64>) {
        if self.selected_chat != Some(chat)
            || self.direct_topics.chat != Some(chat)
            || self.direct_topics.denied
            || self.account.id == 0
            || self.signing_out
            || self.passcode.locked()
            || self.direct_channel_admin(chat) != Some(true)
            || sender.is_some() && self.direct_topics.peer(chat, sender).is_none()
        {
            return;
        }
        let request = Route {
            chat,
            list: self.direct_topics.separate(sender),
            separate: true,
        };
        if self.in_chat_window() {
            self.chat_windows.pending_direct = Some(request);
        } else {
            self.dispatch_direct(request);
        }
    }

    pub(in crate::app) fn route_direct_tab(&mut self, chat: i64, sender: Option<i64>) -> bool {
        if self.chat_windows.rendering_sender.is_none() {
            return false;
        }
        if self.direct_channel_admin(chat) == Some(true)
            && (sender.is_none() || self.direct_topics.peer(chat, sender).is_some())
        {
            self.chat_windows.pending_direct = Some(Route {
                chat,
                list: self.direct_topics.separate(sender),
                separate: false,
            });
        }
        true
    }

    pub(super) fn remember_sender(&mut self, list: State, pane: DirectPane) {
        if self.direct_channel_admin(pane.inbox) != Some(true)
            || list
                .sender(pane.inbox)
                .is_none_or(|row| row.id != pane.sender)
        {
            return;
        }
        let closed = Closed {
            list: list.separate(Some(pane.sender)),
            draft: pane.draft.filter(|s| !s.is_empty()),
            formatting: pane.formatting,
        };
        self.remember_closed(pane.inbox, super::Closed::Sender(Box::new(closed)));
    }

    pub(super) fn reopen_sender(&mut self, chat: i64, closed: Closed) -> bool {
        if self.direct_channel_admin(chat) != Some(true)
            || !self
                .chats
                .iter()
                .chain(&self.archived_chats)
                .any(|c| c.id == chat && c.direct_messages)
        {
            return false;
        }
        let Some(sender) = closed.list.sender(chat).map(|row| row.id) else {
            return false;
        };
        let list = std::iter::once(&self.direct_topics)
            .chain(
                self.chat_windows
                    .entries
                    .iter()
                    .filter(|w| w.direct.is_none())
                    .map(|w| &w.pane.direct_topics),
            )
            .find(|s| !s.denied && s.peer(chat, Some(sender)).is_some())
            .map_or(closed.list, |s| s.separate(Some(sender)));
        self.dispatch_direct_with_draft(
            Route {
                chat,
                list,
                separate: true,
            },
            closed.draft,
            closed.formatting,
        );
        true
    }

    pub(in crate::app) fn forget_closed_senders(&mut self, chat: i64, sender: Option<i64>) {
        self.chat_windows.closed.retain(|(_, peer, closed)| {
            *peer != chat || !matches!(closed, super::Closed::Sender(s)
                if sender.is_none() || sender == s.list.selected)
        });
    }

    pub(super) fn dispatch_direct(&mut self, route: Route) {
        let previous = route.list.selected.and_then(|id| {
            if !route.separate {
                return None;
            }
            let entries = &mut self.chat_windows.closed;
            let i = entries.iter().rposition(|(owner, chat, closed)| {
                *owner == (self.account.id, self.auth_generation)
                    && *chat == route.chat
                    && matches!(closed, super::Closed::Sender(s) if s.list.selected == Some(id))
            })?;
            let super::Closed::Sender(sender) = entries.remove(i)?.2 else {return None;};
            Some(sender)
        });
        let (text, formatting) = previous
            .map(|c| (c.draft, c.formatting))
            .unwrap_or_default();
        self.dispatch_direct_with_draft(route, text, formatting);
    }

    fn dispatch_direct_with_draft(
        &mut self,
        route: Route,
        draft: Option<String>,
        formatting: Option<crate::text::composer::DraftEmoji>,
    ) {
        let Route {
            chat,
            list,
            separate,
        } = route;
        let owner = (self.account.id, self.auth_generation);
        if owner.0 == 0
            || self.passcode.locked()
            || self.signing_out
            || self.direct_channel_admin(chat) != Some(true)
            || !self
                .chats
                .iter()
                .chain(&self.archived_chats)
                .any(|c| c.id == chat && c.direct_messages)
        {
            return;
        }
        let target = list.selected;
        if let Some(sender) = target
            && list.sender(chat).is_some()
        {
            if let Some(window) = self.chat_windows.entries.iter_mut().find(|w| {
                w.owner == owner
                    && w.direct
                        .as_ref()
                        .is_some_and(|d| d.inbox == chat && d.sender == sender)
            }) {
                window.focus = true;
                self.context.request_repaint();
                return;
            }
            if separate {
                let mut pane = Box::<Pane>::default();
                pane.selected_chat = Some(chat);
                pane.direct_topics = list;
                let index = self.chat_windows.entries.len();
                self.chat_windows.entries.push(Window {
                    owner,
                    id: egui::ViewportId::from_hash_of(("direct-window", owner, chat, sender)),
                    focus: true,
                    pane,
                    archive: None,
                    shared: None,
                    direct: Some(Box::new(DirectPane {
                        inbox: chat,
                        sender,
                        draft,
                        formatting,
                        ..Default::default()
                    })),
                    #[cfg(windows)]
                    hwnd: 0,
                });
                self.with_chat_window(index, |app, _| app.request_initial_history(chat));
                self.watch_open_channel();
                self.context.request_repaint();
                return;
            }
        }
        // The All tab belongs to the primary inbox. If it was moved
        // to another window, bring that specific window to the front.
        if let Some(index) = self.chat_windows.entries.iter().position(|w| {
            w.owner == owner && w.direct.is_none() && w.pane.selected_chat == Some(chat)
        }) {
            self.with_chat_window(index, |app, window| {
                window.focus = true;
                app.select_direct_topic(chat, target);
            });
        } else {
            if self.selected_chat != Some(chat) {
                self.select_chat_inner(chat, target.is_none(), target.is_none());
                if self.selected_chat != Some(chat) {
                    return;
                }
                self.direct_topics = list.separate(None);
            }
            self.select_direct_topic(chat, target);
            if separate {
                self.open_peer_window(chat);
            } else {
                self.context
                    .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            }
        }
        self.context.request_repaint();
    }

    pub(in crate::app) fn update_direct_windows(&mut self, event: &Event, active: bool) {
        if self.in_chat_window() || self.chat_windows.entries.is_empty() {
            return;
        }
        if let Event::LiveHistoryGap(Some(chat)) = event {
            for index in 0..self.chat_windows.entries.len() {
                let w = &self.chat_windows.entries[index];
                if w.owner == (self.account.id, self.auth_generation)
                    && w.direct.as_ref().is_some_and(|d| d.inbox == *chat)
                {
                    self.with_chat_window(index, |app, _| {
                        app.apply_session_event(Event::LiveHistoryGap(Some(*chat)), active)
                    });
                }
            }
            return;
        }
        let owner = (self.account.id, self.auth_generation);
        let preserve = if let Event::MessagesDeleted {
            chat_id: Some(chat),
            ..
        } = event
        {
            self.ayu.save_deleted_messages && self.can_archive_chat(*chat)
        } else {
            false
        };
        for window in self
            .chat_windows
            .entries
            .iter_mut()
            .filter(|w| w.owner == owner)
        {
            let Some(d) = &mut window.direct else {
                continue;
            };
            let state = &mut window.pane.direct_topics;
            match event {
                Event::NewMessage { chat, message, .. }
                    if chat.id == d.inbox && message.topic_peer_id == Some(d.sender) =>
                {
                    let mut msg = message.clone();
                    msg.reactions.set_self_peer_id(owner.0);
                    let history = d.history.get_or_insert_with(History::default);
                    if !history.ids.contains(&msg.id)
                        && let Some(count) = &mut state.messages
                    {
                        *count = count.saturating_add(1);
                    }
                    history.push(msg);
                }
                Event::MessageEdited { chat_id, message } if *chat_id == d.inbox => {
                    if let Some(h) = &mut d.history
                        && h.ids.contains(&message.id)
                    {
                        let mut msg = message.clone();
                        msg.reactions.set_self_peer_id(owner.0);
                        h.push(msg);
                    }
                }
                Event::MessagesDeleted {
                    chat_id: Some(id),
                    ids,
                } if *id == d.inbox => {
                    if let Some(h) = &mut d.history {
                        let deleted = ids
                            .iter()
                            .filter(|id| h.ids.contains(id))
                            .copied()
                            .collect::<HashSet<_>>();
                        if let Some(count) = &mut state.messages {
                            *count = count.saturating_sub(deleted.len() as i32).max(0);
                        }
                        if !deleted.is_empty() {
                            h.mark_deleted(&deleted, preserve);
                        }
                        if window
                            .pane
                            .compose_message
                            .as_ref()
                            .is_some_and(|(_, m, _)| deleted.contains(&m.id))
                        {
                            window.pane.compose_message = None;
                            window.pane.reply_data = None;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types::InputPeerUser;
    const CHAT: i64 = -1_000_000_000_701;
    const CHANNEL: i64 = -1_000_000_000_702;

    fn inbox() -> RAyugramApp {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        app.account.id = 42;
        app.auth_generation = 9;
        app.screen = Screen::Main;
        let mut chat = test_dialog(CHAT);
        chat.kind = crate::model::ChatKind::Group;
        chat.direct_messages = true;
        chat.top_message = 23;
        chat.unread = 3;
        app.chats.push(chat);
        app.direct_channels.insert(
            CHAT,
            crate::telegram::LinkedChannel {
                id: CHANNEL,
                title: "Канал".into(),
                manage_direct: Some(true),
            },
        );
        app.selected_chat = Some(CHAT);
        app.direct_topics.chat = Some(CHAT);
        app.direct_topics.count = Some(2);
        for id in [51, 52] {
            app.direct_topics.rows.push(crate::telegram::saved::Source {
                avatar_peer: None,
                id,
                title: format!("Имя {id}"),
                short_title: None,
                deleted: false,
                peer: InputPeerUser {
                    user_id: id,
                    access_hash: 99,
                }
                .into(),
                pinned: false,
                date: 11,
                top_message: 23,
                unread: false,
                preview: String::new(),
            });
        }
        app
    }

    fn delivered(token: u64, id: i32, topic: i64) -> Event {
        let mut msg = history_test_message(id);
        msg.topic_peer_id = Some(topic);
        Event::MessagesLoaded {
            chat_id: CHAT,
            direction: HistoryDirection::Initial,
            request_id: token,
            messages: vec![msg],
            has_more: false,
        }
    }

    #[test]
    fn direct_window_routes_concurrent_requests_count_and_error_by_token() {
        let mut app = inbox();
        app.request_initial_history(CHAT);
        let key = (CHAT, HistoryDirection::Initial);
        let parent = app.history_requests[&key];
        app.drafts.insert(CHAT, "родитель".into());
        for sender in [51, 52, 51] {
            app.open_direct_window(CHAT, Some(sender));
        }
        assert_eq!(app.chat_windows.entries.len(), 2);
        let token_a = app.with_chat_window(0, |app, _| {
            assert_eq!(app.direct_topics.selected, Some(51));
            assert!(!app.drafts.contains_key(&CHAT));
            app.drafts.insert(CHAT, "первый".into());
            app.history_requests[&key]
        });
        let token_b = app.with_chat_window(1, |app, _| app.history_requests[&key]);
        assert_ne!(parent, token_a);
        assert_ne!(token_a, token_b);
        app.handle_event(Event::DirectCount {
            chat: CHAT,
            token: token_a,
            count: 28,
            read: None,
        });
        app.handle_event(delivered(token_a, 21, 51));
        app.handle_event(Event::Error {
            scope: ErrorScope::Messages {
                chat_id: CHAT,
                direction: HistoryDirection::Initial,
                request_id: token_b,
            },
            message: "нет связи".into(),
        });
        assert_eq!(app.history_requests[&key], parent);
        assert!(app.loading_messages.contains(&CHAT));
        assert_eq!(app.direct_topics.messages, None);
        app.handle_event(delivered(parent, 23, 52));
        app.handle_event(delivered(token_b, 22, 52));
        assert_eq!(app.histories[&CHAT].messages[0].id, 23);
        assert_eq!(app.drafts[&CHAT], "родитель");
        app.with_chat_window(0, |app, _| {
            assert_eq!(app.direct_topics.messages, Some(28));
            assert_eq!(app.histories[&CHAT].messages[0].id, 21);
            assert_eq!(app.drafts[&CHAT], "первый");
        });
        app.with_chat_window(1, |app, _| {
            assert!(!app.loading_messages.contains(&CHAT));
            assert!(!app.histories.contains_key(&CHAT));
            assert!(!app.drafts.contains_key(&CHAT));
        });
    }

    #[test]
    fn direct_window_focus_never_steals_parent_or_switches_recipient() {
        let mut app = inbox();
        app.select_direct_topic(CHAT, Some(52));
        app.open_direct_window(CHAT, Some(51));
        assert!(!app.focus_chat_window(CHAT));
        assert_eq!(app.direct_topics.selected, Some(52));
        app.with_chat_window(0, |app, _| app.select_direct_topic(CHAT, None));
        assert_eq!(app.direct_topics.selected, None);
        assert_eq!(app.selected_chat, Some(CHAT));
        assert_eq!(
            app.chat_windows.entries[0].pane.direct_topics.selected,
            Some(51)
        );
        app.open_direct_window(CHAT, None);
        assert_eq!(app.selected_chat, None);
        assert!(app.focus_chat_window(CHAT));
        assert_eq!(app.chat_windows.entries.len(), 2);
        app.with_chat_window(1, |app, _| app.select_direct_topic(CHAT, Some(52)));
        app.with_chat_window(0, |app, _| app.select_direct_topic(CHAT, None));
        assert_eq!(
            app.chat_windows.entries[0].pane.direct_topics.selected,
            Some(51)
        );
        assert_eq!(
            app.chat_windows.entries[1].pane.direct_topics.selected,
            None
        );
    }

    #[test]
    fn direct_window_reopens_sender_and_local_draft_without_restoring_requests() {
        let mut app = inbox();
        app.select_direct_topic(CHAT, Some(51));
        app.drafts.insert(CHAT, "родитель".into());
        app.open_direct_window(CHAT, Some(51));
        let token = app.with_chat_window(0, |app, _| {
            app.drafts.insert(CHAT, "окно".into());
            app.history_requests[&(CHAT, HistoryDirection::Initial)]
        });
        let close = |app: &mut RAyugramApp| {
            let w = app.chat_windows.entries.pop().unwrap();
            app.remember_sender(w.pane.direct_topics, *w.direct.unwrap());
        };
        close(&mut app);
        assert_eq!(app.drafts[&CHAT], "родитель");
        assert!(app.reopen_peer_window());
        app.handle_event(delivered(token, 24, 51));
        app.with_chat_window(0, |app, _| {
            assert_eq!(app.direct_topics.selected, Some(51));
            assert_eq!(app.drafts[&CHAT], "окно");
            assert!(app.loading_messages.contains(&CHAT));
            assert_ne!(
                app.history_requests[&(CHAT, HistoryDirection::Initial)],
                token
            );
        });
        close(&mut app);
        app.reset_direct_access(CHAT);
        assert!(!app.reopen_peer_window());
    }

    #[test]
    fn direct_recording_is_addressed_only_to_the_active_sender() {
        let mut app = inbox();
        app.select_direct_topic(CHAT, Some(51));
        let (capture, mut commands) = TelegramHandle::capture();
        app.worker = Some(capture);
        let audio = || {
            crate::telegram::Recording::Audio(crate::media::voice::Recording {
                samples: vec![0; 24000],
                rate: 48000,
            })
        };
        let mut message = history_test_message(11);
        message.topic_peer_id = Some(52);
        app.compose_message = Some((CHAT, message, ComposeMode::Reply));
        assert!(app.composer_direct(CHAT).is_err());
        app.send_recording(CHAT, audio(), None);
        app.send_draft_text(CHAT, "проверка".into(), None, None, None);
        assert!(commands.try_recv().is_err());
        assert!(!app.sending.contains(&CHAT));
        assert_eq!(app.drafts[&CHAT], "проверка");
        app.cancel_compose();
        app.send_recording(CHAT, audio(), None);
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::SendVoice {
                account: 42,
                generation: 9,
                chat_id: CHAT,
                direct: Some((51, _)),
                forum: None,
                queue: None,
                ..
            })
        ));
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::AfterAction { .. })
        ));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn direct_window_action_only_updates_matching_sender_and_survives_a_stale_reply() {
        use crate::telegram::direct_actions::{Action, Effect, Target};
        let mut app = inbox();
        app.select_direct_topic(CHAT, Some(52));
        app.open_direct_window(CHAT, Some(51));
        let target = Target {
            inbox: CHAT,
            broadcast: CHANNEL,
            id: 51,
            peer: app.direct_topics.peer(CHAT, Some(51)).unwrap(),
            top: 23,
        };
        let (capture, mut commands) = TelegramHandle::capture();
        app.worker = Some(capture);
        let send = |app: &mut RAyugramApp, action| {
            app.with_chat_window(0, |app, _| {
                crate::ui::direct_topics::submit(app, target.clone(), action)
            })
        };
        let reply = |generation, token, effect| Event::DirectResult {
            account: 42,
            generation,
            token,
            target: target.clone(),
            result: Ok(effect),
        };
        send(&mut app, Action::Unread(true));
        send(&mut app, Action::Remove);
        let Ok(Command::DirectAction {
            token,
            action: Action::Unread(true),
            ..
        }) = commands.try_recv()
        else {
            panic!()
        };
        assert!(commands.try_recv().is_err());
        app.handle_event(reply(8, token, Effect::Unread(true)));
        assert!(!app.direct_topics.rows[0].unread);
        app.handle_event(reply(9, token, Effect::Unread(true)));
        assert!(app.direct_topics.rows[0].unread);
        assert!(!app.direct_topics.rows[1].unread);
        assert!(app.chat_windows.entries[0].pane.direct_topics.rows[0].unread);
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::RefreshDialog(CHAT))
        ));
        app.handle_event(reply(9, token, Effect::Removed));
        assert_eq!(app.direct_topics.count, Some(2));
        send(&mut app, Action::Remove);
        let Ok(Command::DirectAction {
            token,
            action: Action::Remove,
            ..
        }) = commands.try_recv()
        else {
            panic!()
        };
        app.handle_event(reply(9, token, Effect::Removed));
        assert_eq!(app.direct_topics.count, Some(1));
        assert_eq!(app.direct_topics.selected, Some(52));
        assert_eq!(app.direct_topics.rows[0].id, 52);
        assert!(
            app.chat_windows.entries[0]
                .pane
                .direct_topics
                .sender(CHAT)
                .is_none()
        );
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::RefreshDialog(CHAT))
        ));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn direct_window_requires_live_sender_and_permission_and_isolates_failures() {
        let mut app = inbox();
        app.open_direct_window(CHAT, Some(53));
        assert!(app.chat_windows.entries.is_empty());
        app.direct_channels.get_mut(&CHAT).unwrap().manage_direct = Some(false);
        app.open_direct_window(CHAT, Some(51));
        assert!(app.chat_windows.entries.is_empty());
        app.direct_channels.get_mut(&CHAT).unwrap().manage_direct = Some(true);
        app.open_direct_window(CHAT, Some(51));
        app.drafts.insert(CHAT, "основной".into());
        app.with_chat_window(0, |app, _| {
            app.sending.insert(CHAT);
        });
        app.handle_event(Event::SendFailed {
            chat_id: CHAT,
            draft: "окно".into(),
            error: "ошибка".into(),
        });
        assert_eq!(app.drafts[&CHAT], "основной");
        app.with_chat_window(0, |app, _| assert_eq!(app.drafts[&CHAT], "окно"));
        app.reset_direct_access(CHAT);
        assert!(
            app.chat_windows.entries[0]
                .pane
                .direct_topics
                .chat
                .is_none()
        );
    }
}
