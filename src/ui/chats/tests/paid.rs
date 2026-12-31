use super::*;
use crate::{
    ayu::settings::ContextMenuVisibility,
    reactions::model::{ReactionCount, ReactionId, ReactionsUpdate},
    telegram::{
        Command, TelegramHandle,
        channel_tools::{Details, Page, Request},
    },
    ui::{channel_tools, emoji_panel::reaction_preview},
};
use egui::{Event, Modifiers, PointerButton, RawInput, vec2};

fn fixture() -> (egui::Context, RAyugramApp, Chat, Message) {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let chat_id = -1_000_000_000_236;
    let mut channel = private_chat(chat_id);
    channel.kind = ChatKind::Channel;
    channel.broadcast = true;
    app.chats.push(channel.clone());
    let mut message = text_message(17);
    message.outgoing = false;
    app.selected_chat = Some(channel.id);
    app.account.id = 25;
    app.ayu.show_channel_reactions = true;
    app.ayu.show_reactions_panel_in_context_menu = ContextMenuVisibility::Visible;
    let (worker, mut rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    channel_tools::ensure_details(&mut app, &channel);
    let Command::ChannelTools {
        chat,
        token,
        request: Request::Details,
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    let d = Details {
        reactions: Some(grammers_tl_types::enums::ChatReactions::All(
            grammers_tl_types::types::ChatReactionsAll { allow_custom: true },
        )),
        paid_reactions: true,
        reaction_limit: Some(1),
        ..Default::default()
    };
    channel_tools::receive(&mut app, chat, token, Ok(Page::Details(d)));
    (ctx, app, channel, message)
}

#[test]
fn limits_keep_existing_custom_reactions_and_context_prepends_stars() {
    let (_, mut app, channel, mut post) = fixture();
    let heart = ReactionId::Emoji("❤".into());
    app.favorite_reaction = Some(heart.clone());
    app.reaction_catalog = vec![ReactionId::Emoji("🔥".into()), heart.clone()];
    let row = reaction_choices(&app, &channel, &post).unwrap();
    assert!(row.1);
    assert_eq!(row.0[0], heart);
    assert_eq!(row.0[1], ReactionId::Paid);
    assert_eq!(
        context_reactions(&app, &channel, &post, Modifiers::NONE)
            .unwrap()
            .0[0],
        ReactionId::Paid
    );
    post.reactions.apply_update(ReactionsUpdate {
        counts: vec![ReactionCount {
            id: ReactionId::CustomEmoji(46),
            count: 4,
            my: false,
            chosen_order: None,
        }],
        ..Default::default()
    });
    assert_eq!(
        context_reactions(&app, &channel, &post, Modifiers::NONE),
        Some((vec![ReactionId::Paid, ReactionId::CustomEmoji(46)], false))
    );
    app.ayu.streamer_mode = true;
    assert_eq!(
        reaction_choices(&app, &channel, &post),
        Some((vec![ReactionId::CustomEmoji(46)], false))
    );
    app.ayu.streamer_mode = false;
    channel_tools::invalidate_details(&mut app, channel.id);
    assert!(
        reaction_choices(&app, &channel, &post)
            .is_none_or(|(ids, _)| !ids.contains(&ReactionId::Paid))
    );
}

#[test]
fn right_click_on_a_paid_chip_is_preview_only_left_is_quick() {
    let (ctx, app, channel, mut post) = fixture();
    post.reactions.apply_update(ReactionsUpdate {
        counts: vec![ReactionCount {
            id: ReactionId::Paid,
            count: 415,
            my: false,
            chosen_order: None,
        }],
        ..Default::default()
    });
    let render = |events: Vec<Event>, actions: &mut Vec<MainAction>| {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 600.))),
                events,
                ..Default::default()
            },
            |ui| {
                message_bubble(
                    ui, &app, &channel, &post, false, false, None, false, actions,
                )
            },
        );
        out.textures_delta.clear();
        out
    };
    let mut actions = vec![];
    render(vec![], &mut actions);
    let out = render(vec![], &mut actions);
    let pos = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "415" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .expect("Stars amount");
    for button in [PointerButton::Primary, PointerButton::Secondary] {
        actions.clear();
        for pressed in [true, false] {
            render(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                &mut actions,
            );
        }
        assert_eq!(
            actions
                .iter()
                .filter(|a| matches!(a,MainAction::QuickStar(chat,17) if *chat==channel.id))
                .count(),
            usize::from(button == PointerButton::Primary)
        );
        assert_eq!(actions.iter().filter(|a|matches!(a,MainAction::Reaction(chat,17,ReactionId::Paid) if *chat==channel.id)).count(),usize::from(button==PointerButton::Secondary));
        assert_eq!(
            reaction_preview::claimed(&ctx, channel.id, 17),
            button == PointerButton::Secondary
        );
    }
}
