//! Display math from iv_editor_math_box.cpp. Keep the original LaTeX in
//! the document even when the renderer cannot lay out a particular command.
use super::*;
use latex_rust::{Color, Dim, MathFont, SvgOptions, latex_to_svg};
use resvg::tiny_skia::{Pixmap, Transform};
use std::sync::OnceLock;

fn raster(source: &str, ink: Color32, scale: f32) -> Option<egui::ColorImage> {
    if source.trim().is_empty() || source.len() > 4096 {
        return None;
    }
    static FONT: OnceLock<Option<MathFont>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| MathFont::stix_two_math().ok())
        .as_ref()?;
    let opts = SvgOptions {
        display: true,
        font_size_pt: Dim::from_i64(15),
        color: Color::rgb(ink.r(), ink.g(), ink.b()),
    };
    let data = latex_to_svg(source, font, &opts).ok()?;
    if data.len() > 4 * 1024 * 1024 {
        return None;
    }
    let tree = resvg::usvg::Tree::from_str(&data, &Default::default()).ok()?;
    let (w, h) = (tree.size().width() * scale, tree.size().height() * scale);
    if !(0.1..=8192.).contains(&w) || !(0.1..=2048.).contains(&h) || w * h > 2_000_000. {
        return None;
    }
    let mut map = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut map.as_mut(),
    );
    Some(egui::ColorImage::from_rgba_premultiplied(
        [map.width() as usize, map.height() as usize],
        map.data(),
    ))
}

#[derive(Clone)]
struct Cached {
    source: String,
    color: Color32,
    scale: f32,
    image: Option<egui::TextureHandle>,
}
pub(super) fn draw(ui: &Ui, r: Rect, source: &str, tint: Color32) {
    if !ui.is_rect_visible(r) || r.is_negative() {
        return;
    }
    let ctx = ui.ctx();
    let scale = ctx.pixels_per_point().clamp(1., 4.) * 1.5;
    // Replacing each entry in place avoids one GPU allocation per edit.
    let id = ui.scope_id().with(("math-preview", ui.next_auto_id()));
    let entry = ctx
        .data(|d| d.get_temp::<Cached>(id))
        .filter(|e| e.source == source && e.color == tint && e.scale == scale)
        .unwrap_or_else(|| {
            let image = raster(source, tint, scale)
                .map(|im| ctx.load_texture("article formula", im, egui::TextureOptions::LINEAR));
            let e = Cached {
                source: source.to_owned(),
                color: tint,
                scale,
                image,
            };
            ctx.data_mut(|d| d.insert_temp(id, e.clone()));
            e
        });
    let p = ui.painter().with_clip_rect(r);
    if let Some(image) = entry.image {
        let size = image.size_vec2() / scale;
        let fit = 1_f32.min(r.width() / size.x).min(r.height() / size.y);
        p.image(
            image.id(),
            Rect::from_center_size(r.center(), size * fit),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            source,
            FontId::proportional(14.),
            tint,
        );
    }
}

#[test]
fn article_formula_renders_fraction_greek_root_and_rejects_excessive_input() {
    let image = raster(r"\frac{\sqrt{x^2+\alpha}}{\pi}", Color32::WHITE, 2.).unwrap();
    assert!(image.pixels.iter().any(|p| p.a() > 0));
    assert!(image.size[1] > 30);
    assert!(raster(&"x".repeat(5000), Color32::WHITE, 1.).is_none());
}
