use std::time::Instant;

use chrono::{Local, NaiveDate, TimeZone};
use eframe::egui::{self, Align2, FontId, Rect, Response, Sense, Vec2};

use super::{
    assets,
    theme::{color, semibold},
    widgets,
};
use crate::{
    app::RAyugramApp,
    model::{Chat, ChatKind, PollChoice},
    telegram::{
        Command,
        channel_tools::{Details, Entry, Page, Request},
    },
};

pub(super) mod admins;
pub(super) mod log;
mod welcome;
mod preview;
pub(super) mod statistics;
pub(crate) mod discussion;
pub(crate) mod paid;
pub(crate) mod send_as;
pub(crate) mod pins;
#[cfg(test)]
mod recovery_tests;

/// The first dialog page and an async Details request can finish in either order.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum PeerSync {
    #[default]
    Unknown,
    Waiting,
    Arrived,
}

#[derive(Default)]
pub(crate) struct State {
    // Commands can concern a different peer from the open history. Keep
    // in-flight requests with the pane, even when it becomes a new window.
    in_flight: std::cell::RefCell<std::collections::HashSet<(i64, u64)>>,
    pub(super) giveaways: super::chats::giveaway::State,
    pub(crate) live: super::calls::live::State,
    pub(crate) paid: paid::State,
    send_as: send_as::State,
    pub(crate) default_reaction_limit: usize,
    details: Option<Details>,
    detail_chat: Option<i64>,
    detail_pending: Option<u64>,
    detail_peer: PeerSync,
    // Distinguish an active-call transition in a fresh dialogs slice from
    // an unchanged, potentially stale, server hint.
    call_hint: Option<(i64, bool)>,
    pub(crate) pins: pins::State,
    panel: Option<Panel>,
    log: Option<log::Screen>,
    stats: Option<statistics::Screen>,
    stats_export: statistics::export::State,
    welcome: Option<welcome::Screen>,
    pub(crate) discussion: Option<discussion::Discussion>,
    pub(crate) search: discussion::Search,
    discussion_drafts: std::collections::HashMap<(i64, i32), String>,
    pub(crate) discussion_back: Option<(i64, i64, i32)>,
    admins: Option<admins::Panel>,
}

impl State {
    pub(crate) fn connection_started(&mut self) {
        self.send_as.reconnect(self.in_flight.get_mut());
        let reload_call = self.detail_chat.is_some_and(|id| self.live.active_in(id));
        if let Some((chat, token)) = self.live.reconnect() {
            self.in_flight.get_mut().remove(&(chat, token));
        }
        if (reload_call || self.details.as_ref().and_then(|d| d.rights).is_some_and(|rights| rights.send_as.is_some()))
            && self.detail_pending.is_none() {
            self.detail_chat = None;
        }
        // Keep successful reads and pin history for a warm roomless chat.
        // Re-resolve an active room since it may have ended or been replaced.
        if let (Some(chat), Some(token)) = (self.detail_chat, self.detail_pending.take()) {
            self.in_flight.get_mut().remove(&(chat, token));
        }
        if self.details.is_none() {
            self.detail_chat = None;
        }
        self.detail_peer = PeerSync::Unknown;
    }

    pub(crate) fn history_resumed(&mut self, chat: i64) {
        if self.detail_chat == Some(chat) && self.detail_pending.is_none() && self.details.is_none() {
            self.detail_chat = None;
        }
    }

    pub(crate) fn dialogs_synced(&mut self, chats: &[Chat]) {
        if let Some(chat) = self.detail_chat.filter(|id| *id < 0)
            && let Some(row) = chats.iter().find(|row| row.id == chat)
        {
            let on = row.marks.call_not_empty;
            let previous = self.call_hint.replace((chat, on));
            if on && previous != Some((chat, true)) && !self.live.active_in(chat)
                && self.detail_pending.is_none() && self.details.is_some()
            {
                // Missed UpdateGroupCall while offline. A nonempty flag alone
                // is insufficient to join: first obtain the new InputGroupCall.
                self.detail_chat = None;
            }
        }
        if self.details.is_none() && self.detail_peer != PeerSync::Arrived
            && let Some(chat) = self.detail_chat
            && chats.iter().any(|row| row.id == chat)
        {
            // A genuine server error must not be retried on every dialog refresh.
            if self.detail_peer == PeerSync::Waiting {
                self.detail_chat = None;
            }
            self.detail_peer = PeerSync::Arrived;
        }
    }

