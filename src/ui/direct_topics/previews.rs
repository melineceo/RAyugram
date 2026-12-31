//! The dialogs list may be showing a channel's inbox while another chat is open.
//! Keep this read-only first page separate from the current tab and its draft.
use super::{Chat, Command, DirectSources, Duration, Instant, RAyugramApp, Source, State};
use std::collections::HashMap;

const MAX_CACHED: usize = 32;
const PARALLEL: usize = 2;
const RETRY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Previews(HashMap<i64, Entry>);

struct Entry {
    snapshot: (i32, i32),
    requested: Instant,
    state: State,
}

impl Entry {
    fn loading(&self, now: Instant) -> bool {
        self.state.pending.is_some() && now.saturating_duration_since(self.requested) < RETRY
    }
}

impl Previews {
    pub(crate) fn awaiting(&self, id: i64, token: u64) -> bool {
        self.0
            .get(&id)
            .is_some_and(|p| p.state.pending == Some(token))
    }

    pub(super) fn loading(&self, id: i64) -> bool {
        self.0.get(&id).is_some_and(|p| p.loading(Instant::now()))
    }

    pub(crate) fn apply(&mut self, id: i64, token: u64, result: DirectSources) {
        if let Some(page) = self.0.get_mut(&id) {
            page.state.apply(id, token, result);
        }
    }

    pub(crate) fn invalidate(&mut self, id: i64) {
        self.0.remove(&id);
    }

    fn page(&self, id: i64, top: i32, unread: i32) -> Option<&State> {
        self.0
            .get(&id)
            .filter(|p| {
                p.snapshot == (top, unread)
                    && p.state.count.is_some()
                    && !p.state.denied
                    && !p.state.error
            })
            .map(|p| &p.state)
    }

    pub(crate) fn ready(&self, id: i64, top: i32, unread: i32) -> Option<State> {
        self.page(id, top, unread).cloned()
    }

    fn can_request(&self, id: i64, snapshot: (i32, i32), now: Instant) -> bool {
        if let Some(page) = self.0.get(&id) {
            if page.loading(now) || page.state.denied {
                return false;
            }
            if page.state.error && now.saturating_duration_since(page.requested) < RETRY {
                return false;
            }
            if page.state.count.is_some() && page.snapshot == snapshot {
                return false;
            }
        }
        self.0.values().filter(|p| p.loading(now)).count() < PARALLEL
    }

    pub(crate) fn start(&mut self, id: i64, snapshot: (i32, i32), token: u64, now: Instant) {
        if self.0.len() >= MAX_CACHED
            && !self.0.contains_key(&id)
            && let Some(oldest) = self
                .0
                .iter()
                .filter(|(_, p)| !p.loading(now))
                .min_by_key(|(_, p)| p.requested)
                .map(|(&id, _)| id)
        {
            self.invalidate(oldest);
        }
        self.0.insert(
            id,
            Entry {
                snapshot,
                requested: now,
                state: State {
                    chat: Some(id),
                    pending: Some(token),
                    ..Default::default()
                },
            },
        );
    }
}

pub(crate) fn preview<'a>(app: &'a RAyugramApp, chat: &Chat) -> Option<&'a [Source]> {
    if !chat.direct_messages || app.ayu.streamer_mode {
        return None;
    }
    let admin = app.direct_channel_admin(chat.id);
    let current = &app.direct_topics;
    if admin == Some(false) || (current.chat == Some(chat.id) && current.denied) {
        return None;
    }
    let page = (admin == Some(true))
        .then(|| {
            app.direct_previews
                .page(chat.id, chat.top_message, chat.unread)
        })
        .flatten()
        .or_else(|| {
            (current.chat == Some(chat.id) && current.count.is_some()).then_some(current)
        })?;
    (!page.rows.is_empty()).then_some(page.rows.as_slice())
}

pub(crate) fn prefetch(app: &mut RAyugramApp, id: i64, top: i32, unread: i32) {
    if app.worker.is_none()
        || app.account.id == 0
        || app.ayu.streamer_mode
        || app.direct_channel_admin(id) != Some(true)
        || (app.direct_topics.chat == Some(id) && app.direct_topics.denied)
    {
        return;
    }
    let now = Instant::now();
    if !app.direct_previews.can_request(id, (top, unread), now) {
        return;
    }
    let token = app.next_request_id();
    app.direct_previews.start(id, (top, unread), token, now);
    app.send(Command::DirectTopics {
        chat: id,
        token,
        cursor: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_page_per_inbox_does_not_overwrite_the_current_tab() {
        let mut pages = Previews::default();
        let now = Instant::now();
        pages.start(1, (12, 3), 11, now);
        assert!(pages.awaiting(1, 11));
        assert!(!pages.can_request(1, (13, 3), now));
        pages.apply(1, 12, Ok((vec![], None, 9)));
        assert!(pages.ready(1, 12, 3).is_none());
        pages.apply(1, 11, Ok((vec![], None, 2)));
        let mut active = pages.ready(1, 12, 3).unwrap();
        active.selected = Some(123);
        assert!(pages.ready(1, 12, 3).unwrap().selected.is_none());
        assert!(!pages.can_request(1, (12, 3), now));
        assert!(pages.can_request(1, (12, 0), now));
        assert!(pages.ready(1, 13, 3).is_none());
        assert!(pages.ready(2, 12, 3).is_none());
        pages.invalidate(1);
        assert!(pages.ready(1, 12, 3).is_none());
        assert_eq!(active.selected, Some(123));
    }

    #[test]
    fn bounded_reads_fail_closed_on_revoked_rights_and_retry_transient_errors() {
        let mut pages = Previews::default();
        let now = Instant::now();
        pages.start(1, (8, 0), 10, now);
        pages.start(2, (7, 0), 11, now);
        assert!(!pages.can_request(3, (8, 0), now));
        pages.apply(2, 11, Err("CHANNEL_PRIVATE".into()));
        pages.apply(1, 10, Err("timeout".into()));
        assert!(pages.can_request(3, (8, 0), now));
        assert!(!pages.can_request(2, (9, 2), now + RETRY));
        assert!(!pages.can_request(1, (8, 0), now));
        assert!(pages.can_request(1, (8, 0), now + RETRY));
        for id in 3..=50 {
            pages.start(id, (9, 0), id as u64, now + RETRY);
            pages.apply(id, id as u64, Ok((vec![], None, 0)));
        }
        assert_eq!(pages.0.len(), MAX_CACHED);
    }
}
