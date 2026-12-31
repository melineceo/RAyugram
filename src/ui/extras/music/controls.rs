//! Media::Player::Widget. The 35px strip is independent of the profile layer.
use super::queue::{Order, Repeat};
use super::*;
use crate::ui::{paint_icon, theme::semibold};
use egui::{Align2, FontId, Sense, pos2, vec2};
macro_rules! icon {
    ($ui:expr,$name:literal) => {
        assets::load_adaptive_mask($ui.ctx(), concat!("music-", $name), resource!($name))
    };
}
mod menus;
pub(super) use menus::{OrderMenu, Peek};

#[cfg(windows)]
fn speed(
    ui: &egui::Ui,
    rect: Rect,
    menu: &mut crate::ui::media_view::SpeedMenu,
    active: &mut u8,
    saved: &mut u8,
    tag: &str,
) {
    let rate = (*active).clamp(5, 25);
    let hit = ui
        .interact(rect, ui.scope_id().with(tag), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let ink = color(if rate != 10 {
        "mediaPlayerActiveFg"
    } else if hit.hovered() {
        "menuIconFgOver"
    } else {
        "menuIconFg"
    });
    let inner = Rect::from_center_size(rect.center() + vec2(0., 3.), Vec2::splat(24.));
    paint_icon(ui.painter(), &icon!(ui, "player/player_speed"), inner, ink);
    ui.painter().text(
        inner.center(),
        Align2::CENTER_CENTER,
        format!("{}X", f32::from(rate) / 10.),
        semibold(11.),
        ink,
    );
    if hit.clicked() {
        *active = if rate == 10 {
            (*saved).clamp(5, 25)
        } else {
            10
        };
    }
    let was_open = menu.is_open();
    if let Some(value) = menu.for_voice(ui, hit, f32::from(rate) / 10.) {
        *active = (value * 10.).round().clamp(5., 25.) as u8;
        if *active != 10 {
            *saved = *active;
        }
    }
    // The history beneath a dropdown must not also navigate back.
    if was_open
        && !menu.is_open()
        && ui.is_enabled()
        && ui.memory(|mem| mem.top_modal_layer().is_none())
    {
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
}

fn wheel(ui: &egui::Ui, hit: &egui::Response, prefs: &mut Preferences) {
    if !hit.hovered() || hit.is_pointer_button_down_on() {
        return;
    }
    let delta = ui.input_mut(|i| {
        let mut amount = 0.;
        for e in &i.events {
            if let egui::Event::MouseWheel { delta, unit, .. } = e {
                // ContinuousSlider uses a tenth per notch. Line events are raw
                // notches even when the OS scrolls a full page at a time.
                let tick = if delta.x.abs() > delta.y.abs() {
                    -delta.x
                } else {
                    delta.y
                };
                amount += if *unit == egui::MouseWheelUnit::Point {
                    tick / 120.
                } else {
                    tick
                };
            }
        }
        if amount != 0. {
            i.smooth_scroll_delta = Vec2::ZERO;
        }
        amount
    });
    if delta != 0. {
        let value = if prefs.muted {
            0
        } else {
            i32::from(prefs.volume)
        };
        prefs.change_volume((value + (delta * 10.).round() as i32).clamp(0, 100) as u8);
    }
}

fn control(
    ui: &egui::Ui,
    r: Rect,
    tag: &str,
    tex: &egui::TextureHandle,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let hit = ui.interact(
        r,
        ui.scope_id().with(("audio", tag)),
        // The previous frame supplies egui hit targets. Keep the target when
        // a track change enables a button, and check its current state below.
        Sense::click(),
    );
    let shift = match tag {
        "close" => vec2(-3.5, 3.),
        "volume" => vec2(0., 3.),
        "repeat" => vec2(-1., 2.),
        "order" => vec2(-1., 3.),
        _ => vec2(0., 2.),
    };
    let center = r.center() + shift;
    if enabled && hit.is_pointer_button_down_on() {
        ui.painter().circle_filled(
            center,
            12.,
            color(if active {
                "lightButtonBgOver"
            } else {
                "windowBgOver"
            }),
        );
    }
    let ink = color(if !enabled {
        "mediaPlayerInactiveFg"
    } else if active {
        "mediaPlayerActiveFg"
    } else if hit.hovered() {
        "menuIconFgOver"
    } else {
        "menuIconFg"
    });
    paint_icon(
        ui.painter(),
        tex,
        Rect::from_center_size(center, Vec2::splat(24.)),
        ink,
    );
    if enabled {
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        hit
    }
}
fn clock(time: f32) -> String {
    let seconds = time.max(0.) as u32;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}
// ContinuousSlider::mousePressEvent accepts any mouse button. Unlike
// message waveforms the rail has no context menu of its own.
fn slider_released(hit: &egui::Response) -> bool {
    hit.clicked() || hit.secondary_clicked() || hit.middle_clicked() || hit.drag_stopped()
}

fn playback_rail(ui: &egui::Ui, hit: &egui::Response, progress: f32, waiting: bool) -> Rect {
    let over =
        ui.ctx()
            .animate_bool_with_time(hit.id.with("wide"), hit.hovered() || hit.dragged(), 0.15);
    let rail = hit.rect.with_min_y(hit.rect.bottom() - 4. - 4. * over);
    let filled = rail.with_max_x(rail.left() + (rail.width() * progress.clamp(0., 1.)).round());
    ui.painter()
        .rect_filled(rail, 0., color("mediaPlayerInactiveFg"));
    ui.painter().rect_filled(
        filled,
        0.,
        color(if waiting {
            "mediaPlayerDisabledFg"
        } else {
            "mediaPlayerActiveFg"
        }),
    );
    rail
}

fn volume(ui: &egui::Ui, m: &mut Music, hit: &egui::Response, prefs: &mut Preferences) {
    let now = Instant::now();
    wheel(ui, hit, prefs);
    if hit.clicked() {
        prefs.toggle_volume();
    }
    if hit.hovered() {
        m.volume_open = Some(now);
    }
    let Some(at) = m.volume_open else {
        return;
    };
    let bounds = Rect::from_min_size(hit.rect.left_bottom() + vec2(3., 5.), vec2(27., 100.));
    if ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|pos| bounds.expand(5.).contains(pos))
        && ui.is_enabled()
    {
        m.volume_open = Some(now);
    } else if at.elapsed() > Duration::from_millis(300) {
        m.volume_open = None;
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(310));
    egui::Area::new(hit.id.with("audio-volume"))
        .fixed_pos(bounds.min)
        .default_size(bounds.size())
        .order(egui::Order::Foreground)
        .movable(false)
        .show(ui.ctx(), |ui| {
            let (r, hit) = ui.allocate_exact_size(bounds.size(), Sense::click_and_drag());
            wheel(ui, &hit, prefs);
            // The 89px controller starts 1px above the popup. It reserves
            // half of the 9px seek handle at either end.
            let slider = Rect::from_min_max(r.min + vec2(12., 3.), r.max - vec2(12., 17.));
            if (slider_released(&hit) || hit.is_pointer_button_down_on())
                && let Some(pos) = hit.interact_pointer_pos()
            {
                let value = ((slider.bottom() - pos.y) * 100. / slider.height())
                    .round()
                    .clamp(0., 100.) as u8;
                prefs.change_volume(value);
                m.volume_open = Some(now);
            }
            let y = slider.bottom()
                - if prefs.muted {
                    0.
                } else {
                    slider.height() * prefs.level()
                };
            let p = ui.painter();
            p.rect_filled(r, 6., color("windowBg"));
            p.rect_filled(slider, 2., color("mediaPlayerInactiveFg"));
            p.rect_filled(slider.with_min_y(y), 2., color("mediaPlayerActiveFg"));
            p.circle_filled(
                pos2(slider.center().x, y),
                4.5,
                color("mediaPlayerActiveFg"),
            );
        });
}
pub(in crate::ui) fn bar(ui: &mut egui::Ui, app: &mut App) {
    #[cfg(windows)]
    if app.voice.active_note().is_some() {
        note_bar(ui, app);
        return;
    }
    prefetch(app);
    if !app.extras.music.active() {
        return;
    }
    let mut prefs = app.settings.music;
    let mut key = None;
    let mut panel = None;
    let m = &mut app.extras.music;
    let Some(doc) = m.queue.current() else {
        return;
    };
    #[cfg(windows)]
    let seconds = metadata(doc).map_or(0, |t| t.duration);
    #[cfg(windows)]
    let adjustable = seconds >= 60;
    #[cfg(not(windows))]
    let adjustable = false;
    let extra = if adjustable { 30. } else { 0. };
    let progress = m.track_state(doc.id()).and_then(|s| s.1);
    #[cfg(windows)]
    let position = m.player.as_ref().and_then(|p| p.position().ok());
    #[cfg(not(windows))]
    let position: Option<(f32, f32)> = None;
    let (elapsed, length) =
        position.unwrap_or_else(|| (0., metadata(doc).map_or(0., |v| v.duration as f32)));
    if m.playing || m.pending {
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if m.playing { 70 } else { 150 }));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 0., color("mediaPlayerBg"));
    let center = r.top() + 15.;
    let at = |x: f32, w: f32| Rect::from_center_size(pos2(r.left() + x, center), vec2(w, 30.));
    let from_right = |x: f32, w: f32| at(r.width() - x, w);
    let previous = m.queue.target(false, false, prefs).is_some();
    let next = m.queue.target(true, false, prefs).is_some();
    let adjacent = previous || next;
    if adjacent
        && control(
            ui,
            at(21., 24.),
            "previous",
            &icon!(ui, "player/player_backward"),
            true,
            previous,
        )
        .clicked()
        && previous
    {
        key = Some(MediaKey::Previous);
    }
    let play = if m.pending {
        icon!(ui, "player/panel_close")
    } else if m.playing || m.seeking.is_some() {
        icon!(ui, "player/player_pause")
    } else {
        icon!(ui, "player/player_play")
    };
    if control(
        ui,
        at(if adjacent { 46. } else { 21. }, 24.),
        "play",
        &play,
        true,
        true,
    )
    .clicked()
    {
        key = Some(MediaKey::PlayPause);
    }
    if adjacent
        && control(
            ui,
            at(71., 24.),
            "next",
            &icon!(ui, "player/player_forward"),
            true,
            next,
        )
        .clicked()
        && next
    {
        key = Some(MediaKey::Next);
    }
    if control(
        ui,
        from_right(19.5, 39.),
        "close",
        &icon!(ui, "player/panel_close"),
        false,
        true,
    )
    .clicked()
    {
        key = Some(MediaKey::Stop);
    }
    let narrow = r.width() < 460.;
    let details = !narrow
        || ui.rect_contains_pointer(r)
        || m.volume_open.is_some()
        || m.order_menu.open()
        || m.speed_open()
        || egui::Popup::is_any_open(ui.ctx());
    if details {
        #[cfg(windows)]
        if adjustable {
            speed(
                ui,
                from_right(54., 30.),
                &mut m.song_speed,
                &mut prefs.audio_rate,
                &mut prefs.last_audio_rate,
                "song-speed",
            );
        } else {
            m.song_speed = Default::default();
        }
        let repeat = if prefs.repeat == Repeat::One {
            icon!(ui, "player/player_repeat_single")
        } else {
            icon!(ui, "player/player_repeat")
        };
        if control(
            ui,
            from_right(54. + extra, 30.),
            "repeat",
            &repeat,
            prefs.repeat != Repeat::None,
            true,
        )
        .clicked()
        {
            prefs.cycle();
        }
        let order_icon = if prefs.order == Order::Shuffle {
            icon!(ui, "player/player_shuffle")
        } else {
            icon!(ui, "player/player_order")
        };
        let order = control(
            ui,
            from_right(84. + extra, 30.),
            "order",
            &order_icon,
            prefs.order != Order::Normal,
            true,
        );
        if let Some(mode) = m.order_menu.show(ui, &order, prefs.order) {
            prefs.order = mode;
            if mode == Order::Shuffle {
                m.queue.shuffle();
            }
        }
        let audio = if prefs.muted || prefs.volume == 0 {
            icon!(ui, "player/player_mini_off")
        } else if prefs.volume < 66 {
            icon!(ui, "player/player_mini_half")
        } else {
            icon!(ui, "player/player_mini_full")
        };
        let hit = control(
            ui,
            from_right(116. + extra, 34.),
            "volume",
            &audio,
            true,
            true,
        );
        volume(ui, m, &hit, &mut prefs);
    }
    // StartSeeking pauses once. During a drag the time and the rail
    // follow the cursor. Only FinishSeeking restarts the presentation.
    let seek = r.with_min_y(r.bottom() - 8.);
    let hit = ui.interact(
        seek,
        ui.scope_id().with(("playing-music-progress", m.token)),
        Sense::click_and_drag(),
    );
    let owner = ui.ctx().viewport_id();
    let progress_at = hit
        .interact_pointer_pos()
        .map(|at| ((at.x - r.left()) / r.width().max(1.)).clamp(0., 1.));
    let can_seek = !m.pending && position.is_some() && length > 0.;
    let finish = can_seek && slider_released(&hit);
    let skip_to = if finish {
        progress_at.map(|ratio| ratio * length)
    } else {
        None
    };
    #[cfg(windows)]
    if let Some(p) = m.player.as_ref() {
        if can_seek
            && !finish
            && hit.is_pointer_button_down_on()
            && let Some(ratio) = progress_at
        {
            if m.seeking.is_none()
                && m.playing
                && let Err(err) = p.playing(false)
            {
                app.global_error = Some(err.to_string());
            } else {
                m.seeking = Some((owner, ratio));
            }
        } else if m.seeking.is_some_and(|(win, _)| win == owner) && skip_to.is_none() {
            m.seeking = None;
            if m.playing
                && let Err(err) = p.playing(true)
            {
                m.playing = false;
                app.global_error = Some(err.to_string());
            }
        }
    }
    let time = if let Some(progress) = progress {
        format!("{}%", (progress * 100.).round() as i32)
    } else {
        clock(m.seeking.map_or(elapsed, |(_, ratio)| length * ratio))
    };
    let time_at = pos2(r.right() - if details { 141. + extra } else { 47. }, center);
    let remaining = p.text(
        time_at,
        Align2::RIGHT_CENTER,
        time,
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    let name = Rect::from_min_max(
        r.left_top() + vec2(if adjacent { 91. } else { 41. }, 1.),
        pos2(remaining.left() - 8., r.bottom() - 5.),
    );
    if name.is_positive() {
        if app.ayu.streamer_mode {
            paint_label(&p, name.left_center(), "", "…", name.width());
        } else if let Some(doc) = m.queue.current() {
            track_title(&p, name.left_center(), doc, name.width(), true);
        }
        let labels = ui.interact(
            Rect::from_min_max(name.min, pos2(time_at.x, r.bottom() - 8.)),
            ui.scope_id().with("playing-music-owner"),
            Sense::hover(),
        );
        if ui.is_enabled()
            && !app.ayu.streamer_mode
            && m.queue.len() > 1
            && ui.ctx().memory(|mem| mem.top_modal_layer().is_none())
        {
            panel = m.peek.show(ui, &labels, r, m.queue.peer, m.queue.len());
        } else {
            m.peek = Default::default();
        }
    }
    let ratio = progress
        .or_else(|| m.seeking.map(|(_, ratio)| ratio))
        .unwrap_or_else(|| (elapsed / length.max(0.01)).clamp(0., 1.));
    playback_rail(ui, &hit, ratio, m.pending);
    if prefs != app.settings.music {
        #[cfg(windows)]
        if let Some(player) = &m.player
            && let Err(error) = player
                .set_volume(prefs.level())
                .and_then(|_| player.set_muted(prefs.muted))
        {
            app.global_error = Some(error.to_string());
        }
        #[cfg(windows)]
        if adjustable
            && prefs.audio_rate != app.settings.music.audio_rate
            && let Some(player) = &m.player
            && let Err(error) = player.set_rate(prefs.song_rate(seconds))
        {
            prefs.audio_rate = app.settings.music.audio_rate;
            prefs.last_audio_rate = app.settings.music.last_audio_rate;
            app.global_error = Some(error.to_string());
        }
        app.settings.music = prefs;
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }
    if let Some(key) = key {
        shortcut(app, key);
        ui.ctx().request_repaint();
    } else if let Some(time) = skip_to {
        #[cfg(windows)]
        if let Some(player) = &m.player {
            let resume = m.seeking.take().is_some() || !m.playing;
            match player
                .seek(time)
                .and_then(|_| if resume { player.playing(true) } else { Ok(()) })
            {
                Ok(()) => m.playing = true,
                Err(error) => {
                    if resume {
                        m.playing = false;
                    }
                    app.global_error = Some(error.to_string());
                }
            }
        }
    } else if m.seeking.is_none()
        && m.playing
        && position.is_some()
        && length > 0.
        && elapsed >= length
    {
        if m.page_token.is_some()
            && m.queue
                .target(
                    true,
                    true,
                    Preferences {
                        repeat: Repeat::None,
                        ..prefs
                    },
                )
                .is_none()
            && prefs.repeat != Repeat::One
        {
            return;
        }
        let index = m.queue.selected();
        if !m.queue.step(true, true, prefs) {
            m.playing = false;
        } else if m.queue.selected() == index {
            m.playing = false;
            shortcut(app, MediaKey::Play);
        } else {
            download(app);
        }
    }
    if let Some((chat, pos, reset)) = panel {
        crate::ui::peer_info::audio_panel(ui, app, chat, pos, reset);
    }
}

