use super::*;
use crate::{
    app::test_dialog,
    model::MediaPreview,
    storage::downloads::tests::{Temp, save},
    telegram::peer_info::WebPreview,
    telegram::{Command, TelegramHandle},
    text::entities::TextWithEntities,
    ui::{
        chats::tests::text_message,
        peer_info::{State, View},
    },
};
use Choice::*;
use egui::{
    Event,
    PointerButton::{self, Primary, Secondary},
    Pos2, RawInput,
};
const CHAT: i64 = -4123;
fn sample(id: i32, files: bool) -> MediaItem {
    let mut message = text_message(id);
    let mut web = None;
    if files {
        message.media = Some(MediaPreview {
            id: 6890 + i64::from(id),
            dc_id: None,
            resolution: None,
            kind: MediaKind::Document,
            round: false,
            media_unread: false,
            width: 0,
            height: 0,
            duration: None,
            voice_waveform: None,
            thumbnail_only: false,
            archived: false,
            spoiler: false,
            blurred_thumbnail: None,
            sticker: None,
            song: None,
            ttl_seconds: None,
            file_name: Some(format!("sample{id}.txt")),
            file_size: Some(512),
            mime_type: Some("text/plain".into()),
            geo: None,
        });
    } else {
        message.text = "visible".into();
        let url = format!("https://example.org/{id}");
        message.formatted = TextWithEntities::plain(&message.text);
        message.formatted.entities = vec![Entity::new(
            EntityKind::TextUrl { url: url.clone() },
            Utf16Range::new(0, 7),
        )];
        web = Some(WebPreview {
            url,
            display_url: "visible".into(),
            title: Some(format!("Item {id}")),
            description: Some("Title description".into()),
        });
    }
    MediaItem {
        message,
        web,
        thumbnail: None,
    }
}

fn fixture(ctx: &egui::Context, files: bool) -> (RAyugramApp, Chat) {
    let mut app = RAyugramApp::isolated(ctx);
    app.account.id = 11;
    let mut chat = test_dialog(CHAT);
    chat.kind = crate::model::ChatKind::Group;
    app.chats.push(chat.clone());
    let cat = if files {
        Category::Files
    } else {
        Category::Links
    };
    app.peer_info = State {
        side: true,
        standalone: true,
        chat: Some(CHAT),
        linked: Some(chat.clone()),
        view: View::Media(cat),
        media: vec![sample(32, files), sample(31, files)],
        media_loaded: true,
        ..Default::default()
    };
    (app, chat)
}

#[test]
fn context_uses_the_actual_target_and_rechecks_bulk_rights() {
    let (mut app, chat) = fixture(&egui::Context::default(), false);
    let options = |a: &RAyugramApp, id, link| {
        choices(a, &chat, a.peer_info.media_message(CHAT, id).unwrap(), link)
    };
    assert_eq!(
        options(&app, 32, true),
        [Jump, Copy, Forward, Delete, Select]
    );
    assert_eq!(options(&app, 32, false), [Jump, Forward, Delete, Select]);
    apply(&mut app, &chat, 32, Select);
    assert_eq!(options(&app, 32, false), [Jump, Forward, Delete, Clear]);
    assert_eq!(options(&app, 31, false), [Jump, Select]);
    apply(&mut app, &chat, 31, Select);
    app.peer_info.media[1].message.no_forwards = true;
    assert_eq!(options(&app, 32, false), [Jump, Delete, Clear]);
    apply(&mut app, &chat, 32, Forward);
    assert!(app.peer_info.navigation.is_none() && !app.forwarding.selecting());
    let removed = std::collections::HashSet::from([31]);
    app.peer_info.remove_media(Some(90), &removed);
    assert_eq!(app.peer_info.gallery.selected.len(), 2);
    app.peer_info.remove_media(None, &removed);
    assert_eq!(app.peer_info.gallery.selected.len(), 1);
    assert!(app.message(CHAT, 32).is_none());
    assert!(app.message_for_action(CHAT, 32).is_some());
    apply(&mut app, &chat, 32, Forward);
    assert!(app.peer_info.navigation.is_none());
    assert!(app.forwarding.selecting());
    assert!(app.selected_chat.is_none());
}

