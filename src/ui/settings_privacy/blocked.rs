//! Settings::Blocked and BlockedBoxController. Only the linked action removes a peer.
use super::{
    BlockedPeer, Command, Overview, OverviewAction, RAyugramApp as App, divider_text,
    no_icon_settings_row,
};
use crate::{
    model::ChatKind,
    telegram::{
        call_log::{Action, Outcome},
        profile,
        search::ChatType,
        settings_privacy::block_candidate,
    },
    ui::{
        appearance::{elided_text, source_texture},
        assets::paint_icon,
        call_log::{avatar, contacts::search_matches},
        calls::join,
        channel_settings::modal_footer_button,
        chats, directory,
        multi_select::{Selection, deleted_userpic},
        peer_list_badges::Badges,
        scroll, settings_search,
        theme::{color, semibold},
    },
};
use eframe::egui::{self, Align2, FontId, Key, Rect, Sense, Vec2, pos2, vec2};
use grammers_client::peer::Peer;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const ADD: &str = "Добавить пользователя";
const ROW: f32 = 56.;
const ABOUT: &str = "Заблокированные пользователи не могут писать Вам и приглашать Вас в группы. Они также не видят Вашу фотографию, истории и время последнего захода.";

fn count_label(count: usize) -> String {
    let words = chats::plural_ru(
        count as i32,
        "заблокированный пользователь",
        "заблокированных пользователя",
        "заблокированных пользователей",
    );
    format!("{count} {words}")
}

pub(super) fn pinned(ui: &mut egui::Ui, app: &mut App, state: &mut Overview) {
    ui.add_space(6.);
    let enabled = state.blocked.is_some() && !state.blocked_pending && !app.ayu.streamer_mode;
    let (r, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), 40.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let over = enabled && hit.hovered();
    if over {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    settings_search::row(ui, ADD, &hit);
    let fg = color(if enabled {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    let icon = source_texture(
        ui,
        include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/block@2x.png"
        ),
    );
    paint_icon(
        ui.painter(),
        &icon,
        Rect::from_center_size(r.left_center() + vec2(32., 0.), Vec2::splat(24.)),
        fg,
    );
    ui.painter().text(
        r.left_center() + vec2(60., 0.),
        Align2::LEFT_CENTER,
        ADD,
        FontId::proportional(14.),
        fg,
    );
    if enabled
        && hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        let request_id = app.next_request_id();
        let users = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .filter(|c| c.kind == ChatKind::Private && block_candidate(c.id, app.account.id))
            .map(|c| c.id)
            .collect();
        app.send(Command::CachedUsers { request_id, users });
        state.blocked_picker = Some(Picker {
            cached: Some(request_id),
            ..Picker::new()
        });
        directory::refresh_contacts(app);
    }
    ui.add_space(6.);
    divider_text(ui, ABOUT);
    if let Some(users) = &state.blocked
        && !users.is_empty()
    {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        ui.painter().text(
            r.left_center() + vec2(22., 5.),
            Align2::LEFT_CENTER,
            count_label(users.len()),
            semibold(14.),
            color("windowActiveTextFg"),
        );
    }
}

fn empty(ui: &mut egui::Ui, start: Instant) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 240.), Sense::hover());
    let center = r.center_top();
    super::super::dialog_quick::animation::paint_asset(
        ui.painter(),
        include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/blocked_peers_empty.tgs"
        ),
        Rect::from_center_size(center + vec2(0., 84.), Vec2::splat(120.)),
        start.elapsed().as_secs_f64(),
        None,
    );
    ui.painter().text(
        center + vec2(0., 168.),
        Align2::CENTER_CENTER,
        "Нет заблокированных пользователей",
        semibold(16.),
        color("boxTitleFg"),
    );
    ui.painter().text(
        center + vec2(0., 197.),
        Align2::CENTER_CENTER,
        "Вы ещё никого не заблокировали.",
        FontId::proportional(14.),
        color("windowSubTextFg"),
    );
}

fn info(peer: &BlockedPeer) -> String {
    match &peer.data {
        Some(Peer::User(u)) => {
            if let Some(phone) = u.phone().filter(|s| !s.is_empty()) {
                return profile::format_phone(phone);
            }
            if let Some(name) = u.username().filter(|s| !s.is_empty()) {
                return format!("@{name}");
            }
            if u.is_bot() {
                return "бот".into();
            }
        }
        _ if peer.id < 0 => return "группа".into(),
        _ => (),
    }
    "неизвестный номер".into()
}

