//! Hover reaction strip, separate from the message context menu.
//! history_view_message.cpp and history_view_reactions_button.cpp.
use super::*;
use crate::reactions::model::ReactionId;
use crate::telegram::settings_security::labels::tr;
use egui::{Id, Ui, pos2, vec2};
use std::time::Duration;
const SIZE: Vec2 = vec2(36., 32.);
const STEP: f32 = 28.;
const MAX_ADDED: f32 = 100.;
const SHOW: f64 = 0.300;
const HIDE: f64 = 0.300;
const EXPAND: f64 = 0.025;

#[derive(Clone, Copy)]
struct Target {
    message: i32,
    center: Pos2,
    bubble: Rect,
}
#[derive(Clone, Copy)]
struct State {
    target: Target,
    last: Pos2,
    scheduled: Option<f64>,
    visible: bool,
    until: f64,
    over: Option<f64>,
    expanded: bool,
    up: bool,
    scroll: f32,
    max_scroll: f32,
    rect: Rect,
    pressed: Option<usize>,
    menu: Option<usize>,
    seen: bool,
}
impl State {
    fn new(target: Target, p: Pos2) -> Self {
        Self {
            target,
            last: p,
            scheduled: None,
            visible: false,
            until: 0.,
            over: None,
            expanded: false,
            up: true,
            scroll: 0.,
            max_scroll: 0.,
            rect: Rect::NOTHING,
            pressed: None,
            menu: None,
            seen: true,
        }
    }
    fn geometry(&mut self, n: usize, bounds: Rect, progress: f32) {
        let mut center = self.target.center;
        let edge = bounds.width().min(44.) * 0.5;
        center.x = center.x.clamp(bounds.left() + edge, bounds.right() - edge);
        let mut rect = Rect::from_center_size(center, SIZE);
        let extra = if n > 1 {
            STEP * (n - 1) as f32 + 4.
        } else {
            0.
        };
        let added = extra.min(MAX_ADDED);
        self.max_scroll = extra - added;
        self.scroll = self.scroll.clamp(0., self.max_scroll);
        if !self.expanded && progress == 0. {
            self.up = rect.top() - 8. - added >= bounds.top()
                || rect.bottom() + 8. + added > bounds.bottom();
        }
        if self.up {
            rect.min.y -= added * progress;
        } else {
            rect.max.y += added * progress;
        }
        self.rect = rect;
    }
    fn scroll(&mut self, delta: f32) {
        self.scroll = (self.scroll
            + delta.clamp(-2. * STEP, 2. * STEP) * if self.up { 1. } else { -1. })
        .clamp(0., self.max_scroll)
    }
    fn index(&self, p: Pos2, len: usize) -> usize {
        let from_edge = if self.up {
            self.rect.bottom() - p.y
        } else {
            p.y - self.rect.top()
        };
        (((from_edge + self.scroll - 2.) / STEP) as usize).min(len.saturating_sub(1))
    }
}
fn key(ctx: &egui::Context, chat: i64) -> Id {
    Id::unique(("reaction-corner", ctx.viewport_id(), chat))
}
pub(super) fn over_button(ctx: &egui::Context, chat: i64) -> bool {
    let id = key(ctx, chat);
    let p = ctx.pointer_hover_pos();
    ctx.data(|d| {
        d.get_temp::<State>(id)
            .is_some_and(|s| s.visible && p.is_some_and(|p| s.rect.contains(p)))
    })
}

pub(super) fn start(ui: &Ui, app: &RAyugramApp, chat: &Chat) {
    let key = key(ui.ctx(), chat.id);
    if !app.appearance.corner_reaction
        || app.show_settings
        || app.extras.rendering_shot
        || !selection::ids(ui.ctx(), chat.id).is_empty()
        || ui.input(|i| i.pointer.is_decidedly_dragging())
    {
        ui.data_mut(|d| d.remove::<State>(key));
        return;
    }
    let Some(mut state) = ui.data(|d| d.get_temp::<State>(key)) else {
        return;
    };
    state.seen = false;
    if state.expanded
        && state.max_scroll > 0.
        && state.menu.is_none()
        && ui.rect_contains_pointer(state.rect.expand2(vec2(4., 8.)))
    {
        ui.input_mut(|input| {
            for e in &input.events {
                if let egui::Event::MouseWheel { delta, unit, .. } = e
                    && delta.y.abs() > delta.x.abs()
                {
                    let wheel = if *unit == egui::MouseWheelUnit::Point {
                        delta.y
                    } else {
                        delta.y * STEP
                    };
                    state.scroll(wheel);
                }
            }
            input.smooth_scroll_delta.y = 0.;
        });
    }
    ui.data_mut(|d| d.insert_temp(key, state));
}