    pub(crate) fn sent(&self, chat: i64, token: u64) {
        self.in_flight.borrow_mut().insert((chat, token));
    }

    pub(crate) fn owns(&self, chat: i64, token: u64) -> bool {
        self.in_flight.borrow().contains(&(chat, token))
    }

    pub(crate) fn log_open(&self) -> bool {
        self.log.is_some()
    }

    pub(crate) fn leave_log(&mut self) {
        self.log = None;
    }
}

pub(super) fn log_chat(app: &RAyugramApp) -> Option<Chat> {
    let state = app.channel_tools.log.as_ref()?;
    let id = state.chat;
    app.chats.iter().chain(&app.archived_chats).find(|c| c.id == id)
        .or_else(|| app.discussion(id).and_then(|thread| thread.chat()))
        .or(state.linked.as_ref()).cloned()
}

#[cfg(test)]
impl State {
    pub(crate) fn cache_test_pin(&mut self, chat: i64, pin: crate::model::Message) {
        self.detail_chat = Some(chat);
        self.pins.select(chat);
        self.pins.history.insert_initial(vec![pin], false);
    }

    pub(super) fn comments_post(&self) -> Option<(i64, i32)> {
        self.discussion.as_ref().map(|thread| thread.source)
    }
}

pub(super) fn show_members(app:&mut RAyugramApp, chat:i64, broadcast:bool) {
    app.channel_tools.panel=None;
    app.channel_tools.admins=Some(admins::Panel::roster(app,chat,broadcast));
}

pub(super) fn show_removed(app:&mut RAyugramApp,chat:i64) {
    app.channel_tools.panel=None;
    app.channel_tools.admins=Some(admins::Panel::removed(app,chat));
}

pub(super) fn show_exceptions(app:&mut RAyugramApp,chat:i64) {
    app.channel_tools.panel=None;
    app.channel_tools.admins=Some(admins::Panel::exceptions(app,chat));
}

pub(super) fn participants_open(app:&RAyugramApp)->bool{
    app.channel_tools.admins.is_some()
}

pub(crate) fn is_open(app: &RAyugramApp) -> bool {
    app.channel_tools.send_as.open() || app.channel_tools.paid.active() || app.channel_tools.stats.is_some() || app.channel_tools.welcome.is_some() || app.channel_tools.log.is_some() || app.channel_tools.panel.is_some() || app.channel_tools.admins.is_some() || super::chats::giveaway::is_open(app)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode {
    Admins,
    Log,
    PollResults(i32),
    Comments(i32),
    Date,
}

struct Panel {
    chat: i64,
    mode: Mode,
    pending: Option<u64>,
    entries: Vec<Entry>,
    error: Option<String>,

    original: String,
    date: NaiveDate,
    initial_date: NaiveDate,
    calendar_year: Option<i32>,
    poll: Option<PollResults>,
}

struct PollResults {
    options: Vec<PollChoice>,
    selected: usize,
    next: Option<String>,
}

impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Admins => "Администраторы",
            Self::Log => "Недавние действия",
            Self::PollResults(_) => "Результаты опроса",
            Self::Comments(_) => "Комментарии",
            Self::Date => "Перейти к дате",
        }
    }

    fn is_section(self) -> bool {
        matches!(self, Self::PollResults(_))
    }
}

pub(in crate::ui) fn welcoming(app:&RAyugramApp,chat:i64)->bool{
    app.channel_tools.welcome.as_ref().is_some_and(|s|s.matches(app,chat))
}

pub(in crate::ui) fn open_welcome(app:&mut RAyugramApp, chat:i64){
    if app.selected_chat != Some(chat) && app.discussion(chat).is_none() {
        if let Some(data)=super::peer_info::linked_chat(app,chat){app.select_discovered_chat(data);}
        else{app.select_chat(chat);}
    }
    app.emoji_panel.change_chat();
    app.peer_info=Default::default();
    app.chat_search_active=false;
    app.channel_tools.panel=None;
    app.channel_tools.admins=None;
    app.channel_tools.log=None;
    app.channel_tools.welcome=Some(welcome::Screen::new(app,chat));
    app.context.request_repaint();
}

