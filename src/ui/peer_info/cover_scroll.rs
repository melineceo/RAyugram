//! Info::SetupFlexibleRegularScroll and Info::Profile::TopBar.
//! Keep a constant reserve in the document and clip the moving rows below
//! the pinned header. A hidden button must not respond through the header.
use super::*;
use crate::ui::{power, scroll};

pub(super) const MAX: f32 = 236.;
const OWN_MAX: f32 = MAX - 52.;
const MIN: f32 = 56.;
const ACTIONS: f32 = 52. + 16.;
const STEP2: f32 = MAX - MIN;
const STEP1: f32 = STEP2 - ACTIONS;

fn height(y: f32) -> f32 {
    (MAX - y).clamp(MIN, MAX)
}
pub(super) fn progress(h: f32) -> f32 {
    ((h - MIN - ACTIONS) / STEP1).clamp(0., 1.)
}
pub(super) fn action_height(h: f32) -> f32 {
    (52. * (2. * h / (ACTIONS + MIN) - 1.).clamp(0., 1.)).floor()
}
#[cfg(test)]
fn photo(rect: Rect) -> Rect {
    photo_at(rect, progress(rect.height()))
}

pub(super) fn photo_at(rect: Rect, t: f32) -> Rect {
    let size = egui::lerp(20.0..=80., t).round();
    let x = ((rect.width() - size) * 0.5).floor();
    let y = egui::lerp(-20.0..=24., t).round();
    Rect::from_min_size(rect.min + vec2(x, y), Vec2::splat(size))
}

pub(super) struct Labels {
    pub width: f32,
    pub progress: f32,
    rect: Rect,
    left: f32,
}
impl Labels {
    pub(super) fn new(state: &State, rect: Rect) -> Self {
        let progress = if state.mine {
            ((rect.height() - MIN) / (OWN_MAX - MIN)).clamp(0., 1.)
        } else {
            progress(rect.height())
        };
        let left = if state.in_settings() || state.parent_profile.is_some() {
            60.
        } else {
            16.
        };
        let padding = egui::lerp(left..=44., progress).round();
        let right = (if state.mine { 88. } else { 48. } * (1. - progress)).round();
        Self {
            width: (rect.width() - padding - right).max(0.),
            progress,
            rect,
            left,
        }
    }
    pub(super) fn at(&self, width: f32, subtitle: bool) -> Pos2 {
        let center = ((self.rect.width() - width) * 0.5).floor();
        let top = if subtitle { 28.0..=134. } else { 8.0..=113. };
        self.rect.min
            + vec2(
                egui::lerp(self.left..=center, self.progress).round(),
                egui::lerp(top, self.progress).round(),
            )
    }
}

fn target(base: f32, distance: f32, maximum: f32) -> f32 {
    let plain = base + distance;
    let next = if distance > 0. {
        if base == 0. {
            STEP1
        } else if base == STEP1 {
            STEP2
        } else {
            plain
        }
    } else if distance < 0. && plain < STEP1 {
        0.
    } else if distance < 0. && plain < STEP2 {
        STEP1
    } else {
        plain
    };
    next.clamp(0., maximum)
}

fn own_target(base: f32, distance: f32, maximum: f32) -> f32 {
    let step = OWN_MAX - MIN;
    let plain = base + distance;
    let next = if base == 0. && distance > 0. {
        step
    } else if distance < 0. && plain < step {
        0.
    } else {
        plain
    };
    next.clamp(0., maximum)
}

#[derive(Default)]
pub(super) struct Scroll {
    initialized: bool,
    offset: f32,
    maximum: f32,
    motion: Option<Motion>,
    consume_tail: bool,
}

struct Motion {
    from: f32,
    to: f32,
    start: f64,
}

