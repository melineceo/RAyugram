//! AyuGram sprites are packed without changing their RGBA pixels at build time.
//! Decode individual glyphs so chat titles never pin full sprite sheets in RAM.

use std::{collections::HashMap,sync::Arc};
use crate::telegram::emoji_sets::Cells;

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};

use super::{IMAGES_PER_ROW, UNIVERSAL_SIZE};

macro_rules! packed {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".pack"))
    };
}

const SHEETS: [&[u8]; 8] = [
    packed!("emoji_1"),
    packed!("emoji_2"),
    packed!("emoji_3"),
    packed!("emoji_4"),
    packed!("emoji_5"),
    packed!("emoji_6"),
    packed!("emoji_7"),
    packed!("emoji_8"),
];

pub(crate) fn paint_emoji(painter: &egui::Painter, index: u32, rect: Rect, tint: Color32) -> bool {
    if !painter.clip_rect().intersects(rect) {
        return true;
    }
    let ctx = painter.ctx();
    let size = (rect.width() * ctx.pixels_per_point())
        .ceil()
        .clamp(18., 72.) as u32;
    // Quantize uploads so fractional interface scaling cannot flood the cache.
    let size = size.next_multiple_of(12);
    let Some(texture) = cached_texture(ctx, (index, size, false), || {
        Some(image::imageops::resize(
            &active_cell(ctx,index)?,
            size,
            size,
            image::imageops::FilterType::Triangle,
        ))
    }) else {
        return false;
    };
    painter.image(texture.id(), rect, unit_uv(), tint);
    true
}

fn unit_uv() -> Rect {
    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0))
}

type TextureKey = (u32, u32, bool);

#[derive(Clone, Default)]
struct Cache {
    textures: HashMap<TextureKey, (TextureHandle, u64)>,
    bytes: usize,
}

fn cached_texture(
    ctx: &egui::Context,
    key: TextureKey,
    pixels: impl FnOnce() -> Option<image::RgbaImage>,
) -> Option<TextureHandle> {
    const BUDGET: usize = 2 * 1024 * 1024;
    let id = egui::Id::unique("emoji-textures");
    let frame = ctx.cumulative_frame_nr();
    if let Some(texture) = ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Cache>(id);
        let (texture, last) = cache.textures.get_mut(&key)?;
        *last = frame;
        Some(texture.clone())
    }) {
        return Some(texture);
    }
    let pixels = pixels()?;
    let size = [pixels.width() as usize, pixels.height() as usize];
    let texture = ctx.load_texture(
        "emoji-cell",
        ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Cache>(id);
        cache.bytes += texture.byte_size();
        cache.textures.insert(key, (texture.clone(), frame));
        while cache.bytes > BUDGET {
            let Some(old) = cache
                .textures
                .iter()
                .filter(|(_, (_, last))| *last != frame)
                .min_by_key(|(_, (_, last))| *last)
                .map(|(&key, _)| key)
            else {
                break;
            };
            if let Some((texture, _)) = cache.textures.remove(&old) {
                cache.bytes -= texture.byte_size();
            }
        }
    });
    Some(texture)
}

