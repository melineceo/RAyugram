//! Locked, circular crop shared by the photo and movie profile editors.
//! editor/editor_crop.cpp keeps the corner opposite a dragged handle fixed.
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

pub(in crate::ui) mod backdrop;

pub(in crate::ui) fn centered(size: Vec2) -> Rect {
    let scaled = Vec2::splat(size.min_elem()) / size;
    Rect::from_center_size(pos2(0.5, 0.5), scaled)
}

#[derive(Clone, Copy)]
struct Drag {
    start: Pos2,
    rect: Rect,
    corner: Vec2,
}

impl Drag {
    fn new(start: Pos2, rect: Rect) -> Self {
        let half = rect.size().min_elem() * 0.5;
        let d = start - rect.center();
        let corner = if d.x.abs().min(d.y.abs()) >= (half - 10.).max(half * 0.5) {
            vec2(d.x.signum(), d.y.signum())
        } else {
            Vec2::ZERO
        };
        Self {
            start,
            rect,
            corner,
        }
    }
    fn apply(self, pos: Pos2, bounds: Rect) -> Rect {
        let delta = pos - self.start;
        if self.corner == Vec2::ZERO {
            return self.rect.translate(delta.clamp(
                (bounds.min - self.rect.min).min(Vec2::ZERO),
                (bounds.max - self.rect.max).max(Vec2::ZERO),
            ));
        }
        let fixed = bounds.clamp(self.rect.center() - self.corner * self.rect.size() * 0.5);
        let room = vec2(
            if self.corner.x > 0. {
                bounds.right() - fixed.x
            } else {
                fixed.x - bounds.left()
            },
            if self.corner.y > 0. {
                bounds.bottom() - fixed.y
            } else {
                fixed.y - bounds.top()
            },
        )
        .min_elem()
        .max(0.);
        let side =
            (self.rect.width() + (delta * self.corner).max_elem()).clamp(20f32.min(room), room);
        Rect::from_two_pos(fixed, fixed + self.corner * side)
    }
}

#[derive(Default)]
pub(in crate::ui) struct Picker(Option<Drag>);
impl Picker {
    pub fn show(&mut self, ui: &egui::Ui, image: Rect, normalized: &mut Rect) -> egui::Response {
        let mut bounds = Rect::from_min_max(
            image.min + normalized.min.to_vec2() * image.size(),
            image.min + normalized.max.to_vec2() * image.size(),
        );
        let hit = ui.interact(
            bounds.expand(10.),
            ui.scope_id().with("profile-square-crop"),
            Sense::click_and_drag(),
        );
        if hit.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.0 = Some(Drag::new(origin, bounds));
        }
        if let Some(at) = hit.interact_pointer_pos().or_else(|| hit.hover_pos()) {
            let corner = self.0.unwrap_or_else(|| Drag::new(at, bounds)).corner;
            ui.ctx().set_cursor_icon(if corner == Vec2::ZERO {
                egui::CursorIcon::Grab
            } else if corner.x == corner.y {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            });
        }
        if let Some(drag) = self.0
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            bounds = drag.apply(at, image);
            let at = |p: Pos2| {
                ((p - image.min) / image.size())
                    .clamp(Vec2::ZERO, Vec2::splat(1.))
                    .to_pos2()
            };
            *normalized = Rect::from_min_max(at(bounds.min), at(bounds.max));
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.0 = None;
        }
        let p = ui.painter();
        let dim = Color32::from_black_alpha(114);
        for r in [
            Rect::from_min_max(image.min, pos2(bounds.left(), image.bottom())),
            Rect::from_min_max(pos2(bounds.right(), image.top()), image.max),
            Rect::from_min_max(pos2(bounds.left(), image.top()), bounds.right_top()),
            Rect::from_min_max(bounds.left_bottom(), pos2(bounds.right(), image.bottom())),
        ] {
            if r.is_positive() {
                p.rect_filled(r, 0., dim);
            }
        }
        let radius = bounds.width() * 0.5;
        let mut mask = egui::Mesh::default();
        for (at, x, y) in [
            (bounds.min, 1., 1.),
            (bounds.right_top(), -1., 1.),
            (bounds.left_bottom(), 1., -1.),
            (bounds.max, -1., -1.),
        ] {
            let index = mask.vertices.len() as u32;
            mask.colored_vertex(at, dim);
            for i in 0..=32 {
                let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_2 / 32.).sin_cos();
                mask.colored_vertex(bounds.center() - vec2(x * c, y * s) * radius, dim);
                if i > 0 {
                    mask.add_triangle(index, index + i, index + i + 1);
                }
            }
        }
        p.add(mask);
        p.circle_stroke(
            bounds.center(),
            radius,
            Stroke::new(2., Color32::from_white_alpha(128)),
        );
        for (at, x, y) in [
            (bounds.min, 1., 1.),
            (bounds.right_top(), -1., 1.),
            (bounds.left_bottom(), 1., -1.),
            (bounds.max, -1., -1.),
        ] {
            for d in [vec2(x, 0.), vec2(0., y)] {
                p.line_segment([at - d * 2., at + d * 22.], Stroke::new(4., Color32::WHITE));
            }
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_crop_moves_and_resizes_without_changing_the_other_corner() {
        let frame = Rect::from_min_size(pos2(10., 15.), vec2(600., 400.));
        let crop = Rect::from_center_size(frame.center(), Vec2::splat(400.));
        let moved = Drag::new(crop.center(), crop).apply(pos2(1000., -20.), frame);
        assert_eq!(moved.max, frame.max);
        for at in [crop.min, crop.right_top(), crop.left_bottom(), crop.max] {
            let drag = Drag::new(at, crop);
            let r = drag.apply(at + drag.corner * vec2(-55., -80.), frame);
            assert_eq!(r.size(), Vec2::splat(345.));
            assert!(r.contains(crop.center() - drag.corner * 200.));
            let tiny = drag.apply(at - drag.corner * 800., frame);
            assert_eq!(tiny.size(), Vec2::splat(20.));
        }
    }
}
