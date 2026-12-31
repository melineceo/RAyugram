//! Separate chat windows share one Telegram session. An individual sender
//! in a channel inbox may have a separate history in addition to the peer.
//! Only the controls that belong to a single conversation move between panes.
//! A pending response is always dispatched to its original pane.
use super::*;
use crate::model::ARCHIVE_ROW_ID;

mod direct;
#[cfg(test)]
mod player_tests;
mod shared;

enum Closed {
    Peer,
    Sender(Box<direct::Closed>),
    Shared(Box<shared::Section>),
}

// Archive is a window containing a list, not a peer. Its selected chat may be
// empty or change. Keep the window identity stable throughout those changes.
#[derive(Default)]
struct ArchiveList {
    panel: ui::archive_preferences::Panel,
    visible: Vec<i64>,
    search: String,
    expanded: bool,
    filter: i32,
}

impl ArchiveList {
    fn exchange(&mut self, app: &mut RAyugramApp) {
        use std::mem::swap;
        swap(&mut self.panel, &mut app.archive_panel);
        swap(&mut self.visible, &mut app.visible_chats);
        swap(&mut self.search, &mut app.search);
        swap(&mut self.expanded, &mut app.story_view.expanded);
        swap(&mut self.filter, &mut app.active_filter_id);
    }
}

#[derive(Default)]
pub(super) struct Windows {
    entries: Vec<Window>,
    rendering: bool,
    rendering_archive: bool,
    rendering_sender: Option<i64>,
    pending_direct:Option<direct::Route>,
    primary: Option<i64>,
    // A native child may request a sibling, but pane exchange must not nest.
    pending_open: Option<(i64,Option<i32>)>,
    // A closed window is only valid in the same authenticated session.
    closed: std::collections::VecDeque<((i64,u64),i64,Closed)>,
}

pub(super) struct Window {
    owner: (i64, u64),
    id: egui::ViewportId,
    focus: bool,
    pane: Box<Pane>,
    archive: Option<Box<ArchiveList>>,
    direct: Option<Box<direct::DirectPane>>,
    shared: Option<Box<shared::Section>>,
    #[cfg(windows)]
    hwnd: isize,
}

macro_rules! pane {
    ($($name:ident : $kind:ty,)*) => {
        #[derive(Default)]
        struct Pane {
            $($name: $kind,)*
            selector: ui::emoji_panel::WindowState,
            player_ui: ui::extras::music::Menus,
        }
        impl Pane {
            fn exchange(&mut self, app: &mut RAyugramApp) {
                $(std::mem::swap(&mut self.$name,&mut app.$name);)*
                self.selector.exchange(&mut app.emoji_panel);
                // A single playback session, independent drafts and hover menus.
                self.voice.exchange_playback(&mut app.voice);
                self.player_ui.exchange(&mut app.extras.music);
            }
        }
    };
}
pane! {
    folder_editor: ui::settings_folders::Editor,
    selected_chat: Option<i64>,
    chat_search: String,
    chat_search_active: bool,
    pending_search_context: Option<(i64, i32, u64)>,
    reply_returns: reply_returns::Stack,
    pending_open_peer: Option<(u64, crate::telegram::directory::Destination)>,
    global_search: crate::telegram::search::SearchState,
    compose_message: Option<(i64, Message, ComposeMode)>,
    reply_data: Option<crate::telegram::reply::Details>,
    quote_options:Option<ui::chats::quote::State>,
    before_edit: Option<crate::text::composer::DraftEmoji>,
    field_editor: ui::chats::field::State,
    scheduled: ui::chats::scheduled::State,
    pending_schedule: Option<ui::chats::planned::Pending>,
    forum: ui::forum::State,
    channel_tools: ui::channel_tools::State,
    channel_settings: ui::channel_settings::State,
    direct_topics: ui::direct_topics::State,
    saved: crate::ui::saved::State,
    history_menu: ui::history_menu::State,
    peer_info: crate::ui::peer_info::State,
    profile_side: crate::ui::peer_info::Side,
    message_report: Option<ui::message_report::Report>,
    delete_candidate: Option<ui::chats::deletion::Dialog>,
    pending_media_send: Option<ui::send_confirmation::Pending>,
    attachments: ui::send_files::State,
    forwarding: ui::forwarding::State,
    voice: ui::voice::State,
    next_reaction_poll: Option<Instant>,
    status_notice: Option<(String, Instant)>,
    translation: crate::ui::translation::State,
}

impl Pane {
    fn visible(&self) -> Option<i64> {
        self.channel_tools
            .discussion
            .as_ref()
            .and_then(|thread| thread.chat())
            .map(|chat| chat.id)
            .or(self.selected_chat)
    }

