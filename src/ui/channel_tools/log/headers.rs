//! HistoryView::Message::refreshTopicButton and refreshRightBadge for
//! recent actions. Looking up a forum title must not open its history.
use super::*;
use crate::{
    telegram::forum::{GENERAL, Topic},
    ui::chats::forum_badge,
};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

mod tags;

#[derive(Default)]
pub(super) struct State {
    group: bool,
    forum: bool,
    topics: HashMap<i32, Arc<Topic>>,
    requested: HashSet<i32>,
    queue: BTreeSet<i32>,
    loading: Option<(u64, Vec<i32>)>,
    retry: Option<Instant>,
    roles: HashMap<i64, admins::Role>,
    own: Option<admins::Participant>,
    pub(super) open: Option<i32>,
    pub(super) jumped: bool,
    pub(super) jump_to: Option<i64>,
    pub(super) info: Option<tags::Info>,
}

impl State {
    pub(super) fn reset_roster(&mut self) {
        self.roles.clear();
        self.own = None;
        self.info = None;
    }
    pub(super) fn observe(&mut self, user: &admins::Participant) {
        self.roles.insert(user.id, user.role.clone());
        if user.is_self {
            self.own = Some(user.clone());
        }
    }
    pub(super) fn index(&mut self, batch: &Batch) {
        if !self.forum {
            return;
        }
        for part in batch.events.iter().filter_map(|event| event.part.as_ref()) {
            self.remember(part.topic);
        }
    }
    fn remember(&mut self, id: Option<i32>) {
        let id = id.unwrap_or(GENERAL);
        if id > 0 && self.requested.insert(id) {
            self.queue.insert(id);
        }
    }
    fn batch(&self) -> Vec<i32> {
        self.queue.iter().copied().take(100).collect()
    }
    fn begin(&mut self, token: u64, ids: Vec<i32>) {
        for id in &ids {
            self.queue.remove(id);
        }
        self.loading = Some((token, ids));
    }
    pub(super) fn same_author(&self, a: &log::Part, b: &log::Part) -> bool {
        a.author.id == b.author.id && a.topic.unwrap_or(GENERAL) == b.topic.unwrap_or(GENERAL)
    }
    pub(super) fn expects(&self, token: u64) -> bool {
        self.loading.as_ref().is_some_and(|(t, _)| *t == token)
    }
    pub(super) fn receive(&mut self, token: u64, result: Result<Page, String>) -> bool {
        let Some((_, ids)) = self.loading.take_if(|(t, _)| *t == token) else {
            return false;
        };
        match result {
            Ok(Page::LogTopics(rows)) => {
                for topic in rows {
                    if ids.contains(&topic.id) {
                        self.topics.insert(topic.id, Arc::new(topic));
                    }
                }
                self.retry = None;
                true
            }
            Err(error)
                if !error.contains("CHANNEL_PRIVATE") && !error.contains("CHAT_ADMIN_REQUIRED") =>
            {
                self.retry = Some(Instant::now() + Duration::from_secs(30));
                self.queue.extend(ids);
                false
            }
            _ => false,
        }
    }
    pub(super) fn header(&self, ui: &egui::Ui, app: &App, part: &log::Part, max: f32) -> Header {
        let badge = self
            .group
            .then(|| tags::Badge::new(ui, self.roles.get(&part.author.id), max))
            .flatten();
        let topic = self
            .forum
            .then(|| self.topics.get(&part.topic.unwrap_or(GENERAL)).cloned())
            .flatten()
            .map(|topic| {
                let width = forum_badge::width(ui, app, &topic).min(max);
                (topic, width)
            });
        Header { badge, topic }
    }
}

impl Screen {
    pub(super) fn prepare_headers(&mut self, app: &mut App, chat: &Chat) {
        let forum =
            chat.forum && !super::super::menu_rights(app, chat.id).is_some_and(|r| r.forum_tabs);
        self.headers.group = !self.broadcast;
        if self.headers.forum != forum {
            self.headers.forum = forum;
            if forum {
                for part in self.pages.rows.values().filter_map(|row| row.part.as_ref()) {
                    self.headers.remember(part.topic);
                }
            }
            self.view.invalidate();
        }
        let state = &mut self.headers;
        if !forum
            || state.loading.is_some()
            || state.queue.is_empty()
            || app.ayu.streamer_mode
            || state
                .retry
                .is_some_and(|deadline| deadline > Instant::now())
        {
            return;
        }
        if app.forum.chat == Some(chat.id) {
            for topic in &app.forum.topics {
                if state.queue.remove(&topic.id) {
                    state.topics.insert(topic.id, Arc::new(topic.clone()));
                    self.view.invalidate();
                }
            }
        }
        let ids = state.batch();
        if !ids.is_empty()
            && let Some(token) = self.send(app, Request::LogTopics(ids.clone()))
        {
            self.headers.begin(token, ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forum_header_lookup_is_bounded_retryable_and_bound_to_the_request() {
        let mut state = State {
            forum: true,
            ..Default::default()
        };
        for id in 1..=104 {
            state.remember(Some(id));
            state.remember(None);
            state.remember(Some(id));
        }
        state.remember(Some(0));
        assert_eq!(state.queue.len(), 104);
        let ids = state.batch();
        assert_eq!(ids, (1..=100).collect::<Vec<_>>());
        state.begin(11, ids);
        assert_eq!(state.queue.len(), 4);
        assert!(!state.receive(10, Ok(Page::LogTopics(vec![]))));
        assert!(state.expects(11));
        assert!(!state.receive(11, Err("TIMEOUT".into())));
        assert!(state.retry.is_some());
        assert_eq!(state.queue.len(), 104);
        state.begin(12, state.batch());
        assert!(state.receive(12, Ok(Page::LogTopics(vec![]))));
        assert!(state.retry.is_none());
        state.remember(Some(1));
        assert_eq!(state.batch(), [101, 102, 103, 104]);
        state.begin(13, state.batch());
        assert!(!state.receive(13, Err("CHANNEL_PRIVATE".into())));
        assert!(state.queue.is_empty() && !state.expects(13));
    }
}

#[derive(Default)]
pub(super) struct Header {
    badge: Option<tags::Badge>,
    topic: Option<(Arc<Topic>, f32)>,
}
impl Header {
    pub(super) fn rank_width(&self) -> f32 {
        self.badge.as_ref().map_or(0., |badge| badge.width() + 8.)
    }
    pub(super) fn topic_width(&self) -> f32 {
        self.topic.as_ref().map_or(0., |(_, width)| *width)
    }
    pub(super) fn topic_height(&self) -> f32 {
        if self.topic.is_some() {
            forum_badge::height() + 6.
        } else {
            0.
        }
    }
    pub(super) fn paint(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        id: Id,
        at: egui::Pos2,
        width: f32,
        state: &mut State,
        author: &log::Person,
    ) {
        if app.ayu.streamer_mode {
            return;
        }
        if let Some(badge) = &self.badge
            && badge.paint(ui, id, at + vec2(width, 0.))
        {
            state.info = Some(tags::Info::new(badge, author));
        }
        if let Some((topic, _)) = &self.topic {
            let r = Rect::from_min_size(at + vec2(0., 21.), vec2(width, forum_badge::height()));
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(id.with("topic"))
                    .max_rect(r)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let hit = forum_badge::draw(&mut pane, app, topic, width, false);
            if hit.clicked {
                state.open = Some(topic.id);
            }
            if let Some(icon) = hit.load {
                app.emoji_panel.media.request_preview(&icon);
                for command in std::mem::take(&mut app.emoji_panel.media.commands) {
                    app.send(command);
                }
            }
        }
    }
}
