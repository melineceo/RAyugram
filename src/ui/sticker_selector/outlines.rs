//! Telegram includes a compact vector contour in photoPathSize. This can draw
//! even when all preview download slots are in use. As in StickerSetBox and
//! StickersListWidget the color sweep is synchronized across the whole grid.
use super::{Item, Library, palette_color};
use eframe::egui::{self, Color32, Rect, TextureHandle, Ui, Vec2, pos2};
use grammers_tl_types as tl;
use indexmap::IndexMap;
use std::{fmt::Write, time::Duration};

const SIDE: u32 = 80;
const MAX_OUTLINES: usize = 96;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Default)]
pub(super) struct Outlines {
    // The vector belongs to the document, but the clip in its view box
    // depends on the actual tile size. Cache failures as well.
    masks: IndexMap<(i64, u32), Option<TextureHandle>>,
    pass: u64,
    rendered: usize,
}

fn bytes(item: &Item) -> Option<&[u8]> {
    let tl::enums::Document::Document(d) = item.doc.raw.document.as_ref()? else {
        return None;
    };
    d.thumbs.as_deref()?.iter().find_map(|size| match size {
        tl::enums::PhotoSize::PhotoPathSize(s) if (1..=MAX_PATH_BYTES).contains(&s.bytes.len()) => {
            Some(&s.bytes[..])
        }
        _ => None,
    })
}

// lib_ui/ui/image/image_prepare.cpp, ExpandPathInlineBytes. Values smaller
// than 192 represent decimal numbers, not individual Unicode code points.
fn path_data(encoded: &[u8]) -> Option<String> {
    const TOKEN: &[u8; 64] = b"AACAAAAHAAALMAAAQASTAVAAAZaacaaaahaaalmaaaqastava.az0123456789-,";
    if !(1..=MAX_PATH_BYTES).contains(&encoded.len()) {
        return None;
    }
    let mut path = String::with_capacity(encoded.len() * 3 + 2);
    path.push('M');
    for &b in encoded {
        if b >= 192 {
            path.push(char::from(TOKEN[(b - 192) as usize]));
            continue;
        }
        match b >> 6 {
            1 => path.push('-'),
            2 => path.push(','),
            _ => {}
        }
        write!(path, "{}", b & 63).ok()?;
    }
    path.push('z');
    Some(path)
}

fn mask(encoded: &[u8], w: u32, h: u32, radius: f32) -> Option<egui::ColorImage> {
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return None;
    }
    let path = path_data(encoded)?;
    // Clip in document coordinates, before the outline is stretched into
    // its square texture. The shader can still sweep across all cells.
    let (defs, clip) = if radius > 0. && radius.is_finite() {
        (
            format!(
                r#"<defs><clipPath id="mask"><rect width="{w}" height="{h}" rx="{radius}" ry="{radius}"/></clipPath></defs>"#
            ),
            r#"clip-path="url(#mask)""#,
        )
    } else {
        (String::new(), "")
    };
    // Only the path grammar from the fixed dictionary enters the fragment.
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{SIDE}" height="{SIDE}" viewBox="0 0 {w} {h}" preserveAspectRatio="none">{defs}<path {clip} fill="white" fill-rule="evenodd" d="{path}"/></svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
    let mut bitmap = resvg::tiny_skia::Pixmap::new(SIDE, SIDE)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut bitmap.as_mut(),
    );
    bitmap
        .pixels()
        .iter()
        .any(|p| p.alpha() != 0)
        .then(|| egui::ColorImage::from_rgba_premultiplied([SIDE as usize; 2], bitmap.data()))
}

impl Library {
    // ayu_styles.style, StickerSetBox and StickersListWidget. Field
    // autocomplete, masks, GIFs and custom emoji have no such clip.
    pub(in crate::ui::emoji_panel) const STICKER_RADIUS: u8 = 5;
    pub(in crate::ui::emoji_panel) fn paint_grid_preview(
        &mut self,
        ui: &Ui,
        item: &Item,
        rect: Rect,
        animate: bool,
        tint: Color32,
        radius: u8,
    ) -> bool {
        if self.paint_tile(ui, item, rect, animate, tint, radius) {
            return true;
        }
        if !ui.is_rect_visible(rect) || !rect.is_positive() || self.preview_failed(item.doc.id()) {
            return false;
        }
        self.outlines.paint(ui, item, rect, radius)
    }
}

impl Outlines {
    fn paint(&mut self, ui: &Ui, item: &Item, rect: Rect, radius: u8) -> bool {
        let Some(data) = bytes(item) else {
            return false;
        };
        let (w, h, _) = item.video_size();
        if w == 0 || h == 0 {
            return false;
        }
        let size = egui::vec2(w as f32, h as f32);
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        let r = (f32::from(radius) / scale).min(size.min_elem() * 0.5);
        let id = item.doc.id();
        let key = (id, r.to_bits());
        if !self.masks.contains_key(&key) {
            let pass = ui.ctx().cumulative_pass_nr();
            if pass != self.pass {
                self.rendered = 0;
                self.pass = pass;
            }
            if self.rendered >= 6 {
                ui.ctx().request_repaint();
                return false;
            }
            self.rendered += 1;
            let texture = mask(data, w, h, r).map(|pixels| {
                ui.ctx().load_texture(
                    format!("sticker-outline-{id}"),
                    pixels,
                    egui::TextureOptions::LINEAR,
                )
            });
            if self.masks.len() >= MAX_OUTLINES {
                self.masks.shift_remove_index(0);
            }
            self.masks.insert(key, texture);
        }
        let Some(Some(texture)) = self.masks.get(&key) else {
            return false;
        };
        let dest = Rect::from_center_size(rect.center(), size * scale);
        draw(ui, texture, dest);
        true
    }
}