pub(crate) fn open(app: &mut RAyugramApp, chat: i64, mode: Mode) {
    if mode == Mode::Log {
        if admin_access(app, chat) != crate::telegram::channel_tools::AdminAccess::Log { return; }
        // EditPeerInfo::showSection does not open or read the underlying history.
        // Keep the current chat, search and forum selection for the Back action.
        let mut state = log::Screen::new(chat);
        state.linked = super::peer_info::linked_chat(app,chat);
        if state.linked.is_none() && app.discussion(chat).is_none()
            && !app.chats.iter().chain(&app.archived_chats).any(|c| c.id == chat) {
            return;
        }
        app.emoji_panel.change_chat();
        app.peer_info = Default::default();
        app.chat_search_active = false;
        app.channel_tools.panel = None;
        app.channel_tools.admins = None;
        app.channel_tools.log = Some(state);
        app.context.request_repaint();
        return;
    }
    app.channel_tools.log = None;
    if let Mode::Comments(post) = mode {
        app.channel_tools.panel = None;
        discussion::open(app, chat, post);
        return;
    }
    if mode == Mode::Admins {
        app.channel_tools.panel = None;
        app.channel_tools.admins = Some(admins::Panel::open(app, chat));
        return;
    }
    app.channel_tools.admins = None;
    let initial_date = if mode == Mode::Date {
        calendar_range(app, chat).0
    } else {
        Local::now().date_naive()
    };
    let mut panel = Panel {
        chat,
        mode,
        pending: None,
        entries: Vec::new(),
        error: None,

        original: String::new(),
        date: initial_date,
        initial_date,
        calendar_year: None,
        poll: None,
    };
    if let Mode::PollResults(id) = mode {
        let Some(message) = app.message(chat, id)
        else {
            return;
        };
        let Some(poll) = message
            .poll
            .as_ref()
            .filter(|poll| !poll.anonymous && !poll.answers.is_empty())
        else {
            return;
        };
        panel.original = message.text.clone();
        let selected = poll
            .answers
            .iter()
            .position(|answer| answer.voters.is_some_and(|count| count > 0))
            .unwrap_or(0);
        panel.poll = Some(PollResults {
            options: poll.answers.clone(),
            selected,
            next: None,
        });
    }
    if mode!=Mode::Date {
        load(app, &mut panel, false);
    }
    app.channel_tools.panel = Some(panel);
}

// Use the peer record that arrived with getFullChannel, getFullChat or
// the admin log. A filtered participant page is never the total.
pub(super) fn sync_members(app: &mut RAyugramApp, chat: i64, members: Option<i32>) {
    let Some(count) = members.filter(|&count| count >= 0) else { return };
    if let Some(row) = app.chats.iter_mut().chain(&mut app.archived_chats)
        .find(|row| row.id == chat && matches!(row.kind, ChatKind::Channel | ChatKind::Group))
    {
        row.members_count = Some(count);
    }
    if chat < 0 && app.peer_info.chat == Some(chat)
        && let Some(Ok(info)) = &mut app.peer_info.result
    {
        info.members = Some(count);
    }
}

pub(crate) fn ensure_details(app: &mut RAyugramApp, chat: &Chat) {
    if !matches!(
        chat.kind,
        ChatKind::Private | ChatKind::Channel | ChatKind::Group
    ) || app.channel_tools.detail_chat == Some(chat.id)
        || app.worker.is_none() || app.connecting || app.connection_failed || app.signing_out
    {
        return;
    }
    let token = app.next_request_id();
    app.channel_tools.live.begin_details(chat.id);
    app.channel_tools.call_hint = Some((chat.id,chat.marks.call_not_empty));
    app.channel_tools.detail_chat = Some(chat.id);
    app.channel_tools.detail_peer = PeerSync::Unknown;
    app.channel_tools.details = None;
    app.channel_tools.pins.select(chat.id);
    app.channel_tools.detail_pending = Some(token);
    app.send(Command::ChannelTools {
        chat: chat.id,
        token,
        request: Request::Details,
    });
}

pub(crate) fn invalidate_details(app: &mut RAyugramApp, chat: i64) {
    if app.channel_tools.detail_chat == Some(chat) {
        app.channel_tools.details = None;
        app.channel_tools.pins.invalidate(chat);
        app.channel_tools.detail_chat = None;
        app.channel_tools.detail_pending = None;
    }
}

