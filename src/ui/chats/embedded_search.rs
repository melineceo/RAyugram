//! In-place search for a detached history, replies and pinned messages.
//! history_view_compose_search.cpp: TopBar / BottomBar / ListController.
use super::{
    COMPOSE_BUTTON_HEIGHT, Chat, ChatKind, MainAction, RAyugramApp as App, TOP_BAR_HEIGHT,
    dialog_list, messages, peer_search, tags,
};
use crate::{
    telegram::search::{Request, Scope},
    ui::{
        assets,
        channel_tools::{self, discussion, resource},
        scroll,
        theme::color,
        widgets,
    },
};
use eframe::egui::{self, Align2, FontId, Id, Key, Modifiers, Rect, Sense, Vec2, pos2, vec2};

pub(super) fn show(ui: &mut egui::Ui, app: &mut App, chat: &Chat, actions: &mut Vec<MainAction>) {
    let input = peer_search::input_id(ui.ctx(), app, chat.id);
    let pinned = channel_tools::pins::active(app, chat.id);
    if app
        .channel_tools
        .search
        .author
        .as_ref()
        .is_some_and(|(id, _)| pinned || *id != chat.id)
    {
        app.channel_tools.search = Default::default();
    }
    let interactive = !app.channel_tools.search.choosing_author()
        && !channel_tools::is_open(app)
        && ui.memory(|m| m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ui.ctx());
    let submit = interactive && pinned && ui.memory(|m| m.has_focus(input))
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut close = header(ui, app, chat, input, actions);
    if interactive && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        if app.channel_tools.search.list {
            app.channel_tools.search.list = false;
            app.channel_tools.search.focus = true;
        } else {
            close = true;
        }
    }
    if close {
        app.chat_search_active = false;
        app.chat_search.clear();
        app.set_global_search(None);
        app.channel_tools.search = Default::default();
        peer_search::reset_scope(ui.ctx(), app, chat.id);
        ui.memory_mut(|m| m.surrender_focus(input));
        ui.ctx().request_repaint();
        return;
    }

    let query = app.chat_search.trim();
    let delay = if pinned {
        app.channel_tools.search.pinned_ready(query, ui.input(|i| i.time), submit)
    } else {
        0.
    };
    let author = app
        .channel_tools
        .search
        .author
        .as_ref()
        .map(|(_, a)| a.peer);
    let saved_tag = tags::selected(ui.ctx(), app, chat.id);
    // TopBar does not discard the last result set when the last token is removed.
    if delay > 0. {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(delay));
    } else if !query.is_empty() || author.is_some() || saved_tag.is_some() {
        let request = Request {
            chat: Some(chat.id),
            scope: if pinned {
                Scope::Pinned
            } else {
                Scope::Discussion { root: app.composer_topic(chat.id).unwrap_or(0), author }
            },
            query: query.to_owned(),
            chat_type: Default::default(),
            include_archived: true,
            saved_tag,
        };
        if app.global_search.request.as_ref() != Some(&request) {
            let state = &mut app.channel_tools.search;
            state.index = None;
            state.waiting = Some(0);
            state.list = false;
            app.set_global_search(Some(request));
        }
    } else if app
        .global_search
        .request
        .as_ref()
        .is_some_and(|r| r.chat != Some(chat.id))
    {
        app.set_global_search(None);
    }
    let commands = footer(ui, app, chat, interactive);
    if commands.calendar {
        app.channel_tools.search.list = false;
        channel_tools::open(app, chat.id, channel_tools::Mode::Date);
    }
    if commands.from {
        discussion::open_authors(app, chat.id);
    }
    let mut jump = commands.jump;
    if app.channel_tools.search.list && jump.is_none() {
        jump = results(ui, app, chat);
    } else {
        messages(ui, app, chat, actions);
    }
    let first = (app.channel_tools.search.index.is_none()
        && !app.global_search.page.messages.is_empty())
    .then_some(0);
    if let Some(index) = jump.or(app.channel_tools.search.waiting).or(first) {
        activate(app, chat.id, index);
    }
    discussion::show_authors(ui, app, chat.id);
}

