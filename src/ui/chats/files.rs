//! Shared verified catalog. History actions are always bound to this account.
use crate::{app::RAyugramApp, model::Message, storage::downloads::Row};
use eframe::egui;

pub(in crate::ui) mod song;

pub(in crate::ui) fn refresh(app: &mut RAyugramApp) {
    if app.downloads.is_none() || app.ayu.streamer_mode {
        app.storage_ui.history_files = None;
        return;
    }
    let mut panel = app.storage_ui.history_files.take().unwrap_or_default();
    panel.update_history(app);
    app.storage_ui.history_files = Some(panel);
}

pub(in crate::ui) fn row<'a>(app: &'a RAyugramApp, chat: i64, m: &Message) -> Option<&'a Row> {
    if m.local_deleted || app.ayu.streamer_mode {
        return None;
    }
    let media = m
        .media
        .as_ref()
        .filter(|media| media.ttl_seconds.is_none() && !media.archived)?;
    app.storage_ui
        .history_files
        .as_ref()?
        .shared_row(app.account.id, chat, m.id, media.id)
}

pub(in crate::ui) fn open(app: &mut RAyugramApp, chat: i64, m: &Message, reveal: bool) {
    if !app.allows_copy(chat, m) {
        return;
    }
    let Some(id) = row(app, chat, m).filter(|r| !r.active()).map(|r| r.id) else {
        return;
    };
    if let Some(mut panel) = app.storage_ui.history_files.take() {
        panel.shared_file(app, id, reveal);
        app.storage_ui.history_files = Some(panel);
    }
}

pub(super) fn warning(root: &egui::Ui, app: &mut RAyugramApp) {
    if let Some(mut panel) = app.storage_ui.history_files.take() {
        panel.shared_warning(root, app);
        app.storage_ui.history_files = Some(panel);
    }
}

