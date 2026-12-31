use super::*;
use crate::telegram::channel_tools::live_call::Participant;
use egui::{Event, PointerButton, Pos2};

const CHAT: i64 = -1_000_000_012_345;

fn info(id: i64, count: i32) -> Summary {
    Summary {
        input: InputGroupCall {
            id,
            access_hash: 33,
        },
        count,
        schedule: None,
        title: "Произвольная тема".into(),
        rtmp: false,
        listeners_hidden: false,
        version: 15,
    }
}

fn app() -> App {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.connecting = false;
    let mut chat = crate::app::test_dialog(CHAT);
    chat.kind = ChatKind::Group;
    chat.broadcast = false;
    app.chats.push(chat);
    app.selected_chat = Some(CHAT);
    app.channel_tools.live.begin_details(CHAT);
    app
}

fn open(app: &mut App) {
    let mut details = Details {
        live_call: Some(info(7, 6).input),
        ..Default::default()
    };
    app.channel_tools.live.details(CHAT, &mut details);
    let state = &mut app.channel_tools.live;
    state.pending = Some(10);
    state.dirty = false;
    channel_tools::receive(
        app,
        CHAT,
        10,
        Ok(Page::LiveCall(Some(Snapshot {
            summary: info(7, 6),
            people: (1..=3)
                .map(|id| Participant {
                    id,
                    name: format!("Автор {id}"),
                    recent: 5,
                    can_speak: true,
                })
                .collect(),
        }))),
    );
}

fn frame(app: &mut App, events: Vec<Event>, width: f32, time: f64) -> (f32, Vec<(String, Pos2)>) {
    let ctx = app.context.clone();
    let chat = app.chats[0].clone();
    let mut y = 0.;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            time: Some(time),
            ..Default::default()
        },
        |ui| {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(333., 78.), vec2(width, 850.))),
            );
            pane.spacing_mut().item_spacing.y = 0.;
            show(&mut pane, app, &chat);
            y = pane.available_rect_before_wrap().top();
        },
    );
    output.textures_delta.clear();
    let text = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos)),
            _ => None,
        })
        .collect();
    (y, text)
}

fn press(app: &mut App, p: Pos2, b: PointerButton, start: f64) {
    for (i, pressed) in [true, false].into_iter().enumerate() {
        frame(
            app,
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    pressed,
                    button: b,
                    modifiers: Default::default(),
                },
            ],
            626.,
            start + i as f64 * 0.1,
        );
    }
}

fn capture(a: &mut App) -> tokio::sync::mpsc::UnboundedReceiver<Command> {
    let (worker, rx) = crate::telegram::TelegramHandle::capture();
    a.worker = Some(worker);
    rx
}

fn assert_join(mut rx: tokio::sync::mpsc::UnboundedReceiver<Command>) {
    let mut joined = 0;
    while let Ok(command) = rx.try_recv() {
        if let Command::Call(action) = command {
            assert!(matches!(
                action,
                crate::telegram::calls::Action::Start(
                    Target::Group {
                        id: CHAT,
                        create: false,
                        expected: Some(7),
                        ..
                    },
                    _,
                    _
                )
            ));
            joined += 1;
        }
    }
    assert_eq!(joined, 1);
}

#[test]
fn menu_uses_the_same_room_as_the_bar_and_cannot_schedule_over_it() {
    let mut a = app();
    open(&mut a);
    let mut rx = capture(&mut a);
    crate::ui::calls::group(&mut a, CHAT, false, true, true);
    assert!(a.calls.choose.is_none());
    assert!(!a.calls.active());
    assert!(rx.try_recv().is_err());
    crate::ui::calls::group(&mut a, CHAT, false, false, false);
    assert_join(rx);
}