#[cfg(windows)]
fn note_label(app: &App, (chat, id): (i64, i32)) -> (String, String) {
    use crate::telegram::clock::local_time;
    let Some(msg) = app.message_for_action(chat, id) else {
        let label = if app.voice.round.is_some() {
            "Видеосообщение"
        } else {
            "Голосовое сообщение"
        };
        return (label.to_owned(), String::new());
    };
    let find = |id| {
        app.chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == id)
    };
    let post = msg.post_author.is_some() || find(chat).is_some_and(|c| c.broadcast);
    let name = if msg.outgoing && !post {
        "Вы"
    } else {
        let by = |id| find(id).map(|c| c.title.as_str());
        msg.forwarded_from
            .as_ref()
            .and_then(|f| {
                f.name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| f.peer_id.and_then(by))
                    .or(f.saved_from_name.as_deref())
            })
            .or(msg.sender.as_deref().filter(|s| !s.is_empty()))
            .or_else(|| msg.sender_id.and_then(by))
            .or_else(|| by(chat))
            .unwrap_or(if app.voice.round.is_some() {
                "Видеосообщение"
            } else {
                "Голосовое сообщение"
            })
    };
    let time = local_time(msg.timestamp).map_or_else(String::new, |dt| {
        let today = chrono::Local::now().date_naive();
        let day = if dt.date_naive() == today {
            "сегодня".into()
        } else if dt.date_naive().succ_opt() == Some(today) {
            "вчера".into()
        } else {
            crate::model::format_day(msg.timestamp)
        };
        format!(" {day} в {}", dt.format("%-H:%M"))
    });
    (app.display_text(name).to_owned(), time)
}