#[test]
fn file_menu_for_an_unloaded_message_only_dispatches_an_explicit_download() {
    let (mut app, chat) = fixture(&egui::Context::default(), true);
    let temp = Temp::new();
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    app.downloads = Some(temp.manager(app.account.id));
    let options = |a: &RAyugramApp| choices(a, &chat, &a.peer_info.media[0].message, false);
    assert_eq!(options(&app), [Jump, Save, Forward, Delete, Select]);
    app.peer_info.media[0].message.no_forwards = true;
    assert_eq!(options(&app), [Jump, Delete, Select]);
    apply(&mut app, &chat, 32, Save);
    assert!(rx.try_recv().is_err());
    app.peer_info.media[0].message.no_forwards = false;
    apply(&mut app, &chat, 32, Delete);
    assert!(app.delete_candidate.is_some());
    assert!(rx.try_recv().is_err());
    app.delete_candidate = None;
    apply(&mut app, &chat, 32, Save);
    let Command::DownloadMedia {
        chat_id,
        message_id,
        media_id,
        preferences,
        ..
    } = rx.try_recv().unwrap()
    else {
        panic!("expected download")
    };
    assert_eq!((chat_id, message_id, media_id), (CHAT, 32, 6922));
    assert!(preferences.ask);
    assert!(app.histories.is_empty());
    apply(&mut app, &chat, 32, Open);
    assert!(rx.try_recv().is_err());
}

#[test]
fn file_in_other_account_or_with_a_different_id_does_not_count_as_downloaded() {
    let (mut app, chat) = fixture(&egui::Context::default(), true);
    let temp = Temp::new();
    let manager = temp.manager(app.account.id);
    let file = save(&manager, 32, &temp.0.join("sample32.txt"), false);
    app.downloads = Some(manager);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        prepare(&mut app, &chat, Category::Files);
        if let Some(row) = download(&app, chat.id, &app.peer_info.media[0].message) {
            assert_eq!(row.id, file);
            break;
        }
        assert!(Instant::now() < deadline, "missing test file");
        std::thread::yield_now();
    }
    assert_eq!(
        choices(&app, &chat, &app.peer_info.media[0].message, false),
        [Jump, Reveal, Save, Forward, Delete, Select]
    );
    app.account.id = 22;
    assert!(download(&app, chat.id, &app.peer_info.media[0].message).is_none());
    app.account.id = 11;
    app.peer_info.media[0].message.media.as_mut().unwrap().id = 1;
    assert!(download(&app, chat.id, &app.peer_info.media[0].message).is_none());
}

fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let chat = app.chats[0].clone();
    let View::Media(kind) = app.peer_info.view else {
        panic!("missing shared media");
    };
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(419., 504.))),
            events,
            ..Default::default()
        },
        |ui| {
            ui.add_space(24.);
            if let Some(action) = crate::ui::peer_info::show_shared_window(ui, app, &chat, kind) {
                app.peer_info.navigation = Some(action);
            }
        },
    );
    out.textures_delta.clear();
    out.shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos + vec2(5., 8.))),
            _ => None,
        })
        .collect()
}
fn click(ctx: &egui::Context, app: &mut RAyugramApp, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    for _ in 0..3 {
        frame(ctx, app, vec![]);
    }
}
fn at(ctx: &egui::Context, app: &mut RAyugramApp, text: &str) -> Pos2 {
    let labels = frame(ctx, app, vec![]);
    labels
        .iter()
        .find(|(s, _)| s == text)
        .unwrap_or_else(|| panic!("{text} {labels:?}"))
        .1
}
#[test]
fn context_and_header_toggle_real_rows_in_both_detached_views() {
    for files in [true, false] {
        let ctx = egui::Context::default();
        let (mut app, _) = fixture(&ctx, files);
        frame(&ctx, &mut app, vec![]);
        let first = at(
            &ctx,
            &mut app,
            if files { "sample32.txt" } else { "visible" },
        );
        click(&ctx, &mut app, first, Secondary);
        at(
            &ctx,
            &mut app,
            if files {
                "Сохранить как…"
            } else {
                "Копировать ссылку"
            },
        );
        let select = at(&ctx, &mut app, "Выделить");
        click(&ctx, &mut app, select, Primary);
        assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([32]));
        at(
            &ctx,
            &mut app,
            if files {
                "1 файл"
            } else {
                "1 ссылка"
            },
        );
        let second = at(
            &ctx,
            &mut app,
            if files { "sample31.txt" } else { "Item 31" },
        );
        click(&ctx, &mut app, second, Primary);
        assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([31, 32]));
        at(
            &ctx,
            &mut app,
            if files {
                "2 файла"
            } else {
                "2 ссылки"
            },
        );
        click(&ctx, &mut app, pos2(345., 52.), Secondary);
        assert!(!app.forwarding.selecting());
        click(&ctx, &mut app, pos2(345., 52.), Primary);
        assert!(app.forwarding.selecting());
        let heading = at(&ctx, &mut app, "Переслать...");
        assert!(
            (53.0..=64.0).contains(&heading.y),
            "caption excluded: {heading:?}"
        );
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
        }
        assert!(!app.forwarding.selecting());
        assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([31, 32]));
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![]);
        }
        click(&ctx, &mut app, pos2(27., 52.), Secondary);
        assert_eq!(app.peer_info.gallery.selected.len(), 2);
        click(&ctx, &mut app, pos2(27., 52.), Primary);
        assert!(app.peer_info.gallery.selected.is_empty());
        assert!(app.delete_candidate.is_none() && app.selected_chat.is_none());
    }
}

#[test]
fn forwarding_from_detached_files_installs_only_a_draft_in_the_parent() {
    let ctx = egui::Context::default();
    for changed in [false, true] {
        let (mut app, chat) = fixture(&ctx, true);
        let mut recipient = test_dialog(19);
        recipient.title = "Receiver".into();
        app.chats.push(recipient);
        apply(&mut app, &chat, 32, Select);
        apply(&mut app, &chat, 32, Forward);
        for _ in 0..4 {
            frame(&ctx, &mut app, vec![]);
        }
        let target = at(&ctx, &mut app, "Receiver");
        click(&ctx, &mut app, target, Primary);
        assert!(!app.forwarding.selecting());
        assert_eq!(app.selected_chat, None);
        assert!(!crate::ui::forwarding::has_draft(&app, 19));
        let next = app.peer_info.navigation.take().unwrap();
        app.peer_info = State::default();
        if changed {
            app.account.id += 1;
        }
        next.open(&mut app);
        assert_eq!(app.selected_chat, (!changed).then_some(19));
        assert_eq!(crate::ui::forwarding::has_draft(&app, 19), !changed);
        assert!(app.sending.is_empty());
    }
}

#[test]
fn short_file_timestamp_uses_the_three_month_new_year_window() {
    use chrono::{Local, NaiveDate, TimeZone};
    let today = NaiveDate::from_ymd_opt(2026, 1, 4).unwrap();
    let stamp = |month| {
        super::super::file_date(
            Local.with_ymd_and_hms(2025, month, 7, 15, 38, 0).unwrap(),
            today,
        )
    };
    assert_eq!(stamp(6), "7 июн 2025 в 15:38");
    assert_eq!(stamp(9), "7 сен 2025 в 15:38");
    assert_eq!(stamp(10), "7 окт в 15:38");
}

