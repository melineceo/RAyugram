//! HistoryView::Document voice bars. Resample by peak so narrow bubbles
//! retain brief consonants, using the real waveform maximum for scaling.
use super::{palette_color as color, player::Action, waveform_at};
use eframe::egui::{self, Rect, Sense, Vec2, pos2};

pub(super) fn paint(
    painter: &egui::Painter,
    data: &[u8],
    wave: Rect,
    outgoing: bool,
    progress: f32,
    hover: Option<f32>,
) {
    let on = color(if outgoing {
        "msgWaveformOutActive"
    } else {
        "msgWaveformInActive"
    });
    let off = color(if outgoing {
        "msgWaveformOutInactive"
    } else {
        "msgWaveformInInactive"
    });
    let active = (wave.width() * progress)
        .round()
        .clamp(0., wave.width().max(0.));
    let hover = hover.map_or(active, |x| (wave.width() * x).round());
    let selected = active.min(hover)..active.max(hover);
    let count = (data.len() * 8 / 5).min(1638);
    let samples = if count == 0 { 100 } else { count };
    let val = |i| (waveform_at(data, i) * 31.).round() as usize;
    let scale = (0..count).map(val).max().unwrap_or(0) + 1;
    let bars = ((wave.width() / 3.).floor().max(0.) as usize).min(samples);
    for i in 0..bars {
        let lo = (i * samples + bars / 2) / bars;
        let hi = ((i + 1) * samples + bars / 2) / bars;
        let peak = (lo..hi).map(val).max().unwrap_or(0);
        let delta = ((peak * 14 + scale / 2) / scale) as f32;
        let left = wave.left() + 3. * i as f32;
        let top = wave.top() + 1. + (17. - delta) * 0.5;
        let bar = Rect::from_min_size(pos2(left, top), Vec2::new(2., 3. + delta));
        let edge = wave.left() + active;
        if bar.left() < edge {
            painter.rect_filled(bar.with_max_x(bar.right().min(edge)), 0., on);
        }
        if bar.right() > edge {
            painter.rect_filled(bar.with_min_x(bar.left().max(edge)), 0., off);
        }
        let mark = bar
            .with_min_x(bar.left().max(wave.left() + selected.start))
            .with_max_x(bar.right().min(wave.left() + selected.end));
        if mark.is_positive() {
            painter.rect_filled(mark, 0., on.gamma_multiply(0.30));
        }
    }
}

/// Only an active or paused note can be scrubbed. The first click on a
/// closed waveform still starts playback from the beginning.
pub(super) fn interact(
    ui: &egui::Ui,
    wave: Rect,
    id: egui::Id,
) -> (Option<f32>, Option<Action>, bool) {
    if !wave.is_positive() {
        return (None, None, false);
    }
    let hit = ui
        .interact(wave, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let ratio = |x: f32| ((x - wave.left()) / wave.width()).clamp(0., 1.);
    let over = hit.hover_pos().map(|p| ratio(p.x));
    let event = hit.interact_pointer_pos().and_then(|p| {
        let at = ratio(p.x);
        if hit.clicked() || hit.drag_stopped_by(egui::PointerButton::Primary) {
            Some(Action::Seek(at))
        } else if hit.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            Some(Action::Preview(at))
        } else {
            None
        }
    });
    (
        over,
        event,
        hit.is_pointer_button_down_on() || hit.clicked() || hit.dragged() || hit.drag_stopped(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput};
    #[test]
    fn scrub_clamps_after_leaving_wave_and_secondary_never_seeks() {
        let ctx = Context::default();
        let frame = |events| {
            let mut event = None;
            let mut labels = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let area = Rect::from_min_size(pos2(50., 30.), Vec2::new(200., 20.));
                    event = interact(ui, area, egui::Id::unique("wave")).1;
                },
            );
            labels.textures_delta.clear();
            event
        };
        let at = pos2(100., 42.);
        let mouse = |pos, button, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        frame(vec![]);
        for down in [true, false] {
            assert!(frame(mouse(at, PointerButton::Secondary, down)).is_none());
        }
        assert!(
            matches!(frame(mouse(at,PointerButton::Primary,true)), Some(Action::Preview(x)) if x==0.25)
        );
        assert!(
            matches!(frame(vec![Event::PointerMoved(pos2(190.,42.))]), Some(Action::Preview(x)) if (x-0.7).abs()<0.001)
        );
        assert!(
            matches!(frame(mouse(pos2(350.,80.),PointerButton::Primary,false)),Some(Action::Seek(x)) if x==1.)
        );
    }
}