#[derive(Default, Debug, PartialEq)]
enum Hit {
    #[default]
    None,
    History,
    Unblock,
    Block,
}

fn badges(
    id: i64,
    user: Option<&grammers_client::peer::User>,
    chat: Option<&crate::model::Chat>,
    app: &App,
) -> Badges {
    let flags = match user.map(|user| &user.raw) {
        Some(grammers_tl_types::enums::User::User(raw)) => {
            Some(crate::telegram::PeerFlags::from(raw))
        }
        _ => None,
    };
    Badges::for_peer(app, id, chat, flags)
}

struct Row<'a> {
    id: i64,
    title: &'a str,
    details: &'a str,
    deleted: bool,
    badges: Badges,
    online: bool,
    in_picker: bool,
    disabled: bool,
    active: bool,
}

fn draw(ui: &mut egui::Ui, app: &App, item: Row<'_>) -> Hit {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    if !ui.is_rect_visible(r) {
        return Hit::None;
    }
    let text = FontId::proportional(13.);
    let action = (!item.in_picker).then(|| {
        ui.painter().layout_no_wrap(
            "Разблокировать".into(),
            text.clone(),
            color("windowActiveTextFg"),
        )
    });
    let link_width = action.as_ref().map_or(0., |g| g.size().x);
    let edge = r.right() - 20.;
    let label = Rect::from_center_size(
        pos2(edge - link_width / 2., r.center().y),
        vec2(link_width, 19.),
    );
    let id = ui.scope_id().with(("blocked-row", item.id));
    let can_click = !app.ayu.streamer_mode && (!item.in_picker || !item.disabled);
    let row = ui.interact(
        r,
        id,
        if can_click {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    // The link owns both down and up. Dragging a pressed history row onto the
    // action must never turn it into an unblock.
    let link = (!item.in_picker && can_click && !item.disabled).then(|| {
        ui.interact(label, id.with("unblock"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    let over_link = link.as_ref().is_some_and(|l| l.hovered());
    if (can_click && (row.hovered() || item.active)) || over_link {
        ui.painter().rect_filled(r, 0., color("windowBgOver"));
    }
    if let Some(g) = action {
        let fg = color(if item.disabled || !can_click {
            "windowSubTextFg"
        } else {
            "windowActiveTextFg"
        });
        ui.painter().galley_with_override_text_color(
            label.left_center() - vec2(0., g.size().y / 2.),
            g,
            fg,
        );
        if over_link {
            ui.painter()
                .hline(label.x_range(), label.bottom() - 2., (1., fg));
        }
    }
    let center = r.left_center() + vec2(37., 0.);
    let checked = item.in_picker && item.disabled;
    let size = if checked { 36. } else { 42. };
    if item.deleted && !app.ayu.streamer_mode {
        deleted_userpic(ui, app, center, item.id, size);
    } else {
        avatar(ui, app, center, item.id, item.title, size);
    }
    if checked {
        let accent = color("windowSubTextFg");
        ui.painter().circle_stroke(center, 21., (2., accent));
        let pos = center + vec2(13., 13.);
        ui.painter().circle_filled(pos, 11., color("windowBg"));
        ui.painter().circle_filled(pos, 9., accent);
        ui.painter().add(egui::Shape::line(
            vec![
                pos + vec2(-4., 0.),
                pos + vec2(-1., 3.),
                pos + vec2(5., -3.),
            ],
            (1.5, color("activeButtonFg")),
        ));
    }
    let start = r.min + vec2(74., 18.);
    let available = (label.left() - start.x - if item.in_picker { 0. } else { 8. }).max(0.);
    let fg = color(if checked {
        "windowSubTextFg"
    } else {
        "windowFg"
    });
    item.badges.paint(
        ui,
        app,
        item.title,
        Rect::from_center_size(start + vec2(available * 0.5, 0.), vec2(available, 24.)),
        fg,
        row.hovered() || item.active,
    );
    let fg = color(if item.online && !checked {
        "windowActiveTextFg"
    } else {
        "windowSubTextFg"
    });
    let status = if checked {
        "уже заблокирован"
    } else {
        item.details
    };
    let details = elided_text(ui, app.display_text(status), text.clone(), fg, available).0;
    ui.painter().text(
        r.min + vec2(74., 39.),
        Align2::LEFT_CENTER,
        details,
        text,
        fg,
    );
    if link.is_some_and(|l| l.clicked()) {
        Hit::Unblock
    } else if can_click
        && !over_link
        && row
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        if item.in_picker {
            Hit::Block
        } else {
            Hit::History
        }
    } else {
        Hit::None
    }
}

pub(super) fn page(ui: &mut egui::Ui, app: &mut App, state: &mut Overview) {
    let mut change = None;
    if let Some(peers) = state.blocked.as_ref() {
        if peers.is_empty() {
            empty(
                ui,
                *state.blocked_empty_since.get_or_insert_with(Instant::now),
            );
        } else {
            state.blocked_empty_since = None;
            let height = ui.cursor().top();
            for peer in peers {
                let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
                if !ui.is_rect_visible(r) {
                    ui.add_space(ROW);
                    continue;
                }
                let user = if let Some(Peer::User(user)) = &peer.data {
                    Some(user)
                } else {
                    None
                };
                let badges = badges(peer.id, user, None, app);
                let hit = draw(
                    ui,
                    app,
                    Row {
                        id: peer.id,
                        title: &peer.name,
                        details: &info(peer),
                        deleted: user.is_some_and(|u| u.deleted()) || peer.data.is_none(),
                        badges,
                        online: false,
                        in_picker: false,
                        disabled: state.blocked_pending,
                        active: false,
                    },
                );
                match hit {
                    Hit::Unblock => change = Some((peer.id, peer.peer)),
                    Hit::History => {
                        if let Some(data) = &peer.data {
                            app.open_discovered_peer(data);
                        } else if app
                            .chats
                            .iter()
                            .chain(&app.archived_chats)
                            .any(|c| c.id == peer.id)
                        {
                            app.show_settings = false;
                            app.select_chat(peer.id);
                        }
                    }
                    _ => (),
                }
            }
            ui.add_space((202. - (ui.cursor().top() - height)).max(10.));
        }
    } else if state.blocked_pending {
        ui.vertical_centered(|ui| {
            ui.add_space(88.);
            ui.spinner();
            ui.add_space(130.);
        });
    }
    if let Some(error) = &state.blocked_error {
        divider_text(ui, error);
        if no_icon_settings_row(ui, "Повторить загрузку", None, true).clicked() {
            state.request(app, OverviewAction::Blocked, None);
        }
    }
    if let Some((target, input)) = change
        && !state.blocked_pending
        && !app.ayu.streamer_mode
    {
        state.request(
            app,
            OverviewAction::ChangeBlocked {
                target,
                blocked: false,
            },
            input,
        );
    }
}

#[derive(Default)]
pub(super) struct Picker {
    query: String,
    focus: bool,
    selection: Selection,
    cached: Option<u64>,
    local: std::collections::HashMap<i64, Peer>,
    due: Option<Instant>,
    pending: Option<u64>,
    found: Vec<Peer>,
    error: Option<String>,
    active: Option<i64>,
    reveal: bool,
}

impl Overview {
    pub(crate) fn accepts_blocked_search(&self, req: u64) -> bool {
        self.blocked_picker
            .as_ref()
            .is_some_and(|p| p.pending == Some(req) || p.cached == Some(req))
    }
    pub(crate) fn receive_blocked_search(&mut self, req: u64, result: Result<Outcome, String>) {
        let Some(p) = self.blocked_picker.as_mut() else {
            return;
        };
        if p.cached == Some(req) {
            p.cached = None;
            if let Ok(Outcome::Found(users)) = result {
                for u in users {
                    if let Some(id) = u.id().bot_api_dialog_id() {
                        p.local.insert(id, u);
                    }
                }
            }
        } else if p.pending == Some(req) {
            p.pending = None;
            match result {
                Ok(Outcome::Found(users)) => p.found = users,
                Err(err) => p.error = Some(err),
                _ => (),
            }
        }
    }
}

struct Candidate<'a> {
    id: i64,
    name: std::borrow::Cow<'a, str>,
    chat: Option<&'a crate::model::Chat>,
    user: Option<&'a grammers_client::peer::User>,
    global: bool,
}

impl Candidate<'_> {
    fn details(&self) -> (String, bool) {
        if let Some(chat) = self.chat
            && (!chat.bot && chat.presence.is_some() || chat.bot && chat.members_count.is_some())
        {
            return chats::chat_status(chat);
        }
        if let Some(user) = self.user {
            if user.is_bot() {
                let active = match &user.raw {
                    grammers_tl_types::enums::User::User(raw) => raw.bot_active_users,
                    _ => None,
                };
                return chats::bot_status(active);
            }
            if self.global
                && let Some(name) = user.username()
            {
                return (format!("@{name}"), true);
            }
            if user.deleted() {
                return (String::new(), false);
            }
            return profile::presence_text(
                &profile::presence_from_raw(user.status()),
                chrono::Local::now(),
            )
            .unwrap_or_default();
        }
        if self.chat.is_some_and(|c| c.bot) {
            ("бот".into(), false)
        } else {
            (String::new(), false)
        }
    }
}

fn candidates<'a>(
    app: &'a App,
    query: &str,
    local: &'a std::collections::HashMap<i64, Peer>,
    remote: &'a [Peer],
) -> Vec<Candidate<'a>> {
    let term = query.trim().to_lowercase();
    let matches = |name: &str, username: Option<&str>| {
        term.is_empty()
            || search_matches(
                &name.to_lowercase(),
                &username.unwrap_or_default().to_lowercase(),
                &term,
            )
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    let user = |p: &'a Peer| if let Peer::User(u) = p { Some(u) } else { None };
    for chat in app.chats.iter().chain(&app.archived_chats) {
        if chat.kind != ChatKind::Private
            || !block_candidate(chat.id, app.account.id)
            || !matches(&chat.title, chat.username.as_deref())
            || !seen.insert(chat.id)
        {
            continue;
        }
        let data = local.get(&chat.id).and_then(user);
        result.push(Candidate {
            id: chat.id,
            name: (&chat.title).into(),
            chat: Some(chat),
            user: data,
            global: false,
        });
    }
    for (p, global) in app
        .directory
        .peers
        .iter()
        .map(|p| (p, false))
        .chain(remote.iter().map(|p| (p, true)))
    {
        let Some(u) = user(p) else {
            continue;
        };
        let Some(id) = u.id().bot_api_dialog_id() else {
            continue;
        };
        if u.is_self() || !block_candidate(id, app.account.id) {
            continue;
        }
        let name = u.full_name();
        if (!global && !matches(&name, u.username())) || !seen.insert(id) {
            continue;
        }
        result.push(Candidate {
            id,
            name: name.into(),
            chat: None,
            user: Some(u),
            global,
        });
    }
    result
}

impl Picker {
    fn new() -> Self {
        Self {
            focus: true,
            ..Self::default()
        }
    }
    fn reload(&mut self) {
        self.pending = None;
        self.found.clear();
        self.error = None;
        self.active = None;
        self.reveal = false;
        self.due = (self.query.trim().chars().count() >= 3)
            .then(|| Instant::now() + Duration::from_millis(400));
    }
    fn show(&mut self, root: &egui::Ui, app: &mut App, state: &Overview) -> Option<Option<i64>> {
        let mut done = None;
        let modal = join::dialog(root, "settings-block-user").show(root.ctx(), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let size = self.selection.list_size(root, || {
                20. + ROW * candidates(app, "", &self.local, &[]).len() as f32
            });
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            join::heading(ui, r, "Выбор пользователя для блокировки");
            let top = Rect::from_min_size(r.min + vec2(0., 48.), vec2(r.width(), 44.));
            let nested = egui::Popup::is_any_open(ui.ctx());
            let reset = !nested
                && !self.query.is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            if reset {
                self.query.clear();
                self.focus = true;
            }
            let (height, _, changed) =
                self.selection
                    .show(ui, app, top, &[], &mut self.query, &mut self.focus);
            if changed || reset {
                self.reload();
            }
            if let Some(due) = self.due {
                if due <= Instant::now() {
                    self.due = None;
                    let req = app.next_request_id();
                    self.pending = Some(req);
                    app.send(Command::CallLogAction {
                        request_id: req,
                        action: Action::Search(self.query.trim().to_string(), ChatType::All),
                    });
                } else {
                    ui.ctx()
                        .request_repaint_after(due.saturating_duration_since(Instant::now()));
                }
            }
            let clip = Rect::from_min_max(top.min + vec2(0., height + 1.), r.max - vec2(0., 54.));
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(clip));
            panel.set_clip_rect(clip);
            let rows = candidates(app, &self.query, &self.local, &self.found);
            let blocked = state
                .blocked
                .iter()
                .flatten()
                .map(|u| u.id)
                .collect::<HashSet<_>>();
            let next =
                !nested && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
            let prev =
                !nested && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
            if next || prev {
                let old = rows.iter().position(|p| Some(p.id) == self.active);
                let index = if next {
                    (old.map_or(0, |i| i + 1)..rows.len()).find(|i| !blocked.contains(&rows[*i].id))
                } else {
                    (0..old.unwrap_or(rows.len()))
                        .rev()
                        .find(|i| !blocked.contains(&rows[*i].id))
                };
                if let Some(i) = index {
                    self.active = Some(rows[i].id);
                    self.reveal = true;
                }
            }
            if !nested && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                let choice = self.active.or_else(|| {
                    (!self.query.trim().is_empty())
                        .then(|| rows.first().map(|p| p.id))
                        .flatten()
                });
                if let Some(id) = choice
                    && !blocked.contains(&id)
                    && rows.iter().any(|p| p.id == id)
                {
                    done = Some(Some(id));
                }
            }
            let mut area =
                scroll::vertical(&panel, "block-candidates", false).auto_shrink([false, false]);
            if changed || reset {
                area = area.vertical_scroll_offset(0.);
            }
            let body = area.show(&mut panel, |ui| {
                ui.add_space(9.);
                let mut global = false;
                for p in &rows {
                    if !global && p.global {
                        global = true;
                        super::exceptions::separator(ui, "Глобальный поиск");
                    }
                    let active = self.active == Some(p.id);
                    let rect =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
                    if active && self.reveal {
                        ui.scroll_to_rect(rect, None);
                        self.reveal = false;
                    }
                    if !ui.is_rect_visible(rect) {
                        ui.add_space(ROW);
                        continue;
                    }
                    let (details, online) = p.details();
                    let hidden = blocked.contains(&p.id);
                    let badges = badges(p.id, p.user, p.chat, app);
                    let item = Row {
                        id: p.id,
                        title: &p.name,
                        details: &details,
                        badges,
                        deleted: p.user.is_some_and(|u| u.deleted()),
                        online,
                        in_picker: true,
                        disabled: hidden,
                        active,
                    };
                    if draw(ui, app, item) == Hit::Block {
                        done = Some(Some(p.id));
                    }
                }
                if let Some(error) = &self.error {
                    ui.colored_label(color("attentionButtonFg"), error);
                } else if rows.is_empty() {
                    ui.add_space(18.);
                    ui.vertical_centered(|ui| {
                        if self.due.is_some()
                            || self.pending.is_some()
                            || app.directory.pending.is_some()
                        {
                            ui.spinner();
                        } else {
                            ui.colored_label(color("windowSubTextFg"), "Ничего не найдено");
                        }
                    });
                }
                ui.add_space(10.);
            });
            scroll::overlay(&panel, &body, scroll::Kind::Dialogs);
            let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 54.), r.max);
            if modal_footer_button(ui, bar, r.right() - 10., "Отмена", true).0 {
                done = Some(None);
            }
        });
        if modal.should_close() {
            Some(None)
        } else {
            done
        }
    }
}

