//! Info::RequestsList uses a single queue for direct and link requests.
use super::{Action, State};
use crate::{
    app::RAyugramApp as App,
    model::Chat,
    telegram::{
        Command,
        channel_settings::{Page as SettingsPage, Request as Settings},
        channel_tools::{Page as ToolPage, Request as Tool},
        clock::local_time,
        group_admin::{
            Page as GroupPage, Request as Group,
            invite_links::{Page, Request, Use},
        },
        peer_info::title as name,
        settings_security::labels::tr,
    },
    ui::{
        assets, ayu_settings, channel_tools,
        peer_list_badges::Badges,
        scroll,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::{Datelike, Local};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, vec2};
use grammers_client::peer::Peer;
use std::time::{Duration, Instant};

pub(in crate::ui) fn title(channel: bool) -> &'static str {
    if channel {
        tr("lng_manage_peer_requests_channel", "Заявки на подписку")
    } else {
        tr("lng_manage_peer_requests", "Заявки на вступление")
    }
}

pub(in crate::ui) fn status(stamp: i32) -> String {
    let Some(date) = local_time(i64::from(stamp)) else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let text = if date.date_naive() == today {
        tr("lng_group_requests_status_today", "заявка сегодня в {time}")
    } else if date.date_naive().succ_opt() == Some(today) {
        tr(
            "lng_group_requests_status_yesterday",
            "заявка вчера в {time}",
        )
    } else {
        tr(
            "lng_group_requests_status_date_time",
            "заявка {date} в {time}",
        )
    };
    text.replace("{date}", &crate::model::full_day(date, date.year()))
        .replace("{time}", &date.format("%-H:%M").to_string())
}

#[derive(Default)]
struct Rows {
    items: Vec<Use>,
    // Keep the server cursor even if the last applicant is approved.
    cursor: Option<Use>,
    more: bool,
    loaded: bool,
}
impl Rows {
    fn merge(&mut self, rows: &[Use], append: bool, more: bool) {
        if !append {
            self.items.clear();
        }
        self.loaded = true;
        let next = rows.last().cloned();
        self.more = more
            && next.as_ref().is_some_and(|last| {
                !append
                    || self
                        .cursor
                        .as_ref()
                        .is_none_or(|old| last.peer.id() != old.peer.id() || last.date != old.date)
            });
        self.cursor = next;
        let mut ids: std::collections::HashSet<_> =
            self.items.iter().map(|r| r.peer.id()).collect();
        self.items
            .extend(rows.iter().filter(|r| ids.insert(r.peer.id())).cloned());
    }
    fn remove(&mut self, user: &Peer) {
        self.items.retain(|r| r.peer.id() != user.id());
    }
}

pub(super) struct Screen {
    chat: i64,
    channel: bool,
    parent: bool,
    all: Rows,
    results: Rows,
    searching: bool,
    focus: bool,
    input: String,
    query: String,
    due: Option<Instant>,
    generation: u64,
    refresh: bool,
    pending: Option<(u64, Request)>,
    failure: Option<(String, Request)>,
}

