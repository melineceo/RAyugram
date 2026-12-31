//! OverlayWidget::showSaveMsgToast. Use the actual destination returned by
//! the transfer, including Save As and any filename collision suffix.
use super::*;
use crate::telegram::settings_security::labels::tr;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(in crate::ui) struct Notice {
    start: Instant,
    path: Option<PathBuf>,
    message: String,
}

impl Notice {
    pub(in crate::ui) fn saved(path: PathBuf, video: bool) -> Self {
        let message = if video {
            tr(
                "lng_mediaview_video_saved_to",
                "Видео сохранено в папку {downloads}",
            )
        } else {
            tr(
                "lng_mediaview_saved_to",
                "Изображение сохранено в папку {downloads}",
            )
        };
        Self {
            start: Instant::now(),
            path: Some(path),
            message: message.into(),
        }
    }
    pub(in crate::ui) fn error(message: String) -> Self {
        Self {
            start: Instant::now(),
            path: None,
            message,
        }
    }
    pub(in crate::ui) fn show(ui: &egui::Ui, bounds: Rect, notice: &mut Option<Self>) {
        let Some(value) = notice else {
            return;
        };
        let t = value.start.elapsed().as_secs_f32();
        let intro = crate::ui::power::interface_duration(ui.ctx(), 0.2);
        let end = 2. + intro;
        let outro = crate::ui::power::interface_duration(ui.ctx(), 2.5);
        if t >= end + outro {
            *notice = None;
            return;
        }
        let alpha = if t < intro {
            t / intro
        } else if t > end {
            1. - (t - end) / outro
        } else {
            1.
        };
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if alpha < 1. { 16 } else { 100 }));
        let ink = color("mediaviewSaveMsgFg");
        let mut job = egui::text::LayoutJob::default();
        let font = FontId::proportional(16.);
        let mut append =
            |text: &str, fg| job.append(text, 0., egui::TextFormat::simple(font.clone(), fg));
        if let Some((before, after)) = value
            .message
            .split_once("{downloads}")
            .filter(|_| value.path.is_some())
        {
            append(before, ink);
            append(
                tr("lng_mediaview_downloads", "«Загрузки»"),
                color("mediaviewTextLinkFg"),
            );
            append(after, ink);
        } else {
            append(&value.message, ink);
        }
        job.wrap.max_width = (bounds.width() - 94.).max(1.);
        job.wrap.max_rows = 3;
        let mut p = ui.painter().clone();
        p.set_opacity(alpha.clamp(0., 1.));
        let galley = p.layout_job(job);
        let left = if value.path.is_some() { 55. } else { 29. };
        let r = Rect::from_center_size(bounds.center(), galley.size() + vec2(left + 29., 39.));
        p.rect_filled(r, 8., color("mediaviewSaveMsgBg"));
        p.galley(r.min + vec2(left, 19.), galley, ink);
        if let Some(path) = value.path.as_ref() {
            let tex = assets::load_adaptive_mask(
                ui.ctx(),
                "mediaview/save_check",
                resource!("mediaview/save_check"),
            );
            assets::paint_icon(
                &p,
                &tex,
                Rect::from_min_size(r.min + vec2(23., 21.), Vec2::splat(18.)),
                ink,
            );
            if ui
                .interact(r, ui.scope_id().with("reveal-saved-media"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *notice = crate::storage::downloads::opener::reveal_file(path)
                    .err()
                    .map(|e| Self::error(e.to_string()));
            }
        }
    }
}

pub(crate) fn downloaded(
    app: &mut RAyugramApp,
    chat: i64,
    id: i32,
    path: &std::path::Path,
) -> bool {
    if id <= 0 {
        return false;
    }
    let Some(view) = app
        .media_viewer
        .as_mut()
        .filter(|v| v.chat.id == chat && v.message.id == id)
    else {
        return false;
    };
    let video = matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("mp4" | "webm" | "mov" | "mkv")
    );
    if !video
        && !matches!(
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("jpg" | "jpeg" | "png" | "webp")
        )
    {
        return false;
    }
    view.notice = Some(Notice::saved(path.to_path_buf(), video));
    true
}
