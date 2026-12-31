use super::*;
use crate::telegram::stories::VideoFile;
use egui::{Event, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use grammers_tl_types::enums::DocumentAttribute;
use windows::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::w,
};

struct Owner(HWND);
impl Owner {
    fn hidden() -> Self {
        Self(
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    320,
                    240,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap(),
        )
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

// Silence makes it possible to open the real audio backend without playing a song
// or touching the user's system volume or audio library.
fn silent_pcm() -> Arc<VideoFile> {
    let path = std::env::temp_dir().join(format!("rayu-audio-{}.wav", uuid::Uuid::new_v4()));
    let count = 4u32 * 16000 * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((count + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(16000u32.to_le_bytes());
    bytes.extend(32000u32.to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend(count.to_le_bytes());
    bytes.resize(44 + count as usize, 0);
    std::fs::write(&path, bytes).unwrap();
    Arc::new(VideoFile(path))
}
fn entry(id: i64) -> Document {
    use grammers_tl_types::types as t;
    t::Document {
        id,
        access_hash: 1,
        file_reference: vec![1],
        date: 0,
        mime_type: "audio/wav".into(),
        size: 128044,
        thumbs: None,
        video_thumbs: None,
        dc_id: 4,
        attributes: vec![
            t::DocumentAttributeAudio {
                voice: false,
                duration: 4,
                title: Some(format!("Audio {id}")),
                performer: Some("Test".into()),
                waveform: None,
            }
            .into(),
        ],
    }
    .into()
}
#[test]
fn two_open_profiles_keep_distinct_covers_during_late_replies_and_resize() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 101;
    let docs = [entry(17), entry(23)];
    let render = |app: &App, width: f32| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(780., 370.))),
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_width(width);
                for doc in &docs {
                    let y = ui.cursor().top();
                    assert!(button(ui, app, doc).is_none());
                    assert_eq!(ui.cursor().top() - y, 53.);
                }
            },
        );
        out.textures_delta.clear();
    };
    render(&app, 392.);
    app.extras.music.loading.extend([
        (123, (17, CoverPolicy::Profile)),
        (456, (23, CoverPolicy::Profile)),
    ]);
    let received = |app: &mut App, token, id, color| {
        app.extras.music.received_cover(
            &ctx,
            token,
            id,
            Some(egui::ColorImage::filled([12, 12], color)),
        );
    };
    received(&mut app, 456, 23, Color32::BLUE);
    render(&app, 340.);
    let second = app.extras.music.art(23).unwrap().id();
    received(&mut app, 123, 23, Color32::GREEN);
    assert_eq!(app.extras.music.art(23).unwrap().id(), second);
    assert!(app.extras.music.art(17).is_none());
    received(&mut app, 123, 17, Color32::RED);
    render(&app, 392.);
    assert_ne!(app.extras.music.art(17).unwrap().id(), second);
    assert_eq!(app.extras.music.art(23).unwrap().id(), second);
    assert!(app.extras.music.loading.is_empty());
    assert!(!app.extras.music.active());
}

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 420.))),
            events,
            ..Default::default()
        },
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            bar(ui, app);
        },
    )
    .textures_delta
    .clear();
    assert!(app.global_error.is_none(), "{:?}", app.global_error);
}
fn click(ctx: &egui::Context, app: &mut App, x: f32, y: f32) {
    let pos = pos2(x, y);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}
