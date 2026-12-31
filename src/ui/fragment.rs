//! One text selection per history viewport. Keep a UTF-16 offset into the
//! displayed source as well as the characters used by egui's text layout.
use crate::text::{entities::TextWithEntities, offsets::Utf16Range};
use eframe::egui;
use egui::{
    Context, Galley, Id, Response, Sense, Ui,
    text_selection::{CCursorRange, TextCursorState, visuals::paint_text_selection},
};
use std::sync::Arc;

pub(super) type Key = (i64, i64, i32);

/// Shared selectable FlatLabel in the profile and settings covers.
/// An unselected numeric ID has its own menu with an icon.
pub(super) fn cover_label(
    ui: &mut Ui,
    id: Id,
    rect: egui::Rect,
    value: &str,
    mut galley: Arc<Galley>,
    color: egui::Color32,
    label: &str,
    numeric: bool,
) -> Option<Response> {
    let (response, selected) = select_label(ui, id, rect, value, &mut galley, false);
    ui.painter().galley(rect.min, galley, color);
    if let Some(fragment) = selected.as_deref().filter(|s| *s != value) {
        super::appearance::copy_value_menu(&response, "Копировать выделенное", fragment);
    } else if numeric && selected.is_none() {
        return Some(response);
    } else {
        super::appearance::copy_value_menu(&response, label, value);
    }
    None
}

/// FlatLabel uses one cursor for drawing, the context menu and Ctrl+C.
/// No text is retained in UI memory. A refreshed value starts a new selection.
pub(super) fn select_label(
    ui: &mut Ui,
    id: Id,
    rect: egui::Rect,
    value: &str,
    galley: &mut Arc<Galley>,
    paragraph_on_double_click: bool,
) -> (Response, Option<String>) {
    select_label_impl(ui, id, rect, value, galley, paragraph_on_double_click, None)
}

pub(super) fn forget_label(ui: &Ui, id: Id, value: &str) {
    let id = id.with(value);
    ui.data_mut(|d| d.remove::<TextCursorState>(id));
    ui.memory_mut(|m| m.surrender_focus(id));
}

pub(super) fn select_bio(
    ui: &mut Ui,
    id: Id,
    rect: egui::Rect,
    text: &TextWithEntities,
    galley: &mut Arc<Galley>,
) -> (Response, Option<String>) {
    select_label_impl(ui, id, rect, &text.text, galley, false, Some(text))
}

