use super::*;
mod menu;
use crate::ui::chats::tests::text_message;

#[test]
fn recognized_messages_offer_the_source_bar_and_only_current_translations_are_shown() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let chat = 49;
    app.account.id = 17;
    app.selected_chat = Some(chat);
    set_chat(&mut app, chat);
    let history = app.histories.entry(chat).or_default();
    for id in 1..=10 {
        let mut m = text_message(id);
        m.outgoing = false;
        m.text = format!("Example {id}");
        m.formatted = TextWithEntities::plain(&m.text);
        app.translation
            .tracker
            .recognized(chat, &m, if id <= 6 { "en" } else { "ru" });
        history.ids.insert(id);
        history.messages.push_back(m);
    }
    let frame = |app: &mut RAyugramApp, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600., 400.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| bar(ui, app, chat, false));
        output.textures_delta.clear();
    };
    frame(&mut app, vec![]);
    assert!(
        ctx.read_response(egui::Id::unique(("translate-history", chat)))
            .is_none()
    );
    let token = app.translation.peer_request.unwrap().0;
    receive(
        &mut app,
        Reply {
            account: 17,
            chat,
            token,
            result: Ok(Value::Hidden(false)),
        },
    );
    frame(&mut app, vec![]);
    let rect = ctx
        .read_response(egui::Id::unique(("translate-history", chat)))
        .unwrap()
        .rect;
    assert_eq!(rect.height(), 36.);
    for pressed in [true, false] {
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(rect.center()),
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.translation.active(chat));
    request_text(&mut app, chat, &[1, 2]);
    let token = app.translation.pending.as_ref().unwrap().0;
    let texts = vec![
        TextWithEntities::plain("Первый"),
        TextWithEntities::plain("Второй"),
    ];
    receive(
        &mut app,
        Reply {
            account: 18,
            chat,
            token,
            result: Ok(Value::Text(texts.clone())),
        },
    );
    assert!(app.translation.pending.is_some());
    receive(
        &mut app,
        Reply {
            account: 17,
            chat,
            token,
            result: Ok(Value::Text(texts)),
        },
    );
    let message = app.message(chat, 1).unwrap();
    assert_eq!(
        app.translation.displayed(chat, message).unwrap().text,
        "Первый"
    );
    assert_eq!(message.text, "Example 1");
    let mut edited = message.clone();
    edited.formatted = TextWithEntities::plain("Updated");
    assert!(app.translation.displayed(chat, &edited).is_none());
    set_chat(&mut app, 50);
    assert!(!app.translation.active(chat));
    assert!(app.translation.cache.is_empty());
}

#[test]
fn translation_threshold_excludes_skipped_languages_and_small_samples() {
    let skip = vec!["ru".to_owned()];
    let offer = |en, ru| {
        offered_language(
            std::iter::repeat_n(Some("en".into()), en)
                .chain(std::iter::repeat_n(Some("ru".into()), ru)),
            &skip,
        )
    };
    assert_eq!(offer(5, 0), None);
    assert_eq!(offer(5, 5), None);
    assert_eq!(offer(6, 4).as_deref(), Some("en"));
    assert_eq!(offer(7, 6).as_deref(), Some("en"));
    assert_eq!(offer(7, 7), None);
}
