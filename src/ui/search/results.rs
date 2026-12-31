//! The dialogs list and the peer/folder search panel share the same filtered
//! rows. Headers participate in scrolling but never in keyboard selection.
use super::{
    chat_type_label, find_chat, matching_chats, peer_chat, search_peer_title, section_header,
};
use crate::{
    app::RAyugramApp as App,
    model::Chat,
    telegram::search::{ChatType, Request, Scope},
    ui::{
        assets,
        channel_tools::resource,
        chats::{self, MainAction, dialog_list, entry_menu, peer_search},
        history_menu, scroll,
        theme::color,
        window,
    },
};
use eframe::egui::{self, Id, Key, Modifiers, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui::chats) struct Filter {
    pub(in crate::ui::chats) chats: ChatType,
    pub(in crate::ui::chats) archive: bool,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            chats: ChatType::All,
            archive: true,
        }
    }
}
impl Filter {
    pub(in crate::ui::chats) fn current(app: &App) -> Self {
        match &app.global_search.request {
            Some(q) if q.scope == Scope::Chats && q.chat.is_none() && !q.query.is_empty() => Self {
                chats: q.chat_type,
                archive: q.include_archived,
            },
            _ => Self::default(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Keys {
    steps: isize,
    pages: isize,
    submit: bool,
    separate: bool,
}
fn keys_id(ctx: &egui::Context) -> Id {
    Id::unique(("dialog-keys", ctx.viewport_id()))
}

// Consume before TextEdit takes Up/Down and surrenders focus on Enter.
// A popup, the composer or a modal always owns its own input.
pub(in crate::ui::chats) fn capture(ui: &Ui, field: Id) {
    if !ui.is_enabled()
        || egui::Popup::is_any_open(ui.ctx())
        || !ui.memory(|m| m.has_focus(field) && m.top_modal_layer().is_none())
    {
        return;
    }
    let keys = ui.input_mut(|i| {
        let none = Modifiers::NONE;
        let separate = i.consume_key(Modifiers::CTRL, Key::Enter);
        let submit = separate || i.consume_key(none, Key::Enter);
        let steps = i.count_and_consume_key(none, Key::ArrowDown) as isize
            - i.count_and_consume_key(none, Key::ArrowUp) as isize;
        let pages = i.count_and_consume_key(none, Key::PageDown) as isize
            - i.count_and_consume_key(none, Key::PageUp) as isize;
        Keys {
            steps,
            pages,
            submit,
            separate,
        }
    });
    if keys != Keys::default() {
        let frame = ui.ctx().cumulative_frame_nr();
        let id = keys_id(ui.ctx());
        ui.data_mut(|d| d.insert_temp(id, (frame, keys)));
    }
}

#[derive(Default, Clone)]
struct Selection {
    request: Option<Request>,
    last: u64,
    count: usize,
    row: Option<usize>,
    keyboard: bool,
}
impl Selection {
    fn advance(&mut self, delta: isize) {
        if self.count == 0 || delta == 0 {
            return;
        }
        self.row = Some(self.row.map_or(0, |row| {
            row.saturating_add_signed(delta).min(self.count - 1)
        }));
        self.keyboard = true;
    }
}

struct Navigation {
    id: Id,
    state: Selection,
    keys: Keys,
    index: usize,
    hovered: Option<usize>,
    reveal: bool,
}
impl Navigation {
    fn start(ui: &Ui, app: &App, salt: Id) -> Self {
        let id = salt.with("selection");
        let frame = ui.ctx().cumulative_frame_nr();
        let req = app.global_search.request.as_ref();
        let mut state = ui.data(|d| d.get_temp::<Selection>(id)).unwrap_or_default();
        let key_id = keys_id(ui.ctx());
        let mut keys = ui
            .data_mut(|d| d.remove_temp::<(u64, Keys)>(key_id))
            .filter(|(at, _)| *at == frame)
            .map(|(_, k)| k)
            .unwrap_or_default();
        if state.request.as_ref() != req || frame.saturating_sub(state.last) > 1 {
            scroll::reset(ui, salt);
            state = Selection {
                request: req.cloned(),
                ..Default::default()
            };
            keys = Keys::default();
        }
        if ui.input(|i| {
            i.pointer.delta() != Vec2::ZERO
                || i.pointer.any_pressed()
                || i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))
        }) {
            state.keyboard = false;
        }
        let delta =
            keys.steps + keys.pages * (ui.available_height() / super::MESSAGE_ROW_HEIGHT) as isize;
        state.advance(delta);
        state.last = frame;
        Self {
            id,
            state,
            keys,
            index: 0,
            hovered: None,
            reveal: delta != 0,
        }
    }
    fn highlight(&self) -> Option<bool> {
        self.state
            .keyboard
            .then_some(self.state.row == Some(self.index))
    }
    fn register(&mut self, ui: &Ui, r: &Response, header: bool) -> bool {
        let index = self.index;
        self.index += 1;
        if r.hovered() {
            self.hovered = Some(index);
        }
        if self.reveal && self.state.row == Some(index) {
            let mut rect = r.rect;
            if header {
                rect.min.y -= 28.;
            }
            ui.scroll_to_rect(rect, None);
        }
        self.keys.submit && index == self.state.row.unwrap_or(0)
    }
    fn save(mut self, ui: &Ui) {
        if !self.state.keyboard {
            self.state.row = self.hovered;
        }
        self.state.count = self.index;
        if self.state.row.is_some_and(|i| i >= self.index) {
            self.state.row = None;
            self.state.keyboard = false;
        }
        ui.data_mut(|d| d.insert_temp(self.id, self.state));
    }
}

fn header(ui: &mut Ui, count: i32, filter: Option<&mut Filter>) {
    let label = crate::telegram::settings_security::labels::counted(
        "lng_search_found_results",
        count.max(0) as usize,
        [
            "Найдено {count} сообщение",
            "Найдено {count} сообщения",
            "Найдено {count} сообщений",
        ],
    );
    let Some(filter) = filter else {
        section_header(ui, &label, None);
        return;
    };
    let name = if filter.chats == ChatType::All && !filter.archive {
        "Без архива"
    } else {
        chat_type_label(filter.chats)
    };
    let (_, r) = section_header(ui, &label, Some(name));
    let id = r.id.with("chat-types");
    if !r.clicked() && !egui::Popup::is_id_open(ui.ctx(), id) {
        return;
    }
    let pos = if r.clicked() {
        let p = r.interact_pointer_pos().unwrap_or(r.rect.center());
        ui.data_mut(|d| d.insert_temp(id.with("position"), p));
        p
    } else {
        ui.data(|d| d.get_temp(id.with("position")))
            .unwrap_or(r.rect.center())
    };
    let bound = ui.ctx().content_rect();
    let x = if pos.x + 166. <= bound.right() {
        pos.x + 5.
    } else {
        pos.x - 161.
    };
    let y = if pos.y + 190. <= bound.bottom() {
        pos.y + 5.
    } else {
        pos.y - 185.
    };
    egui::Popup::menu(&r)
        .id(id)
        .at_position(pos2(x.max(bound.left() + 5.), y.max(bound.top() + 5.)))
        .align_alternatives(&[])
        .gap(0.)
        .width(156.)
        .style(history_menu::menu_style)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(156.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let check = assets::load_adaptive_mask(
                ui.ctx(),
                "search-scope-checked",
                resource!("player/player_check"),
            );
            for value in [
                None,
                Some(ChatType::All),
                Some(ChatType::Private),
                Some(ChatType::Groups),
                Some(ChatType::Channels),
            ] {
                let checked = value.map_or(filter.archive, |t| t == filter.chats);
                let text = value.map_or("Из архива", chat_type_label);
                let (rect, row) = ui.allocate_exact_size(vec2(156., 34.), Sense::click());
                if row.hovered() || row.has_focus() || row.is_pointer_button_down_on() {
                    ui.painter().rect_filled(
                        rect,
                        0.,
                        color(if row.is_pointer_button_down_on() {
                            "windowBgRipple"
                        } else {
                            "windowBgOver"
                        }),
                    );
                }
                ui.painter().text(
                    rect.left_center() + vec2(54., 0.),
                    egui::Align2::LEFT_CENTER,
                    text,
                    egui::FontId::proportional(13.),
                    color("windowFg"),
                );
                if checked {
                    assets::paint_icon(
                        ui.painter(),
                        &check,
                        Rect::from_center_size(
                            rect.left_center() + vec2(27., 0.),
                            Vec2::splat(18.),
                        ),
                        color("mediaPlayerActiveFg"),
                    );
                }
                let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
                if row.clicked() || row.secondary_clicked() {
                    if let Some(ty) = value {
                        filter.chats = ty;
                    } else {
                        filter.archive = !filter.archive;
                    }
                    ui.close();
                }
            }
        });
}

// The arrow lives inside the scroll viewport, independently of its content.
// Dialogs::Widget::updateScrollUpVisibility and chat_helpers.style.
pub(in crate::ui::chats) fn to_top<R>(ui: &mut Ui, list: &egui::scroll_area::ScrollAreaOutput<R>) {
    let view = list.inner_rect;
    let y = list.state.clamped_offset().y;
    let shown = view.width() >= window::COLUMN_MIN_WIDTH_LEFT
        && y > 240.
        && y + view.height() < list.content_size.y - 0.5;
    let id = list.id.with("search-scroll-top");
    let t = ui.ctx().animate_bool_with_time(
        id.with("visible"),
        shown,
        if crate::ui::power::effective(ui.ctx()).interface {
            0.15
        } else {
            0.
        },
    );
    if t <= 0. {
        return;
    }
    let button = Rect::from_min_size(view.right_bottom() - vec2(64., 54. * t), Vec2::splat(52.));
    let r = ui
        .interact(button.intersect(view), id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(view);
    let icons = chats::chat_icons(ui.ctx());
    assets::paint_icon(
        &p,
        &icons.down_shadow,
        button,
        egui::Color32::from_black_alpha(64),
    );
    assets::paint_icon(
        &p,
        &icons.down_circle,
        button,
        color(if r.hovered() {
            "historyToDownBgOver"
        } else {
            "historyToDownBg"
        }),
    );
    p.image(
        icons.down_arrow.id(),
        button.translate(vec2(0., 1.)),
        Rect::from_min_max(pos2(0., 1.), pos2(1., 0.)),
        color(if r.hovered() {
            "historyToDownFgOver"
        } else {
            "historyToDownFg"
        }),
    );
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(list.id.with("bar-offset"), 0f32));
        ui.ctx().request_repaint();
    }
}

