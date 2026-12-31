//! Pointer regressions in the actual history view, without a network worker.
use super::*;
use crate::text::entities::EntityKind;
use egui::text_edit::TextEditState;
use egui::{Context, Event, Key, Modifiers, PointerButton};

const CHAT: i64 = 42;
const WIDTH: f32 = 900.;
fn run(ctx: &Context, app: &mut RAyugramApp, events: Vec<Event>) {
    frame(ctx, app, WIDTH, events);
}
fn idle(ctx: &Context, app: &mut RAyugramApp) {
    for _ in 0..3 {
        run(ctx, app, vec![]);
    }
}
fn pointer(ctx: &Context, app: &mut RAyugramApp, pos: Pos2, button: PointerButton, combined: bool) {
    let mut events = vec![Event::PointerMoved(pos)];
    for pressed in [true, false] {
        events.push(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
        if !combined || !pressed {
            run(ctx, app, std::mem::take(&mut events));
        }
    }
    idle(ctx, app);
}
// The Windows spellchecker resolves a word asynchronously. A fixed number
// of egui frames is not a completion signal, especially during a cold start.
fn wait_for_editor_menu(ctx: &Context, app: &mut RAyugramApp) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !app.field_editor.menu_open() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        run(ctx, app, vec![]);
    }
    idle(ctx, app);
    assert!(app.field_editor.menu_open(), "expected the composer context menu");
}

fn press(ctx: &Context, app: &mut RAyugramApp, key: Key, modifiers: Modifiers) {
    // egui marks a second press as auto-repeat until it sees the release.
    for pressed in [true, false] {
        run(
            ctx,
            app,
            vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                modifiers,
                repeat: false,
            }],
        );
    }
    idle(ctx, app);
}
fn open() -> (Context, RAyugramApp, Pos2) {
    let ctx = Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.chats.push(private_chat(CHAT));
    app.selected_chat = Some(CHAT);
    let history = app.histories.entry(CHAT).or_default();
    history.initialized = true;
    history.messages.push_back(text_message(1));
    idle(&ctx, &mut app);
    let pos = ctx
        .read_response(compose_field_id(CHAT))
        .unwrap()
        .rect
        .left_center()
        + Vec2::new(13., 0.);
    pointer(&ctx, &mut app, pos, PointerButton::Primary, false);
    run(&ctx, &mut app, vec![Event::Text("Привет".into())]);
    idle(&ctx, &mut app);
    assert_eq!(app.drafts[&CHAT], "Привет");
    press(&ctx, &mut app, Key::A, Modifiers::COMMAND);
    (ctx, app, pos)
}
#[track_caller]
fn check_selection(ctx: &Context) {
    let s = TextEditState::load(ctx, compose_field_id(CHAT)).unwrap();
    let range = s.cursor.char_range().unwrap().as_sorted_char_range();
    assert_eq!(range.start.0..range.end.0, 0..6);
}
#[test]
fn history_escape_preserves_drafts_and_respects_layers() {
    let (ctx, mut app, pos) = open();
    pointer(&ctx, &mut app, pos, PointerButton::Secondary, false);
    wait_for_editor_menu(&ctx, &mut app);
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.field_editor.active());
    assert_eq!(app.selected_chat, Some(CHAT));
    press(&ctx, &mut app, Key::Escape, Modifiers::CTRL);
    assert_eq!(app.selected_chat, Some(CHAT));
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(app.selected_chat, None);
    assert_eq!(app.drafts[&CHAT], "Привет");
}

#[test]
fn history_escape_cancels_an_empty_reply_before_navigating_back() {
    let ctx = Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.chats.push(private_chat(CHAT));
    app.selected_chat = Some(CHAT);
    app.histories.entry(CHAT).or_default().push(text_message(1));
    app.compose_message = Some((CHAT, text_message(1), ComposeMode::Reply));
    idle(&ctx, &mut app);
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(app.compose_message.is_none());
    assert_eq!(app.selected_chat, Some(CHAT));
    app.compose_message = Some((CHAT, text_message(1), ComposeMode::Edit));
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(matches!(app.compose_message, Some((_, _, ComposeMode::Edit))));
    assert_eq!(app.selected_chat, Some(CHAT));
    app.cancel_compose();
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(app.selected_chat, None);
}

#[test]
fn context_shows_the_highlight_and_escape_restores_the_same_range() {
    let (ctx, mut app, pos) = open();
    pointer(&ctx, &mut app, pos, PointerButton::Secondary, false);
    wait_for_editor_menu(&ctx, &mut app);
    assert!(app.field_editor.menu_open());
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(WIDTH, 480.))),
            ..Default::default()
        },
        |ui| show_main_with_attach_callbacks(&mut app, ui, AttachCallbacks::default()),
    );
    assert!(out.shapes.iter().any(|shape| {
        let egui::Shape::Text(t) = &shape.shape else { return false };
        t.galley.text() == "Привет"
            && t.galley.rows.iter().any(|row| {
                row.visuals.mesh.vertices.iter().any(|v| v.color == palette_color("msgInBgSelected"))
            })
    }));
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.field_editor.active());
    check_selection(&ctx);
    assert!(ctx.memory(|m| m.has_focus(compose_field_id(CHAT))));
    pointer(&ctx, &mut app, pos, PointerButton::Secondary, true);
    wait_for_editor_menu(&ctx, &mut app);
    check_selection(&ctx);
    assert!(app.field_editor.menu_open());
}