pub(crate) fn linked(app: &RAyugramApp, chat: i64) -> Option<&grammers_client::peer::Peer> {
    (app.channel_tools.detail_chat == Some(chat))
        .then(|| app.channel_tools.details.as_ref()?.linked.as_ref())
        .flatten()
}

pub(super) fn direct(app: &RAyugramApp, chat: i64) -> Option<&grammers_client::peer::Peer> {
    app.channel_tools
        .details
        .as_ref()
        .filter(|_| app.channel_tools.detail_chat == Some(chat))?
        .direct
        .as_ref()
}

pub(crate) fn update_call(app:&mut RAyugramApp,chat:i64,active:bool,occupied:bool) {
    if let Some(row) = app.chats.iter_mut().chain(&mut app.archived_chats).find(|c| c.id == chat) {
        row.marks.call_not_empty = active && occupied;
    }
    let apply=|rights:&mut crate::telegram::channel_tools::MenuRights|{
        rights.active_call=active;
        rights.empty_call=active && rights.joined && !occupied;
        rights.call_not_empty=active && occupied;
    };
    if let Some(r)=app.filter_dialogs.get_mut(&chat).and_then(|d|d.channel_menu.as_mut()){apply(r);}
    let state=&mut app.channel_tools;
    if state.detail_chat==Some(chat) && let Some(r)=state.details.as_mut().and_then(|d|d.rights.as_mut()){
        apply(r);
    }
    let log=&mut app.call_log;
    if log.open {
        if !active || !occupied { log.live_updates.retain(|&id|id!=chat); }
        else if !log.live_updates.contains(&chat) { log.live_updates.push(chat); }
    }
}

pub(crate) fn menu_rights(
    app: &RAyugramApp,
    chat: i64,
) -> Option<crate::telegram::channel_tools::MenuRights> {
    app.discussion(chat).and_then(|thread| thread.target.as_ref()?.rights).or_else(|| {
        app.channel_tools.details.as_ref()
            .filter(|_| app.channel_tools.detail_chat == Some(chat))
            .and_then(|detail| detail.rights)
    })
        .or_else(|| {
            app.filter_dialogs
                .get(&chat)
                .and_then(|dialog| dialog.channel_menu)
        })
}

pub(super) fn reaction_limit(app: &RAyugramApp, chat:i64) -> usize {
    let per_chat=if let Some(target) = app.discussion(chat).and_then(|thread| thread.target.as_ref()) {
        target.reaction_limit
    }else{
        app.channel_tools.details.as_ref().filter(|_|app.channel_tools.detail_chat==Some(chat))
            .and_then(|details|details.reaction_limit)
    };
    let default=app.channel_tools.default_reaction_limit;
    per_chat.filter(|n|*n>0).map(|n|n as usize).unwrap_or(if default>0{default}else{11})
}

pub(super) fn allowed_reactions(app: &RAyugramApp, chat: i64) -> Option<&grammers_tl_types::enums::ChatReactions> {
    if let Some(target) = app.discussion(chat).and_then(|thread| thread.target.as_ref()) {
        return target.available_reactions.as_ref();
    }
    app.channel_tools.details.as_ref().filter(|_| app.channel_tools.detail_chat == Some(chat))
        .and_then(|details| details.reactions.as_ref())
}

pub(crate) fn can_pin_private(app: &RAyugramApp, chat: i64) -> bool {
    app.channel_tools.detail_chat == Some(chat)
        && app.channel_tools.details.as_ref().is_some_and(|details| details.private_pin)
}

pub(super) fn admin_access(
    app: &RAyugramApp,
    chat: i64,
) -> crate::telegram::channel_tools::AdminAccess {
    if let Some(target) = app.discussion(chat).and_then(|thread| thread.target.as_ref()) {
        return target.access;
    }

    app.channel_tools
        .details
        .as_ref()
        .filter(|_| app.channel_tools.detail_chat == Some(chat))
        .and_then(|detail| detail.admin_access)
        .or_else(|| {
            app.filter_dialogs
                .get(&chat)
                .map(|dialog| dialog.admin_access)
        })
        .unwrap_or_default()
}

fn load(app: &mut RAyugramApp, panel: &mut Panel, more: bool) {
    let request = match panel.mode {
        Mode::PollResults(message) => {
            let Some(poll) = panel.poll.as_mut() else {
                return;
            };
            if !more {
                poll.next = None;
            }
            Request::PollVotes {
                message,
                option: poll.options[poll.selected].option.clone(),
                offset: poll.next.clone(),
            }
        }
        _ => return,
    };
    if !more {
        panel.entries.clear();
    }
    send(app, panel, request);
}

