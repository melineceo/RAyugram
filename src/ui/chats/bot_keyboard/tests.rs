use super::*;
use crate::telegram::bots::Keyboard;
use crate::ui::chats::tests::{private_chat, text_message};
use eframe::egui::{Event, Id, Modifiers, PointerButton};

#[test]
fn log_snapshot_does_not_dispatch_callback_for_same_bot_and_message() {
    let (_, mut app) = setup();
    let chat = app.chats[0].clone();
    let message = app.message(42, 7).unwrap();
    let keyboard = message.keyboard.clone().unwrap();
    let k = inline_markup(&keyboard).unwrap();
    let e::KeyboardInlineButtonRow::Row(row) = &k.rows[0];
    let e::KeyboardInlineButton::Button(b) = &row.buttons[1];
    assert!(matches!(
        pressed(&app, &chat, message, &b.r#type, 0, 1),
        Some(Action::Callback(42, 7, 0, 1, _))
    ));
    for kind in [&b.r#type, &I::Game, &I::Buy, &I::Disabled] {
        assert!(standalone(&app, &chat, keyboard.bot, kind).is_none());
    }
    assert_eq!(height(k), 76.);
    let ctx = app.context.clone();
    let area = Rect::from_min_size(Pos2::new(30., 10.), Vec2::new(300., 20.));
    let scope = Id::unique("log-mirror");
    let render = |app: &mut App, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                paint_snapshot(ui, app, &chat, scope, &keyboard, area, |_, _, _| {});
            },
        );
        out.textures_delta.clear();
    };
    render(&mut app, vec![]);
    let pos = ctx
        .read_response(scope.with((0_usize, 1_usize)))
        .expect("callback button in the log")
        .rect
        .center();
    assert!(
        ctx.read_response(history_scope(42, 7).with((0_usize, 1_usize)))
            .is_none()
    );
    for pressed in [true, false] {
        render(
            &mut app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::default(),
                },
            ],
        );
    }
    assert!(app.extras.keyboard.pending.is_empty());
    assert!(app.extras.keyboard.launch.is_none());
}

