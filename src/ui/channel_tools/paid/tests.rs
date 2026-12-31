use super::*;

#[test]
fn slider_uses_the_steps_from_the_paid_reaction_box() {
    for max in [2, 40, 41, 300, 301, 600, 601, 1900, 1901, 10000, 10001] {
        for n in 1..=max {
            assert_eq!(view::value(max, view::ratio(max, n)), n);
        }
    }
    assert_eq!(view::value(10000, 0.5), 550);
}

use crate::{
    model::ChatKind,
    reactions::model::{ReactionCount, ReactionsUpdate, ToggleOutcome},
    telegram::{
        TelegramHandle,
        channel_tools::{Details, paid::Sender},
    },
    ui::chats::tests::{private_chat, text_message},
};
use egui::{Event, Modifiers, PointerButton};

const POST: Key = (-1_000_000_000_311, 8);
fn options() -> Box<Options> {
    Box::new(Options {
        maximum: 10_000,
        balance: "159".into(),
        available: 159,
        default: 0,
        send_as: vec![Sender {
            id: 11,
            privacy: Privacy::Default,
            premium_required: false,
        }],
        people: vec![],
        latest: None,
    })
}

fn setup() -> (
    egui::Context,
    App,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
) {
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    let (worker, rx) = TelegramHandle::capture();
    app.worker = Some(worker);
    app.account.id = 11;
    app.auth_generation = 8;
    app.account.name = "Owner".into();
    let mut chat = private_chat(POST.0);
    chat.title = "Source".into();
    chat.kind = ChatKind::Channel;
    chat.broadcast = true;
    app.chats.push(chat);
    app.selected_chat = Some(POST.0);
    app.channel_tools.detail_chat = Some(POST.0);
    app.channel_tools.details = Some(Details {
        paid_reactions: true,
        ..Default::default()
    });
    app.histories
        .entry(POST.0)
        .or_default()
        .messages
        .push_back(text_message(POST.1));
    (ctx, app, rx)
}

fn open_box(app: &mut App, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) {
    app.toggle_reaction(POST.0, POST.1, ReactionId::Paid);
    let Command::ChannelTools {
        chat,
        token,
        request: Tool::Paid(r),
    } = rx.try_recv().expect("read request")
    else {
        panic!("regular reactions should never handle Stars")
    };
    assert_eq!(
        (r.account, r.generation, chat, r.message),
        (11, 8, POST.0, POST.1)
    );
    assert!(matches!(r.action,Action::Prepare{source,..} if source==POST.0));
    receive(app, chat, token, Ok(Page::Paid(Reply::Options(options()))));
    assert!(app.channel_tools.paid.dialog.is_some());
}

#[test]
fn read_only_open_close_and_late_responses_do_not_deliver() {
    let (_, mut app, mut rx) = setup();
    open(&mut app, POST, true);
    assert!(rx.try_recv().is_err(), "no chip to quickly add a star");
    app.channel_tools.details.as_mut().unwrap().paid_reactions = false;
    app.toggle_reaction(POST.0, POST.1, ReactionId::Paid);
    assert!(rx.try_recv().is_err());
    app.channel_tools.details.as_mut().unwrap().paid_reactions = true;
    open_box(&mut app, &mut rx);
    let mut box_ = app.channel_tools.paid.dialog.take().unwrap();
    box_.amount = 550;
    box_.moved = true;
    assert!(box_.submit(&mut app, 0, false));
    assert_eq!(app.channel_tools.paid.reserved(), 0);
    tick(&mut app, Instant::now() + UNDO);
    assert!(rx.try_recv().is_err());
    open(&mut app, POST, false);
    let token = app.channel_tools.paid.loading.as_ref().unwrap().token;
    app.auth_generation += 1;
    receive(
        &mut app,
        POST.0,
        token,
        Ok(Page::Paid(Reply::Options(options()))),
    );
    assert!(!app.channel_tools.paid.active());
}