fn send(app: &mut RAyugramApp, panel: &mut Panel, request: Request) {
    if panel.pending.is_some() {
        return;
    }
    if app.worker.is_none() {
        panel.error = Some("Подключение к Telegram недоступно".into());
        return;
    }
    let token = app.next_request_id();
    panel.pending = Some(token);
    panel.error = None;
    app.send(Command::ChannelTools {
        chat: panel.chat,
        token,
        request,
    });
}

pub(crate) fn receive(app: &mut RAyugramApp, chat: i64, token: u64, result: Result<Page, String>) {
    app.channel_tools.in_flight.get_mut().remove(&(chat, token));
    if app.channel_tools.send_as.expects(chat, token) {
        send_as::receive(app, chat, token, result);
        return;
    }
    if app.channel_tools.live.expects(chat, token) {
        super::calls::live::receive(app, chat, result);
        return;
    }
    if app.channel_tools.pins.expects(chat, token) {
        pins::receive(app, chat, token, result);
        return;
    }
    if app.channel_tools.paid.expects(token) {
        paid::receive(app,chat,token,result);
        return;
    }
    if let Some(mut state) = app.channel_tools.welcome.take_if(|state| state.expects(chat, token)) {
        if state.matches(app,chat){
            state.receive(app, token, result);
            app.channel_tools.welcome=Some(state);
        }
        return;
    }
    if let Some(mut state) = app.channel_tools.log.take_if(|state| state.expects(chat, token)) {
        state.receive(app, token, result);
        app.channel_tools.log = Some(state);
        return;
    }
    if let Some(state) = app.channel_tools.stats.as_mut()
        .and_then(|s| s.pending_job(chat, token))
        .or_else(|| app.peer_info.pending_statistics(chat, token))
    {
        state.complete(&app.context, app.ayu.streamer_mode, token, result);
        return;
    }
    if super::peer_info::join_requests::receive(app,chat,token,&result) {
        return;
    }
    if let Some(state) = super::peer_info::boosts::pending(&mut app.peer_info,chat,token) {
        state.receive(result);
        return;
    }
    if app.channel_tools.giveaways.expects(token) {
        super::chats::giveaway::receive(app, chat, token, result);
        return;
    }
    if app.channel_tools.discussion.as_ref().is_some_and(|thread| thread.source.0 == chat && thread.pending == Some(token)) {
        discussion::receive(app, chat, token, result);
        return;
    }
    if discussion::receives_authors(app, chat, token) {
        discussion::receive_authors(app, result);
        return;
    }
    if super::channel_settings::receive(app, chat, token, &result) {
        return;
    }
    if admins::receive(app, chat, token, &result) {
        return;
    }
    if app.forum.chat == Some(chat)
        && let Some((pending, previous)) = app.forum.mode_request
        && pending == token
    {
        app.forum.mode_request = None;
        if let Err(error) = result {
            if app.forum.all != previous {
                if app.selected_chat == Some(chat) {
                    app.show_forum_messages(previous);
                } else {
                    app.forum.all = previous;
                }
                app.status_notice = Some((error, Instant::now()));
            }
        } else {
            let confirmed = !previous;
            if app.channel_tools.detail_chat == Some(chat)
                && let Some(details) = &mut app.channel_tools.details
            {
                details.forum_as_messages = confirmed;
            }
            app.sync_forum_mode(chat, confirmed);
        }
        return;
    }
    if app.channel_tools.detail_chat == Some(chat)
        && app.channel_tools.detail_pending == Some(token)
    {
        app.channel_tools.detail_pending = None;
        if let Ok(Page::Details(mut details)) = result {
            app.channel_tools.live.details(chat, &mut details);
            sync_members(app, chat, details.members);
            pins::details(app, chat, &details);
            let all = details.forum_as_messages;
            app.channel_tools.details = Some(details);
            if app.forum.chat == Some(chat) && !app.forum.mode_initialized {
                app.forum.mode_initialized = true;
                if app.forum.selected.is_none() {
                    if app.selected_chat == Some(chat) {
                        app.show_forum_messages(all);
                    } else {
                        app.forum.all = all;
                    }
                }
            }
        } else if matches!(result, Ok(Page::AwaitingPeer)) {
            if app.channel_tools.detail_peer == PeerSync::Arrived {
                app.channel_tools.detail_chat = None;
            } else {
                app.channel_tools.detail_peer = PeerSync::Waiting;
            }
        } else if let Err(error) = result {
            if app.channel_tools.pins.active(chat) {
                pins::close(app);
                app.global_error = Some(error);
            }
            // Permit a new request after re-opening the conversation.
            // Keep detail_chat set now to avoid retrying on every frame.
        }
        return;
    }
    let Some(panel) = app
        .channel_tools
        .panel
        .as_mut()
        .filter(|panel| panel.chat == chat && panel.pending == Some(token))
    else {
        return;
    };
    panel.pending = None;
    if app.selected_chat != Some(chat)
        && !app.channel_tools.discussion.as_ref().and_then(|thread| thread.chat()).is_some_and(|group| group.id == chat)
    {
        return;
    }
    let mut jump = None;
    match result {
        Ok(Page::PollVotes(rows, next)) => {
            append(panel, rows);
            if let Some(poll) = &mut panel.poll {
                poll.next = next;
            }
        }
        Ok(Page::Comments(_) | Page::DiscussionAuthors(_, _)) => {}
        Ok(Page::Jump(id)) => jump = Some(id),
        Err(error) => panel.error = Some(error),
        Ok(Page::Pins(_) | Page::Details(_) | Page::LiveCall(_) | Page::LiveSpeakers(_) | Page::AwaitingPeer | Page::ForumMode) => {}
        Ok(Page::SendAs(_) | Page::Paid(_) | Page::Settings(_) | Page::Admins(_) | Page::Giveaway(_) | Page::Statistics(_) | Page::Boosts(_) | Page::Log(_) | Page::LogTopics(_) | Page::Preview(_)) => {}
    }
    if let Some(id) = jump {
        let discussion_date = panel.mode == Mode::Date && app.discussion(chat).is_some();
        app.channel_tools.panel = None;
        if let Some(id) = id {
            if !discussion_date && app.channel_tools.pins.active(chat) {
                pins::focus(app, chat, id);
                app.channel_tools.search.focus = true;
            } else if discussion_date {
                app.open_discussion_group_message(chat, id);
            } else if app.in_chat_window() && app.chat_search_active {
                app.jump_to_search_message(chat, id);
                app.channel_tools.search.focus = true;
            } else {
                app.open_search_message(chat, id);
            }
        } else {
            app.status_notice = Some(("В эту дату сообщений нет".into(), Instant::now()));
        }
    }
}

