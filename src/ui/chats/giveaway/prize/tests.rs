use super::*;
use crate::ui::chats::tests::{private_chat, text_message};
use egui::{Context, Event, PointerButton};

const KEY: Key = (11, 7);
fn setup(reward: Reward) -> (Context, App, Prize) {
    let ctx = Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 20;
    app.account.name = "Reader".into();
    app.selected_chat = Some(KEY.0);
    app.chats.push(private_chat(KEY.0));
    let mut source = private_chat(data::channel_id(24).unwrap());
    source.kind = ChatKind::Channel;
    source.title = "News".into();
    let prize = Prize {
        channel: source.id,
        unclaimed: false,
        reward,
    };
    app.chats.push(source);
    let mut message = text_message(KEY.1);
    message.is_service = true;
    message.outgoing = false;
    message.text = prize.title().into();
    message.notice = Some(Notice::Prize(prize));
    let h = app.histories.entry(KEY.0).or_default();
    h.initialized = true;
    h.messages.push_back(message);
    (ctx, app, prize)
}
fn input(events: Vec<Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
        events,
        ..Default::default()
    }
}
fn pointer(pos: Pos2, button: PointerButton, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        },
    ]
}
fn modal(ctx: &Context, app: &mut App, events: Vec<Event>) -> Vec<(String, Pos2)> {
    let mut frame = ctx.run_ui(input(events), |ui| super::super::dialog(ui, app));
    frame.textures_delta.clear();
    frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()).center(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn card_follows_the_sticker_and_button_only() {
    for reward in [
        Reward::Premium {
            days: 90,
            via_giveaway: true,
        },
        Reward::Stars { count: 24, post: 9 },
    ] {
        let (ctx, app, prize) = setup(reward);
        let frame = |events| {
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(input(events), |ui| {
                show(
                    ui,
                    &app,
                    &app.chats[0],
                    app.message(KEY.0, KEY.1).unwrap(),
                    false,
                    prize,
                    &mut actions,
                )
            });
            output.textures_delta.clear();
            let card = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.width() == 224. && r.rect.height() > 200. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            let count = actions
                .iter()
                .filter(
                    |a| matches!(a,MainAction::Giveaway(KEY,Request::OpenPrize(7,p)) if p==&prize),
                )
                .count();
            assert!(
                !actions
                    .iter()
                    .any(|a| matches!(a, MainAction::Giveaway(_, Request::Apply(_))))
            );
            (card, count)
        };
        let (card, _) = frame(vec![]);
        let button = card.center_bottom() - vec2(0., 35.);
        for (pos, expected) in [
            (card.center_top() + vec2(0., 55.), 1),
            (card.center_top() + vec2(0., 154.), 0),
            (button, 1),
        ] {
            frame(pointer(pos, PointerButton::Primary, true));
            assert_eq!(
                frame(pointer(pos, PointerButton::Primary, false)).1,
                expected
            );
        }
        frame(pointer(button, PointerButton::Secondary, true));
        assert_eq!(frame(pointer(button, PointerButton::Secondary, false)).1, 0);
    }
}

fn send_check(app: &mut App, prize: Prize) -> u64 {
    request(app, KEY, Request::OpenPrize(KEY.1, prize));
    request(app, KEY, Request::OpenPrize(KEY.1, prize));
    assert_eq!(app.channel_tools.giveaways.pending.len(), 1);
    app.channel_tools.giveaways.selected.unwrap().1
}

#[test]
fn delivered_premium_does_not_self_activate_or_reopen_after_navigation() {
    let (ctx, mut app, prize) = setup(Reward::Premium {
        days: 90,
        via_giveaway: true,
    });
    let reply = || {
        Ok(Page::Giveaway(Reply::Gift(data::Gift {
            slug: "isolated".into(),
            used: None,
            from: Some((prize.channel, "News".into())),
            to: Some((20, "Reader".into())),
            source: Some((prize.channel, 9)),
            giveaway: true,
            days: 90,
            date: 1800000000,
        })))
    };
    let token = send_check(&mut app, prize);
    app.selected_chat = Some(prize.channel);
    super::super::receive(&mut app, KEY.0, token, reply());
    assert!(!is_open(&app));
    app.selected_chat = Some(KEY.0);
    app.ayu.streamer_mode = true;
    request(&mut app, KEY, Request::OpenPrize(7, prize));
    assert!(app.channel_tools.giveaways.pending.is_empty());
    app.ayu.streamer_mode = false;
    let token = send_check(&mut app, prize);
    super::super::receive(&mut app, KEY.0, token, reply());
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    assert!(
        modal(&ctx, &mut app, vec![])
            .iter()
            .any(|(s, _)| s == "Активировать")
    );
    assert!(!app.channel_tools.giveaways.busy_gift());
    app.histories.get_mut(&KEY.0).unwrap().messages[0].local_deleted = true;
    modal(&ctx, &mut app, vec![]);
    assert!(!is_open(&app));
}

#[test]
fn stars_receipt_drills_into_examples_and_returns_without_starting_a_bot() {
    let (ctx, mut app, prize) = setup(Reward::Stars { count: 24, post: 9 });
    let token = send_check(&mut app, prize);
    super::super::receive(
        &mut app,
        KEY.0,
        token,
        Ok(Page::Giveaway(Reply::StarsReceipt("isolated".into()))),
    );
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    let labels = modal(&ctx, &mut app, vec![]);
    for name in ["News", "Reader", "Розыгрыш", "isolated", "24 звезды"] {
        assert!(labels.iter().any(|(s, _)| s == name), "{name} {labels:?}");
    }
    assert!(!labels.iter().any(|(s, _)| s == "Активировать"));
    let link = labels
        .iter()
        .find(|(s, _)| s.starts_with("Примеры"))
        .unwrap()
        .1;
    for button in [PointerButton::Secondary, PointerButton::Primary] {
        for pressed in [true, false] {
            modal(&ctx, &mut app, pointer(link, button, pressed));
        }
        assert_eq!(
            app.channel_tools.giveaways.examples_open,
            button == PointerButton::Primary
        );
    }
    let token = *app
        .channel_tools
        .giveaways
        .pending
        .iter()
        .find(|(_, (_, r))| matches!(r, Request::Examples))
        .unwrap()
        .0;
    let mut bot = private_chat(130);
    bot.title = "Example".into();
    bot.bot = true;
    bot.bot_has_main_app = true;
    super::super::receive(
        &mut app,
        KEY.0,
        token,
        Ok(Page::Giveaway(Reply::Examples(vec![bot]))),
    );
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    let labels = modal(&ctx, &mut app, vec![]);
    let close = labels
        .iter()
        .find(|(s, _)| s == "Закрыть")
        .expect("example list footer")
        .1;
    for pressed in [true, false] {
        modal(
            &ctx,
            &mut app,
            pointer(close, PointerButton::Primary, pressed),
        );
    }
    assert!(!app.channel_tools.giveaways.examples_open);
    assert!(is_open(&app));
    assert!(app.channel_tools.giveaways.pending.is_empty());
    assert_eq!(app.selected_chat, Some(KEY.0));
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    // Reopening uses the already loaded bot list. A context click must not
    // select the row. The isolated app has no live Telegram worker.
    for pressed in [true, false] {
        modal(
            &ctx,
            &mut app,
            pointer(link, PointerButton::Primary, pressed),
        );
    }
    assert!(app.channel_tools.giveaways.examples_open);
    assert!(app.channel_tools.giveaways.pending.is_empty());
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    let rows = modal(&ctx, &mut app, vec![]);
    let example = rows
        .iter()
        .find(|(s, _)| s == "Example")
        .expect("example app from Telegram")
        .1;
    for button in [PointerButton::Secondary, PointerButton::Primary] {
        for pressed in [true, false] {
            modal(&ctx, &mut app, pointer(example, button, pressed));
        }
        assert_eq!(is_open(&app), button == PointerButton::Secondary);
        assert_eq!(app.channel_tools.giveaways.examples_open, is_open(&app));
    }
    assert_eq!(app.selected_chat, Some(KEY.0));
}

#[test]
fn receipt_origin_opens_the_prize_post_and_dismisses_the_modal() {
    let (ctx, mut app, prize) = setup(Reward::Stars { count: 24, post: 9 });
    let source = app.histories.entry(prize.channel).or_default();
    source.initialized = true;
    source.messages.push_back(text_message(9));
    let token = send_check(&mut app, prize);
    super::super::receive(
        &mut app,
        KEY.0,
        token,
        Ok(Page::Giveaway(Reply::StarsReceipt("isolated".into()))),
    );
    for _ in 0..3 {
        modal(&ctx, &mut app, vec![]);
    }
    let labels = modal(&ctx, &mut app, vec![]);
    let link = labels
        .iter()
        .find(|(s, _)| s == "Розыгрыш")
        .expect("reason links to original giveaway")
        .1;
    for button in [PointerButton::Secondary, PointerButton::Primary] {
        for pressed in [true, false] {
            modal(&ctx, &mut app, pointer(link, button, pressed));
        }
        let primary = button == PointerButton::Primary;
        assert_eq!(is_open(&app), !primary);
        assert_eq!(
            app.selected_chat,
            Some(if primary { prize.channel } else { KEY.0 })
        );
    }
}