fn wait_position(ctx: &egui::Context, app: &mut App, predicate: impl Fn(f32) -> bool) -> f32 {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        frame(ctx, app, vec![]);
        let p = app.extras.music.player.as_ref().unwrap().position();
        if let Ok((pos, duration)) = &p
            && (duration - 4.).abs() < 0.02
            && predicate(*pos)
        {
            return *pos;
        }
        assert!(Instant::now() < until, "audio position {p:?}");
        std::thread::sleep(Duration::from_millis(16));
    }
}
#[test]
fn native_player_plays_pauses_seeks_resumes_and_releases_the_file_on_track_change() {
    let owner = Owner::hidden();
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let docs = vec![entry(1), entry(2)];
    app.settings.music.muted = true;
    app.extras.music.pending = true;
    app.extras.music.queue = queue::Queue::new(101, docs, 1);
    let wav = silent_pcm();
    let path = wav.0.clone();
    app.extras
        .music
        .play(1, wav, owner.0.0 as isize, app.settings.music)
        .unwrap();
    wait_position(&ctx, &mut app, |t| t > 0.08 && t < 3.);
    click(&ctx, &mut app, 46., 16.);
    assert!(!app.extras.music.playing);
    let (_, duration) = app.extras.music.played_time().unwrap();
    assert_eq!(duration, 4);
    click(&ctx, &mut app, 313., 32.);
    let pos = wait_position(&ctx, &mut app, |t| (t - 2.).abs() < 0.3);
    assert!(app.extras.music.playing);
    wait_position(&ctx, &mut app, |t| t > pos + 0.08 && t < 3.99);
    let handle = |x, pressed| Event::PointerButton {
        pos: pos2(x, 32.),
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(pos2(290., 32.)), handle(290., true)],
    );
    frame(&ctx, &mut app, vec![Event::PointerMoved(pos2(157., 32.))]);
    let (_, value) = app.extras.music.seeking.unwrap();
    assert!((value - 0.25).abs() < 0.01);
    // While scrubbing, the MFPlay position remains at the old location.
    assert!(
        app.extras
            .music
            .player
            .as_ref()
            .unwrap()
            .position()
            .unwrap()
            .0
            > 1.7
    );
    frame(&ctx, &mut app, vec![handle(157., false)]);
    assert!(app.extras.music.seeking.is_none());
    assert!(app.extras.music.playing);
    wait_position(&ctx, &mut app, |t| (t - 1.).abs() < 0.28);
    let at = pos2(375., 32.);
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    wait_position(&ctx, &mut app, |p| (p - 2.4).abs() < 0.3);
    click(&ctx, &mut app, 572., 16.);
    assert_eq!(app.settings.music.repeat, queue::Repeat::One);
    click(&ctx, &mut app, 71., 16.);
    assert!(app.extras.music.pending && app.extras.music.track_state(2).is_some());
    assert!(!path.exists(), "temporary audio was not released");
    click(&ctx, &mut app, 21., 16.);
    assert!(app.extras.music.track_state(1).is_some());
    click(&ctx, &mut app, 607., 16.);
    assert!(!app.extras.music.active() && app.extras.music.cancel.is_none());
}

fn panel_frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> Vec<String> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 420.))),
            predicted_dt: 0.05,
            events,
            ..Default::default()
        },
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            bar(ui, app);
        },
    );
    out.textures_delta.clear();
    out.shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn song_player_emphasizes_only_the_performer() {
    let ctx = egui::Context::default();
    let mut app = queued(&ctx, vec![entry(1)]);
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 420.))),
            ..Default::default()
        },
        |ui| bar(ui, &mut app),
    );
    out.textures_delta.clear();
    let name = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "Test – Audio 1" => Some(&t.galley.job),
            _ => None,
        })
        .expect("song label");
    assert_eq!(name.sections.len(), 2);
    let part = &name.sections[0].byte_range;
    assert_eq!(
        &name.text[usize::from(part.start)..usize::from(part.end)],
        "Test"
    );
    assert_eq!(
        name.sections[0].format.font_id,
        crate::ui::theme::semibold(13.)
    );
    assert_eq!(
        name.sections[1].format.font_id,
        egui::FontId::proportional(13.)
    );
}

