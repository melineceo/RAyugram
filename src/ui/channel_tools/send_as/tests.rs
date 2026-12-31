use super::*;
use crate::{
    model::ChatKind,
    telegram::{
        TelegramHandle,
        channel_tools::{Details, MenuRights},
    },
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};

type Receiver = tokio::sync::mpsc::UnboundedReceiver<Command>;
const CHAT: i64 = -1_000_000_000_103;

fn setup() -> (egui::Context, App, Receiver, Chat) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let (worker, rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    app.connecting = false;
    app.account.id = 73;
    app.account.name = "Personal".to_owned();
    app.auth_generation = 5;
    let mut chat = crate::app::test_dialog(CHAT);
    chat.broadcast = true;
    chat.kind = ChatKind::Channel;
    chat.title = "Primary".into();
    app.selected_chat = Some(CHAT);
    app.chats.push(chat.clone());
    app.channel_tools.detail_chat = Some(CHAT);
    app.channel_tools.details = Some(Details {
        rights: Some(MenuRights {
            joined: true,
            post_messages: true,
            send_as: Some(DefaultAuthor::Anonymous),
            ..Default::default()
        }),
        ..Default::default()
    });
    (ctx, app, rx, chat)
}

fn take(rx: &mut Receiver) -> Option<(u64, api::Request)> {
    while let Ok(c) = rx.try_recv() {
        if let Command::ChannelTools {
            chat,
            token,
            request: Request::SendAs(req),
        } = c
        {
            assert_eq!(chat, CHAT);
            return Some((token, req));
        }
    }
    None
}

fn response(req: api::Request) -> api::Reply {
    let row = |channel, title: &str, premium_required| Row {
        author: Author::fixture(req.room, channel),
        title: title.to_owned(),
        kind: if channel.is_none() {
            api::Kind::Personal
        } else {
            api::Kind::Channel(Some(14))
        },
        premium_required,
    };
    api::Reply {
        room: req.room,
        saved: req.choose,
        rows: vec![
            row(None, "", false),
            row(Some(103), "Primary", false),
            row(Some(104), "Restricted", true),
        ],
    }
}
fn load(app: &mut App, rx: &mut Receiver, chat: &Chat) {
    assert!(!prepare(app, chat, false));
    let (token, req) = take(rx).expect("list request");
    assert!(req.choose.is_none() && app.channel_tools.owns(CHAT, token));
    assert!(!prepare(app, chat, false));
    assert!(take(rx).is_none());
    super::super::receive(app, CHAT, token, Ok(Page::SendAs(response(req))));
    assert!(!app.channel_tools.owns(CHAT, token));
    assert!(prepare(app, chat, false));
}

#[test]
fn list_needs_two_rows_and_refresh_is_limited_to_the_active_session() {
    let (_, mut app, mut rx, chat) = setup();
    assert!(!prepare(&mut app, &chat, true));
    assert!(take(&mut rx).is_none());
    load(&mut app, &mut rx, &chat);
    assert_eq!(author(&app, CHAT).unwrap().id(), CHAT);
    app.channel_tools.details.as_mut().unwrap().default_send_as = Some(73);
    assert_eq!(author(&app, CHAT).unwrap().id(), 73);
    app.channel_tools.details.as_mut().unwrap().default_send_as = Some(-1001);
    assert_eq!(author(&app, CHAT).unwrap().id(), 73);
    let list = app.channel_tools.send_as.lists.get_mut(&CHAT).unwrap();
    list.rows.truncate(1);
    assert!(!prepare(&mut app, &chat, false));
    assert!(take(&mut rx).is_none());
    app.channel_tools.send_as.lists.get_mut(&CHAT).unwrap().last -= REFRESH;
    assert!(!prepare(&mut app, &chat, false));
    let (token, req) = take(&mut rx).unwrap();
    app.auth_generation += 1;
    super::super::receive(&mut app, CHAT, token, Ok(Page::SendAs(response(req))));
    assert!(author(&app, CHAT).is_none());
    load(&mut app, &mut rx, &chat);
    app.channel_tools.connection_started();
    assert!(author(&app, CHAT).is_none());
}

