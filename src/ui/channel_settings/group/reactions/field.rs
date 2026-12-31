//! A reaction is one cell, even if the underlying emoji occupies multiple
//! UTF-16 units. Selection, clipboard tags and undo all use cell indices.
use super::*;
use crate::text::{
    entities::{Entity, EntityKind, TextWithEntities},
    offsets::{Utf16Range, utf16_len},
};
use crate::ui::{
    appearance::input_menu::{self, Action as EditAction},
    chats::field::clipboard,
    emoji_panel,
};
use egui::{Event, Key, pos2};
use std::ops::Range;

const STEP: f32 = 20.;
const ROW: f32 = 18.;
const MAX_HEIGHT: f32 = 158.;

#[derive(Default)]
pub(super) struct Field {
    ids: Vec<ReactionId>,
    anchor: usize,
    cursor: usize,
    pub(super) focus: bool,
    history: egui::util::undoer::Undoer<Vec<ReactionId>>,
    menu: Option<(egui::Pos2, Option<Vec<i64>>)>,
    star: header::State,
}

impl Field {
    pub(super) fn ids(&self) -> &[ReactionId] {
        &self.ids
    }
    pub(super) fn initialize(&mut self, ids: Vec<ReactionId>) {
        self.ids = ids;
        self.move_to(self.ids.len(), false);
    }
    // The cursor after a full last row is on its right edge. It does
    // not consume an extra cell or move the add button to a new row.
    fn rows(&self, cols: usize) -> usize {
        self.ids.len().div_ceil(cols).max(1)
    }
    fn caret(&self, cols: usize) -> (usize, usize) {
        let line = (self.cursor / cols).min(self.rows(cols) - 1);
        (self.cursor - line * cols, line)
    }
    fn move_to(&mut self, index: usize, extend: bool) {
        self.cursor = index.min(self.ids.len());
        if !extend {
            self.anchor = self.cursor;
        }
    }
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn delete(&mut self, backward: bool) {
        if self.range().is_empty() {
            self.anchor = if backward {
                self.cursor.saturating_sub(1)
            } else {
                (self.cursor + 1).min(self.ids.len())
            };
        }
        let r = self.range();
        if !r.is_empty() {
            self.history.add_undo(&self.ids);
            self.ids.drain(r.clone());
            self.move_to(r.start, false);
        }
    }

    /// Process the whole selection at once, so replacing selected cells
    /// counts as a single undo step. Only the first occurrence is kept.
    pub(super) fn insert(
        &mut self,
        ids: impl IntoIterator<Item = ReactionId>,
        opts: &ReactionOptions,
        channel: bool,
    ) -> bool {
        let range = self.range();
        let mut next = self.ids.clone();
        next.drain(range.clone());
        let mut index = range.start;
        let mut limit = false;
        let mut custom = next
            .iter()
            .filter(|id| matches!(id, ReactionId::CustomEmoji(_)))
            .count();
        for id in ids {
            if matches!(&id,ReactionId::Emoji(_) if !opts.active.contains(&id)) {
                continue;
            }
            if !channel && !matches!(id, ReactionId::Emoji(_)) {
                continue;
            }
            if let Some(pos) = next.iter().position(|v| *v == id) {
                if pos < index {
                    continue;
                }
                next.remove(pos);
            } else if matches!(&id, ReactionId::CustomEmoji(_)) {
                if custom >= opts.custom_limit {
                    limit = true;
                    continue;
                }
                custom += 1;
            }
            next.insert(index, id);
            index += 1;
        }
        if next != self.ids && index > range.start {
            self.history.add_undo(&self.ids);
            self.ids = next;
            self.move_to(index, false);
        }
        limit
    }