fn select_label_impl(
    ui: &mut Ui,
    id: Id,
    rect: egui::Rect,
    value: &str,
    galley: &mut Arc<Galley>,
    paragraph_on_double_click: bool,
    links: Option<&TextWithEntities>,
) -> (Response, Option<String>) {
    let id = id.with(value);
    let display = galley.text();
    let at = rect.min;
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Text);
    let popup = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let mut state = ui
        .data(|d| d.get_temp::<TextCursorState>(id))
        .unwrap_or_default();
    if !popup && ui.input(|i| i.pointer.any_pressed()) && !response.contains_pointer() {
        state = Default::default();
    }
    // A drag started on a link belongs to that link. Starting on
    // ordinary text and crossing a link is still a normal selection.
    let on_link = links.is_some_and(|text| {
        let press = ui.input(|i| {
            i.events
                .iter()
                .rev()
                .find_map(|e| match e {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
                .or_else(|| i.pointer.press_origin())
        });
        press
            .filter(|p| response.interact_rect.contains(*p))
            .and_then(|p| super::rich_text::context::offset_at(galley, p - at))
            .is_some_and(|offset| {
                text.entities
                    .iter()
                    .any(|e| e.kind.is_link() && e.range.contains(offset))
            })
    });
    if on_link && response.clicked() {
        state = Default::default();
    } else if !on_link && interact(ui, &response, galley, &mut state) {
        response.request_focus();
    }
    if paragraph_on_double_click && response.double_clicked() {
        state.set_char_range(Some(CCursorRange::select_all_str(display)));
        response.request_focus();
    }
    let mut range = state.range(galley).filter(|r| !r.is_empty());
    if response.secondary_clicked()
        && let Some(selection) = range
        && let Some(p) = response.interact_pointer_pos()
    {
        let cursor = galley.cursor_from_pos(p - at);
        let [a, b] = selection.sorted_cursors();
        if cursor.index < a.index || cursor.index > b.index {
            state = Default::default();
            range = None;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    let text = range.map(|selection| {
        let span = selection.as_sorted_char_range();
        let (start, end) = (span.start.0, span.end.0);
        if start == 0 && end == display.chars().count() {
            value.to_owned()
        } else {
            display
                .chars()
                .skip(start)
                .take(end.saturating_sub(start))
                .collect()
        }
    });
    if let (Some(selected), Some(selected_text)) = (range, text.as_ref()) {
        if response.has_focus()
            && ui.input_mut(|i| {
                let before = i.events.len();
                i.events.retain(|ev| !matches!(ev, egui::Event::Copy));
                i.events.len() != before
            })
        {
            ui.ctx().copy_text(selected_text.clone());
        }
        paint(ui, galley, selected, false);
    }
    (response, text)
}

#[derive(Clone)]
pub(super) struct Selected {
    pub key: Key,
    pub offset: usize,
    pub body: TextWithEntities,
    pub over: bool,
}

fn id(ctx: &Context) -> Id {
    Id::unique(("selected-message-text", ctx.viewport_id()))
}

pub(super) fn current(ctx: &Context, key: Key) -> Option<Selected> {
    let id = id(ctx);
    ctx.data(|d| d.get_temp::<Selected>(id))
        .filter(|s| s.key == key)
}
pub(super) fn store(ctx: &Context, s: Selected) {
    let id = id(ctx);
    ctx.data_mut(|d| d.insert_temp(id, s));
}
pub(super) fn clear(ctx: &Context) {
    let id = id(ctx);
    ctx.data_mut(|d| {
        d.remove::<Selected>(id);
        d.remove::<Drag>(id);
    });
}

pub(super) fn sync(ui: &Ui, app: &crate::app::RAyugramApp) {
    let ctx = ui.ctx();
    // The expanded picker is an Area, no longer the originating Popup.
    // Its search, tabs and packs must leave the history selection intact.
    if app.emoji_panel.reaction_picker_open()
        || egui::Popup::is_any_open(ctx)
        || ui.memory(|m| m.top_modal_layer().is_some())
    {
        return;
    }
    if app.ayu.streamer_mode || ui.input(|i| i.pointer.primary_pressed() && !i.modifiers.shift) {
        clear(ctx);
        return;
    }
    let id = id(ctx);
    let Some(s) = ui.data(|d| d.get_temp::<Selected>(id)) else {
        return;
    };
    let (account, chat, msg) = s.key;
    if app.account.id != account
        || (app.selected_chat != Some(chat) && app.discussion(chat).is_none())
        || !app
            .message(chat, msg)
            .is_some_and(|m| app.allows_copy(chat, m))
        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        clear(ctx);
    } else if ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Copy));
        before != i.events.len()
    }) {
        super::chats::field::clipboard::copy(ctx, &s.body, account);
    }
}

#[derive(Clone)]
struct Drag {
    key: Key,
    cursor: TextCursorState,
    pressed: Option<egui::Pos2>,
}

pub(super) fn range(text: &str, r: CCursorRange) -> Utf16Range {
    let [start, end] = r.sorted_cursors();
    let mut iter = text.chars();
    let offset = iter.by_ref().take(start.index.0).map(char::len_utf16).sum();
    let length = iter
        .take(end.index.0 - start.index.0)
        .map(char::len_utf16)
        .sum();
    Utf16Range::new(offset, length)
}

/// Shared by the message and the editable preview in DraftOptions.
/// In particular, a right press must not collapse the cursor to one point.
pub(super) fn interact(
    ui: &Ui,
    response: &Response,
    galley: &Galley,
    cursor: &mut TextCursorState,
) -> bool {
    interact_cells(ui, response, galley, cursor, &[])
}

fn interact_cells(
    ui: &Ui,
    response: &Response,
    galley: &Galley,
    cursor: &mut TextCursorState,
    tables: &[super::rich_text::tables::Layout],
) -> bool {
    use egui::PointerButton::Primary;
    let at_point = |p| super::rich_text::tables::cursor(tables, galley, p);
    if !ui.is_enabled() {
        return false;
    }
    let (press, at, active) = ui.input(|i| {
        let press = i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        });
        (
            press,
            i.pointer.interact_pos(),
            i.pointer.primary_down() || i.pointer.primary_released(),
        )
    });
    let Some(p) = at.filter(|_| active) else {
        return false;
    };
    let end = at_point(p - response.rect.min);
    // On busy frames the press, move and release can arrive in one input
    // batch. TextCursorState then sees only the release position. Retain
    // the real press as the anchor even in an already clipped paragraph.
    if let Some(start) = press.filter(|&v| {
        response.interact_rect.contains(v)
            && ui.ctx().layer_id_at(v) == Some(response.layer_id)
            && !ui.input(|i| i.modifiers.shift)
    }) && start.distance(p) > 3.
    {
        cursor.set_char_range(Some(CCursorRange::two(
            at_point(start - response.rect.min),
            end,
        )));
        return true;
    }
    cursor.pointer_interaction(
        ui,
        response,
        end,
        galley,
        response.dragged_by(Primary) || response.drag_stopped_by(Primary),
    )
}

