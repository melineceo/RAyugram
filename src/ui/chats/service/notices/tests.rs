use super::*;
use crate::{
    model::ReplyTo,
    reactions::model::ReactionId,
    telegram::{channel_tools::MenuRights, filters::test_filter_dialog, giveaway::Giveaway},
    text::entities::TextWithEntities,
    ui::chats::{
        reaction_choices,
        tests::{private_chat, text_message},
    },
};
use egui::{Event, FullOutput, PointerButton as Button, Pos2, Rect, pos2};

const ID: i64 = -1_000_000_000_640;
fn sample(owner: bool) -> (egui::Context, App, Chat, Message) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let mut chat = private_chat(ID);
    chat.title = "Source".into();
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.chats.push(chat.clone());
    app.selected_chat = Some(ID);
    let mut dialog = test_filter_dialog(ID);
    dialog.channel_menu = Some(MenuRights {
        joined: true,
        post_messages: owner,
        delete_messages: owner,
        ..Default::default()
    });
    app.filter_dialogs.insert(ID, dialog);
    app.reaction_catalog.push(ReactionId::Emoji("❤️".into()));
    let mut post = text_message(8);
    post.giveaway = Some(Box::new(Giveaway {
        channels: vec![ID],
        only_new: false,
        countries: vec![],
        quantity: 1,
        months: 12,
        extra: String::new(),
        until: 1800000000,
        stars: 0,
        results: None,
    }));
    let h = app.histories.entry(ID).or_default();
    h.initialized = true;
    h.messages.push_back(post);
    let mut m = text_message(9);
    m.is_service = true;
    m.outgoing = false;
    m.sender = None;
    m.edit_forbidden = true;
    m.sender_id = None;
    m.notice = Some(Notice::Pin);
    m.reply_to = Some(ReplyTo {
        message_id: 8,
        peer_id: None,
        top_message_id: None,
        manual_quote: false,
        quote_text: None,
        quote_entities: vec![],
    });
    (ctx, app, chat, m)
}
fn button(pos: Pos2, button: Button, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn link_spans_are_utf16_and_dynamic_names_remain_literal() {
    let mut actions = vec![];
    let (_, app, mut chat, mut m) = sample(true);
    chat.title = "👩‍🚀 {media} {from}".into();
    let label = Label::build(&app, &chat, &m, &mut actions).unwrap();
    assert_eq!(
        label.text,
        format!("{} закрепил(а) «Розыгрыш призов»", chat.title)
    );
    assert_eq!(label.links.len(), 2);
    assert_eq!(
        label.links[0],
        (0..chat.title.encode_utf16().count(), Link::Author(ID))
    );
    assert_eq!(label.links[1].1, Link::Post(ID, 8));
    assert_eq!(label.links[1].0.end, label.text.encode_utf16().count());
    m.notice = Some(Notice::Launch(Some(42)));
    let label = Label::build(&app, &chat, &m, &mut actions).unwrap();
    assert!(label.text.starts_with(&chat.title));
    assert_eq!(label.links.len(), 1);
    m.notice = Some(Notice::Results);
    assert!(Label::build(&app, &chat, &m, &mut actions).is_none());
    assert!(actions.is_empty());
}

#[test]
fn missing_pin_is_fetched_once_and_deleted_or_private_text_is_never_a_link() {
    let (_, mut app, chat, mut m) = sample(true);
    let mut actions = vec![];
    m.reply_to.as_mut().unwrap().message_id = 40;
    let label = Label::build(&app, &chat, &m, &mut actions).unwrap();
    assert_eq!(label.links[1].1, Link::Post(ID, 40));
    assert!(matches!(&actions[..], [MainAction::LoadReply(ID, 40)]));
    app.loading_replies.insert((ID, 40));
    Label::build(&app, &chat, &m, &mut actions);
    assert_eq!(actions.len(), 1);
    app.reply_previews.insert((ID, 40), None);
    assert_eq!(
        Label::build(&app, &chat, &m, &mut actions)
            .unwrap()
            .links
            .len(),
        1
    );
    app.ayu.streamer_mode = true;
    assert!(Label::build(&app, &chat, &m, &mut actions).is_none());
    assert_eq!(actions.len(), 1);
    let mut original = text_message(40);
    original.formatted = TextWithEntities::plain("123456789012345🙂 hello longer");
    assert_eq!(
        original.pinned_notice_label(),
        ("123456789012345…".to_owned(), false)
    );
}

#[test]
fn primary_only_follows_the_author_or_the_quoted_giveaway() {
    let (ctx, app, chat, m) = sample(true);
    let frame = |events| {
        let mut actions = vec![];
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(627., 460.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.add_space(150.);
                show_notice(ui, &app, &chat, &m, false, &mut actions);
            },
        );
        out.textures_delta.clear();
        (out, actions)
    };
    let (out, _) = frame(vec![]);
    let text = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Source") => Some(t),
            _ => None,
        })
        .unwrap();
    let at = |i: usize| {
        let g = &text.galley.rows[0].glyphs[i];
        text.pos + vec2(g.pos.x + g.advance_width * 0.5, 9.)
    };
    for (i, expected) in [
        (1, Some(Link::Author(ID))),
        (9, None),
        (24, Some(Link::Post(ID, 8))),
    ] {
        let pos = at(i);
        frame(button(pos, Button::Primary, true));
        let (out, actions) = frame(button(pos, Button::Primary, false));
        assert_eq!(
            out.platform_output.cursor_icon == egui::CursorIcon::PointingHand,
            expected.is_some()
        );
        match expected {
            Some(Link::Author(_)) => assert!(matches!(
                &actions[..],
                [MainAction::OpenReactionProfile(ID)]
            )),
            Some(Link::Post(_, 8)) => assert!(matches!(
                &actions[..],
                [MainAction::FollowReply { chat: ID, origin: 9, target: 8 }]
            )),
            _ => assert!(actions.is_empty()),
        }
    }
}