    pub(super) fn set_paid(&mut self, enabled: bool) {
        let position = self.ids.iter().position(|r| *r == ReactionId::Paid);
        if enabled == position.is_some() {
            return;
        }
        self.history.add_undo(&self.ids);
        if let Some(i) = position {
            self.ids.remove(i);
        } else {
            self.ids.insert(0, ReactionId::Paid);
        }
        self.move_to(self.ids.len(), false);
    }
    fn copy(&self, ui: &egui::Ui, app: &RAyugramApp) {
        if self.range().is_empty() {
            return;
        }
        let library = &app.emoji_panel;
        let mut value = TextWithEntities::plain("");
        let mut offset = 0;
        for reaction in &self.ids[self.range()] {
            let (text, doc) = match reaction {
                ReactionId::Emoji(s) => (
                    s.as_str(),
                    library
                        .favorites
                        .animations
                        .get(reaction)
                        .map(|item| item.doc.id()),
                ),
                ReactionId::CustomEmoji(doc) => (
                    library
                        .media
                        .document(*doc)
                        .map_or("@", |item| item.emoji.as_str()),
                    Some(*doc),
                ),
                ReactionId::Paid => ("⭐", None),
            };
            let length = utf16_len(text);
            if let Some(document_id) = doc {
                value.entities.push(Entity::new(
                    EntityKind::CustomEmoji { document_id },
                    Utf16Range::new(offset, length),
                ));
            }
            value.text.push_str(text);
            offset += length;
        }
        clipboard::copy(ui.ctx(), &value, app.account.id);
    }

