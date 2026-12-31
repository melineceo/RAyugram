//! HistoryView::Gif (video messages) and the shared voice-to-text control.
use super::*;
#[cfg(windows)]
pub(super) mod floating;
#[cfg(windows)]
use crate::ui::voice::round;
use crate::ui::{assets, channel_tools::resource, voice::notes};
use egui::{pos2, vec2};

pub(super) fn transcript(
    app: &RAyugramApp,
    chat: i64,
    message: &Message,
) -> Option<crate::text::entities::TextWithEntities> {
    if app.ayu.streamer_mode || app.extras.rendering_shot || !notes::available(message) {
        return None;
    }
    let media = message.media.as_ref()?;
    let key = (chat, message.id);
    let mut text = app.notes.text(key, media)?.to_owned();
    if text != "…" && app.notes.partial(key) {
        text.push('…');
    }
    if !message.text.is_empty() {
        text.push('\n');
        text.push_str(&message.text);
    }
    Some(crate::text::entities::TextWithEntities::plain(text))
}

pub(super) fn date_anchor(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    mut rect: Rect,
    right: bool,
    font: f32,
) -> Rect {
    if !right
        && message
            .media
            .as_ref()
            .is_some_and(|m| m.kind == MediaKind::Sticker)
    {
        let info = bottom_info_width(ui, chat, message, app, font).0;
        rect.max.x = (rect.right() + 6. + info + 16.).min(ui.clip_rect().right() - 16.);
        return rect;
    }
    if !message.media.as_ref().is_some_and(|m| m.round) {
        return rect;
    }
    if !right {
        let info = bottom_info_width(ui, chat, message, app, font).0;
        rect.max.x = (rect.right() + info - 18.).min(ui.clip_rect().right() - 16.);
    }
    rect.max.y -= 4.;
    rect
}

fn control_rect(anchor: Rect, max_right: f32, right: bool, share: bool) -> Rect {
    let size = Vec2::splat(32.);
    if right && !share {
        return Rect::from_min_size(anchor.left_bottom() - vec2(32., 32.), size);
    }
    let mut x = if right {
        anchor.left() - 45.
    } else {
        anchor.right() + 13.
    };
    let mut bottom = anchor.bottom() - 5. - if share { 32. } else { 0. };
    if x + size.x > max_right {
        x = anchor.right() - 36.;
        bottom -= 26.;
    }
    Rect::from_min_size(pos2(x, bottom - size.y), size)
}

pub(super) fn show_transcribe(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    rect: Rect,
    actions: &mut Vec<MainAction>,
) -> bool {
    if !notes::available(message)
        || app.ayu.streamer_mode
        || app.extras.rendering_shot
        || !ui.is_rect_visible(rect)
    {
        return false;
    }
    if !app.account.premium && app.notes.needs_trials() {
        actions.push(MainAction::VoiceTrials);
    }
    let media = message.media.as_ref().unwrap();
    app.notes
        .can_show(app.account.premium, chat.marks.group_level, media)
}