#[test]
fn already_running_chat_is_above_pins_and_only_left_click_joins() {
    for p in [pos2(367., 96.), pos2(647., 101.), pos2(901., 101.)] {
        let mut a = app();
        open(&mut a);
        let rx = capture(&mut a);
        assert!(a.chats[0].marks.call_not_empty);
        let (y, text) = frame(&mut a, vec![], 626., 0.);
        assert_eq!(y, 127.);
        assert!(
            text.iter()
                .any(|(s, t)| s == "Видеочат" && *t == pos2(350., 84.)),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|(s, t)| s == "6 участников" && *t == pos2(350., 102.)),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|(s, t)| s == "Подключиться" && t.y == 94. && (t.x == 837. || !cfg!(windows))),
            "{text:?}"
        );
        assert!(!a.calls.active());
        press(&mut a, p, PointerButton::Secondary, 1.);
        assert!(!a.calls.active());
        for (index, y) in [77., 127., 129.].into_iter().enumerate() {
            press(
                &mut a,
                pos2(p.x, y),
                PointerButton::Primary,
                2. + index as f64 * 0.25,
            );
            assert!(!a.calls.active());
        }
        press(&mut a, p, PointerButton::Primary, 3.);
        assert!(a.calls.pending);
        assert_join(rx);
    }
}

#[test]
fn scheduled_live_and_empty_rooms_follow_call_state() {
    let mut a = app();
    open(&mut a);
    let mut live = info(7, 0);
    assert!(!live.visible());
    live.schedule = Some(1_840_000_000);
    assert!(live.visible());
    let (title, when) = captions(&live, true, 1_839_999_900);
    assert_eq!(title, live.title);
    assert!(when.contains("сегодня") || when.contains("завтра"));
    changed(&mut a, &Change::Updated(Some(CHAT), live.clone()));
    let (_, labels) = frame(&mut a, vec![], 126., 0.);
    assert_eq!(labels.len(), 1, "{labels:?}");
    live.schedule = None;
    live.count = 21;
    assert_eq!(
        captions(&live, true, 0),
        ("Трансляция".into(), "21 участник".into())
    );
    assert_eq!(countdown(3601), "01:00:01");
    assert_eq!(countdown(-3), "−00:03");
    assert_eq!(countdown(86400), "1 ДЕНЬ");
    assert_eq!(countdown(0), "00:00");
    let mut a = app();
    open(&mut a);
    a.calls.view = Some(crate::telegram::calls::View::preview(CHAT, String::new()));
    assert_eq!(frame(&mut a, vec![], 626., 0.).0, 78.);
}

#[test]
fn pushes_win_over_late_get_full_and_participant_replies() {
    let mut a = app();
    open(&mut a);
    a.channel_tools.live.pending = Some(20);
    changed(&mut a, &Change::Updated(Some(CHAT), info(52, 11)));
    let mut details = Details {
        live_call: Some(info(7, 6).input),
        ..Default::default()
    };
    a.channel_tools.live.details(CHAT, &mut details);
    assert_eq!(details.live_call.unwrap().id, 52);
    channel_tools::receive(&mut a, CHAT, 20, Ok(Page::LiveCall(None)));
    changed(&mut a, &Change::Ended(Some(CHAT), 7));
    assert_eq!(a.channel_tools.live.id(), Some(52));
    let change = Change::Members {
        call: 52,
        version: 16,
        changes: vec![(8, false, true)],
    };
    for _ in 0..2 {
        changed(&mut a, &change);
    }
    assert_eq!(
        a.channel_tools.live.room.as_ref().unwrap().summary.count,
        12
    );
    changed(&mut a, &Change::Ended(None, 52));
    assert!(!a.chats[0].marks.call_not_empty);
    assert!(a.channel_tools.live.room.is_none());
    let mut details = Details {
        live_call: Some(info(52, 11).input),
        ..Default::default()
    };
    a.channel_tools.live.details(CHAT, &mut details);
    assert!(details.live_call.is_none());
    assert_eq!(frame(&mut a, vec![], 626., 1.).0, 78.);
}

#[test]
fn participants_and_speech_do_not_leak_between_chats() {
    let mut a = app();
    open(&mut a);
    changed(
        &mut a,
        &Change::Speaking {
            chat: CHAT,
            peer: 3,
        },
    );
    changed(
        &mut a,
        &Change::Speaking {
            chat: CHAT - 1,
            peer: 2,
        },
    );
    assert_eq!(a.channel_tools.live.room.as_ref().unwrap().people[0].id, 3);
    a.channel_tools.live.begin_details(CHAT - 1);
    changed(&mut a, &Change::Updated(Some(CHAT), info(7, 4)));
    assert!(a.channel_tools.live.room.is_none());
    assert!(a.channel_tools.live.speaking.is_empty());
    assert_eq!(frame(&mut a, vec![], 626., 1.).0, 78.);
}