#[test]
fn context_preserves_selection_and_both_buttons_format_and_undo() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let (ctx, mut app, pos) = open();
        check_selection(&ctx);
        pointer(
            &ctx,
            &mut app,
            pos,
            PointerButton::Secondary,
            button == PointerButton::Secondary,
        );
        wait_for_editor_menu(&ctx, &mut app);
        assert!(app.field_editor.active());
        check_selection(&ctx);
        let origin = pos + Vec2::new(5., -313.);
        pointer(&ctx, &mut app, origin + Vec2::new(91., 244.), button, false);
        assert!(app.field_editor.active());
        let first = Pos2::new(origin.x + 174. + 35., 480. - 368. + 24.);
        pointer(&ctx, &mut app, first, button, false);
        assert!(!app.field_editor.active());
        check_selection(&ctx);
        assert_eq!(
            app.composer_emoji[&(CHAT, None)].spans()[0].kind,
            EntityKind::Bold
        );
        press(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
        assert!(app.composer_emoji[&(CHAT, None)].spans().is_empty());
        assert_eq!(app.drafts[&CHAT], "Привет");
        press(&ctx, &mut app, Key::Y, Modifiers::COMMAND);
        assert_eq!(
            app.composer_emoji[&(CHAT, None)].spans()[0].kind,
            EntityKind::Bold
        );
        assert!(app.sending.is_empty());
    }
}
#[test]
fn context_delete_and_select_all_do_not_submit_or_change_chat() {
    let (ctx, mut app, pos) = open();
    pointer(&ctx, &mut app, pos, PointerButton::Secondary, false);
    wait_for_editor_menu(&ctx, &mut app);
    pointer(
        &ctx,
        &mut app,
        pos + Vec2::new(46., -313. + 200.),
        PointerButton::Primary,
        false,
    );
    assert_eq!(app.drafts[&CHAT], "");
    press(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
    assert_eq!(app.drafts[&CHAT], "Привет");
    pointer(&ctx, &mut app, pos, PointerButton::Primary, false);
    pointer(&ctx, &mut app, pos, PointerButton::Secondary, false);
    wait_for_editor_menu(&ctx, &mut app);
    pointer(
        &ctx,
        &mut app,
        pos + Vec2::new(41., -24.),
        PointerButton::Secondary,
        false,
    );
    check_selection(&ctx);
    assert!(app.sending.is_empty());
    assert_eq!(app.selected_chat, Some(CHAT));
}

fn texts(ctx: &Context, app: &mut RAyugramApp) -> Vec<(String, Rect)> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(WIDTH, 480.))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        show_main_with_attach_callbacks(app, ui, AttachCallbacks::default())
    });
    out.textures_delta.clear();
    out.shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().into(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}
fn at(ctx: &Context, app: &mut RAyugramApp, txt: &str) -> Rect {
    let v = texts(ctx, app);
    v.iter()
        .rev()
        .find(|p| p.0 == txt)
        .unwrap_or_else(|| panic!("missing {txt} in {v:?}"))
        .1
}
const SAMPLE: &str = "До 🔥 этого слова и после";
// These fixtures are nested. Move a pointer between them instead of stacking
// several copies of the full desktop state in unoptimised Windows tests.
fn saved() -> (Context, Box<RAyugramApp>) {
    use crate::reactions::model::ReactionId;
    let ctx = Context::default();
    let mut app = Box::new(RAyugramApp::isolated(&ctx));
    app.account.id = CHAT;
    app.account.premium = true;
    app.account.name = "Мой профиль".into();
    app.chats.push(private_chat(CHAT));
    app.chats[0].kind = ChatKind::Saved;
    app.selected_chat = Some(CHAT);
    let mut message = text_message(13);
    message.text = SAMPLE.into();
    message.sender_id = Some(CHAT);
    message.sender = Some("Мой профиль".into());
    message.formatted = crate::text::entities::TextWithEntities::plain(SAMPLE);
    let history = app.histories.entry(CHAT).or_default();
    history.initialized = true;
    history.messages.push_back(message);
    app.saved_tags.mine = [
        "🔥", "⭐", "✍️", "💡", "📅", "⚡", "📰", "❓", "🛍", "✈️", "📺",
    ]
    .into_iter()
    .map(|r| crate::telegram::reactions::tags::Tag {
        reaction: ReactionId::Emoji(r.into()),
        title: None,
        count: 1,
    })
    .collect();
    idle(&ctx, &mut app);
    (ctx, app)
}

fn select(ctx: &Context, app: &mut RAyugramApp) -> Pos2 {
    let r = at(ctx, app, SAMPLE);
    let pos = r.left_center() + egui::vec2(43., 0.);
    let end = r.right_center() - egui::vec2(40., 0.);
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(ctx, app, vec![Event::PointerMoved(pos), event(pos, true)]);
    run(ctx, app, vec![Event::PointerMoved(end)]);
    run(ctx, app, vec![event(end, false)]);
    idle(ctx, app);
    let choice =
        crate::ui::fragment::current(ctx, (CHAT, CHAT, 13)).expect("selected with pointer");
    assert!(choice.body.text.contains("слова"));
    assert!(choice.offset >= 3);
    pointer(ctx, app, r.center(), PointerButton::Secondary, false);
    r.center()
}
#[test]
fn drag_and_open_selected_message_menu_then_quote_and_cancel_it() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let (ctx, mut app) = saved();
        select(&ctx, &mut app);
        let rows = texts(&ctx, &mut app);
        let labels = [
            "Ответить с цитатой",
            "Копировать выделенное",
            "Изменить",
            "Закрепить",
            "Переслать",
            "Удалить",
            "Выделить",
        ];
        let items: Vec<_> = rows
            .iter()
            .filter(|(t, _)| labels.contains(&t.as_str()))
            .collect();
        assert_eq!(
            items.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
            labels,
            "{rows:?}"
        );
        assert!(
            items
                .windows(2)
                .all(|a| (a[1].1.top() - a[0].1.top() - 34.).abs() < 0.6)
        );
        assert!(
            rows.iter()
                .any(|r| r.0 == "Добавьте эмодзи-тег для быстрого поиска.")
        );
        assert!(!rows.iter().any(|r| r.0 == "Копировать текст"));
        pointer(&ctx, &mut app, items[0].1.center(), button, false);
        let d = app.reply_data.as_ref().expect("reply details");
        assert_eq!((d.source, d.message), (CHAT, 13));
        assert!(d.quote.as_ref().unwrap().body.text.contains("слова"));
        assert!(crate::ui::fragment::current(&ctx, (CHAT, CHAT, 13)).is_none());
        let preview = at(&ctx, &mut app, "Ответ на цитату Мой профиль").center();
        pointer(&ctx, &mut app, preview, PointerButton::Primary, false);
        let remove = at(&ctx, &mut app, "Убрать ответ");
        let _ = at(&ctx, &mut app, "Цитировать фрагмент");
        pointer(
            &ctx,
            &mut app,
            remove.center(),
            PointerButton::Primary,
            false,
        );
        assert!(
            app.compose_message.is_none()
                && app.reply_data.is_none()
                && app.quote_options.is_none()
        );
        assert!(app.sending.is_empty());
    }
}