#[test]
fn privacy_only_never_charges_and_batches_are_scoped_to_post_and_generation() {
    let (_, mut app, mut rx) = setup();
    let mut d = Chooser::new(&app, POST, options());
    d.shown = 11;
    assert!(d.submit(&mut app, 0, false));
    tick(&mut app, Instant::now() + UNDO);
    assert!(
        matches!(rx.try_recv(),Ok(Command::ChannelTools{chat,request:Tool::Paid(Request{action:Action::Deliver{count:0,privacy:Some(Privacy::Default)},..}),..}) if chat==POST.0)
    );
    assert_eq!(app.channel_tools.paid.reserved(), 0);
    assert!(d.submit(&mut app, 9, false));
    app.auth_generation += 1;
    tick(&mut app, Instant::now() + UNDO);
    assert!(app.channel_tools.paid.pending.is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn switching_session_before_next_frame_never_carries_over_stars_or_the_sender() {
    let (_, mut app, mut rx) = setup();
    let mut old = Chooser::new(&app, POST, options());
    old.shown = 11;
    assert!(old.submit(&mut app, 12, false));
    app.auth_generation += 1;
    assert!(old.submit(&mut app, 5, false));
    let mut current = Chooser::new(&app, POST, options());
    assert!(current.submit(&mut app, 1, true));
    assert_eq!(app.channel_tools.paid.planned(POST), 1);
    tick(&mut app, Instant::now() + UNDO);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::ChannelTools {
            request: Tool::Paid(Request {
                generation: 9,
                action: Action::Deliver {
                    count: 1,
                    privacy: None,
                },
                ..
            }),
            ..
        })
    ));
    while let Ok(cmd) = rx.try_recv() {
        assert!(!matches!(cmd, Command::ChannelTools { .. }))
    }
}

#[test]
fn undoable_amount_is_reserved_and_merged_then_sent_exactly_once() {
    let (_, mut app, mut rx) = setup();
    let mut d = Chooser::new(&app, POST, options());
    d.shown = 11;
    assert!(d.submit(&mut app, 7, false));
    assert!(d.submit(&mut app, 1, true));
    assert_eq!(app.channel_tools.paid.planned(POST), 8);
    assert_eq!(d.available(&app), 151);
    assert_eq!(app.channel_tools.paid.pending.len(), 1);
    assert!(matches!(
        app.channel_tools.paid.pending[0].privacy,
        Some(Privacy::Default)
    ));
    let at = app.channel_tools.paid.pending[0].deadline;
    tick(&mut app, at - Duration::from_millis(1));
    assert!(rx.try_recv().is_err());
    app.channel_tools.paid.undo(POST);
    tick(&mut app, at);
    assert_eq!(d.available(&app), 159);
    assert!(rx.try_recv().is_err());
    d.shown = 0;
    assert!(d.submit(&mut app, 3, false));
    let due = app.channel_tools.paid.pending[0].deadline;
    tick(&mut app, due);
    tick(&mut app, due + UNDO);
    assert!(matches!(rx.try_recv(),Ok(Command::ChannelTools{
        chat,request:Tool::Paid(Request{account:11,generation:8,message:8,action:Action::Deliver{count:3,privacy:Some(Privacy::Anonymous)}}),..
    }) if chat==POST.0));
    while let Ok(cmd) = rx.try_recv() {
        assert!(!matches!(cmd, Command::ChannelTools { .. }))
    }
    assert_eq!(app.channel_tools.paid.flights.len(), 1);
}

#[test]
fn payment_does_not_start_on_insufficient_balance() {
    let (_, mut app, mut rx) = setup();
    let mut d = Chooser::new(&app, POST, options());
    assert!(!d.submit(&mut app, 160, false));
    assert!(d.topping_up);
    assert_eq!(app.store_settings.required_stars, Some(160));
    tick(&mut app, Instant::now() + UNDO);
    assert_eq!(app.channel_tools.paid.reserved(), 0);
    assert!(rx.try_recv().is_err());
}

#[test]
fn top_three_are_stable_anonymous_and_increment_only_after_slider_changes() {
    let (_, app, _rx) = setup();
    let mut d = Chooser::new(&app, POST, options());
    let row = |peer_id, count, my| TopReactor {
        peer_id,
        count,
        my,
        top: true,
        anonymous: peer_id.is_none(),
    };
    d.existing = vec![
        row(Some(33), 7, false),
        row(None, 7, false),
        row(Some(44), 3, false),
        row(Some(11), 2, true),
    ];
    assert_eq!(d.top(), [(33, 7, false), (0, 7, false), (44, 3, false)]);
    d.moved = true;
    d.amount = 8;
    assert_eq!(d.top(), [(0, 10, true), (33, 7, false), (0, 7, false)]);
    d.shown = 11;
    assert_eq!(d.top()[0], (11, 10, true));
}

