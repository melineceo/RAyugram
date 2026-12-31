//! In a regular window the timeline stays visible. The enlarged video uses
//! the same hide/show animation as the rest of the viewer chrome.
//! Stories have their own interaction state and never enter this timer.
use eframe::egui;
use std::time::Duration;

const WAIT: f64 = 1.1;
const HIDE: f64 = 0.6;
const SHOW: f64 = 0.2;

#[derive(Default)]
pub(super) struct Visibility {
    last: Option<f64>,
    animation: Option<Fade>,
    opacity: f32,
}

#[derive(Clone, Copy)]
struct Fade {
    start: f64,
    from: f32,
    show: bool,
}

impl Visibility {
    pub(super) fn opacity(&self) -> f32 {
        self.opacity
    }

    fn tick(&mut self, now: f64, active: bool, animate: bool) -> Option<f64> {
        if self.last.is_none_or(|last| last > now) {
            self.opacity = 1.;
            self.last = Some(now);
            self.animation = None;
        }
        if active {
            self.last = Some(now);
        }
        let hide_at = self.last.unwrap() + WAIT;
        let show = now < hide_at;
        let target = if show { 1. } else { 0. };
        if !animate || self.opacity == target {
            self.animation = None;
            self.opacity = target;
        } else {
            if self.animation.is_none_or(|a| a.show != show) {
                self.animation = Some(Fade {
                    from: self.opacity,
                    start: if show { now } else { hide_at },
                    show,
                });
            }
            let fade = self.animation.unwrap();
            let dt = (now - fade.start) / if show { SHOW } else { HIDE };
            if dt < 1. {
                self.opacity = fade.from + (target - fade.from) * dt.max(0.) as f32;
                return Some(1. / 60.);
            }
            self.opacity = target;
            self.animation = None;
        }
        show.then_some(hide_at - now)
    }

    pub(super) fn update(&mut self, ui: &egui::Ui, hold: bool) {
        let (now, moving) = ui.input(|i| {
            (
                i.time,
                i.pointer.delta() != egui::Vec2::ZERO
                    || i.pointer.any_down()
                    || i.pointer.any_released()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key { pressed: true, .. }
                                | egui::Event::PointerMoved(_)
                                | egui::Event::WindowFocused(true)
                                | egui::Event::MouseWheel { .. }
                        )
                    }),
            )
        });
        let animate = crate::ui::power::effective(ui.ctx()).interface;
        if let Some(delay) = self.tick(now, moving || hold, animate) {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(delay));
        }
    }

    pub(super) fn transport(&self, full: bool) -> f32 {
        if full { self.opacity } else { 1. }
    }
}

/// Leave the native player, the saved-file toast and the share dialog outside
/// the fade. Keep ids stable across the transition, including the menu anchor.
pub(super) fn paint<R>(ui: &mut egui::Ui, alpha: f32, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let before = ui.opacity();
    ui.multiply_opacity(alpha);
    let result = draw(ui);
    ui.set_opacity(before);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_events_reactivate_hidden_controls_and_keep_a_drag_visible() {
        let ctx = egui::Context::default();
        let mut state = Visibility::default();
        let origin = egui::pos2(100., 100.);
        let mut frame = |time, events| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| state.update(ui, false));
            output.textures_delta.clear();
            state.opacity()
        };
        assert_eq!(frame(0., vec![]), 1.);
        assert_eq!(frame(3., vec![]), 0.);
        frame(4., vec![egui::Event::PointerMoved(origin)]);
        assert_eq!(frame(4.3, vec![]), 1.);
        let down = |pressed| egui::Event::PointerButton {
            pos: origin,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(4.6, vec![down(true)]);
        assert_eq!(frame(9., vec![]), 1.);
        assert_eq!(frame(10., vec![down(false)]), 1.);
        assert_eq!(frame(12., vec![]), 0.);
    }

    #[test]
    fn only_enlarged_video_hides_the_timeline() {
        let mut controls = Visibility::default();
        assert_eq!(controls.tick(0., false, true), Some(WAIT));
        controls.tick(1.4, false, true);
        assert!((controls.opacity() - 0.5).abs() < 0.001);
        assert_eq!(controls.tick(1.71, false, true), None);
        assert_eq!(controls.opacity(), 0.);
        assert_eq!(controls.transport(true), 0.);
        assert_eq!(controls.transport(false), 1.);
        controls.tick(3., true, true);
        controls.tick(3.1, false, true);
        assert!((controls.opacity() - 0.5).abs() < 0.001);
        controls.tick(3.21, false, true);
        assert_eq!(controls.opacity(), 1.);
    }

    #[test]
    fn interrupted_fade_and_held_menu_do_not_blink() {
        let mut controls = Visibility::default();
        controls.tick(0., false, true);
        controls.tick(1.4, false, true);
        let partial = controls.opacity();
        controls.tick(1.45, true, true);
        assert_eq!(controls.opacity(), partial);
        for now in [1.75, 3., 10., 100.] {
            controls.tick(now, true, true);
            assert_eq!(controls.opacity(), 1.);
        }
        controls.tick(101., false, true);
        assert_eq!(controls.opacity(), 1.);
        controls.tick(101.2, false, false);
        assert_eq!(controls.opacity(), 0.);
        controls.tick(102., true, false);
        assert_eq!(controls.opacity(), 1.);
    }
}
