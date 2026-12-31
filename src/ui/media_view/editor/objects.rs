use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Stroke, Vec2, emath::Rot2, pos2, vec2};

use super::{
    Editor, Mark, Object, Tool, assets, color, media_menu_frame, media_menu_row, raster, resource,
    to_original,
};

const HANDLE_RADIUS: f32 = 5.;
const DRAG_DISTANCE: f32 = 10.;
const SHAPE_DISTANCE: f32 = 4.;

pub(super) struct ObjectDrag {
    before: Vec<Mark>,
    index: usize,
    object: Object,
    start: Pos2,
    handle: Option<f32>,
    changed: bool,
}

impl Editor {
    pub(super) fn object_center(&self) -> Pos2 {
        to_original(self.crop.center(), self.rotate, self.flipped)
    }

    pub(super) fn upright_object(&self) -> (f32, bool) {
        let sign = if self.flipped { 1. } else { -1. };
        (sign * self.rotate as f32 * FRAC_PI_2, self.flipped)
    }

    pub(super) fn add_object(&mut self, object: Object) {
        self.armed_shape = None;
        self.selected = Some(self.marks.len());
        self.add(Mark::Object(object));
    }

    fn get_object(&self, index: usize) -> Option<&Object> {
        match self.marks.get(index)? {
            Mark::Object(object) => Some(object),
            Mark::Stroke { .. } => None,
        }
    }

    fn original_size(&self) -> Vec2 {
        let size = vec2(self.original.width() as f32, self.original.height() as f32);
        size / size.min_elem()
    }

    fn scene_point(&self, image: Rect, point: Pos2) -> Pos2 {
        to_original(
            ((point - image.min) / image.size()).to_pos2(),
            self.rotate,
            self.flipped,
        )
    }

    fn screen_point(&self, image: Rect, object: &Object, offset: Vec2) -> Pos2 {
        let point = object.point + Rot2::from_angle(object.angle) * offset / self.original_size();
        image.min + from_original(point, self.rotate, self.flipped).to_vec2() * image.size()
    }

    fn handles(&self, image: Rect, object: &Object) -> [Pos2; 2] {
        let dx = object.size().x * object.scale / 2.;
        [
            self.screen_point(image, object, vec2(-dx, 0.)),
            self.screen_point(image, object, vec2(dx, 0.)),
        ]
    }

    fn handle_at(&self, image: Rect, object: &Object, point: Pos2) -> Option<f32> {
        self.handles(image, object)
            .into_iter()
            .zip([-1., 1.])
            .find_map(|(handle, side)| (handle.distance(point) <= HANDLE_RADIUS).then_some(side))
    }

    fn object_at(&self, image: Rect, point: Pos2) -> Option<usize> {
        let original = self.scene_point(image, point);
        self.marks.iter().rposition(|mark| {
            let Mark::Object(object) = mark else {
                return false;
            };
            let delta = (original - object.point) * self.original_size();
            let local = Rot2::from_angle(-object.angle) * delta;
            let half = object.size() * (object.scale / 2.);
            local.abs().x <= half.x && local.abs().y <= half.y
        })
    }

    pub(super) fn pick_object(&mut self, image: Rect, point: Pos2) -> bool {
        let handle = self.selected.and_then(|index| {
            self.handle_at(image, self.get_object(index)?, point)
                .map(|side| (index, Some(side)))
        });
        let hit = handle.or_else(|| self.object_at(image, point).map(|index| (index, None)));
        self.selected = hit.map(|(index, _)| index);
        let Some((hit_index, handle)) = hit else {
            return false;
        };
        let before = self.marks.clone();
        let mark = self.marks.remove(hit_index);
        let index = self.marks.len();
        let Mark::Object(object) = &mark else {
            unreachable!()
        };
        self.object_drag = Some(ObjectDrag {
            before,
            index,
            object: object.clone(),
            start: point,
            handle,
            changed: false,
        });
        self.marks.push(mark);
        self.selected = Some(index);
        if index != hit_index {
            self.refresh();
        }
        true
    }

    pub(super) fn drag_object(
        &mut self,
        image: Rect,
        point: Pos2,
        shift: bool,
        released: bool,
    ) -> bool {
        let Some(mut drag) = self.object_drag.take() else {
            return false;
        };
        let delta = point - drag.start;
        if drag.changed || delta.x.abs() + delta.y.abs() >= DRAG_DISTANCE {
            let current = self.scene_point(image, point);
            let mut object = drag.object.clone();
            if let Some(side) = drag.handle {
                let size = self.original_size();
                let arm = (current - object.point) * size * side;
                let (angle, scale) = resize_handle(&object, arm, size.max_elem(), shift);
                object.angle = angle;
                object.scale = scale;
            } else {
                object.point += current - self.scene_point(image, drag.start);
            }
            self.marks[drag.index] = Mark::Object(object);
            drag.changed = true;
        }
        let changed = drag.changed;
        if released {
            if drag.changed {
                self.remember(drag.before);
                self.refresh();
            }
        } else {
            self.object_drag = Some(drag);
        }
        changed && !released
    }