    fn owns(&self, event: &Event) -> bool {
        if self.profile_side.owns(event) {return true;}
        match event {
            Event::FolderSaved{token,..} => self.folder_editor.owns(*token),
            Event::Extra(_, Ok(crate::telegram::extras::Reply::Author(chat, _))) => {
                self.visible() == Some(*chat)
            }
            Event::GlobalSearchFinished { request_id, .. } => {
                self.global_search.pending == Some(*request_id)
            }
            Event::SearchMessageContext { request_id, .. } => self
                .pending_search_context
                .is_some_and(|(_, _, token)| token == *request_id),
            Event::HistoryMenu { token, .. } => self.history_menu.awaiting(*token),
            // The recipient validates the token, then all views of this inbox update together.
            Event::DirectResult { .. } => false,
            Event::OpenPeer { token, .. } => {
                self.pending_open_peer.is_some_and(|(own, _)| own == *token)
            }
            Event::MessageReport { token, .. } => {
                self.message_report.as_ref().is_some_and(|r| r.awaiting(*token))
                    || self.channel_settings.awaiting_report(*token)
            }
            Event::ChannelTools { chat, token, .. } => self.channel_tools.owns(*chat, *token),
            Event::PeerInfo { chat, token, .. } => {
                self.peer_info.chat == Some(*chat) && self.peer_info.token == *token
            }
            Event::PeerProfilePage { chat,token,.. } => self.peer_info.chat == Some(*chat) && self.peer_info.awaiting(*token),
            Event::ForwardFinished { token, .. } => self.forwarding.awaiting_send(*token),
            Event::CallLogReply { request_id, .. } => self.forwarding.accepts_search(*request_id),
            Event::Forum { chat, token, .. } | Event::DirectTopics { chat, token, .. }
                if self.forwarding.awaiting(*chat, *token) =>
            {
                true
            }
            _ => {
                let id = match event {
                    Event::DirectTextAccepted { chat, .. }
                    | Event::Forum { chat, .. }
                    | Event::ForumCount { chat, .. }
                    | Event::DirectTopics { chat, .. }
                | Event::DirectCount { chat, .. }
                    | Event::PinnedMessagesChanged { chat, .. }
                    | Event::ChatAppearanceChanged(chat) => *chat,
                    Event::NewMessage { chat, .. } => chat.id,
                    Event::AttachmentsFinished { target, .. } => target.chat,
                    Event::LiveHistoryGap(Some(id)) => *id,
                    Event::MessagesLoaded { chat_id, .. }
                    | Event::HistoryUnchanged { chat_id, .. }
                    | Event::LiveMessageWithoutPeer { chat_id, .. }
                    | Event::MessageEdited { chat_id, .. }
                    | Event::MessageSent { chat_id, .. }
                    | Event::SendFailed { chat_id, .. }
                    | Event::ReactionUpdated { chat_id, .. }
                    | Event::ReactionsPolled { chat_id, .. }
                    | Event::ReactionConfirmed { chat_id, .. }
                    | Event::ReactionRollback { chat_id, .. }
                    | Event::MessagesDeleted {
                        chat_id: Some(chat_id),
                        ..
                    }
                    | Event::DiscussionReadOutbox { chat_id, .. }
                    | Event::ChatReadOutbox { chat_id, .. }
                    | Event::ChatRead { chat_id, .. } => *chat_id,
                    _ => return false,
                };
                self.selected_chat == Some(id) || self.visible() == Some(id)
            }
        }
    }
}

impl Windows {
    pub(super) fn update_presence(&mut self,owner:(i64,u64),peer:i64,status:crate::model::Presence){
        for window in self.entries.iter_mut().filter(|w|w.owner==owner){
            window.pane.peer_info.update_presence(peer,status);
            window.pane.profile_side.update_presence(owner,peer,status);
        }
    }

    pub(super) fn has_occupied_call(&self, owner: (i64, u64), chat: i64) -> bool {
        self.entries.iter().any(|w| {
            w.owner == owner
                && w.pane.visible() == Some(chat)
                && w.pane.channel_tools.live.occupied_in(chat)
        })
    }

    pub(super) fn other_chats(&self) -> impl Iterator<Item = i64> + '_ {
        self.entries
            .iter()
            .filter_map(|w| w.pane.visible())
            .chain(self.primary)
    }
}

impl RAyugramApp {
    pub(crate) fn in_chat_window(&self) -> bool {
        self.chat_windows.rendering
    }

    pub(crate) fn in_archive_window(&self) -> bool {
        self.chat_windows.rendering_archive
    }

    pub(super) fn focus_chat_window(&mut self, peer: i64) -> bool {
        // One visible history per peer. A click in Archive can target a
        // conversation that is already open in the primary viewport.
        if self.in_archive_window() && self.chat_windows.primary == Some(peer) {
            self.context.send_viewport_cmd_to(egui::ViewportId::ROOT,egui::ViewportCommand::Focus);
            return true;
        }
        let owner = (self.account.id, self.auth_generation);
        if let Some(window) = self
            .chat_windows
            .entries
            .iter_mut()
            .find(|w| w.owner == owner && w.direct.is_none() && (w.pane.selected_chat == Some(peer)
                || (peer==ARCHIVE_ROW_ID && w.archive.is_some())))
        {
            window.focus = true;
            self.context.request_repaint();
            return true;
        }
        false
    }

    fn remember_closed_peer(&mut self, peer:i64) {
        self.remember_closed(peer, Closed::Peer);
    }

    fn remember_closed(&mut self, peer: i64, kind: Closed) {
        let entries = &mut self.chat_windows.closed;
        if entries.len() == 16 { entries.pop_front(); }
        entries.push_back(((self.account.id, self.auth_generation), peer, kind));
    }