fn note_fixture(ctx: &egui::Context, kind: Category) -> (RAyugramApp, Chat) {
    let (mut app, chat) = fixture(ctx, true);
    app.peer_info.view = View::Media(kind);
    for (i, row) in app.peer_info.media.iter_mut().enumerate() {
        let msg = &mut row.message;
        msg.sender = Some(format!("Sender {i}"));
        msg.text.clear();
        let media = msg.media.as_mut().unwrap();
        media.duration = Some(if i == 0 { 64. } else { 79. });
        media.media_unread = true;
        media.kind = MediaKind::Audio;
        if kind == Category::Voice {
            media.voice_waveform = Some(vec![3, 4]);
        } else {
            use grammers_tl_types::types as t;
            // Two different posts with the same document.
            let d: t::Document = t::Document {
                id: 55,
                access_hash: 7,
                file_reference: vec![13, 17, 23],
                date: 1,
                mime_type: "audio/mpeg".into(),
                size: 512,
                dc_id: 2,
                thumbs: None,
                video_thumbs: None,
                attributes: vec![
                    t::DocumentAttributeAudio {
                        voice: false,
                        duration: 64,
                        title: Some("Title".into()),
                        performer: Some("Singer".into()),
                        waveform: None,
                    }
                    .into(),
                ],
            };
            let raw = crate::telegram::peer_info::music::attachment(&d.into()).unwrap();
            msg.media = crate::telegram::media_preview(&raw);
            assert!(msg.media.as_ref().unwrap().song.is_some());
        }
    }
    (app, chat)
}
#[test]
fn voice_rows_keep_jump_play_and_selection_separate() {
    let ctx = egui::Context::default();
    let (mut app, chat) = note_fixture(&ctx, Category::Voice);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    frame(&ctx, &mut app, vec![]);
    let first = at(&ctx, &mut app, "Sender 0");
    let line = frame(&ctx, &mut app, vec![])
        .into_iter()
        .find(|(v, _)| v.ends_with(", 01:04"))
        .unwrap()
        .1;
    click(&ctx, &mut app, line, Primary);
    assert!(app.peer_info.navigation.take().is_some());
    assert!(rx.try_recv().is_err() && app.voice.pending.is_none());
    click(&ctx, &mut app, first + vec2(190., 0.), Primary);
    assert!(app.peer_info.navigation.is_none() && rx.try_recv().is_err());
    click(&ctx, &mut app, first, Secondary);
    let select = at(&ctx, &mut app, "Выделить");
    click(&ctx, &mut app, select, Primary);
    at(&ctx, &mut app, "1 голосовое сообщение");
    let second = at(&ctx, &mut app, "Sender 1");
    click(&ctx, &mut app, second, Primary);
    at(&ctx, &mut app, "2 голосовых сообщения");
    assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([31, 32]));
    apply(&mut app, &chat, 32, Clear);
    assert!(rx.try_recv().is_err());
    click(&ctx, &mut app, first, Primary);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::LoadVoice {
            chat_id: CHAT,
            message_id: 32,
            ..
        })
    ));
    assert!(app.voice.pending.is_some());
    assert!(app.notes.unread(
        (CHAT, 32),
        app.peer_info.media[0].message.media.as_ref().unwrap()
    ));
    click(&ctx, &mut app, first - vec2(32., -8.), Primary);
    assert!(app.voice.pending.is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn music_uses_history_context_per_post_and_no_file_references_in_json() {
    let ctx = egui::Context::default();
    let (mut app, chat) = note_fixture(&ctx, Category::Music);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    let meta = app.peer_info.media[0].message.media.as_ref().unwrap();
    let json = serde_json::to_string(meta).unwrap();
    assert!(!json.contains("file_reference") && !json.contains("access_hash"));
    let restored: MediaPreview = serde_json::from_str(&json).unwrap();
    assert!(restored.song.is_none());
    frame(&ctx, &mut app, vec![]);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::PeerProfilePage {
            request: crate::telegram::peer_info::Request::Playlist(
                crate::telegram::peer_info::music::Query::Ids
            ),
            ..
        })
    ));
    let title = at(&ctx, &mut app, "Singer – Title");
    click(&ctx, &mut app, title + vec2(200., 0.), Primary);
    assert!(rx.try_recv().is_err());
    click(&ctx, &mut app, title, Primary);
    let Ok(Command::PeerProfilePage {
        chat: CHAT,
        request:
            crate::telegram::peer_info::Request::MusicWindow {
                center: 32,
                topic: None,
            },
        token,
        ..
    }) = rx.try_recv()
    else {
        panic!("missing centered page")
    };
    assert!(app.extras.music.owns_page(CHAT, token));
    assert_eq!(app.extras.music.rows().len(), 2);
    assert!(app.extras.music.message_state((CHAT, 32), 55).is_some());
    assert!(app.extras.music.message_state((CHAT, 31), 55).is_none());
    assert!(app.extras.music.message_state((91, 32), 55).is_none());
    apply(&mut app, &chat, 31, Play);
    assert!(app.extras.music.message_state((CHAT, 31), 55).is_some());
    app.peer_info = State::default();
    assert!(app.message_for_action(CHAT, 31).is_some());
    app.extras.music.deleted(Some(CHAT), &[32].into());
    assert_eq!(app.extras.music.rows().len(), 1);
    assert!(!app.extras.music.owns_page(CHAT, token));
    app.extras.music.deleted(Some(CHAT), &[31].into());
    assert!(!app.extras.music.active());
}

