use super::*;
use egui::PointerButton::{Primary, Secondary};
use grammers_tl_types::types as t;
fn track(id: i64) -> Document {
    t::Document {
        id,
        access_hash: 2,
        file_reference: vec![1],
        date: 1,
        mime_type: "audio/mpeg".into(),
        size: 1048576,
        thumbs: None,
        video_thumbs: None,
        dc_id: 4,
        attributes: vec![
            t::DocumentAttributeAudio {
                voice: false,
                duration: 90,
                title: Some(format!("Track {id}")),
                performer: Some("Artist".into()),
                waveform: None,
            }
            .into(),
        ],
    }
    .into()
}
fn playlist() -> List {
    List {
        rows: (1..=3).map(track).collect(),
        initialized: true,
        ..Default::default()
    }
}
fn ids(list: &List) -> Vec<i64> {
    list.rows.iter().map(|d| d.id()).collect()
}
#[test]
fn move_uses_preceding_document_in_new_order_and_waits_for_success() {
    for (id, to, after, expected) in [
        (1, 1, Some(2), [2, 1, 3]),
        (1, 2, Some(3), [2, 3, 1]),
        (3, 1, Some(1), [1, 3, 2]),
        (2, 0, None, [2, 1, 3]),
    ] {
        let mut list = playlist();
        let edit = list.reorder(id, to).unwrap();
        let Edit::Move(_, ref reference) = edit else {
            panic!()
        };
        assert_eq!(reference.as_ref().map(|d| d.id), after);
        let q = Query::Change(edit);
        let mut info = Some(Ok(Info {
            music: Some(track(1)),
            ..Default::default()
        }));
        assert!(list.begin(21, &q));
        assert!(!list.begin(22, &q));
        assert_eq!(list.pending_move(), Some(((id - 1) as usize, to)));
        list.receive(Err("offline".into()), true, &mut info);
        assert_eq!(ids(&list), [1, 2, 3]);
        assert!(list.edit.is_none());
        assert_eq!(list.pending_move(), None);
        assert!(list.begin(23, &q));
        list.receive(Ok(Page::MusicChanged(id)), true, &mut info);
        assert_eq!(ids(&list), expected);
        assert_eq!(info.unwrap().unwrap().music.unwrap().id(), expected[0]);
    }
}
#[test]
fn overlapping_pages_remove_and_last_item_keep_correct_offset() {
    let mut list = playlist();
    list.next = Some(3);
    assert!(list.begin(1, &Query::List(3)));
    let mut info = Some(Ok(Info::default()));
    list.receive(
        Ok(Page::Playlist(Box::new(api::Slice {
            tracks: vec![track(3), track(4)],
            next: Some(5),
            saved: None,
        }))),
        true,
        &mut info,
    );
    assert_eq!(ids(&list), [1, 2, 3, 4]);
    for id in 1..=4 {
        assert!(list.begin(
            2,
            &Query::Change(Edit::Remove(api::input(&track(id)).unwrap()))
        ));
        list.receive(Ok(Page::MusicChanged(id)), true, &mut info);
        assert_eq!(list.next, Some(5 - id as i32));
    }
    assert!(list.more());
    assert!(list.begin(3, &Query::List(1)));
    list.receive(Ok(Page::Playlist(Box::default())), true, &mut info);
    assert!(!list.more());
    assert!(info.unwrap().unwrap().music.is_none());
}
fn painted(
    ctx: &egui::Context,
    app: &mut RAyugramApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            let rect = ui.max_rect().with_min_y(24.);
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            show_overlay(&mut content, app);
        },
    );
    out.textures_delta.clear();
    out
}
fn frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<egui::Event>) -> Vec<String> {
    painted(ctx, app, events)
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                Some(t.galley.job.text.clone())
            } else {
                None
            }
        })
        .collect()
}
fn click(
    ctx: &egui::Context,
    app: &mut RAyugramApp,
    pos: Pos2,
    button: egui::PointerButton,
) -> Vec<String> {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    button,
                    pos,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    for _ in 0..3 {
        frame(ctx, app, vec![]);
    }
    frame(ctx, app, vec![])
}
fn ready(ctx: &egui::Context, mine: bool) -> RAyugramApp {
    let mut app = RAyugramApp::isolated(ctx);
    app.account.id = 1;
    app.screen = crate::app::Screen::Main;
    let mut chat = crate::app::test_dialog(if mine { 1 } else { 19 });
    chat.kind = ChatKind::Private;
    open_link(&mut app, chat);
    app.peer_info.result = Some(Ok(Info {
        music: Some(track(1)),
        ..Default::default()
    }));
    app.peer_info.view = View::Playlist;
    app.peer_info.playlist = playlist();
    for _ in 0..4 {
        frame(ctx, &mut app, vec![]);
    }
    app
}
#[test]
fn owner_and_contact_context_menus_and_left_click_are_separate() {
    for mine in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let body = frame(&ctx, &mut app, vec![]);
        assert!(
            body.iter().any(|v| v
                == if mine {
                    "Ваш плейлист"
                } else {
                    "Плейлист"
                }),
            "{body:?}"
        );
        assert!(body.iter().any(|v| v == "Artist – Track 1"), "{body:?}");
        let at = pos2(415., 142.);
        let menu = click(&ctx, &mut app, at, Secondary);
        for (label, expected) in [
            ("Сохранить как...", mine),
            ("Сохранить в...", !mine),
            ("Переслать", true),
            ("Удалить", mine),
        ] {
            assert_eq!(menu.iter().any(|v| v == label), expected, "{menu:?}");
        }
        assert!(!app.extras.music.active());
        egui::Popup::close_all(&ctx);
        frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, at, Primary);
        assert!(
            app.extras
                .music
                .track_state(1)
                .is_some_and(|(playing, progress)| !playing && progress == Some(0.))
        );
        click(&ctx, &mut app, at, Primary);
        assert!(!app.extras.music.active());
        assert!(app.peer_info.playlist.pending.is_none());
    }
}
#[test]
fn remove_is_confirmed_and_cancel_does_not_change_the_queue() {
    for mine in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let chat = app.peer_info.linked.clone().unwrap();
        perform(&mut app, &chat, Event::Delete(2));
        assert_eq!(app.peer_info.playlist.deleting.is_some(), mine);
        if mine {
            for _ in 0..4 {
                frame(&ctx, &mut app, vec![]);
            }
            assert!(
                frame(&ctx, &mut app, vec![])
                    .iter()
                    .any(|text| text == "Отмена")
            );
            frame(
                &ctx,
                &mut app,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            assert_eq!(app.peer_info.playlist.deleting, None);
        }
        assert!(app.peer_info.playlist.pending.is_none());
        assert_eq!(ids(&app.peer_info.playlist), [1, 2, 3]);
    }
}
#[test]
fn player_can_page_and_switch_after_the_profile_layer_closes() {
    use crate::ui::shortcuts::MediaKey;
    let ctx = egui::Context::default();
    let mut app = ready(&ctx, false);
    let chat = app.peer_info.linked.clone().unwrap();
    app.peer_info.playlist.next = Some(3);
    perform(&mut app, &chat, Event::Play(3));
    let original = app.extras.music.token;
    assert!(original > 0);
    app.peer_info = State::default();
    let mut out = ctx.run_ui(Default::default(), |ui| music::bar(ui, &mut app));
    out.textures_delta.clear();
    assert!(app.extras.music.active());
    app.extras
        .music
        .page(Ok(Page::Playlist(Box::new(api::Slice {
            tracks: vec![track(3), track(4)],
            ..Default::default()
        }))))
        .unwrap();
    assert!(music::shortcut(&mut app, MediaKey::Next));
    assert!(app.extras.music.track_state(4).is_some());
    assert!(!app.extras.music.owns(original));
    assert!(music::shortcut(&mut app, MediaKey::Previous));
    assert!(app.extras.music.track_state(3).is_some());
    assert!(music::shortcut(&mut app, MediaKey::Stop));
    assert!(!app.extras.music.active());
}

