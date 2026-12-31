use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use chrono::Local;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};

use crate::{
    app::RAyugramApp,
    telegram::{
        Command,
        channel_tools::{
            Page as ToolPage, Request as ToolRequest,
            admins::{Access, Change, List, Page, Participant, Request, Right, Rights, Role},
        },
        profile::presence_text,
    },
    ui::{
        appearance, assets,
        theme::{color, semibold},
        widgets,
    },
};

mod exceptions;
mod removed;
use crate::telegram::settings_security::labels::tr;
mod participant;
pub(in crate::ui) use participant::bot::{BotGrant, GrantAction};
pub(in crate::ui) use removed::invite_confirmation;

const WIDTH: f32 = 364.;
const HEADER: f32 = 48.;
const SEARCH: f32 = 44.;
const ROW: f32 = 56.;
const FOOTER: f32 = 54.;
const DEBOUNCE: Duration = Duration::from_millis(250);

pub(super) struct Panel {
    chat: i64,
    kind: Kind,
    from_profile: bool,
    restricted: Option<exceptions::Edit>,
    invite_open: bool,
    profile_parent: Option<Box<crate::ui::peer_info::State>>,
    admin_list: ListState,
    search: Search,
    picker: Option<Search>,
    edit: Option<Editor>,
    access: Option<Access>,
    pending_save: Option<u64>,
    save_error: Option<String>,
}

#[derive(Default)]
struct ListState {
    rows: Vec<Participant>,
    next: Option<i32>,
    pending: Option<u64>,
    error: Option<String>,
}

impl ListState {
    fn load(&mut self, app: &mut RAyugramApp, chat: i64, list: List, more: bool) {
        let offset = if more {
            self.next.unwrap_or_default()
        } else {
            0
        };
        self.pending = send(app, chat, Request::List { offset, list });
        self.error = self
            .pending
            .is_none()
            .then(|| "Подключение к Telegram недоступно".into());
    }

    fn receive(&mut self, token: u64, result: &Result<ToolPage, String>) -> bool {
        if self.pending != Some(token) {
            return false;
        }
        self.pending = None;
        match result {
            Ok(ToolPage::Admins(Page::Participants { rows, next, .. })) => {
                let mut seen: HashSet<_> = self.rows.iter().map(|row| row.id).collect();
                self.rows
                    .extend(rows.iter().filter(|row| seen.insert(row.id)).cloned());
                self.next = *next;
            }
            Err(error) => self.error = Some(error.clone()),
            _ => {}
        }
        true
    }
}

struct Search {
    query: String,
    requested_query: String,
    due: Option<Instant>,
    remote_enabled: bool,
    kind: Kind,
    candidates: bool,
    list: ListState,
    focus: bool,
    selection: Option<usize>,
    keyboard: bool,
    generation: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            query: String::new(),
            requested_query: String::new(),
            due: None,
            remote_enabled: false,
            kind: Kind::Admins,
            candidates: false,
            list: ListState::default(),
            focus: true,
            selection: None,
            keyboard: false,
            generation: 0,
        }
    }
}

impl Search {
    fn update(&mut self, app: &mut RAyugramApp, chat: i64, remote: bool, picker: bool) {
        let query = self.query.trim();
        let remote_changed = remote != self.remote_enabled;
        self.remote_enabled = remote;
        if query != self.requested_query || (remote_changed && !query.is_empty()) {
            self.requested_query = query.to_owned();
            self.selection = None;
            self.keyboard = false;
            self.generation += 1;
            if remote {
                self.list = ListState::default();
                self.due = (picker || !query.is_empty()).then(|| Instant::now() + DEBOUNCE);
            }
        }
        if let Some(due) = self.due {
            let remaining = due.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.due = None;
                self.load(app, chat, false);
            } else {
                app.context.request_repaint_after(remaining);
            }
        }
    }

    fn load(&mut self, app: &mut RAyugramApp, chat: i64, more: bool) {
        let query = self.requested_query.trim_start_matches('@').to_owned();
        self.list.load(
            app,
            chat,
            if self.candidates {
                List::Candidates(query)
            } else {
                self.kind.query(query)
            },
            more,
        );
    }
}

struct Editor {
    user: Participant,
    rights: Rights,
    rank: String,
    confirm_remove: bool,
    expanded: [bool; 2],
    position: Option<(Rect, f32)>,
    acknowledged: bool,
    locked_notice: Option<(Instant, &'static str)>,
    mode: participant::Mode,
    focus: bool,
}

impl Editor {
    // BoxLayerWidget centers on first show and parent resize. Expanding
    // a section moves the top up only to keep the footer above the margin.
    fn top(&self, body: Rect) -> Option<f32> {
        self.position
            .filter(|(parent, _)| *parent == body)
            .map(|(_, y)| y)
    }

    fn position_rights(&mut self, body: Rect, height: f32) -> f32 {
        let centered = (body.center().y - height * 0.5).floor();
        let last = (body.bottom() - 11. - height).max(body.top());
        let top = self.top(body).unwrap_or(centered).min(last).max(body.top());
        self.position = Some((body, top));
        top
    }