#[test]
fn spoiler_and_link_shortcuts_do_not_submit_the_draft() {
    let (ctx, mut app, _) = open();
    press(
        &ctx,
        &mut app,
        Key::P,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    assert_eq!(
        app.composer_emoji[&(CHAT, None)].spans()[0].kind,
        EntityKind::Spoiler
    );
    press(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
    check_selection(&ctx);
    press(&ctx, &mut app, Key::K, Modifiers::COMMAND);
    let _ = at(&ctx, &mut app, "Добавить ссылку");
    run(
        &ctx,
        &mut app,
        vec![Event::Text("https://example.invalid/".into())],
    );
    idle(&ctx, &mut app);
    press(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert!(!app.field_editor.active());
    assert!(
        matches!(&app.composer_emoji[&(CHAT,None)].spans()[0].kind,EntityKind::TextUrl{url} if url=="https://example.invalid/")
    );
    let state = TextEditState::load(&ctx, compose_field_id(CHAT)).unwrap();
    assert!(state.cursor.char_range().unwrap().is_empty());
    assert!(
        ctx.memory(|m| m.has_focus(compose_field_id(CHAT))),
        "focus after link {:?}",
        ctx.memory(|m| m.focused())
    );
    press(&ctx, &mut app, Key::A, Modifiers::COMMAND);
    check_selection(&ctx);
    press(
        &ctx,
        &mut app,
        Key::D,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    assert!(app.field_editor.active());
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.field_editor.active());
    assert_eq!(app.drafts[&CHAT], "Привет");
    assert!(app.sending.is_empty());
}

#[test]
fn sending_a_quote_uses_same_id_and_details_in_the_actual_worker_command() {
    let (ctx, mut app) = saved();
    select(&ctx, &mut app);
    let item = at(&ctx, &mut app, "Ответить с цитатой");
    pointer(&ctx, &mut app, item.center(), PointerButton::Primary, false);
    let (worker, mut rx) = crate::telegram::TelegramHandle::capture();
    app.worker = Some(worker);
    app.send_message(CHAT, "Ответ".into());
    let crate::telegram::Command::SendMessage {
        chat_id,
        text,
        reply_to,
        details: Some(d),
        ..
    } = rx.try_recv().unwrap()
    else {
        panic!("missing quote")
    };
    assert_eq!(chat_id, CHAT);
    assert_eq!(text, "Ответ");
    assert_eq!(reply_to, Some(13));
    assert!(d.quote.unwrap().body.text.contains("слова"));
    app.cancel_compose();
    assert!(app.reply_data.is_none());
}

fn tagged() -> (Context, Box<RAyugramApp>) {
    use crate::reactions::model::{ReactionCount, ReactionsUpdate};
    let (ctx, mut app) = saved();
    let label = &mut app.saved_tags.mine[0];
    label.title = Some("Чтение".into());
    let tag = label.reaction.clone();
    app.histories.get_mut(&CHAT).unwrap().messages[0]
        .reactions
        .apply_update(ReactionsUpdate {
            counts: vec![ReactionCount {
                id: tag,
                count: 1,
                my: true,
                chosen_order: Some(0),
            }],
            reactions_as_tags: true,
            ..Default::default()
        });
    idle(&ctx, &mut app);
    (ctx, app)
}
#[test]
fn saved_label_opens_search_instead_of_removing_and_right_click_is_not_message_menu() {
    let (ctx, mut app) = tagged();
    let label = at(&ctx, &mut app, "Чтение").center();
    pointer(&ctx, &mut app, label, PointerButton::Secondary, false);
    let rows = texts(&ctx, &mut app);
    let items = ["Искать по тегу", "Изменить название", "Убрать тег"];
    assert_eq!(
        rows.iter()
            .filter_map(|(s, _)| items.contains(&s.as_str()).then_some(s.as_str()))
            .collect::<Vec<_>>(),
        items
    );
    assert!(!rows.iter().any(|r| r.0 == "Ответить" || r.0 == "Удалить"));
    let rename = at(&ctx, &mut app, items[1]).center();
    pointer(&ctx, &mut app, rename, PointerButton::Secondary, false);
    at(&ctx, &mut app, "Вы можете дать название эмодзи-тегу.");
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(app.saved_tags.mine[0].title.as_deref() == Some("Чтение"));
    assert_eq!(app.message(CHAT, 13).unwrap().reactions.counts().len(), 1);
    pointer(&ctx, &mut app, label, PointerButton::Primary, false);
    let tag = app.saved_tags.mine[0].reaction.clone();
    assert!(app.chat_search_active);
    let request = app.global_search.request.as_ref().unwrap();
    assert_eq!(request.chat, Some(CHAT));
    assert!(request.query.is_empty());
    assert_eq!(request.saved_tag.as_deref(), Some([tag].as_slice()));
    let filter = at(&ctx, &mut app, "Чтение 1").center();
    pointer(&ctx, &mut app, filter, PointerButton::Secondary, false);
    let rows = texts(&ctx, &mut app);
    assert!(rows.iter().any(|r| r.0 == "Изменить название"));
    assert!(
        !rows
            .iter()
            .any(|r| r.0 == "Убрать тег" || r.0 == "Искать по тегу")
    );
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(app.chat_search_active);
    pointer(&ctx, &mut app, filter, PointerButton::Primary, false);
    assert!(app.global_search.request.is_none());
    assert_eq!(app.message(CHAT, 13).unwrap().reactions.counts().len(), 1);
}
#[test]
fn expand_saved_tags_from_fragment_has_same_width_and_escape_restores_selection() {
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        let (ctx, mut app) = saved();
        select(&ctx, &mut app);
        let title = at(&ctx, &mut app, "Добавьте эмодзи-тег для быстрого поиска.");
        pointer(
            &ctx,
            &mut app,
            title.center() + Vec2::new(128., 29.),
            button,
            false,
        );
        let id = egui::Id::unique(("reaction-picker", CHAT, 13_i32));
        let area = ctx.memory(|m| m.area_rect(id)).expect("expanded tags");
        assert_eq!(area.size(), Vec2::new(302., 332.));
        pointer(&ctx, &mut app, area.min + Vec2::new(18., 18.), PointerButton::Primary, false);
        assert!(app.emoji_panel.reaction_picker_open());
        assert!(
            !texts(&ctx, &mut app)
                .iter()
                .any(|r| r.0 == "Ответить с цитатой")
        );
        press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(crate::ui::fragment::current(&ctx, (CHAT, CHAT, 13)).is_some());
        assert_eq!(app.selected_chat, Some(CHAT));
        assert!(app.sending.is_empty());
    }
}

#[test]
fn drag_batched_in_one_frame_keeps_the_press_position() {
    let (ctx, mut app) = saved();
    let r = at(&ctx, &mut app, SAMPLE);
    let begin = r.left_center() + egui::vec2(32., 0.);
    let end = r.right_center() - egui::vec2(21., 0.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(
        &ctx,
        &mut app,
        vec![
            Event::PointerMoved(begin),
            button(begin, true),
            Event::PointerMoved(end),
            button(end, false),
        ],
    );
    idle(&ctx, &mut app);
    pointer(&ctx, &mut app, r.center(), PointerButton::Secondary, false);
    let sel = crate::ui::fragment::current(&ctx, (CHAT, CHAT, 13)).unwrap();
    assert!(sel.body.text.contains("слова"));
    assert!(
        texts(&ctx, &mut app)
            .iter()
            .any(|(s, _)| s == "Ответить с цитатой")
    );
}

#[test]
fn folded_quote_toggles_only_on_plain_left_click_and_can_be_selected_after_expansion() {
    use crate::text::{
        entities::{Entity, TextWithEntities},
        offsets::Utf16Range,
    };
    let (ctx, mut app) = saved();
    let body = "Первая строка 🔥\nВторая строка заголовка\nТретья строка абзаца\nЧетвертая строка абзаца\nПятая строка цитаты\nПоследняя строка цитаты";
    let message = app
        .histories
        .get_mut(&CHAT)
        .unwrap()
        .messages
        .front_mut()
        .unwrap();
    message.text = body.into();
    message.formatted = TextWithEntities {
        text: body.into(),
        entities: vec![Entity::new(
            EntityKind::Blockquote { collapsed: true },
            Utf16Range::new(0, body.encode_utf16().count()),
        )],
    };
    message.outgoing = false;
    message.forwarded_from =
        Some(serde_json::from_value(serde_json::json!({"original_date":1700100000})).unwrap());
    idle(&ctx, &mut app);
    let closed = at(&ctx, &mut app, body);
    assert!((50.0..=70.0).contains(&closed.height()), "{closed:?}");
    pointer(
        &ctx,
        &mut app,
        closed.center(),
        PointerButton::Secondary,
        false,
    );
    assert!(
        texts(&ctx, &mut app)
            .iter()
            .any(|(t, _)| *t == crate::model::format_saved_from(1700100000, chrono::Local::now()))
    );
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    let same = at(&ctx, &mut app, body);
    assert_eq!(same.height(), closed.height());
    pointer(
        &ctx,
        &mut app,
        closed.center(),
        PointerButton::Primary,
        false,
    );
    let expanded = at(&ctx, &mut app, body);
    assert!(expanded.height() > closed.height() + 40., "{expanded:?}");
    let start = expanded.left_bottom() + egui::vec2(10., -32.);
    let end = expanded.left_bottom() + egui::vec2(117., -14.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    run(&ctx, &mut app, vec![Event::PointerMoved(end)]);
    run(&ctx, &mut app, vec![button(end, false)]);
    idle(&ctx, &mut app);
    pointer(
        &ctx,
        &mut app,
        start + egui::vec2(30., 0.),
        PointerButton::Secondary,
        false,
    );
    let fragment = crate::ui::fragment::current(&ctx, (CHAT, CHAT, 13)).unwrap();
    assert!(
        fragment.body.text.contains("строка цитаты"),
        "{:?}",
        fragment.body.text
    );
    assert!(fragment.offset > body.find('🔥').unwrap());
    assert!(
        texts(&ctx, &mut app)
            .iter()
            .any(|(t, _)| t == "Ответить с цитатой")
    );
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    pointer(
        &ctx,
        &mut app,
        expanded.right_bottom() - egui::vec2(13., 12.),
        PointerButton::Primary,
        false,
    );
    assert_eq!(at(&ctx, &mut app, body).height(), closed.height());
}

#[test]
fn reading_position_survives_maximize_restore_and_late_web_page() {
    use crate::model::{WebPageContent, WebPagePreview};
    let (ctx, mut app) = saved();
    // Match the real 469px chat pane without needing a live folder rail.
    app.settings.dialogs_width_ratio = 333. / 802.;
    let history = app.histories.get_mut(&CHAT).unwrap();
    history.messages = (1..=80)
        .map(|id| {
            let mut m = text_message(id);
            m.sender_id = Some(CHAT);
            m.text = if id < 18 {
                "W".repeat(230 + id as usize * 7)
            } else {
                format!("Строка {id}")
            };
            m.formatted = crate::text::entities::TextWithEntities::plain(&m.text);
            m
        })
        .collect();
    let measure = |app: &mut RAyugramApp, size: Vec2| {
        let mut top = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show_main_with_attach_callbacks(app, ui, AttachCallbacks::default())
            });
            out.textures_delta.clear();
            top = out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("Строка 34") => Some(t.pos.y),
                _ => None,
            });
        }
        top.expect("the same message must still be visible after reflow")
    };
    let narrow = egui::vec2(802., 656.);
    let wide = egui::vec2(1920., 1048.);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("history-target-message", CHAT)), 34_i32));
    let y = measure(&mut app, narrow);
    let offset = || ctx.data(|d| d.get_temp::<f32>(egui::Id::unique(("history-scroll-offset", CHAT))).unwrap());
    let before = offset();
    assert!((measure(&mut app, wide) - y).abs() <= 1.);
    assert!((before - offset()).abs() > 20., "fixture must actually reflow");
    assert!((measure(&mut app, narrow) - y).abs() <= 1.);
    let page = WebPageContent {
        video_poster: false,
        site: "Example".into(),
        url: "https://example.org/".into(),
        title: "Новое превью".into(),
        description: "Описание страницы ".repeat(8),
        image: None,
        default_small: false,
        has_large_media: false,
    };
    app.histories.get_mut(&CHAT).unwrap().messages[18].web_page = Some(Box::new(WebPagePreview {
        id: 53, above: false, force_small: None, safe: true, pending_until: None, data: Some(page),
    }));
    assert!((measure(&mut app, narrow) - y).abs() <= 1.);
    assert!(offset() > before + 20.);
}

