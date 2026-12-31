use super::*;
use crate::{
    app::{history_test_message, test_dialog},
    telegram::spoken::{Reply, Transcript, Trials},
};
use egui::{Event, PointerButton};
fn fixture(ctx: &egui::Context) -> RAyugramApp {
    let mut app = RAyugramApp::isolated(ctx);
    app.account.id = 1;
    app.account.premium = true;
    app.chats.push(test_dialog(4123));
    let mut m = history_test_message(7);
    m.text.clear();
    m.formatted = crate::text::entities::TextWithEntities::plain("");
    m.outgoing = false;
    m.media = Some(
        serde_json::from_value(serde_json::json!({
            "id":3123,"kind":MediaKind::Video,"width":384,"height":384,"round":true,
            "media_unread":true,"file_size":114681,"duration":4.1,"mime_type":"video/mp4",
            "thumbnail_only":false,"spoiler":false
        }))
        .unwrap(),
    );
    for id in [4123, -1000000000042i64] {
        app.histories
            .entry(id)
            .or_default()
            .messages
            .push_back(m.clone());
    }
    app
}
fn frame(
    ctx: &egui::Context,
    app: &RAyugramApp,
    events: Vec<Event>,
) -> (Vec<MainAction>, Vec<(String, Pos2)>) {
    let mut actions = vec![];
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(626., 800.))),
            events,
            ..Default::default()
        },
        |ui| {
            message_bubble(
                ui,
                app,
                &app.chats[0],
                app.message(4123, 7).unwrap(),
                false,
                false,
                None,
                false,
                &mut actions,
            )
        },
    );
    out.textures_delta.clear();
    let text = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos)),
            _ => None,
        })
        .collect();
    (actions, text)
}
fn click(
    ctx: &egui::Context,
    app: &RAyugramApp,
    pos: Pos2,
    button: PointerButton,
) -> Vec<MainAction> {
    frame(ctx, app, vec![]);
    let mut all = vec![];
    for pressed in [true, false] {
        all.extend(
            frame(
                ctx,
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .0,
        );
    }
    all
}
fn body(ctx: &egui::Context) -> Rect {
    ctx.read_response(egui::Id::unique(("message-menu", 4123_i64, 7_i32)))
        .unwrap()
        .rect
}
#[test]
fn duration_respects_playback_seek_and_shared_date_visibility() {
    assert_eq!(remaining(2.3, false), 3);
    assert_eq!(remaining(2.7, true), 4);
    assert_eq!(remaining(0., false), 1);
    let ctx = egui::Context::default();
    let mut app = fixture(&ctx);
    app.extras.rendering_shot = true;
    for show in [false, true, false] {
        app.ayu.message_shot_settings.show_date = show;
        let (actions, fields) = frame(&ctx, &app, vec![]);
        assert_eq!(fields.iter().any(|(s, _)| s == "00:04"), show);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, MainAction::RoundNote(..)))
        );
    }
}

