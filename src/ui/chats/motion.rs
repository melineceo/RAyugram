//! The compose field and the history share an egui context. Keep geometry only,
//! scoped to the originating account, chat and topic. Never animate a replay.
use crate::{app::RAyugramApp, ui::power};
use eframe::egui::{self, Id, Pos2, Rect, vec2};
use std::time::{Duration, Instant};

const REVEAL: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
struct Origin {
    account: i64,
    generation: u64,
    chat: i64,
    topic: Option<i32>,
    position: Pos2,
    at: Instant,
}

fn origin_id() -> Id {
    Id::unique("compose-animation-origin")
}
fn reveal_id() -> Id {
    Id::unique("compose-animation-target")
}

pub(super) fn prepare(app: &RAyugramApp, chat: i64, position: Pos2) {
    let ctx = &app.context;
    let prefs = power::effective(ctx);
    if !prefs.interface || !prefs.chat_effects {
        return;
    }
    let origin = Origin {
        account: app.account.id,
        generation: app.auth_generation,
        chat,
        topic: app.composer_topic(chat),
        position: position + vec2(-6., 9.),
        at: Instant::now(),
    };
    ctx.data_mut(|d| d.insert_temp(origin_id(), origin));
}

pub(crate) fn sent(app: &RAyugramApp, chat: i64, message: i32) {
    let ctx = &app.context;
    let Some(mut origin) = ctx.data_mut(|d| {
        let origin = d.get_temp::<Origin>(origin_id());
        d.remove::<Origin>(origin_id());
        origin
    }) else {
        return;
    };
    if app.selected_chat != Some(chat)
        || origin.chat != chat
        || origin.account != app.account.id
        || origin.generation != app.auth_generation
        || app.composer_topic(chat) != origin.topic
        || origin.at.elapsed() > Duration::from_secs(5)
    {
        return;
    }
    origin.at = Instant::now();
    ctx.data_mut(|d| d.insert_temp(reveal_id(), (message, origin)));
    ctx.request_repaint();
}

fn position(rect: Rect, from: Pos2, elapsed: Duration) -> Rect {
    let t = (1. - elapsed.as_secs_f32() / REVEAL.as_secs_f32())
        .clamp(0., 1.)
        .powi(5);
    let delta = from - rect.min;
    rect.translate(vec2(delta.x * t.powi(5), delta.y * t))
}

pub(super) fn sending(ui: &egui::Ui, app: &RAyugramApp, chat: i64, id: i32, rect: Rect) -> Rect {
    let ctx = ui.ctx();
    let Some((msg, origin)) = ctx.data(|d| d.get_temp::<(i32, Origin)>(reveal_id())) else {
        return rect;
    };
    let elapsed = origin.at.elapsed();
    if elapsed >= REVEAL {
        ctx.data_mut(|d| d.remove::<(i32, Origin)>(reveal_id()));
        return rect;
    }
    if id != msg
        || origin.chat != chat
        || app.account.id != origin.account
        || origin.generation != app.auth_generation
        || app.composer_topic(chat) != origin.topic
        || !ui.is_rect_visible(rect)
    {
        return rect;
    }
    let prefs = power::effective(ctx);
    if !prefs.chat_effects || !prefs.interface {
        return rect;
    }
    ctx.request_repaint();
    position(rect, origin.position, elapsed)
}

#[test]
fn power_effect_only_animates_a_matching_sent_message_and_never_the_history() {
    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    app.selected_chat = Some(55);
    app.account.id = 10;
    let point = egui::pos2(150., 600.);
    let rect = Rect::from_min_size(egui::pos2(600., 400.), vec2(200., 60.));
    assert_eq!(position(rect, point, Duration::ZERO).min, point);
    assert_eq!(position(rect, point, REVEAL), rect);
    let target = || ctx.data(|d| d.get_temp::<(i32, Origin)>(reveal_id()));
    app.power.sync(
        &ctx,
        power::Preferences {
            automatic: false,
            chat_effects: false,
            ..Default::default()
        },
    );
    prepare(&app, 55, point);
    sent(&app, 55, 100);
    assert!(target().is_none());
    app.power.sync(
        &ctx,
        power::Preferences {
            automatic: false,
            ..Default::default()
        },
    );
    prepare(&app, 55, point);
    app.auth_generation += 1;
    sent(&app, 55, 101);
    assert!(target().is_none());
    prepare(&app, 55, point);
    sent(&app, 55, 102);
    assert_eq!(target().unwrap().0, 102);
    assert_eq!(target().unwrap().1.position, point + vec2(-6., 9.));
    sent(&app, 55, 103);
    assert_eq!(target().unwrap().0, 102);
}