use super::{MainAction, MediaKind, MediaPreview, bubble, paint_icon, palette_color, semibold};
use crate::telegram::settings_security::labels::tr;
use egui::{Color32, FontId, Rect, Sense, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Operation {
    Open,
    Choose,
    Reveal,
    Cancel,
}

pub(super) fn local(app: &mut RAyugramApp, chat: i64, msg: i32, media: i64, act: Operation) {
    let Some(message) = app
        .message_for_action(chat, msg)
        .filter(|m| m.preview_media_id() == Some(media))
    else {
        return;
    };
    let Some(file) = row(app, chat, message) else {
        return;
    };
    if act == Operation::Cancel {
        file.cancel();
        return;
    }
    if file.active() || !app.allows_copy(chat, message) {
        return;
    }
    let id = file.id;
    if let Some(mut panel) = app.storage_ui.history_files.take() {
        panel.open_shared(app, id, act == Operation::Reveal, act == Operation::Choose);
        app.storage_ui.history_files = Some(panel);
    }
}

pub(in crate::ui) fn progress(ready: u64, total: u64) -> String {
    let ready = ready.min(total);
    let (unit, divisor) = if total >= 1024 * 1024 {
        ("MB", 1024 * 1024)
    } else if total >= 1024 {
        ("KB", 1024)
    } else {
        ("B", 1)
    };
    let number = |bytes: u64| {
        if divisor > 1024 {
            format!("{}.{}", bytes / divisor, (bytes % divisor) * 10 / divisor)
        } else {
            (bytes / divisor).to_string()
        }
    };
    tr("lng_save_downloaded", "{ready} / {total} {mb}")
        .replace("{ready}", &number(ready))
        .replace("{total}", &number(total))
        .replace("{mb}", unit)
}
pub(super) fn title(media: &MediaPreview) -> String {
    if let Some(doc) = media.song.as_deref() {
        return crate::telegram::peer_info::music::title(doc);
    }
    media
        .file_name
        .clone()
        .unwrap_or_else(|| media.kind.label().to_owned())
}
pub(super) fn music_status(
    app: &RAyugramApp,
    key: (i64, i32),
    media: &MediaPreview,
    file: Option<&Row>,
) -> String {
    if media.song.is_some()
        && let Some(at) = app.extras.music.elapsed(key, media.id)
    {
        let total = media.duration.unwrap_or_default().max(0.) as i32;
        return format!("{} / {}", time(at.min(total)), time(total));
    }
    subtitle(media, file)
}
pub(in crate::ui) fn voice_status(media: &MediaPreview, at: u64, playing: bool) -> String {
    if playing {
        let total = media.duration.unwrap_or_default().max(0.) as i32;
        format!("{} / {}", time(at as i32), time(total))
    } else if let Some(size) = media.file_size.filter(|s| *s > 0) {
        format!(
            "{}, {}",
            time(at as i32),
            crate::media::presentation::format_file_size(size)
        )
    } else {
        time(at as i32)
    }
}
pub(in crate::ui) fn time(s: i32) -> String {
    let s = s.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
pub(super) fn subtitle(media: &MediaPreview, file: Option<&Row>) -> String {
    let size = media
        .file_size
        .map(crate::media::presentation::format_file_size)
        .unwrap_or_else(|| media.kind.label().into());
    if let Some(file) = file.filter(|f| f.active()) {
        let total = if file.total != 0 {
            file.total
        } else {
            media.file_size.unwrap_or(0)
        };
        return if total > 0 {
            progress(file.received(), total)
        } else {
            crate::media::presentation::format_file_size(file.received())
        };
    }
    match media.duration {
        Some(time) => {
            let duration = self::time(time.round() as i32);
            if file.is_some() {
                duration
            } else {
                format!("{duration}, {size}")
            }
        }
        None => size,
    }
}
pub(super) fn widths(
    ui: &egui::Ui,
    app: &RAyugramApp,
    media: &MediaPreview,
    thumbnail: bool,
    font_size: f32,
    info: f32,
) -> (f32, f32) {
    let title = title(media);
    let title = super::info_label_width(
        ui,
        app.display_text(&title).to_owned(),
        &semibold(font_size),
    );
    let measure = |s| super::info_label_width(ui, s, &FontId::proportional(font_size));
    let status = measure(subtitle(media, None));
    let largest = media
        .file_size
        .map_or(status, |total| measure(progress(total, total)).max(status));
    let margins = if thumbnail {
        bubble::MSG_FILE_THUMBED_PADDING_LEFT
            + bubble::MSG_FILE_THUMBED_SIZE
            + bubble::MSG_FILE_THUMBED_SKIP
            + bubble::MSG_FILE_THUMBED_PADDING_RIGHT
    } else {
        bubble::MSG_FILE_PADDING_LEFT
            + bubble::MSG_FILE_THUMB_SIZE
            + bubble::MSG_FILE_THUMB_SKIP
            + bubble::MSG_FILE_PADDING_RIGHT
    };
    // Document::countOptimalSize uses the message padding for status
    // and the file layout padding for the name.
    let right = if thumbnail {
        0.
    } else {
        info + super::MSG_PADDING_X - bubble::MSG_FILE_PADDING_RIGHT
    };
    (
        (margins + title.max(largest + right)).ceil(),
        (margins + right + status).ceil(),
    )
}

pub(super) fn paint_icon_for(
    ui: &egui::Ui,
    app: &RAyugramApp,
    rect: Rect,
    file: Option<&Row>,
    protected: bool,
    music: bool,
) {
    let center = rect.center();
    let size = 32.;
    let mask = if let Some(file) = file.filter(|f| f.active()) {
        let ratio = (file.received() as f32 / file.total.max(1) as f32).clamp(0.01, 1.);
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = std::f32::consts::TAU * ratio;
        ui.painter().add(egui::Shape::line(
            (0..=48)
                .map(|i| {
                    center
                        + Vec2::angled(start + sweep * i as f32 / 48.) * (rect.height() * 0.5 - 3.)
                })
                .collect(),
            egui::Stroke::new(2., Color32::WHITE),
        ));
        crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "history_file_cancel",
            crate::ui::channel_tools::resource!("history_file_cancel"),
        )
    } else if music {
        crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "history_file_play",
            crate::ui::channel_tools::resource!("history_file_play"),
        )
    } else if file.is_some() || protected {
        crate::ui::assets::load_adaptive_mask(
            ui.ctx(),
            "history_file_document",
            crate::ui::channel_tools::resource!("history_file_document"),
        )
    } else {
        app.assets.history_file_download.clone()
    };
    paint_icon(
        ui.painter(),
        &mask,
        Rect::from_center_size(center, Vec2::splat(size)),
        Color32::WHITE,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn interact(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    m: &Message,
    rect: Rect,
    id: egui::Id,
    thumb: Rect,
    link: Option<Rect>,
    file: Option<&Row>,
    out: &mut Vec<MainAction>,
) {
    let Some(media) = m.media.as_ref() else {
        return;
    };
    if media.ttl_seconds.is_some() || media.spoiler || app.ayu.streamer_mode {
        return;
    }
    let known = file.is_some();
    let running = file.is_some_and(Row::active);
    if app.pending_message_actions.contains(&(chat, m.id)) && !running {
        return;
    }
    let protected = !app.allows_copy(chat, m) || m.local_deleted;
    if media.song.is_some() && !m.local_deleted && !media.archived {
        song::interact(
            ui,
            chat,
            m.id,
            media.id,
            rect,
            id,
            thumb,
            !protected && (!known || running),
            running,
            out,
        );
        return;
    }
    let preview = super::super::media_view::openable(app, m);
    let can_play = media.kind == MediaKind::Audio;
    let hit = |r: Rect, salt: &str| {
        ui.interact(r, id.with(salt), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    let local = |op| MainAction::LocalFile(chat, m.id, media.id, op);
    let download = || MainAction::DownloadMedia(chat, m.id, media.id);
    // Keep the inner circle and the "open with" link above the body hit region.
    let body = (!running && (!protected || preview)).then(|| hit(rect, "open-file"));
    if let Some(link) = link.filter(|_| !protected) {
        let button = hit(link, "file-link");
        if button.hovered() {
            ui.painter().hline(
                link.x_range(),
                link.bottom() - 2.,
                egui::Stroke::new(1., palette_color("windowActiveTextFg")),
            );
        }
        if button.clicked() {
            out.push(if running {
                local(Operation::Cancel)
            } else if known {
                local(Operation::Choose)
            } else {
                download()
            });
            return;
        }
    }
    if running {
        if hit(thumb, "cancel").clicked() {
            out.push(local(Operation::Cancel));
        }
    } else if body.is_some_and(|r| r.clicked()) {
        let show = preview
            && (can_play
                || protected
                || link.is_some()
                    && media
                        .mime_type
                        .as_deref()
                        .is_some_and(|s| s.starts_with("image/")));
        out.push(if show {
            MainAction::OpenMedia(chat, m.id)
        } else if known {
            local(Operation::Open)
        } else {
            download()
        });
    }
}

pub(super) fn context(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: i64,
    m: &Message,
    actions: &mut Vec<MainAction>,
) {
    if app.ayu.streamer_mode || m.local_deleted || !app.allows_copy(chat, m) {
        return;
    }
    let Some(media) = m.media.as_ref().filter(|f| f.geo.is_none() && !f.spoiler) else {
        return;
    };
    let file = row(app, chat, m);
    let running = file.is_some_and(Row::active);
    let local = |op| MainAction::LocalFile(chat, m.id, media.id, op);
    if running {
        if super::message_menu_item(
            ui,
            "cancel",
            tr("lng_context_cancel_download", "Отменить загрузку"),
        ) {
            actions.push(local(Operation::Cancel));
            ui.close();
        }
    } else {
        if file.is_some()
            && media.kind != MediaKind::Photo
            && super::message_menu_item(
                ui,
                "show_in_folder",
                tr("lng_context_show_in_folder", "Открыть папку с файлом"),
            )
        {
            actions.push(local(Operation::Reveal));
            ui.close();
        }
        if !app.pending_message_actions.contains(&(chat, m.id)) {
            use crate::ui::extras::{self, music::save};
            if save::has_submenu(app, chat, m) {
                if let Some(act) = save::submenu(ui, app, chat, m) {
                    actions.push(MainAction::Extra(extras::Action::Music(act)));
                }
            } else if super::message_menu_item(
                ui,
                "download",
                tr("lng_context_save_file", "Сохранить как..."),
            ) {
                actions.push(MainAction::SaveAs(chat, m.id, media.id));
                ui.close();
            }
        }
    }
    if matches!(media.kind, MediaKind::Audio | MediaKind::Document)
        && media.voice_waveform.is_none()
        && let Some(name) = media.file_name.as_ref().filter(|s| !s.is_empty())
        && super::message_menu_item(
            ui,
            "copy",
            tr("lng_context_copy_filename", "Копировать название"),
        )
    {
        ui.ctx().copy_text(name.clone());
        ui.close();
    }
}

#[cfg(all(test, windows))]
mod tests;
