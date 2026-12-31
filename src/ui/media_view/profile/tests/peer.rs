use super::*;
use crate::telegram::TelegramHandle;
use grammers_session::types::{PeerAuth, PeerId, PeerRef};

fn target(owner: Owner, editable: bool) -> Target {
    let id = match owner {
        Owner::Bot => PeerId::user(47).unwrap(),
        Owner::Channel => PeerId::channel(48).unwrap(),
        Owner::Group => PeerId::chat(49).unwrap(),
    };
    Target {
        peer: PeerRef {
            id,
            auth: PeerAuth::from_hash(12),
        },
        owner,
        editable,
        cover_report: owner == Owner::Bot,
        personal: None,
    }
}
fn picture(target: Target) -> Picture {
    Picture {
        target,
        current: Some(entry(20)),
    }
}

#[test]
fn viewer_menu_and_delete_key_follow_the_actual_photo_owner() {
    use PointerButton::*;
    for (owner, editor, header) in [
        (Owner::Channel, true, "Фото канала"),
        (Owner::Bot, false, "Фото профиля"),
        (Owner::Group, false, "Фото группы"),
    ] {
        let (ctx, app, mut g) = app();
        let t = target(owner, editor);
        g.visiting = Gallery::for_peer(&app, picture(t), "Bot name".into()).visiting;
        g.total = 1;
        frame(&ctx, &app, &mut g, vec![]);
        let rows = frame(&ctx, &app, &mut g, vec![]).1;
        assert!(rows.iter().any(|r| r.0 == header), "{rows:?}");
        assert!(!rows.iter().any(|r| r.0 == "Profile"));
        assert_eq!(rows.iter().any(|r| r.0 == "Bot name"), owner == Owner::Bot);
        let del = Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat: false,
        };
        assert_eq!(
            frame(&ctx, &app, &mut g, vec![del]).0,
            editor.then_some(Intent::Remove)
        );
        assert_eq!(click(&ctx, &app, &mut g, pos2(380., 286.), Secondary), None);
        let (_, rows) = frame(&ctx, &app, &mut g, vec![]);
        let find = |title: &str| rows.iter().find(|(t, _)| t == title).map(|r| r.1);
        let copy = find("Копировать").unwrap();
        let save = find("Сохранить как...").unwrap();
        assert_eq!(find("Удалить").is_some(), editor);
        assert_eq!(find("Пожаловаться").is_some(), !editor);
        assert!(find("Сделать основной").is_none());
        if editor {
            assert!(copy.y < find("Удалить").unwrap().y && find("Удалить").unwrap().y < save.y);
            assert_eq!(
                click(&ctx, &app, &mut g, find("Удалить").unwrap(), Primary),
                Some(Intent::Remove)
            );
        } else {
            assert!(copy.y < save.y && save.y < find("Пожаловаться").unwrap().y);
            assert_eq!(
                click(&ctx, &app, &mut g, find("Пожаловаться").unwrap(), Primary),
                Some(Intent::Report)
            );
        }
        g.navigate(1);
        assert!(!g.can_remove());
        assert_eq!(g.can_promote(), editor);
    }
}

