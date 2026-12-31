//! lib_ui/effects/spoiler_mess and text_renderer. One repeating texture
//! per visible mask type, shared by all paragraphs and attachment tiles.
use crate::text::entities::{EntityKind, TextWithEntities};
use eframe::egui::{
    self, Color32, Context, Galley, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions, vec2,
};
use std::time::Duration;

const SIDE: usize = 128;
const TICK: usize = 33;
const FRAMES: usize = 60;
const PERIOD: usize = TICK * FRAMES;
const LIFE: usize = 600;
const FADE: f64 = 0.2;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Image,
}

fn mask(kind: Kind, frame: usize, scale: usize) -> egui::ColorImage {
    let size = SIDE * scale;
    let mut pixels = vec![0u8; size * size];
    let (count, fade, speed) = match kind {
        Kind::Text => (9000, 200., 4.),
        Kind::Image => (3000, 300., 10.),
    };
    let now = frame * TICK;
    // Derive each particle from its birth index. Only visit the part of
    // the 60-frame loop whose particles haven't faded out yet.
    let end = (now * count / PERIOD) + count;
    for ordinal in end.saturating_sub(LIFE * count / PERIOD + 1)..=end {
        let index = ordinal % count;
        let age = (now + PERIOD - index * PERIOD / count) % PERIOD;
        if age == 0 || age >= LIFE {
            continue;
        }
        let mut seed = (index as u32 + 1).wrapping_mul(0x9e3779b9);
        let mut sample = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed & 0xffff) as f32 / 65536.
        };
        let dx = sample() * 2. - 1.;
        let dy = (1. - dx * dx).sqrt() * if sample() > 0.5 { 1. } else { -1. };
        let distance = speed * (1. + sample()) * age as f32 / LIFE as f32 * scale as f32;
        let x = ((sample() * size as f32).floor() + (dx * distance).round()) as i32;
        let y = ((sample() * size as f32).floor() + (dy * distance).round()) as i32;
        let sprite = (sample() * 5.) as i32 - 2;
        let sx = (1.5 + (-sprite).max(0) as f32 * 0.25) * scale as f32;
        let sy = (1.5 + sprite.max(0) as f32 * 0.25) * scale as f32;
        let opacity = (age.min(LIFE - age) as f32 / fade).min(1.);
        for j in 0..sy.ceil() as i32 {
            for i in 0..sx.ceil() as i32 {
                let u = (i as f32 + 0.5 - sx * 0.5).abs() - (sx - scale as f32 * 1.5) * 0.5;
                let v = (j as f32 + 0.5 - sy * 0.5).abs() - (sy - scale as f32 * 1.5) * 0.5;
                let radius = (u.max(0.).powi(2) + v.max(0.).powi(2)).sqrt();
                let coverage = (0.75 * scale as f32 + 0.5 - radius).clamp(0., 1.);
                let at = (y + j).rem_euclid(size as i32) as usize * size
                    + (x + i).rem_euclid(size as i32) as usize;
                let old = pixels[at];
                pixels[at] = old + (f32::from(255 - old) * opacity * coverage).round() as u8;
            }
        }
    }
    egui::ColorImage::new(
        [size, size],
        pixels.into_iter().map(Color32::from_white_alpha).collect(),
    )
}

fn texture(ctx: &Context, kind: Kind) -> TextureHandle {
    let scale = ctx.pixels_per_point().ceil().clamp(1., 3.) as usize;
    let key = Id::unique(("spoiler-tile", kind as u8, scale));
    let prefs = super::power::effective(ctx);
    let frame = if prefs.interface && prefs.chat_spoiler {
        let millis = ctx.input(|i| (i.time * 1000.) as usize);
        ctx.request_repaint_after(Duration::from_millis((TICK - millis % TICK) as u64));
        (millis / TICK) % FRAMES
    } else {
        0
    };
    let cached = ctx.data(|d| d.get_temp::<(usize, TextureHandle)>(key));
    let texture = if let Some((previous, mut handle)) = cached {
        if previous == frame {
            return handle;
        }
        handle.set(mask(kind, frame, scale), TextureOptions::NEAREST_REPEAT);
        handle
    } else {
        ctx.load_texture(
            "spoiler-mess",
            mask(kind, frame, scale),
            TextureOptions::NEAREST_REPEAT,
        )
    };
    ctx.data_mut(|d| d.insert_temp(key, (frame, texture.clone())));
    texture
}

pub(super) fn fill(painter: &Painter, rect: Rect, kind: Kind, color: Color32) {
    if !rect.is_positive() || !painter.clip_rect().intersects(rect) {
        return;
    }
    let tile = texture(painter.ctx(), kind);
    painter.image(
        tile.id(),
        rect,
        Rect::from_min_size(Pos2::ZERO, rect.size() / SIDE as f32),
        color,
    );
}

pub(super) fn inline_texture(ctx: &Context, key: Id, image: &image::RgbaImage) -> TextureHandle {
    type Recent = std::collections::VecDeque<(Id, TextureHandle)>;
    let cache = Id::unique("blurred-inline-thumbnails");
    let existing = ctx.data_mut(|data| {
        let entries = data.get_temp_mut_or_default::<Recent>(cache);
        entries
            .iter()
            .find(|(id, _)| *id == key)
            .map(|(_, tex)| tex.clone())
    });
    existing.unwrap_or_else(|| {
        let tex = super::assets::load_image(ctx, "inline-thumbnail", image.clone());
        ctx.data_mut(|data| {
            let entries = data.get_temp_mut_or_default::<Recent>(cache);
            entries.push_front((key, tex.clone()));
            entries.truncate(64);
        });
        tex
    })
}

