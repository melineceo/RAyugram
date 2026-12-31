//! The admin log follows an item while polling, even at the old bottom.
//! JumpDownButton is also needed when the entire list fits in one viewport.
use super::*;
use crate::ui::{chats, power};

#[derive(Default)]
pub(super) struct Position {
    previous: Option<f32>,
    slide: Option<Slide>,
    pub(super) target: Option<i64>,
    flash: Option<(i64, Instant)>,
}
struct Slide {
    time: Instant,
    from: f32,
    to: f32,
    cubic: bool,
}

impl Position {
    pub(super) fn scroll_to(&mut self, offset: f32, max: f32, height: f32, now: Instant) {
        let from = offset.max(max - height);
        self.slide = Some(Slide {
            time: now,
            from,
            to: max,
            cubic: from > offset,
        });
    }

    // InnerWidget::jumpToMessageInLog keeps an already visible item
    // stationary. A reply can point in either direction, even across several
    // pages. Only a bottom-button jump is limited to a viewport.
    pub(super) fn focus(
        &mut self,
        id: i64,
        top: f32,
        height: f32,
        viewport: f32,
        max: f32,
        now: Instant,
    ) {
        self.flash = Some((id, now));
        self.slide = None;
        let from = self.previous.unwrap_or(max);
        if top >= from && top + height <= from + viewport {
            return;
        }
        let to = (top - ((viewport - height) * 0.5).max(0.).floor()).clamp(0., max);
        if from != to {
            self.slide = Some(Slide {
                time: now,
                from,
                to,
                cubic: true,
            });
        }
    }

    pub(super) fn highlight(&mut self, ctx: &egui::Context) -> Option<(i64, f32)> {
        let (id, start) = self.flash?;
        let elapsed = start.elapsed().as_secs_f32();
        let animated = power::effective(ctx).interface;
        let until = if animated { 2.4 } else { 2. };
        if elapsed >= until {
            self.flash = None;
            return None;
        }
        if animated {
            ctx.request_repaint();
            Some((id, (elapsed / 0.4).min((2.4 - elapsed) / 2.)))
        } else {
            ctx.request_repaint_after(Duration::from_secs_f32(until - elapsed));
            Some((id, 1.))
        }
    }

    fn step(&mut self, now: Instant, duration: f32) -> Option<f32> {
        let slide = self.slide.as_ref()?;
        let t = if duration > 0. {
            (now.saturating_duration_since(slide.time).as_secs_f32() / duration).min(1.)
        } else {
            1.
        };
        let value = if slide.cubic {
            egui::emath::easing::cubic_out(t)
        } else {
            (1. - (t * std::f32::consts::PI).cos()) * 0.5
        };
        let result = egui::lerp(slide.from..=slide.to, value).round();
        if t >= 1. {
            self.slide = None;
        }
        Some(result)
    }

    pub(super) fn offset(
        &mut self,
        ui: &egui::Ui,
        changed: bool,
        anchor: Option<f32>,
        max: f32,
    ) -> Option<f32> {
        if self.previous.is_none() {
            return Some(max);
        }
        if changed {
            self.slide = None;
            return Some(anchor.unwrap_or(max).clamp(0., max));
        }
        if self.slide.is_some()
            && ui.input(|i| i.smooth_scroll_delta.y != 0. || i.pointer.any_pressed())
        {
            self.slide = None;
        }
        let y = self.step(Instant::now(), power::interface_duration(ui.ctx(), 0.24));
        if self.slide.is_some() {
            ui.ctx().request_repaint();
        }
        y
    }

    pub(super) fn viewed(
        &mut self,
        unread: &mut HashSet<i64>,
        visible: impl Iterator<Item = i64>,
        offset: f32,
        max: f32,
        changed: bool,
    ) {
        let previous = self.previous.replace(offset);
        if changed || unread.is_empty() || !previous.is_some_and(|y| offset > y) {
            return;
        }
        if offset >= max - 0.5 {
            unread.clear();
        } else {
            for id in visible {
                unread.remove(&id);
            }
        }
    }

    pub(super) fn button(
        &mut self,
        ui: &egui::Ui,
        area: Rect,
        id: Id,
        unread: &mut HashSet<i64>,
        y: f32,
        max: f32,
    ) {
        let show = !unread.is_empty() || y + 120. < max;
        if chats::jump_down::button(ui, area, id, show, unread.len()) {
            unread.clear();
            self.scroll_to(y, max, area.height(), Instant::now());
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn polling_and_prepending_preserve_pending_entries_and_only_scrolling_down_prunes_them() {
        let mut pos = Position::default();
        let mut unread = HashSet::from([1, 2, 3, 4, 5, 6]);
        pos.viewed(&mut unread, 1..=2, 0., 0., true);
        pos.viewed(&mut unread, 1..=2, 120., 306., true);
        pos.viewed(&mut unread, 1..=2, 60., 306., false);
        assert_eq!(unread.len(), 6);
        pos.viewed(&mut unread, 1..=2, 120., 306., false);
        assert_eq!(unread, HashSet::from([3, 4, 5, 6]));
        pos.viewed(&mut unread, 5..=6, 306., 306., false);
        assert!(unread.is_empty());
    }
    #[test]
    fn journal_reply_only_moves_if_needed_and_centers_outside_targets() {
        let mut pos = Position::default();
        let now = Instant::now();
        pos.previous = Some(1600.);
        pos.focus(41, 1640., 120., 400., 2000., now);
        assert_eq!(pos.flash, Some((41, now)));
        assert!(pos.slide.is_none());
        pos.focus(42, 250., 100., 400., 2000., now);
        assert_eq!(pos.step(now, 0.24), Some(1600.));
        assert_eq!(pos.step(now + Duration::from_millis(240), 0.24), Some(100.));
        pos.focus(43, 10., 180., 400., 2000., now);
        assert_eq!(pos.step(now, 0.), Some(0.));
        pos.focus(44, 2350., 50., 400., 2000., now);
        assert_eq!(pos.step(now, 0.), Some(2000.));
    }

    #[test]
    fn jump_travels_at_most_a_viewport_and_honors_disabled_motion() {
        let mut pos = Position::default();
        let t = Instant::now();
        pos.scroll_to(100., 400., 800., t);
        assert_eq!(pos.step(t + Duration::from_millis(120), 0.24), Some(250.));
        assert_eq!(pos.step(t + Duration::from_millis(240), 0.24), Some(400.));
        assert!(pos.slide.is_none());
        pos.scroll_to(5., 3000., 800., t);
        assert_eq!(pos.step(t, 0.24), Some(2200.));
        assert_eq!(pos.step(t + Duration::from_millis(120), 0.24), Some(2900.));
        assert_eq!(pos.step(t, 0.), Some(3000.));
        assert!(pos.slide.is_none());
    }
}
