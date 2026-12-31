//! HistoryView::Document. The play and file download targets are separate.
use super::*;
use crate::ui::{channel_tools::resource, extras};
use egui::{Pos2, Stroke};
const CORNER: f32 = 20.;
fn corner(rect: Rect) -> Rect {
    Rect::from_min_size(rect.min + Vec2::splat(28.), Vec2::splat(CORNER))
}
fn mask(ui: &egui::Ui, name: &'static str, source: [&'static [u8]; 3]) -> egui::TextureHandle {
    crate::ui::assets::load_adaptive_mask(ui.ctx(), name, source)
}
fn progress(p: &egui::Painter, at: Pos2, radius: f32, position: f32, width: f32) {
    let turns = position.clamp(0.025, 1.);
    p.add(egui::Shape::line(
        (0..=48)
            .map(|i| {
                at + Vec2::angled((turns * i as f32 / 48. - 0.25) * std::f32::consts::TAU) * radius
            })
            .collect(),
        Stroke::new(width, Color32::WHITE),
    ));
}
pub(in crate::ui) fn playback_icon(
    ui: &egui::Ui,
    painter: &egui::Painter,
    center: Pos2,
    state: Option<(bool, Option<f32>)>,
) {
    let glyph = match state {
        Some((_, Some(p))) => {
            progress(painter, center, 19., p, 3.);
            mask(ui, "history_file_cancel", resource!("history_file_cancel"))
        }
        Some((true, None)) => mask(ui, "history_file_pause", resource!("history_file_pause")),
        _ => mask(ui, "history_file_play", resource!("history_file_play")),
    };
    paint_icon(
        painter,
        &glyph,
        Rect::from_center_size(center, Vec2::splat(32.)),
        Color32::WHITE,
    );
}
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::chats) fn paint(
    ui: &egui::Ui,
    app: &RAyugramApp,
    key: (i64, i32),
    message: &Message,
    media: &MediaPreview,
    thumb: Rect,
    outgoing: bool,
    file: Option<&Row>,
    out: &mut Vec<MainAction>,
) {
    let player = &app.extras.music;
    let doc = media.song.as_deref().unwrap();
    let safe = !media.spoiler
        && media.ttl_seconds.is_none()
        && !app.ayu.streamer_mode
        && !message.local_deleted;
    if safe && player.need_ids() {
        out.push(MainAction::Extra(extras::Action::Music(
            extras::music::Action::Refresh,
        )));
    }
    if safe && player.needs_cover(doc) {
        out.push(MainAction::Extra(extras::Action::Music(
            extras::music::Action::Art(doc.clone(), crate::telegram::extras::CoverPolicy::Message),
        )));
    }
    let cover = safe.then(|| player.art(media.id)).flatten();
    let badge = corner(thumb);
    let downloading = file.filter(|r| r.active());
    let visible = safe
        && !app.extras.rendering_shot
        && app.allows_copy(key.0, message)
        && file.is_none_or(|r| r.active());
    let hover = ui.rect_contains_pointer(thumb) && !(visible && ui.rect_contains_pointer(badge));
    let bg = palette_color(match (outgoing, hover) {
        (true, true) => "msgFileOutBgOver",
        (false, true) => "msgFileInBgOver",
        (true, false) => "msgFileOutBg",
        (false, false) => "msgFileInBg",
    });
    let painter = ui.painter();
    let center = thumb.center();
    if let Some(texture) = cover {
        crate::ui::chats::paint_rounded_texture(painter, texture, thumb, 22.into());
        painter.circle_filled(
            center,
            22.,
            Color32::from_black_alpha(if hover { 125 } else { 102 }),
        );
    } else {
        painter.circle_filled(center, 22., bg);
    }
    playback_icon(ui, painter, center, player.message_state(key, media.id));
    if visible {
        let c = badge.center();
        painter.circle(
            c,
            10.,
            palette_color(if outgoing {
                "msgFileOutBg"
            } else {
                "msgFileInBg"
            }),
            (
                1.,
                palette_color(if outgoing { "msgOutBg" } else { "msgInBg" }),
            ),
        );
        let icon = if let Some(row) = downloading {
            progress(
                painter,
                c,
                7.5,
                row.received() as f32 / row.total.max(1) as f32,
                1.5,
            );
            mask(
                ui,
                "history_audio_cancel",
                resource!("history_audio_cancel"),
            )
        } else {
            mask(
                ui,
                "history_audio_download",
                resource!("history_audio_download"),
            )
        };
        paint_icon(
            painter,
            &icon,
            Rect::from_center_size(c, Vec2::splat(12.)),
            Color32::WHITE,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn interact(
    ui: &egui::Ui,
    chat: i64,
    msg: i32,
    media: i64,
    rect: Rect,
    id: egui::Id,
    thumb: Rect,
    can_download: bool,
    active: bool,
    out: &mut Vec<MainAction>,
) {
    let hit = ui
        .interact(rect, id.with("song"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked() {
        out.push(
            if can_download
                && hit
                    .interact_pointer_pos()
                    .is_some_and(|at| corner(thumb).contains(at))
            {
                if active {
                    MainAction::LocalFile(chat, msg, media, Operation::Cancel)
                } else {
                    MainAction::DownloadMedia(chat, msg, media)
                }
            } else {
                MainAction::OpenMedia(chat, msg)
            },
        );
    }
}
