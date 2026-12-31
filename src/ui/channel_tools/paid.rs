//! Paid channel reactions. Keep the preview, undoable batch and a request
//! which already left the client distinct. No ordinary reaction RPC is used.
use crate::{
    app::RAyugramApp as App,
    reactions::model::{ReactionId, TopReactor},
    telegram::{
        Command,
        channel_tools::{
            Page, Request as Tool,
            paid::{Action, Options, Reply, Request},
        },
        settings_security::labels::{counted, tr},
    },
    ui::{
        settings_store,
        theme::{color, semibold},
        widgets,
    },
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use grammers_tl_types::enums::PaidReactionPrivacy as Privacy;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;
mod view;

type Key = (i64, i32);
const UNDO: Duration = Duration::from_millis(5500);

#[derive(Default)]
pub(crate) struct State {
    loading: Option<Loading>,
    dialog: Option<Chooser>,
    pending: Vec<Batch>,
    maximum: Option<i32>,
    flights: HashMap<u64, Batch>,
}

struct Loading {
    key: Key,
    token: u64,
    quick: bool,
    account: i64,
    generation: u64,
    resume: Option<Box<Chooser>>,
}
struct Batch {
    key: Key,
    count: i32,
    shown: i64,
    privacy: Option<Privacy>,
    deadline: Instant,
    account: i64,
    generation: u64,
}
struct Chooser {
    key: Key,
    owner: (i64, u64),
    channel: String,
    options: Box<Options>,
    existing: Vec<TopReactor>,
    initial: i64,
    shown: i64,
    named: i64,
    amount: i32,
    moved: bool,
    topping_up: bool,
    profile: bool,
}

pub(in crate::ui) fn source(app: &App, key: Key) -> i64 {
    app.discussion(key.0)
        .filter(|d| d.target.as_ref().is_some_and(|t| t.root == key.1))
        .map_or(key.0, |d| d.source.0)
}

pub(in crate::ui) fn allowed(app: &App, key: Key) -> bool {
    let id = source(app, key);
    app.channel_tools.detail_chat == Some(id)
        && app
            .channel_tools
            .details
            .as_ref()
            .is_some_and(|d| d.paid_reactions)
        && app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .any(|c| c.id == id && c.broadcast)
}
fn valid(app: &App, key: Key) -> bool {
    key.1 > 0
        && app
            .message(key.0, key.1)
            .is_some_and(|m| !m.local_deleted && !m.is_service)
}

impl State {
    pub(crate) fn set_maximum(&mut self, limit: i32) {
        self.maximum = Some(limit.max(1));
    }
    pub(super) fn active(&self) -> bool {
        self.dialog.is_some() || self.loading.is_some()
    }
    pub(super) fn expects(&self, token: u64) -> bool {
        self.loading.as_ref().is_some_and(|r| r.token == token) || self.flights.contains_key(&token)
    }
    fn reserved(&self) -> i64 {
        self.pending
            .iter()
            .chain(self.flights.values())
            .map(|b| i64::from(b.count))
            .sum()
    }
    pub(in crate::ui) fn planned(&self, key: Key) -> u32 {
        self.pending
            .iter()
            .chain(self.flights.values())
            .filter(|p| p.key == key)
            .fold(0u32, |n, b| n.saturating_add(b.count as u32))
    }
    fn undo(&mut self, key: Key) {
        self.pending.retain(|item| item.key != key);
    }
    fn keep_session(&mut self, owner: (i64, u64)) {
        self.pending.retain(|b| (b.account, b.generation) == owner);
        self.flights
            .retain(|_, b| (b.account, b.generation) == owner);
        if self.dialog.as_ref().is_some_and(|d| d.owner != owner) {
            self.dialog = None;
        }
        if self
            .loading
            .as_ref()
            .is_some_and(|l| (l.account, l.generation) != owner)
        {
            self.loading = None;
        }
    }
    fn enqueue(&mut self, mut item: Batch) {
        // An account switch can happen between an input event and the next tick.
        self.keep_session((item.account, item.generation));
        if let Some(index) = self.pending.iter().position(|b| b.key == item.key) {
            let prev = self.pending.remove(index);
            item.count = item.count.saturating_add(prev.count);
            if item.privacy.is_none() {
                item.privacy = prev.privacy;
                item.shown = prev.shown;
            }
        }
        self.pending.push(item);
    }
}

fn send(app: &mut App, key: Key, action: Action) -> u64 {
    let token = app.next_request_id();
    app.send(Command::ChannelTools {
        chat: key.0,
        token,
        request: Tool::Paid(Request {
            account: app.account.id,
            generation: app.auth_generation,
            message: key.1,
            action,
        }),
    });
    token
}

pub(crate) fn open(app: &mut App, key: Key, quick: bool) {
    app.channel_tools
        .paid
        .keep_session((app.account.id, app.auth_generation));
    if app.worker.is_none()
        || app.ayu.streamer_mode
        || !valid(app, key)
        || !allowed(app, key)
        || app.channel_tools.paid.active()
    {
        return;
    }
    if quick
        && !app.message(key.0, key.1).is_some_and(|m| {
            m.reactions
                .counts()
                .iter()
                .any(|row| row.id == ReactionId::Paid)
        })
        && app.channel_tools.paid.planned(key) == 0
    {
        return;
    }
    prepare(app, key, quick)
}

fn prepare(app: &mut App, key: Key, quick: bool) {
    let token = send(
        app,
        key,
        Action::Prepare {
            source: source(app, key),
            channel: None,
        },
    );
    app.channel_tools.paid.loading = Some(Loading {
        key,
        token,
        quick,
        account: app.account.id,
        generation: app.auth_generation,
        resume: None,
    });
}

impl Chooser {
    fn new(app: &App, key: Key, mut options: Box<Options>) -> Self {
        options.maximum = app.channel_tools.paid.maximum.unwrap_or(options.maximum);
        let channel = app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|p| p.id == source(app, key))
            .map(|c| c.title.clone())
            .unwrap_or_default();
        let mut existing = options
            .latest
            .as_ref()
            .filter(|u| !u.min)
            .map(|r| r.top_reactors.clone())
            .or_else(|| {
                app.message(key.0, key.1)
                    .map(|m| m.reactions.top_reactors().to_vec())
            })
            .unwrap_or_default();
        let my = existing.iter().find(|r| r.my);
        let mut initial = my.map_or(options.default, |r| {
            if r.anonymous {
                0
            } else {
                r.peer_id.unwrap_or(options.default)
            }
        });
        let planned = app.channel_tools.paid.planned(key);
        if planned != 0 {
            if let Some(p) = app.channel_tools.paid.pending.iter().find(|b| b.key == key) {
                initial = p.shown
            }
            if let Some(row) = existing.iter_mut().find(|r| r.my) {
                row.count = row.count.saturating_add(planned);
            } else {
                existing.push(TopReactor {
                    my: true,
                    anonymous: initial == 0,
                    peer_id: (initial != 0).then_some(initial),
                    count: planned,
                    top: false,
                });
            }
        }
        let named = if initial != 0 {
            initial
        } else if options.default != 0 {
            options.default
        } else {
            app.account.id
        };
        Self {
            key,
            owner: (app.account.id, app.auth_generation),
            channel,
            options,
            existing,
            initial,
            shown: initial,
            named,
            amount: 1,
            moved: false,
            topping_up: false,
            profile: false,
        }
    }
    fn mine(&self) -> u32 {
        self.existing.iter().find(|r| r.my).map_or(0, |r| r.count)
    }
    fn privacy(&self) -> Option<Privacy> {
        if self.shown == 0 {
            Some(Privacy::Anonymous)
        } else {
            self.options
                .send_as
                .iter()
                .find(|s| s.id == self.shown)
                .map(|s| s.privacy.clone())
        }
    }
    fn top(&self) -> Vec<(i64, u32, bool)> {
        let mut list = Vec::new();
        let mut mine = false;
        for row in &self.existing {
            if row.my {
                if mine {
                    continue;
                }
                mine = true;
                list.push((
                    self.shown,
                    row.count
                        .saturating_add(if self.moved { self.amount as u32 } else { 0 }),
                    true,
                ));
            } else if row.count > 0 {
                list.push((
                    if row.anonymous {
                        0
                    } else {
                        row.peer_id.unwrap_or(0)
                    },
                    row.count,
                    false,
                ));
            }
        }
        if !mine && self.moved {
            list.push((self.shown, self.amount as u32, true))
        }
        list.retain(|r| r.1 > 0);
        list.sort_by_key(|r| std::cmp::Reverse(r.1));
        list.truncate(3);
        list
    }
    fn available(&self, app: &App) -> i64 {
        self.options
            .available
            .saturating_sub(app.channel_tools.paid.reserved())
            .max(0)
    }
    fn submit(&mut self, app: &mut App, count: i32, quick: bool) -> bool {
        if self.owner != (app.account.id, app.auth_generation)
            || app.ayu.streamer_mode
            || !valid(app, self.key)
            || !allowed(app, self.key)
            || app.worker.is_none()
            || count < 0
            || count > self.options.maximum
        {
            return true;
        }
        app.channel_tools.paid.keep_session(self.owner);
        if count == 0 && self.initial == self.shown {
            return true;
        }
        let privacy = if quick {
            None
        } else if let Some(p) = self.privacy() {
            Some(p)
        } else if self.initial == self.shown {
            None
        } else {
            return false;
        };
        let available = self.available(app);
        if i64::from(count) > available {
            self.topping_up =
                settings_store::begin_reaction_topup(app, i64::from(count), available);
            return false;
        }
        let previous = app
            .channel_tools
            .paid
            .pending
            .iter()
            .find(|b| b.key == self.key)
            .map_or(0, |p| p.count);
        if (previous as i64 + i64::from(count)) > i64::from(self.options.maximum) {
            app.status_notice = Some((
                tr("lng_flood_error", "Подождите немного").into(),
                Instant::now(),
            ));
            return false;
        }
        app.channel_tools.paid.enqueue(Batch {
            key: self.key,
            count,
            shown: self.shown,
            privacy,
            deadline: Instant::now() + UNDO,
            account: app.account.id,
            generation: app.auth_generation,
        });
        app.context.request_repaint();
        true
    }
}