fn append(panel: &mut Panel, rows: Vec<Entry>) {
    let mut known: std::collections::HashSet<_> = panel.entries.iter().map(|row| row.id).collect();
    panel
        .entries
        .extend(rows.into_iter().filter(|row| known.insert(row.id)));
}

macro_rules! resource {
    ($file:literal) => {
        [
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $file,
                ".png"
            )) as &[u8],
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $file,
                "@2x.png"
            )),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $file,
                "@3x.png"
            )),
        ]
    };
}
pub(super) use resource;

pub(crate) fn toolbar_button(
    ui: &egui::Ui,
    bounds: Rect,
    hint: &str,
    key: &'static str,
    masks: [&[u8]; 3],
) -> Response {
    let response = ui
        .interact(bounds, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint);
    if response.hovered() {
        ui.painter()
            .circle_filled(bounds.center(), 20., color("windowBgOver"));
    }
    let icon = assets::load_adaptive_mask(ui.ctx(), key, masks);
    assets::paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(bounds.center(), Vec2::splat(32.)),
        color(if response.hovered() {
            "menuIconFgOver"
        } else {
            "menuIconFg"
        }),
    );
    response
}

pub(crate) fn section(ui: &mut egui::Ui, app: &mut RAyugramApp, chat: &Chat) -> bool {
    if let Some(mut state) = app.channel_tools.log.take() && state.matches(chat.id) {
        if state.show(ui,app,chat) {
            app.channel_tools.log = Some(state);
        } else {
            app.context.request_repaint();
        }
        return true;
    }
    if let Some(mut state) = app.channel_tools.welcome.take() && state.matches(app,chat.id) {
        if state.show(ui,app) {
            app.channel_tools.welcome=Some(state);
        } else {
            app.emoji_panel.change_chat();
            app.context.request_repaint();
        }
        return true;
    }
    let Some(mut panel) = app
        .channel_tools
        .panel
        .take_if(|panel| panel.mode.is_section())
    else {
        return false;
    };
    if panel.chat != chat.id {
        return false;
    }
    let mut close = false;
    let mode = panel.mode;
    egui::Panel::top(("channel-tool-header", chat.id))
        .exact_size(54.)
        .frame(egui::Frame::new().fill(color("windowBg")))
        .show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            close = widgets::info_back(
                ui,
                Rect::from_min_size(rect.min, Vec2::new(48., 54.)),
                ui.scope_id().with("channel-tool-back"),
            )
            .clicked();
            let title = mode.title();
            ui.painter().text(
                rect.min + Vec2::new(54., 14.),
                Align2::LEFT_TOP,
                title,
                semibold(14.),
                color("windowFg"),
            );
            ui.painter().text(
                rect.min + Vec2::new(54., 32.),
                Align2::LEFT_TOP,
                app.chat_display_title(chat),
                FontId::proportional(12.),
                color("windowSubTextFg"),
            );
        });
    if close || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        return true;
    }

    egui::ScrollArea::vertical()
        .id_salt((chat.id, mode.title()))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(poll) = &mut panel.poll {
                ui.add_space(12.);
                ui.label(
                    egui::RichText::new(app.display_text(&panel.original)).font(semibold(14.)),
                );
                let selected = poll.selected;
                ui.add_enabled_ui(panel.pending.is_none(), |ui| {
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (index, option) in poll.options.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        index == poll.selected,
                                        app.display_text(&option.title),
                                    )
                                    .clicked()
                                {
                                    poll.selected = index;
                                }
                            }
                        });
                    });
                });
                if selected != poll.selected {
                    load(app, &mut panel, false);
                }
                for entry in &panel.entries {
                    entry_row(ui, app, entry);
                }
                status(ui, app, &mut panel);
            }
        });
    app.channel_tools.panel = Some(panel);
    true
}