impl Scroll {
    fn update(&mut self, ui: &egui::Ui, viewport: Rect, own: bool) -> Option<f32> {
        let now = ui.input(|i| i.time);
        let hovered = ui.rect_contains_pointer(viewport) && ui.is_enabled();
        if ui.input(|i| i.pointer.any_pressed()) {
            self.motion = None;
        }
        if hovered {
            let mut wheel = Vec::new();
            let precise = ui.input(|i| {
                i.events.iter().any(|event| {
                    if let egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } = event
                    {
                        if *unit != egui::MouseWheelUnit::Line
                            || delta.y.abs() != 1.
                            || delta.x != 0.
                            || modifiers.any()
                        {
                            return true;
                        }
                        wheel.push(-delta.y);
                    }
                    false
                })
            });
            if precise {
                self.motion = None;
                self.consume_tail = false;
            } else if !wheel.is_empty() && self.maximum > 0. {
                let step = scroll::wheel_step(viewport.height());
                let base = self.motion.as_ref().map_or(self.offset, |m| m.to);
                let target = if own { own_target } else { target };
                let to = wheel
                    .into_iter()
                    .fold(base, |at, sign| target(at, sign * step, self.maximum));
                self.motion = Some(Motion {
                    from: self.offset,
                    to,
                    start: now,
                });
                self.consume_tail = true;
            }
            if self.consume_tail {
                // Egui smooths a single wheel event over several frames.
                // These later deltas must not move the page a second time.
                self.consume_tail = ui.input_mut(|i| {
                    i.smooth_scroll_delta.y = 0.;
                    i.is_scrolling()
                });
            }
        }
        let motion = self.motion.as_ref()?;
        let duration = power::interface_duration(ui.ctx(), 0.26);
        let t = if duration == 0. {
            1.
        } else {
            ((now - motion.start) as f32 / duration).clamp(0., 1.)
        };
        let y = egui::lerp(motion.from..=motion.to, 1. - (1. - t).powi(5)).round();
        if t >= 1. || motion.from == motion.to {
            self.motion = None;
        } else {
            ui.ctx().request_repaint();
        }
        Some(y.min(self.maximum))
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat: &Chat,
    available: f32,
    margin: f32,
    actions: &mut Vec<Action>,
) {
    let salt = ("profile-details", chat.id, app.peer_info.side);
    let mut state = std::mem::take(&mut app.peer_info.scroll);
    if !state.initialized {
        scroll::reset(ui, salt);
        state.initialized = true;
    }
    let regular = (available - margin).max(MIN);
    let viewport = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), available));
    let mine = app.peer_info.mine;
    let reserve = if mine { OWN_MAX } else { MAX };
    let forced = state.update(ui, viewport, mine);
    let extra = (state.maximum - forced.unwrap_or(state.offset)).clamp(0., margin);
    let mut area = scroll::vertical(ui, salt, false)
        .max_height(regular + extra)
        .min_scrolled_height(MIN)
        .auto_shrink([false, true]);
    if let Some(y) = forced {
        area = area.vertical_scroll_offset(y);
    }
    let output = area.show_viewport(ui, |ui, vp| {
        let y = vp.top().max(0.);
        let frame = Rect::from_min_size(
            ui.cursor().min + vec2(0., y),
            vec2(
                ui.available_width(),
                if mine {
                    (reserve - y).clamp(MIN, reserve)
                } else {
                    height(y)
                },
            ),
        );
        let mut clip = ui.clip_rect();
        clip.min.y = clip.min.y.max(frame.top());
        ui.set_clip_rect(clip.intersect(frame));
        ui.allocate_exact_size(vec2(frame.width(), reserve), Sense::hover());
        let info = app.peer_info.result.as_ref().and_then(|i| i.as_ref().ok());
        let overview = app
            .peer_info
            .overview
            .as_ref()
            .and_then(|i| i.as_ref().ok());
        cover(ui, app, chat, info, overview, frame, actions);
        clip.min.y = frame.bottom();
        ui.set_clip_rect(clip);
        details(ui, app, chat, actions);
        // Info::Layer extends to the lower window edge while the page can
        // still be scrolled. Keep the same maximum as the inset viewport.
        if extra > 0. {
            ui.add_space(extra);
        }
        frame.height()
    });
    state.offset = output.state.clamped_offset().y;
    state.maximum = (output.content_size.y - extra - regular).max(0.);
    if extra != (state.maximum - state.offset).clamp(0., margin) {
        ui.ctx().request_repaint();
    }
    scroll::overlay_with_top_inset(ui, &output, scroll::Kind::Dialogs, output.inner);
    app.peer_info.scroll = state;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_header_has_one_stop_and_no_action_bar() {
        let state = State {
            mine: true,
            ..Default::default()
        };
        let rect = Rect::from_min_size(pos2(284., 65.), vec2(392., OWN_MAX));
        let labels = Labels::new(&state, rect);
        assert_eq!(rect.bottom(), 249.);
        assert_eq!(photo_at(rect, labels.progress).center(), pos2(480., 129.));
        assert_eq!(labels.at(48., false), pos2(456., 178.));
        assert_eq!(own_target(0., 60., 780.), 128.);
        assert_eq!(own_target(128., 60., 780.), 188.);
        assert_eq!(own_target(128., -60., 780.), 0.);
        assert_eq!(own_target(0., 60., 45.), 45.);
    }

    #[test]
    fn header_stops_at_both_anchors_and_clips_to_available_content() {
        let limit = 550.;
        assert_eq!(target(0., 60., limit), 112.);
        assert_eq!(target(112., 60., limit), 180.);
        assert_eq!(target(180., 60., limit), 240.);
        assert_eq!(target(180., -60., limit), 112.);
        assert_eq!(target(112., -60., limit), 0.);
        assert_eq!(target(0., 60., 94.), 94.);
        assert_eq!(height(94.), 142.);
        assert_eq!(height(350.), 56.);
        assert_eq!(action_height(56.), 0.);
        assert_eq!(action_height(124.), 52.);
    }

    #[test]
    fn profile_title_and_userpic_follow_the_same_progress() {
        let rect = |h| Rect::from_min_size(pos2(284., 65.), vec2(392., h));
        let state = State::default();
        let expanded = Labels::new(&state, rect(236.));
        assert_eq!(photo(rect(236.)).center(), pos2(480., 129.));
        assert_eq!(expanded.at(48., false), pos2(456., 178.));
        let bot = Labels::new(&state, rect(210.));
        assert_eq!(
            photo(rect(210.)),
            Rect::from_min_max(pos2(447., 79.), pos2(513., 145.))
        );
        assert_eq!(bot.at(102., false), pos2(399., 154.));
        let partial = Labels::new(&state, rect(142.));
        assert_eq!(partial.at(48., false), pos2(325., 90.));
        assert_eq!(partial.at(96., true), pos2(321., 110.));
        assert_eq!(photo(rect(142.)).bottom(), 82.);
        let collapsed = Labels::new(&state, rect(56.));
        assert_eq!(collapsed.at(48., false), pos2(300., 73.));
        assert_eq!(collapsed.at(96., true), pos2(300., 93.));
    }
}