impl Screen {
    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.chat == chat && self.pending.as_ref().is_some_and(|(t, _)| *t == token)
    }

    fn new(chat: i64, channel: bool, parent: bool) -> Self {
        Self {
            chat,
            channel,
            parent,
            all: Rows::default(),
            results: Rows::default(),
            searching: false,
            focus: false,
            input: String::new(),
            query: String::new(),
            due: None,
            generation: 0,
            refresh: true,
            pending: None,
            failure: None,
        }
    }

    fn rows(&self) -> &Rows {
        if self.query.is_empty() {
            &self.all
        } else {
            &self.results
        }
    }
    fn reviewing(&self) -> bool {
        matches!(self.pending, Some((_, Request::Review { .. })))
    }

    fn send(&mut self, app: &mut App, request: Request) {
        if self.pending.is_some() {
            // A user decision takes priority over prefetch, never over a write.
            if self.reviewing() || !matches!(request, Request::Review { .. }) {
                return;
            }
            self.pending = None;
        }
        if app.worker.is_none() {
            // Retry only the read. A stale decision cannot be sent later.
            let read = Request::Pending {
                query: self.query.clone(),
                offset: None,
            };
            self.failure = Some(("Нет соединения с Telegram".into(), read));
            return;
        }
        self.failure = None;
        let token = app.next_request_id();
        self.pending = Some((token, request.clone()));
        app.send(Command::ChannelTools {
            chat: self.chat,
            token,
            request: Tool::Settings(Settings::Group(Group::InviteLinks(request)), None),
        });
    }

    fn start_query(&mut self) {
        let query = self.input.trim();
        if query == self.query {
            return;
        }
        self.query = query.to_owned();
        self.generation = self.generation.wrapping_add(1);
        self.results = Rows::default();
        if !self.reviewing() {
            self.pending = None;
        }
        if matches!(self.failure, Some((_, Request::Pending { .. }))) {
            self.failure = None;
        }
        self.due = (!query.is_empty()).then(|| Instant::now() + Duration::from_millis(150));
    }

    fn escape(&mut self) -> bool {
        if !self.searching {
            return false;
        }
        if self.input.is_empty() {
            self.searching = false;
            self.focus = false;
        } else {
            self.input.clear();
            self.focus = true;
            self.start_query();
        }
        true
    }

    fn poll(&mut self, app: &mut App, near_end: bool) {
        if self.pending.is_some() || self.failure.is_some() {
            return;
        }
        if let Some(due) = self.due {
            let wait = due.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                app.context.request_repaint_after(wait);
                return;
            }
            self.due = None;
        }
        let rows = self.rows();
        let append = rows.loaded && !self.refresh;
        if append && (!near_end || !rows.more) {
            return;
        }
        let offset = if append { rows.cursor.clone() } else { None };
        self.refresh = false;
        self.send(
            app,
            Request::Pending {
                query: self.query.clone(),
                offset,
            },
        );
    }

    fn updated(&mut self) {
        if !self.reviewing() {
            self.pending = None;
        }
        self.refresh = true;
        if !self.query.is_empty() {
            self.all = Rows::default();
        }
        if matches!(self.failure, Some((_, Request::Pending { .. }))) {
            self.failure = None;
        }
    }
}

pub(in crate::ui) fn open(app: &mut App, chat: i64, channel: bool) {
    let parent = app.peer_info.chat == Some(chat);
    if !parent {
        super::load(app, chat, None);
        app.peer_info.standalone = true;
    }
    let mut s = Screen::new(chat, channel, parent);
    s.poll(app, false);
    app.peer_info.join_requests = Some(Box::new(s));
}

fn screen(mut state: &mut State, chat: i64) -> Option<&mut Screen> {
    loop {
        if let Some(s) = state.join_requests.as_deref_mut()
            && s.chat == chat
        {
            return Some(s);
        }
        state = state.parent_profile.as_deref_mut()?;
    }
}

pub(in crate::ui) fn changed(state: &mut State, chat: i64) {
    if let Some(s) = screen(state, chat) {
        s.updated();
    }
}