    fn new(user: Participant, access: Option<Access>) -> Self {
        let (rights, rank) = match &user.role {
            Role::Owner(admin) | Role::Admin(admin) => (admin.rights, admin.rank.clone()),
            Role::Member(rank) => (
                access.map_or_else(Rights::default, Access::new_admin_rights),
                rank.clone(),
            ),
        };
        Self {
            user,
            rights,
            rank,
            confirm_remove: false,
            expanded: [false; 2],
            position: None,
            acknowledged: false,
            locked_notice: None,
            mode: participant::Mode::Rights,
            focus: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Kind {
    Admins,
    Roster(bool),
    Exceptions,
    Removed,
}

impl Kind {
    fn query(self, query: String) -> List {
        match self {
            Self::Admins => List::Members(query),
            Self::Roster(_) => List::Roster(query),
            Self::Exceptions => List::Exceptions(query),
            Self::Removed => List::Removed(query),
        }
    }
    fn first(self) -> List {
        if self == Self::Admins {
            List::Admins
        } else {
            self.query(String::new())
        }
    }
    fn can_add(self, access: Access) -> bool {
        match self {
            Self::Admins => access.can_add,
            Self::Roster(_) => access.invite,
            Self::Exceptions => access.exceptions(),
            Self::Removed => !access.basic && access.allowed.has(Right::Ban),
        }
    }
    fn title(self, picker: bool) -> &'static str {
        match (self, picker) {
            (Self::Admins, false) => "Администраторы",
            (Self::Admins, true) => "Добавить администратора",
            (Self::Roster(true), false) => "Подписчики",
            (Self::Roster(false), false) => "Участники",
            (Self::Roster(true), true) => tr("lng_channel_add_users", "Добавить пользователей"),
            (Self::Roster(false), true) => tr("lng_channel_add_members", "Добавить участников"),
            (Self::Exceptions, false) => "Исключения",
            (Self::Exceptions, true) => "Добавить исключение",
            (Self::Removed, false) => tr("lng_removed_list_title", "Чёрный список"),
            (Self::Removed, true) => tr("lng_channel_add_removed", "Исключить пользователя"),
        }
    }
}

pub(in crate::ui) fn close_roster(app: &mut RAyugramApp, chat: i64) {
    if app
        .channel_tools
        .admins
        .as_ref()
        .is_some_and(|p| p.chat == chat && matches!(p.kind, Kind::Roster(_)))
    {
        app.channel_tools.admins = None;
    }
}

impl Panel {
    pub(super) fn open(app: &mut RAyugramApp, chat: i64) -> Self {
        Self::open_list(app, chat, Kind::Admins)
    }
    pub(super) fn removed(app: &mut RAyugramApp, chat: i64) -> Self {
        Self::open_list(app, chat, Kind::Removed)
    }
    pub(super) fn exceptions(app: &mut RAyugramApp, chat: i64) -> Self {
        Self::open_list(app, chat, Kind::Exceptions)
    }
    pub(super) fn roster(app: &mut RAyugramApp, chat: i64, broadcast: bool) -> Self {
        Self::open_list(app, chat, Kind::Roster(broadcast))
    }
    fn open_list(app: &mut RAyugramApp, chat: i64, kind: Kind) -> Self {
        let mut admin_list = ListState::default();
        admin_list.load(app, chat, kind.first(), false);
        Self::with_list(chat, kind, admin_list)
    }
    fn with_list(chat: i64, kind: Kind, admin_list: ListState) -> Self {
        Self {
            chat,
            kind,

            from_profile: false,
            restricted: None,
            profile_parent: None,
            invite_open: false,
            admin_list,
            search: Search::default(),
            picker: None,
            edit: None,
            access: None,
            pending_save: None,
            save_error: None,
        }
    }

    fn back(&mut self) -> bool {
        self.save_error = None;
        if let Some(edit) = &mut self.edit {
            if edit.confirm_remove {
                edit.confirm_remove = false;
            } else {
                self.edit = None;
                if self.from_profile && self.restricted.is_none() {
                    return true;
                }
                self.picker.as_mut().unwrap_or(&mut self.search).focus = true;
            }
            return false;
        }
        if self.restricted.take().is_some() {
            if self.from_profile {
                return true;
            }
            self.picker.as_mut().unwrap_or(&mut self.search).focus = true;
            return false;
        }
        if self.picker.take().is_some() {
            self.search.focus = true;
            return false;
        }
        true
    }
}

pub(super) use participant::clean_rank;

pub(super) fn confirm_log_channel(root: &egui::Ui, chat: i64, text: &str) -> Option<bool> {
    let ctx = root.ctx();
    let id = egui::Id::unique(("recent-actions-channel", chat));
    let body = crate::ui::window::body_rect(root);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(
            Align2::CENTER_CENTER,
            body.center() - ctx.content_rect().center(),
        ))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(8.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width((body.width() - 20.).clamp(1., 320.));
            ui.spacing_mut().item_spacing.y = 0.;
            removed::confirmation(ui, text, true, tr("lng_box_ok", "ОК"), false, None)
        });
    if modal.should_close() {
        Some(false)
    } else {
        modal.inner
    }
}

pub(super) fn log_tag(app: &mut RAyugramApp, chat: i64, user: Participant, access: Access) {
    if user.is_self && user.id == app.account.id && access.can_tag(&user) && !app.ayu.streamer_mode
    {
        MemberAction(Action::Tag(user), access).apply(app, chat);
    }
}

pub(super) fn log_restrictions(
    app: &mut RAyugramApp,
    chat: i64,
    user: Participant,
    access: Access,
) {
    let mut panel = Panel::with_list(chat, Kind::Exceptions, ListState::default());
    panel.access = Some(access);
    panel.from_profile = true;
    panel.restricted = Some(exceptions::Edit::from_log(user, access));
    app.channel_tools.admins = Some(panel);
}

pub(in crate::ui) struct MemberAction(Action, Access);

pub(in crate::ui) fn profile_menu(
    response: &egui::Response,
    user: &Participant,
    access: Option<Access>,
    streamer: bool,
) -> Option<MemberAction> {
    let access = access?;
    participant::menu(response, user, Some(access), streamer)
        .map(|action| MemberAction(action, access))
}

impl MemberAction {
    pub(in crate::ui) fn apply(self, app: &mut RAyugramApp, chat: i64) {
        let Self(action, access) = self;
        let mut panel = Panel::with_list(chat, Kind::Admins, ListState::default());
        panel.access = Some(access);
        panel.from_profile = true;
        match action {
            Action::Actor(actor) => {
                crate::ui::peer_info::open_short(app, &actor.peer, actor.title);
                return;
            }
            Action::Profile(user) => {
                crate::ui::peer_info::open_short_member(app, &user);
                return;
            }
            Action::Restrict(user) => panel.restricted = Some(exceptions::Edit::new(user, access)),
            Action::Edit(user) => panel.edit = Some(Editor::new(user, Some(access))),
            Action::Tag(user) => {
                let mut edit = Editor::new(user, Some(access));
                edit.mode = participant::Mode::Tag;
                panel.edit = Some(edit);
            }
            Action::Kick(user) => {
                let mut edit = Editor::new(user, Some(access));
                edit.mode = participant::Mode::Kick;
                panel.edit = Some(edit);
            }
            _ => return,
        }
        app.channel_tools.admins = Some(panel);
    }
}

fn send(app: &mut RAyugramApp, chat: i64, request: Request) -> Option<u64> {
    app.worker.as_ref()?;
    let token = app.next_request_id();
    app.send(Command::ChannelTools {
        chat,
        token,
        request: ToolRequest::Admins(request),
    });
    Some(token)
}

pub(super) fn receive(
    app: &mut RAyugramApp,
    chat: i64,
    token: u64,
    result: &Result<ToolPage, String>,
) -> bool {
    let Some(panel) = app
        .channel_tools
        .admins
        .as_mut()
        .filter(|panel| panel.chat == chat)
    else {
        return false;
    };
    if panel.admin_list.receive(token, result) {
        if let Ok(ToolPage::Admins(Page::Participants {
            access: Some(access),
            ..
        })) = result
        {
            panel.access = Some(*access);
        }
        return true;
    }
    if panel.search.list.receive(token, result)
        || panel
            .picker
            .as_mut()
            .is_some_and(|picker| picker.list.receive(token, result))
    {
        return true;
    }
    if panel.pending_save != Some(token) {
        return false;
    }
    panel.pending_save = None;
    match result {
        Ok(ToolPage::Settings(crate::telegram::channel_settings::Page::Migrated {
            group,
            error,
        })) => {
            app.channel_tools.admins = None;
            crate::ui::channel_settings::migrated(app, chat, group, error);
        }
        Ok(ToolPage::Admins(Page::Inspected(user, access))) => {
            panel.access = Some(*access);
            if panel.kind == Kind::Admins && panel.picker.is_some() {
                panel.edit = Some(Editor::new((**user).clone(), Some(*access)));
            } else if panel.kind == Kind::Removed {
                let mut editor = Editor::new((**user).clone(), Some(*access));
                editor.mode = participant::Mode::Ban;
                panel.edit = Some(editor);
            } else {
                panel.restricted = Some(exceptions::Edit::new((**user).clone(), *access));
            }
        }
        Ok(ToolPage::Admins(Page::Saved)) => {
            if panel.from_profile {
                app.channel_tools.admins = None;
                if let Some(log) = app.channel_tools.log.as_mut().filter(|s| s.matches(chat)) {
                    log.refresh_moderators();
                }
                crate::ui::channel_tools::invalidate_details(app, chat);
                app.send(Command::RefreshDialog(chat));
                crate::ui::peer_info::refresh_members(app, chat);
                return true;
            }
            let query = std::mem::take(&mut panel.search.query);
            let kind = panel.kind;
            let mut panel = Panel::open_list(app, chat, kind);
            crate::ui::channel_tools::invalidate_details(app, chat);
            app.send(Command::RefreshDialog(chat));
            crate::ui::peer_info::refresh_members(app, chat);
            panel.search.query = query;
            panel.search.focus = false;
            app.channel_tools.admins = Some(panel);
        }
        Err(error) => panel.save_error = Some(error.clone()),
        _ => {}
    }
    true
}

enum Action {
    Back,
    Pick,
    Edit(Participant),
    Tag(Participant),
    Demote(Participant),
    Restrict(Participant),
    Profile(Participant),
    Kick(Participant),
    Actor(crate::telegram::channel_tools::admins::Actor),
    Invite,
    Submit(Request),
    Remove,
}

pub(super) fn dialog(root: &egui::Ui, app: &mut RAyugramApp) -> bool {
    let Some(mut panel) = app.channel_tools.admins.take() else {
        return false;
    };
    if panel.invite_open {
        if crate::ui::channel_settings::inviting(app) {
            app.channel_tools.admins = Some(panel);
            return true;
        }
        panel.invite_open = false;
        panel.admin_list = ListState::default();
        panel
            .admin_list
            .load(app, panel.chat, List::Roster(String::new()), false);
        panel.search.focus = true;
    }
    if panel.profile_parent.is_some() {
        if app.peer_info.chat.is_some() {
            app.channel_tools.admins = Some(panel);
            return true;
        }
        if let Some(parent) = panel.profile_parent.take() {
            app.peer_info = *parent;
        }
        panel.search.focus = true;
        app.channel_tools.admins = Some(panel);
        app.context.request_repaint();
        return true;
    }
    if app.selected_chat != Some(panel.chat)
        && app.peer_info.chat != Some(panel.chat)
        && app.forum.chat != Some(panel.chat)
        && !app
            .channel_tools
            .log
            .as_ref()
            .is_some_and(|s| s.matches(panel.chat))
    {
        return false;
    }
    let body = crate::ui::window::body_rect(root);
    let ctx = root.ctx();
    let id = root.scope_id().with((
        "channel-admins",
        panel.chat,
        panel.kind,
        panel.restricted.as_ref().map(|e| e.identity()),
        panel.picker.is_some(),
        panel
            .edit
            .as_ref()
            .map(|e| (e.user.id, e.mode, e.confirm_remove, e.acknowledged)),
    ));
    let narrow = panel.edit.as_ref().is_some_and(|e| {
        e.confirm_remove
            || e.mode != participant::Mode::Rights
            || participant::apply_prompt(e, panel.access).is_some()
    }) || panel.edit.is_none()
        && panel
            .restricted
            .as_ref()
            .is_some_and(exceptions::Edit::compact);
    let width = if narrow { 320. } else { WIDTH };
    let editing = panel.edit.is_some() || panel.restricted.is_some();
    let rights = panel
        .edit
        .as_ref()
        .is_some_and(|e| e.mode == participant::Mode::Rights && !narrow);
    let height = (body.height() - 22.).clamp(
        120.,
        if rights || panel.edit.is_none() && panel.restricted.is_some() && !narrow {
            f32::INFINITY
        } else if editing {
            638.
        } else {
            HEADER + SEARCH + 8. * ROW + FOOTER
        },
    );
    let anchor = if rights && let Some(y) = panel.edit.as_ref().and_then(|e| e.top(body)) {
        (
            Align2::CENTER_TOP,
            egui::pos2(body.center().x, y) - ctx.content_rect().center_top(),
        )
    } else {
        (
            Align2::CENTER_CENTER,
            body.center() - ctx.content_rect().center(),
        )
    };
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(anchor.0, anchor.1))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(8.))
        .backdrop_color(color("layerBg"))
        .show(ctx, |ui| {
            ui.set_width(width.min((body.width() - 20.).max(1.)));
            ui.spacing_mut().item_spacing.y = 0.;
            if let Some(edit) = &mut panel.edit {
                edit_view(
                    ui,
                    app,
                    edit,
                    panel.access,
                    height,
                    panel.pending_save.is_some(),
                    panel.save_error.as_deref(),
                )
            } else if let Some(edit) = panel.restricted.as_mut() {
                edit.view(
                    ui,
                    app,
                    height,
                    panel.pending_save.is_some(),
                    panel.save_error.as_deref(),
                )
            } else {
                ui.set_height(height);
                ui.add_enabled_ui(panel.pending_save.is_none(), |ui| {
                    list_view(ui, app, &mut panel, height)
                })
                .inner
            }
        });
    if rights && let Some(edit) = panel.edit.as_mut() {
        let rect = modal.response.rect;
        let top = edit.position_rights(body, rect.height());
        if (top - rect.top()).abs() > 0.5 {
            ctx.request_discard("administrator rights box height");
        }
    }
    if panel.edit.is_none() && panel.restricted.as_mut().is_some_and(|e| e.calendar(root)) {
        app.channel_tools.admins = Some(panel);
        return true;
    }
    let dismissed = modal.inner.is_none() && modal.should_close();
    match modal.inner.or(dismissed.then_some(Action::Back)) {
        Some(Action::Back) if panel.pending_save.is_none() => {
            if panel.edit.is_none() && panel.restricted.as_mut().is_some_and(|e| e.back()) {
                app.channel_tools.admins = Some(panel);
                return true;
            }
            if panel.back() {
                return true;
            }
        }
        Some(Action::Pick) => {
            let mut picker = Search {
                candidates: matches!(panel.kind, Kind::Admins | Kind::Exceptions | Kind::Removed),
                ..Search::default()
            };
            picker.load(app, panel.chat, false);
            panel.picker = Some(picker);
        }
        Some(Action::Invite) => {
            panel.invite_open = crate::ui::channel_settings::invite_from_list(app, panel.chat);
            if !panel.invite_open {
                panel.save_error = Some("Группа недоступна".into());
            }
        }
        Some(Action::Profile(user)) => {
            if let Some(peer) = user.peer.as_ref() {
                panel.profile_parent = Some(Box::new(std::mem::take(&mut app.peer_info)));
                crate::ui::peer_info::open_short(app, peer, user.title);
            }
        }
        Some(Action::Actor(actor)) => {
            panel.profile_parent = Some(Box::new(std::mem::take(&mut app.peer_info)));
            crate::ui::peer_info::open_short(app, &actor.peer, actor.title);
        }
        Some(Action::Restrict(user)) => {
            panel.save_error = None;
            if user.outside
                && let Some(peer) = user.reference
            {
                panel.pending_save = send(app, panel.chat, Request::Inspect(peer));
                if panel.pending_save.is_none() {
                    panel.save_error = Some("Подключение к Telegram недоступно".into());
                }
            } else if let Some(access) = panel.access {
                panel.restricted = Some(exceptions::Edit::new(user, access));
            }
        }
        Some(Action::Tag(user)) => {
            let mut editor = Editor::new(user, panel.access);
            editor.mode = participant::Mode::Tag;
            panel.edit = Some(editor);
        }
        Some(Action::Kick(user)) if user.outside && user.reference.is_some() => {
            panel.pending_save = send(app, panel.chat, Request::Inspect(user.reference.unwrap()));
            panel.save_error = panel
                .pending_save
                .is_none()
                .then(|| "Подключение к Telegram недоступно".into());
        }
        Some(Action::Kick(user)) => {
            let mut editor = Editor::new(user, panel.access);
            editor.mode = if panel.kind == Kind::Removed && panel.picker.is_some() {
                participant::Mode::Ban
            } else {
                participant::Mode::Kick
            };
            panel.edit = Some(editor);
        }
        Some(Action::Demote(user)) => {
            let mut editor = Editor::new(user, panel.access);
            editor.mode = participant::Mode::Demote;
            panel.edit = Some(editor);
        }
        Some(Action::Edit(user))
            if user.outside && panel.kind == Kind::Admins && panel.picker.is_some() =>
        {
            panel.pending_save = user
                .reference
                .and_then(|peer| send(app, panel.chat, Request::InspectAdmin(peer)));
            panel.save_error = panel
                .pending_save
                .is_none()
                .then(|| "Подключение к Telegram недоступно".into());
        }
        Some(Action::Edit(user)) => panel.edit = Some(Editor::new(user, panel.access)),
        Some(Action::Remove) => {
            if let Some(edit) = &mut panel.edit {
                edit.confirm_remove = true;
            }
        }
        Some(Action::Submit(request)) => {
            panel.pending_save = send(app, panel.chat, request);
            panel.save_error = panel
                .pending_save
                .is_none()
                .then(|| "Подключение к Telegram недоступно".into());
        }
        _ => {}
    }
    app.channel_tools.admins = Some(panel);
    true
}