#[test]
fn late_snapshot_cannot_restore_a_departed_speaker_or_hide_a_live_call() {
    let mut a = app();
    open(&mut a);
    let old = a.channel_tools.live.room.clone().unwrap();
    a.channel_tools.live.pending = Some(120);
    changed(
        &mut a,
        &Change::Members {
            call: 7,
            version: 16,
            changes: vec![(2, true, false)],
        },
    );
    channel_tools::receive(&mut a, CHAT, 120, Ok(Page::LiveCall(Some(old))));
    let now = a.channel_tools.live.room.as_ref().unwrap();
    assert_eq!(now.summary.count, 5);
    assert!(!now.people.iter().any(|p| p.id == 2));
    a.channel_tools.live.pending = Some(121);
    a.channel_tools.live.dirty = false;
    let mut fresh = info(7, 8);
    fresh.version = 17;
    changed(&mut a, &Change::Updated(Some(CHAT), fresh));
    channel_tools::receive(&mut a, CHAT, 121, Ok(Page::LiveCall(None)));
    assert_eq!(a.channel_tools.live.room.as_ref().unwrap().summary.count, 8);
    assert!(a.channel_tools.live.dirty);
}

#[test]
fn hidden_owner_adjusts_only_the_displayed_count() {
    let mut a = app();
    open(&mut a);
    a.chats[0].broadcast = true;
    let room = a.channel_tools.live.room.as_mut().unwrap();
    room.people[0].id = CHAT;
    room.summary.listeners_hidden = true;
    let (_, text) = frame(&mut a, vec![], 626., 0.);
    assert!(text.iter().any(|(s, _)| s == "5 участников"));
    let room = a.channel_tools.live.room.as_mut().unwrap();
    assert_eq!(room.summary.count, 6);
    room.summary.rtmp = true;
    room.summary.count = 1;
    let (y, text) = frame(&mut a, vec![], 626., 1.);
    assert_eq!(y, 127.);
    assert!(text.iter().any(|(s, _)| s == "Трансляция"));
    assert!(!text.iter().any(|(s, _)| s.starts_with("0 участ")));
}

fn key(key: egui::Key, pressed: bool, repeat: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat,
        modifiers: Default::default(),
    }
}

#[test]
fn tab_focus_submits_only_on_a_matching_key_release() {
    use egui::Key::*;
    for k in [Space, Enter] {
        let mut a = app();
        open(&mut a);
        let rx = capture(&mut a);
        frame(&mut a, vec![], 626., 0.);
        frame(&mut a, vec![key(k, false, false)], 626., 0.1);
        assert!(!a.calls.active());
        frame(&mut a, vec![key(Tab, true, false)], 626., 0.2);
        frame(&mut a, vec![key(Tab, false, false)], 626., 0.3);
        assert!(a.context.memory(|m| m.focused().is_some()));
        frame(&mut a, vec![key(k, true, false)], 626., 0.4);
        frame(&mut a, vec![key(k, true, true)], 626., 0.5);
        assert!(!a.calls.active());
        frame(&mut a, vec![key(k, false, false)], 626., 0.6);
        assert!(a.calls.pending);
        assert_join(rx);
    }
}

fn talk(a: &mut App, peer: i64) {
    changed(a, &Change::Speaking { chat: CHAT, peer });
}

fn order(a: &App) -> Vec<i64> {
    a.channel_tools
        .live
        .room
        .as_ref()
        .unwrap()
        .people
        .iter()
        .map(|p| p.id)
        .collect()
}