#[cfg(windows)]
fn note_bar(ui: &mut egui::Ui, app: &mut App) {
    use crate::ui::voice::player as notes;
    let Some(key) = app.voice.active_note() else {
        return;
    };
    let (playing, waiting, progress, seconds) = if let Some(active) = &app.voice.round {
        (
            active.playing || active.seeking.is_some(),
            active.waiting(),
            active.progress(),
            active
                .seeking
                .map_or(active.elapsed, |pos| pos * active.length),
        )
    } else if let Some((_, voice)) = &app.voice.playing {
        (
            voice.playing() || voice.seeking().is_some(),
            false,
            voice.progress(),
            voice.duration() * voice.progress(),
        )
    } else {
        let total = app
            .message_for_action(key.0, key.1)
            .and_then(|m| m.media.as_ref()?.file_size);
        (false, true, app.voice.fraction(key, total), 0.)
    };
    let mut prefs = app.settings.music;
    let mut command = None;
    let mut seek_to = None;
    let (name, date) = note_label(app, key);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 0., color("mediaPlayerBg"));
    let center = r.top() + 15.;
    let at = |x: f32, w: f32| Rect::from_center_size(pos2(r.left() + x, center), vec2(w, 30.));
    let right = |x: f32, w: f32| at(r.width() - x, w);
    let prev = notes::adjacent(app, key, false).is_some();
    let next = notes::adjacent(app, key, true).is_some();
    let controls = prev || next;
    if controls {
        if control(
            ui,
            at(21., 24.),
            "previous",
            &icon!(ui, "player/player_backward"),
            true,
            prev,
        )
        .clicked()
            && prev
        {
            command = Some(MediaKey::Previous);
        }
        if control(
            ui,
            at(71., 24.),
            "next",
            &icon!(ui, "player/player_forward"),
            true,
            next,
        )
        .clicked()
            && next
        {
            command = Some(MediaKey::Next);
        }
    }
    let play = if waiting {
        icon!(ui, "player/panel_close")
    } else if playing {
        icon!(ui, "player/player_pause")
    } else {
        icon!(ui, "player/player_play")
    };
    if control(
        ui,
        at(if controls { 46. } else { 21. }, 24.),
        "play",
        &play,
        true,
        true,
    )
    .clicked()
    {
        command = Some(MediaKey::PlayPause);
    }
    if control(
        ui,
        right(19.5, 39.),
        "close",
        &icon!(ui, "player/panel_close"),
        false,
        true,
    )
    .clicked()
    {
        command = Some(MediaKey::Stop);
    }
    let m = &mut app.extras.music;
    let details = r.width() >= 460.
        || ui.rect_contains_pointer(r)
        || m.volume_open.is_some()
        || m.note_speed.is_open();
    if details {
        speed(
            ui,
            right(54., 30.),
            &mut m.note_speed,
            &mut prefs.voice_rate,
            &mut prefs.last_voice_rate,
            "voice-speed",
        );
        let sound = if prefs.muted || prefs.volume == 0 {
            icon!(ui, "player/player_mini_off")
        } else if prefs.volume < 66 {
            icon!(ui, "player/player_mini_half")
        } else {
            icon!(ui, "player/player_mini_full")
        };
        let hit = control(ui, right(86., 34.), "volume", &sound, true, true);
        volume(ui, m, &hit, &mut prefs);
    }
    let time = p.text(
        pos2(r.right() - if details { 111. } else { 46. }, center),
        Align2::RIGHT_CENTER,
        if app.voice.pending.is_some() {
            format!("{}%", (progress * 100.).round() as i32)
        } else {
            clock(seconds)
        },
        FontId::proportional(13.),
        color("windowSubTextFg"),
    );
    let label = Rect::from_min_max(
        r.left_top() + vec2(if controls { 91. } else { 41. }, 1.),
        pos2(time.left() - 8., r.bottom() - 5.),
    );
    let mut jump = false;
    if label.is_positive() {
        paint_label(&p, label.left_center(), &name, &date, label.width());
        let hit = ui
            .interact(
                Rect::from_min_max(label.min, pos2(time.right(), r.bottom() - 8.)),
                ui.scope_id().with(("note-source", key)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        jump = hit.clicked() || hit.secondary_clicked() || hit.middle_clicked();
    }
    let rail = r.with_min_y(r.bottom() - 8.);
    let hit = ui.interact(
        rail,
        ui.scope_id().with("note-player-seek"),
        Sense::click_and_drag(),
    );
    let bar = playback_rail(ui, &hit, progress, waiting);
    if !waiting
        && (slider_released(&hit) || hit.is_pointer_button_down_on())
        && let Some(pos) = hit.interact_pointer_pos()
    {
        let ratio = ((pos.x - bar.left()) / bar.width().max(1.)).clamp(0., 1.);
        seek_to = Some(if slider_released(&hit) {
            notes::Action::Seek(ratio)
        } else {
            notes::Action::Preview(ratio)
        });
    }
    if prefs != app.settings.music {
        if let Some(active) = app.voice.round.as_ref()
            && let Err(e) = active.volume(prefs.level(), prefs.muted)
        {
            app.global_error = Some(e.to_string());
        }
        if let Some((_, voice)) = &app.voice.playing {
            let (speed, level) = prefs.voice_parameters();
            voice.adjust(speed, level);
        }
        app.settings.music = prefs;
        app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
    }
    if let Some(button) = command {
        notes::shortcut(app, button);
    } else if let Some(op) = seek_to {
        notes::seek(app, key, op);
    } else if jump {
        app.open_saved_original(key.0, key.1);
    }
}