    pub(super) fn cancel_object_drag(&mut self) {
        if let Some(drag) = self.object_drag.take() {
            self.marks = drag.before;
            self.selected = None;
            self.refresh();
        }
    }

    pub(super) fn refresh_drag(&mut self, draft: Option<Object>) {
        let source = self.drag_source.get_or_insert_with(|| {
            if self.original.width().max(self.original.height()) > 800 {
                image::imageops::thumbnail(&self.original, 800, 800)
            } else {
                self.original.clone()
            }
        });
        let rendered = raster::render_with_draft(
            source,
            &self.marks,
            draft.as_ref(),
            self.rotate,
            self.flipped,
        );
        self.texture
            .set(raster::preview(&rendered), egui::TextureOptions::LINEAR);
    }

    pub(super) fn shape_from_drag(
        &self,
        image: Rect,
        tool: Tool,
        start: Pos2,
        end: Pos2,
        shift: bool,
        draft: bool,
    ) -> Option<Object> {
        let unit = image.size().min_elem();
        let delta = end - start;
        let (upright, flipped) = self.upright_object();
        let aspect = if tool == Tool::Star { 0.953 } else { 1. };
        let moving = delta.length() >= SHAPE_DISTANCE;
        let (center, size, angle) = if !moving {
            if draft {
                return None;
            }
            (
                self.scene_point(image, start),
                vec2(0.4, 0.4 * aspect),
                upright,
            )
        } else if tool == Tool::Arrow {
            let a = self.scene_point(image, start);
            let b = self.scene_point(image, end);
            let vector = (b - a) * self.original_size();
            let angle = vector.angle();
            (
                a.lerp(b, 0.5),
                vec2(vector.length(), 0.),
                if shift { snap_angle(angle) } else { angle },
            )
        } else {
            let delta = if shift {
                let width = delta.x.abs().max(delta.y.abs() / aspect);
                vec2(width.copysign(delta.x), (width * aspect).copysign(delta.y))
            } else {
                delta
            };
            (
                self.scene_point(image, start + delta / 2.),
                delta.abs() / unit,
                upright,
            )
        };
        let min = self.original_size().max_elem() * 0.05;
        if moving && !draft && (size.x < min || (tool != Tool::Arrow && size.y < min)) {
            return None;
        }
        let mut object = Object::shape(
            center,
            angle,
            tool,
            if tool == Tool::Arrow {
                vec2(size.x, 0.)
            } else {
                size.max(Vec2::splat(0.001))
            },
            self.thickness,
            self.ink,
            self.filled,
        );
        object.flipped = flipped && tool != Tool::Arrow;
        Some(object)
    }

