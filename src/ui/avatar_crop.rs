//! Square image selection shared by the community editor and the public profile photo.
use super::{assets,channel_settings::group};
use eframe::egui::{self, Rect, Sense, Vec2, vec2};
use image::{RgbaImage,imageops};
const SIDE:u32=640;
pub(super) mod profile;

pub(super) struct Crop {
    image: RgbaImage,
    texture: egui::TextureHandle,
    pub(super) center: Vec2,
    pub(super) zoom: f32,
}
impl Crop {
    pub(super) fn new(ctx: &egui::Context, image: RgbaImage) -> Self {
        let ratio = (1024. / image.width().max(image.height()) as f32).min(1.);
        let preview = imageops::thumbnail(
            &image,
            (image.width() as f32 * ratio).round().max(1.) as u32,
            (image.height() as f32 * ratio).round().max(1.) as u32,
        );
        let texture = assets::load_image(ctx, "avatar-crop", preview);
        Self {
            image,
            texture,
            center: Vec2::splat(0.5),
            zoom: 1.,
        }
    }
    pub(super) fn bounds(&mut self) -> (u32, u32, u32) {
        let size = vec2(self.image.width() as f32, self.image.height() as f32);
        let side = (size.min_elem() / self.zoom).round().max(1.);
        let half = Vec2::splat(side * 0.5) / size;
        self.center = self.center.clamp(half, Vec2::splat(1.) - half);
        let offset = ((self.center - half) * size).round();
        (offset.x as u32, offset.y as u32, side as u32)
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, h: f32, round:bool) -> Option<Result<RgbaImage, ()>> {
        let side = (ui.available_width() - 48.).min(h - 108.).max(40.);
        ui.add_space(16.);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
        let r = Rect::from_center_size(area.center(), Vec2::splat(side));
        let response = ui
            .interact(r, ui.scope_id().with("crop"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        let size = vec2(self.image.width() as f32, self.image.height() as f32);
        if response.dragged_by(egui::PointerButton::Primary) {
            self.center -= response.drag_delta() / side * size.min_elem() / size / self.zoom;
        }
        let (x, y, n) = self.bounds();
        let uv = Rect::from_min_size(
            (vec2(x as f32, y as f32) / size).to_pos2(),
            Vec2::splat(n as f32) / size,
        );
        egui::Image::new(&self.texture)
            .uv(uv)
            .corner_radius(side * if round{0.5}else{0.3})
            .paint_at(ui, r);
        ui.vertical_centered(|ui| {
            ui.add(egui::Slider::new(&mut self.zoom, 1.0..=5.0).show_value(false));
        });
        let mut out = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 54.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if group::footer(ui, "Установить", true) {
                    let square = imageops::crop_imm(&self.image, x, y, n, n).to_image();
                    out = Some(Ok(imageops::resize(
                        &square,
                        SIDE,
                        SIDE,
                        imageops::FilterType::Triangle,
                    )));
                } else if group::footer(ui, "Отмена", true) {
                    out = Some(Err(()));
                }
            },
        );
        out
    }
}