fn queued(ctx: &egui::Context, docs: Vec<Document>) -> App {
    let mut app = App::isolated(ctx);
    app.account.id = 17;
    app.screen = crate::app::Screen::Main;
    let mut origin = crate::app::test_dialog(101);
    origin.kind = crate::model::ChatKind::Private;
    let m = &mut app.extras.music;
    m.origin = Some(origin);
    m.queue = queue::Queue::new(101, docs, 1);
    m.pending = true;
    panel_frame(ctx, &mut app, vec![]);
    app
}
fn hover(ctx: &egui::Context, app: &mut App, x: f32, y: f32, ticks: usize) -> Vec<String> {
    let mut labels = panel_frame(ctx, app, vec![Event::PointerMoved(pos2(x, y))]);
    for _ in 0..ticks {
        labels = panel_frame(ctx, app, vec![]);
    }
    labels
}

#[test]
fn queue_hover_delay_and_clicks_work_without_the_profile_dialog() {
    let ctx = egui::Context::default();
    let mut app = queued(&ctx, vec![entry(1), entry(2), entry(3)]);
    let shown = |s: &[String]| s.iter().any(|l| l.contains("Audio 2"));
    let labels = hover(&ctx, &mut app, 200., 14., 3);
    assert!(!shown(&labels), "{labels:?}");
    let labels = hover(&ctx, &mut app, 219., 14., 8);
    assert!(shown(&labels), "{labels:?}");
    let labels = hover(&ctx, &mut app, 260., 113., 10);
    assert!(shown(&labels), "{labels:?}");
    // Second row starts at 35 + 5 + 49. The status line is passive.
    click(&ctx, &mut app, 260., 123.);
    assert_eq!(app.extras.music.active_index(), 0);
    click(&ctx, &mut app, 260., 105.);
    assert_eq!(app.extras.music.active_index(), 1);
    assert!(app.extras.music.pending);
    assert_eq!(app.peer_info.chat, None);
    let pos = pos2(267., 64.);
    for pressed in [true, false] {
        panel_frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    let labels = hover(&ctx, &mut app, 267., 64., 3);
    assert!(
        labels.iter().any(|l| l.contains("Сохранить в")),
        "{labels:?}"
    );
    assert!(egui::Popup::is_any_open(&ctx));
    assert_eq!(app.extras.music.active_index(), 1);
    let labels = hover(&ctx, &mut app, 611., 330., 10);
    assert!(labels.iter().any(|l| l.contains("Audio 3")), "{labels:?}");
    egui::Popup::close_all(&ctx);
    let labels = hover(&ctx, &mut app, 611., 330., 10);
    assert!(!labels.iter().any(|l| l.contains("Audio 3")), "{labels:?}");
    app.ayu.streamer_mode = true;
    let labels = hover(&ctx, &mut app, 200., 14., 11);
    assert!(!labels.iter().any(|l| l.contains("Audio 3")), "{labels:?}");
    select(&mut app, 101, 3);
    assert_eq!(app.extras.music.active_index(), 1);
    shortcut(&mut app, MediaKey::Stop);
    assert!(app.extras.music.rows().is_empty());
}

#[test]
fn single_track_uses_the_first_button_and_only_long_tracks_allow_speed_changes() {
    let ctx = egui::Context::default();
    let mut app = queued(&ctx, vec![entry(1)]);
    let labels = hover(&ctx, &mut app, 200., 14., 12);
    assert_eq!(
        labels.iter().filter(|l| l.contains("Audio 1")).count(),
        1,
        "{labels:?}"
    );
    click(&ctx, &mut app, 572., 14.);
    assert_eq!(app.settings.music.audio_rate, 10);
    assert_eq!(app.settings.music.repeat, queue::Repeat::One);
    click(&ctx, &mut app, 21., 14.);
    assert!(!app.extras.music.active());

    let mut doc = entry(1);
    let Document::Document(ref mut d) = doc else {
        unreachable!()
    };
    let DocumentAttribute::Audio(ref mut a) = d.attributes[0] else {
        unreachable!()
    };
    a.duration = 60;
    let mut app = queued(&ctx, vec![doc]);
    app.settings.music.voice_rate = 15;
    app.settings.music.last_audio_rate = 17;
    click(&ctx, &mut app, 572., 14.);
    assert_eq!(app.settings.music.audio_rate, 17);
    assert_eq!(app.settings.music.voice_rate, 15);
    assert_eq!(app.settings.music.repeat, queue::Repeat::None);
    click(&ctx, &mut app, 572., 14.);
    assert_eq!(app.settings.music.audio_rate, 10);
    assert_eq!(app.settings.music.last_audio_rate, 17);
    assert_eq!(app.settings.music.voice_rate, 15);
    assert!(app.extras.music.song_speed.is_open());
    panel_frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert!(!app.extras.music.song_speed.is_open());
    assert!(app.extras.music.active());
    click(&ctx, &mut app, 542., 14.);
    assert_eq!(app.settings.music.repeat, queue::Repeat::One);
}

#[test]
fn volume_wheel_zero_and_mute_recover_the_last_audible_level() {
    let ctx = egui::Context::default();
    let mut app = queued(&ctx, vec![entry(1), entry(2)]);
    hover(&ctx, &mut app, 510., 14., 2);
    panel_frame(
        &ctx,
        &mut app,
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(0., -1.),
            modifiers: Default::default(),
        }],
    );
    assert_eq!(app.settings.music.volume, 90);
    hover(&ctx, &mut app, 510., 78., 3);
    panel_frame(
        &ctx,
        &mut app,
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., -2.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(app.settings.music.volume, 70);
    click(&ctx, &mut app, 510., 78.);
    let volume = app.settings.music.volume;
    assert!((49..=51).contains(&volume), "{volume}");
    click(&ctx, &mut app, 510., 123.);
    assert_eq!(app.settings.music.volume, 0);
    assert!(app.settings.music.muted);
    click(&ctx, &mut app, 510., 14.);
    assert_eq!(app.settings.music.volume, volume);
    assert!(!app.settings.music.muted);
    click(&ctx, &mut app, 510., 14.);
    assert!(app.settings.music.muted);
    click(&ctx, &mut app, 510., 14.);
    assert!(!app.settings.music.muted);
}

