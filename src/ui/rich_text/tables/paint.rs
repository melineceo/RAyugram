use super::*;
use egui::{CornerRadius, Sense, StrokeKind};
impl Layout {
    pub(in crate::ui) fn paint(&self, ui: &egui::Ui, at: Pos2, outgoing: bool) {
        let viewport = self.visible.translate(at.to_vec2());
        let scroll = self.overflow();
        if scroll > 0. {
            self.bar(ui, viewport, scroll);
        }
        if !ui.is_rect_visible(viewport) {
            return;
        }
        let root = at + self.shift();
        let grid = &self.grid;
        let whole = Rect::from_min_size(root, grid.size);
        let p = ui.painter_at(viewport);
        let ink = palette_color(if self.selected {
            "msgOutReplyBarSelColor"
        } else {
            "msgOutReplyBarColor"
        });
        let (mut fg, mut bg) = if outgoing {
            (ink.gamma_multiply(0.36), ink.gamma_multiply(0.12))
        } else {
            (
                palette_color("inputBorderFg"),
                palette_color("windowBgOver"),
            )
        };
        if self.selected && !outgoing {
            let overlay = palette_color("msgSelectOverlay");
            fg = fg.blend(overlay);
            bg = bg.blend(overlay);
        }
        let radius = (self.scale * 6.).round() as u8;
        let stroke = Stroke::new(1., fg);
        let inside = whole.shrink(if grid.border { 1. } else { 0. });
        for cell in &grid.cells {
            let r = cell.outer.translate(root.to_vec2());
            if !p.clip_rect().intersects(r.expand(1.)) {
                continue;
            }
            if cell.header {
                let outside = |point: Pos2| {
                    if r.contains(point) {
                        radius.saturating_sub(u8::from(grid.border))
                    } else {
                        0
                    }
                };
                p.rect_filled(
                    r,
                    CornerRadius {
                        nw: outside(inside.left_top()),
                        ne: outside(inside.right_top()),
                        sw: outside(inside.left_bottom()),
                        se: outside(inside.right_bottom()),
                    },
                    bg,
                );
            }
            if grid.border {
                if r.top() > inside.top() {
                    p.hline(r.left() - 1. ..=r.right(), r.top() - 0.5, stroke);
                }
                if r.left() > inside.left() {
                    p.vline(r.left() - 0.5, r.top() - 1. ..=r.bottom(), stroke);
                }
            }
        }
        if grid.border {
            p.rect_stroke(whole, radius, stroke, StrokeKind::Inside);
        }
    }
    /// iv_markdown_article_paint.cpp paints selectOverlay over the
    /// completed table, including borders, text and inline emoji.
    pub(in crate::ui::rich_text) fn paint_selection(
        &self,
        ui: &egui::Ui,
        at: Pos2,
        selection: &CCursorRange,
    ) {
        let visible = self.visible.translate(at.to_vec2());
        if self.covered_by(selection) && ui.is_rect_visible(visible) {
            let bounds = Rect::from_min_size(at + self.shift(), self.grid.size);
            ui.painter_at(visible).rect_filled(
                bounds,
                (self.scale * 6.).round() as u8,
                palette_color("msgSelectOverlay"),
            );
        }
    }
    fn bar(&self, ui: &egui::Ui, r: Rect, max: f32) {
        let height = (10. * self.scale).round();
        let track = Rect::from_min_size(
            r.left_bottom() + vec2(0., (3. * self.scale).round()),
            vec2(r.width(), height),
        );
        if !ui.is_rect_visible(track.union(r)) {
            return;
        }
        let thumb = (track.width() * r.width() / self.grid.size.x)
            .round()
            .max(20. * self.scale)
            .min(track.width());
        let travel = track.width() - thumb;
        if travel <= 0. {
            return;
        }
        let left = track.left() + travel * self.scroll / max;
        let knob = Rect::from_min_size(pos2(left, track.top()), vec2(thumb, height));
        let response = ui.interact(track, self.id.with("scroll"), Sense::click_and_drag());
        let mut value = self.scroll;
        if (response.clicked() || response.dragged())
            && let Some(at) = response.interact_pointer_pos()
        {
            let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
            if knob.contains(start) && response.drag_started() {
                ui.data_mut(|d| d.insert_temp(response.id, start.x - left));
            }
            let offset = if response.clicked() {
                thumb / 2.
            } else {
                ui.data(|d| d.get_temp::<f32>(response.id))
                    .unwrap_or(thumb / 2.)
            };
            value = (at.x - track.left() - offset) * max / travel;
        } else if ui.rect_contains_pointer(r.union(track)) {
            let delta = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.x));
            value -= delta;
        }
        value = value.clamp(0., max);
        if value != self.scroll {
            ui.data_mut(|d| d.insert_temp(self.id, value));
            ui.ctx().request_repaint();
        }
        let p = ui.painter();
        let fg = palette_color("windowSubTextFg");
        p.rect_filled(track, 5., fg.gamma_multiply(0.14));
        p.rect_filled(
            knob,
            5.,
            fg.gamma_multiply(if response.hovered() || response.dragged() {
                0.86
            } else {
                0.55
            }),
        );
        let width = (self.scale * 3.).round();
        for (x, visible) in [
            (r.left(), self.scroll > 0.),
            (r.right() - width, self.scroll < max),
        ] {
            if visible {
                p.rect_filled(
                    Rect::from_min_size(pos2(x, r.top()), vec2(width, r.height())),
                    0.,
                    fg.gamma_multiply(0.45),
                );
            }
        }
    }
}
