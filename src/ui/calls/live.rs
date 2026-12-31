//! HistoryView::GroupCallBarContentByPeer, shared with the forum topic list.
use super::{RAyugramApp as App, Target, start};
use crate::{
    model::{Chat, ChatKind},
    telegram::{
        Command,
        channel_tools::{
            Details, Page, Request,
            live_call::{Change, Participant, SPEAKER_LIMIT, Snapshot, Summary},
        },
        clock,
        settings_security::labels::{counted, tr},
    },
    ui::{
        channel_tools, chats, power,
        theme::{color, semibold},
        widgets,
    },
};
use chrono::{Datelike, Local};
use eframe::egui::{self, FontId, Rect, Sense, pos2, vec2};
use grammers_tl_types::types::InputGroupCall;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

mod userpics;

const SPEAKING: Duration = Duration::from_secs(6);
const STALE: Duration = Duration::from_secs(16);

#[derive(Default)]
pub(crate) struct State {
    chat: i64,
    input: Option<InputGroupCall>,
    room: Option<Snapshot>,
    pending: Option<u64>,
    // A push received after getFullChannel was sent is authoritative. This
    // includes discards, even before we learn the call id from the full peer.
    pushed: bool,
    // A stream cover is the chat itself, not a member of the listener list.
    // A participant removal can hide it until the next full-count emission.
    stream_cover_removed: bool,
    dirty: bool,
    retry: Option<Instant>,
    refreshed: Option<Instant>,
    speaking: HashMap<i64, Instant>,
    unknown: Vec<i64>,
    resolving: Vec<i64>,
    seen: Option<Instant>,
    faces: std::cell::RefCell<userpics::Row>,
}

impl State {
    pub(crate) fn reconnect(&mut self) -> Option<(i64, u64)> {
        let old = std::mem::take(self);
        // Keep listening to pushes for a warm history even if it had no
        // room before the disconnect and doesn't need another details read.
        self.chat = old.chat;
        old.pending.map(|token| (old.chat, token))
    }

    pub(crate) fn begin_details(&mut self, chat: i64) {
        if self.chat != chat {
            *self = Self {
                chat,
                ..Default::default()
            };
        }
        self.pushed = false;
    }

    pub(super) fn call_id(&self, chat: i64) -> Option<i64> {
        self.id().filter(|_| self.chat == chat)
    }

    pub(crate) fn active_in(&self, chat: i64) -> bool {
        self.call_id(chat).is_some()
    }

    pub(crate) fn occupied_in(&self, chat: i64) -> bool {
        self.active_in(chat) && self.count()
    }

    fn id(&self) -> Option<i64> {
        self.input.as_ref().map(|h| h.id)
    }

    fn set_input(&mut self, input: Option<InputGroupCall>) {
        if self.id() != input.as_ref().map(|h| h.id) {
            self.room = None;
            self.stream_cover_removed = false;
            self.speaking.clear();
            *self.faces.get_mut() = userpics::Row::default();
            self.unknown.clear();
            self.resolving.clear();
            self.pending = None;
            self.retry = None;
            self.refreshed = None;
            self.dirty = input.is_some();
        }
        self.input = input;
    }

    pub(crate) fn details(&mut self, chat: i64, details: &mut Details) {
        if self.chat != chat {
            return;
        }
        if self.pushed {
            details.live_call = self.input.clone();
            let active = self.input.is_some();
            let occupied = self.room.as_ref().is_some_and(|r| r.summary.count > 0);
            if let Some(r) = &mut details.rights {
                r.active_call = active;
                r.empty_call = active && r.joined && !occupied;
                r.call_not_empty = active && occupied;
            }
        } else {
            self.set_input(details.live_call.clone());
            if self.input.is_some() && self.refreshed.is_none_or(|at| at.elapsed() >= STALE) {
                self.dirty = true;
            }
        }
    }

    pub(crate) fn expects(&self, chat: i64, token: u64) -> bool {
        chat == self.chat && self.pending == Some(token)
    }