pub(super) fn overlay(root: &egui::Ui, app: &mut App) {
    let Some(mut picker) = app.privacy_overview.blocked_picker.take() else {
        return;
    };
    if app.ayu.streamer_mode {
        return;
    }
    let mut state = std::mem::take(&mut app.privacy_overview);
    match picker.show(root, app, &state) {
        None => state.blocked_picker = Some(picker),
        Some(Some(target))
            if block_candidate(target, app.account.id)
                && !state.blocked_pending
                && state
                    .blocked
                    .as_ref()
                    .is_some_and(|rows| !rows.iter().any(|row| row.id == target)) =>
        {
            state.request(
                app,
                OverviewAction::ChangeBlocked {
                    target,
                    blocked: true,
                },
                None,
            );
        }
        _ => (),
    }
    app.privacy_overview = state;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_dialog;
    use egui::{
        Event, Modifiers,
        PointerButton::{Primary, Secondary},
    };

    fn row_click(from: f32, to: f32, secondary: bool, picker: bool, disabled: bool) -> Hit {
        let ctx = egui::Context::default();
        let app = App::isolated(&ctx);
        assert!(app.worker.is_none());
        let mut result = Hit::None;
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(392., 180.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let hit = draw(
                        ui,
                        &app,
                        Row {
                            id: 42,
                            title: "Пример",
                            details: "@user",
                            deleted: false,
                            badges: Badges::default(),
                            online: false,
                            in_picker: picker,
                            disabled,
                            active: false,
                        },
                    );
                    if hit != Hit::None {
                        result = hit;
                    }
                },
            );
            output.textures_delta.clear();
        };
        frame(vec![]);
        for (x, pressed) in [(from, true), (to, false)] {
            let pos = pos2(x, 28.);
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: if secondary { Secondary } else { Primary },
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        result
    }

    #[test]
    fn only_a_left_click_on_the_link_unblocks() {
        for (x, expected) in [
            (35., Hit::History),
            (100., Hit::History),
            (317., Hit::Unblock),
        ] {
            assert_eq!(row_click(x, x, false, false, false), expected);
            assert_eq!(row_click(x, x, true, false, false), Hit::None);
        }
        assert_ne!(row_click(45., 317., false, false, false), Hit::Unblock);
        assert_ne!(row_click(317., 317., false, false, true), Hit::Unblock);
        assert_eq!(row_click(35., 35., false, true, false), Hit::Block);
        assert_eq!(row_click(35., 35., false, true, true), Hit::None);
        assert_eq!(row_click(35., 35., true, true, false), Hit::None);
    }

    #[test]
    fn block_picker_filters_self_service_and_duplicate_peers_and_keeps_bots() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        app.account.id = 123;
        app.chats = [123, 777000, 1_271_266_957, 489000, -44, 42, 43]
            .into_iter()
            .map(test_dialog)
            .collect();
        app.archived_chats.push(test_dialog(42));
        let bot = app.chats.last_mut().unwrap();
        bot.bot = true;
        bot.username = Some("TestBot".to_owned());
        let cache = Default::default();
        let ids = |q| {
            candidates(&app, q, &cache, &[])
                .iter()
                .map(|v| v.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), [42, 43]);
        assert_eq!(ids("@tEst"), [43]);
        assert_eq!(ids("42"), [42]);
        assert!(ids("test123").is_empty());
    }

    #[test]
    fn clearing_or_dismissing_search_rejects_late_responses() {
        let mut state = Overview {
            blocked_picker: Some(Picker {
                pending: Some(56),
                cached: Some(55),
                ..Picker::new()
            }),
            ..Default::default()
        };
        assert!(state.accepts_blocked_search(56));
        state.blocked_picker.as_mut().unwrap().reload();
        assert!(!state.accepts_blocked_search(56));
        state.receive_blocked_search(56, Err("old".into()));
        assert!(state.blocked_picker.as_ref().unwrap().error.is_none());
        assert!(state.back());
        assert!(!state.accepts_blocked_search(55));
        assert!(!state.blocked_pending);
    }

    #[test]
    fn search_menu_escape_and_cancel_never_block_a_peer() {
        use crate::ui::{SettingsPage, settings_profile::scenario::Scenario};
        let mut s = Scenario::new(SettingsPage::Blocked);
        s.app.chats = (101..=130).map(test_dialog).collect();
        s.app.privacy_overview.blocked = Some(vec![]);
        s.app.privacy_overview.blocked_picker = Some(Picker::new());
        let first = s.point("101");
        assert!((s.point("Отмена").y - 1010.).abs() < 2.);
        s.click(first, Secondary);
        assert!(!s.app.privacy_overview.blocked_pending);
        s.click(egui::pos2(428., 105.), Primary);
        s.draw(vec![Event::Text("13".into())]);
        assert_eq!(s.point("130").y, first.y);
        assert!(!s.rows().iter().any(|(text, _)| text == "101"));
        s.click(egui::pos2(428., 105.), Secondary);
        s.point("Выбрать всё");
        s.key(Key::Escape);
        assert!(!s.rows().iter().any(|(text, _)| text == "Выбрать всё"));
        assert_eq!(
            s.app
                .privacy_overview
                .blocked_picker
                .as_ref()
                .unwrap()
                .query,
            "13"
        );
        s.key(Key::Escape);
        assert_eq!(s.point("101"), first);
        s.key(Key::Escape);
        assert!(s.app.privacy_overview.blocked_picker.is_none());
        assert!(!s.app.privacy_overview.blocked_pending);
        assert!(s.app.privacy_overview.blocked.as_ref().unwrap().is_empty());
    }

    #[test]
    fn empty_list_and_header_are_rendered_without_a_request() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        let mut state = Overview {
            blocked: Some(vec![]),
            ..Default::default()
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(392., 630.))),
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                pinned(ui, &mut app, &mut state);
                page(ui, &mut app, &mut state);
            },
        );
        out.textures_delta.clear();
        for label in [ADD, "Нет заблокированных пользователей"] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==label))
            );
        }
        assert!(state.blocked_empty_since.is_some());
        assert!(!state.blocked_pending);
        for (n, label) in [
            (1, "1 заблокированный пользователь"),
            (53, "53 заблокированных пользователя"),
            (112, "112 заблокированных пользователей"),
        ] {
            assert_eq!(count_label(n), label);
        }
    }
}