fn followed_reply() -> (Context, Box<RAyugramApp>, Pos2) {
    let (ctx, mut app) = saved();
    let history = app.histories.get_mut(&CHAT).unwrap();
    history.messages = (1..=30).map(|id| {
        let mut m = text_message(id);
        m.sender_id = Some(CHAT);
        m.text = format!("Запись {id}");
        m.formatted = crate::text::entities::TextWithEntities::plain(&m.text);
        if id == 29 {
            m.reply_to = Some(crate::model::ReplyTo {
                message_id: 20,
                peer_id: None,
                top_message_id: None,
                manual_quote: true,
                quote_text: Some("Розыгрыш призов".into()),
                quote_entities: vec![],
            });
        }
        m
    }).collect();
    history.ids = (1..=30).collect();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("history-to-bottom", CHAT)), true));
    idle(&ctx, &mut app);
    let quote = at(&ctx, &mut app, "Розыгрыш призов").center();
    let height = |name| ctx.data(|d| d.get_temp::<f32>(egui::Id::unique((name, CHAT))).unwrap());
    let before = height("history-scroll-offset");
    pointer(&ctx, &mut app, quote, PointerButton::Primary, false);
    assert_eq!(app.reply_return(CHAT), Some(29));
    let during = height("history-scroll-offset");
    settle_arrow(&ctx, &mut app);
    let after = height("history-scroll-offset");
    let distance = height("history-content-height") - after - (480. - 54. - 46.);
    assert!((1.0..480.).contains(&distance), "fixture must be near the end: {distance}");
    assert!(before > during && during > after, "expected a slide: {before} -> {during} -> {after}");
    let button = ctx.read_response(egui::Id::unique(("history-to-down", CHAT))).unwrap();
    assert_eq!(button.rect.size(), Vec2::new(52., 62.));
    (ctx, app, button.rect.center())
}