#[test]
fn sending_uses_only_the_acknowledged_choice_and_rechecks_chat_rights() {
    let (_, mut app, mut rx, chat) = setup();
    load(&mut app, &mut rx, &chat);
    let key = access(&app, CHAT).unwrap().0;
    app.channel_tools.send_as.chooser = Some(key);
    choose(&mut app, key, CHAT);
    choose(&mut app, key, 0);
    choose(&mut app, key, CHAT - 1);
    assert!(take(&mut rx).is_none());
    assert!(app.channel_tools.send_as.premium_until.is_some());
    choose(&mut app, key, 73);
    let (token, req) = take(&mut rx).unwrap();
    assert_eq!(req.choose, Some(73));
    choose(&mut app, key, 73);
    assert!(take(&mut rx).is_none());
    assert_eq!(author(&app, CHAT).unwrap().id(), CHAT);
    super::super::receive(&mut app, CHAT, token, Err("offline".into()));
    assert!(app.channel_tools.send_as.open());
    assert_eq!(author(&app, CHAT).unwrap().id(), CHAT);
    choose(&mut app, key, 73);
    let (token, req) = take(&mut rx).unwrap();
    super::super::receive(&mut app, CHAT, token, Ok(Page::SendAs(response(req))));
    assert!(!app.channel_tools.send_as.open());
    assert_eq!(author(&app, CHAT).unwrap().id(), 73);
    app.channel_tools.send_as.chooser = Some(key);
    app.channel_tools
        .details
        .as_mut()
        .unwrap()
        .rights
        .as_mut()
        .unwrap()
        .send_as = None;
    choose(&mut app, key, CHAT);
    assert!(author(&app, CHAT).is_none());
    assert!(take(&mut rx).is_none());
}

fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            button(
                ui,
                app,
                CHAT,
                Rect::from_center_size(pos2(401., 1024.), vec2(44., 46.)),
            );
            dialog(ui, app);
        },
    );
    out.textures_delta.clear();
    out
}

fn text(ctx: &egui::Context, app: &mut App, needle: &str) -> Pos2 {
    frame(ctx, app, vec![]);
    frame(ctx, app, vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {needle}"))
}

fn click(ctx: &egui::Context, app: &mut App, pos: Pos2, button: PointerButton) {
    frame(ctx, app, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
}

#[test]
fn pointer_buttons_done_and_primary_selection_generate_only_the_intended_request() {
    use PointerButton::{Primary, Secondary};
    let (ctx, mut app, mut rx, chat) = setup();
    load(&mut app, &mut rx, &chat);
    let icon = pos2(401., 1024.);
    click(&ctx, &mut app, icon, Secondary);
    assert!(!app.channel_tools.send_as.open());
    click(&ctx, &mut app, icon, Primary);
    let own = text(&ctx, &mut app, "Personal");
    let current = text(&ctx, &mut app, "Primary");
    let locked = text(&ctx, &mut app, "Restricted");
    assert!((current.y - own.y - 56.).abs() < 1.);
    assert!((locked.y - current.y - 56.).abs() < 1.);
    click(&ctx, &mut app, own, Secondary);
    click(&ctx, &mut app, current, Primary);
    let done = text(&ctx, &mut app, "Готово");
    click(&ctx, &mut app, done, Primary);
    assert!(!app.channel_tools.send_as.open());
    assert!(take(&mut rx).is_none());
    click(&ctx, &mut app, icon, Primary);
    let own = text(&ctx, &mut app, "Personal");
    click(&ctx, &mut app, own, Primary);
    assert_eq!(take(&mut rx).unwrap().1.choose, Some(73));
    assert!(take(&mut rx).is_none());
}
