use super::details::{Dialog, body};
use super::*;
use crate::ui::chats::tests::{private_chat, text_message};
use grammers_tl_types::{
    enums::payments::GiveawayInfo as Info,
    types::payments::{GiveawayInfo as Live, GiveawayInfoResults as End},
};

fn sample() -> (egui::Context, App, Giveaway) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let a = data::channel_id(15).unwrap();
    let b = data::channel_id(16).unwrap();
    for (id, title, kind) in [
        (a, "Source", ChatKind::Channel),
        (b, "Community for tests", ChatKind::Group),
    ] {
        let mut chat = private_chat(id);
        chat.title = title.to_owned();
        chat.kind = kind;
        chat.broadcast = kind == ChatKind::Channel;
        app.chats.push(chat);
    }
    app.selected_chat = Some(a);
    let g = Giveaway {
        channels: vec![a, b],
        only_new: false,
        countries: vec![],
        quantity: 1,
        months: 12,
        extra: "Bonus".to_owned(),
        until: 1800000000,
        stars: 0,
        results: None,
    };
    let mut m = text_message(8);
    m.giveaway = Some(Box::new(g.clone()));
    m.text = g.title();
    m.sender_id = Some(a);
    m.sender = Some("Source".into());
    m.views = Some(50);
    m.formatted = crate::text::entities::TextWithEntities::plain(&m.text);
    let h = app.histories.entry(a).or_default();
    h.initialized = true;
    h.messages.push_back(m);
    (ctx, app, g)
}

#[test]
fn selected_giveaway_uses_only_original_text_for_copy_and_translation() {
    use super::super::selection;
    use crate::ui::translation;

    let (ctx, mut app, g) = sample();
    app.settings.translation.button = true;
    app.settings.translation.skip.clear();
    let chat = g.channels[0];
    let title = g.title();
    let m = &app.histories[&chat].messages[0];
    assert!(!title.is_empty());
    assert!(!translation::offer_message(&app, chat, m));
    assert!(!translation::tracker::candidate(m, true));
    let copy = |app: &App| {
        let input = egui::RawInput {
            events: vec![egui::Event::Copy],
            ..Default::default()
        };
        let mut frame = ctx.run_ui(input, |ui| selection::sync(ui, app));
        frame.textures_delta.clear();
        frame
            .platform_output
            .commands
            .into_iter()
            .find_map(|cmd| match cmd {
                egui::OutputCommand::CopyText(value) => Some(value),
                _ => None,
            })
    };
    selection::toggle(&ctx, chat, &[8]);
    let rights = |app: &App| selection::rights(app, &app.chats[0], &selection::ids(&ctx, chat));
    assert!(!rights(&app).copy);
    assert_eq!(copy(&app), None);
    app.histories
        .get_mut(&chat)
        .unwrap()
        .messages
        .push_back(text_message(9));
    selection::toggle(&ctx, chat, &[9]);
    assert!(rights(&app).copy);
    let text = copy(&app).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains(": Hi") && !text.contains(&title));
    app.ayu.streamer_mode = true;
    assert!(!rights(&app).copy);
    assert_eq!(copy(&app), None);
}

fn live() -> Live {
    Live {
        participating: false,
        preparing_results: false,
        start_date: 1790000000,
        admin_disallowed_chat_id: None,
        joined_too_early_date: None,
        disallowed_country: None,
    }
}
fn ended() -> End {
    End {
        winner: false,
        refunded: false,
        start_date: 1790000000,
        gift_code_slug: None,
        stars_prize: None,
        finish_date: 1800000000,
        winners_count: 1,
        activated_count: None,
    }
}

#[test]
fn eligibility_uses_server_rules_in_desktop_order() {
    let (_, app, g) = sample();
    let read = |entry: Live| body(&app, &g, g.channels[0], &Info::Info(entry)).text;
    let mut r = live();
    assert!(read(r.clone()).contains("участия"));
    r.participating = true;
    assert!(read(r.clone()).contains("Вы участвуете"));
    r.disallowed_country = Some("AU".into());
    assert!(read(r.clone()).contains("страна"));
    r.joined_too_early_date = Some(1780000000);
    assert!(read(r.clone()).contains("начала розыгрыша"));
    r.admin_disallowed_chat_id = Some(16);
    let old = read(r.clone());
    assert!(old.contains("администратором участвующей группы (**Community for tests**)"));
    assert!(!old.contains("Вы участвуете"));
    r.preparing_results = true;
    assert_eq!(read(r).split("\n\n").count(), 3);
}

