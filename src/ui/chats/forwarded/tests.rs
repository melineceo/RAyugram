use super::*;
use crate::{
    app::{history_test_message, test_dialog},
    telegram::{Command, TelegramHandle},
};
use egui::{Event, Modifiers, PointerButton, RawInput, pos2, vec2};

const CHANNEL: i64 = -1000000000042;
const ORIGIN: i64 = -1000000000049;

fn setup() -> (RAyugramApp, Chat, Message) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.ayu.streamer_mode = false;
    app.auth_generation = 19;
    app.account.id = 7;
    let mut chat = test_dialog(CHANNEL);
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    let mut item = history_test_message(62);
    item.forwarded_from = Some(
        serde_json::from_value(serde_json::json!({
            "peer_id": ORIGIN, "name": "Редактор", "message_id": 77,
            "saved_from_sender_id": 71, "saved_from_peer_id": 72,
        }))
        .unwrap(),
    );
    (app, chat, item)
}

#[test]
fn requests_only_the_unresolved_forward_origin_in_the_correct_session() {
    let (mut app, chat, item) = setup();
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let mut duplicate = item.clone();
    duplicate.id = 100;
    let mut deleted = item.clone();
    deleted.local_deleted = true;
    deleted.forwarded_from.as_mut().unwrap().peer_id = Some(71);
    app.request_saved_authors(chat.id, &[item.clone(), duplicate, deleted]);
    let Command::LoadForwardAuthors {
        account_id,
        generation,
        chat_id,
        sources,
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    assert_eq!((account_id, generation, chat_id), (7, 19, CHANNEL));
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[&ORIGIN], 62);
    assert_eq!(
        app.saved_author_sources(7, std::slice::from_ref(&item))
            .len(),
        3
    );
    app.ayu.streamer_mode = true;
    app.request_saved_authors(chat.id, std::slice::from_ref(&item));
    app.ayu.streamer_mode = false;
    app.archived_chats.push(test_dialog(ORIGIN));
    app.request_saved_authors(chat.id, &[item]);
    assert!(rx.try_recv().is_err());
}

fn click(pos: Pos2, button: PointerButton) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

fn frame(
    app: &RAyugramApp,
    chat: &Chat,
    item: &Message,
    width: f32,
    events: Vec<Event>,
) -> (Header, Vec<MainAction>) {
    let mut result = None;
    let ctx = app.context.clone();
    let mut out = ctx.run_ui(
        RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(650., 200.))),
            ..Default::default()
        },
        |ui| {
            let mut actions = Vec::new();
            let mut inner = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("forward_header")
                    .max_rect(Rect::from_min_size(pos2(20., 16.), vec2(width, 100.)))
                    .layout(Layout::top_down(Align::Min)),
            );
            inner.spacing_mut().item_spacing.y = 0.;
            let header = Header::layout(&inner, app, chat, item, width, false).unwrap();
            header.show(&mut inner, app, chat, item, &mut actions);
            assert_eq!(inner.next_widget_position().y, 16. + header.height());
            result = Some((header, actions));
        },
    );
    out.textures_delta.clear();
    result.unwrap()
}

#[test]
fn signed_name_and_avatar_share_one_link_without_the_prefix() {
    let (mut app, chat, item) = setup();
    app.saved_authors.insert(ORIGIN, crate::model::MessageAuthor { name: "Канал {user}".into(), ..Default::default() });
    let (header, _) = frame(&app, &chat, &item, 408., vec![]);
    assert_eq!(header.title, "Канал {user} (Редактор)");
    assert_eq!(header.height(), 18.);
    assert_eq!(header.avatar, Some(ORIGIN));
    let row = &header.galley.rows[0];
    let word = row.glyphs[header.start + 1].pos.x;
    for x in [20. + word - 12., 20. + word + 10.] {
        let point = pos2(x, 25.);
        assert!(
            frame(
                &app,
                &chat,
                &item,
                408.,
                click(point, PointerButton::Secondary)
            )
            .1
            .is_empty()
        );
        let actions = frame(
            &app,
            &chat,
            &item,
            408.,
            click(point, PointerButton::Primary),
        )
        .1;
        assert!(matches!(
            actions.as_slice(),
            [MainAction::OpenSavedOriginal(ORIGIN, 77)]
        ));
    }
    assert!(
        frame(
            &app,
            &chat,
            &item,
            408.,
            click(pos2(35., 25.), PointerButton::Primary)
        )
        .1
        .is_empty()
    );
}

#[test]
fn wraps_at_two_lines_masks_private_data_and_keeps_hidden_authors_private() {
    let (mut app, chat, mut item) = setup();
    app.saved_authors
        .insert(ORIGIN, crate::model::MessageAuthor { name: "Название ".repeat(44), ..Default::default() });
    let (header, _) = frame(&app, &chat, &item, 174., vec![]);
    assert_eq!((header.height(), header.width()), (36., 174.));
    assert!(header.galley.elided);
    assert!(matches!(
        frame(
            &app,
            &chat,
            &item,
            174.,
            click(pos2(35., 43.), PointerButton::Primary)
        )
        .1
        .as_slice(),
        [MainAction::OpenSavedOriginal(ORIGIN, 77)]
    ));
    app.ayu.streamer_mode = true;
    let (masked, _) = frame(&app, &chat, &item, 174., vec![]);
    assert_eq!(masked.avatar, None);
    assert_eq!(masked.title, "…");
    assert!(!masked.galley.job.text.contains("Редактор"));
    app.ayu.streamer_mode = false;
    item.forwarded_from.as_mut().unwrap().peer_id = None;
    let (hidden, _) = frame(&app, &chat, &item, 408., vec![]);
    assert_eq!(hidden.avatar, None);
    let point = pos2(24. + hidden.galley.rows[0].glyphs[hidden.start].pos.x, 25.);
    assert!(matches!(
        frame(
            &app,
            &chat,
            &item,
            408.,
            click(point, PointerButton::Primary)
        )
        .1
        .as_slice(),
        [MainAction::HiddenAuthor]
    ));
}