#[test]
fn speech_outside_first_page_resolves_once_and_preserves_speaker_order() {
    use crate::telegram::TelegramHandle;
    let mut a = app();
    open(&mut a);
    let (worker, mut rx) = TelegramHandle::capture();
    let first_page = a.channel_tools.live.room.clone().unwrap();
    a.worker = Some(worker);
    talk(&mut a, 2);
    talk(&mut a, 3);
    talk(&mut a, 2);
    assert_eq!(order(&a), [2, 3, 1]);
    talk(&mut a, 9);
    talk(&mut a, 9);
    frame(&mut a, vec![], 626., 0.);
    let mut queries = Vec::new();
    while let Ok(c) = rx.try_recv() {
        match c {
            Command::ChannelTools {
                chat: CHAT,
                token,
                request: Request::LiveSpeakers(input, ids),
            } => {
                assert_eq!(input.id, 7);
                assert_eq!(ids, [9]);
                queries.push(token);
            }
            Command::Call(..) | Command::ChannelTools { .. } => panic!("unexpected join or reload"),
            _ => {}
        }
    }
    assert_eq!(queries.len(), 1);
    let p = Participant {
        id: 9,
        name: "Имя".to_owned(),
        recent: 0,
        can_speak: true,
    };
    channel_tools::receive(
        &mut a,
        CHAT,
        queries[0],
        Ok(Page::LiveSpeakers(vec![p.clone()])),
    );
    assert_eq!(order(&a), [2, 3, 9]);
    a.channel_tools.live.snapshot(first_page.clone());
    assert_eq!(order(&a), [2, 3, 9]);
    let mut reordered = first_page;
    reordered.people.reverse();
    a.channel_tools.live.snapshot(reordered);
    assert_eq!(order(&a), [2, 3, 9]);
    assert_eq!(a.channel_tools.live.room.as_ref().unwrap().summary.count, 6);
    assert!(!a.calls.active());
    changed(
        &mut a,
        &Change::Members {
            call: 7,
            version: 16,
            changes: vec![(9, true, false)],
        },
    );
    a.channel_tools.live.resolved(vec![p], Instant::now());
    assert_eq!(order(&a), [2, 3]);
}

#[test]
fn no_expired_or_blocked_speaker_and_no_previous_chat_after_switch() {
    let mut a = app();
    open(&mut a);
    a.channel_tools.live.room.as_mut().unwrap().people[1].can_speak = false;
    talk(&mut a, 2);
    assert_eq!(order(&a), [1, 2, 3]);
    a.channel_tools
        .live
        .speak(10, Instant::now() - Duration::from_secs(7));
    let p = Participant {
        id: 10,
        name: String::new(),
        recent: 1,
        can_speak: true,
    };
    a.channel_tools
        .live
        .resolved(vec![p.clone()], Instant::now());
    assert_eq!(order(&a), [1, 2, 3]);
    talk(&mut a, 10);
    a.channel_tools.live.pending = Some(874);
    a.channel_tools.live.resolving = vec![10];
    changed(&mut a, &Change::Updated(Some(CHAT), info(345, 8)));
    channel_tools::receive(&mut a, CHAT, 874, Ok(Page::LiveSpeakers(vec![p])));
    assert!(order(&a).is_empty());
    assert!(a.channel_tools.live.unknown.is_empty());
    assert!(a.channel_tools.live.resolving.is_empty());
}

#[test]
fn offline_or_signing_out_cannot_leave_a_phantom_join() {
    for state in 0..4 {
        let mut a = app();
        open(&mut a);
        let mut rx = (state != 0).then(|| capture(&mut a));
        a.connecting = state == 1;
        a.connection_failed = state == 2;
        a.signing_out = state == 3;
        frame(&mut a, vec![], 626., 0.);
        press(&mut a, pos2(901., 101.), PointerButton::Primary, 1.);
        assert!(!a.calls.active());
        if let Some(rx) = &mut rx {
            while let Ok(c) = rx.try_recv() {
                assert!(!matches!(c, Command::Call(..)));
            }
        }
    }
}

