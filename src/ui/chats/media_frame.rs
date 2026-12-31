//! Media::Streaming::DecideFrameResize and PrepareWithBlurredBackground.
//! Single photos may crop at most 1/4 vertically. For video the threshold
//! is 1/2. An album has its own fixed crop, as do circular video messages.
use super::{Color32, MediaKind, Rect, Vec2, egui};
use crate::model::MediaPreview;
use image::RgbaImage;

fn size(source: Vec2, outer: Vec2, fill: bool) -> Vec2 {
    // QSize::scaled uses integer division, including when the result
    // is exactly half a pixel. Keep both decisions on that same grid.
    let (w, h) = (
        source.x.max(1.).round() as u64,
        source.y.max(1.).round() as u64,
    );
    let (width, height) = (outer.x.round() as u64, outer.y.round() as u64);
    let by_height = height.saturating_mul(w) / h;
    let result = if (fill && by_height >= width) || (!fill && by_height <= width) {
        egui::vec2(by_height as f32, height as f32)
    } else {
        egui::vec2(width as f32, (width.saturating_mul(h) / w) as f32)
    };
    result.max(Vec2::splat(1.))
}

fn can_expand(outer: Vec2, source: Vec2, min: f32) -> bool {
    let expanded = size(source, outer, true);
    expanded.x <= outer.x && expanded.y * min <= outer.y
}

pub(super) fn photo_height(media: &MediaPreview, outer: Vec2) -> f32 {
    if media.kind != MediaKind::Photo
        || media.geo.is_some()
        || media.width == 0
        || media.height == 0
    {
        return outer.y;
    }
    let source = egui::vec2(media.width as f32, media.height as f32);
    let short = outer.min(source).min_elem();
    // Photo::adjustHeightForLessCrop gives the comparison a pixel of
    // tolerance before a wider caption is allowed to increase the height.
    if short > 4. && can_expand(outer.round(), source, 0.75 - 1. / short) {
        (outer.x * source.y / source.x).floor().max(outer.y)
    } else {
        outer.y
    }
}

fn foreground(rect: Rect, src: Vec2, photo: bool) -> Option<Rect> {
    let outer = rect.size().round();
    if outer.min_elem() <= 0.
        || src.min_elem() <= 0.
        || can_expand(outer, src, if photo { 0.75 } else { 0.5 })
    {
        return None;
    }
    let size = size(src, outer, false);
    Some(Rect::from_min_size(
        rect.min + ((outer - size) * 0.5).floor(),
        size,
    ))
}

// The background is made once from a small sample, never a second copy
// of the full decoded photo. Radius 3, triangular weights, clamped edges,
// as in lib_ui Images::Blur(ignoreAlpha = true).
pub(crate) fn backdrop(image: &RgbaImage) -> Option<std::sync::Arc<RgbaImage>> {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let side = w.max(h).min(40);
    let (x, y) = ((side * w / w.max(h)).max(1), (side * h / w.max(h)).max(1));
    let mut small = RgbaImage::from_fn(x, y, |i, j| {
        let mut p = *image.get_pixel(
            ((2 * i + 1) * w / (2 * x)).min(w - 1),
            ((2 * j + 1) * h / (2 * y)).min(h - 1),
        );
        p[3] = 255;
        p
    });
    if x > 7 && y > 7 {
        for horizontal in [true, false] {
            small = RgbaImage::from_fn(x, y, |i, j| {
                let mut sum = [0u16; 3];
                for off in -3i32..=3 {
                    let a = if horizontal {
                        i.saturating_add_signed(off).min(x - 1)
                    } else {
                        i
                    };
                    let b = if horizontal {
                        j
                    } else {
                        j.saturating_add_signed(off).min(y - 1)
                    };
                    let p = small.get_pixel(a, b);
                    for k in 0..3 {
                        sum[k] += u16::from(p[k]) * (4 - off.unsigned_abs() as u16);
                    }
                }
                image::Rgba([
                    (sum[0] >> 4) as u8,
                    (sum[1] >> 4) as u8,
                    (sum[2] >> 4) as u8,
                    255,
                ])
            });
        }
    }
    Some(std::sync::Arc::new(small))
}

pub(super) fn paint(
    painter: &egui::Painter,
    image: &egui::TextureHandle,
    content: &crate::ui::MediaContent,
    media: &MediaPreview,
    rect: Rect,
    radii: egui::CornerRadius,
    grouped: bool,
) {
    let source = if media.width > 0 && media.height > 0 {
        egui::vec2(media.width as f32, media.height as f32)
    } else {
        image.size_vec2()
    };
    let front = if !grouped
        && !media.round
        && media.geo.is_none()
        && matches!(
            media.kind,
            MediaKind::Photo | MediaKind::Video | MediaKind::Gif
        ) {
        foreground(rect, source, media.kind == MediaKind::Photo)
    } else {
        None
    };
    let Some(front) = front else {
        super::paint_rounded_texture(painter, image, rect, radii);
        return;
    };
    if let Some(bg) = media
        .blurred_thumbnail
        .as_deref()
        .or(content.backdrop.as_deref())
    {
        let key = egui::Id::unique(("history-blur", content.frames[0].id(), media.id));
        let background = crate::ui::spoiler::inline_texture(painter.ctx(), key, bg);
        super::paint_rounded_texture(painter, &background, rect, radii);
        painter.rect_filled(rect, radii, Color32::from_black_alpha(48));
    } else {
        painter.rect_filled(rect, radii, Color32::BLACK);
    }
    // Use the original outer contour for both layers. Clipping the UV
    // transform to 'front' keeps its inner edges square even for tiny bars.
    let uv = Rect::from_min_max(
        ((rect.min - front.min) / front.size()).to_pos2(),
        ((rect.max - front.min) / front.size()).to_pos2(),
    );
    painter.with_clip_rect(front).add(
        egui::epaint::RectShape::filled(rect, radii, Color32::WHITE).with_texture(image.id(), uv),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, vec2};
    #[test]
    fn tall_capture_with_caption_is_complete_while_small_crops_still_expand() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(273., 430.));
        assert_eq!(
            foreground(rect, vec2(1080., 2400.), true),
            Some(Rect::from_min_size(egui::pos2(40., 0.), vec2(193., 430.)))
        );
        assert_eq!(foreground(rect, vec2(1080., 2400.), false), None);
        assert_eq!(foreground(rect, vec2(1080., 1920.), true), None);
        let wide = foreground(rect, vec2(1920., 1080.), true).unwrap();
        assert_eq!((wide.left(), wide.width(), wide.height()), (0., 273., 153.));
        assert_eq!(foreground(rect, rect.size(), true), None);
    }
    #[test]
    fn blur_for_a_wide_caption_is_small_and_keeps_solid_colors() {
        let original = RgbaImage::from_pixel(54, 120, image::Rgba([91, 55, 27, 255]));
        let bg = backdrop(&original).unwrap();
        assert_eq!(bg.dimensions(), (18, 40));
        assert!(bg.pixels().all(|p| p.0 == [91, 55, 27, 255]));
    }
}