#[test]
fn no_cover_and_corner_download_are_visible_and_hit_independently() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx, false);
    // Let the profile layer finish fading in before comparing absolute palette values.
    for _ in 0..16 {
        frame(&ctx, &mut app, vec![]);
    }
    let out = painted(&ctx, &mut app, vec![]);
    let bg = color("msgFileInBg");
    assert_ne!(bg, color("historyFileInIconFg"));
    let center = out
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Circle(c) if c.fill == bg && c.radius == 18. => Some(c.center),
            _ => None,
        })
        .expect("no-cover play circle");
    let badge = center + vec2(13., 13.);
    assert!(out.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Circle(c)
            if c.fill == bg && c.center == badge && (9.0..=10.0).contains(&c.radius))
    }));
    click(&ctx, &mut app, badge, Primary);
    assert!(!app.extras.music.active());
    click(&ctx, &mut app, center, Primary);
    assert!(app.extras.music.track_state(1).is_some());
}

#[test]
fn handle_shares_the_context_menu_but_status_and_empty_space_do_not_start_playback() {
    let ctx = egui::Context::default();
    let mut app = ready(&ctx, true);
    let handle = pos2(640., 150.);
    for pos in [handle, pos2(395., 163.), pos2(545., 142.)] {
        click(&ctx, &mut app, pos, Primary);
        assert!(!app.extras.music.active());
        assert!(app.peer_info.playlist.pending.is_none());
    }
    let outside = click(&ctx, &mut app, pos2(661., 149.), Secondary);
    assert!(!outside.iter().any(|v| v == "Удалить"));
    let menu = click(&ctx, &mut app, handle, Secondary);
    for item in ["Сохранить как...", "Переслать", "Удалить"] {
        assert!(menu.iter().any(|v| v == item), "{menu:?}");
    }
    assert!(!app.extras.music.active());
    assert!(app.peer_info.playlist.pending.is_none());
}

