use super::*;
use crate::storage::downloads::{
    Origin,
    tests::{self as catalog, Temp},
};
use crate::ui::chats::{
    message_bubble,
    tests::{private_chat, text_message},
};
use egui::{Event, PointerButton, Pos2, pos2, vec2};

fn app(ctx: &egui::Context, dir: &Temp) -> RAyugramApp {
    let mut app = RAyugramApp::isolated(ctx);
    app.account.id = 1;
    app.downloads = Some(dir.manager(1));
    let mut chat = private_chat(-4123);
    chat.kind = crate::model::ChatKind::Channel;
    chat.broadcast = true;
    let mut message = text_message(7);
    message.sender = Some(chat.title.clone());
    message.text.clear();
    message.outgoing = false;
    message.formatted = crate::text::entities::TextWithEntities::plain("");
    message.views = Some(79);
    message.post_author = Some("Саша".into());
    message.media = Some(
        serde_json::from_value(serde_json::json!({
            "id":6897,"kind":MediaKind::Document,"width":0,"height":0,"round":false,
            "file_size":609280,"file_name":"огэ изложение(1).pdf",
            "thumbnail_only":false,"spoiler":false
        }))
        .unwrap(),
    );
    message.replies = Some(crate::model::MessageReplies {
        count: 0,
        comments: true,
        recent: vec![],
        unread: 0,
    });
    app.histories
        .entry(chat.id)
        .or_default()
        .messages
        .push_back(message);
    app.chats.push(chat);
    app
}

fn until(app: &mut RAyugramApp, active: bool) {
    let start = std::time::Instant::now();
    loop {
        refresh(app);
        let msg = app.message(-4123, 7).unwrap();
        if row(app, -4123, msg).is_some_and(|r| r.active() == active) {
            return;
        }
        assert!(start.elapsed().as_secs() < 4);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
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
                app.message(-4123, 7).unwrap(),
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
    ctx.read_response(egui::Id::unique(("message-menu", -4123_i64, 7_i32)))
        .unwrap()
        .rect
}
#[test]
fn pdf_status_on_one_line_with_signature_and_active_button_cancels_only_its_file() {
    let ctx = egui::Context::default();
    let dir = Temp::new();
    let mut app = app(&ctx, &dir);
    frame(&ctx, &app, vec![]);
    let (_, fields) = frame(&ctx, &app, vec![]);
    let rect = body(&ctx);
    let pos = |text: &str| {
        fields
            .iter()
            .find(|(s, _)| s == text)
            .unwrap_or_else(|| panic!("{text}: {fields:?}"))
            .1
    };
    let title = pos("огэ изложение(1).pdf");
    let size = pos("595.0 KB");
    let time = pos(&crate::model::format_message_time(
        app.message(-4123, 7).unwrap().timestamp,
    ));
    assert!(
        time.y - size.y < 12. && time.x > size.x + 55.,
        "{rect:?} {fields:?}"
    );
    assert!((rect.height() - 125.).abs() < 3., "{rect:?} {fields:?}");
    #[cfg(windows)]
    assert!((rect.width() - 273.).abs() <= 1., "{rect:?} {fields:?}");
    let thumb = pos2(rect.left() + 34., title.y + 14.);
    for point in [thumb, title + vec2(10., 5.)] {
        let actions = click(&ctx, &app, point, PointerButton::Primary);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, MainAction::DownloadMedia(-4123, 7, 6897)))
        );
    }
    let ticket = app.downloads.as_ref().unwrap().start(Origin {
        chat: -4123,
        message: 7,
        media: 6897,
        can_forward: true,
        caption: false,
    });
    ticket.begin(dir.0.join("test.pdf"), Some(609280));
    ticket.update(300 * 1024);
    until(&mut app, true);
    app.pending_message_actions.insert((-4123, 7));
    let (_, texts) = frame(&ctx, &app, vec![]);
    assert!(
        texts
            .iter()
            .any(|(s, _)| s.contains("300") && s.contains("595")),
        "{texts:?}"
    );
    let actions = click(&ctx, &app, thumb, PointerButton::Primary);
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, MainAction::LocalFile(-4123, 7, 6897, Operation::Cancel)))
    );
    local(&mut app, -4123, 7, 6897, Operation::Cancel);
    assert!(
        ticket
            .publish(&dir.0.join("test.part"), false, || panic!(
                "cancelled transfer published"
            ))
            .unwrap()
            .is_none()
    );
}