pub(super) fn paint(ui: &mut Ui, galley: &mut Arc<Galley>, r: CCursorRange, outgoing: bool) {
    let old = ui.visuals().selection.bg_fill;
    ui.visuals_mut().selection.bg_fill = super::theme::color(if outgoing {
        "msgOutBgSelected"
    } else {
        "msgInBgSelected"
    });
    // lib_ui/text/text_renderer.cpp fullWidthSelection fills the trailing
    // space of rows crossed by the selection. Keep the last row exact and
    // leave the padded, independently sized quote/pre rectangles intact.
    let mut spans = Vec::new();
    paint_text_selection(galley, ui.visuals(), &r, Some(&mut spans));
    let width = galley.size().x;
    let rows = &mut Arc::make_mut(galley).rows;
    for span in spans.iter().take(spans.len().saturating_sub(1)) {
        let placed = &mut rows[span.row];
        if placed.pos.x != 0. || placed.size.y == 0. {
            continue;
        }
        let row = Arc::make_mut(&mut placed.row);
        let visuals = &mut row.visuals;
        let vertices = &mut visuals.mesh.vertices;
        let right = span
            .vertex_indices
            .iter()
            .map(|&i| vertices[i as usize].pos.x)
            .fold(0., f32::max);
        if right >= width {
            continue;
        }
        for &index in &span.vertex_indices {
            let p = &mut vertices[index as usize].pos;
            if p.x == right {
                p.x = width;
            }
        }
        visuals.mesh_bounds.max.x = visuals.mesh_bounds.max.x.max(width);
    }
    ui.visuals_mut().selection.bg_fill = old;
}

pub(super) fn show(
    ui: &mut Ui,
    key: Key,
    response: &Response,
    galley: &mut Arc<Galley>,
    body: &TextWithEntities,
    outgoing: bool,
    tables: &[super::rich_text::tables::Layout],
) -> Option<CCursorRange> {
    let id = id(ui.ctx());
    let mut drag = ui.data(|d| d.get_temp::<Drag>(id)).filter(|d| d.key == key);
    if drag.is_none()
        && !response.contains_pointer()
        && !response.dragged()
        && !ui.input(|i| i.pointer.primary_pressed())
    {
        return None;
    }
    let state = drag.get_or_insert_with(|| Drag {
        key,
        cursor: Default::default(),
        pressed: None,
    });
    let changed = interact_cells(ui, response, galley, &mut state.cursor, tables);
    if changed && ui.input(|i| i.pointer.primary_pressed()) {
        state.pressed = ui.input(|i| i.pointer.press_origin());
    }
    // A quick movement and button-up can arrive together on the pass
    // after a press. There may be no dragged() pass in that case.
    let released = ui.input(|i| i.pointer.primary_released()) && state.pressed.is_some();
    if released
        && let Some(start) = state.pressed.take()
        && !changed
        && ui.is_enabled()
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        && start.distance(pos) > 3.
        && let Some(mut range) = state.cursor.range(galley)
    {
        range.primary = super::rich_text::tables::cursor(tables, galley, pos - response.rect.min);
        state.cursor.set_char_range(Some(range));
    }
    if changed || released {
        ui.data_mut(|d| d.insert_temp(id, state.clone()));
    }
    let r = state.cursor.range(galley).filter(|r| !r.is_empty())?;
    let r = super::rich_text::tables::expand(tables, r);
    let span = range(&body.text, r);
    if let Ok(selected) = body.slice(span) {
        let over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
            if !response.rect.contains(p) {
                return false;
            }
            let c = super::rich_text::tables::cursor(tables, galley, p - response.rect.min);
            let [a, b] = r.sorted_cursors();
            a.index <= c.index && c.index <= b.index
        });
        store(
            ui.ctx(),
            Selected {
                key,
                offset: span.offset,
                body: selected,
                over,
            },
        );
        super::rich_text::tables::text_runs(tables, r, |run| paint(ui, galley, run, outgoing));
        return Some(r);
    }
    None
}