#[test]
fn song_submenu_keeps_origin_and_rejects_duplicate_or_restricted_actions() {
    use crate::telegram::peer_info::{
        Page, Request,
        music::{Edit, Query, Slice},
    };
    use crate::ui::extras::music::{self as player, save::Destination};
    let ctx = egui::Context::default();
    let (mut app, chat) = note_fixture(&ctx, Category::Music);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    frame(&ctx, &mut app, vec![]);
    let Ok(Command::PeerProfilePage {
        account: 11,
        chat: 11,
        token: first,
        request: Request::Playlist(Query::Ids),
    }) = rx.try_recv()
    else {
        panic!("one saved music ids request")
    };
    let title = at(&ctx, &mut app, "Singer – Title");
    click(&ctx, &mut app, title, Secondary);
    let save = at(&ctx, &mut app, "Сохранить в...");
    click(&ctx, &mut app, save, Primary);
    let profile = at(&ctx, &mut app, "Профиль");
    at(&ctx, &mut app, "Избранное");
    at(&ctx, &mut app, "Загрузки");
    assert!(rx.try_recv().is_err());
    click(&ctx, &mut app, profile, Primary);
    let Ok(Command::PeerProfilePage {
        account: 11,
        chat: 11,
        token,
        request: Request::Playlist(Query::Change(Edit::Add(input))),
    }) = rx.try_recv()
    else {
        panic!("missing add")
    };
    assert_eq!(input.id, 55);
    let action = |app: &mut RAyugramApp, destination| {
        player::apply(app, player::Action::Save((chat.id, 32), 55, destination))
    };
    action(&mut app, Destination::Profile);
    assert!(rx.try_recv().is_err());
    assert!(!app.extras.music.owns_save(first));
    assert!(app.extras.music.owns_save(token));
    assert!(
        app.extras
            .music
            .save_result(token, Ok(Page::MusicChanged(55)))
            .is_some()
    );
    assert!(
        app.extras
            .music
            .save_result(
                first,
                Ok(Page::Playlist(Box::new(Slice {
                    saved: Some(Default::default()),
                    ..Default::default()
                })))
            )
            .is_none()
    );
    assert!(app.extras.music.in_profile(55));
    let msg = &app.peer_info.media[0].message;
    assert!(player::save::has_submenu(&app, chat.id, msg));
    assert!(!player::save::has_submenu(&app, 11, msg));
    app.peer_info.media[0].message.no_forwards = true;
    action(&mut app, Destination::Saved);
    action(&mut app, Destination::Downloads);
    assert!(rx.try_recv().is_err());
    app.peer_info.media[0].message.no_forwards = false;
    action(&mut app, Destination::Saved);
    let Ok(Command::ForwardMessages(request)) = rx.try_recv() else {
        panic!("missing saved message")
    };
    assert_eq!(request.sources.len(), 1);
    let src = &request.sources[0];
    assert_eq!((src.chat, src.message, src.media), (CHAT, 32, Some(55)));
    assert_eq!(request.destinations, [11]);
    assert!(!request.hide_author && !request.hide_caption);
}