    fn snapshot(&mut self, mut fresh: Snapshot) {
        if self.id() != Some(fresh.summary.input.id) {
            return;
        }
        if let Some(current) = &self.room
            && (current.summary.version > fresh.summary.version
                || self.dirty && current.summary.version == fresh.summary.version)
        {
            // The request predates an update. Do not reinsert a departed
            // participant from its page, or erase a newer active speaker.
            self.dirty = true;
            return;
        }
        if self
            .room
            .as_ref()
            .is_none_or(|room| bar_summary_changed(&room.summary, &fresh.summary))
        {
            self.stream_cover_removed = false;
        }
        self.input = Some(fresh.summary.input.clone());
        let now = Instant::now();
        self.refreshed = Some(now);
        if !fresh.summary.rtmp && fresh.summary.count > 0 {
            let active = |p: &Participant| {
                p.can_speak
                    && self
                        .speaking
                        .get(&p.id)
                        .is_some_and(|at| now.saturating_duration_since(*at) < SPEAKING)
            };
            let old = self.room.take().map_or_else(Vec::new, |room| room.people);
            // A short reload is not an exhaustive list. Keep the order of
            // concurrent speakers, but let fresh data replace names and mutes.
            if fresh.summary.count as usize > fresh.people.len() {
                for p in old.iter().filter(|p| active(p)) {
                    if !fresh.people.iter().any(|new| new.id == p.id) {
                        fresh.people.push(p.clone());
                    }
                }
            }
            fresh.people.sort_by_key(|p| {
                if active(p) {
                    old.iter()
                        .position(|prev| prev.id == p.id)
                        .unwrap_or(old.len())
                } else {
                    usize::MAX
                }
            });
            fresh.people.truncate(3);
        }
        self.room = Some(fresh);
    }

    fn update(&mut self, summary: &Summary) {
        self.pushed = true;
        self.set_input(Some(summary.input.clone()));
        if let Some(current) = &mut self.room {
            if current.summary.version > summary.version {
                return;
            }
            if bar_summary_changed(&current.summary, summary) {
                self.stream_cover_removed = false;
            }
            self.dirty |= current.summary.count != summary.count
                || current.summary.rtmp != summary.rtmp
                || current.summary.listeners_hidden != summary.listeners_hidden
                || self.pending.is_some();
            current.summary = summary.clone();
        } else {
            self.room = Some(Snapshot {
                summary: summary.clone(),
                people: Vec::new(),
            });
            self.dirty = true;
        }
    }

    fn promote(&mut self, id: i64, now: Instant) {
        let Some(room) = &mut self.room else { return };
        if room.summary.rtmp {
            return;
        }
        let Some(index) = room.people.iter().position(|p| p.id == id && p.can_speak) else {
            return;
        };
        // Keep people who already speak in their existing order. The first
        // silent slot is the insertion point, not always the front of the row.
        let insert = room.people[..index]
            .iter()
            .take_while(|p| {
                p.can_speak
                    && self
                        .speaking
                        .get(&p.id)
                        .is_some_and(|at| now.saturating_duration_since(*at) < SPEAKING)
            })
            .count();
        room.people[insert..=index].rotate_right(1);
    }

    fn resolved(&mut self, mut people: Vec<Participant>, now: Instant) {
        let Some(room) = &mut self.room else { return };
        if room.summary.rtmp || room.summary.count <= 0 {
            return;
        }
        people.retain(|p| {
            p.can_speak
                && self
                    .speaking
                    .get(&p.id)
                    .is_some_and(|at| now.saturating_duration_since(*at) < SPEAKING)
        });
        people.sort_by_key(|p| self.speaking[&p.id]);
        for p in people {
            let id = p.id;
            let Some(room) = &mut self.room else { return };
            if room.people.iter().any(|v| v.id == id) {
                continue;
            }
            room.people.push(p);
            self.promote(id, now);
            if let Some(room) = &mut self.room {
                room.people.truncate(3);
            }
        }
    }

    fn speak(&mut self, peer: i64, now: Instant) {
        self.speaking
            .retain(|_, at| now.saturating_duration_since(*at) < SPEAKING);
        if peer == i64::MIN
            || peer == 0
            || self.input.is_none()
            || self.room.as_ref().is_some_and(|r| r.summary.rtmp)
        {
            return;
        }
        let fresh = self.speaking.insert(peer, now).is_none();
        if self
            .room
            .as_ref()
            .is_some_and(|room| room.people.iter().any(|p| p.id == peer))
        {
            self.promote(peer, now);
        } else if fresh && !self.unknown.contains(&peer) && !self.resolving.contains(&peer) {
            self.unknown.push(peer);
        }
    }

