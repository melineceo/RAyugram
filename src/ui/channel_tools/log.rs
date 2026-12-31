//! Navigation and independent paging for history/admin_log. The filter dialog
//! owns a draft. Neither cancelling it nor switching chats changes any rights.
use super::{Page, Request, resource};
use crate::{
    app::RAyugramApp as App,
    model::{Chat, ChatKind},
    telegram::{
        Command,
        channel_tools::{
            admins,
            log::{self, Batch, Event, Filter, Query},
        },
        settings_security::labels::tr,
    },
    ui::{
        assets, controls,
        theme::{color, semibold},
        widgets,
    },
};
use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Rect, Sense, Vec2, pos2, vec2};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

mod bubble;
mod date;
mod filter;
mod forms;
mod headers;
mod history;
mod jump;
mod moderation;
pub(in crate::ui) mod revisions;
mod selection;
#[cfg(test)]
mod tests;

const SEARCH_DELAY: Duration = Duration::from_millis(900);
const REFRESH: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Direction {
    Initial,
    Older,
    Live { after: i64, before: i64 },
}

#[derive(Default)]
struct Pages {
    rows: BTreeMap<i64, Event>,
    // Server message id -> local event id (HistoryAdminLog::_itemsByRealMsgId).
    messages: BTreeMap<i32, i64>,
    unread: HashSet<i64>,
    min: Option<i64>,
    max: Option<i64>,
    done: bool,
    // A refresh may fill more than one page. Preserve the original lower
    // boundary while draining these pages so no events are skipped.
    more_live: Option<Direction>,
    staged: Vec<Event>,
}

impl Pages {
    fn original(&self, chat: i64, event: &Event) -> Option<&Event> {
        let reply = event.part.as_ref()?.reply.as_ref()?;
        if reply.peer_id.unwrap_or(chat) != chat {
            return None;
        }
        let id = *self.messages.get(&reply.message_id)?;
        self.rows
            .get(&id)
            .filter(|row| id != event.id && row.part.is_some())
    }

    fn merge(&mut self, dir: Direction, batch: Batch) {
        let old = self.min;
        if let Some(id) = batch.min {
            self.min = Some(self.min.map_or(id, |v| v.min(id)));
        }
        if let Some(id) = batch.max {
            self.max = Some(self.max.map_or(id, |v| v.max(id)));
        }
        match dir {
            Direction::Initial | Direction::Older => {
                self.done = batch.min.is_none() || self.min == old || self.min == Some(1);
                self.insert(batch.events, false);
            }
            Direction::Live { after, before } => {
                // InnerWidget::fetchNewEventsBatch publishes a burst once,
                // so a second page cannot move the scroll anchor twice.
                self.more_live = batch
                    .min
                    .filter(|&id| batch.full && id > after && (before == 0 || id < before))
                    .map(|before| Direction::Live { after, before });
                self.staged.extend(batch.events);
                if self.more_live.is_none() {
                    self.flush_live();
                }
            }
        }
    }
    fn flush_live(&mut self) {
        let ready = std::mem::take(&mut self.staged);
        self.insert(ready, true);
    }
    fn insert(&mut self, events: Vec<Event>, live: bool) {
        for item in events {
            if let std::collections::btree_map::Entry::Vacant(slot) = self.rows.entry(item.id) {
                if live {
                    self.unread.insert(item.id);
                }
                if let Some(server) = item
                    .part
                    .as_ref()
                    .and_then(|part| part.message_id)
                    .filter(|n| *n > 0)
                {
                    self.messages.insert(server, item.id);
                }
                slot.insert(item);
            }
        }
    }
}

// An admin-log filter never edits or keeps the participants' rights.
struct AdminRow {
    editable: bool,
    id: i64,
    title: String,
    reference: Option<grammers_session::types::PeerRef>,
}