    pub(crate) fn reopen_peer_window(&mut self)->bool {
        if self.passcode.locked() || self.signing_out || self.account.id==0 {return false;}
        while let Some((owner,peer,kind))=self.chat_windows.closed.pop_back(){
            if owner!=(self.account.id,self.auth_generation) {continue;}
            if let Closed::Shared(section) = kind {
                if self.reopen_shared(*section) { return true; }
                continue;
            }
            let available = if peer == ARCHIVE_ROW_ID {
                !self.archived_chats.is_empty() || self.archive_story_counts().0>0
            } else {
                self.chats.iter().chain(&self.archived_chats).any(|c|c.id==peer)
            };
            if !available {continue;}
            if let Closed::Sender(closed) = kind {
                if self.reopen_sender(peer, *closed) { return true; }
                continue;
            }
            self.open_peer_window(peer);
            return true;
        }
        false
    }

    pub(crate) fn open_peer_window(&mut self, peer:i64) {
        self.open_peer_window_at(peer,None)
    }

    pub(crate) fn open_peer_window_at(&mut self,peer:i64,post:Option<i32>){
        if self.in_chat_window() {
            if self.selected_chat!=Some(peer) { self.chat_windows.pending_open=Some((peer,post)); }
            else if let Some(post)=post{ self.open_search_message(peer,post); }
            return;
        }
        if let Some(post)=post && !self.signing_out && !self.passcode.locked()
            && let Some(index)=self.chat_windows.entries.iter().position(|w|w.owner==(self.account.id,self.auth_generation)&&w.direct.is_none()&&w.pane.selected_chat==Some(peer)){
            self.with_chat_window(index, |app,window| {
                window.focus=true;
                app.open_search_message(peer,post);
            });
            self.context.request_repaint();
            return;
        }
        if self.account.id == 0
            || self.signing_out
            || self.passcode.locked()
            || self.focus_chat_window(peer)
        {
            return;
        }
        let is_archive = peer==ARCHIVE_ROW_ID;
        if is_archive {
            if self.archived_chats.is_empty() && self.archive_story_counts().0==0 {return;}
        } else {
            self.ensure_discovery_chat(peer);
            if !self.chats.iter().chain(&self.archived_chats).any(|chat| chat.id == peer) {
                return;
            }
        }
        let owner = (self.account.id, self.auth_generation);
        let mut window = Window {
            owner,
            id: egui::ViewportId::from_hash_of(("peer-window", owner, peer)),
            focus: true,
            pane: Box::default(),
            archive: is_archive.then(Box::default),
            direct:None,
            shared:None,
            #[cfg(windows)]
            hwnd: 0,
        };
        // A chat moved from the current pane retains its reply / draft.
        let moving = self.selected_chat == Some(peer);
        if moving {
            window.pane.exchange(self);
            self.filter_dirty = true;
        }
        self.chat_windows.entries.push(window);
        if !is_archive && (!moving || post.is_some()) {
            self.with_chat_window(self.chat_windows.entries.len() - 1, |app, _| {
                if let Some(post)=post {app.open_search_message(peer,post);} else {app.select_chat(peer);}
            });
        }
        self.watch_open_channel();
        self.context.request_repaint();
    }

    pub(super) fn window_for_event(&self, event: &Event) -> Option<usize> {
        if self.in_chat_window() || self.chat_windows.entries.is_empty() {
            return None;
        }
        match event {
            Event::DirectTopics { chat, token, .. } if self.direct_previews.awaiting(*chat, *token) => {
                return None;
            }
            Event::PeerProfilePage { chat,token,.. } if self.peer_info.chat == Some(*chat) && self.peer_info.awaiting(*token) => {
                return None;
            }
            Event::Forum { chat, token, .. } | Event::DirectTopics { chat, token, .. }
                if self.forwarding.awaiting(*chat, *token) =>
            {
                return None;
            }
            _ => {}
        }
        self.chat_windows
            .entries
            .iter()
            .enumerate()
            .filter(|(_,w)| w.owner == (self.account.id,self.auth_generation))
            .filter(|(_,w)| w.direct.as_ref().map_or_else(|| w.pane.owns(event),|d| d.owns(&w.pane,event)))
            .min_by_key(|(_,w)| w.direct.is_none())
            .map(|(index,_)|index)
    }

    pub(super) fn with_chat_window<R>(
        &mut self,
        index: usize,
        run: impl FnOnce(&mut Self, &mut Window) -> R,
    ) -> R {
        debug_assert!(!self.chat_windows.rendering);
        let mut window = self.chat_windows.entries.remove(index);
        self.chat_windows.rendering = true;
        self.chat_windows.primary = self
            .channel_tools
            .discussion
            .as_ref()
            .and_then(|thread| thread.chat())
            .map(|chat| chat.id)
            .or(self.selected_chat);
        self.chat_windows.rendering_archive = window.archive.is_some();
        let parent_archive = std::mem::replace(&mut self.show_archive, window.archive.is_some());
        if let Some(list) = &mut window.archive {
            list.exchange(self);
        }
        let mut sending = false;
        if let Some(direct)=&mut window.direct {
            direct.exchange(self);
            sending = self.sending.contains(&direct.inbox);
            self.chat_windows.rendering_sender=Some(direct.sender);
        }
        window.pane.exchange(self);
        let result = run(self, &mut window);
        window.pane.exchange(self);
        if let Some(direct)=&mut window.direct {
            direct.owns_send = self.sending.contains(&direct.inbox) && (!sending || direct.owns_send);
            direct.exchange(self);
            self.chat_windows.rendering_sender=None;
        }
        if let Some(list) = &mut window.archive {
            list.exchange(self);
        }
        self.show_archive = parent_archive;
        self.chat_windows.rendering_archive = false;
        self.chat_windows.primary = None;
        self.chat_windows.rendering = false;
        self.chat_windows.entries.insert(index, window);
        if let Some(route)=self.chat_windows.pending_direct.take() {
            self.dispatch_direct(route);
        }
        if let Some((peer,post))=self.chat_windows.pending_open.take(){
            self.open_peer_window_at(peer,post);
        }
        result
    }

