use super::*;
use crate::telegram::{
    TelegramHandle,
    profile_photos::peer::{Owner, Picture, Target},
};
use egui::PointerButton::{Primary, Secondary};
use grammers_session::types::{PeerAuth, PeerRef};
use grammers_tl_types::types as t;
use std::sync::Arc;

fn scene(bot: bool, editor: bool, photo: bool) -> (egui::Context, RAyugramApp) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.account.id = 1;
    let id = if bot {
        PeerId::user(77)
    } else {
        PeerId::channel(77)
    }
    .unwrap();
    let mut chat = crate::app::test_dialog(id.bot_api_dialog_id().unwrap());
    chat.kind = if bot {
        ChatKind::Private
    } else {
        ChatKind::Channel
    };
    chat.bot = bot;
    chat.broadcast = !bot;
    chat.title = "Photo Test".into();
    let target = Target {
        peer: PeerRef {
            id,
            auth: PeerAuth::from_hash(456),
        },
        owner: if bot { Owner::Bot } else { Owner::Channel },
        cover_report: bot && !editor,
        editable: !bot && editor,
        personal: None,
    };
    let current = photo.then(|| {
        Arc::new(t::Photo {
            has_stickers: false,
            id: 20,
            access_hash: 4,
            file_reference: vec![],
            date: 1,
            dc_id: 2,
            sizes: vec![],
            video_sizes: None,
        })
    });
    open_link(&mut app, chat);
    app.peer_info.result = Some(Ok(Info {
        picture: Some(Picture { target, current }),
        bio: "Line\n".repeat(48),
        ..Default::default()
    }));
    app.worker = Some(TelegramHandle::capture().0);
    for _ in 0..4 {
        profile_frame(&ctx, &mut app, vec![]);
    }
    (ctx, app)
}

#[test]
fn cover_clicks_do_not_expose_visitor_or_account_actions_to_editors() {
    let center = pos2(626., 116.);
    for (bot, editor, photo) in [
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (false, false, true),
        (false, true, false),
    ] {
        let (ctx, mut app) = scene(bot, editor, photo);
        press(&ctx, &mut app, Some(center), Secondary);
        profile_frame(&ctx, &mut app, vec![]);
        let rows = profile_frame(&ctx, &mut app, vec![]);
        let menu = |name: &str| {
            rows.iter()
                .find(|r| r.0 == name && (110.0..230.).contains(&r.1.y))
                .map(|r| r.1)
        };
        let view = menu("Открыть фото");
        assert_eq!(
            view.is_some(),
            photo && (bot != editor),
            "{bot} {editor} {photo} {rows:?}"
        );
        assert_eq!(menu("Добавить фотографию канала").is_some(), !bot && editor);
        assert_eq!(menu("Пожаловаться").is_some(), bot && !editor);
        assert!(app.profile_gallery.is_none());
        if let Some(at) = view {
            press(&ctx, &mut app, Some(at), Primary);
            assert!(app.profile_gallery.take().is_some());
        } else if !bot && editor {
            press(&ctx, &mut app, None, Primary);
        }
        assert!(app.peer_info.chat.is_some());
        profile_frame(&ctx, &mut app, vec![]);
        press(&ctx, &mut app, Some(center), Primary);
        assert_eq!(
            app.profile_gallery.is_some(),
            photo,
            "{bot} {editor} {photo}"
        );
    }
}

#[test]
fn first_wheel_steps_collapse_actions_then_restore_cover_without_losing_profile() {
    let (ctx, mut app) = scene(false, true, true);
    let title = |app: &mut RAyugramApp| {
        profile_frame(&ctx, app, vec![])
            .into_iter()
            .find(|r| r.0 == "Photo Test")
            .unwrap()
            .1
    };
    let expanded = title(&mut app);
    let step = |app: &mut RAyugramApp, delta| {
        profile_frame(
            &ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos2(532., 395.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    delta: vec2(0., delta),
                    modifiers: Default::default(),
                },
            ],
        );
        for _ in 0..24 {
            profile_frame(&ctx, app, vec![]);
        }
        title(app)
    };
    let first = step(&mut app, -1.);
    assert!(
        (expanded.y - first.y - 105.).abs() < 2.,
        "{expanded:?} -> {first:?}"
    );
    assert_eq!(step(&mut app, -1.), first);
    assert_eq!(step(&mut app, 1.), first);
    assert_eq!(step(&mut app, 1.), expanded);
}