    fn run(
        &mut self,
        action: EditAction,
        ui: &egui::Ui,
        app: &mut RAyugramApp,
        opts: &ReactionOptions,
        channel: bool,
        tags: Option<Vec<i64>>,
    ) {
        use EditAction::*;
        match action {
            Undo | Redo => {
                let restored = if action == Undo {
                    self.history.undo(&self.ids)
                } else {
                    self.history.redo(&self.ids)
                }
                .cloned();
                if let Some(list) = restored {
                    self.initialize(list);
                }
            }
            Select => {
                self.anchor = 0;
                self.cursor = self.ids.len();
            }
            Delete => self.delete(false),
            Copy | Cut => {
                self.copy(ui, app);
                if action == Cut && !self.range().is_empty() {
                    self.delete(false);
                }
            }
            Paste => {
                if let Some(tags) = tags {
                    let ids = tags.into_iter().map(|doc| {
                        app.emoji_panel
                            .favorites
                            .animations
                            .iter()
                            .find(|(_, item)| item.doc.id() == doc)
                            .map(|(id, _)| id.clone())
                            .unwrap_or(ReactionId::CustomEmoji(doc))
                    });
                    if self.insert(ids, opts, channel) {
                        warn(app);
                    }
                }
            }
        }
    }
    fn key(
        &mut self,
        ui: &egui::Ui,
        app: &mut RAyugramApp,
        opts: &ReactionOptions,
        channel: bool,
        cols: usize,
    ) {
        use EditAction::*;
        for event in ui.input(|i| i.events.clone()) {
            let mut tags = None;
            let act = match event {
                Event::Paste(s) => {
                    tags = clipboard::reaction_tags(app.account.id, Some(&s));
                    Paste
                }
                Event::Copy => Copy,
                Event::Cut => Cut,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } => match key {
                    Key::A if m.command => Select,
                    Key::Z if m.command && !m.shift => Undo,
                    Key::Z | Key::Y if m.command => Redo,
                    Key::Delete => Delete,
                    Key::Backspace => {
                        self.delete(true);
                        continue;
                    }
                    Key::Home
                    | Key::End
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown => {
                        let r = self.range();
                        let p = match key {
                            Key::Home => {
                                if m.command {
                                    0
                                } else {
                                    self.caret(cols).1 * cols
                                }
                            }
                            Key::End => {
                                if m.command {
                                    self.ids.len()
                                } else {
                                    (self.caret(cols).1 + 1) * cols
                                }
                            }
                            Key::ArrowUp => self.cursor.saturating_sub(cols),
                            Key::ArrowDown => self.cursor + cols,
                            Key::ArrowLeft if !m.shift && !r.is_empty() => r.start,
                            Key::ArrowRight if !m.shift && !r.is_empty() => r.end,
                            Key::ArrowLeft => self.cursor.saturating_sub(1),
                            _ => self.cursor + 1,
                        };
                        self.move_to(p, m.shift);
                        continue;
                    }
                    _ => continue,
                },
                _ => continue,
            };
            self.run(act, ui, app, opts, channel, tags);
        }
    }
    fn menu(
        &mut self,
        ui: &egui::Ui,
        hit: &egui::Response,
        app: &mut RAyugramApp,
        opts: &ReactionOptions,
        channel: bool,
    ) {
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(hit));
        if hit.secondary_clicked() {
            self.menu = Some((
                hit.interact_pointer_pos().unwrap_or(hit.rect.center()) + vec2(5., 0.),
                clipboard::reaction_tags(app.account.id, None),
            ));
        } else if !open {
            self.menu = None;
            return;
        }
        let Some((at, tags)) = &self.menu else {
            return;
        };
        if let Some(act) = input_menu::choices(
            hit,
            *at,
            self.history.has_undo(&self.ids),
            self.history.has_redo(&self.ids),
            !self.range().is_empty(),
            tags.is_some(),
            !self.ids.is_empty(),
        ) {
            let tags = self.menu.take().and_then(|m| m.1);
            self.run(act, ui, app, opts, channel, tags);
            hit.request_focus();
        }
    }
}
fn warn(app: &mut RAyugramApp) {
    app.status_notice = Some((
        tr(
            "lng_manage_peer_reactions_limit",
            "В канал нельзя добавить больше нестандартных реакций.",
        )
        .into(),
        std::time::Instant::now(),
    ));
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: i64,
    state: &mut Draft,
    inline: &mut Vec<i64>,
) {
    let active = state.active() && ui.is_enabled();
    let channel = state.broadcast;
    let Some(opts) = &state.options else {
        return;
    };
    let field = &mut state.field;
    let cols = ((ui.available_width() - 48. - 25.) / STEP).floor().max(1.) as usize;
    let rows = field.rows(cols);
    let height = (ROW * (rows - 1) as f32 + 36.).min(MAX_HEIGHT);
    let rect = space(ui, height).shrink2(vec2(24., 0.));
    let toggle = Rect::from_min_size(rect.max - vec2(24., 36.), vec2(24., 36.));
    let plus = ui.interact(
        toggle,
        ui.scope_id().with("add"),
        if active {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let mut edit = rect;
    edit.max.x -= 24.;
    let hit = ui.interact(
        edit,
        ui.scope_id().with("reactions"),
        if active {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut painter = ui.painter_at(rect);
    if !active {
        painter.set_opacity(0.5);
    }
    let add = assets::load_adaptive_mask(
        ui.ctx(),
        "manage-group-reactions-add",
        channel_tools::resource!("menu/add"),
    );
    paint_icon(
        &painter,
        &add,
        Rect::from_center_size(toggle.center(), vec2(24., 24.)),
        color(if plus.hovered() && active {
            "historyComposeIconFgOver"
        } else {
            "historyComposeIconFg"
        }),
    );
    if active {
        if plus.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if hit.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        if !ui.is_sizing_pass() && std::mem::take(&mut field.focus) {
            hit.request_focus();
        }
        if hit.has_focus() && !egui::Popup::is_any_open(ui.ctx()) {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    hit.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            field.key(ui, app, opts, channel, cols);
        }
        field.menu(ui, &hit, app, opts, channel);
    }
    let content_h = rows as f32 * ROW;
    let scroll_id = hit.id.with("scroll");
    let mut scroll = ui.data(|d| d.get_temp::<f32>(scroll_id).unwrap_or(0.));
    let wheel = if hit.hovered() {
        ui.input(|i| i.smooth_scroll_delta.y)
    } else {
        0.
    };
    let caret = field.caret(cols).1 as f32 * ROW;
    let previous = ui.data(|d| d.get_temp::<usize>(hit.id.with("cursor")));
    if previous != Some(field.cursor) {
        scroll = scroll.clamp((caret + ROW + 18. - height).max(0.).min(caret), caret);
    }
    scroll = (scroll - wheel).clamp(0., (content_h + 18. - height).max(0.));
    ui.data_mut(|d| {
        d.insert_temp(scroll_id, scroll);
        d.insert_temp(hit.id.with("cursor"), field.cursor);
    });
    let origin = rect.min + vec2(1., 10. - scroll);
    let position = |i: usize| origin + vec2((i % cols) as f32 * STEP, (i / cols) as f32 * ROW);
    let cell = |p: egui::Pos2| {
        let x = ((p.x - origin.x) / STEP).round().clamp(0., cols as f32);
        let y = ((p.y - origin.y) / ROW)
            .floor()
            .clamp(0., (rows - 1) as f32);
        x as usize + y as usize * cols
    };
    if active
        && (hit.clicked() || hit.drag_started() || hit.dragged())
        && let Some(p) = hit.interact_pointer_pos()
    {
        if hit.drag_started()
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            field.move_to(cell(press), false);
        }
        field.move_to(cell(p), hit.dragged() || ui.input(|i| i.modifiers.shift));
        if hit.double_clicked() {
            field.anchor = 0;
            field.cursor = field.ids.len();
        }
        hit.request_focus();
    }
    let selection = field.range();
    let mut custom = 0;
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(edit));
    row.shrink_clip_rect(edit);
    for (index, id) in field.ids.iter().enumerate() {
        let pos = position(index);
        let r = Rect::from_min_size(pos, vec2(STEP, ROW));
        if let ReactionId::CustomEmoji(doc) = id {
            custom += 1;
            inline.push(*doc);
        }
        if !row.is_rect_visible(r) {
            continue;
        }
        if selection.contains(&index) {
            row.painter().rect_filled(r, 0., color("windowBgActive"));
        }
        let icon = Rect::from_center_size(r.center(), Vec2::splat(18.));
        if id == &ReactionId::Paid {
            header::paint(&row, &mut field.star, Art::StarReaction, icon);
        } else {
            emoji_panel::favorites::icon(&row, app, id, icon);
        }
        if !active || (matches!(id, ReactionId::CustomEmoji(_)) && custom > opts.level) {
            row.painter().rect_filled(
                r,
                0.,
                color("boxBg").gamma_multiply(if active { 0.6 } else { 0.5 }),
            );
        }
    }
    let focused = active && hit.has_focus();
    let line = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - if focused { 2. } else { 1. }),
        rect.max,
    );
    painter.rect_filled(
        line,
        0.,
        color(if focused {
            "windowBgActive"
        } else {
            "inputBorderFg"
        }),
    );
    if field.ids.is_empty() {
        painter.text(
            origin,
            Align2::LEFT_TOP,
            tr(
                "lng_manage_peer_reactions_available_ph",
                "Добавьте реакции…",
            ),
            FontId::proportional(13.),
            color("windowSubTextFg"),
        );
    }
    if focused && selection.is_empty() {
        let (col, line) = field.caret(cols);
        let pos = origin + vec2(col as f32 * STEP, line as f32 * ROW);
        let t = ui.input(|i| i.time);
        if (t * 2.) as i64 % 2 == 0 {
            row.painter()
                .vline(pos.x, pos.y..=pos.y + ROW, (1., color("windowFg")));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    if !active || !ui.is_rect_visible(toggle) {
        state.picker = None;
        return;
    }
    if plus.clicked() {
        state.picker = state
            .picker
            .is_none()
            .then(|| ReactionPicker::admin(chat, opts.active.clone(), channel));
    }
    let Some(picker) = state.picker.as_mut() else {
        return;
    };
    let mut open = true;
    let screen = ui.ctx().content_rect();
    let width = 345_f32.min((screen.width() - 10.).max(100.));
    let mut h = if channel { 322_f32 } else { 294_f32 };
    h = h.min((toggle.top() - screen.top() - 14.).max(139.));
    let popup = egui::Popup::from_response(&plus)
        .anchor(toggle.translate(vec2(38., 0.)))
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[])
        .gap(10.)
        .open_bool(&mut open)
        .width(width)
        .frame(
            egui::Frame::new()
                .fill(color("windowBg"))
                .corner_radius(8)
                .shadow(ui.visuals().popup_shadow),
        )
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let area = space(ui, h);
            picker.admin_grid(ui, app, area, inline)
        });
    if let Some(popup) = popup {
        if let Some(id) = popup.inner {
            if field.insert([id], opts, channel) {
                warn(app);
            }
            hit.request_focus();
            ui.ctx().request_repaint();
        }
        if ui.input(|i| {
            i.pointer.hover_pos().is_some_and(|p| {
                !popup.response.rect.expand(12.).contains(p) && !toggle.expand(12.).contains(p)
            })
        }) {
            open = false;
        }
    }
    if !open {
        state.picker = None;
        field.focus = true;
    }
}

#[test]
fn full_last_row_keeps_caret_on_the_right_edge() {
    let mut f = Field::default();
    for (count, rows, pos) in [
        (0, 1, (0, 0)),
        (13, 1, (13, 0)),
        (14, 1, (14, 0)),
        (15, 2, (1, 1)),
        (28, 2, (14, 1)),
    ] {
        f.initialize((1..=count).map(ReactionId::CustomEmoji).collect());
        assert_eq!(f.rows(14), rows);
        assert_eq!(f.caret(14), pos);
    }
    f.move_to(14, false);
    assert_eq!(f.caret(14), (0, 1));
}