fn list_view(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    let picker = panel.picker.is_some();
    let kind = panel.kind;
    let roster = matches!(kind, Kind::Roster(_));
    let can_add = panel.access.is_some_and(|a| kind.can_add(a));
    let view = panel.picker.as_mut().unwrap_or(&mut panel.search);
    heading(ui, kind.title(picker));
    let keys = search_field(ui, view, picker);
    view.kind = if picker { Kind::Admins } else { kind };
    let remote =
        picker || (kind != Kind::Admins || can_add) && !panel.access.is_some_and(|a| a.basic);
    view.update(app, panel.chat, remote, picker);
    let query = view.query.trim().to_lowercase();
    let terms = crate::text::names::peer::Query::new(&query);
    let active_remote = remote && !query.is_empty();
    let mut seen = HashSet::new();
    let rows: Vec<_> = if picker {
        view.list.rows.iter().collect()
    } else {
        panel
            .admin_list
            .rows
            .iter()
            .filter(|user| (kind != Kind::Removed || !active_remote) && matches_query(user, &terms))
            .chain(view.list.rows.iter().filter(|_| active_remote))
            .filter(|user| seen.insert(user.id))
            .collect()
    };
    let length = rows.len();
    let moved = ui.input(|i| {
        i.pointer.delta() != Vec2::ZERO
            || i.pointer.any_pressed()
            || i.smooth_scroll_delta().y != 0.
    });
    if moved {
        view.keyboard = false;
        view.selection = None;
    }
    let step = keys.movement(ui, height);
    if step != 0 {
        view.keyboard = true;
    }
    view.selection = peer_list_selection(view.selection, length, step);
    let move_to = view.selection.filter(|_| step != 0);
    let mut chosen = None;
    if keys.submit {
        view.focus = true;
        let index = view.selection.or_else(|| (!query.is_empty()).then_some(0));
        chosen = index.and_then(|i| rows.get(i)).copied().cloned();
    }
    let loading = if picker {
        view.list.pending.is_some() || view.due.is_some()
    } else {
        panel.admin_list.pending.is_some()
            || (active_remote && (view.list.pending.is_some() || view.due.is_some()))
    };
    let error = if picker {
        view.list.error.as_deref().or(panel.save_error.as_deref())
    } else {
        panel
            .save_error
            .as_deref()
            .or(panel.admin_list.error.as_deref())
            .or_else(|| {
                active_remote
                    .then_some(view.list.error.as_deref())
                    .flatten()
            })
    };
    let mut retry = false;
    let now = Local::now();
    let mut selected_action = None;
    let viewport = (height - HEADER - SEARCH - FOOTER).max(1.);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("admin-rows", picker, view.generation))
        .max_height(viewport)
        .min_scrolled_height(viewport)
        .auto_shrink([false, false]);
    if move_to == Some(0) {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    let scroll = scroll.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_space(10.);
        for (index, user) in rows.iter().enumerate() {
            let (response, highlighted) = participant_row(
                ui,
                app,
                user,
                now,
                !picker && kind == Kind::Admins,
                !picker,
                if !picker { panel.access } else { None },
                view.keyboard.then_some(view.selection == Some(index)),
                if active_remote && user.outside && !app.ayu.streamer_mode {
                    user.peer
                        .as_ref()
                        .and_then(|p| p.username())
                        .and_then(|name| highlighted_mention(name, &query))
                } else {
                    None
                },
            );
            if moved && highlighted {
                view.selection = Some(index);
            }
            if move_to == Some(index) {
                response.scroll_to_me(None);
            }
            if !picker
                && highlighted
                && let Some(action) = removed::remove_link(ui, &response, user, panel.access, kind)
            {
                selected_action = Some(action);
            }
            if response.clicked() {
                chosen = Some((*user).clone());
            }
            if !picker
                && let Some(action) =
                    participant::menu(&response, user, panel.access, app.ayu.streamer_mode)
            {
                selected_action = Some(action);
            }
        }
        if loading {
            ui.vertical_centered(|ui| {
                ui.spinner();
            });
        } else if let Some(error) = error {
            message(ui, error, "attentionButtonFg");
            retry = ui
                .vertical_centered(|ui| ui.button("Повторить").clicked())
                .inner;
        } else if kind == Kind::Removed && !picker && query.is_empty() {
            removed::about(ui, panel.access);
        } else if length == 0 {
            let rect = full_row(ui, 166.);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr("lng_blocked_list_not_found", "Пользователи не найдены."),
                FontId::proportional(14.),
                color("windowSubTextFg"),
            );
        }
        ui.add_space(10.);
    });
    let near_end = scroll.state.clamped_offset().y + scroll.inner_rect.height() + ROW * 2.
        >= scroll.content_size.y;
    if !picker && !active_remote && panel.admin_list.pending.is_none() {
        let more = panel.admin_list.next.is_some();
        if (near_end && more && panel.admin_list.error.is_none())
            || (retry && panel.admin_list.error.is_some())
        {
            panel.admin_list.load(app, panel.chat, kind.first(), more);
        }
    }
    if (picker || active_remote) && view.due.is_none() && view.list.pending.is_none() {
        let more = view.list.next.is_some();
        if (near_end && more && view.list.error.is_none()) || (retry && view.list.error.is_some()) {
            view.load(app, panel.chat, more);
        }
    }
    let footer = full_row(ui, FOOTER);
    let close = button(
        ui,
        footer,
        if picker {
            "Отмена"
        } else {
            "Закрыть"
        },
        false,
        true,
    );
    let add = !picker && can_add && button(ui, footer, kind.title(true), true, true);
    if close {
        Some(Action::Back)
    } else if add {
        Some(if roster { Action::Invite } else { Action::Pick })
    } else {
        selected_action.or_else(|| {
            chosen.map(|user| match (kind, picker) {
                (Kind::Exceptions, _) => Action::Restrict(user),
                (Kind::Removed, true) => Action::Kick(user),
                (Kind::Removed, false) => Action::Profile(user),
                _ => participant::click(user, roster, panel.access),
            })
        })
    }
}