#[test]
fn refund_finished_star_and_code_are_distinct() {
    let (_, app, g) = sample();
    let read = |entry: End| body(&app, &g, g.channels[0], &Info::Results(entry));
    let mut r = ended();
    assert!(!read(r.clone()).summary.unwrap().1);
    r.refunded = true;
    let refund = read(r.clone());
    assert!(refund.refund.is_some() && refund.summary.is_none());
    r.refunded = false;
    r.winner = true;
    r.stars_prize = Some(31);
    assert!(read(r.clone()).summary.unwrap().0.contains("31 звезда"));
    r.stars_prize = None;
    r.gift_code_slug = Some("private_code".into());
    let result = read(r);
    assert!(result.summary.as_ref().unwrap().1);
    assert!(
        !result.summary.unwrap().0.contains("private_code")
            && !result.text.contains("private_code")
    );
}

#[test]
fn giveaway_response_does_not_follow_the_user_to_another_chat() {
    let (_, mut app, g) = sample();
    let key = (g.channels[0], 8);
    request(&mut app, key, Request::Info(key.1));
    let token = app.channel_tools.giveaways.selected.unwrap().1;
    request(&mut app, key, Request::Info(key.1));
    assert_eq!(app.channel_tools.giveaways.pending.len(), 1);
    app.selected_chat = Some(g.channels[1]);
    receive(
        &mut app,
        key.0,
        token,
        Ok(Page::Giveaway(Reply::Info(Info::Info(live())))),
    );
    assert!(!is_open(&app));
    assert!(app.channel_tools.giveaways.pending.is_empty());
}

fn pointer(pos: Pos2, btn: egui::PointerButton, pressed: bool) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: btn,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn details_and_chips_use_the_channel_color_and_the_outgoing_reply_palette() {
    use crate::model::PeerNameColor;
    let (_ctx, mut app, g) = sample();
    let id = g.channels[0];
    app.chats
        .iter_mut()
        .find(|c| c.id == id)
        .unwrap()
        .name_color = Some(PeerNameColor::Collectible {
        light: 0x09bedd,
        dark: None,
    });
    let chat = peer(&app, id).unwrap();
    let mut post = app.histories[&id].messages[0].clone();
    let cyan = Color32::from_rgb(0x09, 0xbe, 0xdd);
    for selected in [true, false] {
        assert_eq!(button_ink(&app, chat, &post, false, selected), cyan);
        assert_eq!(
            reply_ink(&app, id, chat.name_color.as_ref(), false, selected),
            cyan
        );
    }
    post.sender_name_color = Some(PeerNameColor::Palette(0));
    assert_eq!(
        button_ink(&app, chat, &post, false, true),
        color("historyPeer1NameFgSelected")
    );
    assert_eq!(
        button_ink(&app, chat, &post, true, false),
        color("msgOutReplyBarColor")
    );
    assert_eq!(
        button_ink(&app, chat, &post, true, true),
        color("msgOutReplyBarSelColor")
    );
    assert_eq!(fill(&app, cyan, None).a(), 30);
    app.ayu.simple_quotes_and_replies = true;
    assert_eq!(fill(&app, cyan, None), Color32::TRANSPARENT);
}

#[test]
fn windows_card_and_context_menu_use_pixel_advances() {
    let (ctx, app, g) = sample();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let card = Card::layout(ui, &app, &g, WIDTH, 13., color("windowActiveTextFg"));
        let (_, line) = card
            .lines
            .iter()
            .find(|(_, t)| t.text().contains("присоединился"))
            .unwrap();
        let first = line.rows[0]
            .glyphs
            .iter()
            .map(|g| g.chr)
            .collect::<String>();
        assert_eq!(first.trim_end(), "Все, кто присоединился к");
        assert_eq!(line.rows.len(), 2);
        let (_, response) = ui.allocate_exact_size(vec2(292., 180.), egui::Sense::click());
        let natural =
            super::super::context_layout::natural(&response, ["Копировать ссылку на сообщение"]);
        assert_eq!(natural, 286.);
    });
    output.textures_delta.clear();
}