// Advance egui time through the 150 ms arrow and the 240 ms history scroll.
fn settle_arrow(ctx: &Context, app: &mut RAyugramApp) {
    for _ in 0..18 {
        run(ctx, app, vec![]);
    }
}

#[test]
fn reply_return_near_the_bottom_is_primary_only_and_highlights_the_origin() {
    let (ctx, mut app, button) = followed_reply();
    let highlight = egui::Id::unique(("history-target-message", CHAT)).with("highlight");
    let shown = || ctx.data(|d| d.get_temp::<(i32, f64)>(highlight).map(|t| t.0));
    pointer(&ctx, &mut app, button, PointerButton::Secondary, false);
    assert_eq!(app.reply_return(CHAT), Some(29));
    assert!(!egui::Popup::is_any_open(&ctx), "the down button must not open the message menu below");
    assert_eq!(shown(), Some(20));
    pointer(&ctx, &mut app, button, PointerButton::Primary, false);
    assert_eq!(app.reply_return(CHAT), None);
    assert_eq!(shown(), Some(29));
    settle_arrow(&ctx, &mut app);
    assert!(ctx.read_response(egui::Id::unique(("history-to-down", CHAT))).is_none());
}

#[test]
fn reply_return_is_consumed_when_scrolling_to_the_end_manually() {
    let (ctx, mut app, _) = followed_reply();
    let pos = Pos2::new(686., 250.);
    for _ in 0..4 {
        run(&ctx, &mut app, vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., -190.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ]);
        idle(&ctx, &mut app);
    }
    assert_eq!(app.reply_return(CHAT), None);
    settle_arrow(&ctx, &mut app);
    assert!(ctx.read_response(egui::Id::unique(("history-to-down", CHAT))).is_none());
}

#[test]
fn reply_return_accepts_the_upper_ten_pixels_and_only_shows_unread_in_normal_chats() {
    let (ctx, mut app, center) = followed_reply();
    app.chats[0].unread = 178356;
    assert!(texts(&ctx, &mut app).iter().any(|(text, _)| text == "..8356"));
    app.chats[0].unread = 0;
    assert!(texts(&ctx, &mut app).iter().all(|(text, _)| text != "..8356"));
    pointer(&ctx, &mut app, center - Vec2::new(0., 27.), PointerButton::Primary, false);
    assert_eq!(app.reply_return(CHAT), None);
    let highlight = egui::Id::unique(("history-target-message", CHAT)).with("highlight");
    assert_eq!(ctx.data(|d| d.get_temp::<(i32, f64)>(highlight).map(|t| t.0)), Some(29));
}

#[test]
fn reply_return_ctrl_click_bypasses_the_origin() {
    let (ctx, mut app, pos) = followed_reply();
    let modifiers = Modifiers::CTRL;
    for pressed in [true, false] {
        run(&ctx, &mut app, vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(pos),
            Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers },
        ]);
    }
    assert_eq!(app.reply_return(CHAT), None);
    let highlight = egui::Id::unique(("history-target-message", CHAT)).with("highlight");
    assert_ne!(ctx.data(|d| d.get_temp::<(i32, f64)>(highlight).map(|t| t.0)), Some(29));
}

#[test]
fn refresh_and_reflow_of_the_last_saved_message_stay_pinned() {
    let (ctx, mut app) = saved();
    let at_bottom = egui::Id::unique(("history-at-bottom", CHAT));
    let follow = egui::Id::unique(("history-to-bottom", CHAT));
    let height = egui::Id::unique(("history-content-height", CHAT));
    let offset = egui::Id::unique(("history-scroll-offset", CHAT));
    for (rows, explicit) in [(42, true), (47, true), (50, false), (2, false)] {
        let last = app
            .histories
            .get_mut(&CHAT)
            .unwrap()
            .messages
            .back_mut()
            .unwrap();
        last.text = "Строка внизу\n".repeat(rows);
        last.formatted = crate::text::entities::TextWithEntities::plain(&last.text);
        if explicit {
            ctx.data_mut(|d| d.insert_temp(follow, true));
        }
        idle(&ctx, &mut app);
        let get = |key| ctx.data(|d| d.get_temp::<f32>(key).unwrap());
        assert_eq!(
            ctx.data(|d| d.get_temp::<bool>(at_bottom)),
            Some(true),
            "{rows} lines, {} @ {}",
            get(height),
            get(offset)
        );
        assert!(
            ctx.read_response(egui::Id::unique(("history-to-down", CHAT)))
                .is_none()
        );
    }
}

#[test]
fn pre_header_copies_only_code_and_obeys_chat_permissions_and_secondary_clicks() {
    use crate::text::{
        entities::{Entity, TextWithEntities},
        offsets::Utf16Range,
    };
    let code = "println!(\"Хорошо\");\n// пример 🐾";
    let before = "Начало 🔥\n";
    let body = format!("{before}{code}\nПосле");
    let (ctx, mut app) = saved();
    let message = &mut app.histories.get_mut(&CHAT).unwrap().messages[0];
    message.text = body.clone();
    message.formatted = TextWithEntities {
        text: body.clone(),
        entities: vec![Entity::new(
            EntityKind::Pre {
                language: String::new(),
            },
            Utf16Range::new(before.encode_utf16().count(), code.encode_utf16().count()),
        )],
    };
    idle(&ctx, &mut app);
    let click = |app: &mut RAyugramApp, button| {
        let pos = at(&ctx, app, "копировать").center();
        let mut copied = vec![];
        for pressed in [true, false] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(WIDTH, 480.))),
                events: vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                show_main_with_attach_callbacks(app, ui, AttachCallbacks::default())
            });
            output.textures_delta.clear();
            for command in output.platform_output.commands {
                if let egui::OutputCommand::CopyText(t) = command {
                    copied.push(t);
                }
            }
        }
        idle(&ctx, app);
        copied
    };
    assert!(click(&mut app, PointerButton::Secondary).is_empty());
    assert!(
        texts(&ctx, &mut app)
            .iter()
            .any(|(s, _)| s == "Копировать текст")
    );
    press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(
        click(&mut app, PointerButton::Primary),
        [format!("{code}\n")]
    );
    app.histories.get_mut(&CHAT).unwrap().messages[0].no_forwards = true;
    assert!(click(&mut app, PointerButton::Primary).is_empty());
    assert_eq!(app.histories[&CHAT].messages[0].text, body);
}