fn matches_query(user: &Participant, query: &crate::text::names::peer::Query) -> bool {
    query.matches_name(&user.title, user.usernames.iter().map(String::as_str))
}

#[derive(Default)]
pub(in crate::ui) struct SearchKeys {
    step: isize,
    page: isize,
    pub submit: bool,
}

impl SearchKeys {
    pub(in crate::ui) fn read(ui: &egui::Ui) -> Self {
        ui.input(|input| Self {
            step: isize::from(input.key_pressed(egui::Key::ArrowDown))
                - isize::from(input.key_pressed(egui::Key::ArrowUp)),
            page: isize::from(input.key_pressed(egui::Key::PageDown))
                - isize::from(input.key_pressed(egui::Key::PageUp)),
            submit: input.key_pressed(egui::Key::Enter),
        })
    }

    pub(in crate::ui) fn movement(&self, ui: &egui::Ui, height: f32) -> isize {
        if ui.input(|i| i.pointer.any_down()) {
            return 0;
        }
        // PeerListContent::selectSkipPage counts the fixed search field.
        self.step + self.page * ((height - HEADER - FOOTER).max(0.) / ROW) as isize
    }
}

pub(in crate::ui) fn peer_list_selection(
    current: Option<usize>,
    length: usize,
    step: isize,
) -> Option<usize> {
    // Pass through the first row on the way to or from "no selection".
    match current.filter(|&i| i < length) {
        None => (step > 0 && length != 0).then_some(0),
        Some(0) if step < 0 => None,
        Some(i) => Some(i.saturating_add_signed(step).min(length - 1)),
    }
}