#[test]
fn history_report_and_remove_cannot_mutate_the_signed_in_users_pictures() {
    let (ctx, mut app, _) = app();
    app.account.id = 10;
    app.auth_generation = 77;
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let bot = target(Owner::Bot, false);
    app.peer_info.chat = bot.id();
    visit(&mut app, picture(bot), "Bot".into(), PeerAction::Open);
    let mut g = app.profile_gallery.take().unwrap();
    g.request(&app, Ticket::List(1234));
    let Command::ProfilePhotos {
        account: 10,
        generation: 77,
        request: Request::PeerList {
            after: 1234,
            target: t,
        },
        ..
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    assert_eq!(t.id(), bot.id());
    g.write(&app, Action::SetCurrent);
    g.write(&app, Action::Remove);
    assert!(rx.try_recv().is_err());
    let channel = target(Owner::Channel, true);
    visit(&mut app, picture(channel), "Wrong".into(), PeerAction::Open);
    assert!(app.profile_gallery.is_none());
    app.peer_info.chat = channel.id();
    visit(
        &mut app,
        picture(channel),
        "Channel".into(),
        PeerAction::Open,
    );
    let mut g = app.profile_gallery.take().unwrap();
    g.write(&app, Action::Remove);
    g.write(&app, Action::Remove);
    let Command::ProfilePhotos {
        account: 10,
        generation: 77,
        request: Request::PeerChange(change),
        reply,
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    assert_eq!(change.target.id(), channel.id());
    assert_eq!(change.expected, Some(20));
    assert!(matches!(change.edit, Edit::Remove(20)));
    assert!(rx.try_recv().is_err());
    assert!(reply.send(Ok(Data::PeerChanged)).is_ok());
    assert!(g.peer_saved(&ctx, &mut app));
    assert!(matches!(rx.try_recv(),Ok(Command::RefreshDialog(id)) if Some(id)==channel.id()));
    assert!(matches!(rx.try_recv(),Ok(Command::PeerInfo{chat,..}) if Some(chat)==channel.id()));
    assert!(rx.try_recv().is_err());
    app.auth_generation += 1;
    assert!(!g.valid(&app));
}

fn form_frame(ctx: &egui::Context, app: &mut RAyugramApp, events: Vec<Event>) -> Rows {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            if app
                .profile_gallery
                .as_ref()
                .is_some_and(|g| g.phase == Phase::Report)
            {
                let body = Rect::from_min_size(egui::pos2(0., 24.), vec2(960., 1024.));
                let client = ui.new_child(egui::UiBuilder::new().max_rect(body));
                show(&client, app, 0);
            }
        },
    );
    output.textures_delta.clear();
    output
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.job.text.clone(),
                t.pos + t.galley.rect.center().to_vec2(),
            )),
            _ => None,
        })
        .collect()
}
fn form_click(ctx: &egui::Context, app: &mut RAyugramApp, label: &str, button: PointerButton) {
    form_frame(ctx, app, vec![]);
    let rows = form_frame(ctx, app, vec![]);
    let pos = rows
        .iter()
        .rev()
        .find(|r| r.0 == label)
        .unwrap_or_else(|| panic!("{label} {rows:?}"))
        .1;
    for pressed in [true, false] {
        form_frame(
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
}

#[test]
fn profile_report_back_and_submit_only_reach_the_isolated_photo_transport() {
    let (ctx, mut app, _) = app();
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let bot = target(Owner::Bot, false);
    app.peer_info.chat = bot.id();
    visit(&mut app, picture(bot), "Bot".into(), PeerAction::Report);
    form_frame(&ctx, &mut app, vec![]);
    let rows = form_frame(&ctx, &mut app, vec![]);
    assert!(
        rows.iter().any(|r| r.0 == "Пожаловаться на фото"),
        "{rows:?}"
    );
    let names = [
        "Спам",
        "Насилие",
        "Детская порнография",
        "Порнография",
        "Авторские права",
        "Другое",
    ];
    let points = names.map(|s| rows.iter().find(|r| r.0 == s).unwrap().1.y);
    assert!(points.windows(2).all(|ys| (ys[1] - ys[0] - 34.).abs() < 1.));
    assert!((points[0] - 452.).abs() < 2., "{points:?}");
    for label in names {
        form_click(&ctx, &mut app, label, PointerButton::Primary);
        form_click(&ctx, &mut app, "Отмена", PointerButton::Primary);
        assert!(rx.try_recv().is_err());
    }
    form_click(&ctx, &mut app, "Другое", PointerButton::Primary);
    for _ in 0..3 {
        form_frame(&ctx, &mut app, vec![]);
    }
    let newline = |modifiers| Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        modifiers,
        pressed: true,
        repeat: false,
    };
    form_frame(&ctx, &mut app, vec![Event::Text("тест".into())]);
    for (modifiers, word) in [
        (egui::Modifiers::CTRL, "два"),
        (egui::Modifiers::SHIFT, "три"),
    ] {
        form_frame(
            &ctx,
            &mut app,
            vec![newline(modifiers), Event::Text(word.into())],
        );
        assert!(rx.try_recv().is_err());
    }
    form_click(&ctx, &mut app, "Пожаловаться", PointerButton::Primary);
    let Command::ProfilePhotos {
        request: Request::PeerChange(change),
        ..
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    let Edit::Report {
        reason,
        comment,
        photo,
    } = change.edit
    else {
        panic!()
    };
    assert_eq!(change.target.id(), bot.id());
    assert_eq!(photo.id, 20);
    assert!(matches!(
        reason,
        grammers_tl_types::enums::ReportReason::InputReportReasonOther
    ));
    assert_eq!(comment, "тест\nдва\nтри");
    assert!(rx.try_recv().is_err());
}