fn setup() -> (egui::Context, App) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut chat = private_chat(42);
    chat.bot = true;
    chat.top_message = 7;
    app.chats.push(chat);
    app.selected_chat = Some(42);
    app.extras.keyboard.current = Some(42);
    let mut m = text_message(7);
    m.outgoing = false;
    m.sender_id = Some(42);
    let btn = |s: &str, kind| {
        t::KeyboardInlineButton {
            style: None,
            text: s.into(),
            r#type: kind,
        }
        .into()
    };
    let rows = vec![
        t::KeyboardInlineButtonRow {
            buttons: vec![
                btn(
                    "Open",
                    t::InlineButtonTypeWebView {
                        url: "https://example.org/".into(),
                    }
                    .into(),
                ),
                btn(
                    "Callback",
                    t::InlineButtonTypeCallback {
                        requires_password: false,
                        data: vec![0, 255, 3],
                    }
                    .into(),
                ),
            ],
        }
        .into(),
        t::KeyboardInlineButtonRow {
            buttons: vec![btn("Off", I::Disabled)],
        }
        .into(),
    ];
    m.keyboard = Some(
        Keyboard {
            bot: 42,
            markup: t::ReplyInlineMarkup {
                force_reply: false,
                rows,
            }
            .into(),
        }
        .into(),
    );
    app.histories
        .entry(42)
        .or_default()
        .insert_initial(vec![m], false);
    receive(
        &mut app,
        Reply::Menu(
            42,
            Some(Menu {
                web: None,
                commands: ["start", "help", "fish", "expedition", "last"]
                    .into_iter()
                    .map(|s| t::BotCommand {
                        ephemeral: false,
                        command: s.into(),
                        description: s.to_uppercase(),
                    })
                    .collect(),
            }),
        ),
    );
    (ctx, app)
}
#[test]
fn a_main_app_opens_without_changing_chat_and_ignores_a_stale_launch() {
    let (_, mut app) = setup();
    app.selected_chat = Some(77);
    app.chats[0].bot_has_main_app = true;
    let web = crate::telegram::bots::WebApp {
        bot: 42,
        title: "Demo".into(),
        username: "demo_bot".into(),
        ..Default::default()
    };
    open_main(&mut app, 42, "Demo".into());
    assert_eq!(app.extras.keyboard.launching, Some((42, Source::Main)));
    receive(&mut app, Reply::Opened(42, Ok((web.clone(), None))));
    assert_eq!(app.selected_chat, Some(77));
    assert_eq!(app.extras.apps[0].web.username, "demo_bot");
    extras::open_app(&mut app, web.clone(), Some(Source::Main), None);
    assert_eq!(app.extras.apps.len(), 1);
    extras::open_app(
        &mut app,
        web.clone(),
        Some(Source::Inline),
        Some(crate::telegram::bots::Session {
            context: Default::default(),
            chat: 42,
            query: 53,
            bot: e::InputUser::UserSelf,
        }),
    );
    assert_eq!(app.extras.apps.len(), 2);
    receive(&mut app, Reply::Closed(53));
    assert_eq!(app.extras.apps.len(), 1);
    app.extras.apps.clear();
    app.extras.keyboard.launching = Some((42, Source::Inline));
    receive(&mut app, Reply::Opened(42, Ok((web, None))));
    assert!(app.extras.apps.is_empty());
}

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 680.))),
            events,
            ..Default::default()
        },
        |ui| crate::ui::chats::show_main_with_attach_callbacks(app, ui, Default::default()),
    );
    out.textures_delta.clear();
}
fn click(ctx: &egui::Context, app: &mut App, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    frame(ctx, app, vec![]);
}
#[test]
fn live_layout_distinguishes_primary_secondary_and_disabled() {
    let (ctx, mut app) = setup();
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let at = |r: usize, c: usize| {
        ctx.read_response(history_scope(42, 7).with((r, c)))
            .unwrap()
            .rect
    };
    let (a, b, off) = (at(0, 0), at(0, 1), at(1, 0));
    assert_eq!(a.height(), 36.);
    assert_eq!(off.top() - b.bottom(), 2.);
    assert_eq!(b.left() - a.right(), 2.);
    assert_eq!(off.right(), b.right());
    let menu = ctx
        .read_response(Id::unique(("message-menu", 42_i64, 7_i32)))
        .unwrap();
    let m = app.message(42, 7).unwrap();
    assert_eq!(
        button_url(m, menu.rect, a.center()).as_deref(),
        Some("https://example.org/")
    );
    assert_eq!(button_url(m, menu.rect, b.center()), None);
    click(&ctx, &mut app, off.center(), PointerButton::Primary);
    assert!(app.extras.keyboard.pending.is_empty());
    click(&ctx, &mut app, b.center(), PointerButton::Secondary);
    assert!(app.extras.keyboard.pending.is_empty());
    assert!(egui::Popup::is_any_open(&ctx));
    egui::Popup::close_all(&ctx);
    frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, b.center(), PointerButton::Primary);
    assert_eq!(app.extras.keyboard.pending.get(&(42, 7)), Some(&(0, 1)));
    apply(&mut app, Action::Callback(42, 7, 1, 0, Some(vec![1])));
    assert_eq!(app.extras.keyboard.pending.get(&(42, 7)), Some(&(0, 1)));
    receive(
        &mut app,
        Reply::Answer(
            42,
            7,
            Ok(t::messages::BotCallbackAnswer {
                message: Some("ok".into()),
                url: None,
                cache_time: 0,
                alert: false,
                has_url: false,
                native_ui: false,
            }),
        ),
    );
    assert!(app.extras.keyboard.pending.is_empty());
    assert_eq!(app.extras.keyboard.toast.as_ref().unwrap().0, "ok");
}
#[test]
fn command_list_selects_by_keyboard_in_an_isolated_chat() {
    let (ctx, mut app) = setup();
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let pos = ctx
        .read_response(Id::unique(("bot-menu", 42_i64)))
        .unwrap()
        .rect
        .center();
    click(&ctx, &mut app, pos, PointerButton::Primary);
    let key = |key| {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };
    frame(&ctx, &mut app, key(egui::Key::ArrowDown));
    assert_eq!(app.extras.keyboard.cursor, 1);
    assert!(app.sending.is_empty());
    frame(&ctx, &mut app, key(egui::Key::Enter));
    assert!(!app.extras.keyboard.popup);
    assert!(app.sending.contains(&42));
}

