use super::*;
use crate::telegram::TelegramHandle;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Shape};
use grammers_tl_types::types::PeerUser;
const CHAT: i64 = -5552877549;
fn sample(id: i32) -> EphemeralMessage {
    EphemeralMessage {
        out: false,
        welcome_template: true,
        invert_media: false,
        noforwards: false,
        id,
        from_id: PeerUser { user_id: 2 }.into(),
        peer_id: None,
        receiver_id: 0,
        top_msg_id: None,
        date: 1700000000,
        message: "Добро пожаловать".into(),
        entities: None,
        media: None,
        reply_markup: None,
        reply_to: None,
        rich_message: None,
        chat_instance: None,
        anchor_msg_id: None,
    }
}
fn reply(page: Page) -> Result<ToolPage, String> {
    Ok(ToolPage::Settings(settings::Page::Group(
        group_admin::Page::Welcome(page),
    )))
}
fn outgoing(c: Command) -> (u64, Request) {
    let Command::ChannelTools {
        chat: CHAT,
        token,
        request:
            ToolRequest::Settings(settings::Request::Group(group_admin::Request::Welcome(r)), None),
    } = c
    else {
        panic!("Unexpected command outside the welcome API");
    };
    (token, r)
}
#[test]
fn welcome_limits_changes_and_late_replies_are_bound_to_the_origin() {
    let mut app = App::isolated(&egui::Context::default());
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let mut screen = Screen::new(&mut app, CHAT);
    let (id, q) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(q, Request::List));
    assert!(screen.expects(CHAT, id) && !screen.expects(CHAT - 1, id));
    screen.draft.text = "Свой черновик".into();
    screen.submit(&mut app);
    assert!(rx.try_recv().is_err());
    screen.receive(
        &mut app,
        id + 1,
        reply(Page::List {
            items: vec![],
            limit: 10,
        }),
    );
    assert!(screen.limit.is_none());
    screen.receive(
        &mut app,
        id,
        reply(Page::List {
            items: vec![sample(17)],
            limit: 1,
        }),
    );
    assert!(screen.at_limit());
    screen.submit(&mut app);
    screen.begin_edit(99);
    assert!(screen.edit.is_none() && rx.try_recv().is_err());
    screen.begin_edit(17);
    assert_eq!(screen.edit.as_ref().unwrap().1.text, "Добро пожаловать");
    assert!(!screen.back());
    assert_eq!(screen.draft.text, "Свой черновик");
    screen.begin_edit(17);
    screen.edit.as_mut().unwrap().1.text.clear();
    screen.submit(&mut app);
    assert_eq!(screen.confirm.take(), Some(vec![17]));
    assert!(rx.try_recv().is_err());
    screen.edit.as_mut().unwrap().1.text = "Новый текст".into();
    screen.submit(&mut app);
    let (edit, r) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(r,Request::Edit{id:17,text} if text.text=="Новый текст"));
    screen.receive(&mut app, edit, reply(Page::Changed));
    let (fetch, r) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(r, Request::List));
    assert_eq!(screen.draft.text, "Свой черновик");
    screen.receive(
        &mut app,
        fetch,
        reply(Page::List {
            items: vec![],
            limit: 1,
        }),
    );
    screen.submit(&mut app);
    let (post, r) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(r,Request::Send{text,file:None,..} if text.text=="Свой черновик"));
    screen.receive(&mut app, post, reply(Page::Changed));
    let (fetch, r) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(r, Request::List));
    screen.receive(&mut app, fetch, Err("нет сети".into()));
    assert!(screen.error.is_some() && screen.draft.text.is_empty());
    screen.submit(&mut app);
    assert!(rx.try_recv().is_err());
    screen.send(&mut app, Request::List);
    let (fetch, r) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(r, Request::List));
    screen.receive(
        &mut app,
        fetch,
        reply(Page::List {
            items: vec![sample(23)],
            limit: 3,
        }),
    );
    screen.send(&mut app, Request::Remove(17));
    assert!(rx.try_recv().is_err());
    app.auth_generation += 1;
    screen.send(&mut app, Request::Remove(23));
    assert!(rx.try_recv().is_err() && !screen.matches(&app, CHAT));
}

