//! info_userpic_colors_editor.cpp, ui/widgets/color_editor.cpp (HSL mode).
use super::{Palette, assets, gradient_of, mask, resource};
use crate::ui::{
    appearance::input_menu,
    calls::join,
    theme::{accent, color},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2, pos2, vec2};

type Rgb = [u8; 3];
fn rgb([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn components([r, g, b]: Rgb) -> [i32; 3] {
    let [h, s, l] = accent::hsl(u32::from_be_bytes([0, r, g, b]));
    [h.max(0), s, l]
}
fn from_hsl([h, s, l]: [i32; 3]) -> Rgb {
    let [_, r, g, b] = accent::hsl_rgb([h.rem_euclid(360), s, l]).to_be_bytes();
    [r, g, b]
}

pub(super) struct Editor {
    pub(super) palette: Palette,
    pub(super) count: usize,
    selected: usize,
    current: Rgb,
    hsl: [i32; 3],
    fields: [String; 7],
    preview: Option<egui::TextureHandle>,
    square: Option<(i32, egui::TextureHandle)>,
}
impl Editor {
    pub(super) fn new(palette: Palette, count: usize) -> Self {
        let mut this = Self {
            palette,
            count,
            selected: 0,
            current: [0; 3],
            hsl: [0; 3],
            fields: Default::default(),
            preview: None,
            square: None,
        };
        this.select(count - 1);
        this
    }
    fn select(&mut self, i: usize) {
        self.selected = i;
        self.current = self.palette[i];
        self.set(self.current, None, None);
    }
    fn set(&mut self, value: Rgb, hsl: Option<[i32; 3]>, focus: Option<usize>) {
        self.hsl = hsl.unwrap_or_else(|| components(value));
        self.palette[self.selected] = value;
        let [h, s, l] = self.hsl;
        let pct = |v: i32| ((v * 100 + 127) / 255).to_string();
        let [r, g, b] = value;
        let mut fields = [
            h.to_string(),
            pct(s),
            pct(l),
            r.to_string(),
            g.to_string(),
            b.to_string(),
            format!("{r:02x}{g:02x}{b:02x}"),
        ];
        if let Some(i) = focus {
            std::mem::swap(&mut fields[i], &mut self.fields[i]);
        }
        self.fields = fields;
        self.preview = None;
    }
    fn edit(&mut self, i: usize) {
        let field = &mut self.fields[i];
        if i == 6 {
            field.retain(|c| c.is_ascii_hexdigit());
            field.truncate(6);
            if field.len() == 6
                && let Ok(n) = u32::from_str_radix(field, 16)
            {
                let [_, r, g, b] = n.to_be_bytes();
                self.set([r, g, b], None, Some(i));
            }
        } else {
            field.retain(|c| c.is_ascii_digit());
            let max = match i {
                0 => 360,
                1 | 2 => 100,
                _ => 255,
            };
            let n = field.parse::<i32>().unwrap_or(0).min(max);
            if !field.is_empty() && *field != n.to_string() {
                *field = n.to_string();
            }
            if i < 3 {
                let mut hsl = self.hsl;
                hsl[i] = if i == 0 { n } else { (n * 255 + 50) / 100 };
                self.set(from_hsl(hsl), Some(hsl), Some(i));
            } else {
                let mut value = self.palette[self.selected];
                value[i - 3] = n as u8;
                self.set(value, None, Some(i));
            }
        }
    }
    fn change_count(&mut self, add: bool) {
        if add && self.count < 4 {
            use std::hash::{BuildHasher, RandomState};
            let [a, b, ..] = RandomState::new().hash_one(self.count).to_be_bytes();
            self.palette[self.count] = from_hsl([
                i32::from(a % 100) * 360 / 100,
                (50 + i32::from(b % 50)) * 255 / 100,
                components(self.palette[self.count - 1])[2],
            ]);
            self.count += 1;
        } else if !add && self.count > 1 {
            self.count -= 1;
        }
        self.select(self.count - 1);
    }
    fn line(&mut self, ui: &egui::Ui, r: Rect) {
        for y in [126., 176.] {
            ui.painter().rect_filled(
                Rect::from_min_size(r.min + vec2(0., y), vec2(r.width(), 8.)),
                0.,
                color("boxDividerBg"),
            );
        }
        let first = r.center_top() + vec2(-30. * (self.count - 1) as f32, 155.);
        let control = |index: i32| {
            let center = first + vec2(index as f32 * 60., 0.);
            let hit = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(30.)),
                    ui.scope_id().with(("avatar-color", index)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            (center, hit.clicked())
        };
        for i in 0..self.count {
            let (at, click) = control(i as i32);
            if click {
                self.select(i);
            }
            ui.painter().circle_filled(at, 15., rgb(self.palette[i]));
            if i == self.selected {
                ui.painter().circle_stroke(at, 11., (3., color("boxBg")));
            }
        }
        if self.count > 1 {
            let (at, click) = control(-1);
            mask(
                ui,
                "avatar-color-minus",
                resource!("info/info_colors_remove"),
                at,
                24.,
                color("menuIconFg"),
            );
            if click {
                self.change_count(false);
            }
        }
        if self.count < 4 {
            let (at, click) = control(self.count as i32);
            mask(
                ui,
                "avatar-color-plus",
                resource!("info/info_colors_add"),
                at,
                24.,
                color("menuIconFg"),
            );
            if click {
                self.change_count(true);
            }
        }
    }
    fn picker(&mut self, ui: &egui::Ui, r: Rect) {
        let width = (r.width() - 136.).clamp(80., 256.);
        let square = Rect::from_min_size(r.min + vec2(28., 200.), vec2(width, 256.));
        let light = Rect::from_min_size(square.left_bottom() + vec2(0., 10.), vec2(width, 19.));
        for (is_light, rect) in [(false, square), (true, light)] {
            let response = ui
                .interact(
                    rect,
                    ui.scope_id().with(("avatar-spectrum", is_light)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Crosshair);
            if (response.clicked() || response.dragged_by(egui::PointerButton::Primary))
                && let Some(at) = response.interact_pointer_pos()
            {
                let ratio = ((at - rect.min) / rect.size()).clamp(Vec2::ZERO, Vec2::splat(1.));
                let mut hsl = self.hsl;
                if is_light {
                    hsl[2] = (ratio.x * 255.).round() as i32;
                } else {
                    hsl[0] = (ratio.x * 360.).round() as i32;
                    hsl[1] = ((1. - ratio.y) * 255.).round() as i32;
                }
                self.set(from_hsl(hsl), Some(hsl), None);
            }
        }
        let [h, s, l] = self.hsl;
        if self.square.as_ref().is_none_or(|(last, _)| *last != l) {
            // At a fixed lightness the HSL field is bilinear within each
            // sixth of the hue circle. The texture only changes with L.
            let image = image::RgbaImage::from_fn(121, 32, |x, y| {
                let [r, g, b] = from_hsl([(x * 3) as i32, 255 - (255 * y / 31) as i32, l]);
                image::Rgba([r, g, b, 255])
            });
            self.square = Some((l, assets::load_image(ui.ctx(), "profile-hsl", image)));
        }
        let p = ui.painter();
        egui::Image::new(&self.square.as_ref().unwrap().1).paint_at(ui, square);
        let cursor = square.min + square.size() * vec2(h as f32 / 360., 1. - s as f32 / 255.);
        let [red, green, blue] = self.palette[self.selected].map(i32::from);
        let outline = if 299 * red + 587 * green + 114 * blue > 128000 {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        ui.painter_at(square)
            .circle_stroke(cursor, 6., (1., outline));
        let mut mesh = egui::Mesh::default();
        for (i, v) in [0, 128, 255].into_iter().enumerate() {
            let x = light.left() + light.width() * i as f32 / 2.;
            for y in [light.top(), light.bottom()] {
                mesh.colored_vertex(pos2(x, y), rgb(from_hsl([h, s, v])));
            }
        }
        mesh.indices
            .extend_from_slice(&[0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
        p.add(mesh);
        let x = light.left() + light.width() * l as f32 / 255.;
        for (y, dir) in [(light.top() - 1., -1.), (light.bottom() + 1., 1.)] {
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x, y),
                    pos2(x - 3., y + dir * 5.),
                    pos2(x + 3., y + dir * 5.),
                ],
                color("activeButtonBg"),
                egui::Stroke::NONE,
            ));
        }
        let old = Rect::from_min_size(square.right_top() + vec2(10., 0.), vec2(35., 68.));
        let now = old.translate(vec2(35., 0.));
        p.rect_filled(old, 0., rgb(self.current));
        p.rect_filled(now, 0., rgb(self.palette[self.selected]));
        if ui
            .interact(old, ui.scope_id().with("original-color"), Sense::click())
            .clicked()
        {
            self.set(self.current, None, None);
        }
    }
    fn fields(&mut self, ui: &mut egui::Ui, r: Rect) {
        for (i, label) in ["H", "S", "L", "R", "G", "B", "#"].into_iter().enumerate() {
            let y = [294., 321., 348., 388., 415., 442., 471.][i];
            let left = r.right_top() + vec2(-98., y);
            let suffix = match i {
                0 => "°",
                1 | 2 => "%",
                _ => "",
            };
            ui.painter().text(
                left,
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(14.),
                color("windowSubTextFg"),
            );
            if !suffix.is_empty() {
                ui.painter().text(
                    left + vec2(70., 0.),
                    Align2::RIGHT_CENTER,
                    suffix,
                    FontId::proportional(14.),
                    color("windowSubTextFg"),
                );
            }
            let limit = if i == 6 { 7 } else { 3 };
            let rect = Rect::from_min_size(
                left + vec2(16., -13.),
                vec2(if suffix.is_empty() { 54. } else { 40. }, 26.),
            );
            let resp = ui.place(
                rect,
                egui::TextEdit::singleline(&mut self.fields[i])
                    .id(ui.scope_id().with(("avatar-input", i, self.selected)))
                    .margin(egui::Margin::ZERO)
                    .frame(egui::Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .font(FontId::proportional(14.))
                    .char_limit(limit)
                    .text_color(color("windowFg")),
            );
            let edited = input_menu::show(&resp, &mut self.fields[i], limit);
            if resp.changed() || edited {
                self.edit(i);
            }
            if resp.lost_focus() && !egui::Popup::is_any_open(ui.ctx()) {
                self.set(self.palette[self.selected], Some(self.hsl), None);
            }
            let focus = resp.has_focus();
            ui.painter().hline(
                left.x..=left.x + 70.,
                left.y + 13.,
                if focus {
                    (2., color("activeButtonBg"))
                } else {
                    (1., color("menuSeparatorFg"))
                },
            );
        }
    }
    pub(super) fn show(&mut self, root: &egui::Ui) -> Option<bool> {
        let body = crate::ui::window::body_rect(root);
        let width = (body.width() - 32.).clamp(234., 392.);
        let menu = egui::Popup::is_any_open(root.ctx());
        let dialog = join::dialog(root, "profile-gradient").show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (r, _) = ui.allocate_exact_size(
                vec2(width, (body.height() - 20.).clamp(100., 549.)),
                Sense::hover(),
            );
            join::heading(ui, r, "Изменить цвета");
            let area = Rect::from_min_max(r.min + vec2(0., 48.), r.max - vec2(0., 54.));
            let mut scroll = ui.new_child(egui::UiBuilder::new().max_rect(area));
            scroll.shrink_clip_rect(area);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut scroll, |ui| {
                    let (inner, _) = ui.allocate_exact_size(vec2(width, 447.), Sense::hover());
                    let r = inner.translate(vec2(0., -48.));
                    self.line(ui, r);
                    self.picker(ui, r);
                    self.fields(ui, r);
                    let palette = &self.palette[..self.count];
                    let tex = self.preview.get_or_insert_with(|| {
                        assets::load_image(
                            ui.ctx(),
                            "profile-gradient-preview",
                            gradient_of(144, palette),
                        )
                    });
                    let image =
                        Rect::from_center_size(r.center_top() + vec2(0., 84.), Vec2::splat(72.));
                    egui::Image::new(&*tex)
                        .corner_radius(36.)
                        .paint_at(ui, image);
                });
            join::footer(ui, r, "Сохранить", true)
        });
        if menu {
            return None;
        }
        if dialog.inner.0 {
            Some(true)
        } else if dialog.inner.1 || dialog.should_close() {
            Some(false)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_fields_keep_the_selection_in_sync_without_changing_the_original() {
        let colors = super::super::PALETTE[6];
        let mut e = Editor::new(colors, 4);
        assert_eq!(e.fields[6], "e269ff");
        assert_eq!(e.fields[0], "288");
        e.change_count(false);
        assert_eq!(e.fields[6], "ff72a9");
        e.fields[6] = "#040509".into();
        e.edit(6);
        assert_eq!(&e.fields[3..6], ["4", "5", "9"]);
        assert_eq!(e.current, [255, 114, 169]);
        e.fields[2] = "100".into();
        e.edit(2);
        assert_eq!(e.palette[2], [255; 3]);
        for _ in 0..4 {
            e.change_count(false);
        }
        assert_eq!((e.count, e.selected), (1, 0));
        for _ in 0..4 {
            e.change_count(true);
        }
        assert_eq!((e.count, e.selected), (4, 3));
    }
}
