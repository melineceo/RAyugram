//! HistoryView::PullToNextChannel. Only a phased, held pull counts.
//! Qt::NoScrollPhase (a mouse wheel) never switches chats.
use super::*;
use crate::telegram::settings_security::labels::tr;
use egui::{Event, Id, MouseWheelSource, MouseWheelUnit, TouchPhase, Ui, pos2, vec2};
use std::time::Duration;
const THRESHOLD: f32 = 96.;
const DWELL: f64 = 0.120;
const CARD: f32 = 110.;
const MAX: f32 = 150.;

fn available(app: &RAyugramApp, current: i64, c: &Chat) -> bool {
    c.id != current
        && c.broadcast
        && c.unread > 0
        && app
            .filter_dialogs
            .get(&c.id)
            .and_then(|d| d.channel_menu)
            .is_none_or(|r| r.joined)
}
fn next_channel(app: &RAyugramApp, current: i64) -> Option<i64> {
    let find = |filter: i32| -> Option<i64> {
        if filter == 0 {
            return app
                .chats
                .iter()
                .find(|c| available(app, current, c))
                .map(|c| c.id);
        }
        let filter = app.filters.iter().find(|f| f.id == filter)?;
        app.chats
            .iter()
            .chain(&app.archived_chats)
            .filter(|c| {
                available(app, current, c)
                    && app
                        .filter_dialogs
                        .get(&c.id)
                        .is_some_and(|d| filter.contains(d))
            })
            .min_by_key(|c| {
                (
                    filter.pinned_index(c.id).unwrap_or(usize::MAX),
                    std::cmp::Reverse(c.timestamp),
                )
            })
            .map(|c| c.id)
    };
    find(app.active_filter_id)
        .or_else(|| {
            app.filters
                .iter()
                .filter(|f| f.id != 0 && f.id != app.active_filter_id)
                .find_map(|f| find(f.id))
        })
        .or_else(|| (app.active_filter_id != 0).then(|| find(0)).flatten())
        .or_else(|| {
            app.archived_chats
                .iter()
                .find(|c| available(app, current, c))
                .map(|c| c.id)
        })
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Channel(i64),
    Topic(i32),
    None,
}
impl Next {
    fn find(app: &RAyugramApp, chat: &Chat, topic: Option<i32>) -> Self {
        if let Some(topic) = topic {
            app.forum
                .topics
                .iter()
                .find(|t| t.id != topic && t.unread > 0)
                .map_or(Self::None, |t| Self::Topic(t.id))
        } else {
            next_channel(app, chat.id).map_or(Self::None, Self::Channel)
        }
    }
    fn valid(self, app: &RAyugramApp, chat: &Chat) -> bool {
        match self {
            Self::Channel(id) => app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .any(|c| c.id == id && available(app, chat.id, c)),
            Self::Topic(id) => app.forum.topics.iter().any(|t| t.id == id && t.unread > 0),
            Self::None => false,
        }
    }
}
#[derive(Default, Clone, Copy, Debug)]
struct Pull {
    accumulated: f32,
    since: Option<f64>,
    peak: f32,
    ready: bool,
}
impl Pull {
    fn offset(self) -> f32 {
        let soft = THRESHOLD * 2.5;
        self.accumulated.min(soft) / 2.5 + (self.accumulated - soft).max(0.) / 20.
    }
    fn update(&mut self, delta: f32, now: f64) {
        self.accumulated =
            (self.accumulated + delta).clamp(0., THRESHOLD * 2.5 + (MAX - THRESHOLD) * 20.);
        let offset = self.offset();
        let floor = THRESHOLD * 0.95;
        if self.ready {
            self.peak = self.peak.max(offset);
            if offset < self.peak - (self.peak - floor) / 1.5 {
                self.ready = false;
                self.peak = 0.;
                self.since = None;
            }
        } else if offset >= THRESHOLD {
            if now - *self.since.get_or_insert(now) >= DWELL {
                self.ready = true;
                self.peak = offset;
            }
        } else if offset < floor {
            self.since = None;
        }
    }
}
#[derive(Default, Clone, Copy)]
struct State {
    scope: Option<(i64, u64, i64, Option<i32>)>,
    bottom: bool,
    track: bool,
    touch: Option<(egui::TouchId, Pos2)>,
    pull: Pull,
    target: Option<Next>,
    waiting: Option<f64>,
    last: f64,
}
pub(super) struct Frame {
    key: Id,
    state: State,
    now: f64,
    enabled: bool,
    progress: f32,
}
fn supported(app: &RAyugramApp, chat: &Chat, history: &History) -> bool {
    app.appearance.next_channel
        && !app.channel_tools.pins.active(chat.id)
        && (chat.broadcast || app.forum.topic_id(chat.id).is_some())
        && app.discussion(chat.id).is_none()
        && history.initialized
        && !history.has_newer
        && !app.loading_newer.contains(&chat.id)
        && !app.extras.rendering_shot
        && !app.show_settings
        && app.history_menu.deleted != Some(chat.id)
}
pub(super) fn begin(
    ui: &Ui,
    app: &RAyugramApp,
    chat: &Chat,
    history: &History,
    actions: &mut Vec<MainAction>,
) -> Frame {
    let ctx = ui.ctx();
    let key = Id::unique(("pull-to-next", ctx.viewport_id()));
    let topic = app.forum.topic_id(chat.id);
    let scope = Some((app.account.id, app.auth_generation, chat.id, topic));
    let now = ui.input(|i| i.time);
    let enabled = supported(app, chat, history)
        && !egui::Popup::is_any_open(ctx)
        && ui.input(|i| i.focused)
        && !crate::ui::extras::has_unseen_sponsored(ui, app, chat.id)
        && selection::ids(ctx, chat.id).is_empty();
    let mut s = ui
        .data(|d| d.get_temp::<State>(key))
        .filter(|s| s.scope == scope && enabled && now - s.last < 1.)
        .unwrap_or_default();
    s.scope = scope;
    s.last = now;
    let mut released = false;
    let mut cancel = false;
    if enabled && s.waiting.is_none() {
        let rect = ui.available_rect_before_wrap();
        let over = ui.rect_contains_pointer(rect);
        ui.input(|i| {
            for e in &i.events {
                let dy = match e {
                    Event::Touch {
                        phase: TouchPhase::Start,
                        id,
                        pos,
                        ..
                    } if rect.contains(*pos) => {
                        if s.touch.is_some() {
                            cancel = true;
                            break;
                        }
                        s.touch = Some((*id, *pos));
                        continue;
                    }
                    Event::Touch { phase, id, pos, .. }
                        if s.touch.is_some_and(|(n, _)| n == *id) =>
                    {
                        let (_, last) = s.touch.replace((*id, *pos)).unwrap();
                        match phase {
                            TouchPhase::Move
                                if (last.y - pos.y).abs() >= (last.x - pos.x).abs() =>
                            {
                                last.y - pos.y
                            }
                            TouchPhase::End => {
                                released = true;
                                s.touch = None;
                                break;
                            }
                            TouchPhase::Cancel => {
                                cancel = true;
                                break;
                            }
                            _ => continue,
                        }
                    }
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        phase,
                        source,
                        delta,
                        modifiers,
                        ..
                    } if s.touch.is_none()
                        && !modifiers.any()
                        && *source != MouseWheelSource::Wheel =>
                    {
                        if *source == MouseWheelSource::Momentum {
                            released = s.track;
                            break;
                        }
                        match phase {
                            TouchPhase::Start if over => {
                                s.track = true;
                                -delta.y
                            }
                            TouchPhase::End if s.track => {
                                released = true;
                                break;
                            }
                            TouchPhase::Cancel if s.track => {
                                cancel = true;
                                break;
                            }
                            TouchPhase::Move
                                if (s.track || *source == MouseWheelSource::Trackpad && over)
                                    && delta.y.abs() >= delta.x.abs() =>
                            {
                                s.track = true;
                                -delta.y
                            }
                            _ => continue,
                        }
                    }
                    _ => continue,
                };
                if s.bottom {
                    s.pull.update(dy, now);
                }
            }
        });
        if s.pull.accumulated > 0. && !cancel {
            if !released {
                s.pull.update(0., now);
            }
            let next = *s.target.get_or_insert_with(|| {
                let n = Next::find(app, chat, topic);
                if let Next::Channel(id) = n {
                    actions.push(MainAction::PreloadChannel(id));
                }
                n
            });
            if next == Next::None && topic.is_some() && app.forum.next.is_some() {
                if app.forum.pending.is_none() {
                    actions.push(MainAction::LoadNextTopics);
                }
                cancel = true;
            }
            if released && s.pull.ready && next.valid(app, chat) {
                s.waiting = Some(now);
            }
            if let Some(start) = s.pull.since
                && !s.pull.ready
            {
                ctx.request_repaint_after(Duration::from_secs_f64(
                    (start + DWELL - now).max(0.001),
                ));
            }
        }
        if cancel
            || (released && s.waiting.is_none())
            || (s.pull.accumulated <= 0. && s.target.is_some())
        {
            s = State {
                scope,
                last: now,
                ..Default::default()
            };
        }
    }
    let progress = if crate::ui::power::effective(ctx).interface {
        ctx.animate_bool_with_time(key.with(scope), s.pull.ready, 0.25)
    } else if s.pull.ready {
        1.
    } else {
        0.
    };
    Frame {
        key,
        state: s,
        now,
        enabled,
        progress,
    }
}
impl Frame {
    pub(super) fn inset(&self) -> f32 {
        (self.state.pull.offset()
            + if self.state.pull.ready {
                self.progress * (CARD - THRESHOLD)
            } else {
                0.
            })
        .min(MAX)
    }
    pub(super) fn finish(
        mut self,
        ui: &mut Ui,
        app: &RAyugramApp,
        chat: &Chat,
        bounds: Rect,
        at_end: bool,
        actions: &mut Vec<MainAction>,
    ) {
        self.state.bottom = at_end;
        if !self.enabled || !at_end {
            self.state.pull = Pull::default();
            self.state.target = None;
            self.state.waiting = None;
        } else if let Some(next) = self.state.target {
            if let Some(start) = self.state.waiting {
                if next.valid(app, chat) {
                    match next {
                        Next::Channel(id)
                            if self.now - start < 1.5
                                && !app.histories.get(&id).is_some_and(|h| h.initialized) =>
                        {
                            ui.ctx().request_repaint_after(Duration::from_millis(100));
                        }
                        Next::Channel(id) => {
                            actions.push(MainAction::Select(id));
                            self.state = State::default();
                        }
                        Next::Topic(id) => {
                            actions.push(MainAction::SelectForumTopic(chat.id, id));
                            self.state = State::default();
                        }
                        Next::None => {}
                    }
                } else {
                    self.state = State::default();
                }
            }
            if self.inset() > 1. {
                self.paint(ui, app, chat, bounds, next, actions);
            }
        }
        ui.data_mut(|d| d.insert_temp(self.key, self.state));
    }
    fn paint(
        &self,
        ui: &mut Ui,
        app: &RAyugramApp,
        chat: &Chat,
        bounds: Rect,
        next: Next,
        actions: &mut Vec<MainAction>,
    ) {
        let offset = self.inset();
        let ratio = (offset / CARD).min(1.);
        let release = self.progress;
        let bg = palette_color("msgServiceBg");
        let fg = palette_color("msgServiceFg");
        let x = bounds.center().x - 5.;
        let topic = app.forum.topic_id(chat.id).is_some();
        let label = match next {
            Next::Channel(id) => app
                .chats
                .iter()
                .chain(&app.archived_chats)
                .find(|c| c.id == id)
                .map(|c| (&c.title, c.unread)),
            Next::Topic(id) => app
                .forum
                .topics
                .iter()
                .find(|t| t.id == id)
                .map(|t| (&t.title, t.unread)),
            _ => None,
        };
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
        area.shrink_clip_rect(bounds);
        area.multiply_opacity(ratio);
        let top = bounds.bottom() - offset.min(CARD);
        let side = (56. * ratio).min((offset - 10.).max(0.));
        let center = pos2(x, top + 4. + side * 0.5 + (1. - release) * 15.);
        let rect = Rect::from_center_size(center, Vec2::splat(side));
        if side >= 1. {
            area.painter().circle_filled(center, side * 0.5, bg);
            match next {
                Next::Channel(id) => {
                    if let Some(c) = app
                        .chats
                        .iter()
                        .chain(&app.archived_chats)
                        .find(|c| c.id == id)
                    {
                        paint_search_avatar(&area, app, c, center, side);
                    }
                }
                Next::Topic(id) => {
                    if let Some(t) = app.forum.topics.iter().find(|t| t.id == id) {
                        let painted = t.icon.as_ref().is_some_and(|icon| {
                            actions.push(MainAction::VisibleInlineEmoji(icon.doc.id()));
                            app.emoji_panel.media.paint_inline_preview(
                                &area,
                                icon.doc.id(),
                                rect,
                                crate::ui::power::effective(ui.ctx()).emoji_chat,
                                fg,
                            );
                            app.emoji_panel.media.has_preview(icon.doc.id())
                        });
                        if !painted {
                            crate::ui::forum::paint_topic_background(
                                &area,
                                rect,
                                id == crate::telegram::forum::GENERAL,
                                t.icon_color,
                                &t.title,
                                fg,
                                (side * 0.44).max(4.),
                            );
                        }
                    }
                }
                Next::None => {
                    let points = [
                        center + vec2(-10., 0.),
                        center + vec2(-3., 7.),
                        center + vec2(11., -7.),
                    ];
                    area.painter()
                        .line(points.to_vec(), egui::Stroke::new(2., fg));
                }
            }
        }
        if release > 0. {
            let text = if app.ayu.streamer_mode {
                String::new()
            } else if let Some((name, n)) = label {
                let counter = n.to_string();
                let width = area
                    .painter()
                    .layout_no_wrap(counter.clone(), semibold(12.), fg)
                    .size()
                    .x
                    + 10.;
                let badge = Rect::from_center_size(
                    rect.right_top() + vec2(-4., 7.),
                    vec2(width.max(20.), 20.),
                );
                area.painter().rect_filled(badge.expand(2.), 12., bg);
                area.painter()
                    .rect_filled(badge, 10., palette_color("windowBgActive"));
                area.painter().text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    counter,
                    semibold(12.),
                    fg,
                );
                name.clone()
            } else if topic {
                tr(
                    "lng_pull_no_unread_topics",
                    "В группе {group} больше нет непрочитанных тем",
                )
                .replace("{group}", &chat.title)
            } else {
                tr("lng_pull_no_unread_channels", "Нет непрочитанных каналов").into()
            };
            if !text.is_empty() {
                let label = ellipsize(&area, &text, semibold(13.), (bounds.width() - 42.).max(5.));
                let galley = area.painter().layout_no_wrap(label, semibold(13.), fg);
                let pill = Rect::from_center_size(
                    pos2(x, bounds.bottom() - 26. + (1. - release) * 55.),
                    galley.size() + vec2(16., 8.),
                );
                area.painter().rect_filled(pill, 15., bg);
                area.painter()
                    .galley(pill.center() - galley.size() * 0.5, galley, fg);
            }
        } else {
            let c = pos2(x, top + 5.);
            area.painter().line(
                vec![c + vec2(-6., 6.), c, c + vec2(6., 6.)],
                egui::Stroke::new(2., fg),
            );
        }
        if self.state.waiting.is_none() && self.state.target != Some(Next::None) {
            let hint = match (topic, self.state.pull.ready) {
                (false, false) => tr(
                    "lng_pull_next_channel",
                    "Потяните вверх для перехода к следующему непрочитанному каналу",
                ),
                (true, false) => tr(
                    "lng_pull_next_topic",
                    "Потяните вверх для перехода к следующей непрочитанной теме",
                ),
                (false, true) => tr(
                    "lng_release_next_channel",
                    "Отпустите для перехода к следующему непрочитанному каналу",
                ),
                (true, true) => tr(
                    "lng_release_next_topic",
                    "Отпустите для перехода к следующей непрочитанной теме",
                ),
            };
            let hint_rect = Rect::from_min_max(
                bounds.left_bottom(),
                pos2(
                    bounds.right(),
                    (bounds.bottom() + 46.).min(ui.ctx().content_rect().bottom()),
                ),
            );
            if hint_rect.height() >= 20. {
                let p = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    self.key.with("hint"),
                ));
                p.rect_filled(hint_rect, 0., palette_color("windowBg"));
                p.text(
                    hint_rect.center(),
                    Align2::CENTER_CENTER,
                    ellipsize(ui, hint, FontId::proportional(14.), hint_rect.width() - 32.),
                    FontId::proportional(14.),
                    palette_color("windowSubTextFg"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pull_requires_120ms_of_dwell_and_reverse_cancels_it() {
        let mut p = Pull::default();
        p.update(240., 0.);
        assert_eq!(p.offset(), 96.);
        p.update(0., 0.119);
        assert!(!p.ready);
        p.update(0., 0.12);
        assert!(p.ready);
        p.update(200., 0.14);
        assert_eq!(p.offset(), 106.);
        p.update(-220., 0.16);
        assert!(!p.ready);
        p.update(-400., 0.17);
        assert_eq!(p.offset(), 0.);
    }
    #[test]
    fn release_is_the_only_way_to_open_a_live_unread_target() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut c = crate::app::test_dialog(40);
        c.broadcast = true;
        let mut n = c.clone();
        n.id = 41;
        n.unread = 5;
        app.chats = vec![c.clone(), n];
        app.histories.entry(41).or_default().initialized = true;
        let mut h = History::default();
        h.initialized = true;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(480., 500.));
        let frame = |app: &RAyugramApp, t, events| {
            let mut a = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let pull = begin(ui, app, &c, &h, &mut a);
                    pull.finish(ui, app, &c, screen, true, &mut a);
                },
            );
            output.textures_delta.clear();
            a
        };
        let wheel = |phase, unit, source, y| Event::MouseWheel {
            unit,
            source,
            phase,
            delta: vec2(0., y),
            modifiers: egui::Modifiers::NONE,
        };
        let point = |phase, y| wheel(phase, MouseWheelUnit::Point, MouseWheelSource::Trackpad, y);
        frame(&app, 0., vec![Event::PointerMoved(screen.center())]);
        assert!(
            frame(
                &app,
                0.02,
                vec![wheel(
                    TouchPhase::Move,
                    MouseWheelUnit::Line,
                    MouseWheelSource::Wheel,
                    -300.
                )]
            )
            .is_empty()
        );
        assert!(matches!(
            frame(&app, 0.1, vec![point(TouchPhase::Start, -280.)]).as_slice(),
            [MainAction::PreloadChannel(41)]
        ));
        assert!(frame(&app, 0.15, vec![point(TouchPhase::End, 0.)]).is_empty());
        frame(&app, 0.3, vec![point(TouchPhase::Start, -280.)]);
        assert!(frame(&app, 0.44, vec![]).is_empty());
        assert!(matches!(
            frame(&app, 0.6, vec![point(TouchPhase::End, 0.)]).as_slice(),
            [MainAction::Select(41)]
        ));
        frame(&app, 0.7, vec![]);
        frame(&app, 0.8, vec![point(TouchPhase::Start, -280.)]);
        frame(&app, 0.95, vec![]);
        app.chats[1].unread = 0;
        assert!(frame(&app, 1., vec![point(TouchPhase::End, 0.)]).is_empty());
        app.chats[1].unread = 10;
        app.appearance.next_channel = false;
        assert!(frame(&app, 1.1, vec![point(TouchPhase::Start, -280.)]).is_empty());
    }
    #[test]
    fn filter_priority_excludes_current_and_resorts_by_filter_order() {
        use crate::telegram::filters::{
            ChatFilter, FilterKind, FilterRules, PeerClass, test_filter_dialog,
        };
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let c = |id| {
            let mut c = crate::app::test_dialog(id);
            c.broadcast = true;
            c.unread = 2;
            c.timestamp = id;
            c
        };
        app.chats = vec![c(100), c(1), c(2)];
        app.archived_chats = vec![c(3)];
        let mut f = ChatFilter::default_filter();
        f.id = 8;
        f.kind = FilterKind::Rules(FilterRules {
            broadcasts: true,
            ..Default::default()
        });
        app.filters = vec![f];
        app.active_filter_id = 8;
        for id in [1, 2] {
            let mut d = test_filter_dialog(id);
            d.class = PeerClass::Broadcast;
            app.filter_dialogs.insert(id, d);
        }
        assert_eq!(next_channel(&app, 100), Some(2));
        app.active_filter_id = 0;
        assert_eq!(next_channel(&app, 100), Some(1));
        app.chats[1].unread = 0;
        app.chats[2].unread = 0;
        assert_eq!(next_channel(&app, 100), Some(3));
        app.archived_chats[0].unread = 0;
        assert_eq!(next_channel(&app, 100), None);
    }
}