pub(super) struct Screen {
    pub(super) chat: i64,
    pub(super) linked: Option<Chat>,
    broadcast: bool,
    pages: Pages,
    revisions: Option<revisions::Source>,
    pending: Option<(u64, Direction)>,
    refresh_at: Instant,
    first: bool,
    error: Option<(String, Direction)>,
    searching: bool,
    query: String,
    search: String,
    debounce: Option<Instant>,
    focus: bool,
    roster: Vec<AdminRow>,
    moderation: moderation::State,
    headers: headers::State,
    roster_pending: Option<u64>,
    roster_error: Option<String>,
    filter: Filter,
    draft: Option<filter::Draft>,
    show_filter: bool,
    help: bool,
    view: history::View,
    previews: super::preview::View,
}

impl Screen {
    pub(super) fn new(chat: i64) -> Self {
        Self {
            chat,
            linked: None,
            broadcast: false,
            pages: Pages::default(),
            revisions: None,
            pending: None,
            refresh_at: Instant::now() + REFRESH,
            first: true,
            error: None,
            searching: false,
            query: String::new(),
            search: String::new(),
            debounce: None,
            focus: false,
            roster: vec![],
            moderation: Default::default(),
            headers: Default::default(),
            roster_pending: None,
            roster_error: None,
            filter: Filter::default(),
            draft: None,
            show_filter: false,
            help: false,
            view: history::View::default(),
            previews: Default::default(),
        }
    }
    fn reset(&mut self) {
        self.pages = Pages::default();
        self.first = true;
        self.pending = None;
        self.error = None;
        self.view = history::View::default();
        self.previews.reset();
    }
    fn apply_search(&mut self) {
        self.debounce = None;
        if self.search != self.query {
            self.search.clone_from(&self.query);
            self.reset();
        }
    }
    fn back(&mut self) -> bool {
        if self.help {
            self.help = false;
        } else if self.show_filter {
            self.show_filter = false;
            self.draft = None;
        } else if !self.searching {
            return true;
        } else if !self.query.is_empty() {
            self.query.clear();
            self.focus = true;
            self.apply_search();
        } else {
            self.searching = false;
            self.focus = false;
        }
        false
    }
    fn send(&self, app: &mut App, request: Request) -> Option<u64> {
        if self.revisions.is_some() {
            return None;
        }
        app.worker.as_ref()?;
        let token = app.next_request_id();
        app.send(Command::ChannelTools {
            chat: self.chat,
            token,
            request,
        });
        Some(token)
    }
    fn load_admins(&mut self, app: &mut App, offset: i32) {
        self.roster_error = None;
        self.roster_pending = self.send(
            app,
            Request::Admins(admins::Request::List {
                offset,
                list: admins::List::Admins,
            }),
        );
        if self.roster_pending.is_none() {
            self.roster_error = Some("Подключение к Telegram недоступно".into());
        }
    }
    fn request(&mut self, app: &mut App, dir: Direction) {
        if let Some(source) = self.revisions.as_mut() {
            self.error = None;
            source.request(app, self.chat);
            return;
        }
        if self.pending.is_some() {
            return;
        }
        let (before, after) = match dir {
            Direction::Initial => (0, 0),
            Direction::Older => (self.pages.min.unwrap_or(0), 0),
            Direction::Live { after, before } => (before, after),
        };
        self.error = None;
        let req = Query {
            before,
            after,
            broadcast: self.broadcast,
            search: self.search.clone(),
            filter: self.filter.clone(),
        };
        if let Some(token) = self.send(app, Request::Log(req)) {
            self.pending = Some((token, dir));
        } else {
            self.error = Some(("Подключение к Telegram недоступно".into(), dir));
        }
    }
    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.chat == chat
            && (self.pending.is_some_and(|v| v.0 == token)
                || self.roster_pending == Some(token)
                || self.moderation.expects(token)
                || self.headers.expects(token)
                || self.previews.expects(token))
    }
    pub(super) fn receive(&mut self, app: &mut App, token: u64, result: Result<Page, String>) {
        if self.headers.expects(token) {
            if self.headers.receive(token, result) {
                self.view.invalidate();
            }
            return;
        }
        if self.moderation.expects(token) {
            self.moderated(app, token, result);
            return;
        }
        if self.previews.expects(token) {
            self.previews.receive(app, token, result);
            return;
        }
        if self.roster_pending == Some(token) {
            self.roster_pending = None;
            match result {
                Ok(Page::Admins(admins::Page::Participants { rows, next, access })) => {
                    if access.is_some() {
                        self.moderation.access = access;
                    }
                    for user in rows {
                        if !self.roster.iter().any(|p| p.id == user.id) {
                            if !self.broadcast {
                                self.headers.observe(&user);
                            }
                            self.roster.push(AdminRow {
                                editable: user.can_edit
                                    && !user.is_self
                                    && matches!(user.role, admins::Role::Admin(_)),
                                id: user.id,
                                title: user.title,
                                reference: user.reference,
                            });
                        }
                    }
                    self.view.invalidate();
                    if let Some(offset) = next {
                        self.load_admins(app, offset);
                    } else if self.roster.is_empty() && app.account.id > 0 {
                        // InnerWidget::requestAdmins uses the session user for an empty page.
                        self.roster.push(AdminRow {
                            editable: false,
                            id: app.account.id,
                            title: app.account.name.clone(),
                            reference: None,
                        });
                    }
                }
                Err(e) => self.roster_error = Some(e),
                _ => {}
            }
            return;
        }
        let Some((_, dir)) = self.pending.take_if(|p| p.0 == token) else {
            return;
        };
        if dir != Direction::Older {
            self.refresh_at = Instant::now() + REFRESH;
        }
        match result {
            Ok(Page::Log(batch)) => {
                super::sync_members(app, self.chat, batch.members);
                let before = self.pages.rows.len();
                self.headers.index(&batch);
                self.pages.merge(dir, batch);
                if matches!(dir, Direction::Live { .. }) && self.pages.more_live.is_some() {
                    self.refresh_at = Instant::now();
                }
                if before != self.pages.rows.len() {
                    self.view.invalidate();
                }
            }
            Err(error)
                if matches!(dir, Direction::Live { .. })
                    && !error.contains("CHAT_ADMIN_REQUIRED")
                    && !error.contains("CHANNEL_PRIVATE") =>
            {
                // Flush successful pages like flushNewEvents, retain the
                // missing interval and wait for the next timer tick. A
                // failed continuation must not retry on every UI frame.
                if !self.pages.staged.is_empty() {
                    self.pages.flush_live();
                    self.view.invalidate();
                }
            }
            Err(error) => {
                if error.contains("CHAT_ADMIN_REQUIRED") || error.contains("CHANNEL_PRIVATE") {
                    self.pages = Pages::default();
                    self.view = history::View::default();
                    self.roster.clear();
                    self.moderation = Default::default();
                    self.headers = Default::default();
                    self.previews.reset();
                    self.roster_pending = None;
                    self.show_filter = false;
                    self.draft = None;
                }
                self.error = Some((error, dir));
            }
            _ => {}
        }
    }
    fn tick(&mut self, app: &mut App, now: Instant) {
        if let Some(time) = self.debounce {
            if now >= time {
                self.apply_search();
            } else {
                app.context.request_repaint_after(time - now);
            }
        }
        if std::mem::take(&mut self.moderation.reload) {
            self.load_admins(app, 0);
        }
        if self.first {
            self.first = false;
            if self.roster.is_empty() && self.roster_pending.is_none() {
                self.load_admins(app, 0);
            }
            self.request(app, Direction::Initial);
        }
        if self.pending.is_some() || self.error.is_some() {
            return;
        }
        if let Some(next) = self.pages.more_live.or_else(|| {
            self.pages
                .max
                .map(|after| Direction::Live { after, before: 0 })
        }) {
            if now >= self.refresh_at {
                self.request(app, next);
            } else {
                app.context.request_repaint_after(self.refresh_at - now);
            }
        }
    }
    fn header(&mut self, ui: &mut egui::Ui, app: &App, chat: &Chat) -> bool {
        let r = ui.available_rect_before_wrap();
        let id = ui.scope_id().with("recent-header");
        let y = r.center().y;
        let arrow = assets::load_adaptive_mask(ui.ctx(), "log-back", resource!("title_back"));
        assets::paint_icon(
            ui.painter(),
            &arrow,
            Rect::from_center_size(pos2(r.left() + 25., y), Vec2::splat(16.)),
            color("lightButtonFg"),
        );
        let split = if self.revisions.is_some() {
            r.right()
        } else if self.searching {
            r.left() + 39.
        } else {
            r.right() - 44.
        };
        let back = ui
            .interact(
                Rect::from_min_max(r.min, pos2(split, r.bottom())),
                id.with("back"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if back.clicked() {
            return true;
        }
        if !self.searching {
            let pic = Rect::from_center_size(pos2(r.left() + 75., y), Vec2::splat(42.));
            widgets::chat_avatar(ui, app, pic, chat);
            let name = if self.filter == Filter::default() {
                app.display_text(app.chat_display_title(chat))
            } else {
                tr("lng_admin_log_title_selected", "Выбранные действия")
            };
            let paint = ui.painter().with_clip_rect(back.rect);
            if self.revisions.is_some() {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    name.to_owned(),
                    semibold(13.),
                    color("dialogsNameFg"),
                );
                job.wrap.max_width = (r.width() - 104.).max(1.);
                job.wrap.max_rows = 1;
                let label = paint.layout_job(job);
                let origin = pos2(r.left() + 104., y - 1. - label.size().y / 2.);
                paint.galley(origin, label, color("dialogsNameFg"));
                return false;
            }
            paint.text(
                r.min + vec2(104., 17.),
                Align2::LEFT_CENTER,
                name,
                semibold(13.),
                color("windowFg"),
            );
            paint.text(
                r.min + vec2(104., 37.),
                Align2::LEFT_CENTER,
                tr("lng_admin_log_title_all", "Все действия"),
                FontId::proportional(13.),
                color("windowSubTextFg"),
            );
            if super::toolbar_button(
                ui,
                Rect::from_center_size(pos2(r.right() - 23., y), vec2(40., 54.)),
                "Поиск",
                "recent-search-icon",
                resource!("top_bar_search"),
            )
            .clicked()
            {
                self.searching = true;
                self.focus = true;
                ui.ctx().request_repaint();
            }
        } else {
            let search = assets::load_adaptive_mask(
                ui.ctx(),
                "recent-search-icon",
                resource!("top_bar_search"),
            );
            assets::paint_icon(
                ui.painter(),
                &search,
                Rect::from_center_size(pos2(split + 20., y), Vec2::splat(32.)),
                color("menuIconFg"),
            );
            let clear = Rect::from_center_size(pos2(r.right() - 23., y), vec2(40., 54.));
            let cancel = ui
                .interact(clear, id.with("cancel"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            crate::ui::multi_select::cross(
                ui,
                clear.center(),
                1.,
                color(if cancel.hovered() {
                    "menuIconFgOver"
                } else {
                    "menuIconFg"
                }),
            );
            if cancel.clicked() {
                return self.back();
            }
            let field = ui.place(
                Rect::from_min_max(pos2(r.left() + 81., y - 20.), pos2(clear.left(), y + 20.)),
                egui::TextEdit::singleline(&mut self.query)
                    .id(id.with("field"))
                    .align(Align2::LEFT_CENTER)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(13.))
                    .margin(egui::Margin::ZERO)
                    .hint_text(tr("lng_dlg_filter", "Поиск"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            let edited =
                crate::ui::appearance::input_menu::show(&field, &mut self.query, usize::MAX);
            if field.changed() || edited {
                if self.query.is_empty() {
                    self.apply_search();
                } else {
                    self.debounce = Some(Instant::now() + SEARCH_DELAY);
                }
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.apply_search();
                field.request_focus();
            }
        }
        false
    }
    fn bottom(&mut self, ui: &mut egui::Ui) {
        let r = ui.available_rect_before_wrap();
        let id = ui.scope_id();
        let help = Rect::from_center_size(r.right_center() - vec2(24., 0.), vec2(48., 46.));
        let hit = ui
            .interact(
                Rect::from_min_max(r.min, help.left_bottom()),
                id.with("filter"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.hovered() || hit.is_pointer_button_down_on() {
            ui.painter().rect_filled(r, 0., color("windowBgOver"));
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            "Настройки",
            semibold(14.),
            color("windowActiveTextFg"),
        );
        let about = ui
            .interact(help, id.with("help"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if about.hovered() {
            ui.painter()
                .circle_filled(help.center(), 20., color("windowBgOver"));
        }
        let icon = assets::load_adaptive_mask(ui.ctx(), "recent-info", resource!("menu/faq"));
        assets::paint_icon(
            ui.painter(),
            &icon,
            Rect::from_center_size(help.center(), Vec2::splat(24.)),
            color("windowActiveTextFg"),
        );
        if hit.clicked() {
            self.show_filter = true;
            self.draft = None;
        }
        if about.clicked() {
            self.help = true;
        }
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, app: &mut App, chat: &Chat) -> bool {
        if chat.id != self.chat {
            return false;
        }
        if let Some(source) = &self.revisions
            && !source.matches(app, self.chat)
        {
            return false;
        }
        self.broadcast = matches!(chat.kind, ChatKind::Channel);
        let blocked = self.show_filter
            || self.headers.info.is_some()
            || self.confirming_sender()
            || app.channel_tools.admins.is_some()
            || crate::ui::media_view::is_modal(app)
            || app.emoji_panel.manager.active()
            || self.help
            || app.peer_info.chat.is_some()
            || app.show_settings
            || app.show_menu
            || ui.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ui.ctx());
        if !blocked
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            && self.back()
        {
            return false;
        }
        let frame = egui::Frame::new().fill(color("windowBg"));
        let close = egui::Panel::top(("admin-log-header", chat.id))
            .exact_size(54.)
            .frame(frame)
            .show(ui, |ui| self.header(ui, app, chat))
            .inner;
        if close {
            return false;
        }
        if self.revisions.is_some() {
            self.poll_revisions(app, chat);
        } else {
            egui::Panel::bottom(("admin-log-options", chat.id))
                .exact_size(46.)
                .frame(frame)
                .show(ui, |ui| self.bottom(ui));
            self.tick(app, Instant::now());
            self.prepare_headers(app, chat);
        }
        self.view.selection.start_frame(ui, app, blocked);
        self.history(ui, app, chat);
        if self.headers.jumped {
            return false;
        }
        if let Some(topic) = self.headers.open.take() {
            if let Some(data) = self.linked.take() {
                app.remember_discovered_chat(data);
            }
            app.select_forum_topic(chat.id, topic);
            return false;
        }
        true
    }
    pub(super) fn matches(&self, id: i64) -> bool {
        self.chat == id
    }
}

// A journal entry is addressed by its 64-bit event id. A post id alone
// could refer to a different revision or a live item in the underlying chat.
pub(in crate::ui) fn giveaway(
    app: &App,
    key: (i64, i32),
    event: i64,
) -> Option<&crate::telegram::giveaway::Giveaway> {
    let screen = app
        .channel_tools
        .log
        .as_ref()
        .filter(|s| s.matches(key.0))?;
    let part = screen.pages.rows.get(&event)?.part.as_ref()?;
    part.giveaway
        .as_deref()
        .filter(|_| part.message_id == Some(key.1))
}

pub(in crate::ui) fn participants_loaded(app: &mut App, chat: i64) {
    if let Some(screen) = app.channel_tools.log.as_mut().filter(|s| s.matches(chat)) {
        screen.view.invalidate();
    }
}

pub(in crate::ui) fn focus_search(app: &mut App) -> bool {
    if let Some(screen) = &mut app.channel_tools.log {
        if screen.revisions.is_some() {
            return true;
        }
        if screen.show_filter
            || screen.help
            || screen.confirming_sender()
            || screen.headers.info.is_some()
        {
            return false;
        }
        screen.searching = true;
        screen.focus = true;
        true
    } else {
        false
    }
}