    fn count(&self) -> bool {
        self.room
            .as_ref()
            .is_some_and(|room| room.summary.count > 0)
    }
}

pub(crate) fn changed(app: &mut App, change: &Change) {
    let state = &mut app.channel_tools.live;
    let held = state.chat;
    let (chat, active, occupied) = match change {
        Change::Updated(peer, summary) => {
            let Some(chat) =
                peer.or_else(|| (state.id() == Some(summary.input.id)).then_some(held))
            else {
                return;
            };
            if held == chat {
                state.update(summary);
                (chat, true, state.count())
            } else {
                (chat, true, summary.count > 0)
            }
        }
        Change::Ended(peer, id) => {
            let Some(chat) = peer.or_else(|| (state.id() == Some(*id)).then_some(held)) else {
                return;
            };
            if held == chat {
                if state.id().is_some_and(|current| current != *id) {
                    return;
                }
                state.pushed = true;
                state.set_input(None);
            }
            (chat, false, false)
        }
        Change::Members {
            call,
            version,
            changes,
        } => {
            if state.id() != Some(*call) {
                return;
            }
            state.dirty = true;
            let Some(room) = &mut state.room else { return };
            if *version < room.summary.version {
                return;
            }
            // The server sends non-versioned deltas as well as whole
            // snapshots. Only a contiguous, new version can adjust totals.
            let advance = *version == room.summary.version.saturating_add(1);
            let previous_count = room.summary.count;
            let mut cover = None;
            for &(id, left, joined) in changes {
                if room.summary.rtmp && id == held && (left || joined) {
                    cover = Some(left);
                }
                if left {
                    room.people.retain(|p| p.id != id);
                    state.speaking.remove(&id);
                    state.unknown.retain(|other| *other != id);
                }
                if advance && left != joined {
                    room.summary.count = room
                        .summary
                        .count
                        .saturating_add(if left { -1 } else { 1 })
                        .max(0);
                }
            }
            if previous_count != room.summary.count {
                state.stream_cover_removed = false;
            }
            if let Some(removed) = cover {
                state.stream_cover_removed = removed;
            }
            if advance {
                room.summary.version = *version;
            }
            (held, true, state.count())
        }
        Change::Speaking { chat, peer } => {
            let at = Instant::now();
            app.context
                .data_mut(|data| data.insert_temp(speaker_id(app.account.id, *chat), at));
            if *chat == held {
                state.speak(*peer, at);
            }
            return;
        }
    };
    if chat < 0 {
        channel_tools::update_call(app, chat, active, occupied);
    }
}

pub(crate) fn receive(app: &mut App, chat: i64, result: Result<Page, String>) {
    let state = &mut app.channel_tools.live;
    state.pending = None;
    if !state.resolving.is_empty() {
        let requested = std::mem::take(&mut state.resolving);
        let now = Instant::now();
        if let Ok(Page::LiveSpeakers(people)) = result {
            state.resolved(people, now);
        } else {
            // A transient error must not permanently hide a continuous
            // speaker. The normal refresh path prunes old or departed ids.
            state.unknown.extend(
                requested
                    .into_iter()
                    .filter(|id| state.speaking.contains_key(id)),
            );
            state.retry = Some(now + Duration::from_secs(1));
        }
        return;
    }
    match result {
        Ok(Page::LiveCall(Some(snapshot))) => {
            state.snapshot(snapshot);
            let occupied = state.count();
            channel_tools::update_call(app, chat, true, occupied);
        }
        // An update for this very call arrived while GetGroupCall was
        // in flight. Resolve the discrepancy before discarding the room.
        Ok(Page::LiveCall(None)) if state.dirty && state.room.is_some() => {}
        Ok(Page::LiveCall(None)) => {
            state.pushed = true;
            state.set_input(None);
            channel_tools::update_call(app, chat, false, false);
        }
        _ => {
            state.retry = Some(Instant::now() + STALE);
            state.dirty = true;
        }
    }
}

