//! One peer's pinned message bar and its history section. This is a separate
//! shared-media slice. It must never replace the chat's regular history.
use crate::{
    app::{History, RAyugramApp as App},
    model::{ChatPreviewThumbnail, Message},
    telegram::{
        Command,
        channel_tools::{
            Details, PINNED_PREVIEW_SIDE, Page, Request,
            pins::{Batch, Edge, Query, Reply},
        },
    },
};
use eframe::egui;
use std::{
    cell::Cell,
    collections::HashMap,
    time::{Duration, Instant},
};

mod bar;
mod confirm;
#[cfg(test)]
mod tests;

pub(in crate::ui) use bar::show;
pub(in crate::ui) use confirm::{
    ask_all, ask_selected, can_manage, can_unpin_selected, dialog, request_pin,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Tracker {
    bottom: Option<i32>,
    clicked: Option<i32>,
    // showHistory resets the click reference. If the same quoted item is
    // already centred, the displayed pin stays put until the viewport moves.
    stationary: Option<i32>,
    jumping: Option<i32>,
}

impl Tracker {
    fn observe(&mut self, id: i32, down: bool, at_end: bool, settled: bool) {
        if !settled {
            return;
        }
        // A jump can span more than one history request. Ignore the old
        // viewport until the newly centred row has actually been laid out.
        if self.jumping.is_some() {
            return;
        }
        if down || self.clicked.is_some_and(|n| id < n) {
            self.clicked = None;
        }
        self.bottom = (!at_end).then_some(id);
    }
    fn limit(self, first: Option<i32>) -> Option<i32> {
        if let Some(id) = self.clicked.or(self.stationary) {
            if first.is_some_and(|min| id <= min) {
                return None;
            }
            return Some(self.bottom.map_or(id - 1, |n| n.min(id - 1)));
        }
        self.bottom
    }
}

#[derive(Default)]
pub(crate) struct State {
    chat: i64,
    latest: i32,
    pub(crate) history: History,
    count: usize,
    skipped: usize,
    rank_unknown: bool,
    summaries: HashMap<i32, String>,
    calls: HashMap<i32, String>,
    thumbnails: HashMap<i32, Option<egui::TextureHandle>>,
    thumbnail: Option<(u64, i32)>,
    tracker: Cell<Tracker>,
    pending: Option<(u64, Edge)>,
    pending_right: Option<i32>,
    pending_focus: Option<i32>,
    retry: Option<(Edge, Instant)>,
    panel: bool,
    back: Option<i32>,
    confirm: Option<confirm::Confirm>,
    clearing: Option<u64>,
}

impl State {
    pub(super) fn select(&mut self, chat: i64) {
        if self.chat != chat {
            *self = Self {
                chat,
                ..Default::default()
            }
        }
    }
    pub(super) fn invalidate(&mut self, chat: i64) {
        if self.chat == chat {
            let panel = self.panel;
            let clearing = self.clearing;
            *self = Self {
                chat,
                panel,
                clearing,
                ..Default::default()
            };
        }
    }
    pub(crate) fn active(&self, chat: i64) -> bool {
        self.chat == chat && self.panel
    }
    pub(crate) fn returning(&self, chat: i64) -> bool {
        self.chat == chat && self.back.is_some()
    }
    pub(crate) fn leave(&mut self) {
        self.panel = false;
        self.back = None;
        self.confirm = None;
        self.pending_focus = None;
        self.pending_right = None;
    }

    pub(crate) fn cancel_jump(&self, chat: i64, id: i32) {
        if self.chat == chat && self.tracker.get().jumping == Some(id) {
            self.tracker.set(Tracker::default());
        }
    }
    pub(crate) fn contains(&self, chat: i64, id: i32) -> bool {
        (self.chat == chat && self.latest == id) || self.loaded(chat, id)
    }
    pub(crate) fn loaded(&self, chat: i64, id: i32) -> bool {
        self.chat == chat && self.history.ids.contains(&id)
    }
    pub(crate) fn cached(&self, chat: i64, id: i32) -> Option<&Message> {
        (self.chat == chat)
            .then(|| self.history.messages.iter().find(|m| m.id == id))
            .flatten()
    }
    pub(crate) fn edited(&mut self, chat: i64, m: &Message) {
        if m.pinned
            && let Some(history) = self.stored_mut(chat)
            && let Some(item) = history.messages.iter_mut().find(|old| old.id == m.id)
        {
            *item = m.clone();
            self.summaries.insert(m.id, m.text.clone());
            self.thumbnails.remove(&m.id);
        }
    }
    pub(crate) fn stored_mut(&mut self, chat: i64) -> Option<&mut History> {
        (self.chat == chat).then_some(&mut self.history)
    }
    pub(crate) fn messages_mut(&mut self) -> (i64, &mut History) {
        (self.chat, &mut self.history)
    }
    pub(crate) fn count(&self) -> usize {
        self.count
    }
    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn confirming(&self) -> bool {
        self.confirm.is_some()
    }
    pub(crate) fn clearing(&self) -> bool {
        self.clearing.is_some()
    }
    pub(super) fn expects(&self, chat: i64, token: u64) -> bool {
        self.chat == chat
            && (self.pending.is_some_and(|(n, _)| n == token)
                || self.thumbnail.is_some_and(|(n, _)| n == token)
                || self.clearing == Some(token))
    }
    fn first(&self) -> Option<i32> {
        self.history.messages.front().map(|m| m.id)
    }
    fn last(&self) -> Option<i32> {
        self.history.messages.back().map(|m| m.id)
    }
    fn oldest(&self) -> Option<i32> {
        self.first().filter(|_| !self.history.has_older)
    }
    fn selected(&self) -> Option<(usize, &Message)> {
        let tracker = self.tracker.get();
        let limit = tracker.limit(self.oldest()).unwrap_or(i32::MAX);
        let index = self
            .history
            .messages
            .partition_point(|m| m.id <= limit)
            .saturating_sub(1);
        self.history.messages.get(index).map(|m| {
            (
                if self.rank_unknown {
                    0
                } else {
                    self.skipped + index
                },
                m,
            )
        })
    }
    fn nearest(&self, id: i32) -> Option<i32> {
        self.history
            .messages
            .iter()
            .min_by_key(|m| m.id.abs_diff(id))
            .map(|m| m.id)
    }

    // Fetch each missing neighbour at most once for this click. Requests for
    // a different edge may still be in flight when the user presses RMB.
    fn next_target(&self, from: i32) -> Result<i32, Edge> {
        if from >= self.latest {
            self.oldest().ok_or(Edge::Oldest)
        } else {
            self.history
                .messages
                .iter()
                .find(|m| m.id > from)
                .map(|m| m.id)
                .ok_or(Edge::After(from))
        }
    }
    fn around(&self, id: i32) -> bool {
        !self.history.messages.is_empty()
            && (!self.history.has_older || self.first().is_some_and(|n| id >= n))
            && (!self.history.has_newer || self.last().is_some_and(|n| id <= n))
    }
    pub(crate) fn track(
        &self,
        chat: i64,
        bottom: Option<i32>,
        scroll_delta: f32,
        at_end: bool,
        target: Option<i32>,
        jump_offset: bool,
    ) -> bool {
        if self.chat != chat || self.panel {
            return false;
        }
        let Some(id) = bottom.filter(|&id| id > 0) else {
            return false;
        };
        let mut tracker = self.tracker.get();
        let before = tracker;
        if target.is_some() {
            if tracker.jumping != target {
                let previous = tracker.clicked.take().or(tracker.stationary);
                tracker.stationary = previous.filter(|&clicked| target == Some(clicked));
            }
            tracker.jumping = None;
        }
        if scroll_delta.abs() > 0.5 {
            tracker.stationary = None;
        }
        tracker.observe(
            id,
            scroll_delta > 0.5,
            at_end,
            target.is_none() && !jump_offset,
        );
        self.tracker.set(tracker);
        before != tracker
    }
    fn edge_needed(&self) -> Option<Edge> {
        if !self.history.initialized {
            return Some(Edge::Latest);
        }
        let limit = self.tracker.get().limit(self.oldest());
        match limit {
            None if self.history.has_newer => Some(Edge::Latest),
            Some(id) if !self.around(id) => Some(Edge::Around(id)),
            _ => None,
        }
    }
    fn merge(&mut self, edge: Edge, mut page: Batch) {
        let old_len = self.history.messages.len();
        let len = page.messages.len();
        self.count = page.count.max(len);
        if len == 0 && self.count == 0 {
            self.history = History::default();
            self.history.initialized = true;
            self.summaries.clear();
            self.calls.clear();
            self.thumbnails.clear();
            self.latest = 0;
            return;
        }
        self.summaries.extend(page.summaries);
        self.calls.extend(page.calls);
        match edge {
            Edge::Before(before) => {
                page.messages.retain(|m| m.id < before);
                let added = page.messages.len();
                self.skipped = self.skipped.saturating_sub(added);
                if self.rank_unknown && added < crate::telegram::channel_tools::pins::LIMIT {
                    self.rank_unknown = false;
                }
                self.history.prepend(
                    page.messages,
                    added > 0 && (self.rank_unknown || self.skipped > 0),
                );
            }
            Edge::After(after) => {
                page.messages.retain(|m| m.id > after);
                let added = page.messages.len();
                let more = added > 0
                    && self.skipped + old_len + added < self.count
                    && page.messages.last().is_none_or(|m| m.id < self.latest);
                self.history.append(page.messages, more);
                self.skipped += (old_len + added).saturating_sub(self.history.messages.len());
            }
            _ => {
                let rest = self.count.saturating_sub(len);
                self.skipped = match edge {
                    Edge::Latest => rest,
                    Edge::Oldest => 0,
                    _ if page.messages.last().is_some_and(|m| m.id == self.latest) => rest,
                    _ => rest.saturating_sub(page.skipped_newer.unwrap_or(rest)),
                };
                self.rank_unknown = matches!(edge, Edge::Around(_))
                    && rest > 0
                    && page.skipped_newer.is_none()
                    && page.messages.last().is_some_and(|m| m.id != self.latest)
                    && page.messages.len() >= crate::telegram::channel_tools::pins::LIMIT;
                let revisions = self.history.replacements;
                self.history = History::default();
                self.history.replacements = revisions;
                self.history
                    .insert_initial(page.messages, self.rank_unknown || self.skipped > 0);
                self.history.has_newer = self.skipped < rest;
            }
        }
        if !self.history.has_newer
            && let Some(id) = self.last()
        {
            self.latest = id;
            self.skipped = self.count.saturating_sub(self.history.messages.len());
            self.rank_unknown = false;
        }
        self.count = self.count.max(self.history.messages.len());
        let ids = &self.history.ids;
        self.summaries.retain(|k, _| ids.contains(k));
        self.calls.retain(|k, _| ids.contains(k));
        self.thumbnails
            .retain(|k, _| ids.contains(k) || *k == self.latest);
    }
}

pub(crate) fn active(app: &App, chat: i64) -> bool {
    app.channel_tools.pins.active(chat) && app.discussion(chat).is_none()
}

fn texture(ctx: &egui::Context, thumb: &ChatPreviewThumbnail) -> egui::TextureHandle {
    let side = PINNED_PREVIEW_SIDE as usize;
    let image = egui::ColorImage::from_rgba_unmultiplied([side; 2], &thumb.pixels);
    ctx.load_texture(
        "pinned-message-preview",
        image,
        egui::TextureOptions::LINEAR,
    )
}

pub(super) fn details(app: &mut App, chat: i64, details: &Details) {
    let state = &mut app.channel_tools.pins;
    state.select(chat);
    if let Some(pin) = details.pinned.as_ref() {
        state.latest = pin.id as i32;
        state.thumbnails.insert(
            state.latest,
            details
                .pinned_thumbnail
                .as_ref()
                .map(|thumb| texture(&app.context, thumb)),
        );
    } else if state.panel {
        state.leave();
        stop_search(app);
    }
}

fn send(app: &mut App, chat: i64, query: Query) {
    if app.worker.is_none() || app.channel_tools.pins.chat != chat {
        return;
    }
    let token = app.next_request_id();
    let state = &mut app.channel_tools.pins;
    match query {
        Query::Slice(edge) => {
            if state.pending.is_some()
                || state
                    .retry
                    .is_some_and(|(failed, deadline)| failed == edge && Instant::now() < deadline)
            {
                return;
            }
            state.pending = Some((token, edge));
            state.retry = None;
        }
        Query::Thumbnail(id) => {
            if state.thumbnail.is_some() || state.thumbnails.contains_key(&id) {
                return;
            }
            state.thumbnail = Some((token, id));
        }
        Query::UnpinAll { .. } | Query::UnpinSelected { .. } => {
            if state.clearing.is_some() {
                return;
            }
            state.clearing = Some(token);
        }
    }
    app.send(Command::ChannelTools {
        chat,
        token,
        request: Request::Pins(query),
    });
}

fn jump(app: &mut App, chat: i64, id: i32, left: bool) {
    let state = &app.channel_tools.pins;
    let mut tracker = state.tracker.get();
    let first = state
        .cached(chat, id)
        .and_then(|m| m.grouped_id)
        .and_then(|g| {
            state
                .history
                .messages
                .iter()
                .find(|m| m.grouped_id == Some(g))
        })
        .map_or(id, |m| m.id);
    tracker.clicked = left.then_some(first);
    tracker.stationary = None;
    tracker.bottom = Some(id);
    tracker.jumping = Some(id);
    app.open_search_message(chat, id);
    app.channel_tools.pins.tracker.set(tracker);
}

fn next(app: &mut App, chat: i64, from: i32, completed: Option<Edge>) {
    let state = &mut app.channel_tools.pins;
    match state.next_target(from) {
        Ok(id) => jump(app, chat, id, false),
        Err(edge) if Some(edge) != completed => {
            state.pending_right = Some(from);
            send(app, chat, Query::Slice(edge));
        }
        Err(_) => {}
    }
}

pub(crate) fn id(key: &'static str, chat: i64) -> egui::Id {
    egui::Id::unique(("pinned-section", key, chat))
}

fn highlight(app: &App, chat: i64, message: i32) {
    app.context
        .data_mut(|data| data.insert_temp(id("history-target-message", chat), message));
    app.context.request_repaint();
}

pub(crate) fn focus(app: &mut App, chat: i64, target: i32) {
    if !active(app, chat) {
        return;
    }
    let state = &mut app.channel_tools.pins;
    state.pending_focus = None;
    if state.around(target)
        && let Some(message) = state.nearest(target)
    {
        highlight(app, chat, message);
    } else {
        state.pending_focus = Some(target);
        send(app, chat, Query::Slice(Edge::Around(target)));
    }
}

pub(in crate::ui) fn open(app: &mut App, chat: i64, target: i32) {
    if app.selected_chat != Some(chat) || app.discussion(chat).is_some() {
        return;
    }
    app.emoji_panel.change_chat();
    stop_search(app);
    let state = &mut app.channel_tools.pins;
    state.panel = true;
    state.back = None;
    state.pending_right = None;
    if target > 0 {
        focus(app, chat, target);
    } else {
        send(app, chat, Query::Slice(Edge::Latest));
    }
    app.context.request_repaint();
}

pub(crate) fn stop_search(app: &mut App) {
    if app.chat_search_active {
        app.chat_search_active = false;
        app.chat_search.clear();
        app.channel_tools.search = Default::default();
        app.set_global_search(None);
    }
}

pub(crate) fn close(app: &mut App) {
    app.channel_tools.pins.leave();
    stop_search(app);
    app.emoji_panel.change_chat();
    app.context.request_repaint();
}

pub(crate) fn original(app: &mut App, chat: i64, message: i32) {
    if !active(app, chat) {
        return;
    }
    close(app);
    app.open_search_message(chat, message);
    app.channel_tools.pins.back = Some(message);
}

pub(crate) fn back(app: &mut App, chat: i64) -> bool {
    if app.discussion(chat).is_some() || !app.channel_tools.pins.returning(chat) {
        return false;
    }
    if let Some(message) = app.channel_tools.pins.back.take() {
        open(app, chat, message);
        return true;
    }
    false
}

pub(in crate::ui) fn page(app: &mut App, chat: i64, newer: bool) {
    let state = &app.channel_tools.pins;
    if state.pending.is_some() || !state.active(chat) {
        return;
    }
    let edge = if newer && state.history.has_newer {
        state.last().map(Edge::After)
    } else if !newer && state.history.has_older {
        state.first().map(Edge::Before)
    } else {
        None
    };
    if let Some(edge) = edge {
        send(app, chat, Query::Slice(edge));
    }
}

pub(in crate::ui) fn latest(app: &mut App, chat: i64) {
    let state = &mut app.channel_tools.pins;
    if state.history.has_newer {
        state.pending_focus = Some(state.latest);
        send(app, chat, Query::Slice(Edge::Latest));
    } else {
        app.context
            .data_mut(|d| d.insert_temp(id("history-to-bottom", chat), true));
        app.context.request_repaint();
    }
}

pub(in crate::ui) fn refresh(app: &mut App, chat: &crate::model::Chat) {
    super::ensure_details(app, chat);
    let state = &app.channel_tools.pins;
    if !state.history.initialized && state.latest > 0 {
        send(app, chat.id, Query::Slice(Edge::Latest));
    }
}

pub(super) fn receive(app: &mut App, chat: i64, token: u64, result: Result<Page, String>) {
    let state = &mut app.channel_tools.pins;
    if state.chat != chat {
        return;
    }
    if let Some((_, id)) = state.thumbnail.take_if(|(n, _)| *n == token) {
        if state.history.ids.contains(&id) {
            let value = match result {
                Ok(Page::Pins(Reply::Thumbnail(Some(thumb)))) => {
                    Some(texture(&app.context, &thumb))
                }
                _ => None,
            };
            state.thumbnails.insert(id, value);
        }
        return;
    }
    if state.clearing == Some(token) {
        state.clearing = None;
        if let Ok(Page::Pins(Reply::Unpinned { error, .. })) = result {
            // The worker also broadcasts completed ids to every open window.
            if let Some(error) = error {
                app.global_error = Some(error);
            }
        } else if let Ok(Page::Pins(Reply::Cleared)) = result {
            if let Some(history) = app.histories.get_mut(&chat) {
                for m in &mut history.messages {
                    m.pinned = false;
                }
            }
            if state.panel {
                close(app);
            }
        } else if let Err(error) = result {
            app.global_error = Some(error);
        }
        super::invalidate_details(app, chat);
        return;
    }
    let Some((_, edge)) = state.pending.take_if(|(n, _)| *n == token) else {
        return;
    };
    match result {
        Ok(Page::Pins(Reply::Slice(mut batch))) => {
            // MessageEmpty rows have no usable anchor for another page.
            // Preserve the current slice and back off instead of spinning.
            if batch.messages.is_empty()
                && batch.count > 0
                && !matches!(edge, Edge::After(_) | Edge::Before(_))
            {
                state.pending_focus = None;
                state.pending_right = None;
                state.retry = Some((edge, Instant::now() + Duration::from_secs(8)));
                if state.panel && !state.history.initialized {
                    close(app);
                }
                app.context.request_repaint_after(Duration::from_secs(8));
                return;
            }
            if let Edge::After(anchor) = edge
                && state.pending_right == Some(anchor)
                && !batch.messages.iter().any(|m| m.id > anchor)
            {
                state.pending_right = None;
            }
            for item in &mut batch.messages {
                item.reactions.set_self_peer_id(app.account.id);
            }
            app.request_saved_authors(chat, &batch.messages);
            let state = &mut app.channel_tools.pins;
            state.merge(edge, batch);
            if state.count == 0 {
                if state.panel {
                    close(app);
                }
                if let Some(details) = app.channel_tools.details.as_mut() {
                    details.pinned = None;
                }
                return;
            }
            if state.panel {
                if let Some(id) = state.pending_focus.take() {
                    if state.around(id) || matches!(edge,Edge::Around(anchor) if id==anchor) {
                        if let Some(target) = state.nearest(id) {
                            highlight(app, chat, target);
                        }
                    } else {
                        focus(app, chat, id);
                    }
                }
            } else if let Some(from) = state.pending_right.take() {
                if app.selected_chat == Some(chat) && app.discussion(chat).is_none() {
                    next(app, chat, from, Some(edge));
                }
            }
        }
        Err(error) => {
            state.pending_right = None;
            state.pending_focus = None;
            state.retry = Some((edge, Instant::now() + Duration::from_secs(8)));
            if state.panel {
                if !state.history.initialized {
                    close(app);
                }
                app.global_error = Some(error);
            }
            app.context.request_repaint_after(Duration::from_secs(8));
        }
        _ => {}
    }
    app.context.request_repaint();
}