fn status(ui: &mut egui::Ui, app: &mut RAyugramApp, panel: &mut Panel) {
    let has_more = panel.poll.as_ref().is_some_and(|poll| poll.next.is_some());
    ui.vertical_centered(|ui| {
        ui.add_space(8.);
        if panel.pending.is_some() {
            ui.spinner();
        } else if let Some(error) = &panel.error {
            ui.label(error);
            if ui.button("Повторить").clicked() {
                load(app, panel, has_more);
            }
        } else if has_more {
            if ui.button("Загрузить ещё").clicked() {
                load(app, panel, true);
            }
        } else if panel.entries.is_empty() {
            ui.label(match panel.mode {

                Mode::Comments(_) => "Комментариев пока нет",
                Mode::PollResults(_) => "За этот вариант пока никто не проголосовал",
                _ => "Список пуст",
            });
        }
        ui.add_space(8.);
    });
}

fn entry_row(ui: &mut egui::Ui, app: &RAyugramApp, entry: &Entry) {
    let fg = color("windowFg");
    let width = ui.available_width();
    let text = ui.painter().layout(
        app.display_text(&entry.text).into(),
        FontId::proportional(13.),
        fg,
        (width - 85.).max(40.),
    );
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(width, (text.size().y + 34.).max(58.)),
        Sense::hover(),
    );
    if !ui.is_rect_visible(rect) {
        return;
    }
    if let Some(id) = entry.avatar.filter(|_| !app.ayu.streamer_mode) {
        widgets::avatar(
            ui,
            Rect::from_min_size(rect.min + Vec2::new(12., 9.), Vec2::splat(36.)),
            app.avatar_for(id),
            &entry.title,
            id,
        );
        app.request_avatar(id);
    }
    let date = crate::model::format_list_time(i64::from(entry.date), Local::now());
    ui.painter_at(rect).text(
        rect.min + Vec2::new(58., 7.),
        Align2::LEFT_TOP,
        app.display_text(&entry.title),
        semibold(13.),
        color("lightButtonFg"),
    );
    ui.painter_at(rect).text(
        rect.right_top() + Vec2::new(-12., 7.),
        Align2::RIGHT_TOP,
        date,
        FontId::proportional(12.),
        color("windowSubTextFg"),
    );
    ui.painter_at(rect)
        .galley(rect.min + Vec2::new(58., 25.), text, fg);
}