fn header(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    input: Id,
    actions: &mut Vec<MainAction>,
) -> bool {
    let mut close = false;
    egui::Panel::top(("embedded-search-header", chat.id))
        .frame(egui::Frame::new().fill(color("dialogsBg")))
        .resizable(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let (row, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), TOP_BAR_HEIGHT), Sense::hover());
            let back = Rect::from_min_size(row.min, vec2(52., TOP_BAR_HEIGHT));
            close = widgets::info_back(ui, back, input.with("back")).clicked();
            let area = Rect::from_min_max(row.min + vec2(52., 5.), row.max + vec2(8., -5.));
            let mut field = std::mem::take(&mut app.channel_tools.search.field);
            field.search_input(input);
            let mut query = std::mem::take(&mut app.chat_search);
            let mut focus = std::mem::take(&mut app.channel_tools.search.focus);
            let label;
            let mut tokens = Vec::new();
            if let Some((_, author)) = &app.channel_tools.search.author {
                label = format!("От: {}", author.title);
                tokens.push((author.id, label.as_str(), false));
            }
            let (height, remove, changed) =
                field.show(ui, app, area, &tokens, &mut query, &mut focus);
            app.chat_search = query;
            let state = &mut app.channel_tools.search;
            state.field = field;
            state.focus = focus;
            if remove.is_some() {
                state.author = None;
                state.focus = true;
            }
            if changed || remove.is_some() {
                state.list = false;
            }
            if height > 44. {
                ui.add_space(height - 44.);
            }
            if chat.id == app.account.id {
                tags::bar(ui, app, chat.id, actions);
            }
            ui.painter().hline(
                row.x_range(),
                ui.min_rect().bottom(),
                (1., color("shadowFg")),
            );
        });
    close
}

#[derive(Default)]
struct Commands {
    calendar: bool,
    from: bool,
    jump: Option<usize>,
}

fn total(app: &App) -> usize {
    let page = &app.global_search.page;
    let count = page.messages.len();
    if page.next.is_none() {
        return count;
    }
    (page.message_count.unwrap_or_default().max(0) as usize).max(count)
}