#[derive(Default)]
struct Rows {
    context: Option<(Chat, Response)>,
    topics: Vec<(i64, i32, i32)>,
    direct: Vec<(i64, i32, i32)>,
    choice: Option<(i64, MainAction, bool)>,
    retry: bool,
}
impl Rows {
    fn peers(&mut self, ui: &mut Ui, app: &App, query: &str, nav: &mut Navigation) {
        let page = &app.global_search.page;
        let now = chrono::Local::now();
        let icons = dialog_list::row_icons(ui.ctx());
        let mut seen = HashSet::new();
        let local = matching_chats(app, query, false);
        let remote = page
            .my_chats
            .iter()
            .filter_map(|id| {
                let p = page.peers.get(id)?;
                Some(peer_chat(app, p, search_peer_title(p)))
            })
            .collect::<Vec<_>>();
        for chat in local
            .into_iter()
            .chain(remote.iter().map(|c| find_chat(app, c.id).unwrap_or(c)))
        {
            if !seen.insert(chat.id) {
                continue;
            }
            let (r, topic, direct) = dialog_list::paint_dialog_inner(
                ui,
                app,
                chat,
                now,
                &icons,
                chat.pinned,
                |id| find_chat(app, id).map(|c| c.title.as_str()),
                None,
                nav.highlight(),
            );
            let keyboard = nav.register(ui, &r, false);
            if ui.is_rect_visible(r.rect) {
                app.request_avatar(chat.id);
                if chat.forum && !app.ayu.streamer_mode {
                    self.topics.push((chat.id, chat.top_message, chat.unread));
                } else if chat.direct_messages && !app.ayu.streamer_mode {
                    self.direct.push((chat.id, chat.top_message, chat.unread));
                }
            }
            if entry_menu::wants(&r, app, chat.id) {
                self.context = Some((chat.clone(), r.clone()));
            }
            let action = if keyboard {
                MainAction::Select(chat.id)
            } else if let Some(sub) = direct {
                MainAction::SelectDirectTopic(chat.id, sub)
            } else if let Some(topic) = topic {
                MainAction::SelectForumTopic(chat.id, topic)
            } else if r.clicked() {
                dialog_list::row_action(app, chat, &r)
            } else {
                continue;
            };
            self.choice = Some((chat.id, action, true));
        }
        let mut first = true;
        for id in &page.found_chats {
            if !seen.insert(*id) || find_chat(app, *id).is_some() {
                continue;
            }
            let Some(p) = page.peers.get(id) else {
                continue;
            };
            if first {
                section_header(ui, "Результаты общего поиска", None);
            }
            let chat = peer_chat(app, p, search_peer_title(p));
            let (r, _, _) = dialog_list::paint_dialog_inner(
                ui,
                app,
                &chat,
                now,
                &icons,
                false,
                |_| None,
                Some(query.trim_start_matches('@')),
                nav.highlight(),
            );
            if ui.is_rect_visible(r.rect) {
                app.request_avatar(*id);
            }
            if nav.register(ui, &r, first) || r.clicked() {
                self.choice = Some((*id, MainAction::Select(*id), false));
            }
            first = false;
        }
    }