// PageUp/Down move by visible rows, including disabled entries. Only the
// target is advanced to an enabled entry (PeerListContent::selectSkip).
pub(in crate::ui) fn enabled_selection(
    current: Option<usize>,
    length: usize,
    step: isize,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let first = (0..length).find(|&i| enabled(i))?;
    let last = (first..length).rfind(|&i| enabled(i))?;
    let start = current.filter(|&i| i >= first && i <= last && enabled(i));
    let mut target = first + peer_list_selection(start.map(|i| i - first), last - first + 1, step)?;
    while !enabled(target) {
        target = target.saturating_add_signed(step.signum());
    }
    Some(target)
}

fn search_field(ui: &mut egui::Ui, view: &mut Search, picker: bool) -> SearchKeys {
    peer_search_field(ui, &mut view.query, &mut view.focus, picker)
}

pub(in crate::ui) fn peer_search_field(
    ui: &mut egui::Ui,
    query: &mut String,
    focus: &mut bool,
    picker: bool,
) -> SearchKeys {
    if !query.is_empty()
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        query.clear();
        *focus = true;
    }
    let rect = full_row(ui, SEARCH);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0., color("boxSearchBg"));
    let mask = assets::load_adaptive_mask(
        ui.ctx(),
        "channel-admin-search",
        [
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search@2x.png"
            ),
            include_bytes!(
                "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/box_search@3x.png"
            ),
        ],
    );
    assets::paint_icon(
        &painter,
        &mask,
        Rect::from_min_size(rect.min + Vec2::new(18., 15.), Vec2::splat(16.)),
        color("menuIconFg"),
    );
    let clear_width = if query.is_empty() { 8. } else { 40. };
    // The desktop theme gives the field a 40 px minimum even when its
    // TextEdit frame is disabled. Centre that hit area in the 44 px row.
    let input_rect = Rect::from_min_max(
        rect.min + Vec2::new(46., 2.),
        rect.max - Vec2::new(clear_width, 2.),
    );
    let response = ui.place(
        input_rect,
        egui::TextEdit::singleline(query)
            .id_salt(("admin-search", picker))
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(13.))
            .hint_text(egui::RichText::new("Поиск").color(color("placeholderFg")))
            .align(Align2::LEFT_CENTER)
            .min_size(input_rect.size())
            .margin(egui::Margin::symmetric(0, 0))
            .desired_width(input_rect.width())
            .char_limit(128),
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1., color("shadowFg")),
    );
    crate::ui::appearance::input_menu::show(&response, query, 128);
    if std::mem::take(focus) {
        response.request_focus();
    }
    if !query.is_empty() {
        let clear =
            Rect::from_center_size(rect.right_center() - Vec2::new(22., 0.), Vec2::splat(36.));
        let target = ui
            .interact(
                clear,
                ui.scope_id().with("admin-search-clear"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let tint = color(if target.hovered() {
            "boxTitleCloseFgOver"
        } else {
            "boxTitleCloseFg"
        });
        let center = clear.center();
        for slope in [-1., 1.] {
            let offset = Vec2::new(5.5, 5.5 * slope);
            painter.line_segment(
                [center - offset, center + offset],
                egui::Stroke::new(1.5, tint),
            );
        }
        if target.clicked() {
            query.clear();
            response.request_focus();
        }
    }
    if response.has_focus() || response.lost_focus() {
        SearchKeys::read(ui)
    } else {
        SearchKeys::default()
    }
}

// The desktop client highlights only the matching prefix on global hits.
// The participant's presence remains available to the editor after selection.
pub(in crate::ui) fn highlighted_mention<'a>(
    name: &'a str,
    query: &str,
) -> Option<(&'a str, &'a str)> {
    let prefix = query.strip_prefix('@').unwrap_or(query);
    let (first, rest) = name.split_at_checked(prefix.len())?;
    (!first.is_empty() && first.eq_ignore_ascii_case(prefix)).then_some((first, rest))
}

