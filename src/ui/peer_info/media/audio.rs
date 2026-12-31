//! Overview::Voice and the song layout of Overview::Document. The date
//! is a link, the duration is not, and playing a note keeps this list open.
use super::super::playlist::row as songs;
use super::*;
use crate::{
    model::{MediaPreview, Message},
    ui::{extras::music, voice::notes},
};
use commands::Choice;

fn voice_label(app: &RAyugramApp, chat: &Chat, message: &Message) -> String {
    let by = |id| crate::ui::chats::forward_peer_name(app, id).filter(|s| !s.is_empty());
    if let Some(fwd) = &message.forwarded_from {
        let author = fwd
            .name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| fwd.peer_id.and_then(by))
            .or(fwd.saved_from_name.as_deref());
        if let Some(name) = author {
            return if fwd.peer_id.is_some_and(|id| id <= -1_000_000_000_000) {
                format!("Переслано из {name}")
            } else {
                format!("Переслано от {name}")
            };
        }
    }
    message
        .sender_id
        .and_then(by)
        .or_else(|| message.sender.as_deref().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| {
            if message.outgoing {
                &app.account.name
            } else {
                &chat.title
            }
        })
        .to_owned()
}

pub(super) fn play(app: &mut RAyugramApp, chat: &Chat, id: i32) {
    let Some(m) = commands::current(app, chat.id, id) else {
        return;
    };
    if app.voice.recording.is_some()
        || app.ayu.streamer_mode
        || app.passcode.locked()
        || m.local_deleted
        || id <= 0
    {
        return;
    }
    let Some(media) = m
        .media
        .as_ref()
        .filter(|v| !v.spoiler && !v.archived && v.ttl_seconds.is_none())
    else {
        return;
    };
    if notes::available(m) {
        if app
            .voice
            .pending
            .is_some_and(|(c, i, _)| (c, i) == (chat.id, id))
        {
            app.voice.stop_notes();
        } else {
            app.play_voice(chat.id, id);
        }
    } else if media.song.is_some() {
        if app.peer_info.chat.is_none() {
            music::from_panel(app, chat, id);
        } else {
            music::from_message(app, chat, id);
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Status {
    icon: Option<(bool, Option<f32>)>,
    position: Option<i32>,
    decoded_duration: Option<i32>,
}
fn status(app: &RAyugramApp, key: (i64, i32), media: &MediaPreview, total: i32) -> Status {
    if media.song.is_some() {
        let icon = app.extras.music.message_state(key, media.id);
        let time = icon.and_then(|_| app.extras.music.played_time());
        return Status {
            icon,
            position: time.map(|(seconds, _)| seconds),
            decoded_duration: time.map(|(_, length)| length),
        };
    }
    #[cfg(windows)]
    if let Some(p) = crate::ui::voice::round::current(app, key) {
        return Status {
            icon: Some((p.playing, p.waiting().then_some(0.))),
            position: (!p.waiting()).then_some(p.elapsed as i32),
            ..Default::default()
        };
    }
    if app.voice.pending.is_some_and(|(c, i, _)| (c, i) == key) {
        return Status {
            icon: Some((false, Some(app.voice.fraction(key, media.file_size)))),
            ..Default::default()
        };
    }
    if let Some((_, p)) = app.voice.playing.as_ref().filter(|(id, _)| *id == key) {
        return Status {
            icon: Some((p.playing(), None)),
            position: Some((p.progress() * total as f32) as i32),
            ..Default::default()
        };
    }
    Status::default()
}
fn art<'a>(
    app: &'a RAyugramApp,
    key: (i64, i32),
    media: &MediaPreview,
    thumbnail: Option<i64>,
    actions: &mut Vec<Action>,
) -> Option<&'a egui::TextureHandle> {
    if app.ayu.streamer_mode || media.spoiler || media.ttl_seconds.is_some() {
        return None;
    }
    if let Some(doc) = media.song.as_deref() {
        if app.extras.music.need_ids() {
            actions.push(Action::Music(music::Action::Refresh));
        }
        if app.extras.music.needs_cover(doc) {
            actions.push(Action::Music(music::Action::Art(
                doc.clone(),
                crate::telegram::extras::CoverPolicy::Message,
            )));
        }
        return app.extras.music.art(media.id);
    }
    if !media.round {
        return None;
    }
    #[cfg(windows)]
    if let Some(t) = crate::ui::voice::round::current(app, key).and_then(|p| p.texture()) {
        return Some(t);
    }
    let id = thumbnail?;
    if let Some(content) = app.media_content.get(&key) {
        actions.push(Action::SeenThumbnail(key.1));
        Some(content.frame(false).0)
    } else {
        if !app.failed_media.contains(&key) && !app.loading_media.contains(&key) {
            actions.push(Action::Thumbnail(key.1, id));
        }
        None
    }
}
pub(super) fn row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    item: &MediaItem,
    kind: Category,
    actions: &mut Vec<Action>,
) {
    let msg = &item.message;
    if msg.media.is_none() {
        return;
    }
    let voice = kind == Category::Voice;
    let (r, slot) = ui.allocate_exact_size(
        vec2(ui.available_width(), if voice { 50. } else { 49. }),
        Sense::hover(),
    );
    paint(
        ui,
        app,
        chat,
        msg,
        item.thumbnail,
        voice,
        r,
        slot.id,
        actions,
    );
}