fn refresh(ui: &egui::Ui, app: &mut App, chat: i64) {
    let state = &mut app.channel_tools.live;
    if state.chat != chat || state.input.is_none() {
        return;
    }
    let now = Instant::now();
    if state
        .seen
        .replace(now)
        .is_none_or(|at| now.saturating_duration_since(at) >= STALE)
        && state
            .refreshed
            .is_none_or(|at| now.saturating_duration_since(at) >= STALE)
    {
        state.dirty = true;
    }
    if (!state.dirty && state.unknown.is_empty())
        || state.pending.is_some()
        || app.worker.is_none()
        || app.connecting
        || app.connection_failed
        || app.signing_out
    {
        return;
    }
    if let Some(at) = state.retry.filter(|at| *at > now) {
        ui.ctx().request_repaint_after(at - now);
        return;
    }
    let Some(input) = state.input.clone() else {
        return;
    };
    // Resolve only recent speakers, in a bounded batch, independently of
    // whether Telegram puts them in the first three participants.
    let request = if state.dirty {
        state.dirty = false;
        Request::LiveCall(input)
    } else {
        state.unknown.retain(|id| {
            state
                .speaking
                .get(id)
                .is_some_and(|at| now.saturating_duration_since(*at) < SPEAKING)
                && state.room.as_ref().is_some_and(|room| {
                    !room.summary.rtmp
                        && room.summary.count > 0
                        && !room.people.iter().any(|p| p.id == *id)
                })
        });
        if state.unknown.is_empty() {
            return;
        }
        let take = state.unknown.len().min(SPEAKER_LIMIT);
        state.resolving = state.unknown.drain(..take).collect();
        Request::LiveSpeakers(input, state.resolving.clone())
    };
    state.retry = Some(now + Duration::from_secs(1));
    let token = app.next_request_id();
    app.channel_tools.live.pending = Some(token);
    app.send(Command::ChannelTools {
        chat,
        token,
        request,
    });
}

fn captions(call: &Summary, broadcast: bool, now: i64) -> (String, String) {
    let Some(date) = call.schedule.and_then(|t| clock::local_time(t.into())) else {
        let title = if broadcast {
            tr("lng_group_call_title_channel", "Трансляция")
        } else {
            tr("lng_group_call_title", "Видеочат")
        };
        let count = call.count.max(0) as usize;
        if count == 0 {
            return (
                title.to_owned(),
                tr("lng_group_call_no_members", "Нажмите, чтобы присоединиться").to_owned(),
            );
        }
        let status = counted(
            "lng_group_call_members",
            count,
            [
                "{count} участник",
                "{count} участника",
                "{count} участников",
            ],
        )
        .replace(&count.to_string(), &chats::decimal_count(call.count));
        return (title.to_owned(), status);
    };
    let title = if !call.title.is_empty() {
        call.title.as_str()
    } else if broadcast {
        tr(
            "lng_group_call_scheduled_title_channel",
            "Запланированная трансляция",
        )
    } else {
        tr("lng_group_call_scheduled_title", "Запланированный видеочат")
    };
    let today = clock::local_time(now)
        .unwrap_or_else(Local::now)
        .date_naive();
    let when = if date.date_naive() == today {
        tr("lng_group_call_starts_today", "сегодня в {time}").to_owned()
    } else if Some(date.date_naive()) == today.succ_opt() {
        tr("lng_group_call_starts_tomorrow", "завтра в {time}").to_owned()
    } else {
        tr("lng_group_call_starts_date", "{date} в {time}")
            .replace("{date}", &crate::model::full_day(date, date.year()))
    }
    .replace("{time}", &date.format("%-H:%M").to_string());
    let status = if call.title.is_empty() {
        tr("lng_group_call_starts_short", "Начало {when}")
    } else if broadcast {
        tr(
            "lng_group_call_starts_channel",
            "Трансляция начнётся {when}",
        )
    } else {
        tr("lng_group_call_starts", "Видеочат начнётся {when}")
    };
    (title.to_owned(), status.replace("{when}", &when))
}