fn drag(ctx: &egui::Context, app: &mut RAyugramApp, start: Pos2, end: Pos2) {
    let pointer = |pos, pressed| egui::Event::PointerButton {
        button: Primary,
        pos,
        pressed,
        modifiers: Default::default(),
    };
    frame(
        ctx,
        app,
        vec![egui::Event::PointerMoved(start), pointer(start, true)],
    );
    frame(ctx, app, vec![egui::Event::PointerMoved(end)]);
    frame(ctx, app, vec![pointer(end, false)]);
    frame(ctx, app, vec![]);
}
#[test]
fn only_owner_drag_past_threshold_in_reorder_area_queues_a_move() {
    for mine in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, mine);
        let start = pos2(640., 135.);
        let dest = pos2(640., 198.);
        // A tiny movement across the row boundary is still a click.
        drag(&ctx, &mut app, pos2(640., 172.), pos2(640., 178.));
        drag(&ctx, &mut app, start, pos2(640., 420.));
        drag(&ctx, &mut app, pos2(550., 135.), dest);
        assert!(app.peer_info.playlist.pending.is_none());
        drag(&ctx, &mut app, start, dest);
        let list = &app.peer_info.playlist;
        assert_eq!(list.pending_move(), mine.then_some((0, 1)));
        assert_eq!(ids(list), [1, 2, 3]);
        assert!(!app.extras.music.active());
        if mine {
            let text = frame(&ctx, &mut app, vec![]);
            let rows: Vec<_> = text
                .iter()
                .filter(|s| s.starts_with("Artist"))
                .map(String::as_str)
                .collect();
            assert_eq!(
                rows,
                ["Artist – Track 2", "Artist – Track 1", "Artist – Track 3"]
            );
            app.peer_info
                .playlist
                .receive(Err("offline".into()), true, &mut None);
            let text = frame(&ctx, &mut app, vec![]);
            assert_eq!(
                text.iter().find(|s| s.starts_with("Artist")).unwrap(),
                "Artist – Track 1"
            );
        }
    }
}

#[test]
fn returning_to_the_profile_restarts_the_collectible_tooltip_delay() {
    for escape in [false, true] {
        let ctx = egui::Context::default();
        let mut app = ready(&ctx, true);
        let now = std::time::Instant::now();
        app.peer_info.badge_started = Some(now - std::time::Duration::from_secs(10));
        if escape {
            frame(
                &ctx,
                &mut app,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
        } else {
            click(&ctx, &mut app, pos2(310., 92.), Primary);
        }
        assert!(app.peer_info.view == View::Details);
        assert_eq!(app.peer_info.chat, Some(1));
        assert!(
            app.peer_info
                .badge_started
                .is_some_and(|start| start >= now)
        );
        assert!(!app.extras.music.active());
    }
}