pub(in crate::ui) fn receive(
    app: &mut App,
    chat: i64,
    token: u64,
    result: &Result<ToolPage, String>,
) -> bool {
    let Some(s) = screen(&mut app.peer_info, chat) else {
        return false;
    };
    let Some((_, request)) = s.pending.take_if(|(t, _)| *t == token) else {
        return false;
    };
    let page = match result {
        Ok(ToolPage::Settings(SettingsPage::Group(GroupPage::InviteLinks(p)))) => Some(p),
        _ => None,
    };
    match (&request, page) {
        (
            Request::Pending { query, offset },
            Some(Page::Pending {
                query: actual,
                rows,
                append,
                more,
            }),
        ) if query == actual && *query == s.query && *append == offset.is_some() => {
            let list = if query.is_empty() {
                &mut s.all
            } else {
                &mut s.results
            };
            list.merge(rows, *append, *more);
        }
        (Request::Review { user, approve }, Some(Page::Reviewed(replied, approved)))
            if user.id() == replied.id() && approve == approved =>
        {
            s.all.remove(user);
            s.results.remove(user);
            let channel = s.channel;
            if *approved {
                let text = if channel {
                    tr(
                        "lng_group_requests_was_added_channel",
                        "{user} добавлен в канал.",
                    )
                } else {
                    tr("lng_group_requests_was_added", "{user} добавлен в группу.")
                };
                app.peer_info.contact_notice = Some((
                    Instant::now(),
                    text.replace("{user}", app.display_text(&name(user))),
                ));
            }
            channel_tools::invalidate_details(app, chat);
        }
        (Request::Review { .. }, _) => {
            // A timed-out write may already have succeeded. Re-read Telegram
            // before allowing a second decision on the same request.
            s.updated();
            app.peer_info.contact_notice = Some((
                Instant::now(),
                result
                    .as_ref()
                    .err()
                    .cloned()
                    .unwrap_or_else(|| "Не удалось обработать заявку".into()),
            ));
        }
        _ => {
            s.failure = Some((
                result
                    .as_ref()
                    .err()
                    .cloned()
                    .unwrap_or_else(|| "Не удалось получить заявки".into()),
                request,
            ));
        }
    }
    app.context.request_repaint();
    true
}
enum Click {
    Open(Peer),
    Review(Peer, bool),
    Retry,
}

fn button(ui: &mut egui::Ui, area: Rect, accept: bool, channel: bool, busy: bool) -> (bool, f32) {
    let title = if !accept {
        tr("lng_group_requests_dismiss", "Отклонить")
    } else if channel {
        tr("lng_group_requests_add_channel", "Добавить в канал")
    } else {
        tr("lng_group_requests_add", "Добавить в группу")
    };
    let font = semibold(13.);
    let natural = ui
        .painter()
        .layout_no_wrap(title.into(), font.clone(), color("windowFg"))
        .size()
        .x
        + 32.;
    let width = natural.min(area.width().max(1.));
    let rect = Rect::from_min_size(area.min, vec2(width, 28.));
    let hit = ui.interact(
        rect,
        ui.scope_id().with(("decision", accept)),
        if busy { Sense::hover() } else { Sense::click() },
    );
    let over = hit.hovered() && !busy;
    let (bg, fg) = match (accept, over) {
        (true, false) => ("activeButtonBg", "activeButtonFg"),
        (true, true) => ("activeButtonBgOver", "activeButtonFgOver"),
        (false, false) => ("lightButtonBg", "lightButtonFg"),
        (false, true) => ("lightButtonBgOver", "lightButtonFgOver"),
    };
    let mut painter = ui.painter_at(rect);
    if busy {
        painter.multiply_opacity(0.6);
    }
    painter.rect_filled(rect, 14., color(bg));
    let label = crate::ui::appearance::elided_text(
        ui,
        title,
        font.clone(),
        color(fg),
        (width - 12.).max(1.),
    )
    .0;
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, color(fg));
    if !busy && over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (hit.clicked() && !busy, width)
}