pub(super) fn receive(app: &mut App, chat: i64, token: u64, result: Result<Page, String>) {
    let paid = &mut app.channel_tools.paid;
    if let Some(open) = paid
        .loading
        .take_if(|r| r.token == token && r.key.0 == chat)
    {
        if (open.account, open.generation) != (app.account.id, app.auth_generation)
            || !valid(app, open.key)
            || !allowed(app, open.key)
            || app.ayu.streamer_mode
        {
            return;
        }
        match result {
            Ok(Page::Paid(Reply::Options(mut options))) => {
                if let Some(update) = options.latest.take() {
                    app.apply_reaction_update(chat, open.key.1, update, None, false);
                }
                let mut dialog = Chooser::new(app, open.key, options);
                if let Some(prev) = open.resume {
                    dialog.moved = prev.moved;
                    dialog.amount = prev.amount.min(dialog.options.maximum);
                    if dialog.options.send_as.iter().any(|p| p.id == prev.named) {
                        dialog.named = prev.named;
                    }
                    if prev.shown == 0 || dialog.options.send_as.iter().any(|p| p.id == prev.shown)
                    {
                        dialog.shown = prev.shown;
                    }
                }
                if !open.quick || !dialog.submit(app, 1, true) {
                    app.channel_tools.paid.dialog = Some(dialog)
                }
            }
            Err(e) => app.status_notice = Some((e, Instant::now())),
            _ => {}
        }
        return;
    }
    if !paid.flights.get(&token).is_some_and(|p| p.key.0 == chat) {
        return;
    }
    let Some(p) = paid.flights.remove(&token) else {
        return;
    };
    if (p.account, p.generation) != (app.account.id, app.auth_generation) {
        return;
    }
    match result {
        Ok(Page::Paid(Reply::Done(Some(update)))) => {
            app.apply_reaction_update(chat, p.key.1, update, None, false)
        }
        other => {
            if let Err(error) = other {
                app.status_notice = Some((error, Instant::now()))
            }
            app.send(Command::RefreshMessage {
                chat_id: chat,
                message_id: p.key.1,
            });
        }
    }
    if p.count > 0 {
        settings_store::refresh_after_gift(app)
    }
}