    pub(super) fn paint_selection(&self, ui: &egui::Ui, image: Rect, response: &egui::Response) {
        let pointer = ui.input(|input| input.pointer.hover_pos());
        let selected = self.selected.and_then(|index| self.get_object(index));
        if self
            .object_drag
            .as_ref()
            .is_some_and(|drag| drag.changed || drag.handle.is_some())
        {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if (response.hovered()
            && pointer.is_some_and(|p| image.contains(p) || self.object_at(image, p).is_some()))
            || selected
                .zip(pointer)
                .is_some_and(|(object, p)| self.handle_at(image, object, p).is_some())
        {
            ui.ctx().set_cursor_icon(if self.armed_shape.is_some() {
                CursorIcon::Crosshair
            } else if selected
                .zip(pointer)
                .is_some_and(|(object, p)| self.handle_at(image, object, p).is_some())
            {
                CursorIcon::Grab
            } else if pointer.is_some_and(|p| self.object_at(image, p).is_some()) {
                CursorIcon::Default
            } else {
                CursorIcon::Crosshair
            });
        }
        let Some(object) = selected else {
            return;
        };
        let half = object.size() * object.scale / 2.;
        let corners = [
            vec2(-half.x, -half.y),
            vec2(half.x, -half.y),
            half,
            vec2(-half.x, half.y),
        ];
        let points = corners.map(|offset| self.screen_point(image, object, offset));
        let stroke = Stroke::new(1., Color32::WHITE);
        let painter = ui.painter();
        let [a, b, c, d] = points;
        painter.extend(egui::Shape::dashed_line(&[a, b, c, d, a], stroke, 4., 2.));
        for center in self.handles(image, object) {
            painter.circle(
                center,
                HANDLE_RADIUS - 0.5,
                color("photoEditorItemBaseHandleFg"),
                stroke,
            );
        }
    }

    pub(super) fn object_menu(
        &mut self,
        ui: &egui::Ui,
        image: Rect,
        canvas: egui::Response,
    ) -> egui::Response {
        if self.armed_shape.is_some() {
            return canvas;
        }
        if canvas.secondary_clicked()
            && let Some(pointer) = canvas.interact_pointer_pos()
        {
            self.selected = self.object_at(image, pointer);
        }
        if self.object_drag.is_some() {
            return canvas;
        }
        let Some(index) = self.selected else {
            return canvas;
        };
        let Some(object) = self.get_object(index) else {
            return canvas;
        };
        let is_text = object.is_text();
        let mut action = None;
        if ui.memory(|memory| memory.focused().is_none()) {
            action = ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::NONE, egui::Key::Delete) {
                    Some(Action::Delete)
                } else if input.consume_key(egui::Modifiers::COMMAND, egui::Key::D) {
                    Some(Action::Duplicate)
                } else if input.consume_key(egui::Modifiers::COMMAND, egui::Key::S) {
                    Some(Action::Flip)
                } else {
                    None
                }
            });
        }
        egui::Popup::context_menu(&canvas)
            .width(190.)
            .frame(media_menu_frame())
            .show(|ui| {
                ui.set_width(190.);
                ui.spacing_mut().item_spacing.y = 0.;
                let actions = if is_text {
                    &[Action::Duplicate, Action::Delete][..]
                } else {
                    &[Action::Delete, Action::Flip, Action::Duplicate][..]
                };
                for &item in actions {
                    let (label, key, id, icon) = match item {
                        Action::Delete => (
                            "Удалить",
                            "Del",
                            "editor-object-delete",
                            resource!("menu/delete"),
                        ),
                        Action::Flip => (
                            "Повернуть",
                            "Ctrl+S",
                            "editor-object-flip",
                            resource!("menu/flip"),
                        ),
                        Action::Duplicate => (
                            "Копировать",
                            "Ctrl+D",
                            "editor-object-copy",
                            resource!("menu/copy"),
                        ),
                    };
                    let icon = assets::load_adaptive_mask(ui.ctx(), id, icon);
                    if media_menu_row(ui, label, Some(&icon), key).clicked() {
                        action = Some(item);
                        ui.close();
                    }
                }
            });
        if let Some(action) = action {
            self.apply_object_action(index, action);
        }
        canvas
    }

    fn apply_object_action(&mut self, index: usize, action: Action) {
        let Some(mut object) = self.get_object(index).cloned() else {
            return;
        };
        match action {
            Action::Delete => {
                self.remember(self.marks.clone());
                self.marks.remove(index);
                self.selected = None;
                self.refresh();
            }
            Action::Flip => {
                self.remember(self.marks.clone());
                object.flipped = !object.flipped;
                self.marks[index] = Mark::Object(object);
                self.refresh();
            }
            Action::Duplicate => {
                object.point += object.size() * object.scale / self.original_size() / 3.;
                self.add_object(object);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Delete,
    Flip,
    Duplicate,
}

fn snap_angle(angle: f32) -> f32 {
    (angle / FRAC_PI_4).round() * FRAC_PI_4
}

fn resize_handle(object: &Object, arm: Vec2, long_side: f32, shift: bool) -> (f32, f32) {
    if arm.length_sq() <= f32::EPSILON {
        return (object.angle, object.scale);
    }
    let angle = arm.angle();
    if shift {
        (snap_angle(angle), object.scale)
    } else {
        let width = (arm.length() * 2.).clamp(0.05 * long_side, long_side);
        (angle, width / object.size().x.max(f32::EPSILON))
    }
}

fn from_original(mut point: Pos2, rotation: u8, flipped: bool) -> Pos2 {
    if flipped {
        point.x = 1. - point.x;
    }
    match rotation % 4 {
        1 => pos2(1. - point.y, point.x),
        2 => pos2(1. - point.x, 1. - point.y),
        3 => pos2(point.y, 1. - point.x),
        _ => point,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_and_export_coordinates_are_inverse_after_rotation_and_flip() {
        let point = pos2(0.25, 0.125);
        for rotation in 0..4 {
            for flipped in [false, true] {
                assert_eq!(
                    to_original(from_original(point, rotation, flipped), rotation, flipped),
                    point
                );
            }
        }
    }

    #[test]
    fn a_handle_resizes_about_center_and_shift_snaps_the_angle() {
        let mut item = Object::shape(
            pos2(0.5, 0.5),
            0.,
            Tool::Rectangle,
            Vec2::splat(0.4),
            0.02,
            Color32::RED,
            true,
        );
        let (angle, scale) = resize_handle(&item, vec2(0., 0.4), 1., false);
        assert_eq!(angle, FRAC_PI_2);
        assert_eq!(scale, 2.);
        item.scale = scale;
        let (angle, scale) = resize_handle(&item, vec2(0.3, 0.25), 1., true);
        assert_eq!(angle, FRAC_PI_4);
        assert_eq!(scale, 2.);
    }
}