fn countdown(seconds: i64) -> String {
    let value = seconds.unsigned_abs();
    let sign = if seconds < 0 { "−" } else { "" };
    if value >= 86_400 {
        let days = (value / 86_400) as usize;
        let text = counted(
            "lng_days",
            days,
            ["{count} день", "{count} дня", "{count} дней"],
        );
        format!("{sign}{}", text.to_uppercase())
    } else {
        let hours = if value >= 3600 {
            format!("{:02}:", value / 3600)
        } else {
            String::new()
        };
        format!("{sign}{hours}{:02}:{:02}", value / 60 % 60, value % 60)
    }
}

fn speaker_id(account: i64, chat: i64) -> egui::Id {
    egui::Id::unique(("dialogs-speaking", account, chat))
}

pub(in crate::ui) fn badge(
    painter: &egui::Painter,
    account: i64,
    chat: i64,
    avatar: egui::Pos2,
    corners: crate::ayu::userpic::AvatarCorners,
    selected: bool,
    ring: egui::Color32,
) {
    let badge = corners.online_badge_rect(46, 16, 3);
    let c = avatar + vec2(badge.x as f32 - 15., badge.y as f32 - 15.);
    painter.circle_filled(c, 9.5, ring);
    painter.circle_filled(
        c,
        8.,
        color(if selected {
            "dialogsOnlineBadgeFgActive"
        } else {
            "dialogsOnlineBadgeFg"
        }),
    );
    let ctx = painter.ctx();
    let mut middle = 2.;
    let mut side = 2.;
    if power::effective(ctx).calls
        && let Some(at) = ctx.data(|d| d.get_temp::<Instant>(speaker_id(account, chat)))
        && at.elapsed() < SPEAKING
    {
        // SendActionAnimation::PaintSpeakingIdle and the eight 400ms keyframes.
        let elapsed = at.elapsed().as_secs_f32();
        let t = (elapsed / 0.4) % 8.;
        let i = t.floor() as usize;
        let fade = (elapsed.min(SPEAKING.as_secs_f32() - elapsed) / 0.4).clamp(0., 1.);
        let sample = |a: [f32; 9]| 2. + (a[i] + (a[i + 1] - a[i]) * t.fract() - 2.) * fade;
        middle = sample([1., 5., 1., 3., 1., 5., 1., 5., 1.]);
        side = sample([3., 1., 5., 1., 3., 1., 5., 1., 3.]);
        ctx.request_repaint_after(Duration::from_millis(33));
    }
    let ink = color(if selected {
        "dialogsBgActive"
    } else {
        "dialogsBg"
    });
    for (x, r) in [(-3., side), (0., middle), (3., side)] {
        painter.rect_filled(
            Rect::from_center_size(c + vec2(x, 0.), vec2(2., 2. * r)),
            1.,
            ink,
        );
    }
}

// GroupCallBarContentByCall emits title/schedule/fullCount directly. Its
// RtmpCallTopBarParticipants supplies the channel cover on that path even
// with hidden listeners. Only the subsequent userpic update removes the
// owner from the displayed copy. Never mutate the actual participant count.
fn bar_summary_changed(old: &Summary, new: &Summary) -> bool {
    old.count != new.count
        || old.title != new.title
        || old.schedule != new.schedule
        || old.rtmp != new.rtmp
        || old.listeners_hidden != new.listeners_hidden
}

fn omit_owner(room: &Snapshot, owner: i64, stream_cover_removed: bool) -> bool {
    room.summary.listeners_hidden
        && room.summary.count > 0
        && if room.summary.rtmp {
            stream_cover_removed
        } else {
            room.people.iter().take(3).any(|p| p.id == owner)
        }
}