fn frame(
    ctx: &egui::Context,
    app: &mut App,
    s: &mut Screen,
    events: Vec<Event>,
) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(627., 1024.))),
            events,
            ..Default::default()
        },
        |ui| {
            assert!(s.show(ui, app));
            s.dialog(ui, app);
        },
    );
    out.textures_delta.clear();
    out
}
fn locate(o: &egui::FullOutput, label: &str) -> Option<Pos2> {
    o.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == label => {
            Some(t.galley.rect.translate(t.pos.to_vec2()).center())
        }
        _ => None,
    })
}
fn click(
    ctx: &egui::Context,
    app: &mut App,
    s: &mut Screen,
    pos: Pos2,
    button: PointerButton,
) -> egui::FullOutput {
    frame(ctx, app, s, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            s,
            vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    frame(ctx, app, s, vec![]);
    frame(ctx, app, s, vec![])
}
#[test]
fn welcome_rmb_menu_edits_and_deletes_only_after_confirmation() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.chats.push(crate::app::test_dialog(CHAT));
    app.selected_chat = Some(CHAT);
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    let mut s = Screen::new(&mut app, CHAT);
    let (id, _) = outgoing(rx.try_recv().unwrap());
    s.receive(
        &mut app,
        id,
        reply(Page::List {
            items: vec![],
            limit: 5,
        }),
    );
    frame(&ctx, &mut app, &mut s, vec![]);
    let out = frame(&ctx, &mut app, &mut s, vec![]);
    assert!(
        locate(&out, "Новое приветствие").is_some()
            && locate(&out, "Приветственное сообщение").is_some()
    );
    s.items.push(sample(43));
    frame(&ctx, &mut app, &mut s, vec![]);
    let out = frame(&ctx, &mut app, &mut s, vec![]);
    let at = locate(&out, "Добро пожаловать").unwrap();
    let menu = click(&ctx, &mut app, &mut s, at, PointerButton::Secondary);
    for name in ["Копировать текст", "Изменить", "Удалить", "Выделить"]
    {
        assert!(locate(&menu, name).is_some(), "{name}");
    }
    assert!(locate(&menu, "Переслать").is_none());
    click(
        &ctx,
        &mut app,
        &mut s,
        locate(&menu, "Изменить").unwrap(),
        PointerButton::Primary,
    );
    assert_eq!(s.edit.as_ref().unwrap().0, 43);
    s.edit.as_mut().unwrap().1.text.clear();
    s.submit(&mut app);
    frame(&ctx, &mut app, &mut s, vec![]);
    let confirm = frame(&ctx, &mut app, &mut s, vec![]);
    assert_eq!(s.confirm, Some(vec![43]));
    assert!(rx.try_recv().is_err());
    click(
        &ctx,
        &mut app,
        &mut s,
        locate(&confirm, "Отмена").unwrap(),
        PointerButton::Primary,
    );
    assert!(s.confirm.is_none() && rx.try_recv().is_err());
    s.submit(&mut app);
    frame(&ctx, &mut app, &mut s, vec![]);
    let confirm = frame(&ctx, &mut app, &mut s, vec![]);
    click(
        &ctx,
        &mut app,
        &mut s,
        locate(&confirm, "Удалить").unwrap(),
        PointerButton::Primary,
    );
    let (_, request) = outgoing(rx.try_recv().unwrap());
    assert!(matches!(request, Request::Remove(43)));
}

#[test]
fn standalone_selector_above_welcome_never_toggles_the_third_column() {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.chats.push(crate::app::test_dialog(CHAT));
    app.selected_chat = Some(CHAT);
    let mut s = Screen::new(&mut app, CHAT);
    s.pending = None;
    s.error = None;
    s.limit = Some(5);
    let dock = app.settings.tabbed_selector_section;
    app.ayu.show_emoji_popup = false;
    for _ in 0..3 {
        frame(&ctx, &mut app, &mut s, vec![]);
    }
    let smile = ctx
        .read_response(egui::Id::unique(("history-emoji", CHAT)))
        .unwrap();
    let panel = click(
        &ctx,
        &mut app,
        &mut s,
        smile.rect.center(),
        PointerButton::Primary,
    );
    let tab = locate(&panel, "Стикеры").expect("welcome has its own floating tabs");
    assert!(
        (tab.x - 444.).abs() < 5. && (tab.y - 270.).abs() < 6.,
        "{tab:?}"
    );
    assert!(locate(&panel, "Эмодзи").is_some() && locate(&panel, "GIF").is_some());
    assert!(!app.emoji_panel.pending_toggle && !app.emoji_panel.docked && !app.emoji_panel.open);
    assert_eq!(app.settings.tabbed_selector_section, dock);
    let toggled = click(&ctx, &mut app, &mut s, tab, PointerButton::Primary);
    assert!(locate(&toggled, "GIF").is_some());
    assert!(s.items.is_empty() && s.pending.is_none());
}
