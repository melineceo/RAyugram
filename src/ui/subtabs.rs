//! AyuGram ui/controls/sub_tabs.cpp and ui/effects/credits.style.
//! Story albums and gift collections share the same scroller.
use super::{assets, power, theme::color};
use eframe::egui::{self, Rect, Ui, pos2, vec2};

#[derive(Clone, Copy, Default)]
pub(super) struct Scroll {
    offset: f32,
    motion: Option<(f64, f32, f32)>,
}

impl Scroll {
    fn sample(&mut self, now: f64, animations: bool) -> bool {
        let Some((start, from, to)) = self.motion else {
            return false;
        };
        let t = ((now - start) / 0.150).clamp(0., 1.) as f32;
        if t >= 1. || !animations {
            self.motion = None;
            self.offset = to;
            return false;
        }
        self.offset = from + (to - from) * (1. - (t - 1.).powi(2)).sqrt();
        true
    }

    fn reveal_at(&mut self, view: Rect, tab: Rect, excess: f32, now: f64) {
        let inset = (view.width() / 8.)
            .min((view.width() - tab.width()) * 0.5)
            .max(0.)
            .floor();
        if tab.right() + inset > view.right() || tab.left() < view.left() + inset {
            let dest = (self.offset + tab.center().x - view.center().x)
                .round()
                .clamp(0., excess);
            self.motion = Some((now, self.offset, dest));
        }
    }

    pub(super) fn reveal(&mut self, ui: &Ui, view: Rect, tab: Rect, excess: f32) {
        if excess <= 0. {
            return;
        }
        self.reveal_at(view, tab, excess, ui.input(|i| i.time));
        ui.ctx().request_repaint();
    }

    pub(super) fn drag(&mut self, hit: &egui::Response, excess: f32) {
        if hit.dragged_by(egui::PointerButton::Primary) {
            self.offset = (self.offset - hit.drag_delta().x).clamp(0., excess);
            self.motion = None;
        }
    }

    pub(super) fn layout(&mut self, ui: &Ui, hover: &egui::Response, total: f32) -> (f32, f32) {
        let view = hover.rect;
        let excess = (total - view.width()).max(0.);
        if self.sample(ui.input(|i| i.time), power::effective(ui.ctx()).interface) {
            ui.ctx().request_repaint();
        }
        if excess > 0. && hover.contains_pointer() {
            let moved = ui.input_mut(|i| {
                let d = i.smooth_scroll_delta;
                if (d.y > 0. && self.offset > 0.) || (d.y < 0. && self.offset < excess) {
                    i.smooth_scroll_delta.y = 0.;
                    d.x + d.y
                } else {
                    d.x
                }
            });
            if moved != 0. {
                self.offset -= moved;
                self.motion = None;
            }
        }
        self.offset = self.offset.clamp(0., excess);
        (
            view.left() + 20. + ((view.width() - total) * 0.5).max(0.).floor()
                - self.offset.round(),
            excess,
        )
    }

    pub(super) fn fade(self, ui: &Ui, bounds: Rect, excess: f32) {
        if excess > 0. {
            fade(ui, bounds, self.offset, excess, color("boxDividerBg"));
        }
    }
}

pub(super) fn fade(ui: &Ui, bounds: Rect, offset: f32, max: f32, ink: egui::Color32) {
    let mask = assets::load_adaptive_mask(
        ui.ctx(),
        "emoji-suggestions-fade",
        [
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/fade_horizontal.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/fade_horizontal@2x.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/fade_horizontal@3x.png"
            ),
        ],
    );
    let w = mask.size_vec2().x / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    for (left, amount) in [(true, offset), (false, max - offset)] {
        if amount <= 0. {
            continue;
        }
        let (x, a, b) = if left {
            (bounds.left(), 1., 0.)
        } else {
            (bounds.right() - w, 0., 1.)
        };
        let uv = Rect::from_min_max(pos2(a, 0.), pos2(b, 1.));
        let area = Rect::from_min_size(pos2(x, bounds.top()), vec2(w, bounds.height()));
        ui.painter_at(bounds).image(
            mask.id(),
            area,
            uv,
            ink.gamma_multiply((amount / (w * 0.5)).min(1.)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_only_near_the_edge_and_respect_motion_preferences() {
        let view = Rect::from_min_size(pos2(284., 121.), vec2(392., 38.));
        let tab = |x| Rect::from_center_size(pos2(x, 140.), vec2(98., 22.));
        let mut state = Scroll::default();
        state.reveal_at(view, tab(470.), 299., 1.);
        assert!(state.motion.is_none());
        state.reveal_at(view, tab(590.), 299., 2.);
        assert!(state.sample(2.075, true));
        assert!((94.0..97.).contains(&state.offset));
        assert!(!state.sample(2.16, true));
        assert_eq!(state.offset, 110.);
        state.reveal_at(view, tab(317.), 299., 3.);
        assert!(!state.sample(3.001, false));
        assert_eq!(state.offset, 0.);
    }
}
