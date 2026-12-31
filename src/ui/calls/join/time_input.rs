//! Call-specific gestures of Ui::TimeInput and Ui::TimePart.
use super::*;
use crate::ui::{appearance::input_menu, controls::time_parts::correct_part};
use egui::{
    Id, Key, Pos2, TextEdit,
    text::{CCursor, CCursorRange},
};

#[derive(Default)]
pub(super) struct Editor {
    undo: [input_menu::History; 2],
    pub last_valid: Option<i32>,
}

pub(super) fn wheel(ui: &egui::Ui, rect: Rect) -> i32 {
    if !ui.rect_contains_pointer(rect) || egui::Popup::is_any_open(ui.ctx()) {
        return 0;
    }
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|ev| match ev {
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta,
                    ..
                } if delta.y.abs() == 1. => Some(delta.y as i32),
                _ => None,
            })
            .sum()
    })
}

fn focus_at(ui: &egui::Ui, id: Id, offset: usize) {
    ui.memory_mut(|m| m.request_focus(id));
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(offset))));
        state.store(ui.ctx(), id);
    }
}

impl Editor {
    pub(super) fn fields(
        &mut self,
        ui: &mut egui::Ui,
        p: Pos2,
        hour: &mut String,
        minute: &mut String,
        focus: bool,
    ) -> (bool, bool) {
        let ids = [0usize, 1].map(|num| ui.scope_id().with(("time", num)));
        let mut next = focus.then(|| {
            if hour.is_empty() {
                (0, 0)
            } else {
                (1, minute.len())
            }
        });
        let mut submit = false;
        let popup = egui::Popup::is_any_open(ui.ctx());
        let current = ui.memory(|m| m.focused());
        if !popup && let Some(num) = ids.iter().position(|id| Some(*id) == current) {
            let at = TextEdit::load_state(ui.ctx(), ids[num])
                .and_then(|s| s.cursor.char_range())
                .filter(|r| r.is_empty())
                .map(|r| r.primary.index.0);
            let enter = ui.input_mut(|i| {
                let fresh = i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: Key::Enter,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                });
                i.consume_key(egui::Modifiers::NONE, Key::Enter) && fresh
            });
            if enter {
                if num == 0 && !hour.is_empty() {
                    next = Some((1, minute.len()));
                } else if num == 1 && !minute.is_empty() {
                    if hour.is_empty() {
                        next = Some((0, 0));
                    } else {
                        submit = true;
                    }
                }
            } else if num == 1 && at == Some(0) {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
                    hour.pop();
                    next = Some((0, hour.len()));
                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)) {
                    next = Some((0, hour.len()));
                }
            } else if num == 0
                && at == Some(hour.len())
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowRight))
            {
                next = Some((1, 0));
            }
        }
        let mut carry = None;
        for (num, buf) in [hour, minute].into_iter().enumerate() {
            let max = if num == 0 { 23 } else { 59 };
            let area =
                Rect::from_center_size(p + vec2(262. + num as f32 * 30., 93.), vec2(26., 29.));
            let steps = wheel(ui, area);
            if steps != 0
                && let Ok(value) = buf.parse::<i32>()
            {
                let step = if num == 0 { 1 } else { 10 };
                *buf = (value + steps * step).rem_euclid(max + 1).to_string();
            }
            if let Some(c) = carry.take() {
                buf.insert(0, c);
                correct_part(buf, max);
                next = Some((1, 1));
            }
            let hit = ui.put(
                area,
                TextEdit::singleline(buf)
                    .id(ids[num])
                    .char_limit(4)
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.))
                    .align(Align2::CENTER_CENTER)
                    .text_color(color("windowFg")),
            );
            let changed = self.undo[num].field(&hit, buf, 4, false);
            if changed || hit.changed() {
                carry = correct_part(buf, max);
            }
        }
        if let Some((num, at)) = next {
            focus_at(ui, ids[num], at);
        }
        let focused = ui.memory(|m| ids.iter().any(|id| m.has_focus(*id)));
        (focused, submit)
    }
}