fn row(ui: &mut egui::Ui, app: &App, person: &Use, channel: bool, busy: bool) -> Option<Click> {
    let (rect, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 89.), Sense::click());
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let id = person.peer.id().bot_api_dialog_id()?;
    let painter = ui.painter_at(rect);
    if hit.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0., color("contactsBgOver"));
    }
    let title = name(&person.peer);
    if !app.ayu.streamer_mode {
        widgets::avatar(
            ui,
            Rect::from_min_size(rect.min + vec2(16., 7.), Vec2::splat(42.)),
            app.avatar_for(id),
            &title,
            id,
        );
        app.request_avatar(id);
    }
    Badges::for_peer(
        app,
        id,
        None,
        Some(crate::telegram::peer_flags(&person.peer)),
    )
    .paint(
        ui,
        app,
        app.display_text(&title),
        Rect::from_min_max(rect.min + vec2(74., 8.), rect.right_top() + vec2(-16., 27.)),
        color("windowFg"),
        hit.hovered(),
    );
    let timestamp = status(person.date);
    let font = FontId::proportional(13.);
    let fg = color(if hit.hovered() {
        "contactsStatusFgOver"
    } else {
        "contactsStatusFg"
    });
    let line = crate::ui::appearance::elided_text(
        ui,
        &timestamp,
        font.clone(),
        fg,
        (rect.width() - 90.).max(1.),
    )
    .0;
    painter.text(rect.min + vec2(74., 30.), Align2::LEFT_TOP, line, font, fg);
    let mut area = Rect::from_min_max(rect.min + vec2(71., 56.), rect.max - vec2(8., 5.));
    let mut first = area;
    first.max.x -= (area.width() * 0.38).min(105.);
    let (add, w) = button(ui, first, true, channel, busy);
    area.min.x += w + 9.;
    let (dismiss, _) = button(ui, area, false, channel, busy);
    if add || dismiss {
        Some(Click::Review(person.peer.clone(), add))
    } else if hit
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        Some(Click::Open(person.peer.clone()))
    } else {
        None
    }
}

impl Screen {
    fn header(&mut self, ui: &mut egui::Ui, app: &App, nav: &mut Vec<Action>) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.searching = true;
            self.focus = true;
        }
        if !self.searching {
            let r = super::navigation_bar(ui, title(self.channel), &app.peer_info, nav);
            let center = r.right_center() - vec2(if app.peer_info.side { 28. } else { 73. }, 0.);
            let hit = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(40.)),
                    ui.scope_id().with("join-search"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let over = hit.hovered();
            if over {
                ui.painter()
                    .circle_filled(center, 18., color("windowBgOver"));
            }
            assets::paint_icon(
                ui.painter(),
                &app.assets.search,
                Rect::from_center_size(center, Vec2::splat(20.)),
                color(if over {
                    "boxTitleCloseFgOver"
                } else {
                    "boxTitleCloseFg"
                }),
            );
            if hit.clicked() {
                self.searching = true;
                self.focus = true;
            }
        } else {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
            let back = super::back_clicked(ui, r, false);
            let mut clear = Vec::new();
            super::close_button(ui, r, false, &mut clear);
            let field = Rect::from_min_max(r.min + vec2(56., 9.), r.max - vec2(51., 9.));
            let edit = ui.put(
                field,
                egui::TextEdit::singleline(&mut self.input)
                    .id_salt("request-search")
                    .frame(egui::Frame::NONE)
                    .hint_text(tr("lng_search", "Поиск"))
                    .font(FontId::proportional(14.))
                    .align(Align2::LEFT_CENTER),
            );
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if back {
                self.input.clear();
                self.searching = false;
            } else if !clear.is_empty() {
                self.escape();
            }
            self.start_query();
            ui.painter()
                .hline(r.x_range(), r.bottom(), (1., color("shadowFg")));
        }
        ui.add_space(1.);
    }
    fn list(&self, ui: &mut egui::Ui, app: &App) -> Option<Click> {
        let mut action = None;
        ui.add_space(8.);
        let rows = self.rows();
        let busy = self.reviewing()
            || self.refresh
            || self.failure.is_some()
            || matches!(
                self.pending,
                Some((_, Request::Pending { offset: None, .. }))
            );
        for user in &rows.items {
            let clicked = ui
                .push_id(user.peer.id(), |ui| row(ui, app, user, self.channel, busy))
                .inner;
            if clicked.is_some() {
                action = clicked;
            }
        }
        if let Some((reason, _)) = &self.failure {
            ui.vertical_centered(|ui| {
                ui.add_space(14.);
                ui.label(reason);
                if ui.link("Повторить").clicked() {
                    action = Some(Click::Retry);
                }
                ui.add_space(14.);
            });
        } else if rows.items.is_empty() {
            let text = if !rows.loaded {
                tr("lng_contacts_loading", "Загрузка…")
            } else if !self.query.is_empty() {
                tr("lng_blocked_list_not_found", "Пользователи не найдены.")
            } else if self.channel {
                tr("lng_group_requests_none_channel", "Нет заявок на подписку.")
            } else {
                tr("lng_group_requests_none", "Нет заявок на вступление.")
            };
            let r = ui
                .allocate_exact_size(vec2(ui.available_width(), 166.), Sense::hover())
                .0;
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(14.),
                color("windowSubTextFg"),
            );
        }
        ui.add_space(14.);
        action
    }
}