fn paint_faces(ui: &mut egui::Ui, app: &App, chat: &Chat, area: Rect, room: &Snapshot, skip: bool) {
    let state = &app.channel_tools.live;
    let now = Instant::now();
    let mut users = [userpics::User {
        id: chat.id,
        name: app.chat_display_title(chat),
        speaking: false,
    }; 3];
    let mut n = usize::from(room.summary.rtmp && !skip);
    if !room.summary.rtmp {
        for person in room
            .people
            .iter()
            .take(3)
            .take(room.summary.count.max(0) as usize)
        {
            if skip && person.id == chat.id || users[..n].iter().any(|p| p.id == person.id) {
                continue;
            }
            let speaking = person.can_speak
                && state
                    .speaking
                    .get(&person.id)
                    .is_some_and(|at| now.saturating_duration_since(*at) < SPEAKING);
            users[n] = userpics::User {
                id: person.id,
                name: &person.name,
                speaking,
            };
            n += 1;
        }
    }
    state
        .faces
        .borrow_mut()
        .paint(ui, app, area, &users[..n], now);
}

// AbstractButton activates on release and drops key repeats. A key held
// before Tab, an account switch or a modal must never submit this action.
fn submit_key(ui: &egui::Ui, response: &egui::Response) -> (bool, bool) {
    let id = response.id.with("submit");
    if !response.has_focus()
        || !response.enabled()
        || !ui.memory(|m| m.allows_interaction(response.layer_id))
        || egui::Popup::is_any_open(ui.ctx())
    {
        ui.data_mut(|d| d.remove::<egui::Key>(id));
        return (false, false);
    }
    let mut down = ui.data(|d| d.get_temp::<egui::Key>(id));
    let mut submit = false;
    ui.input_mut(|i| {
        i.events.retain(|event| match event {
            egui::Event::Key {
                key: key @ (egui::Key::Space | egui::Key::Enter),
                pressed,
                repeat,
                ..
            } => {
                if !*repeat {
                    if *pressed {
                        down = Some(*key)
                    } else if down == Some(*key) {
                        submit = true;
                        down = None;
                    }
                }
                false
            }
            _ => true,
        })
    });
    ui.data_mut(|d| {
        if let Some(k) = down {
            d.insert_temp(id, k);
        } else {
            d.remove::<egui::Key>(id)
        }
    });
    (down.is_some(), submit)
}