#[test]
fn inline_actions_use_server_payload_and_keep_web_view_behind_confirmation() {
    let (_ctx, mut app) = setup();
    let m = app.message(42, 7).unwrap();
    let action = |kind: I| pressed(&app, &app.chats[0], m, &kind, 0, 1).unwrap();
    assert!(
        matches!(action(I::Copy(t::InlineButtonTypeCopy {copy_text:"value".into()})), Action::Copy(v) if v=="value")
    );
    assert!(matches!(
        action(I::UserProfile(t::InlineButtonTypeUserProfile {
            user_id: 98
        })),
        Action::Profile(98)
    ));
    assert!(
        matches!(action(I::Url(t::InlineButtonTypeUrl { url:"https://example.org/".into() })), Action::Url(v,false) if v=="https://example.org/")
    );
    assert!(matches!(
        action(I::Game),
        Action::Callback(42, 7, 0, 1, None)
    ));
    let launch = action(I::WebView(t::InlineButtonTypeWebView {
        url: "https://example.org/".into(),
    }));
    apply(&mut app, launch);
    let pending = app.extras.keyboard.launch.as_ref().unwrap();
    assert_eq!(
        (pending.chat, pending.bot, pending.source),
        (42, 42, Source::Inline)
    );
    assert!(app.extras.apps.is_empty());
    app.selected_chat = Some(77);
    tick(&mut app);
    assert!(app.extras.keyboard.launch.is_none());
    assert!(app.extras.apps.is_empty());
}

#[test]
fn menu_toggles_and_escape_does_not_send() {
    let (ctx, mut app) = setup();
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let menu = ctx
        .read_response(Id::unique(("bot-menu", 42_i64)))
        .unwrap()
        .rect;
    assert_eq!(menu.height(), 30.);
    click(&ctx, &mut app, menu.center(), PointerButton::Secondary);
    assert!(!app.extras.keyboard.popup);
    click(&ctx, &mut app, menu.center(), PointerButton::Primary);
    assert!(app.extras.keyboard.popup);
    let entries = filtered(&app.extras.keyboard.menus[&42].1, "/HE");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].command, "help");
    frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(!app.extras.keyboard.popup);
    assert!(app.sending.is_empty());
}
#[test]
fn server_edit_replaces_buttons_and_late_answer_does_not_open_in_other_chat() {
    let (_ctx, mut app) = setup();
    let m = app.message(42, 7).unwrap();
    let k = m.keyboard.as_ref().unwrap();
    let restored = Keyboard::decode(k.encode()).unwrap();
    assert_eq!(k.markup, restored.markup);
    assert_eq!(height(inline(m).unwrap()), 76.);
    let mut changed = m.clone();
    changed.keyboard = None;
    app.histories.get_mut(&42).unwrap().push(changed);
    assert!(inline(app.message(42, 7).unwrap()).is_none());
    app.selected_chat = Some(77);
    receive(&mut app, Reply::Answer(42, 7, Err("ignore".into())));
    assert!(app.extras.keyboard.alert.is_none());
}
#[test]
fn reply_markup_is_separate_from_inline_and_hide_replaces_it() {
    let (_ctx, mut app) = setup();
    let mut m = text_message(8);
    m.outgoing = false;
    m.keyboard = Some(
        Keyboard {
            bot: 42,
            markup: t::ReplyKeyboardMarkup {
                resize: true,
                single_use: true,
                selective: false,
                persistent: false,
                force_reply: false,
                placeholder: Some("Answer".into()),
                rows: vec![
                    t::KeyboardButtonRow {
                        buttons: vec![
                            t::KeyboardButton {
                                style: None,
                                text: "Yes".into(),
                                r#type: e::ButtonType::Default,
                            }
                            .into(),
                        ],
                    }
                    .into(),
                ],
            }
            .into(),
        }
        .into(),
    );
    app.histories.get_mut(&42).unwrap().push(m.clone());
    assert_eq!(latest(&app, &app.chats[0]).unwrap().0, 8);
    apply(&mut app, Action::Contact(42, 8));
    assert!(app.extras.keyboard.contact.is_none());

    // Only a live request from this bot may bring up the contact confirmation.
    let R::ReplyKeyboardMarkup(markup) =
        &mut std::sync::Arc::make_mut(m.keyboard.as_mut().unwrap()).markup
    else {
        unreachable!()
    };
    let e::KeyboardButtonRow::Row(row) = &mut markup.rows[0];
    let e::KeyboardButton::Button(button) = &mut row.buttons[0];
    button.r#type = e::ButtonType::RequestPhone;
    app.histories.get_mut(&42).unwrap().push(m.clone());
    apply(&mut app, Action::Contact(42, 8));
    assert_eq!(app.extras.keyboard.contact, Some((42, 8)));
    assert!(app.extras.keyboard.sharing.is_empty());
    app.selected_chat = Some(77);
    tick(&mut app);
    assert!(app.extras.keyboard.contact.is_none());
    assert!(contact_target(&app, 42, 8).is_none());
    app.selected_chat = Some(42);
    tick(&mut app);
    app.histories.get_mut(&42).unwrap().push(text_message(9));
    assert!(latest(&app, &app.chats[0]).is_none());
    m.id = 10;
    m.timestamp += 2;
    m.keyboard = Some(
        Keyboard {
            bot: 42,
            markup: t::ReplyKeyboardHide { selective: false }.into(),
        }
        .into(),
    );
    app.histories.get_mut(&42).unwrap().push(m);
    assert!(latest(&app, &app.chats[0]).is_none());
}