    fn paint(&mut self, ui: &mut Ui, app: &App, nav: &mut Navigation, filter: &mut Filter) {
        let search = &app.global_search;
        let Some(req) = search.request.as_ref() else {
            peer_search::empty(ui, None);
            return;
        };
        let all = req.scope == Scope::Chats && req.chat.is_none();
        if all {
            self.peers(ui, app, &req.query, nav);
        }
        let page = &search.page;
        let error = search.error.as_ref().or(page.notice.as_ref());
        if !page.messages.is_empty() {
            let count = page.message_count.unwrap_or(page.messages.len() as i32);
            header(ui, count, all.then_some(filter));
            let mut first = true;
            for hit in &page.messages {
                let remote;
                let source = if let Some(c) = find_chat(app, hit.chat_id) {
                    c
                } else if let Some(p) = page.peers.get(&hit.chat_id) {
                    remote = peer_chat(app, p, search_peer_title(p));
                    &remote
                } else {
                    continue;
                };
                let response =
                    dialog_list::paint_message_row(ui, app, source, hit, nav.highlight());
                if nav.register(ui, &response, first) || response.clicked() {
                    self.choice = Some((
                        hit.chat_id,
                        MainAction::OpenMessage(hit.chat_id, hit.id),
                        false,
                    ));
                }
                first = false;
            }
        } else if search.pending.is_some() {
            peer_search::loading(ui);
        } else if error.is_none() && nav.index == 0 {
            peer_search::empty(ui, Some(&req.query));
        }
        if let Some(error) = error {
            ui.vertical_centered(|ui| {
                ui.label(error);
                self.retry = ui.button("Повторить").clicked();
            });
        }
    }
}