// Popup state after leaving shared media must still refer to the post,
// including when both copies of the same song are visible in one group.
#[cfg(windows)]
#[test]
fn history_popup_uses_post_identity_display_order_and_current_rights() {
    use crate::ui::extras::music;
    let ctx = egui::Context::default();
    let (mut app, chat) = note_fixture(&ctx, Category::Music);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    let temp = Temp::new();
    app.downloads = Some(temp.manager(app.account.id));
    app.screen = crate::app::Screen::Main;
    app.peer_info.media[0].message.no_forwards = true;
    apply(&mut app, &chat, 32, Play);
    assert!(app.extras.music.message_state((CHAT, 32), 55).is_some());
    let mut changed = app.peer_info.media.clone();
    app.peer_info = State::default();
    assert!(app.extras.music.profile_state(CHAT, 55).is_none());
    let paint = |app: &mut RAyugramApp, events: Vec<Event>| {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 420.))),
                predicted_dt: 0.05,
                events,
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                music::bar(ui, app);
            },
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos + vec2(5., 8.))),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let labels = |app: &mut RAyugramApp| {
        for _ in 0..3 {
            paint(app, vec![]);
        }
        paint(app, vec![])
    };
    let select = |app: &mut RAyugramApp, pos, button| {
        for pressed in [true, false] {
            paint(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        labels(app)
    };
    paint(&mut app, vec![]);
    for _ in 0..10 {
        paint(&mut app, vec![Event::PointerMoved(pos2(210., 15.))]);
    }
    let data = labels(&mut app);
    let mut points = data
        .iter()
        .filter(|(s, p)| s.contains("Singer") && p.y > 36.)
        .map(|(_, p)| *p)
        .collect::<Vec<_>>();
    points.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(points.len(), 2, "{data:?}");
    assert_eq!(points[1].y - points[0].y, 49.);
    let menu = select(&mut app, points[0], Secondary);
    assert!(
        menu.iter().any(|(s, _)| s == "Перейти к сообщению"),
        "{menu:?}"
    );
    assert!(
        menu.iter()
            .all(|(s, _)| !s.starts_with("Сохранить") && !s.starts_with("Переслать")),
        "{menu:?}"
    );
    let pick = menu.iter().find(|(s, _)| s == "Выделить").unwrap().1;
    select(&mut app, pick, Primary);
    assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([32]));
    select(&mut app, points[1], Primary);
    assert_eq!(app.peer_info.gallery.selected, BTreeSet::from([31, 32]));
    assert!(!all(&app, &chat, &app.peer_info.gallery.selected).forward);
    apply(&mut app, &chat, 32, Clear);
    assert!(app.extras.music.message_state((CHAT, 32), 55).is_some());
    select(&mut app, points[1], Primary);
    assert!(app.extras.music.message_state((CHAT, 31), 55).is_some());
    let menu = select(&mut app, points[1], Secondary);
    assert!(
        menu.iter().any(|(s, _)| s.starts_with("Сохранить в")),
        "{menu:?}"
    );
    assert!(menu.iter().any(|(s, _)| s == "Переслать"));
    egui::Popup::close_all(&ctx);
    labels(&mut app);
    while let Ok(command) = rx.try_recv() {
        assert!(!matches!(command, Command::DownloadMedia { .. }));
    }
    apply(&mut app, &chat, 32, Open);
    assert!(rx.try_recv().is_err());
    select(&mut app, points[1] + vec2(-19., 22.), Primary);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::DownloadMedia {
            chat_id: CHAT,
            message_id: 31,
            media_id: 55,
            detached: None,
            ..
        })
    ));
    changed[1].message.media = None;
    app.extras
        .music
        .page(Ok(crate::telegram::peer_info::Page::Media(changed, None)))
        .unwrap();
    assert!(!app.extras.music.active());
}