pub(crate) fn dialog(root: &mut egui::Ui, app: &mut RAyugramApp) {
    if send_as::dialog(root, app) || pins::dialog(root, app) { return; }
    if let Some(error)=app.channel_tools.stats_export.tick(root) {
        app.status_notice=Some((error, Instant::now()));
    }
    if let Some(mut state) = app.channel_tools.stats.take() {
        if state.show(root, app,false,false,false) { app.channel_tools.stats = Some(state); }
        return;
    }
    if paid::dialog(root,app) { return; }
    if super::chats::giveaway::is_open(app) {
        super::chats::giveaway::dialog(root, app);
        return;
    }
    if let Some(mut state) = app.channel_tools.log.take() {
        state.dialog(root, app);
        app.channel_tools.log=Some(state);
    }
    if let Some(mut state)=app.channel_tools.welcome.take(){
        if state.matches(app,state.chat) && (app.selected_chat==Some(state.chat)||app.discussion(state.chat).is_some()){
            if app.channel_tools.log.is_none() && app.channel_tools.admins.is_none(){
                state.dialog(root,app);
            }
            app.channel_tools.welcome=Some(state);
        }
    }
    if admins::dialog(root, app) {
        return;
    }
    let Some(mut panel) = app
        .channel_tools
        .panel
        .take_if(|panel| !panel.mode.is_section())
    else {
        return;
    };
    if app.selected_chat != Some(panel.chat) && app.discussion(panel.chat).is_none()
    {
        return;
    }
    if panel.mode != Mode::Date {
        return;
    }
    let (done, picked) = if let Some(thread) = app.discussion(panel.chat) {
        let group_date = app.chats.iter().chain(&app.archived_chats)
            .find(|chat| chat.id == panel.chat).map(|chat| chat.timestamp).filter(|date| *date > 0);
        discussion::show_calendar(root, thread, group_date, &mut panel.date,
            &mut panel.calendar_year, panel.pending.is_some(), panel.error.as_deref())
    } else {
        let (_, range) = calendar_range(app, panel.chat);
        discussion::calendar::pick(root, "history-calendar", range, panel.initial_date,
            &mut panel.date, &mut panel.calendar_year, panel.pending.is_some(), panel.error.as_deref())
    };
    if let Some(timestamp) = picked
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .and_then(|date| Local.from_local_datetime(&date).earliest())
        .and_then(|date| i32::try_from(date.timestamp()).ok())
    {
        let topic = app.forum.topic_id(panel.chat);
        send(app, &mut panel, Request::JumpDate { timestamp, topic });
    }
    if !done {
        app.channel_tools.panel = Some(panel);
    } else if app.chat_search_active {
        app.channel_tools.search.focus = true;
    }
}

// Window::SessionController::showCalendar uses the first visible message and
// only limits the lower bound if history has actually reached its beginning.
fn calendar_range(app: &RAyugramApp, chat: i64) -> (NaiveDate, std::ops::RangeInclusive<NaiveDate>) {
    let date = |timestamp| chrono::DateTime::from_timestamp(timestamp, 0)
        .filter(|d| d.timestamp()>0).map(|d|d.with_timezone(&Local).date_naive());
    let history = app.visible_history(chat);
    let topic = app.forum.topic_id(chat).and(app.forum.current.as_ref());
    let last = history.and_then(|h| h.messages.back()).and_then(|m| date(m.timestamp));
    let peer_date = if let Some(topic) = topic { date(i64::from(topic.date)) } else {
        app.chats.iter().chain(&app.archived_chats).find(|c|c.id==chat).and_then(|c|date(c.timestamp))
    };
    let latest = last.max(peer_date).unwrap_or_else(||Local::now().date_naive());
    let first = history.filter(|h| h.initialized && !h.has_older)
        .and_then(|h|h.messages.front()).and_then(|m|date(m.timestamp))
        .unwrap_or_else(||NaiveDate::from_ymd_opt(2013,8,1).unwrap()).min(latest);
    let visible = app.context.data(|d|d.get_temp::<i64>(egui::Id::unique(("calendar-visible",chat))));
    let selected = if topic.is_some() { latest } else {
        visible.and_then(date).or(last).unwrap_or(latest).clamp(first,latest)
    };
    (selected, first..=latest)
}