/// The picture layer is only a blurred Telegram thumbnail. The particle tile
/// repeats independently of the aspect ratio and respects album corners.
pub(super) fn image(
    painter: &Painter,
    rect: Rect,
    radii: egui::CornerRadius,
    key: Id,
    thumbnail: Option<&image::RgbaImage>,
    alpha: f32,
) {
    if alpha <= 0. || !painter.clip_rect().intersects(rect) {
        return;
    }
    let ctx = painter.ctx();
    let white = Color32::WHITE.gamma_multiply(alpha);
    if let Some(image) = thumbnail {
        let tex = inline_texture(ctx, key, image);
        let uv = super::chats::media_uv(&tex, rect);
        painter.add(egui::epaint::RectShape::filled(rect, radii, white).with_texture(tex.id(), uv));
    } else {
        painter.rect_filled(
            rect,
            radii,
            super::theme::color("windowBgOver").gamma_multiply(alpha),
        );
    }
    let tile = texture(ctx, Kind::Image);
    let uv = Rect::from_min_size(Pos2::ZERO, rect.size() / SIDE as f32);
    painter.add(egui::epaint::RectShape::filled(rect, radii, white).with_texture(tile.id(), uv));
}

// A spoiler can straddle font changes, surrogate pairs, hard line breaks
// and quotes. Follow laid out glyphs, never approximate from byte counts.
fn runs(galley: &Galley, text: &TextWithEntities, mut emit: impl FnMut(Rect)) {
    let mut ranges = text
        .entities
        .iter()
        .filter_map(|entity| {
            (matches!(entity.kind, EntityKind::Spoiler) && entity.range.length > 0)
                .then_some(entity.range)
        })
        .collect::<Vec<_>>();
    if ranges.is_empty() {
        return;
    }
    ranges.sort_unstable_by_key(|range| range.offset);
    let mut ranges = ranges.into_iter().peekable();
    let mut offset = 0usize;
    for row in &galley.rows {
        let mut start = None;
        let mut end = 0.;
        let rect = |x: f32, till: f32| {
            Rect::from_min_size(row.pos + vec2(x, 0.), vec2(till - x, row.size.y))
        };
        for glyph in &row.glyphs {
            let next = offset + glyph.chr.len_utf16();
            while ranges
                .peek()
                .is_some_and(|span| span.offset.saturating_add(span.length) <= offset)
            {
                ranges.next();
            }
            if ranges.peek().is_some_and(|span| span.offset < next) && row.size.y > 0. {
                start.get_or_insert(glyph.pos.x);
                end = glyph.pos.x + glyph.advance_width;
            } else if let Some(x) = start.take() {
                emit(rect(x, end));
            }
            offset = next;
        }
        if let Some(x) = start {
            emit(rect(x, end));
        }
        if ranges.peek().is_none() {
            break;
        }
        offset += usize::from(row.ends_with_newline);
    }
}

pub(super) fn cover(
    painter: &Painter,
    at: Pos2,
    galley: &Galley,
    text: &TextWithEntities,
    ink: Color32,
    pointer: Option<Pos2>,
) -> bool {
    let mut hit = false;
    runs(galley, text, |area| {
        let rect = area
            .translate(at.to_vec2())
            .intersect(Rect::from_min_size(at, galley.size()));
        hit |= pointer.is_some_and(|p| rect.contains(p));
        fill(painter, rect, Kind::Text, ink);
    });
    hit
}

pub(super) fn reveal(ctx: &Context, id: Id) {
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|data| {
        data.insert_temp(id, true);
        data.insert_temp(id.with("fade"), now);
    });
    ctx.request_repaint();
}

pub(super) fn opacity(ctx: &Context, id: Id, revealed: bool) -> f32 {
    if !revealed {
        return 1.;
    }
    let key = id.with("fade");
    let Some(start) = ctx.data(|d| d.get_temp::<f64>(key)) else {
        return 0.;
    };
    let elapsed = ctx.input(|i| i.time) - start;
    if elapsed >= FADE || !super::power::effective(ctx).interface {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return 0.;
    }
    ctx.request_repaint();
    (1. - elapsed.max(0.) / FADE) as f32
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct OpenHistory {
    account: i64,
    peer: Option<i64>,
    topic: Option<i32>,
    root: Option<(i64, i32)>,
}

fn window_key(ctx: &Context) -> Id {
    Id::unique(("revealed-spoilers", ctx.viewport_id()))
}

/// Equivalent of Session::hideShownSpoilers on leaving a conversation.
pub(super) fn sync(ctx: &Context, app: &crate::app::RAyugramApp) {
    let next = OpenHistory {
        account: app.account.id,
        peer: app.selected_chat,
        topic: app.selected_chat.and_then(|chat| app.composer_topic(chat)),
        root: app.channel_tools.discussion.as_ref().map(|d| d.source),
    };
    let key = window_key(ctx);
    ctx.data_mut(|d| {
        let (old, epoch) = d.get_temp::<(OpenHistory, u64)>(key).unwrap_or_default();
        if old != next {
            d.insert_temp(key, (next, epoch.wrapping_add(1)));
        }
    });
}

pub(super) fn message_id(
    ctx: &Context,
    account: i64,
    chat: i64,
    message: &crate::model::Message,
    kind: Kind,
) -> Id {
    let key = window_key(ctx);
    let epoch = ctx
        .data(|d| d.get_temp::<(OpenHistory, u64)>(key))
        .map_or(0, |v| v.1);
    key.with((
        epoch,
        account,
        chat,
        message.id,
        message.edit_date,
        kind as u8,
    ))
}