#[cfg(windows)]
#[test]
fn pending_note_bar_handles_next_previous_disabled_secondary_and_cancel() {
    use eframe::egui::{self, Event, PointerButton as Button, Pos2, Rect, pos2, vec2};
    let ctx = egui::Context::default();
    let (mut app, _) = note_fixture(&ctx, Category::Voice);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    app.play_voice(CHAT, 31);
    let Ok(Command::LoadVoice { loading, .. }) = rx.try_recv() else {
        panic!()
    };
    let draw = |app: &mut RAyugramApp, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 420.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                crate::ui::extras::music::bar(ui, app);
            },
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="25%"))
    };
    let click = |app: &mut RAyugramApp, x: f32, y: f32, button| {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            draw(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    loading
        .progress
        .store(128, std::sync::atomic::Ordering::Relaxed);
    assert!(draw(&mut app, vec![]));
    click(&mut app, 21., 14., Button::Primary);
    click(&mut app, 71., 14., Button::Secondary);
    click(&mut app, 330., 32., Button::Primary);
    assert!(rx.try_recv().is_err());
    assert_eq!(app.voice.active_note(), Some((CHAT, 31)));
    click(&mut app, 71., 14., Button::Primary);
    assert!(loading.cancel.has_changed().is_err());
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::LoadVoice { message_id: 32, .. })
    ));
    click(&mut app, 21., 14., Button::Primary);
    let Ok(Command::LoadVoice {
        message_id: 31,
        loading,
        ..
    }) = rx.try_recv()
    else {
        panic!()
    };
    click(&mut app, 46., 14., Button::Primary);
    assert!(loading.cancel.has_changed().is_err());
    assert!(app.voice.active_note().is_none());
}

#[test]
fn video_notes_with_a_soundtrack_show_the_sender_and_stay_out_of_the_music_queue() {
    use grammers_client::media::Media;
    use grammers_tl_types::{enums as e, types as t};
    let ctx = egui::Context::default();
    let (mut app, _) = note_fixture(&ctx, Category::Voice);
    let row = &mut app.peer_info.media[0].message;
    let voice = t::DocumentAttributeAudio {
        voice: false,
        duration: 4,
        title: None,
        performer: None,
        waveform: None,
    };
    let video = t::DocumentAttributeVideo {
        round_message: true,
        supports_streaming: true,
        nosound: false,
        duration: 4.0,
        w: 384,
        h: 384,
        preload_prefix_size: None,
        video_start_ts: None,
        video_codec: None,
    };
    for attrs in [
        vec![video.clone().into(), voice.clone().into()],
        vec![voice.clone().into(), video.clone().into()],
    ] {
        let raw: e::Document = t::Document {
            id: 102,
            access_hash: 1,
            file_reference: vec![1],
            date: 1,
            mime_type: "video/mp4".into(),
            size: 4096,
            dc_id: 2,
            thumbs: None,
            video_thumbs: None,
            attributes: attrs,
        }
        .into();
        assert!(!crate::telegram::peer_info::music::playable(&raw));
        let item = Media::Document(grammers_client::media::Document::from_raw_media(
            t::MessageMediaDocument {
                document: Some(raw),
                nopremium: false,
                spoiler: false,
                video: false,
                round: true,
                voice: false,
                alt_documents: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            },
        ));
        let preview = crate::telegram::media_preview(&item).unwrap();
        assert!(preview.round && preview.song.is_none() && preview.kind == MediaKind::Video);
        row.media = Some(preview);
    }
    app.account.name = "Current name".into();
    let mut saved = test_dialog(app.account.id);
    saved.kind = crate::model::ChatKind::Saved;
    saved.title = "Избранное".into();
    app.chats.push(saved);
    app.peer_info.media[1].message.sender_id = Some(app.account.id);
    frame(&ctx, &mut app, vec![]);
    at(&ctx, &mut app, "Current name");
    let first = at(&ctx, &mut app, "Sender 0");
    click(&ctx, &mut app, first, Secondary);
    let jump = at(&ctx, &mut app, "Перейти к сообщению");
    // The visible menu starts 5 px to the right of the click. The test
    // collector adds another 5 px to the label in the 54 px icon layout.
    assert!(
        (jump.x - first.x - 64.).abs() <= 1.,
        "{first:?} -> {jump:?}"
    );
    assert!(
        (jump.y - first.y - 22.).abs() <= 2.,
        "{first:?} -> {jump:?}"
    );
    at(&ctx, &mut app, "Сохранить как…");
    assert!(
        frame(&ctx, &mut app, vec![])
            .iter()
            .all(|(s, _)| s != "Unknown Track" && s != "Сохранить в...")
    );
}