pub(super) fn toggle(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    rect: Rect,
    fast: bool,
    actions: &mut Vec<MainAction>,
) {
    let key = (chat.id, message.id);
    let Some(media) = message.media.as_ref() else {
        return;
    };
    let opened = app.notes.text(key, media).is_some();
    let loading = app.notes.loading(key);
    let lock = !opened
        && !loading
        && app
            .notes
            .locked(app.account.premium, chat.marks.group_level);
    let hit = ui
        .interact(
            rect,
            egui::Id::unique(("voice-as-text", key)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let out = outgoing_layout(chat, message);
    let ink = palette_color(if fast {
        "msgServiceFg"
    } else if out {
        "msgFileOutBg"
    } else {
        "msgFileInBg"
    });
    let pressed = hit.is_pointer_button_down_on();
    let bg = if fast {
        palette_color(if pressed {
            "msgServiceBgSelected"
        } else {
            "msgServiceBg"
        })
    } else {
        ink.gamma_multiply(if pressed {
            0.3
        } else if out {
            0.18
        } else {
            0.12
        })
    };
    p.rect_filled(rect, if fast { 16. } else { 4. }, bg);
    let glyph = if opened {
        assets::load_adaptive_mask(
            ui.ctx(),
            "transcribe-hide",
            resource!("chat/voice_to_text_collapse"),
        )
    } else {
        assets::load_adaptive_mask(ui.ctx(), "transcribe", resource!("chat/voice_to_text"))
    };
    paint_icon(
        p,
        &glyph,
        Rect::from_center_size(rect.center(), vec2(28., 22.)),
        ink,
    );
    if lock {
        let lock =
            assets::load_adaptive_mask(ui.ctx(), "transcribe-lock", resource!("chat/mini_lock"));
        let r = Rect::from_min_size(
            rect.min + if fast { vec2(18., 13.) } else { vec2(17., 9.) },
            Vec2::splat(12.),
        );
        p.rect_filled(
            r.shrink2(vec2(3., 1.)),
            3.,
            if fast {
                bg
            } else {
                palette_color(if out { "msgOutBg" } else { "msgInBg" })
            },
        );
        paint_icon(p, &lock, r, ink);
    }
    if loading {
        egui::Spinner::new()
            .color(ink)
            .paint_at(ui, rect.expand(1.));
    } else if hit.clicked() {
        actions.push(MainAction::Transcribe(key, chat.marks.group_level));
    }
    if hit.secondary_clicked() {
        message_context_menu(&hit, app, chat, message, actions);
    }
}

pub(super) fn fast(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    anchor: Rect,
    right: bool,
    actions: &mut Vec<MainAction>,
) {
    if message.media.as_ref().is_some_and(|m| m.round)
        && show_transcribe(ui, app, chat, message, anchor, actions)
    {
        let rect = control_rect(
            anchor,
            ui.clip_rect().right() - 16.,
            right,
            show_right_action(app, chat, message),
        );
        toggle(ui, app, chat, message, rect, true, actions);
    }
}

// The text uses normalFont, not the small file/date style, and has its
// own background even when the time and views pill is wider.
fn duration(ui: &egui::Ui, app: &RAyugramApp, rect: Rect, total: u64, unread: bool) {
    let ink = palette_color("msgServiceFg");
    let p = ui.painter();
    let text = p.layout_no_wrap(
        format!("{:02}:{:02}", total / 60, total % 60),
        FontId::proportional(13.),
        ink,
    );
    let text = crate::ui::theme::pixel_text(text);
    let w = text.size().x.round() + 16. + if unread { 12. } else { 0. };
    let r = Rect::from_min_size(rect.left_bottom() + vec2(4., -26.), vec2(w, 22.));
    p.rect_filled(r, service_bg_radius(app), palette_color("msgServiceBg"));
    p.galley(r.min + vec2(8., 2.), text, ink);
    if unread {
        p.circle_filled(pos2(r.right() - 11.5, r.top() + 11.5), 3.5, ink);
    }
}

// Gif::updateStatusText counts the current second as long as playback
// is active. The seek overlay rounds its preview to the nearest second.
fn remaining(seconds: f32, seeking: bool) -> u64 {
    let seconds = seconds.max(0.);
    1 + (if seeking {
        seconds.round()
    } else {
        seconds.floor()
    }) as u64
}

fn grab(rect: Rect, p: Pos2) -> bool {
    let radius = rect.width() * 0.5;
    radius > 40. && (radius - 40. ..=radius).contains(&rect.center().distance(p))
}

fn ratio(rect: Rect, p: Pos2) -> f32 {
    let delta = p - rect.center();
    (delta.x.atan2(-delta.y) / std::f32::consts::TAU).rem_euclid(1.)
}

#[cfg(windows)]
pub(in crate::ui) fn ring(ui: &egui::Ui, rect: Rect, round: &round::Round, allow_seek: bool) {
    let id = egui::Id::unique(("note-progress", round.key, allow_seek));
    let seeking = allow_seek && round.seeking.is_some();
    let shown = seeking || allow_seek && !round.playing;
    let amount = ui
        .ctx()
        .animate_bool_with_time(id, shown, if shown { 0.22 } else { 0.15 });
    let grabbed = ui
        .ctx()
        .animate_bool_with_time(id.with("grab"), seeking, 0.15);
    let progress = round.progress();
    if progress <= 0. && amount <= 0. {
        return;
    }
    let p = ui.painter();
    let center = rect.center();
    let radius = rect.width() * 0.5;
    let line = 3. + 2. * amount;
    let inset = 4.5 + 13.5 * amount;
    let r = radius - inset;
    let ink = palette_color("historyVideoMessageProgressFg");
    if amount > 0. {
        // The shadow in VideoMessageSeek starts at .7 of the radius.
        let mut mesh = egui::Mesh::default();
        for n in 0..=96 {
            let v = Vec2::angled(n as f32 * std::f32::consts::TAU / 96.) * radius;
            mesh.colored_vertex(center + v * 0.7, Color32::TRANSPARENT);
            mesh.colored_vertex(center + v, Color32::from_black_alpha((41. * amount) as u8));
            if n > 0 {
                let i = 2 * n;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i, i - 1, i + 1);
            }
        }
        p.add(mesh);
        p.circle_stroke(center, r, (line, ink.gamma_multiply(amount * 0.2)));
    }
    let point = |t: f32| center + Vec2::angled(std::f32::consts::TAU * (t - 0.25)) * r;
    let count = (progress * 168.).ceil().max(1.) as u32;
    let pen = ink.gamma_multiply(0.72);
    p.add(egui::Shape::line(
        (0..=count)
            .map(|i| point(progress * i as f32 / count as f32))
            .collect(),
        (line, pen),
    ));
    if amount > 0. {
        p.circle_filled(
            point(progress),
            3. + 5. * amount + 3. * grabbed,
            ink.gamma_multiply(amount),
        );
    }
}

#[cfg(windows)]
fn interact(
    ui: &egui::Ui,
    response: &egui::Response,
    active: Option<&round::Round>,
) -> Option<round::Action> {
    let rect = response.rect;
    let pos = response
        .interact_pointer_pos()
        .or_else(|| ui.input(|i| i.pointer.latest_pos()))?;
    let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
    let cursor_inside = pos.distance(rect.center()) <= rect.width() * 0.5;
    if cursor_inside && response.contains_pointer() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(active) = active.filter(|v| !v.waiting()) {
        let in_band = grab(rect, origin);
        if active.seeking.is_some()
            || (in_band
                && (response.dragged_by(egui::PointerButton::Primary)
                    || response.drag_stopped_by(egui::PointerButton::Primary)
                    || !active.playing
                        && (response.clicked()
                            || response.is_pointer_button_down_on()
                                && ui.input(|i| i.pointer.primary_down()))))
        {
            return Some(
                if ui.input(|i| i.pointer.primary_released()) || response.clicked() {
                    round::Action::Seek(ratio(rect, pos))
                } else {
                    round::Action::Preview(ratio(rect, pos))
                },
            );
        }
    }
    (response.clicked() && cursor_inside).then_some(round::Action::Toggle)
}

// Images::EllipseMask uses antialiasing. Let epaint feather the textured
// edge in screen pixels, including on a scaled monitor. No per-frame bitmap.
#[cfg(windows)]
fn video_circle(painter: &egui::Painter, texture: &egui::TextureHandle, rect: Rect) {
    let radius = (rect.size().min_elem() * 0.5).ceil() as u8;
    painter.add(
        egui::epaint::RectShape::filled(rect, egui::CornerRadius::same(radius), Color32::WHITE)
            .with_texture(texture.id(), media_uv(texture, rect)),
    );
}

#[cfg(windows)]
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    size: Vec2,
    actions: &mut Vec<MainAction>,
) -> Option<Rect> {
    let m = message.media.as_ref()?;
    let key = (chat.id, message.id);
    let shot = app.extras.rendering_shot;
    let enabled = notes::available(message) && !shot && !app.ayu.streamer_mode;
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    if !ui.is_rect_visible(rect) {
        return Some(rect);
    }
    let active = enabled.then(|| round::current(app, key)).flatten();
    let preview = app.media_content.get(&key);
    if preview.is_some() {
        actions.push(MainAction::TouchMedia(chat.id, message.id));
    } else if !app.loading_media.contains(&key)
        && !app.failed_media.contains(&key)
        && !message.local_deleted
    {
        actions.push(MainAction::LoadMedia(chat.id, message.id, m.id));
    }
    let inline = if enabled
        && active.is_none()
        && super::super::auto_download::allowed(app, chat, m)
        && let Some(item) = super::super::auto_download::Visible::new(key.0, key.1, m)
    {
        actions.push(MainAction::InlineVideo(item));
        app.autoplay.texture(item)
    } else {
        None
    };
    if let Some(texture) = active
        .and_then(round::Round::texture)
        .or(inline)
        .or_else(|| preview.map(|v| v.frame_with_loop(false, false).0))
    {
        video_circle(ui.painter(), texture, rect);
    } else {
        ui.painter()
            .circle_filled(rect.center(), size.x * 0.5, palette_color("windowBgOver"));
    }
    let mut seconds = m.duration.unwrap_or_default().max(0.) as u64;
    if let Some(player) = active {
        floating::in_history(ui, key);
        if player.waiting() {
            egui::Spinner::new()
                .color(Color32::WHITE)
                .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(44.)));
        } else {
            ring(ui, rect, player, true);
            seconds = remaining(
                (1. - player.progress()) * player.length,
                player.seeking.is_some(),
            );
        }
    } else if inline.is_some() {
        let center = rect.center_top() + vec2(0., 16.5);
        ui.painter()
            .circle_filled(center, 12.5, palette_color("msgDateImgBg"));
        let mute =
            assets::load_adaptive_mask(ui.ctx(), "inline-volume-mute", resource!("volume_mute"));
        paint_icon(
            ui.painter(),
            &mute,
            Rect::from_center_size(center, vec2(15., 13.)),
            palette_color("historyFileThumbIconFg"),
        );
    } else if enabled && preview.is_none() {
        let icons = chat_icons(ui.ctx());
        ui.painter()
            .circle_filled(rect.center(), 27., palette_color("msgDateImgBg"));
        paint_icon(
            ui.painter(),
            &icons.grouped_play,
            Rect::from_center_size(rect.center(), Vec2::splat(32.)),
            Color32::WHITE,
        );
    }
    if !shot || app.ayu.message_shot_settings.show_date {
        duration(ui, app, rect, seconds, app.notes.unread(key, m));
    }
    if enabled && let Some(op) = interact(ui, &response, active) {
        actions.push(MainAction::RoundNote(key, op));
    }
    Some(rect)
}

#[cfg(all(windows, test))]
mod tests;
