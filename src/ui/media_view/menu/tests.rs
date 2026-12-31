use super::*;
use egui::PointerButton::{Primary, Secondary};

fn ready(ctx: &egui::Context) -> (RAyugramApp, Viewer) {
    let mut app = RAyugramApp::isolated(ctx);
    let (worker, _rx) = crate::telegram::TelegramHandle::capture();
    app.worker = Some(worker);
    app.screen = crate::app::Screen::Main;
    app.account.id = 17;
    let peer = crate::app::test_dialog(42);
    app.chats.push(peer.clone());
    let mut m = chats::tests::text_message(4);
    m.media = Some(
        serde_json::from_value(serde_json::json!({
            "id":12,"kind":MediaKind::Video,"round":false,"width":240,"height":400,
            "thumbnail_only":false,"spoiler":false,"file_name":"clip.mp4","file_size":4000
        }))
        .unwrap(),
    );
    super::super::open(
        &mut app,
        peer,
        m,
        Group::PhotoVideo,
        None,
        BTreeMap::new(),
        None,
    );
    let viewer = app.media_viewer.take().unwrap();
    (app, viewer)
}

fn frame(
    ctx: &egui::Context,
    app: &RAyugramApp,
    view: &mut Viewer,
    events: Vec<egui::Event>,
) -> (Option<Rect>, Option<Action>) {
    let mut popup = None;
    let mut action = None;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        },
        |ui| {
            let rect = ui.max_rect();
            let picture = ui.interact(
                Rect::from_center_size(pos2(400., 260.), vec2(280., 500.)),
                egui::Id::unique("picture"),
                Sense::click_and_drag(),
            );
            popup = draw(
                ui,
                app,
                view,
                rect,
                &picture,
                view.can_copy(app),
                &mut action,
            )
            .0;
        },
    );
    out.textures_delta.clear();
    (popup, action)
}

fn click(
    ctx: &egui::Context,
    app: &RAyugramApp,
    v: &mut Viewer,
    pos: Pos2,
    button: egui::PointerButton,
) -> Option<Action> {
    let mut outcome = None;
    for pressed in [true, false] {
        let events = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        outcome = frame(ctx, app, v, events).1.or(outcome);
    }
    outcome
}

#[test]
fn video_menu_opens_at_pointer_and_bottom_button_and_invokes_selected_row() {
    for dropdown in [false, true] {
        let ctx = egui::Context::default();
        let (app, mut v) = ready(&ctx);
        frame(&ctx, &app, &mut v, vec![]);
        if dropdown {
            frame(
                &ctx,
                &app,
                &mut v,
                vec![egui::Event::PointerMoved(pos2(777., 573.))],
            );
        } else {
            assert!(click(&ctx, &app, &mut v, pos2(405., 286.), Secondary).is_none());
        }
        frame(&ctx, &app, &mut v, vec![]);
        let bounds = frame(&ctx, &app, &mut v, vec![])
            .0
            .expect("open on next paint");
        assert!(bounds.max.x <= 800.1 && bounds.max.y <= 600.1);
        let hit = if dropdown {
            assert!((bounds.bottom() - 590.).abs() < 1.5);
            bounds.center_bottom() - vec2(0., 25.)
        } else {
            assert!((bounds.left() - 410.).abs() < 1.5);
            bounds.center_top() + vec2(0., 25.)
        };
        let chosen = click(&ctx, &app, &mut v, hit, Primary);
        if dropdown {
            assert!(matches!(chosen, Some(Action::Overview(Category::Videos))));
        } else {
            assert!(matches!(chosen, Some(Action::ShowMessage)));
        }
        assert!(frame(&ctx, &app, &mut v, vec![]).0.is_none());
    }
}
#[test]
fn video_choices_recheck_rights_and_keep_the_share_picker_modal() {
    let ctx = egui::Context::default();
    let (mut app, mut v) = ready(&ctx);
    let actions = |app: &RAyugramApp, v: &Viewer| choices(app, v, v.can_copy(app));
    assert_eq!(
        actions(&app, &v),
        [
            Item::Jump,
            Item::Forward,
            Item::Delete,
            Item::Save,
            Item::All(Category::Videos)
        ]
    );
    v.message.no_forwards = true;
    app.pending_message_actions
        .insert((v.chat.id, v.message.id));
    assert_eq!(actions(&app, &v), [Item::Jump, Item::All(Category::Videos)]);
    assert_eq!(Item::Time(11).label(), "Отправить с 0:11");
    v.sharing = true;
    frame(&ctx, &app, &mut v, vec![]);
    assert!(click(&ctx, &app, &mut v, pos2(405., 286.), Secondary).is_none());
    assert!(frame(&ctx, &app, &mut v, vec![]).0.is_none());
}