fn item(out: &FullOutput, label: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            Some(t.pos + t.galley.rect.center().to_vec2())
        }
        _ => None,
    })
}
#[test]
fn secondary_has_only_permitted_actions_and_reactions_require_the_wire_flag() {
    for owner in [false, true] {
        use crate::telegram::{
            Command, TelegramHandle,
            channel_tools::{Details, Page, Request},
        };
        use crate::ui::channel_tools;
        let (ctx, mut app, chat, mut m) = sample(owner);
        let (worker, mut rx) = TelegramHandle::capture();
        app.worker = Some(worker);
        m.service_reactions_allowed = true;
        assert!(
            reaction_choices(&app, &chat, &m).is_none(),
            "no channel policy yet"
        );
        channel_tools::ensure_details(&mut app, &chat);
        let Command::ChannelTools {
            chat: ID,
            token,
            request: Request::Details,
        } = rx.try_recv().unwrap()
        else {
            panic!()
        };
        let data = Details {
            reactions: Some(
                grammers_tl_types::types::ChatReactionsAll {
                    allow_custom: false,
                }
                .into(),
            ),
            ..Default::default()
        };
        channel_tools::receive(&mut app, ID, token, Ok(Page::Details(data)));
        m.service_reactions_allowed = false;
        assert!(reaction_choices(&app, &chat, &m).is_none());
        m.service_reactions_allowed = true;
        assert!(reaction_choices(&app, &chat, &m).is_some());
        let mut actions = vec![];
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(627., 620.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add_space(172.);
                    show_notice(ui, &app, &chat, &m, false, &mut actions);
                },
            );
            out.textures_delta.clear();
            out
        };
        frame(vec![]);
        for pressed in [true, false] {
            frame(button(pos2(302., 198.), Button::Secondary, pressed));
        }
        frame(vec![]);
        let out = frame(vec![]);
        let link = item(&out, "Копировать ссылку на сообщение").expect("link");
        assert_eq!(item(&out, "Ответить").is_some(), owner);
        assert_eq!(item(&out, "Удалить").is_some(), owner);
        for label in [
            "Копировать текст",
            "Выделить",
            "Закрепить",
            "Переслать",
            "Изменить",
            "Статистика",
        ] {
            assert!(item(&out, label).is_none(), "{label}");
        }
        frame(vec![Event::PointerMoved(link)]);
        for pressed in [true, false] {
            frame(button(link, Button::Primary, pressed));
        }
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, MainAction::CopyMessageLink(ID, 9, false)))
        );
        assert!(!actions.iter().any(|a| matches!(
            a,
            MainAction::OpenReactionProfile(_)
                | MainAction::OpenSavedOriginal(..)
                | MainAction::FollowReply { .. }
                | MainAction::Delete(..)
                | MainAction::Reaction(..)
        )));
    }
}
