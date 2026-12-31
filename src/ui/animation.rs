use eframe::egui::{Context, Rect, Vec2};
use std::time::{Duration, Instant};

use crate::ui::style::metrics;

/// `ui/basic.style: slideDuration` — the arriving layer of a panel slide.
const ANIMATION_DURATION: Duration = Duration::from_millis(metrics::SLIDE_DURATION_MS);
/// Upstream animations are driven by a 60Hz ticker.
const FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// `night/colors.tdesktop-theme: slideFadeOutBg: #0000003c` (alpha 0x3c).
const MAX_OVERLAY_ALPHA: u8 = 0x3c;

#[derive(Clone, Copy, Debug)]
struct Transition {
    from: f32,
    to: f32,
    started_at: Instant,
}

#[derive(Clone, Debug)]
pub struct PanelAnimation {
    progress: f32,
    target_visible: bool,
    transition: Option<Transition>,
}

impl PanelAnimation {
    pub const fn new() -> Self {
        Self {
            progress: 0.0,
            target_visible: false,
            transition: None,
        }
    }

    pub fn set_visible(&mut self, visible: bool, now: Instant) {
        self.advance(now);
        if self.target_visible == visible {
            return;
        }

        self.target_visible = visible;
        let to = if visible { 1.0 } else { 0.0 };
        if self.progress == to {
            self.transition = None;
            return;
        }

        self.transition = Some(Transition {
            from: self.progress,
            to,
            started_at: now,
        });
    }

    pub fn update(&mut self, ctx: &Context, now: Instant) {
        if !crate::ui::power::effective(ctx).interface {
            self.progress = if self.target_visible { 1. } else { 0. };
            self.transition = None;
            return;
        }
        self.advance(now);
        if let Some(transition) = self.transition {
            let elapsed = now.saturating_duration_since(transition.started_at);
            let remaining = ANIMATION_DURATION.saturating_sub(elapsed);
            ctx.request_repaint_after(FRAME_INTERVAL.min(remaining));
        }
    }

    pub const fn is_visible(&self) -> bool {
        self.target_visible || self.progress > 0.0
    }

    pub const fn progress(&self) -> f32 {
        self.progress
    }

    pub fn overlay_alpha(&self) -> u8 {
        (self.progress() * MAX_OVERLAY_ALPHA as f32).round() as u8
    }

    pub fn slide_x(&self, width: f32) -> f32 {
        (self.progress - 1.0) * width
    }

    pub fn rect_for(&self, rect: Rect) -> Rect {
        rect.translate(Vec2::new(self.slide_x(rect.width()), 0.0))
    }

    fn advance(&mut self, now: Instant) {
        let Some(transition) = self.transition else {
            return;
        };

        let elapsed = now.saturating_duration_since(transition.started_at);
        if elapsed >= ANIMATION_DURATION {
            self.progress = transition.to;
            self.transition = None;
            return;
        }

        let dt = (elapsed.as_secs_f32() / ANIMATION_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        self.progress = transition.from + ease_out_circ(transition.to - transition.from, dt);
    }
}

impl Default for PanelAnimation {
    fn default() -> Self {
        Self::new()
    }
}

fn ease_out_circ(delta: f32, dt: f32) -> f32 {
    let t = dt - 1.0;
    delta * (1.0 - t * t).sqrt()
}