#[test]
fn draft_page_schedule_shortcut_cancels_and_never_retargets_an_existing_calendar() {
    let (ctx,mut app)=saved();
    assert!(!planned::shortcut(&mut app,CHAT));
    app.set_composer_draft(CHAT,"Проверка".to_string());
    assert!(planned::shortcut(&mut app,CHAT));
    idle(&ctx,&mut app);
    assert!(app.pending_schedule.is_some());
    let button=at(&ctx,&mut app,"Отмена");
    pointer(&ctx,&mut app,button.center(),PointerButton::Primary,false);
    assert!(app.pending_schedule.is_none());
    assert_eq!(app.composer_draft(CHAT),"Проверка");
    assert!(planned::shortcut(&mut app,CHAT));
    idle(&ctx,&mut app);
    press(&ctx,&mut app,Key::Escape,Modifiers::NONE);
    assert!(app.pending_schedule.is_none());
    assert_eq!(app.selected_chat,Some(CHAT));
    assert!(planned::shortcut(&mut app,CHAT));
    app.set_composer_draft(CHAT,"Другой черновик".to_string());
    idle(&ctx,&mut app);
    assert!(app.pending_schedule.is_none());
    assert!(app.sending.is_empty());
    assert_eq!(app.composer_draft(CHAT),"Другой черновик");
}

#[cfg(windows)]
#[test]
fn spelling_suggestions_from_the_system_are_clickable_and_reversible() {
    let (ctx,mut app)=saved();
    app.set_composer_draft(CHAT,"helllo".into());
    idle(&ctx,&mut app);
    let spot=at(&ctx,&mut app,"helllo").center();
    pointer(&ctx,&mut app,spot,PointerButton::Secondary,false);
    wait_for_editor_menu(&ctx, &mut app);
    let menu=texts(&ctx,&mut app);
    assert!(menu.iter().any(|v|v.0=="Отменить"));
    // Windows installations without an English dictionary have only edit actions.
    if !menu.iter().any(|v|v.0=="Добавить в словарь"){return;}
    // The test viewport is only 480px tall. Move to the last entry so the
    // scroller exposes the suggestion rows before trying the pointer.
    press(&ctx,&mut app,Key::ArrowUp,Modifiers::NONE);
    for _ in 0..10 {idle(&ctx,&mut app);}
    let options=texts(&ctx,&mut app);
    let suggestion=options.iter().find(|(s,_)|s.to_lowercase()=="hello").unwrap();
    assert!(suggestion.1.bottom()<=480.,"{options:?}");
    pointer(&ctx,&mut app,suggestion.1.center(),PointerButton::Primary,false);
    assert_eq!(app.composer_draft(CHAT).to_lowercase(),"hello","menu still open = {}, {options:?}",app.field_editor.menu_open());
    press(&ctx,&mut app,Key::Z,Modifiers::CTRL);
    assert_eq!(app.composer_draft(CHAT),"helllo");
    pointer(&ctx,&mut app,spot,PointerButton::Primary,false);
    press(&ctx,&mut app,Key::Space,Modifiers::CTRL);
    wait_for_editor_menu(&ctx, &mut app);
    let choices=texts(&ctx,&mut app);
    assert!(choices.iter().any(|v|v.0=="Добавить в словарь"));
    assert!(!choices.iter().any(|v|v.0=="Отменить"));
    press(&ctx,&mut app,Key::Escape,Modifiers::NONE);
    app.settings.system_spellcheck=false;
    pointer(&ctx,&mut app,spot,PointerButton::Secondary,false);
    let disabled=texts(&ctx,&mut app);
    assert!(!disabled.iter().any(|v|v.0=="Добавить в словарь"));
    assert!(disabled.iter().any(|v|v.0=="Выбрать всё"));
    assert!(app.sending.is_empty());
}

fn dispatch_style(ctx:&Context,app:&mut RAyugramApp) -> u64 {
    let token=app.next_request_id()+1;
    let _=ctx.run_ui(egui::RawInput::default(),|ui|{
        assert!(crate::ui::chats::field::style::shortcut(ui,app));
    });
    token
}

#[test]
fn shortcut_style_selection_with_astral_text_has_one_undo_point(){
    use egui::text::{CCursorRange,CCursor};
    use crate::text::entities::TextWithEntities;
    let (ctx,mut app,_)=open();
    app.settings.ai_apply_tone_slug="test".into();
    app.set_composer_draft(CHAT,"🐈 Привет! 🐾".to_owned());
    idle(&ctx,&mut app);
    let id=compose_field_id(CHAT);
    let mut state=TextEditState::load(&ctx,id).unwrap();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(2),CCursor::new(8))));
    state.store(&ctx,id);
    let token=dispatch_style(&ctx,&mut app);
    let answer=Ok(TextWithEntities::plain("Добрый день"));
    crate::ui::chats::field::style::receive(&mut app,token,answer);
    idle(&ctx,&mut app);
    assert_eq!(app.drafts[&CHAT],"🐈 Добрый день! 🐾");
    press(&ctx,&mut app,Key::Z,Modifiers::COMMAND);
    assert_eq!(app.drafts[&CHAT],"🐈 Привет! 🐾");
}

#[test]
fn shortcut_style_does_not_overwrite_edits_or_unbind_on_network_error(){
    use crate::text::entities::TextWithEntities;
    use crate::ui::chats::field::style::receive;
    let (ctx,mut app,_)=open();
    dispatch_style(&ctx,&mut app);
    assert!(app.status_notice.is_some());
    app.settings.ai_apply_tone_slug="test".into();
    let token=dispatch_style(&ctx,&mut app);
    app.set_composer_draft(CHAT,"другой текст".into());
    receive(&mut app,token,Ok(TextWithEntities::plain("запоздалый ответ")));
    idle(&ctx,&mut app);
    assert_eq!(app.drafts[&CHAT],"другой текст");
    let token=dispatch_style(&ctx,&mut app);
    receive(&mut app,token,Err("NETWORK_ERROR".into()));
    idle(&ctx,&mut app);
    assert_eq!(app.settings.ai_apply_tone_slug,"test");
    let token=dispatch_style(&ctx,&mut app);
    receive(&mut app,token,Err("TONE_NOT_FOUND".into()));
    idle(&ctx,&mut app);
    assert_eq!(app.settings.ai_apply_tone_slug,"");
    assert_eq!(app.drafts[&CHAT],"другой текст");
}