pub(crate) fn tick(app: &mut App, now: Instant) {
    app.channel_tools
        .paid
        .keep_session((app.account.id, app.auth_generation));
    let mut index = 0;
    while index < app.channel_tools.paid.pending.len() {
        let item = &app.channel_tools.paid.pending[index];
        if app
            .message(item.key.0, item.key.1)
            .is_some_and(|m| m.local_deleted)
        {
            app.channel_tools.paid.pending.remove(index);
            continue;
        }
        if item.deadline > now {
            app.context.request_repaint_after(item.deadline - now);
            index += 1;
        } else if app
            .channel_tools
            .paid
            .flights
            .values()
            .any(|p| p.key == item.key)
        {
            index += 1;
        } else {
            let item = app.channel_tools.paid.pending.remove(index);
            if app.worker.is_none() {
                continue;
            }
            let token = send(
                app,
                item.key,
                Action::Deliver {
                    count: item.count,
                    privacy: item.privacy.clone(),
                },
            );
            if item.count > 0 {
                app.after_action()
            }
            app.channel_tools.paid.flights.insert(token, item);
        }
    }
}

pub(super) fn dialog(root: &egui::Ui, app: &mut App) -> bool {
    let state = &mut app.channel_tools.paid;
    if let Some(p) = state.pending.iter().rev().find(|p| p.count > 0)
        && view::toast(root, p)
    {
        state.undo(p.key);
    }
    if let Some(loading) = state.loading.as_ref() {
        if (loading.account, loading.generation) != (app.account.id, app.auth_generation)
            || root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            state.loading = None;
        } else {
            root.ctx().set_cursor_icon(egui::CursorIcon::Progress);
        }
        return true;
    }
    let Some(mut d) = state.dialog.take() else {
        return false;
    };
    if d.owner != (app.account.id, app.auth_generation) {
        return false;
    }
    if d.topping_up {
        if settings_store::show_reaction_topup(root, app) {
            app.channel_tools.paid.dialog = Some(d);
        } else if app.worker.is_some() && valid(app, d.key) && allowed(app, d.key) {
            d.topping_up = false;
            prepare(app, d.key, false);
            if let Some(loading) = app.channel_tools.paid.loading.as_mut() {
                loading.resume = Some(Box::new(d));
            }
        }
        return true;
    }
    if app.ayu.streamer_mode || !valid(app, d.key) || !allowed(app, d.key) {
        return false;
    }
    if d.profile && app.peer_info.chat.is_some() {
        app.channel_tools.paid.dialog = Some(d);
        return false;
    }
    d.profile = false;
    let keep = match view::show(root, app, &mut d) {
        view::Choice::Stay => true,
        view::Choice::Close => {
            d.submit(app, 0, false);
            false
        }
        view::Choice::Pay => !d.submit(app, d.amount, false),
        view::Choice::Profile(index) => {
            if let Some(peer) = d.options.people.get(index) {
                crate::ui::peer_info::open_short(
                    app,
                    peer,
                    peer.name().unwrap_or_default().to_owned(),
                );
                d.profile = true;
            }
            true
        }
    };
    if keep {
        app.channel_tools.paid.dialog = Some(d)
    }
    true
}