#[test]
fn ordinary_reactions_neither_replace_nor_resend_a_paid_reaction() {
    let mut post = text_message(POST.1);
    let reactions = &mut post.reactions;
    reactions.apply_update(ReactionsUpdate {
        counts: vec![ReactionCount {
            id: ReactionId::Paid,
            count: 17,
            my: true,
            chosen_order: Some(0),
        }],
        ..Default::default()
    });
    let emoji = ReactionId::Emoji("👍".into());
    assert_eq!(
        reactions.toggle(ReactionId::Paid, 1),
        ToggleOutcome::Unchanged
    );
    assert_eq!(reactions.add(emoji.clone(), 1), ToggleOutcome::Added);
    assert_eq!(reactions.chosen(), vec![emoji]);
    assert!(
        reactions
            .counts()
            .iter()
            .any(|c| c.id == ReactionId::Paid && c.count == 17 && c.my)
    );
}

fn draw(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> egui::FullOutput {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 1048.))),
            events,
            ..Default::default()
        },
        |ui| {
            ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 24.), pos2(960., 1048.)));
            dialog(ui, app);
        },
    );
    out.textures_delta.clear();
    out
}
fn at(ctx: &egui::Context, app: &mut App, needle: &str) -> Pos2 {
    draw(ctx, app, vec![]);
    draw(ctx, app, vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("text not displayed: {needle}"))
}
fn click(ctx: &egui::Context, app: &mut App, pos: Pos2, button: PointerButton) {
    draw(ctx, app, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        draw(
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
fn selector_and_undo_by_real_pointer_publish_nothing() {
    let (ctx, mut app, mut rx) = setup();
    open_box(&mut app, &mut rx);
    let title = at(&ctx, &mut app, "Звёздная реакция");
    let middle = title - vec2(0., 43.);
    click(&ctx, &mut app, middle, PointerButton::Secondary);
    assert_eq!(app.channel_tools.paid.dialog.as_ref().unwrap().amount, 1);
    click(&ctx, &mut app, middle, PointerButton::Primary);
    assert_eq!(app.channel_tools.paid.dialog.as_ref().unwrap().amount, 550);
    let y = at(&ctx, &mut app, "Звёздная реакция").y;
    assert!(
        (title.y - y - 72.).abs() < 1.5,
        "before {title:?}, after {y}"
    );
    at(&ctx, &mut app, "Аноним");
    let visible = at(&ctx, &mut app, "Показывать меня");
    click(&ctx, &mut app, visible, PointerButton::Secondary);
    assert_eq!(app.channel_tools.paid.dialog.as_ref().unwrap().shown, 0);
    click(&ctx, &mut app, visible, PointerButton::Primary);
    at(&ctx, &mut app, "Owner");
    let low = pos2(title.x - 150., y - 43.);
    click(&ctx, &mut app, low, PointerButton::Primary);
    assert_eq!(app.channel_tools.paid.dialog.as_ref().unwrap().amount, 1);
    let send = at(&ctx, &mut app, "Отправить");
    click(&ctx, &mut app, send, PointerButton::Secondary);
    assert_eq!(app.channel_tools.paid.reserved(), 0);
    click(&ctx, &mut app, send, PointerButton::Primary);
    assert!(!app.channel_tools.paid.active());
    assert_eq!(app.channel_tools.paid.reserved(), 1);
    let undo = at(&ctx, &mut app, "Отменить");
    click(&ctx, &mut app, undo, PointerButton::Secondary);
    assert_eq!(app.channel_tools.paid.reserved(), 1);
    click(&ctx, &mut app, undo, PointerButton::Primary);
    assert_eq!(app.channel_tools.paid.reserved(), 0);
    tick(&mut app, Instant::now() + UNDO);
    assert!(rx.try_recv().is_err());
}