fn participant_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    user: &Participant,
    now: chrono::DateTime<Local>,
    admin_view: bool,
    badges: bool,
    remove: Option<Access>,
    keyboard: Option<bool>,
    mention: Option<(&str, &str)>,
) -> (egui::Response, bool) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    if !ui.is_rect_visible(rect) {
        return (response, false);
    }
    let painter = ui.painter_at(rect);
    let highlighted = keyboard.unwrap_or_else(|| {
        response.contains_pointer()
            || response.is_pointer_button_down_on()
            || ui.rect_contains_pointer(rect)
    });
    if highlighted {
        painter.rect_filled(
            rect,
            0.,
            color(if response.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "contactsBgOver"
            }),
        );
    }
    if !app.ayu.streamer_mode {
        widgets::peer_avatar(
            ui,
            Rect::from_min_size(rect.min + Vec2::new(16., 7.), Vec2::splat(42.)),
            app.avatar_for(user.id),
            &user.title,
            user.id,
            user.peer
                .as_ref()
                .and_then(crate::telegram::name_color::peer_name_color),
        );
        app.request_avatar(user.id);
    }
    let (badge, badge_fg) = match &user.role {
        Role::Owner(admin) => (
            if admin.rank.is_empty() || app.ayu.streamer_mode {
                "владелец"
            } else {
                &admin.rank
            },
            "rankOwnerFg",
        ),
        Role::Admin(admin) => (
            if admin.rank.is_empty() || app.ayu.streamer_mode {
                "админ"
            } else {
                &admin.rank
            },
            "rankAdminFg",
        ),
        Role::Member(rank) => (
            if app.ayu.streamer_mode {
                ""
            } else {
                rank.as_str()
            },
            "rankAdminFg",
        ),
    };
    let right = rect.right() - 20.;
    let hovering_action = remove.is_some_and(|a| {
        if admin_view {
            a.can_edit(user) && matches!(user.role, Role::Admin(_))
        } else {
            user.id > 0 && a.can_restrict(user)
        }
    }) && highlighted;
    let badge_width = if user.exception.is_some() && remove.is_some_and(|a| a.can_restrict(user)) {
        removed::link_width(ui) + 12.
    } else if !badges || badge.is_empty() {
        0.
    } else {
        let font = FontId::proportional(12.);
        let fg = color(badge_fg);
        let (badge, width) =
            appearance::elided_text(ui, badge, font.clone(), fg, (rect.width() - 176.).min(125.));
        if badge.is_empty() {
            0.
        } else {
            let pill = Rect::from_min_size(
                egui::pos2(
                    right - width - 10.,
                    rect.center().y - 9. + if hovering_action { 12. } else { 0. },
                ),
                Vec2::new(width + 10., 18.),
            );
            painter.rect_filled(pill, 8.5, fg.gamma_multiply(0.15));
            painter.text(pill.center(), Align2::CENTER_CENTER, badge, font, fg);
            width + 20.
        }
    };
    let action_width = if hovering_action {
        removed::link_width(ui) + 12.
    } else {
        badge_width
    };
    let bounds = Rect::from_min_size(
        rect.min + Vec2::new(74., 9.),
        Vec2::new((right - rect.left() - 74. - action_width).max(0.), 18.),
    );
    let flags = user.peer.as_ref().map(crate::telegram::peer_flags);
    crate::ui::peer_list_badges::Badges::for_peer(app, user.id, None, flags).paint(
        ui,
        app,
        &user.title,
        bounds,
        color("contactsNameFg"),
        highlighted,
    );
    let origin = rect.min + Vec2::new(74., 30.);
    let edge = right - if hovering_action { badge_width } else { 0. };
    let font = FontId::proportional(13.);
    let normal = color(if highlighted {
        "contactsStatusFgOver"
    } else {
        "contactsStatusFg"
    });
    let active = color("contactsStatusFgOnline");
    if let Some((matched, rest)) = mention {
        let prefix = format!("@{matched}");
        let mut pos = origin;
        for (part, ink) in [(prefix.as_str(), active), (rest, normal)] {
            if part.is_empty() || pos.x >= edge {
                break;
            }
            let (shown, _) = appearance::elided_text(ui, part, font.clone(), ink, edge - pos.x);
            let shortened = shown != part;
            pos.x = painter
                .text(pos, Align2::LEFT_TOP, shown, font.clone(), ink)
                .right();
            if shortened {
                break;
            }
        }
    } else {
        let (status, online) = status_text(user, now, admin_view);
        let fg = if online { active } else { normal };
        let (text, _) = appearance::elided_text(
            ui,
            app.display_text(&status),
            font.clone(),
            fg,
            (edge - origin.x).max(0.),
        );
        painter.text(origin, Align2::LEFT_TOP, text, font, fg);
    }
    (
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        highlighted,
    )
}

fn status_text(
    user: &Participant,
    now: chrono::DateTime<Local>,
    admin_view: bool,
) -> (String, bool) {
    if let Some(entry) = user.exception {
        let by = user
            .promoted_by
            .as_ref()
            .map_or("Unknown", |actor| actor.title.as_str());
        let phrase = if entry.removed {
            tr("lng_channel_banned_status_removed_by", "Исключил(а) {user}")
        } else {
            tr(
                "lng_channel_banned_status_restricted_by",
                "Ограничил(а) {user}",
            )
        };
        return (phrase.replace("{user}", by), false);
    }
    if admin_view && matches!(user.role, Role::Owner(_)) {
        return ("Владелец".into(), false);
    }
    if let Some(reads) = user.bot_reads_messages {
        return (
            (if reads {
                "имеет доступ к сообщениям"
            } else {
                "не имеет доступа к сообщениям"
            })
            .to_owned(),
            false,
        );
    }
    if admin_view && matches!(user.role, Role::Admin(_)) {
        return (
            user.promoted_by.as_ref().map_or_else(
                || "Администратор".into(),
                |actor| format!("Назначил(а) {}", actor.title),
            ),
            false,
        );
    }
    presence_text(&user.presence, now).unwrap_or_else(|| ("был(а) давно".into(), false))
}

pub(in crate::ui) fn bot_rights(requested: Rights, access: Access) -> Rights {
    let mut granted = Rights::default();
    for &(_, options) in if access.group {
        GROUP_RIGHTS
    } else {
        CHANNEL_RIGHTS
    } {
        for &right in options {
            if matches!(right, Right::Topics) && !access.forum {
                continue;
            }
            granted.set(
                right,
                access.allowed.has(right)
                    && requested.has(right)
                    && !access.always_enabled.has(right),
            );
        }
    }
    granted.set(Right::Other, access.allowed.has(Right::Other));
    granted
}