#[test]
fn failed_speaker_lookup_retries_only_recent_peers_still_in_room() {
    let mut a = app();
    open(&mut a);
    let _rx = capture(&mut a);
    for id in 7..=9 {
        talk(&mut a, id);
    }
    frame(&mut a, vec![], 626., 0.);
    let token = a.channel_tools.live.pending.unwrap();
    assert_eq!(a.channel_tools.live.resolving, [7, 8, 9]);
    changed(
        &mut a,
        &Change::Members {
            call: 7,
            version: 16,
            changes: vec![(8, true, false)],
        },
    );
    channel_tools::receive(&mut a, CHAT, token, Err("offline".into()));
    let state = &mut a.channel_tools.live;
    assert_eq!(state.unknown, [7, 9]);
    state
        .speaking
        .insert(7, Instant::now() - Duration::from_secs(10));
    state.dirty = false;
    state.retry = None;
    talk(&mut a, 9);
    frame(&mut a, vec![], 626., 1.);
    assert_eq!(a.channel_tools.live.resolving, [9]);
}

#[test]
fn button_press_cannot_join_a_replacement_call_or_a_call_which_ended() {
    for replace in [false, true] {
        let mut a = app();
        open(&mut a);
        let mut rx = capture(&mut a);
        let p = pos2(900., 103.);
        let click = |pressed| {
            vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        frame(&mut a, vec![], 626., 0.);
        frame(&mut a, click(true), 626., 0.1);
        changed(&mut a, &Change::Ended(Some(CHAT), 7));
        if replace {
            changed(&mut a, &Change::Updated(Some(CHAT), info(11, 4)));
        }
        frame(&mut a, click(false), 626., 0.2);
        assert!(!a.calls.active());
        while let Ok(c) = rx.try_recv() {
            assert!(!matches!(c, Command::Call(..)));
        }
        assert_eq!(a.chats[0].marks.call_not_empty, replace);
    }
}

// Exercise the real history, including the top panel and the pinned bar.
// An already running room is learned exclusively through the details and
// phone.getGroupCall replies. No UpdateGroupCall or speaking event is injected.
#[test]
fn opening_a_chat_with_a_running_room_shifts_the_actual_pin_and_never_autojoins() {
    use crate::telegram::channel_tools::Entry;
    for (kind, title) in [
        (ChatKind::Group, "Видеочат"),
        (ChatKind::Channel, "Трансляция"),
    ] {
        let mut app = app();
        app.channel_tools.live = Default::default();
        app.account.id = 405;
        app.chats[0].kind = kind;
        app.chats[0].broadcast = kind == ChatKind::Channel;
        app.visible_chats.push(CHAT);
        let mut rx = capture(&mut app);
        let ctx = app.context.clone();
        let history = |a: &mut App, time: f64| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 24.), vec2(960., 1024.))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| chats::show_main_with_attach_callbacks(a, ui, Default::default()),
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = s.shape {
                        Some((t.galley.text().to_owned(), t.pos.y))
                    } else {
                        None
                    }
                })
                .collect::<std::collections::HashMap<_, _>>()
        };
        let next = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Command>, details| {
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    Command::ChannelTools {
                        chat: CHAT,
                        token,
                        request: Request::Details,
                    } if details => return token,
                    Command::ChannelTools {
                        chat: CHAT,
                        token,
                        request: Request::LiveCall(call),
                    } if !details => {
                        assert_eq!(call.id, 7);
                        return token;
                    }
                    Command::Call(_) => panic!("opening a chat must not start a call"),
                    _ => (),
                }
            }
            panic!("missing request for details={details}")
        };
        history(&mut app, 0.);
        let token = next(&mut rx, true);
        let summary = info(7, 6);
        let details = Details {
            live_call: Some(summary.input.clone()),
            pinned: Some(Entry {
                id: 81,
                avatar: None,
                title: String::new(),
                text: "Вопрос".into(),
                date: 900,
            }),
            ..Default::default()
        };
        channel_tools::receive(&mut app, CHAT, token, Ok(Page::Details(details)));
        let pin = "Закреплённое сообщение";
        let before = history(&mut app, 0.1);
        assert_eq!(before.get(pin), Some(&84.), "{before:?}");
        let token = next(&mut rx, false);
        channel_tools::receive(
            &mut app,
            CHAT,
            token,
            Ok(Page::LiveCall(Some(Snapshot {
                summary,
                people: vec![],
            }))),
        );
        history(&mut app, 0.2);
        let during = history(&mut app, 0.6);
        for (s, y) in [
            (title, 84.),
            ("6 участников", 102.),
            ("Подключиться", 94.),
            (pin, 133.),
            ("Вопрос", 151.),
        ] {
            assert_eq!(during.get(s), Some(&y), "{s}: {during:?}");
        }
        changed(&mut app, &Change::Ended(Some(CHAT), 7));
        history(&mut app, 0.7);
        let after = history(&mut app, 1.1);
        assert_eq!(after.get(pin), Some(&84.), "{after:?}");
        assert!(!after.contains_key("Подключиться"));
        while let Ok(cmd) = rx.try_recv() {
            assert!(!matches!(
                cmd,
                Command::Call(_)
                    | Command::ChannelTools {
                        request: Request::LiveCall(_),
                        ..
                    }
            ));
        }
    }
}