    // Account updates such as a gap after reconnect are not tied to one
    // message. Visit each open pane with its own topic, thread and composer.
    pub(crate) fn for_each_child(&mut self, mut apply: impl FnMut(&mut Self)) {
        if self.in_chat_window() {
            return;
        }
        for i in 0..self.chat_windows.entries.len() {
            if self.chat_windows.entries[i].owner == (self.account.id, self.auth_generation) {
                self.with_chat_window(i, |app, _| apply(app));
            }
        }
    }

    pub(crate) fn show_chat_windows(
        &mut self,
        root: &mut egui::Ui,
        visible: &mut ui::chats::FrameMedia,
    ) {
        if self.chat_windows.entries.is_empty() {
            return;
        }
        let owner = (self.account.id, self.auth_generation);
        self.chat_windows.entries.retain(|w| w.owner == owner);
        if self.passcode.locked() || self.signing_out {
            return;
        }
        let ctx = root.ctx().clone();
        let parent_size = ctx.content_rect().size();
        #[cfg(windows)]
        let parent = ctx
            .data(|d| {
                d.get_temp::<(usize, std::thread::ThreadId)>(egui::Id::unique(
                    "main-caption-window",
                ))
            })
            .filter(|(_, thread)| *thread == std::thread::current().id())
            .map_or(0, |(h, _)| h as isize);
        for index in (0..self.chat_windows.entries.len()).rev() {
            let mut navigate = None;
            let close = self.with_chat_window(index, |app, window| {
                if let Some(d) = &window.direct && (app.selected_chat!=Some(d.inbox)
                    || app.direct_channel_admin(d.inbox)!=Some(true)
                    || app.direct_topics.sender(d.inbox).is_none_or(|s|s.id!=d.sender))
                {return true;}
                let archive = window.archive.is_some();
                let peer = if let Some(section) = &window.shared {
                    section.chat.id
                } else if archive {
                    app.visible_chats.clear();
                    app.visible_chats.extend(app.archived_chats.iter().map(|chat| chat.id));
                    if app.selected_chat.is_some_and(|id| !app.chats.iter().chain(&app.archived_chats).any(|c| c.id==id)) {
                        app.close_chat();
                    }
                    ARCHIVE_ROW_ID
                } else if let Some(id) = app.selected_chat
                    && app.chats.iter().chain(&app.archived_chats).any(|c| c.id==id)
                {
                    id
                } else {
                    return true;
                };
                let title = window.shared.as_ref().map_or_else(
                    || app.window_title(), |section| section.title(app));
                // MainWindow::nextInitialChildPosition, clamped to windowMin*.
                use ui::window::{
                    WINDOW_DEFAULT_HEIGHT, WINDOW_DEFAULT_WIDTH, WINDOW_MIN_HEIGHT,
                    WINDOW_MIN_WIDTH,
                };
                #[cfg(windows)]
                let offset = ui::window::child_height_adjustment(parent, app.settings.window_title.native_frame);
                #[cfg(not(windows))]
                let offset = 0.;
                let size = if app.settings.experimental.new_windows_size_as_first {
                    parent_size.max(egui::vec2(WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT + offset))
                } else { egui::vec2(
                    (WINDOW_DEFAULT_WIDTH * 0.75).max(WINDOW_MIN_WIDTH)
                        + if archive { ui::window::COLUMN_MIN_WIDTH_LEFT } else {0.},
                    (WINDOW_DEFAULT_HEIGHT * 0.75).max(WINDOW_MIN_HEIGHT) + offset,
                ) };
                let mut builder = egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_inner_size(size)
                    .with_min_inner_size([WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT + offset])
                    .with_resizable(true);
                if window.shared.is_some() {
                    builder = builder
                        .with_inner_size([size.x.min(shared::MAX_WIDTH), size.y])
                        .with_max_inner_size([shared::MAX_WIDTH, 32767.]);
                }
                let mut close = false;
                ctx.show_viewport_immediate(window.id, builder, |ui, class| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        close = true;
                        return;
                    }
                    if std::mem::take(&mut window.focus) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    #[cfg(windows)]
                    if parent != 0 && class != egui::ViewportClass::EmbeddedWindow {
                        let mut taken = vec![parent];
                        taken.extend(
                            app.chat_windows
                                .entries
                                .iter()
                                .map(|w| w.hwnd)
                                .filter(|&h| h != 0),
                        );
                        let native = app.settings.window_title.native_frame;
                        window.hwnd = ui::window::show_chat_caption(
                            ui,
                            parent,
                            window.hwnd,
                            &title,
                            &taken,
                            native,
                        );
                    }
                    if let Some(section) = &window.shared {
                        navigate = ui::peer_info::show_shared_window(ui, app, &section.chat, section.kind);
                        return;
                    }
                    app.voice.cleanup(app.selected_chat, ui.input(|i| i.focused));
                    ui::chats::show_chat_pane(
                        app,
                        ui,
                        visible,
                        ui::AttachCallbacks {
                            photo: Some(Self::choose_photo),
                            document: Some(Self::choose_document),
                        },
                    );
                    close |= !archive && app.selected_chat.is_none();
                });
                if close && window.shared.is_none() {
                    app.set_global_search(None);
                    if window.direct.is_some() {
                        app.close_emoji_panel();
                        app.voice.cancel_draft();
                        app.cancel_compose();
                    } else {
                        app.remember_closed_peer(peer);
                        app.close_chat();
                    }
                }
                close
            });
            if let Some(navigation) = navigate {
                navigation.open(self);
            }
            if close {
                let window = self.chat_windows.entries.remove(index);
                if let Some(section) = window.shared {
                    self.remember_closed(section.chat.id, Closed::Shared(section));
                    continue;
                }
                if let Some(d) = window.direct {
                    self.remember_sender(window.pane.direct_topics, *d);
                }
                self.watch_open_channel();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn app() -> RAyugramApp {
        let mut app = RAyugramApp::isolated(&egui::Context::default());
        app.account.id = 123;
        app.auth_generation = 9;
        app.screen = Screen::Main;
        app.chats.extend([test_dialog(51), test_dialog(52)]);
        app
    }
    #[test]
    fn stale_dialog_page_preserves_only_the_open_sessions_occupied_call() {
        use crate::telegram::channel_tools::{
            MenuRights,
            live_call::{Change, Summary},
        };
        use crate::telegram::filters::test_filter_dialog;
        const CHAT: i64 = -1_000_000_004_321;
        for child in [false, true] {
            let mut app = app();
            let mut chat = test_dialog(CHAT);
            chat.kind = crate::model::ChatKind::Channel;
            chat.broadcast = true;
            app.chats.push(chat.clone());
            app.selected_chat = Some(CHAT);
            app.channel_tools.live.begin_details(CHAT);
            if child {
                app.open_peer_window(CHAT);
                assert_eq!(app.chat_windows.entries.len(), 1);
                app.selected_chat = Some(51);
            }
            let event = |change| Event::GroupCallChanged {
                account: 123,
                generation: 9,
                change: Box::new(change),
            };
            let refresh = |a: &mut RAyugramApp, joined: bool| {
                let mut field = test_filter_dialog(CHAT);
                field.channel_menu = Some(MenuRights {
                    joined,
                    ..Default::default()
                });
                let mut rows = [chat.clone()];
                a.merge_dialog_fields(&mut rows, vec![field]);
                let menu = a.filter_dialogs[&CHAT].channel_menu.unwrap();
                assert_eq!(rows[0].marks.call_not_empty, menu.call_not_empty);
                assert_eq!(menu.active_call, menu.call_not_empty);
                assert!(!menu.manage_call && !menu.empty_call);
                rows[0].marks.call_not_empty
            };
            let mut call = Summary {
                input: grammers_tl_types::types::InputGroupCall { id: 9, access_hash: 33 },
                title: String::new(),
                count: 0,
                schedule: None,
                rtmp: false,
                listeners_hidden: false,
                version: 1,
            };
            app.handle_event(event(Change::Updated(Some(CHAT), call.clone())));
            assert!(!refresh(&mut app, true));
            call.count = 6;
            call.version += 1;
            app.handle_event(event(Change::Updated(Some(CHAT), call)));
            assert!(refresh(&mut app, true), "child={child}");
            assert!(!refresh(&mut app, false));
            if child {
                app.auth_generation += 1;
                assert!(!refresh(&mut app, true));
                app.auth_generation -= 1;
            }
            app.handle_event(event(Change::Ended(Some(CHAT), 9)));
            assert!(!refresh(&mut app, true));
        }
    }

    #[test]
    fn channel_tool_replies_follow_the_sender_not_the_selected_history() {
        let mut app = app();
        app.selected_chat = Some(51);
        app.open_peer_window(52);
        let (worker, _commands) = crate::telegram::TelegramHandle::capture();
        app.worker = Some(worker);
        let request = |app: &mut RAyugramApp, chat| {
            let token = app.next_request_id();
            app.send(Command::ChannelTools {
                chat, token, request: crate::telegram::channel_tools::Request::Details,
            });
            Event::ChannelTools { chat, token, result: Err("offline".into()) }
        };
        let modal = request(&mut app, 52);
        let side = app.with_chat_window(0, |a, _| request(a, 52));
        let other_peer = app.with_chat_window(0, |a, _| request(a, 51));
        assert_eq!(app.window_for_event(&modal), None);
        assert_eq!(app.window_for_event(&side), Some(0));
        assert_eq!(app.window_for_event(&other_peer), Some(0));
        app.handle_event(other_peer);
        app.handle_event(side);
        app.handle_event(modal);
        let token = app.request_serial;
        let late = Event::ChannelTools { chat: 51, token, result: Err("late".into()) };
        assert_eq!(app.window_for_event(&late), None);
        let moved = request(&mut app, 52);
        app.open_peer_window(51);
        assert_eq!(app.window_for_event(&moved), Some(1));
        app.auth_generation += 1;
        assert_eq!(app.window_for_event(&moved), None);
    }

    #[test]
    fn web_page_updates_follow_the_account_across_history_reply_cache_and_a_detached_composer() {
        use crate::model::{ReplyPreview, WebPageContent, WebPagePreview};
        let mut app = app();
        let mut pending = history_test_message(8);
        pending.web_page = Some(Box::new(WebPagePreview {
            id: 47, above: true, force_small: Some(false), safe: false,
            data: None, pending_until: Some(100),
        }));
        let content = WebPageContent {
            video_poster: false,
            url: "https://example.org".into(), site: "Example".into(), title: "Done".into(),
            description: String::new(), has_large_media: true, default_small: true,
            image: Some(serde_json::from_value(serde_json::json!({
                "id": 72, "kind": "Photo", "width": 320, "height": 120,
                "round": false, "thumbnail_only": true, "spoiler": false
            })).unwrap()),
        };
        app.selected_chat = Some(51);
        app.compose_message = Some((51, pending.clone(), ComposeMode::Reply));
        app.open_peer_window(51);
        app.histories.entry(51).or_default().insert_initial(vec![pending.clone()], false);
        app.reply_previews.insert((51, 8), Some(ReplyPreview { message: pending }));
        app.failed_media.insert((51, 8));
        let ready = |account, id| Event::WebPageChanged {
            account, id, data: Some(Box::new(content.clone())),
        };
        app.handle_event(ready(234, 47));
        app.handle_event(ready(123, 9));
        assert!(app.message(51, 8).unwrap().preview_media().is_none());
        assert!(app.failed_media.contains(&(51, 8)));
        app.handle_event(ready(123, 47));
        let message = app.message(51, 8).unwrap();
        assert_eq!(message.preview_media_id(), Some(72));
        let page = message.web_page.as_ref().unwrap();
        assert!(page.above && !page.compact() && page.pending_until.is_none());
        assert_eq!(app.reply_media_id((51, 8)), Some(72));
        assert!(!app.failed_media.contains(&(51, 8)));
        app.with_chat_window(0, |child, _| {
            assert_eq!(child.compose_message.as_ref().unwrap().1.preview_media_id(), Some(72));
        });
        app.loading_media.insert((51, 8));
        app.handle_event(Event::WebPageChanged {account:123, id:47, data:None});
        assert!(app.message(51, 8).unwrap().web_page.is_none());
        assert!(app.reply_media_id((51, 8)).is_none());
        assert!(!app.loading_media.contains(&(51, 8)));
    }

    #[test]
    fn separate_archive_keeps_its_own_search_and_list_and_does_not_create_a_fake_peer() {
        let mut app=app();
        app.archived_chats.push(test_dialog(67));
        app.active_filter_id=3;
        app.selected_chat=Some(51);
        app.search="primary".into();
        app.visible_chats=vec![51,52];
        app.open_peer_window(ARCHIVE_ROW_ID);
        app.open_peer_window(ARCHIVE_ROW_ID);
        assert_eq!(app.chat_windows.entries.len(),1);
        app.with_chat_window(0, |app,window|{
            assert!(app.show_archive && app.in_archive_window() && window.archive.is_some());
            assert_eq!(app.selected_chat,None);
            assert!(app.search.is_empty());
            assert_eq!(app.active_filter_id,0);
            app.visible_chats.push(67);
            app.chat_search="inside".into();
            app.archive_panel.search=Some(ui::archive_preferences::Scope::Archive);
            app.selected_chat=Some(67);
        });
        assert!(!app.show_archive && !app.in_archive_window());
        assert_eq!(app.visible_chats,[51,52]);
        assert_eq!(app.active_filter_id,3);
        assert_eq!(app.selected_chat,Some(51));
        assert_eq!(app.search,"primary");
        assert!(app.archive_panel.search.is_none());
        assert!(app.focus_chat_window(ARCHIVE_ROW_ID));
        app.with_chat_window(0, |app,_| {
            assert_eq!(app.visible_chats,[67]);
            assert_eq!(app.chat_search,"inside");
            assert!(app.archive_panel.search.is_some());
        });
        app.chat_windows.entries.clear();
        app.remember_closed_peer(ARCHIVE_ROW_ID);
        assert!(app.reopen_peer_window());
        assert!(app.chat_windows.entries[0].archive.is_some());
        app.chat_windows.entries.clear();
        app.archived_chats.clear();
        app.remember_closed_peer(ARCHIVE_ROW_ID);
        assert!(!app.reopen_peer_window());
    }

    #[test]
    fn separate_chat_reuses_session_and_does_not_steal_other_drafts() {
        let mut app = app();
        app.selected_chat = Some(51);
        app.drafts.insert(51, "first".into());
        app.drafts.insert(52, "second".into());
        app.chat_search_active = true;
        app.chat_search = "first query".into();
        app.compose_message = Some((51, history_test_message(10), ComposeMode::Reply));
        app.open_peer_window(51);
        assert_eq!(app.selected_chat, None);
        assert!(!app.chat_search_active && app.compose_message.is_none());
        app.select_chat(52);
        app.chat_search = "other query".into();
        app.open_peer_window(51);
        assert_eq!(app.chat_windows.entries.len(), 1);
        app.with_chat_window(0, |inner, _| {
            assert_eq!(inner.chat_search, "first query");
            assert!(inner.chat_search_active && inner.in_chat_window());
            assert_eq!(inner.compose_message.as_ref().unwrap().1.id, 10);
            assert_eq!(inner.selected_chat, Some(51));
            inner.drafts.insert(51, "edited".into());
            inner.global_search.pending = Some(101);
        });
        app.global_search.pending = Some(102);
        app.handle_event(Event::GlobalSearchFinished {
            request_id: 101,
            result: Err("child".into()),
        });
        assert_eq!(app.global_search.pending, Some(102));
        assert_eq!(
            app.chat_windows.entries[0]
                .pane
                .global_search
                .error
                .as_deref(),
            Some("child")
        );
        assert_eq!(app.selected_chat, Some(52));
        assert_eq!(app.chat_search, "other query");
        assert_eq!(app.drafts[&51], "edited");
        assert_eq!(app.drafts[&52], "second");
        assert!(app.worker.is_none());
        app.clear_account_data();
        assert!(app.chat_windows.entries.is_empty());
    }

    #[test]
    fn detached_search_walks_results_filters_and_closes_only_the_panel() {
        use crate::telegram::search::MessageHit;
        use egui::{Event,Key,Modifiers,PointerButton,Rect,RawInput,Pos2,pos2,vec2};
        let mut app=app();
        let ctx=app.context.clone();
        app.chats[0].kind=crate::model::ChatKind::Group;
        app.selected_chat=Some(51);
        app.drafts.insert(51,"draft".to_owned());
        let h=app.histories.entry(51).or_default();
        h.initialized=true;
        h.messages.extend([history_test_message(1),history_test_message(2)]);
        app.open_peer_window(51);
        app.with_chat_window(0,|app,_|{
            let frame=|app:&mut RAyugramApp,events:Vec<Event>|{
                let mut out=ctx.run_ui(RawInput{
                    screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(600.,480.))),
                    events,..Default::default()
                },|ui|ui::chats::show_chat_pane(app,ui,&mut Default::default(),ui::AttachCallbacks::default()));
                out.textures_delta.clear();
            };
            let idle=|app:&mut RAyugramApp|{for _ in 0..3{frame(app,vec![]);}};
            let click=|app:&mut RAyugramApp,pos:Pos2,button:PointerButton|{
                for pressed in [true,false] {
                    frame(app,vec![Event::PointerMoved(pos), Event::PointerButton{pos,button,pressed,modifiers:Modifiers::NONE}]);
                }
                idle(app);
            };
            let press=|app:&mut RAyugramApp,key:Key,modifiers:Modifiers|{
                for pressed in [true,false]{frame(app,vec![Event::Key{key,physical_key:None,pressed,modifiers,repeat:false}]);}
                idle(app);
            };
            idle(app);
            let toggle=ctx.read_response(egui::Id::unique(("chat-search-toggle",51_i64))).unwrap().rect.center();
            click(app,toggle,PointerButton::Secondary);
            assert!(!app.chat_search_active);
            click(app,toggle,PointerButton::Primary);
            assert!(app.chat_search_active);
            frame(app,vec![Event::Text("Testa".to_owned())]);
            assert_eq!(app.global_search.request.as_ref().unwrap().query,"Testa");
            app.global_search.page.messages=[2,1].map(|id|MessageHit{chat_id:51,id,
                timestamp:1,preview:format!("match {id}"),outgoing:true,style:crate::model::ChatPreviewText{service:true,..Default::default()},..Default::default()}).to_vec();
            app.global_search.page.message_count=Some(2);
            idle(app);
            assert_eq!(app.channel_tools.search.index,Some(0));
            press(app,Key::F3,Modifiers::NONE);
            assert_eq!(app.channel_tools.search.index,Some(1));
            press(app,Key::F3,Modifiers::SHIFT);
            assert_eq!(app.channel_tools.search.index,Some(0));
            click(app,pos2(528.,457.),PointerButton::Primary);
            assert_eq!(app.channel_tools.search.index,Some(1));
            click(app,pos2(155.,457.),PointerButton::Primary);
            assert!(app.channel_tools.search.list);
            click(app,pos2(254.,81.),PointerButton::Secondary);
            assert!(app.channel_tools.search.list);
            click(app,pos2(254.,81.),PointerButton::Primary);
            assert!(!app.channel_tools.search.list);
            assert_eq!(app.channel_tools.search.index,Some(0));
            click(app,pos2(155.,457.),PointerButton::Primary);
            press(app,Key::Escape,Modifiers::NONE);
            assert!(app.chat_search_active && !app.channel_tools.search.list);
            click(app,pos2(70.,457.),PointerButton::Secondary);
            assert!(!app.channel_tools.search.choosing_author());
            click(app,pos2(70.,457.),PointerButton::Primary);
            assert!(app.channel_tools.search.choosing_author());
            frame(app,vec![Event::Text("Testa".to_owned())]);
            idle(app);
            let clear=egui::Id::unique("discussion-search-author").with("clear");
            let rect=ctx.read_response(clear).unwrap().rect;
            assert!(rect.center().y<130.,"query field should not follow row count: {rect:?}");
            click(app,rect.center(),PointerButton::Secondary);
            assert!(ctx.read_response(clear).is_some());
            press(app,Key::Escape,Modifiers::NONE);
            assert!(app.channel_tools.search.choosing_author());
            assert!(ctx.read_response(clear).is_none());
            frame(app,vec![Event::Text("Testa".to_owned())]);
            idle(app);
            click(app,rect.center(),PointerButton::Primary);
            assert!(app.channel_tools.search.choosing_author());
            assert!(ctx.read_response(clear).is_none());
            press(app,Key::Escape,Modifiers::NONE);
            assert!(!app.channel_tools.search.choosing_author());
            click(app,pos2(30.,457.),PointerButton::Secondary);
            assert!(!ui::channel_tools::is_open(app));
            click(app,pos2(30.,457.),PointerButton::Primary);
            assert!(ui::channel_tools::is_open(app));
            press(app,Key::Escape,Modifiers::NONE);
            assert!(app.chat_search_active && !ui::channel_tools::is_open(app));
            press(app,Key::Escape,Modifiers::NONE);
            assert!(!app.chat_search_active);
            assert_eq!(app.selected_chat,Some(51));
            assert_eq!(app.drafts[&51],"draft");
        });
    }

    #[test]
    fn different_windows_only_cancel_their_own_searches() {
        let mut app=app();
        app.selected_chat=Some(51);
        app.open_peer_window(51);
        app.selected_chat=Some(52);
        let (worker,mut commands)=crate::telegram::TelegramHandle::capture();
        app.worker=Some(worker);
        let search=|app:&mut RAyugramApp|app.set_global_search(Some(crate::telegram::search::Request{
            chat:app.selected_chat,query:"one".into(),scope:crate::telegram::search::Scope::Chats,
            chat_type:Default::default(),include_archived:false,saved_tag:None,
        }));
        search(&mut app);
        let main=app.global_search.pending.unwrap();
        let child=app.with_chat_window(0,|a,_|{
            search(a);
            let request=a.global_search.pending.unwrap();
            a.set_global_search(None);
            request
        });
        assert_ne!(child,main);
        assert!(matches!(commands.try_recv().unwrap(),Command::SearchGlobal{request_id,..} if request_id==main));
        assert!(matches!(commands.try_recv().unwrap(),Command::SearchGlobal{request_id,..} if request_id==child));
        assert!(matches!(commands.try_recv().unwrap(),Command::CancelGlobalSearch(id) if id==child));
        assert_eq!(app.global_search.pending,Some(main));
    }

    #[test]
    fn reopen_respects_the_account_and_sixteen_window_limit() {
        let mut app=app();
        for peer in 0..20 {app.remember_closed_peer(peer);}
        assert_eq!(app.chat_windows.closed.len(),16);
        assert_eq!(app.chat_windows.closed.front().unwrap().1,4);
        app.remember_closed_peer(51);
        assert!(app.reopen_peer_window());
        assert!(app.focus_chat_window(51));
        app.remember_closed_peer(52);
        app.auth_generation+=1;
        assert!(!app.reopen_peer_window());
    }

    #[test]
    fn reconnect_refreshes_primary_and_child_but_not_closed_or_paused_histories() {
        let mut app = app();
        app.chats.push(test_dialog(53));
        app.selected_chat = Some(51);
        app.open_peer_window(51);
        app.selected_chat = Some(52);
        app.open_peer_window(52);
        app.selected_chat = Some(53);
        for id in [51, 52, 53, 54] {
            let mut history = History::default();
            history.insert_initial(vec![history_test_message(10)], false);
            history.has_newer = id == 52;
            app.histories.insert(id, history);
        }
        let (worker, mut rx) = crate::telegram::TelegramHandle::capture();
        app.worker = Some(worker);
        app.connecting = false;
        app.connection_failed = false;
        app.handle_event(Event::LiveHistoryGap(None));
        app.handle_event(Event::LiveHistoryGap(None)); // already in flight
        let mut opened = vec![];
        while let Ok(command) = rx.try_recv() {
            if let Command::OpenChat { chat_id, .. } = command {
                opened.push(chat_id);
            }
        }
        opened.sort();
        assert_eq!(opened, [51, 53]);
        assert_eq!(app.selected_chat, Some(53));
        assert_eq!(app.chat_windows.entries[0].pane.selected_chat, Some(51));
        app.loading_messages.clear();
        let mut chats = app.chats.clone();
        for chat in &mut chats {
            chat.top_message = if chat.id == 53 { 10 } else { 11 };
        }
        app.sync_history_from_dialogs(&chats);
        assert!(matches!(
            rx.try_recv(),
            Ok(Command::OpenChat { chat_id: 51, .. })
        ));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn late_delete_after_cache_eviction_only_matches_the_originating_conversation() {
        let mut app = app();
        app.ayu.save_deleted_messages = false;
        app.selected_chat = Some(51);
        app.compose_message = Some((51, history_test_message(44), ComposeMode::Reply));
        app.open_peer_window(51);
        app.selected_chat = Some(52);
        let channel = -1_000_000_000_072;
        for (chat, id) in [(51, 44), (52, 45), (channel, 44)] {
            let mut history = History::default();
            history.insert_initial(vec![history_test_message(id)], false);
            app.histories.insert(chat, history);
        }
        app.handle_event(Event::MessagesDeleted {
            chat_id: None,
            ids: vec![44],
        });
        assert!(app.histories[&51].messages.is_empty());
        assert!(app.histories[&52].deleted.is_empty());
        assert_eq!(app.histories[&channel].messages.len(), 1);
        assert!(app.chat_windows.entries[0].pane.compose_message.is_none());
        assert_eq!(app.selected_chat, Some(52));
    }
}