#[cfg(test)]
#[test]
fn invited_bot_rights_are_limited_by_chat_and_admin_permissions() {
    use Right::*;
    let requested = Rights::from_flags(&[Post, Topics, Info, Pin, Direct, AddAdmins]);
    let mut access = Access::for_test(Rights::from_flags(&[Post, Topics, Info, Pin, Direct]));
    access.always_enabled = Rights::from_flags(&[Pin]);
    assert_eq!(bot_rights(requested, access), Rights::from_flags(&[Info]));
    access.forum = true;
    assert!(bot_rights(requested, access).has(Topics));
    access.group = false;
    assert_eq!(
        bot_rights(requested, access),
        Rights::from_flags(&[Post, Info, Direct])
    );
    assert_eq!(bot_rights(Rights::default(), access), Rights::default());
}

fn edit_view(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    edit: &mut Editor,
    access: Option<Access>,
    height: f32,
    pending: bool,
    error: Option<&str>,
) -> Option<Action> {
    participant::edit(ui, app, edit, access, height, pending, error)
}

type RightsSection = (&'static str, &'static [Right]);
const STORIES: RightsSection = (
    "lng_rights_channel_manage_stories",
    &[Right::PostStories, Right::EditStories, Right::DeleteStories],
);
const GROUP_RIGHTS: &[RightsSection] = &[
    (
        "",
        &[
            Right::Info,
            Right::Welcome,
            Right::Delete,
            Right::Ban,
            Right::Invite,
            Right::Topics,
            Right::Pin,
        ],
    ),
    STORIES,
    (
        "",
        &[
            Right::Call,
            Right::Ranks,
            Right::Anonymous,
            Right::AddAdmins,
        ],
    ),
];
const CHANNEL_RIGHTS: &[RightsSection] = &[
    ("", &[Right::Info, Right::Welcome]),
    (
        "lng_rights_channel_manage",
        &[Right::Post, Right::Edit, Right::Delete],
    ),
    STORIES,
    (
        "",
        &[
            Right::Invite,
            Right::Call,
            Right::Direct,
            Right::AddAdmins,
            Right::Ban,
        ],
    ),
];

fn section_title(key: &str) -> &'static str {
    tr(
        key,
        if key == STORIES.0 {
            "Управление историями"
        } else {
            "Управление публикациями"
        },
    )
}

fn right_title(r: Right, access: Option<Access>, bot: bool) -> &'static str {
    use crate::telegram::group_admin::permissions::Rule;
    use Right::*;
    let group = access.is_some_and(|a| a.group);
    match r {
        Info if group => tr("lng_rights_group_info", "Изменение профиля группы"),
        Info => tr("lng_rights_channel_info", "Изменение профиля канала"),
        Welcome if bot && group => tr(
            "lng_rights_group_send_welcome_messages",
            "Отправка приветствий",
        ),
        Welcome if bot => tr("lng_rights_send_welcome_messages", "Отправка приветствий"),
        Welcome => tr(
            "lng_rights_manage_welcome_messages",
            "Управление приветствиями",
        ),
        Post => tr("lng_rights_channel_post", "Публикация сообщений"),
        Edit => tr("lng_rights_channel_edit", "Изменение чужих публикаций"),
        Delete if group => tr("lng_rights_group_delete", "Удаление сообщений"),
        Delete => tr("lng_rights_channel_delete", "Удаление чужих публикаций"),
        Ban => tr("lng_rights_group_ban", "Блокировка пользователей"),
        Invite if group && access.is_some_and(|a| a.defaults.allowed(Rule::Invite)) => {
            tr("lng_rights_group_invite_link", "Пригласительные ссылки")
        }
        Invite => tr("lng_rights_group_invite", "Добавление участников"),
        Topics => tr("lng_rights_group_topics", "Управление темами"),
        Pin => tr("lng_rights_group_pin", "Закрепление сообщений"),
        PostStories => tr("lng_rights_channel_post_stories", "Публикация историй"),
        EditStories => tr("lng_rights_channel_edit_stories", "Изменение чужих историй"),
        DeleteStories => tr(
            "lng_rights_channel_delete_stories",
            "Удаление чужих историй",
        ),
        Call if group => tr("lng_rights_group_manage_calls", "Управление видеочатами"),
        Call => tr("lng_rights_channel_manage_calls", "Управление трансляциями"),
        Ranks => tr(
            "lng_rights_group_manage_ranks",
            "Изменение тегов участников",
        ),
        Anonymous => tr("lng_rights_group_anonymous", "Анонимность"),
        Direct => tr(
            "lng_rights_channel_manage_direct",
            "Доступ к сообщениям каналу",
        ),
        AddAdmins => tr("lng_rights_add_admins", "Добавление администраторов"),
        Other | Linked => unreachable!("not a channel or group option"),
    }
}

fn full_row(ui: &mut egui::Ui, height: f32) -> Rect {
    ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover())
        .0
}

fn heading(ui: &mut egui::Ui, title: &str) {
    let rect = full_row(ui, HEADER);
    ui.painter_at(rect).text(
        rect.min + Vec2::new(24., 24.),
        Align2::LEFT_CENTER,
        title,
        semibold(16.),
        color("boxTitleFg"),
    );
}

fn message(ui: &mut egui::Ui, message: &str, role: &'static str) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(24, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(message).size(14.).color(color(role)));
        });
}

fn button(ui: &mut egui::Ui, footer: Rect, text: &str, left: bool, enabled: bool) -> bool {
    let edge = if left {
        footer.left() + 10.
    } else {
        footer.right() - 10.
    };
    button_at(ui, footer, edge, text, left, enabled).0
}