#[test]
fn saved_document_menu_is_scoped_to_the_correct_message_file_and_account() {
    let ctx = egui::Context::default();
    let dir = Temp::new();
    let mut app = app(&ctx, &dir);
    let file = dir.0.join("example.pdf");
    let id = catalog::save(app.downloads.as_ref().unwrap(), 7, &file, false);
    until(&mut app, false);
    frame(&ctx, &app, vec![]);
    let point = body(&ctx).min + vec2(34., 54.);
    let actions = click(&ctx, &app, point, PointerButton::Primary);
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, MainAction::LocalFile(-4123, 7, 6897, Operation::Open)))
    );
    click(&ctx, &app, point, PointerButton::Secondary);
    frame(&ctx, &app, vec![]);
    let labels = frame(&ctx, &app, vec![])
        .1
        .into_iter()
        .map(|t| t.0)
        .collect::<Vec<_>>();
    assert!(
        labels.iter().any(|t| t.contains("папку с файлом")),
        "{labels:?}"
    );
    let mut msg = app.message(-4123, 7).unwrap().clone();
    msg.media.as_mut().unwrap().id = 999;
    assert!(row(&app, -4123, &msg).is_none());
    app.account.id = 9;
    assert!(row(&app, -4123, app.message(-4123, 7).unwrap()).is_none());
    std::fs::write(file, b"replaced file").unwrap();
    assert!(app.downloads.as_ref().unwrap().verified_path(id).is_err());
}

#[test]
fn song_body_opens_player_but_corner_downloads_only_when_allowed() {
    use grammers_tl_types::types as t;
    let ctx = egui::Context::default();
    let dir = Temp::new();
    let mut app = app(&ctx, &dir);
    let msg = app
        .histories
        .get_mut(&-4123)
        .unwrap()
        .messages
        .front_mut()
        .unwrap();
    let d = t::Document {
        id: 69,
        access_hash: 13,
        file_reference: vec![3],
        date: 1,
        mime_type: "audio/mpeg".into(),
        size: 1024,
        thumbs: None,
        video_thumbs: None,
        dc_id: 4,
        attributes: vec![
            t::DocumentAttributeAudio {
                voice: false,
                duration: 64,
                title: Some("Title".into()),
                performer: Some("Artist".into()),
                waveform: None,
            }
            .into(),
            t::DocumentAttributeFilename {
                file_name:
                    "123456789012345678901234567890123456789012345678901234567890123456789.mp3"
                        .into(),
            }
            .into(),
        ],
    };
    let doc = crate::telegram::peer_info::music::attachment(&d.into()).unwrap();
    msg.media = crate::telegram::media_preview(&doc);
    msg.replies = None;
    msg.views = None;
    msg.post_author = None;
    msg.sender = None;
    let (_, labels) = frame(&ctx, &app, vec![]);
    let title = labels
        .iter()
        .find(|(s, _)| s == "Artist – Title")
        .unwrap_or_else(|| panic!("{labels:?}"))
        .1;
    assert!(labels.iter().any(|(s, _)| s.starts_with("01:04, ")));
    assert!(body(&ctx).width() <= 270., "{:?}", body(&ctx));
    let center = title + vec2(-33., 18.);
    let corner = center + vec2(16., 16.);
    for (pos, download) in [
        (title + vec2(3., 8.), false),
        (center, false),
        (corner, true),
    ] {
        let ops = click(&ctx, &app, pos, PointerButton::Primary);
        assert_eq!(
            ops.iter()
                .any(|op| matches!(op, MainAction::OpenMedia(-4123, 7))),
            !download
        );
        assert_eq!(
            ops.iter()
                .any(|op| matches!(op, MainAction::DownloadMedia(-4123, 7, 69))),
            download
        );
    }
    app.histories
        .get_mut(&-4123)
        .unwrap()
        .messages
        .front_mut()
        .unwrap()
        .no_forwards = true;
    let ops = click(&ctx, &app, corner, PointerButton::Primary);
    assert!(
        !ops.iter()
            .any(|op| matches!(op, MainAction::DownloadMedia(..)))
    );
    assert!(
        ops.iter()
            .any(|op| matches!(op, MainAction::OpenMedia(-4123, 7)))
    );
}
