//! Attached document vs. external poster in HistoryView::WebPage.
use super::*;
use crate::ui::chats::{media_badge, paint_rounded_texture, reply};
use egui::Align2;

pub(super) fn playable(m: &MediaPreview) -> bool {
    matches!(m.kind, MediaKind::Video | MediaKind::Gif)
        && !m.round
        && !m.spoiler
        && m.ttl_seconds.is_none()
}

// Gif::countThumbSize / countCurrentSize. The caption of the enclosing
// message sets a minimum width. Only expand the height by up to one third.
pub(super) fn size(media: &MediaPreview, available: f32, caption_width: f32) -> Vec2 {
    let bound = if media.kind == MediaKind::Gif {
        320.
    } else {
        430.
    };
    let limit = available.min(bound).max(1.);
    let scale = (limit / media.width.max(1) as f32)
        .min(bound / media.height.max(1) as f32)
        .min(1.);
    let w = (media.width as f32 * scale).floor().max(1.);
    let h = (media.height as f32 * scale).floor().max(1.);
    let width = w
        .max(100.)
        .max(caption_width.floor() + 2. * super::super::MSG_PADDING_X)
        .min(limit);
    let height = h.max(100.);
    vec2(
        width,
        height.max((width * h / w).floor().min((height * 4. / 3.).floor())),
    )
}

fn time(seconds: f64) -> String {
    let s = seconds.ceil().max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn play_icon(ui: &egui::Ui, app: &RAyugramApp, rect: Rect, youtube: bool) {
    let p = ui.painter_at(rect);
    let at = |size| Rect::from_center_size(rect.center(), size);
    if youtube {
        let bg = assets::load_adaptive_mask(
            ui.ctx(),
            "link-youtube-bg",
            resource!("media_youtube_play_bg"),
        );
        let fg = assets::load_adaptive_mask(
            ui.ctx(),
            "link-youtube-play",
            resource!("media_youtube_play"),
        );
        paint_icon(
            &p,
            &bg,
            at(vec2(72., 50.)),
            palette_color("youtubePlayIconBg"),
        );
        paint_icon(
            &p,
            &fg,
            at(vec2(24., 26.)),
            palette_color("youtubePlayIconFg"),
        );
    } else {
        paint_icon(
            &p,
            &app.assets.video_play_bg,
            at(Vec2::splat(60.)),
            palette_color("videoPlayIconBg"),
        );
        paint_icon(
            &p,
            &app.assets.video_play,
            at(Vec2::splat(36.)),
            palette_color("videoPlayIconFg"),
        );
    }
}

pub(super) fn poster(
    ui: &egui::Ui,
    app: &RAyugramApp,
    site: &str,
    media: &MediaPreview,
    rect: Rect,
) {
    play_icon(ui, app, rect, site == "YouTube");
    if let Some(duration) = media.duration {
        media_badge(
            ui,
            rect.right_bottom() - Vec2::splat(4.),
            Align2::RIGHT_BOTTOM,
            time(duration),
        );
    }
}

pub(super) fn paint(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    media: &MediaPreview,
    rect: Rect,
    actions: &mut Vec<MainAction>,
) {
    let animate = !message.local_deleted
        && !app.extras.rendering_shot
        && crate::ui::auto_download::allowed(app, chat, media);
    #[cfg(windows)]
    let stream = if animate
        && let Some(item) = crate::ui::auto_download::Visible::new(chat.id, message.id, media)
    {
        actions.push(MainAction::InlineVideo(item));
        app.autoplay
            .texture(item)
            .map(|t| (t, app.autoplay.progress(item)))
    } else {
        None
    };
    #[cfg(not(windows))]
    let stream: Option<(&egui::TextureHandle, Option<f32>)> = None;

    let key = (chat.id, message.id);
    let p = ui.painter_at(rect);
    let radius = egui::CornerRadius::same(3);
    if let Some((frame, _)) = stream {
        paint_rounded_texture(&p, frame, rect, radius);
    } else if let Some(content) = app.media_content.get(&key) {
        let (texture, delay) = content.frame(animate);
        paint_rounded_texture(&p, texture, rect, radius);
        if let Some(delay) = delay {
            ui.ctx().request_repaint_after(delay);
        }
        actions.push(MainAction::TouchMedia(chat.id, message.id));
    } else {
        reply::paint_thumbnail(ui, app, chat.id, message.id, media, rect, actions);
    }
    if app.extras.rendering_shot {
        return;
    }
    if media.kind == MediaKind::Gif {
        media_badge(
            ui,
            rect.left_top() + Vec2::splat(4.),
            Align2::LEFT_TOP,
            "GIF".into(),
        );
    } else {
        if stream.is_none() {
            play_icon(ui, app, rect, false);
        }
        if let Some(duration) = media.duration {
            status(
                ui,
                rect,
                duration,
                stream.and_then(|(_, progress)| progress),
            );
        }
    }
}

// PaintVideoCornerStatus and PaintVideoTimestampMark share the same stream clock.
pub(in crate::ui::chats) fn status(
    ui: &egui::Ui,
    rect: Rect,
    duration: f64,
    progress: Option<f32>,
) {
    let p = ui.painter_at(rect);
    let pos = rect.left_top() + Vec2::splat(4.);
    let Some(progress) = progress else {
        media_badge(ui, pos, Align2::LEFT_TOP, time(duration));
        return;
    };
    let color = palette_color("msgDateImgFg");
    let label = p.layout_no_wrap(
        time(duration * (1. - f64::from(progress))),
        FontId::proportional(13.),
        color,
    );
    let badge = Rect::from_min_size(pos, vec2(label.size().x.round() + 16. + 22., 22.));
    p.rect_filled(badge, 11., palette_color("msgDateImgBg"));
    p.galley(pos + vec2(8., 2.), label, color);
    let mute = assets::load_adaptive_mask(ui.ctx(), "inline-volume-mute", resource!("volume_mute"));
    paint_icon(
        &p,
        &mute,
        Rect::from_min_size(pos2(badge.right() - 24., pos.y + 4.), vec2(15., 13.)),
        palette_color("historyFileThumbIconFg"),
    );
    let line = Rect::from_min_max(rect.left_bottom() - vec2(0., 4.), rect.max);
    let edge = rect.left() + 3. + ((rect.width() - 6.).max(0.) * progress).round();
    let rounding = egui::CornerRadius {
        sw: 3,
        se: 3,
        ..Default::default()
    };
    for (x1, x2, role) in [
        (line.left(), edge, "windowBgActive"),
        (edge, line.right(), "mediaviewPlaybackProgressFg"),
    ] {
        let clip = Rect::from_min_max(pos2(x1, line.top()), pos2(x2, line.bottom()));
        p.with_clip_rect(clip)
            .rect_filled(line, rounding, palette_color(role));
    }
}
