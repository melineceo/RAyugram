//! HistoryWidget::animatedScrollToY. On a long jump only the final screen
//! moves. Follow the destination if content above it changes during the slide.
use eframe::egui::{self, Id};
use std::f32::consts::PI;

const DURATION: f64 = 0.240;

#[derive(Clone, Copy, Default)]
pub(super) struct Slide {
    target: i32,
    start: f64,
    delta: f32,
    to: f32,
}

impl Slide {
    pub(super) fn mark(app: &crate::app::RAyugramApp, chat: i64, target: i32) {
        // Only animate for a target in this history that was already loaded.
        // A server response replaces the page and has no common scroll origin.
        let key = Id::unique(("history-target-message", chat));
        app.context.data_mut(|data| {
            if data.get_temp::<i32>(key) == Some(target) {
                data.insert_temp(key.with("slide"), target);
            }
        });
    }

    fn new(target: i32, start: f64, from: f32, to: f32, viewport: f32) -> Self {
        Self {
            target,
            start,
            delta: (from - to).clamp(-viewport, viewport),
            to,
        }
    }

    pub(super) fn offset(self, time: f64) -> f32 {
        let t = ((time - self.start) / DURATION).clamp(0., 1.) as f32;
        (self.to + self.delta * (1. + (t * PI).cos()) * 0.5).round()
    }

    pub(super) fn begin(ui: &egui::Ui, id: Id, replace: bool, now: f64) -> Option<Self> {
        let slide = ui.data_mut(|data| data.remove_temp::<Self>(id))?;
        let interrupted = now > slide.start
            && ui.input(|i| {
                i.pointer.any_pressed()
                    || i.smooth_scroll_delta.y != 0.
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
            });
        (!replace && !interrupted).then_some(slide)
    }

    pub(super) fn target(self) -> i32 {
        self.target
    }

    pub(super) fn schedule(ui: &egui::Ui, id: Id, target: i32, from: f32, to: f32, height: f32) {
        let slide = Self::new(target, ui.input(|i| i.time), from, to, height);
        ui.data_mut(|data| data.insert_temp(id, slide));
        ui.ctx().request_repaint();
    }

    pub(super) fn follow(mut self, ui: &egui::Ui, id: Id, to: f32, now: f64) {
        self.to = to;
        if now - self.start < DURATION && self.delta != 0. {
            ui.data_mut(|data| data.insert_temp(id, self));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_return_stops_on_wheel_input_a_new_jump_or_a_missing_destination() {
        let ctx = egui::Context::default();
        let key = Id::unique("reply-slide-test");
        let input = egui::RawInput {
            events: vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., 50.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let set = || ui.data_mut(|d| d.insert_temp(key, Slide::new(9, 1., 50., 130., 100.)));
            set();
            assert!(Slide::begin(ui, key, false, 1.05).is_none());
            set();
            assert!(Slide::begin(ui, key, true, 1.).is_none());
            set();
            assert_eq!(Slide::begin(ui, key, false, 1.).unwrap().target(), 9);
            assert!(Slide::begin(ui, key, false, 1.).is_none());
        });
        output.textures_delta.clear();
    }

    #[test]
    fn reply_return_scroll_matches_the_history_widget_curve_in_both_directions() {
        let up = Slide::new(1, 0., 2000., 300., 700.);
        assert_eq!(up.offset(0.), 1000.);
        assert_eq!(up.offset(0.06), 897.);
        assert_eq!(up.offset(0.12), 650.);
        assert_eq!(up.offset(0.24), 300.);
        let mut down = Slide::new(4, 1., 120., 350., 700.);
        assert_eq!(down.offset(1.), 120.);
        down.to += 50.;
        assert_eq!(down.offset(1.12), 285.);
        assert_eq!(down.offset(1.24), 400.);
        assert_eq!(Slide::new(5, 0., 5., 2400., 700.).offset(0.), 1700.);
    }
}