#[test]
fn actual_giveaway_clicks_open_profile_or_request_details_and_secondary_never_pays() {
    let (ctx, app, g) = sample();
    let chat = &app.chats[0];
    let message = app.message(chat.id, 8).unwrap();
    let mut controls = Vec::new();
    let mut frame = |events: Vec<egui::Event>| {
        let mut actions = vec![];
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(620., 780.))),
                events,
                ..Default::default()
            },
            |ui| {
                let card = Card::layout(ui, &app, &g, WIDTH, 13., color("windowActiveTextFg"));
                assert_eq!(card.chips.len(), 2);
                assert!(card.chips[1].rect.top() >= card.chips[0].rect.bottom() + 8.);
                let shift = vec2(ui.next_widget_position().x - 11., 20.);
                controls = vec![
                    card.chips[0].rect.center() + shift,
                    card.chips[1].rect.center() + shift,
                    card.button.center() + shift,
                ];
                card.show(
                    ui,
                    &app,
                    chat,
                    message,
                    &g,
                    20.,
                    &Default::default(),
                    &mut actions,
                );
            },
        );
        output.textures_delta.clear();
        (controls.clone(), actions)
    };
    let (positions, _) = frame(vec![]);
    for (i, pos) in positions.into_iter().enumerate() {
        for btn in [egui::PointerButton::Secondary, egui::PointerButton::Primary] {
            frame(pointer(pos, btn, true));
            let (_, actions) = frame(pointer(pos, btn, false));
            let results = actions
                .iter()
                .filter(|a| !matches!(a, MainAction::Giveaway(_, Request::Picture(_))))
                .collect::<Vec<_>>();
            if btn == egui::PointerButton::Secondary {
                assert!(results.is_empty());
                continue;
            }
            assert_eq!(results.len(), 1);
            if i == 2 {
                assert!(matches!(
                    results[0],
                    MainAction::Giveaway((_, 8), Request::Info(8))
                ))
            } else {
                assert!(
                    matches!(results[0],MainAction::OpenReactionProfile(id) if *id==g.channels[i])
                )
            }
        }
    }
}

#[test]
fn view_prize_never_activates_until_the_separate_use_button() {
    let (ctx, mut app, g) = sample();
    let key = (g.channels[0], 8);
    let mut r = ended();
    r.winner = true;
    r.gift_code_slug = Some("private_code".into());
    app.channel_tools.giveaways.dialog = Some(Dialog {
        key,
        origin: details::Origin::Post(None, Info::Results(r)),
        gift: None,
        error: None,
    });
    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> Option<Pos2> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
                events,
                ..Default::default()
            },
            |ui| dialog(ui, app),
        );
        output.textures_delta.clear();
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if matches!(t.galley.text(), "Посмотреть приз" | "Активировать") =>
            {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            _ => None,
        })
    }
    for checking in [true, false] {
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![]);
        }
        let pos = frame(&ctx, &mut app, vec![]).expect("prize button");
        for btn in [egui::PointerButton::Secondary, egui::PointerButton::Primary] {
            for pressed in [true, false] {
                frame(&ctx, &mut app, pointer(pos, btn, pressed));
            }
            if btn == egui::PointerButton::Secondary {
                assert!(!app.channel_tools.giveaways.busy_gift())
            }
        }
        let (&token, (_, req)) = app.channel_tools.giveaways.pending.iter().next().unwrap();
        if checking {
            assert!(matches!(req,Request::Check(v) if v=="private_code"));
            let gift = data::Gift {
                slug: "private_code".into(),
                used: None,
                from: Some((key.0, "Source".into())),
                to: None,
                source: Some(key),
                giveaway: true,
                days: 360,
                date: 1800000000,
            };
            receive(
                &mut app,
                key.0,
                token,
                Ok(Page::Giveaway(Reply::Gift(gift))),
            );
        } else {
            assert!(matches!(req,Request::Apply(v) if v=="private_code"));
            receive(&mut app, key.0, token, Ok(Page::Giveaway(Reply::Applied)));
            assert!(
                app.channel_tools
                    .giveaways
                    .dialog
                    .as_ref()
                    .unwrap()
                    .gift
                    .as_ref()
                    .unwrap()
                    .used
                    .is_some()
            );
        }
    }
}