fn avatar_centres(app: &mut App, ids: &[i64]) -> Vec<Pos2> {
    let ctx = app.context.clone();
    let chat = app.chats[0].clone();
    let mut textures = Vec::new();
    for &id in ids {
        let texture = ctx.load_texture(
            format!("participant-{id}"),
            egui::ColorImage::filled([2, 2], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        textures.push(texture.id());
        app.avatars.insert(id, texture);
    }
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            ..Default::default()
        },
        |ui| {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(pos2(333., 78.), vec2(626., 850.))),
            );
            show(&mut pane, app, &chat);
        },
    );
    output.textures_delta.clear();
    textures
        .iter()
        .filter_map(|id| {
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == *id => {
                    let bounds = s.shape.visual_bounding_rect().intersect(s.clip_rect);
                    assert_eq!(bounds.size(), vec2(32., 32.));
                    Some(bounds.center())
                }
                _ => None,
            })
        })
        .collect()
}

#[test]
fn room_faces_are_drawn_in_the_bar_with_the_actual_peer_textures() {
    let mut a = app();
    open(&mut a);
    assert_eq!(
        avatar_centres(&mut a, &[1, 2, 3]),
        [pos2(626., 103.), pos2(646., 103.), pos2(666., 103.)]
    );

    let mut a = app();
    open(&mut a);
    a.chats[0].broadcast = true;
    a.chats[0].kind = ChatKind::Channel;
    let room = a.channel_tools.live.room.as_mut().unwrap();
    room.summary.rtmp = true;
    room.summary.count = 1;
    room.people.clear();
    assert_eq!(avatar_centres(&mut a, &[CHAT, 1, 2, 3]), [pos2(646., 103.)]);
}

#[test]
fn hidden_rtmp_stream_starts_with_the_channel_cover_and_the_raw_count() {
    let mut a = app();
    open(&mut a);
    a.chats[0].broadcast = true;
    a.chats[0].kind = ChatKind::Channel;
    let room = a.channel_tools.live.room.as_mut().unwrap();
    room.summary.rtmp = true;
    room.summary.listeners_hidden = true;
    room.summary.count = 2;
    room.people.truncate(1);
    room.people[0].id = CHAT;
    let mut summary = room.summary.clone();
    let count = |a: &mut App, at: f64| {
        frame(a, vec![], 626., at)
            .1
            .into_iter()
            .find(|(s, _)| s.contains("участник"))
            .unwrap()
            .0
    };
    assert_eq!(avatar_centres(&mut a, &[CHAT, 1, 2, 3]), [pos2(646., 103.)]);
    assert_eq!(count(&mut a, 0.1), "2 участника");
    let delta = |id| Change::Members {
        call: 7,
        version: 15,
        changes: vec![(id, true, false)],
    };
    changed(&mut a, &delta(100));
    assert_eq!(count(&mut a, 0.2), "2 участника");
    changed(&mut a, &delta(CHAT));
    assert_eq!(count(&mut a, 0.3), "1 участник");
    assert_eq!(a.channel_tools.live.room.as_ref().unwrap().summary.count, 2);
    summary.count = 3;
    changed(&mut a, &Change::Updated(Some(CHAT), summary));
    assert_eq!(count(&mut a, 0.4), "3 участника");
    assert!(!a.channel_tools.live.stream_cover_removed);
}