pub(super) fn show(root: &mut egui::Ui, app: &mut App, chat: &Chat, background: bool, side: bool) {
    let Some(mut s) = app.peer_info.join_requests.take() else {
        return;
    };
    if s.chat != chat.id {
        return;
    }
    let body = crate::ui::window::body_rect(root);
    let (width, margin) = ayu_settings::layer_size(body, 392.);
    let top = if margin > 0. { margin + 1. } else { 0. };
    let height = (body.height() - top).max(120.);
    let id = egui::Id::unique(("pending-join", app.account.id, chat.id, side));
    let mut nav = vec![];
    let mut event = None;
    let mut more = false;
    let mut draw = |ui: &mut egui::Ui, w: f32, h: f32| {
        ui.set_width(w);
        ui.set_max_height(h);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if background {
            ui.disable();
        }
        s.header(ui, app, &mut nav);
        let scroll_id = id.with(if s.query.is_empty() { 0 } else { s.generation });
        let out = scroll::vertical(ui, scroll_id, false)
            .min_scrolled_height(52.)
            .max_height(h - 57.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(w);
                event = s.list(ui, app);
            });
        more = out.state.clamped_offset().y + out.inner_rect.height() + 178. >= out.content_size.y;
        scroll::overlay(ui, &out, scroll::Kind::Dialogs);
    };
    if side {
        let size = root.available_size();
        draw(root, size.x, size.y);
    } else {
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .constrain_to(body)
                    .default_size(vec2(width, height))
                    .anchor(Align2::CENTER_TOP, vec2(0., top)),
            )
            .frame(egui::Frame::new().fill(color("windowBg")).corner_radius(6.))
            .backdrop_color(color("layerBg"))
            .show(root.ctx(), |ui| draw(ui, width, height));
        if !background && modal.should_close() {
            if modal.backdrop_response.clicked() {
                nav.push(Action::Close);
            } else if !s.escape() {
                nav.push(Action::Back);
            }
        }
    }
    if !background {
        if let Some(action) = nav.pop() {
            if matches!(action, Action::Close) || !s.parent {
                super::apply(app, chat, action);
            }
            return;
        }
        match event {
            Some(Click::Open(peer)) => {
                app.peer_info.join_requests = Some(s);
                let parent = std::mem::take(&mut app.peer_info);
                super::open_link(app, crate::telegram::discovery_chat(&peer, name(&peer)));
                app.peer_info.parent_profile = Some(Box::new(parent));
                return;
            }
            Some(Click::Review(user, approve)) => s.send(app, Request::Review { user, approve }),
            Some(Click::Retry) => {
                if let Some((_, request)) = s.failure.take() {
                    s.send(app, request);
                }
            }
            None => s.poll(app, more),
        }
        super::show_id_toast(root, &mut app.peer_info);
    }
    app.peer_info.join_requests = Some(s);
}

#[cfg(test)]
mod tests;