pub(super) fn register(
    ui: &Ui,
    app: &RAyugramApp,
    chat: &Chat,
    message: &Message,
    bubble: Rect,
    on_left: bool,
) {
    if !app.appearance.corner_reaction
        || app.show_settings
        || app.extras.rendering_shot
        || message.local_deleted
        || message.is_service
        || message.id <= 0
        || !ui.is_rect_visible(bubble)
        || ui.input(|input| input.pointer.is_decidedly_dragging())
    {
        return;
    }
    let id = key(ui.ctx(), chat.id);
    let mut previous = ui.data(|d| d.get_temp::<State>(id));
    let own = previous.as_mut().filter(|s| s.target.message == message.id);
    let inside = ui.rect_contains_pointer(bubble);
    if own.is_none() && !inside {
        return;
    }
    let x = if on_left {
        bubble.left() - 7.
    } else if show_right_action(app, chat, message) {
        bubble.right()
    } else {
        bubble.right() + 7.
    };
    let target = Target {
        message: message.id,
        bubble,
        center: pos2(x, bubble.bottom() - 9.),
    };
    if let Some(old) = own {
        old.target = target;
        old.seen = true;
        ui.data_mut(|d| d.insert_temp(id, *old));
    } else if !egui::Popup::is_any_open(ui.ctx())
        && let Some(p) = ui.ctx().pointer_hover_pos()
        && !previous
            .is_some_and(|s| s.menu.is_some() || (s.visible && s.rect.expand(10.).contains(p)))
    {
        ui.data_mut(|d| d.insert_temp(id, State::new(target, p)));
    }
}