#[test]
fn circle_time_transcribe_left_right_and_corners() {
    let ctx = egui::Context::default();
    let app = fixture(&ctx);
    frame(&ctx, &app, vec![]);
    let (actions, fields) = frame(&ctx, &app, vec![]);
    assert!(
        !actions
            .iter()
            .any(|m| matches!(m, MainAction::RoundNote(..) | MainAction::Transcribe(..)))
    );
    let r = body(&ctx);
    assert_eq!(r.size(), Vec2::splat(360.));
    assert!(
        fields
            .iter()
            .any(|(text, p)| text == "00:04" && (p.x - r.left() - 12.).abs() < 1.),
        "{r:?} {fields:?}"
    );
    let tr = ctx
        .read_response(egui::Id::unique(("voice-as-text", (4123i64, 7i32))))
        .unwrap()
        .rect;
    assert!(
        (tr.center().y - r.bottom() + 25.).abs() < 1. && tr.left() > r.right(),
        "{r:?} {tr:?}"
    );
    let toggle =
        |m: &MainAction| matches!(m, MainAction::RoundNote((4123, 7), round::Action::Toggle));
    let button = |m: &MainAction| matches!(m, MainAction::Transcribe((4123, 7), _));
    assert!(
        click(&ctx, &app, tr.center(), PointerButton::Primary)
            .iter()
            .any(button)
    );
    assert!(
        !click(&ctx, &app, r.min + Vec2::splat(8.), PointerButton::Primary)
            .iter()
            .any(toggle)
    );
    assert!(
        click(&ctx, &app, r.center(), PointerButton::Primary)
            .iter()
            .any(toggle)
    );
    let actions = click(&ctx, &app, r.center(), PointerButton::Secondary);
    assert!(!actions.iter().any(toggle) && !actions.iter().any(button));
    let mut texts = Vec::new();
    for _ in 0..4 {
        texts = frame(&ctx, &app, vec![]).1;
    }
    assert!(
        texts.iter().any(|(text, _)| text == "Ответить"),
        "{texts:?}"
    );
}
#[test]
fn seek_from_twelve_clockwise_only_outer_forty_pixels() {
    let r = Rect::from_min_size(pos2(9., 11.), Vec2::splat(360.));
    for (i, p) in [
        r.center_top(),
        r.right_center(),
        r.center_bottom(),
        r.left_center(),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(grab(r, p));
        assert!((ratio(r, p) - i as f32 / 4.).abs() < 0.001);
    }
    assert!(!grab(r, r.center()));
    assert!(!grab(r, r.min));
    assert!(grab(r, r.center() + vec2(140., 0.)));
    assert!(!grab(r, r.center() + vec2(139., 0.)));
}
#[test]
fn marks_only_the_incoming_unread_document_and_scopes_updates() {
    let ctx = egui::Context::default();
    let mut app = fixture(&ctx);
    let key = (4123, 7);
    let unread = |app: &RAyugramApp, id| {
        app.notes
            .unread((id, 7), app.message(id, 7).unwrap().media.as_ref().unwrap())
    };
    frame(&ctx, &app, vec![]);
    assert!(unread(&app, 4123));
    let channel = -1000000000042;
    app.histories.get_mut(&key.0).unwrap().messages[0].outgoing = true;
    notes::listened(&mut app, key);
    assert!(unread(&app, 4123));
    app.histories.get_mut(&key.0).unwrap().messages[0].outgoing = false;
    notes::listened(&mut app, key);
    assert!(!unread(&app, 4123));
    assert!(unread(&app, channel));
    app.notes = Default::default();
    notes::receive(
        &mut app,
        Reply::Listened {
            chat: None,
            ids: vec![7],
        },
    );
    assert!(!unread(&app, 4123));
    assert!(unread(&app, channel));
    notes::receive(
        &mut app,
        Reply::Listened {
            chat: Some(channel),
            ids: vec![7],
        },
    );
    assert!(!unread(&app, channel));
}
#[test]
fn transcript_is_collapsible_and_rejects_stale_pushes() {
    let ctx = egui::Context::default();
    let mut app = fixture(&ctx);
    let key = (4123, 7);
    app.account.premium = false;
    let m = app
        .message(4123, 7)
        .unwrap()
        .media
        .as_ref()
        .unwrap()
        .clone();
    assert!(!app.notes.can_show(false, 0, &m));
    notes::receive(
        &mut app,
        Reply::Trials(Trials {
            count: 0,
            until: i32::MAX,
            max: 300,
            level: 6,
        }),
    );
    assert!(app.notes.locked(false, 5));
    assert!(!app.notes.locked(false, 6));
    assert!(!app.notes.locked(true, 0));
    notes::toggle(&mut app, key, 6);
    assert!(app.notes.loading(key));
    let update = |token, pending, update, text: &str| Reply::Transcript {
        chat: 4123,
        message: 7,
        result: Ok(Transcript {
            token,
            pending,
            text: text.to_owned(),
            remains: None,
            until: None,
        }),
        update,
    };
    notes::receive(&mut app, update(5, false, true, "Правильный текст"));
    notes::receive(&mut app, update(5, true, false, "Старый"));
    notes::receive(&mut app, update(6, false, true, "Чужое"));
    assert_eq!(app.notes.text(key, &m), Some("Правильный текст"));
    let (_, fields) = frame(&ctx, &app, vec![]);
    assert!(
        fields.iter().any(|(text, _)| text.contains("Правильный")),
        "{fields:?}"
    );
    let tr = ctx
        .read_response(egui::Id::unique(("voice-as-text", key)))
        .unwrap()
        .rect;
    assert_eq!(tr.size(), vec2(28., 22.));
    assert!(
        click(&ctx, &app, tr.center(), PointerButton::Primary)
            .iter()
            .any(|m| matches!(m, MainAction::Transcribe(..)))
    );
    notes::toggle(&mut app, key, 6);
    assert_eq!(app.notes.text(key, &m), None);
    notes::toggle(&mut app, key, 6);
    assert_eq!(app.notes.text(key, &m), Some("Правильный текст"));
    let msg = &mut app.histories.get_mut(&4123).unwrap().messages[0];
    msg.media.as_mut().unwrap().ttl_seconds = Some(5);
    assert!(!notes::available(msg));
}

#[test]
fn circle_edges_are_antialiased_at_both_player_sizes_and_preserve_crop() {
    let ctx = egui::Context::default();
    let tex = ctx.load_texture(
        "wide-preview",
        egui::ColorImage::filled([16, 8], Color32::WHITE),
        egui::TextureOptions::LINEAR,
    );
    for side in [360., 128.] {
        let r = Rect::from_min_size(pos2(18., 18.), Vec2::splat(side));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.))),
                ..Default::default()
            },
            |ui| video_circle(ui.painter(), &tex, r),
        );
        out.textures_delta.clear();
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        let vertices = meshes
            .iter()
            .find_map(|s| match &s.primitive {
                egui::epaint::Primitive::Mesh(m) if m.texture_id == tex.id() => Some(&m.vertices),
                _ => None,
            })
            .unwrap();
        let outer = vertices.iter().filter(|v| v.color.a() == 0).count();
        assert!(outer >= 32 && vertices.iter().any(|v| v.color.a() == 255));
        for v in vertices {
            assert!((v.pos.distance(r.center()) - side / 2.).abs() < 1.1);
            assert!((0.24..=0.76).contains(&v.uv.x));
        }
    }
}