pub(in crate::ui::chats) fn show(
    ui: &mut Ui,
    app: &mut App,
    actions: &mut Vec<MainAction>,
    field: Id,
    scope: impl FnOnce(&mut Ui, &mut App) -> bool,
) -> Option<i64> {
    let salt = Id::unique((
        "filtered-dialogs",
        field,
        ui.ctx().viewport_id(),
        app.account.id,
        app.auth_generation,
    ));
    let mut nav = Navigation::start(ui, app, salt);
    let mut rows = Rows::default();
    let mut filter = Filter::current(app);
    let before = filter;
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().rect_filled(rule, 0., color("shadowFg"));
    let output = scroll::vertical(ui, salt, false)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if !scope(ui, app) {
                return false;
            }
            rows.paint(ui, app, &mut nav, &mut filter);
            true
        });
    if !output.inner {
        ui.ctx().request_repaint();
        return None;
    }
    let separate = nav.keys.separate || ui.input(|i| i.modifiers.ctrl);
    nav.save(ui);
    scroll::overlay(ui, &output, scroll::Kind::Dialogs);
    to_top(ui, &output);
    for (id, top, unread) in rows.direct {
        crate::ui::direct_topics::prefetch(app, id, top, unread);
    }
    for (id, top, unread) in rows.topics {
        app.request_forum_preview(id, top, unread);
    }
    if let Some((chat, r)) = rows.context {
        entry_menu::dialog(&r, app, &chat);
    }
    if before != filter
        && let Some(mut q) = app.global_search.request.clone()
    {
        q.chat_type = filter.chats;
        q.include_archived = filter.archive;
        app.set_global_search(Some(q));
        ui.memory_mut(|m| m.request_focus(field));
        ui.ctx().request_repaint();
        return None;
    }
    let search = &app.global_search;
    let more = search.page.next.is_some();
    if rows.retry
        || (more
            && search.pending.is_none()
            && search.error.is_none()
            && search.page.notice.is_none()
            && output.state.clamped_offset().y + 3. * output.inner_rect.height()
                >= output.content_size.y)
    {
        app.load_global_search(more);
    }
    let (peer, choice, local) = rows.choice?;
    if !matches!(
        choice,
        MainAction::Select(_)
            | MainAction::OpenMessage(..)
            | MainAction::SelectForumTopic(..)
            | MainAction::SelectDirectTopic(..)
    ) {
        actions.push(choice);
        return None;
    }
    if app
        .global_search
        .request
        .as_ref()
        .is_some_and(|q| !q.query.is_empty())
    {
        app.remember_recent(peer);
    }
    if separate && matches!(choice, MainAction::Select(_) | MainAction::OpenMessage(..)) {
        let post = if let MainAction::OpenMessage(_, id) = choice {
            Some(id)
        } else {
            None
        };
        app.ensure_discovery_chat(peer);
        app.open_peer_window_at(peer, post);
        return None;
    }
    if local {
        app.ensure_discovery_chat(peer);
    }
    actions.push(choice);
    local.then_some(peer)
}

#[cfg(test)]
#[path="results_tests.rs"]
mod tests;