pub(super) fn paint(
    ui: &mut Ui,
    app: &RAyugramApp,
    chat: &Chat,
    bounds: Rect,
    actions: &mut Vec<MainAction>,
) {
    let id = key(ui.ctx(), chat.id);
    let Some(mut state) = ui.data_mut(|d| {
        let value = d.get_temp::<State>(id);
        d.remove::<State>(id);
        value
    }) else {
        return;
    };
    if !state.seen
        || !bounds.is_positive()
        || !app.appearance.corner_reaction
        || (egui::Popup::is_any_open(ui.ctx()) && state.menu.is_none())
    {
        return;
    }
    let now = ui.input(|i| i.time);
    let p = ui
        .ctx()
        .pointer_hover_pos()
        .filter(|p| bounds.contains(*p))
        .unwrap_or(Pos2::ZERO);
    let inside = state.target.bubble.contains(p) && ui.rect_contains_pointer(state.target.bubble);
    if !state.visible {
        if !inside {
            return;
        }
        // The upstream manager starts its timer on motion, not on a row becoming
        // visible beneath a stationary pointer during a scroll.
        if p != state.last {
            state.last = p;
            state.scheduled = Some(now + SHOW);
        }
        if state.scheduled.is_none_or(|t| now < t) {
            if let Some(t) = state.scheduled {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(t - now));
            }
            ui.data_mut(|d| d.insert_temp(id, state));
            return;
        }
        state.visible = true;
    }
    let Some(msg) = app.message(chat.id, state.target.message) else {
        return;
    };
    let Some((choices, _)) = reaction_choices(app, chat, msg) else {
        return;
    };
    state.geometry(choices.len(), bounds, if state.expanded { 1. } else { 0. });
    let active = state.rect.expand(10.).contains(p);
    if inside || active || state.menu.is_some() {
        state.until = now + HIDE;
    } else if state.expanded || now >= state.until {
        return;
    } else {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(state.until - now));
    }
    if state.rect.contains(p) || state.expanded && active || state.menu.is_some() {
        let due = *state.over.get_or_insert(now + EXPAND);
        if now >= due {
            state.expanded = true;
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(due - now));
        }
    } else {
        state.over = None;
        state.expanded = false;
        state.scroll = 0.;
    }
    let key = id.with(msg.id);
    let animate = crate::ui::power::effective(ui.ctx()).interface;
    let motion = |part: u8, target: bool, duration: f32| {
        if animate {
            ui.ctx()
                .animate_bool_with_time(key.with(part), target, duration)
        } else {
            if target { 1. } else { 0. }
        }
    };
    let expand = motion(0, state.expanded, if state.expanded { 0.3 } else { 0.25 });
    let scale = (2. + motion(1, active || state.menu.is_some(), 0.15)) / 3.;
    state.geometry(choices.len(), bounds, expand);
    let rect = state.rect;
    let paint_rect = Rect::from_center_size(rect.center(), rect.size() * scale);
    let painter = ui.painter().with_clip_rect(bounds);
    painter.rect_filled(paint_rect.expand(1.), 18., Color32::from_black_alpha(32));
    painter.rect_filled(paint_rect, 16. * scale, palette_color("emojiPanBg"));
    let response = ui
        .interact(rect.intersect(bounds), key, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let index = state.index(p, choices.len());
    let leading = if state.up { -1. } else { 1. };
    let edge = if state.up {
        rect.center_bottom()
    } else {
        rect.center_top()
    };
    let mut icons = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    icons.shrink_clip_rect(paint_rect.intersect(bounds));
    for (i, item) in choices.iter().enumerate() {
        if i > 0 && expand <= 0. {
            break;
        }
        let center = edge + vec2(0., leading * (16. + i as f32 * STEP - state.scroll));
        let side = if response.hovered() && i == index {
            26.
        } else {
            22.
        };
        let icon = Rect::from_center_size(center, Vec2::splat(side * scale));
        if !icons.is_rect_visible(icon) {
            continue;
        }
        match item {
            ReactionId::Emoji(s) => {
                if let Some(entry) = crate::ui::emoji_panel::emoji::find(s) {
                    crate::ui::emoji_panel::emoji::paint_emoji(
                        icons.painter(),
                        entry.index,
                        icon,
                        Color32::WHITE,
                    );
                }
            }
            ReactionId::CustomEmoji(doc) => {
                actions.push(MainAction::VisibleInlineEmoji(*doc));
                app.emoji_panel.media.paint_inline_preview(
                    &icons,
                    *doc,
                    icon,
                    crate::ui::power::effective(ui.ctx()).emoji_reactions,
                    palette_color("windowFg"),
                );
            }
            ReactionId::Paid => crate::ui::settings_store::affiliate_star(&icons,icon),
        }
    }
    if response.is_pointer_button_down_on() && state.pressed.is_none() {
        state.pressed = Some(index);
    }
    if response.clicked() && state.pressed == Some(index) {
        actions.push(MainAction::Reaction(
            chat.id,
            msg.id,
            choices[index].clone(),
        ));
        return;
    }
    let can_favorite = |id: &ReactionId| {
        !as_tags(chat, msg)
            && app.favorite_reaction.as_ref() != Some(id)
            && !matches!(id, ReactionId::Paid)
            && (app.account.premium || !matches!(id, ReactionId::CustomEmoji(_)))
    };
    if response.secondary_clicked() && can_favorite(&choices[index]) {
        state.menu = Some(index);
    }
    if !ui.input(|i| i.pointer.any_down()) {
        state.pressed = None;
    }
    if let Some(n) = state.menu
        && let Some(choice) = choices.get(n).filter(|c| can_favorite(c))
    {
        let shown = egui::Popup::context_menu(&response)
            .frame(popup_frame())
            .show(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if message_menu_item(
                    ui,
                    "favorite",
                    tr("lng_context_set_as_quick", "Сделать быстрой реакцией"),
                ) {
                    actions.push(MainAction::MakeFavorite(choice.clone()));
                    ui.close();
                }
            });
        if shown.is_none() {
            return;
        }
    } else {
        state.menu = None;
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expanding_uses_free_space_and_wheel_is_limited_to_two_items() {
        let p = pos2(80., 40.);
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 300.));
        let mut s = State::new(
            Target {
                message: 1,
                bubble: bounds,
                center: p,
            },
            p,
        );
        s.geometry(8, bounds, 0.);
        assert!(!s.up);
        s.geometry(8, bounds, 1.);
        assert_eq!(s.rect.height(), 132.);
        s.scroll(-120.);
        assert_eq!(s.index(p, 8), 2);
        s.target.center = pos2(340., 260.);
        s.geometry(8, bounds, 0.);
        assert!(s.up);
        s.scroll(120.);
        assert_eq!(s.scroll, 100.);
    }
    #[test]
    fn motion_delay_expansion_and_left_release_work_without_a_server() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::app::test_dialog(42);
        chat.kind = ChatKind::Private;
        let msg = super::super::tests::text_message(12);
        app.histories
            .entry(chat.id)
            .or_default()
            .messages
            .push_back(msg.clone());
        app.reaction_catalog = vec![
            ReactionId::Emoji("❤".into()),
            ReactionId::Emoji("👍".into()),
        ];
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(480., 360.));
        let bubble = Rect::from_min_size(pos2(50., 100.), vec2(200., 74.));
        let id = key(&ctx, chat.id).with(msg.id);
        let frame = |app: &RAyugramApp, time, events| {
            let mut a = Vec::new();
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(bounds),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    start(ui, app, &chat);
                    register(ui, app, &chat, &msg, bubble, false);
                    paint(ui, app, &chat, bounds, &mut a);
                },
            );
            output.textures_delta.clear();
            a
        };
        frame(&app, 0., vec![]);
        frame(&app, 0.1, vec![Event::PointerMoved(bubble.center())]);
        frame(
            &app,
            0.2,
            vec![Event::PointerMoved(bubble.center() + vec2(8., 0.))],
        );
        frame(&app, 0.4, vec![]);
        assert!(ctx.read_response(id).is_none());
        frame(&app, 0.55, vec![]);
        let p = ctx.read_response(id).unwrap().rect.center();
        assert_eq!(p, pos2(257., 165.));
        frame(&app, 0.6, vec![Event::PointerMoved(p)]);
        frame(&app, 0.7, vec![]);
        frame(&app, 1.1, vec![]);
        let second = p - vec2(0., 28.);
        let event = |pressed| Event::PointerButton {
            pos: second,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&app, 1.2, vec![Event::PointerMoved(second), event(true)]);
        let actions = frame(&app, 1.25, vec![event(false)]);
        assert!(
            matches!(actions.last(),Some(MainAction::Reaction(42,12,ReactionId::Emoji(id))) if id=="👍")
        );
        app.appearance.corner_reaction = false;
        frame(&app, 1.4, vec![Event::PointerMoved(bubble.center())]);
        // read_response also checks the preceding pass.
        frame(&app, 1.5, vec![]);
        assert!(ctx.read_response(id).is_none());
    }
}