fn draw(ui: &Ui, texture: &TextureHandle, rect: Rect) {
    let viewport = ui.clip_rect();
    let phase = ui.input(|i| i.time.rem_euclid(2.) as f32);
    let bg = palette_color("windowBgRipple");
    let fg = palette_color("windowBgOver");
    let width = viewport.width() * 0.5;
    let enabled = crate::ui::power::effective(ui.ctx()).interface && width > 0.;
    let start = viewport.left() - width + 3. * width * phase;
    if enabled {
        ui.ctx().request_repaint_after(if phase < 1. {
            Duration::from_millis(16)
        } else {
            Duration::from_secs_f32(2. - phase)
        });
    }
    if !enabled || phase >= 1. || start >= rect.right() || start + width <= rect.left() {
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.)),
            bg,
        );
        return;
    }
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for x in [
        rect.left(),
        start,
        start + width * 0.5,
        start + width,
        rect.right(),
    ]
    .into_iter()
    .filter(|x| *x >= rect.left() && *x <= rect.right())
    {
        let factor = (1. - (2. * (x - start) / width - 1.).abs()).clamp(0., 1.);
        let color = bg.lerp_to_gamma(fg, factor);
        let u = (x - rect.left()) / rect.width();
        let n = mesh.vertices.len() as u32;
        for v in [0., 1.] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos2(x, rect.top() + rect.height() * v),
                uv: pos2(u, v),
                color,
            });
        }
        if n >= 2 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n, n - 1, n + 1);
        }
    }
    ui.painter().add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_sticker_grid_clips_the_fitted_frame() {
        let ctx = egui::Context::default();
        let frame = ctx.load_texture(
            "colored-sticker",
            egui::ColorImage::filled([32, 16], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let mut gallery = Library::default();
        let item = crate::telegram::stickers::test_item(301);
        gallery.thumbs.insert(
            301,
            (
                crate::ui::MediaContent {
                    backdrop: None,
                    frames: vec![frame.clone(), frame.clone()],
                    deadlines: vec![Duration::from_millis(80), Duration::from_millis(160)],
                    duration: Duration::from_millis(160),
                    width: 32,
                    height: 16,
                    started: std::time::Instant::now(),
                    bytes: 4096,
                },
                false,
            ),
        );
        for radius in [0, Library::STICKER_RADIUS] {
            for animate in [true, false] {
                let rect = Rect::from_center_size(pos2(90., 90.), Vec2::splat(60.));
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    assert!(gallery.paint_grid_preview(
                        ui,
                        &item,
                        rect,
                        animate,
                        Color32::WHITE,
                        radius
                    ));
                });
                out.textures_delta.clear();
                let draws = ctx.tessellate(out.shapes, out.pixels_per_point);
                let vertices = draws
                    .iter()
                    .find_map(|s| match &s.primitive {
                        egui::epaint::Primitive::Mesh(m) if m.texture_id == frame.id() => {
                            Some(&m.vertices)
                        }
                        _ => None,
                    })
                    .unwrap();
                let bounds = Rect::from_min_size(pos2(60., 75.), Vec2::new(60., 30.));
                assert!(vertices.iter().all(|v| bounds.expand(1.).contains(v.pos)));
                let closest = vertices
                    .iter()
                    .map(|v| v.pos.distance(bounds.min))
                    .fold(f32::INFINITY, f32::min);
                assert_eq!(closest > 1., radius != 0, "{closest} {radius}");
                assert_eq!(vertices.iter().any(|v| v.color.a() == 0), radius != 0);
            }
        }
        assert!(gallery.commands.is_empty());
    }
    #[test]
    fn telegram_numbers_are_decimal_and_path_is_bounded() {
        assert_eq!(
            path_data(&[12, 128 + 34, 192 + 11, 31, 64 + 11]).as_deref(),
            Some("M12,34L31-11z")
        );
        assert!(path_data(&[]).is_none());
        assert!(path_data(&[1; MAX_PATH_BYTES + 1]).is_none());
        assert!(mask(&[1, 2, 3], 0, 64, 0.).is_none());
    }
    #[test]
    fn vector_contour_respects_the_document_viewbox() {
        // M0,0 L32,0 L32,32 L0,32 z
        let path = [0, 128, 203, 32, 128, 203, 32, 160, 203, 0, 160];
        let image = mask(&path, 64, 32, 0.).unwrap();
        assert_eq!(image[(10, 75)], Color32::WHITE);
        assert_eq!(image[(70, 10)], Color32::TRANSPARENT);
        assert!(mask(&[203, 203], 16, 16, 0.).is_none());
    }
    #[test]
    fn sticker_corner_is_in_display_coordinates_even_for_a_wide_outline() {
        let path = [0, 128, 203, 32, 128, 203, 32, 144, 203, 0, 144];
        let plain = mask(&path, 32, 16, 0.).unwrap();
        let tile = mask(&path, 32, 16, 5.).unwrap();
        assert_eq!(plain[(0, 0)], Color32::WHITE);
        for p in [(0, 0), (79, 0), (0, 79), (79, 79)] {
            assert_eq!(tile[p], Color32::TRANSPARENT);
        }
        for p in [(15, 0), (40, 40), (0, 27), (79, 27)] {
            assert_eq!(tile[p], Color32::WHITE);
        }
    }
}