#[test]
fn scheduled_view_enter_escape_back_and_popup_keep_the_ordinary_draft() {
    use crate::telegram::{Command,TelegramHandle,scheduled::{Change,Completion,Rows}};
    let (ctx,mut app)=saved();
    let (worker,mut commands)=TelegramHandle::capture();
    app.set_composer_draft(CHAT,"Черновик в чате".into());
    app.worker=Some(worker);
    assert!(scheduled::shortcut(&mut app));
    let Command::Scheduled(read)=commands.try_recv().unwrap()else{panic!()};
    assert!(matches!(read.change,Change::Read));
    scheduled::receive(&mut app,Completion{target:read.target,token:read.token,
        result:Ok(Some(Rows{messages:vec![],info:Default::default()}))});
    idle(&ctx,&mut app);
    at(&ctx,&mut app,"Напоминания");
    at(&ctx,&mut app,"Здесь пока нет отложенных сообщений…");
    assert_eq!(app.composer_draft(CHAT),"");
    assert!(!texts(&ctx,&mut app).iter().any(|p|p.0.contains(SAMPLE)));
    let pos=ctx.read_response(compose_field_id(CHAT)).unwrap().rect.left_center()+Vec2::new(13.,0.);
    pointer(&ctx,&mut app,pos,PointerButton::Primary,false);
    run(&ctx,&mut app,vec![Event::Text("Напомнить".into())]);
    idle(&ctx,&mut app);
    assert_eq!(app.composer_draft(CHAT),"Напомнить");
    press(&ctx,&mut app,Key::Enter,Modifiers::NONE);
    assert!(app.pending_schedule.is_some());
    at(&ctx,&mut app,"Время напоминания");
    press(&ctx,&mut app,Key::Escape,Modifiers::NONE);
    assert!(app.pending_schedule.is_none());
    assert!(app.scheduled.active(CHAT));
    for button in [PointerButton::Primary,PointerButton::Secondary] {
        pointer(&ctx,&mut app,Pos2::new(WIDTH-24.,26.),button,false);
        at(&ctx,&mut app,"Создать опрос");
        at(&ctx,&mut app,"Создать список");
        press(&ctx,&mut app,Key::Escape,Modifiers::NONE);
        assert!(app.scheduled.active(CHAT));
    }
    press(&ctx,&mut app,Key::Escape,Modifiers::NONE);
    assert!(!app.scheduled.active(CHAT));
    assert_eq!(app.selected_chat,Some(CHAT));
    assert_eq!(app.composer_draft(CHAT),"Черновик в чате");
    assert!(scheduled::shortcut(&mut app));
    idle(&ctx,&mut app);
    assert_eq!(app.composer_draft(CHAT),"Напомнить");
    let arrow=at(&ctx,&mut app,"Напоминания").left_center()-Vec2::new(26.,0.);
    pointer(&ctx,&mut app,arrow,PointerButton::Primary,false);
    assert_eq!(app.composer_draft(CHAT),"Черновик в чате");
    while let Ok(c)=commands.try_recv(){
        assert!(!matches!(c,Command::Scheduled(_)|Command::SendMessage{..}|Command::SendVoice{..}|Command::SendSticker{..}|Command::SendAttachments(_)));
    }
}

#[test]
fn scheduled_worker_ignores_old_replies_and_only_clears_an_unchanged_draft() {
    use crate::telegram::{Command,TelegramHandle,scheduled::{Body,Change,Completion,Rows}};
    let (_ctx,mut app)=saved();
    let (worker,mut rx)=TelegramHandle::capture();
    app.worker=Some(worker);
    app.set_composer_draft(CHAT,"Чат".into());
    assert!(scheduled::shortcut(&mut app));
    let Command::Scheduled(read)=rx.try_recv().unwrap()else{panic!()};
    let mut msg=text_message(-5);
    msg.text="В очереди".into();
    let rows=Rows{messages:vec![msg],info:[(-5,Default::default())].into_iter().collect()};
    let mut reply=Completion{target:read.target,token:read.token,result:Ok(Some(rows))};
    reply.target.generation+=1;
    scheduled::receive(&mut app,reply.clone());
    assert!(app.message(CHAT,-5).is_none());
    reply.target=read.target;
    scheduled::receive(&mut app,reply);
    assert_eq!(app.message(CHAT,-5).unwrap().text,"В очереди");
    let options=crate::ui::forwarding::Options{
        schedule:Some((chrono::Utc::now().timestamp()+600) as i32),repeat:Some(86400),silent:Some(true),direct:None
    };
    for attempt in 0..3{
        app.set_composer_draft(CHAT,"Отложить".into());
        scheduled::send_text(&mut app,CHAT,"Отложить".into(),Default::default());
        assert!(rx.try_recv().is_err());
        scheduled::send_text(&mut app,CHAT,"Отложить".into(),options);
        let Command::Scheduled(post)=rx.try_recv().unwrap()else{panic!()};
        let Change::Post{date,body,..}=post.change else{panic!()};
        assert_eq!(Some(date.at),options.schedule);
        assert_eq!(date.repeat,options.repeat);
        assert!(date.silent);
        assert!(matches!(*body,Body::Text(ref txt,_) if txt.text=="Отложить"));
        if attempt==1{app.set_composer_draft(CHAT,"Другой".into());}
        scheduled::receive(&mut app,Completion{target:post.target,token:post.token,
            result:if attempt==0{Err("offline".into())}else{Ok(None)}});
        assert_eq!(app.composer_draft(CHAT),["Отложить","Другой",""][attempt]);
    }
    scheduled::leave(&mut app);
    assert_eq!(app.composer_draft(CHAT),"Чат");
}

#[test]
fn scheduled_media_stays_unposted_until_a_date_and_discards_an_obsolete_modal(){
    use crate::telegram::{TelegramHandle,stickers::test_item};
    let (ctx,mut app)=saved();
    assert!(scheduled::shortcut(&mut app));
    let (worker,mut rx)=TelegramHandle::capture();
    app.worker=Some(worker);
    app.ayu.sticker_confirmation=false;
    let target=crate::ui::send_files::target(&app,CHAT).unwrap();
    assert!(target.queue && target.check_date(None,None).is_err());
    assert!(target.check_date(Some(12),None).is_err());
    crate::ui::send_confirmation::document(&mut app,CHAT,test_item(8),false);
    assert!(app.pending_media_send.is_some());
    assert!(rx.try_recv().is_err());
    scheduled::leave(&mut app);
    let _=ctx.run_ui(Default::default(),|ui|crate::ui::send_confirmation::show(ui,&mut app));
    assert!(app.pending_media_send.is_none() && rx.try_recv().is_err());
    assert_ne!(crate::ui::send_files::target(&app,CHAT),Some(target));
}