fn footer(ui: &mut egui::Ui, app: &mut App, chat: &Chat, interactive: bool) -> Commands {
    let mut result = Commands::default();
    let count = total(app);
    let current = app
        .channel_tools
        .search
        .index
        .or_else(|| (count != 0).then_some(0));
    let input = peer_search::input_id(ui.ctx(), app, chat.id);
    egui::Panel::bottom(("embedded-search-controls", chat.id))
        .exact_size(COMPOSE_BUTTON_HEIGHT)
        .frame(egui::Frame::new().fill(color("dialogsBg")))
        .show(ui, |ui| {
            let r = ui.available_rect_before_wrap();
            let mut left = r.left() + 10.;
            if app.channel_tools.search.author.is_none() {
                for (id, icons, offset, clicked) in [
                    (
                        "date",
                        resource!("dialogs/dialogs_calendar"),
                        vec2(8., 9.),
                        &mut result.calendar,
                    ),
                    (
                        "author",
                        resource!("dialogs/dialogs_search_from"),
                        vec2(9., 8.),
                        &mut result.from,
                    ),
                ] {
                    if id == "author"
                        && (chat.kind != ChatKind::Group || channel_tools::pins::active(app, chat.id))
                    {
                        continue;
                    }
                    let slot =
                        Rect::from_center_size(pos2(left + 20., r.center().y), Vec2::splat(40.));
                    let hit = ui
                        .interact(slot, input.with(id), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let icon = assets::load_adaptive_mask(
                        ui.ctx(),
                        if id == "author" {
                            "chat-search-from"
                        } else {
                            "chat-search-calendar"
                        },
                        icons,
                    );
                    let size = icon.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
                    assets::paint_icon(
                        ui.painter(),
                        &icon,
                        Rect::from_min_size(slot.min + offset, size),
                        color(if hit.hovered() {
                            "lightButtonFgOver"
                        } else {
                            "lightButtonFg"
                        }),
                    );
                    *clicked = hit.clicked();
                    left += 40.;
                }
            }
            let label = if let Some(error) = app.global_search.error.as_ref().or(app
                .global_search
                .page
                .notice
                .as_ref())
            {
                error.clone()
            } else if let Some(index) = current {
                format!("{} из {count}", index + 1)
            } else if app.global_search.request.is_some() && app.global_search.pending.is_none() {
                "Нет результатов".to_owned()
            } else {
                String::new()
            };
            let bounds = Rect::from_min_max(pos2(left, r.top()), r.max - vec2(96., 0.));
            if bounds.is_positive() {
                ui.painter_at(bounds).text(
                    bounds.left_center(),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(14.),
                    color("windowActiveTextFg"),
                );
                if count > 1
                    && ui
                        .interact(bounds, input.with("list"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    app.channel_tools.search.list ^= true;
                }
            }
            let arrow =
                assets::load_adaptive_mask(ui.ctx(), "calendar-down", resource!("calendar_down"));
            for older in [true, false] {
                let to = current
                    .and_then(|n| {
                        if older {
                            n.checked_add(1)
                        } else {
                            n.checked_sub(1)
                        }
                    })
                    .filter(|n| *n < count);
                let slot = Rect::from_center_size(
                    r.right_center() - vec2(if older { 72. } else { 24. }, 0.),
                    vec2(48., r.height()),
                );
                let uv = Rect::from_min_max(
                    pos2(0., if older { 1. } else { 0. }),
                    pos2(1., if older { 0. } else { 1. }),
                );
                let size = arrow.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
                ui.painter().image(
                    arrow.id(),
                    Rect::from_center_size(slot.center(), size),
                    uv,
                    color(if to.is_some() {
                        "boxTitleFg"
                    } else {
                        "menuIconFg"
                    }),
                );
                if let Some(index) = to {
                    let hit = ui
                        .interact(slot, input.with(("step", older)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let mods = if older {
                        Modifiers::NONE
                    } else {
                        Modifiers::SHIFT
                    };
                    if hit.clicked()
                        || (interactive && ui.input_mut(|i| i.consume_key(mods, Key::F3)))
                    {
                        result.jump = Some(index);
                    }
                }
            }
        });
    result
}

fn activate(app: &mut App, chat: i64, index: usize) {
    let count = total(app);
    let page = &app.global_search.page;
    let message = page
        .messages
        .get(index)
        .filter(|h| h.chat_id == chat)
        .map(|h| h.id);
    let more = index + 1 >= page.messages.len()
        && count > page.messages.len()
        && page.next.is_some()
        && app.global_search.error.is_none();
    let state = &mut app.channel_tools.search;
    if let Some(id) = message {
        state.index = Some(index);
        state.waiting = None;
        state.list = false;
        state.focus = true;
        if app.discussion(chat).is_some() {
            discussion::focus_message(app, chat, id);
        } else if channel_tools::pins::active(app, chat) {
            channel_tools::pins::focus(app, chat, id);
        } else {
            app.jump_to_search_message(chat, id);
        }
    } else if app.global_search.pending.is_some() || more {
        state.waiting = Some(index);
    } else {
        state.waiting = None;
    }
    if more {
        app.load_global_search(true);
    }
}

fn results(ui: &mut egui::Ui, app: &mut App, chat: &Chat) -> Option<usize> {
    let mut chosen = None;
    let page = &app.global_search.page;
    let mut more = false;
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0., color("dialogsBg"));
    ui.spacing_mut().item_spacing.y = 0.;
    let scroll = scroll::vertical(
        ui,
        ("compose-results", chat.id, app.chat_search.as_str()),
        false,
    )
    .show_rows(ui, 62., page.messages.len(), |ui, range| {
        more = range.end + 2 >= page.messages.len();
        for index in range {
            let message = &page.messages[index];
            if dialog_list::message_row(ui, app, chat, message).clicked() {
                chosen = Some(index);
            }
        }
    });
    scroll::overlay(ui, &scroll, scroll::Kind::Dialogs);
    if more && page.messages.len() < total(app) && app.global_search.error.is_none() {
        app.load_global_search(true);
    }
    chosen
}