/// The player popup uses the same layout and actions as shared music.
pub(in crate::ui::peer_info) fn paint(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    msg: &Message,
    thumbnail: Option<i64>,
    voice: bool,
    r: Rect,
    slot: egui::Id,
    actions: &mut Vec<Action>,
) {
    let Some(media) = msg.media.as_ref() else {
        return;
    };
    if !ui.is_rect_visible(r) {
        return;
    }
    let key = (chat.id, msg.id);
    let selecting = !app.peer_info.gallery.selected.is_empty();
    let selected = app.peer_info.gallery.selected.contains(&msg.id);
    let p = ui.painter_at(r);
    let hit = ui.interact(r, slot.with(key), Sense::click());
    let at = hit.interact_pointer_pos().or_else(|| hit.hover_pos());
    let tile = Rect::from_min_size(r.min + vec2(17., 7.), Vec2::splat(36.));
    let center = tile.center();
    let badge = center + vec2(13., 13.);
    let by = |area: Rect| at.is_some_and(|at| area.contains(at));
    let file = commands::download(app, chat.id, msg);
    let active = file.filter(|f| f.active());
    let can_play = !app.ayu.streamer_mode
        && !media.spoiler
        && media.ttl_seconds.is_none()
        && !msg.local_deleted
        && !media.archived
        && msg.id > 0
        && (notes::available(msg) || media.song.is_some());
    let corner = !selecting
        && !voice
        && can_play
        && !file.is_some_and(|r| !r.active())
        && app.allows_copy(chat.id, msg);
    let over_corner = corner && by(Rect::from_center_size(badge, Vec2::splat(20.)));
    let over_play = by(tile) && !over_corner;
    let fg = color("windowFg");
    let panel = app.peer_info.chat.is_none();
    if panel && (hit.hovered() || hit.is_pointer_button_down_on()) {
        p.rect_filled(
            r,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    let blue = color(if selected {
        "msgFileInBgSelected"
    } else if panel {
        "mediaPlayerActiveFg"
    } else {
        "msgFileInBg"
    });
    let fill = if !panel && !selected && over_play {
        color("msgFileInBgOver")
    } else {
        blue
    };
    let total = media.duration.unwrap_or_default().max(0.) as i32;
    let state = status(app, key, media, total);
    if state
        .icon
        .is_some_and(|(playing, progress)| playing || progress.is_some())
        || active.is_some()
    {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }
    let cover = art(app, key, media, thumbnail, actions);
    songs::playback_icon(ui, &p, center, cover, fill, state.icon);
    if corner {
        songs::transfer_icon(
            ui,
            &p,
            badge,
            if over_corner {
                color("msgFileInBgOver")
            } else {
                blue
            },
            active,
            media.file_size.unwrap_or(0),
        );
    }
    commands::mark(ui, app, msg.id, tile, false);
    let name = r.min + vec2(63., 7.);
    let width = (r.right() - name.x - 17.).max(1.);
    let title = if let Some(doc) = media
        .song
        .as_deref()
        .filter(|_| !voice && !app.ayu.streamer_mode)
    {
        songs::title(&p, name + vec2(0., 9.), doc, width)
    } else {
        let label = if voice {
            voice_label(app, chat, msg)
        } else {
            media
                .file_name
                .clone()
                .unwrap_or_else(|| media.kind.label().into())
        };
        let text = line(ui, app.display_text(&label), semibold(13.), fg, width);
        let rect = Rect::from_min_size(name, text.size());
        p.galley(name, text, fg);
        rect
    };
    let date = if voice && state.position.is_none() && active.is_none() {
        crate::telegram::clock::local_time(msg.timestamp)
            .map(|dt| file_date(dt, Local::now().date_naive()))
    } else {
        None
    };
    let total = state.decoded_duration.unwrap_or(total);
    let length = songs::duration(total);
    let desc = if let Some(current) = state.position {
        format!("{} / {length}", songs::duration(current.min(total)))
    } else if let Some((ready, total)) = app
        .voice
        .received(key)
        .zip(media.file_size.filter(|n| *n > 0))
    {
        chats::files::progress(ready, total)
    } else if let Some(transfer) = active {
        chats::files::progress(
            transfer.received(),
            transfer.total.max(media.file_size.unwrap_or(0)),
        )
    } else if let Some(date) = &date {
        format!("{date}, {length}")
    } else if !voice
        && file.is_none()
        && let Some(bytes) = media.file_size
    {
        format!(
            "{length}, {}",
            crate::media::presentation::format_file_size(bytes)
        )
    } else {
        length
    };
    let ink = color(if selected {
        "mediaInFgSelected"
    } else {
        "mediaInFg"
    });
    let info = r.min + vec2(63., 25.);
    let font = FontId::proportional(13.);
    let (detail, advance) = crate::ui::widgets::pixel_line(&p, &desc, font.clone(), width, 1);
    let mut left = info.x + advance + 5.;
    p.galley(info, detail, ink);
    if voice && app.notes.unread(key, media) && left + 7. <= r.right() {
        p.circle_filled(pos2(left + 3.5, info.y + 9.5), 3.5, blue);
        left += 12.;
    }
    if voice
        && left + 14. < r.right()
        && !msg.text.is_empty()
        && msg.formatted.entities.is_empty()
        && !app.ayu.streamer_mode
    {
        let caption = line(
            ui,
            msg.text.lines().next().unwrap_or(""),
            font.clone(),
            fg,
            r.right() - left - 10.,
        );
        p.galley(pos2(left, info.y), caption, fg);
    }
    let date_hit = date
        .map(|date| {
            let (_, w) = crate::ui::widgets::pixel_line(&p, &date, font, width, 1);
            Rect::from_min_size(info, vec2(w, 18.))
        })
        .filter(|area| by(*area));
    if let Some(area) = date_hit.filter(|_| !selecting) {
        p.hline(area.x_range(), area.bottom() - 2., Stroke::new(1., ink));
    }
    let action = if selecting {
        Some(Choice::Select)
    } else if over_corner {
        Some(if active.is_some() {
            Choice::Cancel
        } else {
            Choice::Open
        })
    } else if date_hit.is_some() {
        Some(Choice::Jump)
    } else if can_play && (over_play || (by(title) && active.is_none())) {
        Some(Choice::Play)
    } else {
        None
    };
    if let Some(op) = action {
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            if op == Choice::Jump {
                actions.push(Action::OpenMessage(msg.id));
            } else {
                actions.push(Action::Item(msg.id, op));
            }
        }
    }
    commands::menu(&hit, app, chat, msg, None, actions);
}