#[test]
fn scheduled_item_clicks_cancel_move_edit_and_confirm_now_or_delete_without_history_writes() {
    use crate::telegram::{Command, TelegramHandle, scheduled::{Change, Completion, Rows, Id}};
    use PointerButton::{Primary, Secondary};
    for send in [true, false] {
        let (ctx, mut app) = saved();
        let (worker, mut rx) = TelegramHandle::capture();
        app.set_composer_draft(CHAT, "Обычный чат".into());
        app.worker = Some(worker);
        assert!(scheduled::shortcut(&mut app));
        let Command::Scheduled(read) = rx.try_recv().unwrap() else { panic!() };
        let label = "Отложенный текст";
        let mut msg = text_message(-5);
        msg.text = label.into();
        msg.formatted = crate::text::entities::TextWithEntities::plain(label);
        msg.timestamp = chrono::Utc::now().timestamp() + 3600;
        msg.outgoing = true;
        msg.edit_forbidden = false;
        msg.sender_id = Some(CHAT);
        let rows = Rows { messages: vec![msg], info: [(-5, Default::default())].into_iter().collect() };
        scheduled::receive(&mut app, Completion { target: read.target, token: read.token, result: Ok(Some(rows)) });
        app.set_composer_draft(CHAT, "Новый черновик".into());
        idle(&ctx, &mut app);
        let choose = |app: &mut RAyugramApp, item: &str| {
            let center = at(&ctx, app, label).center();
            pointer(&ctx, app, center, Secondary, false);
            let lines = texts(&ctx, app);
            assert!(!lines.iter().any(|(name, _)| matches!(name.as_str(), "Закрепить" | "Ответить")));
            let pos = at(&ctx, app, item).center();
            pointer(&ctx, app, pos, Primary, false);
        };
        choose(&mut app, "Изменить время");
        at(&ctx, &mut app, "Время напоминания");
        press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.scheduled.editing());
        assert!(app.scheduled.active(CHAT));
        choose(&mut app, "Изменить");
        assert_eq!(app.composer_draft(CHAT), label);
        press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!(app.composer_draft(CHAT), "Новый черновик");
        let (item, button) = if send { ("Отправить сейчас", "Отправить") } else { ("Удалить", "Удалить") };
        choose(&mut app, item);
        assert!(app.scheduled.editing());
        let cancel = at(&ctx, &mut app, "Отмена").center();
        pointer(&ctx, &mut app, cancel, Primary, false);
        assert!(!app.scheduled.editing());
        assert!(app.scheduled.active(CHAT));
        choose(&mut app, item);
        let ok = at(&ctx, &mut app, button).center();
        pointer(&ctx, &mut app, ok, Primary, false);
        let mut writes = 0;
        while let Ok(c) = rx.try_recv() {
            match c {
                Command::Scheduled(req) => {
                    assert_eq!(req.target,read.target);
                    let ids = match req.change {
                        Change::Now(ids) if send => ids,
                        Change::Delete(ids) if !send => ids,
                        _ => panic!("unexpected second read or action"),
                    };
                    assert_eq!(ids, [Id::local(-5).unwrap()]);
                    writes += 1;
                }
                Command::SendMessage {..} | Command::SendAttachments(_) | Command::SendVoice{..}
                | Command::SendSticker{..} => panic!("wrote to ordinary history"),
                _ => {}
            }
        }
        assert_eq!(writes, 1);
        scheduled::leave(&mut app);
        assert_eq!(app.composer_draft(CHAT), "Обычный чат");
    }
}

#[test]
fn scheduled_poll_and_checklist_clicks_use_calendar_and_escape_preserves_view() {
    use crate::telegram::{Command, TelegramHandle, scheduled::{Completion, Rows}};
    let (ctx, mut app) = saved();
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    assert!(scheduled::shortcut(&mut app));
    let Command::Scheduled(read) = rx.try_recv().unwrap() else { panic!() };
    scheduled::receive(&mut app, Completion { target: read.target, token: read.token,
        result: Ok(Some(Rows { messages: vec![], info: Default::default() })) });
    idle(&ctx, &mut app);
    for (menu, title, button) in [("Создать опрос", "Новый опрос", PointerButton::Primary),
            ("Создать список", "Новый список", PointerButton::Secondary)] {
        pointer(&ctx, &mut app, Pos2::new(WIDTH-24.,26.), button, false);
        let pos = at(&ctx, &mut app, menu).center();
        pointer(&ctx, &mut app, pos, button, false);
        at(&ctx, &mut app, title);
        at(&ctx, &mut app, "Запланировать");
        press(&ctx, &mut app, Key::Escape, Modifiers::NONE);
        idle(&ctx, &mut app);
        assert!(app.scheduled.active(CHAT));
        assert!(!texts(&ctx, &mut app).iter().any(|(s, _)| s == title), "{title}, popup={}, layers={:?}",egui::Popup::is_any_open(&ctx),ctx.memory(|m|m.top_modal_layer()));
    }
    while let Ok(c) = rx.try_recv() {
        assert!(!matches!(c,Command::Scheduled(_) | Command::SendMessage{..} | Command::SendAttachments(_)));
    }
}

#[test]
fn scheduled_undo_and_selection_stay_with_their_own_composer() {
    let (ctx, mut app) = saved();
    let field = compose_field_id(CHAT);
    let pos = ctx.read_response(field).unwrap().rect.left_center() + Vec2::new(12.,0.);
    pointer(&ctx, &mut app, pos, PointerButton::Primary, false);
    run(&ctx, &mut app, vec![Event::Text("Привет".into())]);
    press(&ctx, &mut app, Key::A, Modifiers::COMMAND);
    check_selection(&ctx);
    assert!(scheduled::shortcut(&mut app));
    idle(&ctx, &mut app);
    pointer(&ctx, &mut app, pos, PointerButton::Primary, false);
    run(&ctx, &mut app, vec![Event::Text("Встреча".into())]);
    press(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
    assert_eq!(app.composer_draft(CHAT), "");
    scheduled::leave(&mut app);
    idle(&ctx, &mut app);
    assert_eq!(app.composer_draft(CHAT), "Привет");
    check_selection(&ctx);
    press(&ctx, &mut app, Key::Z, Modifiers::COMMAND);
    assert_eq!(app.composer_draft(CHAT), "");
}