fn draw(ui: &mut egui::Ui, app: &App, chat: &Chat, room: &Snapshot, area: Rect) -> bool {
    let call = &room.summary;
    let now = clock::server_time();
    let label = if let Some(date) = call.schedule {
        let left = i64::from(date) - now;
        let seconds = if left >= 86400 {
            left % 86400 + 1
        } else if left <= -86400 {
            86400 - (-left) % 86400
        } else {
            1
        };
        ui.ctx()
            .request_repaint_after(Duration::from_secs(seconds as u64));
        countdown(left)
    } else {
        tr("lng_group_call_join", "Подключиться").to_owned()
    };
    let font = semibold(13.);
    let text = crate::ui::theme::pixel_text(ui.painter().layout_no_wrap(
        label,
        font.clone(),
        color("activeButtonFg"),
    ));
    let width = text.size().x.round() + 26.;
    let narrow = area.width() < 130.;
    let left = if narrow {
        area.left() + ((area.width() - width) * 0.5).floor()
    } else {
        area.right() - 12. - width
    };
    let button = Rect::from_min_size(pos2(left, area.top() + 12.), vec2(width, 26.));
    let response = ui
        .interact(
            area,
            ui.scope_id().with(("call-bar", chat.id, call.input.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let over = response.hovered() && response.hover_pos().is_some_and(|p| button.contains(p));
    let (held, submit) = submit_key(ui, &response);
    let pressed = held
        || (over && response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()));
    ui.painter()
        .rect_filled(area, 0., color("historyComposeAreaBg"));
    let shadow = color("shadowFg");
    ui.painter().hline(
        area.x_range(),
        area.top() + 0.5,
        egui::Stroke::new(1., shadow),
    );
    if !narrow {
        let display;
        let skip = omit_owner(room, chat.id, app.channel_tools.live.stream_cover_removed);
        let visible = if skip {
            display = Summary {
                count: call.count - 1,
                ..call.clone()
            };
            &display
        } else {
            call
        };
        let (title, status) = captions(visible, chat.broadcast, now);
        let text_left = area.left() + 17.;
        let max = (left - text_left).max(0.);
        let painter = ui.painter_at(Rect::from_min_max(
            area.min,
            pos2(left.max(area.left()), area.bottom()),
        ));
        for (y, line, style, ink) in [
            (
                6.,
                chats::ellipsize(ui, &title, font.clone(), max),
                font,
                color("windowFg"),
            ),
            (
                24.,
                status,
                FontId::proportional(13.),
                color("windowSubTextFg"),
            ),
        ] {
            let galley = crate::ui::theme::pixel_text(painter.layout_no_wrap(line, style, ink));
            painter.galley(pos2(text_left, area.top() + y), galley, ink);
        }
        paint_faces(ui, app, chat, area, room, skip);
    }
    if call.schedule.is_some() {
        crate::ui::channel_settings::boost::gradient_stops(ui.painter(), button, 13., |x| {
            let c = color("groupCallForceMutedBar2");
            if x < 0.3 {
                color("groupCallForceMutedBar3").lerp_to_gamma(c, x / 0.3)
            } else {
                c.lerp_to_gamma(color("groupCallForceMutedBar1"), (x - 0.3) / 0.7)
            }
        });
        if pressed {
            ui.painter()
                .rect_filled(button, 13., egui::Color32::from_white_alpha(36));
        }
    } else {
        ui.painter().rect_filled(
            button,
            13.,
            color(if pressed {
                "activeButtonBgRipple"
            } else if over {
                "activeButtonBgOver"
            } else {
                "activeButtonBg"
            }),
        );
    }
    ui.painter()
        .galley(button.min + vec2(13., 4.), text, color("activeButtonFg"));
    // egui expands click targets by its interaction radius. Touching the
    // pinned message directly below the bar must never initiate a call.
    let bounds = area.intersect(ui.clip_rect());
    let inside =
        |p: egui::Pos2| bounds.contains(p) && p.x < bounds.right() && p.y < bounds.bottom();
    let key = response.id.with("inside");
    if ui.input(|i| i.pointer.primary_pressed()) {
        let began = ui
            .input(|i| {
                i.pointer
                    .press_origin()
                    .or_else(|| i.pointer.interact_pos())
            })
            .is_some_and(inside);
        ui.data_mut(|d| d.insert_temp(key, began));
    }
    submit
        || (response.clicked_by(egui::PointerButton::Primary)
            && response.interact_pointer_pos().is_some_and(inside)
            && ui.data(|d| d.get_temp::<bool>(key) == Some(true)))
}

pub(in crate::ui) fn show(ui: &mut egui::Ui, app: &mut App, chat: &Chat) {
    if !matches!(chat.kind, ChatKind::Channel | ChatKind::Group)
        || app.channel_tools.live.chat != chat.id
    {
        return;
    }
    refresh(ui, app, chat.id);
    let participating = app
        .calls
        .view
        .as_ref()
        .is_some_and(|v| v.peer_id == chat.id && !v.stage.finished());
    let state = &app.channel_tools.live;
    let visible = !participating && state.room.as_ref().is_some_and(|r| r.summary.visible());
    let duration = if power::effective(ui.ctx()).interface {
        0.2
    } else {
        0.
    };
    let factor = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("live-call", chat.id)),
        visible,
        duration,
    );
    if factor <= 0. {
        return;
    }
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.;
    let (bar, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (49. * factor).round()),
        Sense::hover(),
    );
    ui.spacing_mut().item_spacing.y = spacing;
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(bar));
    body.set_clip_rect(ui.clip_rect().intersect(bar));
    let area = Rect::from_min_size(pos2(bar.left(), bar.bottom() - 49.), vec2(bar.width(), 49.));
    let Some(room) = state.room.as_ref() else {
        body.painter()
            .rect_filled(bar, 0., color("historyPinnedBg"));
        return;
    };
    if draw(&mut body, app, chat, room, area)
        && visible
        && app.worker.is_some()
        && !app.connecting
        && !app.connection_failed
        && !app.signing_out
    {
        let expected = Some(room.summary.input.id);
        start(
            app,
            Target::Group {
                id: chat.id,
                broadcast: chat.broadcast,
                create: false,
                expected,
                join_as: None,
                title: None,
                schedule: None,
            },
        );
    }
}

#[cfg(test)]
mod tests;
