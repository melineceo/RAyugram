//! Bounded five-row VerticalDrumPicker shared by date and duration dialogs.
use super::{power, theme::color};
use eframe::egui::{self, FontId, Key, Rect, Sense, pos2, vec2};
use std::sync::Arc;
pub(super) const STEP: f32 = 40.;
pub(super) fn key_delta(ui: &egui::Ui) -> i32 {
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    ..
                } = event
                else {
                    return None;
                };
                Some(match key {
                    Key::ArrowUp | Key::ArrowLeft => -1,
                    Key::ArrowDown | Key::ArrowRight => 1,
                    Key::PageUp if !repeat => -5,
                    Key::PageDown if !repeat => 5,
                    _ => 0,
                })
            })
            .sum()
    })
}

#[derive(Clone, Copy, Default)]
struct Motion {
    position: f32,
    last_pixel: Option<f64>,
    frame: u64,
}

pub(super) fn drum(
    ui: &mut egui::Ui,
    bounds: Rect,
    salt: &str,
    selected: i32,
    range: std::ops::RangeInclusive<i32>,
    key_delta: i32,
    label: impl Fn(i32) -> String,
) -> i32 {
    let id = ui.scope_id().with(salt);
    let hit = ui.interact(bounds, id, Sense::click_and_drag());
    let (first, last) = (*range.start(), *range.end());
    let mut index = selected.clamp(first, last);
    let frame = ui.ctx().cumulative_frame_nr();
    let old = ui
        .data(|d| d.get_temp::<Motion>(id))
        .filter(|m| m.position.round() as i32 == index && frame.saturating_sub(m.frame) <= 1);
    let mut motion = old.unwrap_or(Motion {
        frame,
        position: index as f32,
        last_pixel: None,
    });
    let now = ui.input(|i| i.time);
    let mut jump = key_delta;
    let mut following = false;
    if hit.drag_started() {
        motion.position = index as f32;
        motion.last_pixel = None;
    }
    if hit.dragged() || hit.drag_stopped() {
        motion.position -= hit.drag_motion().y / STEP;
        following = hit.dragged();
    } else if (hit.clicked() || hit.secondary_clicked())
        && let Some(p) = hit.interact_pointer_pos()
    {
        jump += ((p.y - bounds.top()) / STEP).floor() as i32 - 2;
    }
    if hit.hovered() {
        ui.input_mut(|i| {
            for e in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = e {
                    match unit {
                        egui::MouseWheelUnit::Line => jump -= delta.y.round() as i32,
                        egui::MouseWheelUnit::Page => jump -= 5 * delta.y.signum() as i32,
                        egui::MouseWheelUnit::Point => {
                            motion.position -= delta.y / STEP;
                            motion.last_pixel = Some(now);
                        }
                    }
                }
            }
            i.smooth_scroll_delta.y = 0.;
        });
    }
    if jump != 0 || !ui.is_enabled() {
        motion.position = (index + if ui.is_enabled() { jump } else { 0 }) as f32;
        motion.last_pixel = None;
    }
    if motion.last_pixel.is_some_and(|t| now - t < 0.12) {
        following = true;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(125));
    } else {
        motion.last_pixel = None;
    }
    motion.position = motion.position.clamp(first as f32, last as f32);
    index = motion.position.round() as i32;
    if !following {
        motion.position = index as f32;
    }
    motion.frame = frame;
    ui.data_mut(|d| d.insert_temp(id, motion));
    let duration = if following || old.is_none() {
        0.
    } else {
        power::interface_duration(ui.ctx(), 0.15)
    };
    let visual = ui
        .ctx()
        .animate_value_with_time(id.with("position"), motion.position, duration)
        .clamp(first as f32, last as f32);
    let painter = ui.painter_at(bounds);
    for n in (visual.floor() as i32 - 2).max(first)..=(visual.ceil() as i32 + 2).min(last) {
        let dy = (n as f32 - visual) * STEP;
        let distance = (dy / (bounds.height() / 2.)).abs();
        if distance >= 1. {
            continue;
        }
        let fg = color("windowFg").gamma_multiply(1. - distance);
        let mut text = super::theme::pixel_text(
            painter.layout_no_wrap(label(n), FontId::proportional(14.), fg),
        );
        let center = text.rect.center().to_vec2();
        let scale = 1. - 0.8 * distance.powi(3);
        if scale < 0.999 {
            // Compress the glyphs around the baseline of each row, not its width.
            for row in &mut Arc::make_mut(&mut text).rows {
                for vertex in &mut Arc::make_mut(&mut row.row).visuals.mesh.vertices {
                    vertex.pos.y = center.y + (vertex.pos.y - center.y) * scale;
                }
            }
        }
        painter.galley(bounds.center() + vec2(0., dy) - center, text, fg);
    }
    index
}

pub(super) fn lines(ui: &egui::Ui, rect: Rect) {
    for shift in [-20., 20.] {
        let p = pos2(rect.left(), rect.center().y + shift);
        ui.painter().rect_filled(
            Rect::from_min_size(p, vec2(rect.width(), 2.)),
            0.,
            color("activeLineFg"),
        );
    }
}