/// Prepare the white alpha outline used by Stickers::EmojiImageLoader::prepare.
pub(crate) fn paint_large_emoji(painter: &egui::Painter, index: u32, rect: Rect) {
    use image::{Rgba, RgbaImage, imageops};
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    let ctx = painter.ctx();
    let factor = ctx.pixels_per_point().round().clamp(1.0, 4.0) as u32;
    let texture = cached_texture(ctx, (index, factor, true), || {
        let source = active_cell(ctx,index)?;
        let image = imageops::resize(
            &source,
            36 * factor,
            36 * factor,
            imageops::FilterType::Triangle,
        );
        let mask = RgbaImage::from_fn(image.width(), image.height(), |x, y| {
            Rgba([255, 255, 255, image.get_pixel(x, y)[3]])
        });
        let mut result = RgbaImage::new(38 * factor, 38 * factor);
        let border = i64::from(factor);
        for (dx, dy) in [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (-1, 1),
            (1, -1),
            (1, 1),
        ] {
            let steps = if dx != 0 && dy != 0 {
                (factor as f32 * std::f32::consts::FRAC_1_SQRT_2).round() as i64
            } else {
                border
            };
            for step in 1..=steps {
                imageops::overlay(&mut result, &mask, border + dx * step, border + dy * step);
            }
        }
        imageops::overlay(&mut result, &image, border, border);
        Some(result)
    });
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

pub(crate) fn decode_cell(index: u32) -> Option<image::RgbaImage> {
    let (sheet, row, column) = super::sprite_cell(index)?;
    let pack = *SHEETS.get(sheet as usize)?;
    let offset =
        |index| Some(u32::from_le_bytes(pack.get(index..index + 4)?.try_into().ok()?) as usize);
    let cell = (row * IMAGES_PER_ROW + column) as usize;
    if cell >= offset(0)? {
        return None;
    }
    let compressed = pack.get(offset((cell + 1) * 4)?..offset((cell + 2) * 4)?)?;
    let image = image::load_from_memory_with_format(compressed, image::ImageFormat::WebP)
        .ok()?
        .into_rgba8();
    (image.dimensions() == (UNIVERSAL_SIZE, UNIVERSAL_SIZE)).then_some(image)
}

fn current(ctx:&egui::Context)->Option<Arc<Cells>>{
    ctx.data(|d|d.get_temp::<Arc<Cells>>(egui::Id::unique("emoji-artwork")))
}

pub(crate) fn active_cell(ctx:&egui::Context,index:u32)->Option<image::RgbaImage>{
    current(ctx).and_then(|p|p.decode(index)).or_else(||decode_cell(index))
}

pub(super) fn switch(ctx:&egui::Context,cells:Option<Arc<Cells>>){
    ctx.data_mut(|d|{
        let id=egui::Id::unique("emoji-artwork");
        if let Some(cells)=cells{d.insert_temp(id,cells);}else{d.remove::<Arc<Cells>>(id);}
        d.remove::<Cache>(egui::Id::unique("emoji-textures"));
    });
    // Replacing (not re-adding) invalidates glyphs already in egui's font atlas.
    ctx.set_glyph_rasterizers(vec![rasterizer(current(ctx))]);
}

/// Native grapheme rasterization keeps TextEdit's UTF-8 buffer, selection and
/// IME ranges intact. egui stores this bitmap as a color glyph and caches it.
pub(crate) fn install_rasterizer(context: &egui::Context) {
    context.add_glyph_rasterizer(rasterizer(current(context)));
}

fn rasterizer(cells:Option<Arc<Cells>>)->egui::GlyphRasterizer{
    use egui::{FontPriority, GlyphBitmap, GlyphRasterizer, RasterizedGlyph};
    GlyphRasterizer::new("RAyugram::AyuGramEmoji", move |request| {
        if request.cluster.is_ascii() {
            return None;
        }
        let hit = super::find(request.cluster)?;
        if usize::from(hit.byte_len) != request.cluster.len() {
            return None;
        }
        let source = cells.as_ref().and_then(|c|c.decode(hit.index)).or_else(||decode_cell(hit.index))?;
        // Open Sans at the standard 13 pt message size has an 18 pt emoji
        // bitmap and 1 pt side bearings. Scale all three with the font/DPI.
        let scale = request.font_size_px / 13.0;
        let padding = super::EMOJI_PADDING * scale;
        let size = (super::EMOJI_SIZE * scale).round().max(1.0) as u32;
        let pixels =
            image::imageops::resize(&source, size, size, image::imageops::FilterType::Triangle);
        let image = ColorImage::from_rgba_unmultiplied([size as usize; 2], pixels.as_raw());
        Some(RasterizedGlyph {
            bitmap: GlyphBitmap {
                image,
                offset_px: egui::vec2(padding, -(14.0 * scale).round()),
                is_color: true,
            },
            advance_px: size as f32 + 2.0 * padding,
        })
    })
    .with_priority(FontPriority::Highest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_cells_match_the_original_sheets() {
        let mut checked = 0;
        for index in 0.. {
            let Some((sheet, row, column)) = super::super::sprite_cell(index) else {
                break;
            };
            if sheet != checked {
                continue;
            }
            let path = format!("assets/emoji/emoji_{}.webp", sheet + 1);
            let original = image::open(path).unwrap().into_rgba8();
            let expected = image::imageops::crop_imm(
                &original,
                column * UNIVERSAL_SIZE,
                row * UNIVERSAL_SIZE,
                UNIVERSAL_SIZE,
                UNIVERSAL_SIZE,
            );
            assert_eq!(decode_cell(index).unwrap(), expected.to_image());
            checked += 1;
        }
        assert_eq!(checked as usize, SHEETS.len());
    }

    #[test]
    fn native_editor_preserves_emoji_selection_and_plain_glyphs() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_theme(&ctx);
        let original = "a🏳️‍🌈👍🏾⚽️z";
        let mut draft = original.to_owned();
        let id = egui::Id::unique("emoji-editor-test");
        let mut frame = |events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.memory_mut(|m| m.request_focus(id));
                    let output = egui::TextEdit::singleline(&mut draft)
                        .id(id)
                        .font(egui::FontId::proportional(13.0))
                        .show(ui);
                    assert_eq!(output.galley.text(), original);
                    let glyphs = &output.galley.rows[0].row.glyphs;
                    assert_eq!(glyphs.len(), original.chars().count());
                    assert_eq!(glyphs.iter().filter(|g| g.is_color).count(), 3);
                    assert!(!glyphs[0].is_color && !glyphs.last().unwrap().is_color);
                    assert_eq!(glyphs[1].advance_width, 20.0);
                    let first = &glyphs[1];
                    assert_eq!(first.uv_rect.size, egui::vec2(18.0, 18.0));
                    let top = first.pos.y + first.uv_rect.offset.y;
                    let centered = (output.galley.rows[0].row.size.y - 18.0) * 0.5;
                    assert!(
                        (top - centered).abs() <= 1.0,
                        "emoji top {top}, centered {centered}"
                    );
                },
            )
        };
        frame(Vec::new()).textures_delta.clear();
        let mut copy = frame(vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Copy,
        ]);
        copy.textures_delta.clear();
        assert!(
            copy.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == original))
        );
    }
}
