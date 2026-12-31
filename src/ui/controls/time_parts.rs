//! Ui::ChooseTimeWidget shares the same TimePart fields between mute
//! durations and export limits. The latter hides the day column.
use crate::ui::{appearance, chats::plural_ru, theme::color};
use eframe::egui::{self, Align2, FontId, Rect, Stroke, vec2};

// The first digit outside the valid prefix is forwarded to the next field.
pub(in crate::ui) fn correct_part(text: &mut String, max: i32) -> Option<char> {
    text.retain(|ch| ch.is_ascii_digit());
    let mut value = 0;
    for (at, digit) in text.bytes().enumerate() {
        value = value * 10 + i32::from(digit - b'0');
        if value > max || at == 2 {
            text.truncate(at);
            return Some(digit as char);
        }
    }
    None
}

pub(in crate::ui) fn fields(ui: &mut egui::Ui, r: Rect, values: &mut [String]) -> i32 {
    debug_assert!(matches!(values.len(), 2 | 3));
    let skip = 3 - values.len();
    use egui::text::{CCursor, CCursorRange};
    let mut focus = None;
    let id = ui.scope_id().with("time-fields");
    let font = FontId::proportional(14.);
    let parts = [
        (31, 1, ["день", "дня", "дней"]),
        (23, 1, ["час", "часа", "часов"]),
        (59, 10, ["минута", "минуты", "минут"]),
    ];
    for (i, (limit, step, names)) in parts.into_iter().skip(skip).enumerate() {
        let width = ((r.width() - 48.) / values.len() as f32).floor();
        let field = Rect::from_min_size(
            r.min + vec2(29. + width * i as f32, 80.),
            vec2(width - 10., 30.),
        );
        let key = id.with(i);
        let focused = ui.memory(|m| m.has_focus(key)) && !egui::Popup::is_any_open(ui.ctx());
        if focused && skip == 1 {
            // The export box only commits when its Save button is activated.
            ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        }
        if focused
            && let Some(range) =
                egui::TextEdit::load_state(ui.ctx(), key).and_then(|s| s.cursor.char_range())
            && range.is_empty()
        {
            let at = range.primary.index.0;
            if i > 0
                && at == 0
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                })
            {
                values[i - 1].pop();
                focus = Some((i - 1, values[i - 1].len()));
            } else if i + 1 < values.len()
                && at == values[i].len()
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                })
            {
                focus = Some((i + 1, 0));
            }
        }
        let painter = ui.painter().clone();
        let part_width = |s: &str| {
            painter
                .layout_no_wrap(s.into(), font.clone(), color("windowFg"))
                .size()
                .x
        };
        let value = values[i].parse::<i32>().unwrap_or(0);
        let phrase = plural_ru(value, names[0], names[1], names[2]);
        let left = ((field.width() - part_width(&format!("{value} {phrase}"))) / 2.)
            .max(0.)
            .floor();
        let input = ui.place(
            field,
            egui::TextEdit::singleline(&mut values[i])
                .id(key)
                .font(font.clone())
                .char_limit(3)
                .desired_width(field.width() - left)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    left: left as i8,
                    top: 5,
                    bottom: 5,
                    right: 0,
                })),
        );
        // Escape dismisses the field's context menu, preserving the caret
        // for keyboard editing. egui clears focus before dispatching the key.
        let return_focus =
            egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&input))
                && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let edited = appearance::input_menu::show(&input, &mut values[i], 3);
        if return_focus {
            input.request_focus();
        }
        if let Some(c) = correct_part(&mut values[i], limit)
            && i + 1 < values.len()
        {
            values[i + 1].insert(0, c);
            focus = Some((i + 1, 1));
        }
        if input.hovered() && !egui::Popup::is_any_open(ui.ctx()) {
            let delta = ui.input_mut(|input| {
                let d: f32 = input
                    .events
                    .iter()
                    .filter_map(|ev| {
                        if let egui::Event::MouseWheel { delta, .. } = ev {
                            Some(delta.y)
                        } else {
                            None
                        }
                    })
                    .sum();
                if d != 0. {
                    input.smooth_scroll_delta.y = 0.;
                }
                d
            });
            if delta != 0.
                && let Ok(v) = values[i].parse::<i32>()
            {
                values[i] = (v + step * if delta > 0. { 1 } else { -1 })
                    .rem_euclid(limit + 1)
                    .to_string();
                ui.ctx().request_repaint();
            }
        }
        if edited || input.changed() {
            ui.ctx().request_repaint();
        }
        let n = values[i].parse::<i32>().unwrap_or(0);
        let suffix = plural_ru(n, names[0], names[1], names[2]);
        let origin = field.left_center() + vec2(left, 0.);
        let ink = color("windowSubTextFg");
        if values[i].is_empty() {
            ui.painter()
                .text(origin, Align2::LEFT_CENTER, "0", font.clone(), ink);
        }
        let advance = if values[i].is_empty() {
            part_width("0 ")
        } else {
            part_width(&format!("{} ", values[i]))
        };
        ui.painter().text(
            origin + vec2(advance, 0.),
            Align2::LEFT_CENTER,
            suffix,
            font.clone(),
            ink,
        );
        ui.painter().hline(
            field.x_range(),
            field.bottom(),
            Stroke::new(
                if input.has_focus() { 2. } else { 1. },
                color(if input.has_focus() {
                    "activeLineFg"
                } else {
                    "inputBorderFg"
                }),
            ),
        );
    }
    if let Some((i, at)) = focus {
        let key = id.with(i);
        ui.memory_mut(|m| m.request_focus(key));
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), key) {
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(at))));
            state.store(ui.ctx(), key);
        }
    }
    values
        .iter()
        .zip([86400, 3600, 60].into_iter().skip(skip))
        .map(|(part, units)| part.parse::<i32>().unwrap_or(0) * units)
        .sum()
}