#[test]
fn buy_requires_current_invoice_and_primary_click() {
    use crate::telegram::store_settings::bot_payments::{Invoice, Source};
    let (ctx, mut app) = setup();
    let m = app
        .histories
        .get_mut(&42)
        .unwrap()
        .messages
        .front_mut()
        .unwrap();
    let mut k = (**m.keyboard.as_ref().unwrap()).clone();
    let R::ReplyInlineMarkup(rows) = &mut k.markup else {
        panic!()
    };
    let e::KeyboardInlineButtonRow::Row(row) = &mut rows.rows[1];
    let e::KeyboardInlineButton::Button(b) = &mut row.buttons[0];
    b.r#type = I::Buy;
    m.keyboard = Some(k.into());
    assert!(!enabled(&I::Buy, m));
    m.invoice = Some(
        Invoice {
            seller: Some(42),
            title: "Товар".into(),
            description: "".into(),
            total: 5,
            currency: "XTR".into(),
            test: false,
            receipt: None,
        }
        .into(),
    );
    assert!(enabled(&I::Buy, m));
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    let pos = ctx
        .read_response(history_scope(42, 7).with((1_usize, 0_usize)))
        .unwrap()
        .rect
        .center();
    click(&ctx, &mut app, pos, PointerButton::Secondary);
    assert!(egui::Popup::is_any_open(&ctx));
    egui::Popup::close_all(&ctx);
    frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, pos, PointerButton::Primary);
    assert!(!crate::ui::settings_store::open_invoice(
        &mut app,
        Source::Slug("second".into())
    ));
    assert!(app.extras.keyboard.pending.is_empty());
    let m = app
        .histories
        .get_mut(&42)
        .unwrap()
        .messages
        .front_mut()
        .unwrap();
    Invoice::mark_paid(m, 127);
    let e::KeyboardInlineButtonRow::Row(row) = &inline(m).unwrap().rows[1];
    let e::KeyboardInlineButton::Button(b) = &row.buttons[0];
    assert_eq!(b.text, "Посмотреть чек");
    assert_eq!(m.invoice.as_ref().unwrap().receipt, Some(127));
    assert!(m.text.ends_with("ЧЕК"));
    m.local_deleted = true;
    assert!(!enabled(&I::Buy, m));
}