#[test]
fn order_menu_opens_on_hover_and_toggles_the_active_mode_off() {
    let ctx = egui::Context::default();
    let mut app = queued(&ctx, vec![entry(1), entry(2)]);
    for (y, expected) in [
        (55., queue::Order::Reverse),
        (55., queue::Order::Normal),
        (95., queue::Order::Shuffle),
    ] {
        hover(&ctx, &mut app, 542., 14., 4);
        assert!(app.extras.music.order_menu.open());
        click(&ctx, &mut app, 440., y);
        assert_eq!(app.settings.music.order, expected);
        assert!(!app.extras.music.order_menu.open());
    }
}

#[test]
fn a_cache_miss_does_not_retry_every_frame_or_prevent_loading_the_same_album_in_a_playlist() {
    let ctx = egui::Context::default();
    let mut music = Music::default();
    let mut song = entry(17);
    let Document::Document(data) = &mut song else {
        unreachable!()
    };
    data.thumbs = Some(vec![
        grammers_tl_types::types::PhotoSize {
            r#type: "m".into(),
            w: 320,
            h: 320,
            size: 7500,
        }
        .into(),
    ]);
    assert!(matches!(
        music.profile_art(&song, false),
        Some(Action::Art(_, CoverPolicy::CacheOnly))
    ));
    music.loading.insert(41, (17, CoverPolicy::CacheOnly));
    assert!(!music.needs_cover(&song));
    music.received_cover(&ctx, 41, 17, None);
    assert!(music.profile_art(&song, false).is_none());
    assert!(music.needs_cover(&song));
    assert!(matches!(
        music.profile_art(&song, true),
        Some(Action::Art(_, CoverPolicy::Profile))
    ));
    music.loading.insert(42, (17, CoverPolicy::Profile));
    music.received_cover(
        &ctx,
        42,
        17,
        Some(egui::ColorImage::filled([8, 8], Color32::BLUE)),
    );
    assert!(music.art(17).is_some() && music.cache_misses.is_empty());
    assert!(!music.needs_cover(&song));
}