fn button_at(
    ui: &mut egui::Ui,
    footer: Rect,
    edge: f32,
    text: &str,
    left: bool,
    enabled: bool,
) -> (bool, f32) {
    let font = semibold(14.);
    let fg = color(if enabled {
        "lightButtonFg"
    } else {
        "windowSubTextFg"
    });
    let width = ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), fg)
        .size()
        .x
        + 30.;
    let x = if left { edge } else { edge - width };
    let rect = Rect::from_min_size(egui::pos2(x, footer.top() + 10.), Vec2::new(width, 34.));
    let mut response = ui.interact(
        rect,
        ui.scope_id().with(("admin-button", text)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let over = enabled && (response.hovered() || response.has_focus());
    let painter = ui.painter_at(footer);
    if over {
        painter.rect_filled(
            rect,
            4.,
            color(if response.is_pointer_button_down_on() {
                "lightButtonBgRipple"
            } else {
                "lightButtonBgOver"
            }),
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        if over { color("lightButtonFgOver") } else { fg },
    );
    (enabled && response.clicked(), x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{channel_tools::admins::Admin, profile::Presence};

    fn participant(id: i64, title: &str, username: &str) -> Participant {
        Participant {
            id,
            reference: None,
            peer: None,
            invited_by_me: false,
            exception: None,
            outside: false,
            title: title.into(),
            usernames: vec![username.into()],
            role: Role::Admin(Admin {
                rights: Rights::default(),
                rank: String::new(),
            }),
            is_self: false,
            bot_reads_messages: None,
            presence: Presence::Unknown,
            promoted_by: None,
            can_edit: false,
        }
    }

    #[test]
    fn list_navigation_needs_selection_or_query_and_does_not_wrap() {
        use egui::{Event, Key};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut panel = Panel::with_list(-42, Kind::Admins, ListState::default());
        panel.admin_list.rows = (1..=14)
            .map(|id| participant(id, &format!("User {id}"), "test"))
            .collect();
        let mut frame = |events: Vec<Event>| {
            let mut picked = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(364., 594.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if let Some(action) = list_view(ui, &mut app, &mut panel, 594.) {
                        let Action::Edit(user) = action else {
                            panic!("unexpected list action")
                        };
                        picked = Some(user.id);
                    }
                },
            );
            out.textures_delta.clear();
            (panel.search.selection, picked)
        };
        let key = |key| {
            vec![Event::Key {
                key,
                physical_key: None,
                repeat: false,
                pressed: true,
                modifiers: Default::default(),
            }]
        };
        frame(vec![]);
        assert_eq!(frame(key(Key::ArrowUp)), (None, None));
        assert_eq!(frame(key(Key::Enter)), (None, None));
        frame(vec![]);
        assert_eq!(frame(key(Key::PageDown)), (Some(0), None));
        assert_eq!(frame(key(Key::PageDown)), (Some(8), None));
        assert_eq!(frame(key(Key::PageUp)), (Some(0), None));
        assert_eq!(frame(key(Key::ArrowUp)), (None, None));
        assert_eq!(frame(vec![Event::Text("User 7".into())]), (None, None));
        assert_eq!(frame(key(Key::Enter)), (None, Some(7)));
        assert_eq!(Kind::Roster(true).title(true), "Добавить пользователей");
    }

    #[test]
    fn protected_owner_enter_only_returns_to_the_exception_picker() {
        use grammers_session::types::{PeerId, PeerRef};
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut owner = participant(42, "Тест", "test");
        owner.reference = Some(PeerRef {
            id: PeerId::user(42).unwrap(),
            auth: Default::default(),
        });
        let Role::Admin(fields) = owner.role else {
            unreachable!()
        };
        owner.role = Role::Owner(fields);
        owner.is_self = true;
        let mut panel = Panel::with_list(-17, Kind::Exceptions, ListState::default());
        panel.picker = Some(Search::default());
        panel.restricted = Some(exceptions::Edit::new(owner, Access::for_owner_test(true)));
        let events = vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            repeat: false,
            pressed: true,
            modifiers: Default::default(),
        }];
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                ui.set_width(320.);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let editor = panel.restricted.as_mut().unwrap();
                assert!(editor.informing());
                assert!(matches!(
                    editor.view(ui, &app, 640., false, None),
                    Some(Action::Back)
                ));
                assert!(!ui.input(|i| i.key_pressed(egui::Key::Enter)));
            },
        );
        output.textures_delta.clear();
        let text = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().contains("администрирует") => {
                    Some(t)
                }
                _ => None,
            })
            .unwrap();
        let rows = &text.galley.rows;
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows[3].glyphs.iter().map(|g| g.chr).collect::<String>(),
            "нет прав, чтобы его разжаловать."
        );
        assert!(!panel.back());
        assert!(panel.picker.as_ref().unwrap().focus);
        assert!(panel.pending_save.is_none() && panel.restricted.is_none());
    }

    #[test]
    fn participant_editors_render_with_real_palette_and_without_writing() {
        use grammers_session::types::{PeerId, PeerRef};
        let ctx = egui::Context::default();
        let app = RAyugramApp::isolated(&ctx);
        let mut user = participant(42, "Тест", "test");
        user.reference = Some(PeerRef {
            id: PeerId::user(user.id).unwrap(),
            auth: Default::default(),
        });
        user.can_edit = true;
        let access = Access::for_test(Rights::from_flags(&[
            Right::Ranks,
            Right::Ban,
            Right::AddAdmins,
        ]));
        let mut member = user.clone();
        member.role = Role::Member(String::new());
        for target in [member, user.clone()] {
            let mut editor = exceptions::Edit::new(target, access);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(WIDTH);
                assert!(editor.view(ui, &app, 460., false, None).is_none());
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
        for mode in [
            participant::Mode::Tag,
            participant::Mode::Rights,
            participant::Mode::Kick,
        ] {
            let mut editor = Editor::new(user.clone(), Some(access));
            editor.mode = mode;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(if mode == participant::Mode::Tag {
                    320.
                } else {
                    WIDTH
                });
                assert!(
                    participant::edit(ui, &app, &mut editor, Some(access), 460., false, None)
                        .is_none()
                );
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }

    #[test]
    fn only_matching_username_prefixes_replace_presence_in_search() {
        let parts = highlighted_mention("TestA_bot", "@teSTa");
        assert_eq!(parts, Some(("TestA", "_bot")));
        assert_eq!(
            highlighted_mention("TestA_bot", "testa_bot"),
            Some(("TestA_bot", ""))
        );
        for query in ["@", "", "bot", "тест", "testa_bot2"] {
            assert!(highlighted_mention("TestA_bot", query).is_none());
        }
    }

    #[test]
    fn admin_search_filters_by_name_and_keeps_stale_pages_out_of_the_list() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.selected_chat = Some(-100_000_000_042);
        let mut panel = Panel::open(&mut app, -100_000_000_042);
        let make_page = |rows| {
            Ok(ToolPage::Admins(Page::Participants {
                rows,
                next: None,
                access: None,
            }))
        };
        panel.admin_list.pending = Some(2);
        assert!(!panel.admin_list.receive(
            1,
            &make_page(vec![participant(3, "Старый запрос", "stale")])
        ));
        assert!(panel.admin_list.receive(
            2,
            &make_page(vec![
                participant(1, "Алиса Иванова", "alice"),
                participant(2, "Борис Петров", "boris")
            ])
        ));
        for q in ["@ali", "ИВАН алИ", "ivan al", "fkb"] {
            let terms = crate::text::names::peer::Query::new(q);
            assert!(matches_query(&panel.admin_list.rows[0], &terms), "{q}");
        }
        panel.search.query = "иван али".into();
        app.channel_tools.admins = Some(panel);

        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 600.));
        let mut render = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |root| {
                    dialog(root, &mut app);
                },
            );
            output.textures_delta.clear();
            output
        };
        render();
        let output = render();
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(frame) if frame.corner_radius == egui::CornerRadius::same(8)
                && (frame.rect.width() - WIDTH).abs() <= 1.
        )));
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Администраторы") && labels.contains(&"Закрыть"));
        assert!(labels.contains(&"Алиса Иванова"));
        assert!(!labels.contains(&"Борис Петров") && !labels.contains(&"Старый запрос"));
        assert!(!labels.contains(&"Добавить администратора"));
    }
}
