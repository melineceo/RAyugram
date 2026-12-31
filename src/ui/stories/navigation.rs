//! A story strip has its own reading order for the lifetime of the viewer.
//! The dialog list can be re-ranked as soon as a read receipt arrives.
use super::*;
use crate::media::stories::StoriesEntry;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Sources {
    strip: Option<Filter>,
    shown: HashMap<i64, i32>,
}

struct Filter {
    hidden: bool,
    unread_only: bool,
}

impl Filter {
    fn includes(&self, entry: &StoriesEntry, known: bool) -> bool {
        entry.in_strip
            && entry.hidden == self.hidden
            && (known || !self.unread_only || entry.counts().unread > 0)
    }
}

pub(super) fn begin(app: &mut RAyugramApp, id: i64, from_list: bool) {
    if app.ayu.disable_stories || app.ayu.streamer_mode {
        return;
    }
    let target = app.stories.iter().find(|entry| {
        if id == ARCHIVE_ROW_ID {
            entry.in_strip && entry.hidden
        } else {
            entry.chat_id == id
        }
    });
    let Some(target) = target else { return };
    let Some(first) = target.first_to_show() else {
        return;
    };
    let key = (target.chat_id, first);
    let strip = from_list.then_some(Filter {
        hidden: target.hidden,
        unread_only: target.counts().unread > 0,
    });
    let queue: Vec<_> = app
        .stories
        .iter()
        .filter(|entry| {
            entry.chat_id == target.chat_id
                || strip.as_ref().is_some_and(|f| f.includes(entry, false))
        })
        .flat_map(keys)
        .collect();
    let Some(index) = queue.iter().position(|k| *k == key) else {
        return;
    };
    start(app, queue, index, false);
    app.story_view.sources.strip = strip;
}

fn keys(entry: &StoriesEntry) -> impl Iterator<Item = (i64, i32)> {
    entry.story_ids().into_iter().map(|id| (entry.chat_id, id))
}

impl Sources {
    pub(super) fn remember(&mut self, (peer, story): (i64, i32)) {
        self.shown.insert(peer, story);
    }

    // The preview and the click target must agree, including after expiration.
    pub(super) fn landing(&self, queue: &[(i64, i32)], entry: &StoriesEntry) -> Option<usize> {
        let position = |id: i32| queue.iter().position(|k| *k == (entry.chat_id, id));
        self.shown
            .get(&entry.chat_id)
            .copied()
            .and_then(position)
            .or_else(|| entry.first_to_show().and_then(position))
    }
}

// Called on story updates only, never while drawing a video frame. Preserve
// the active item and the order of existing peers, prepend/append newcomers.
pub(crate) fn refresh_sources(app: &mut RAyugramApp) {
    let v = &mut app.story_view;
    if v.archive || v.queue.is_empty() {
        return;
    }
    let active = v.queue[v.index];
    let mut order: Vec<_> = v.queue.iter().map(|k| k.0).collect();
    order.dedup();
    let known: HashSet<_> = order.iter().copied().collect();
    let visible: HashMap<_, _> = app
        .stories
        .iter()
        .filter(|e| {
            e.chat_id == active.0
                || v.sources
                    .strip
                    .as_ref()
                    .is_some_and(|filter| filter.includes(e, known.contains(&e.chat_id)))
        })
        .map(|e| (e.chat_id, e))
        .collect();
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut passed = false;
    for e in &app.stories {
        if e.chat_id == active.0 {
            passed = true;
        } else if !known.contains(&e.chat_id) && visible.contains_key(&e.chat_id) {
            if passed {
                after.push(e.chat_id);
            } else {
                before.push(e.chat_id);
            }
        }
    }
    let queue: Vec<_> = before
        .into_iter()
        .chain(order)
        .chain(after)
        .filter_map(|peer| visible.get(&peer).copied())
        .flat_map(keys)
        .collect();
    let Some(index) = queue.iter().position(|k| *k == active) else {
        // A server-side deletion must not mark the next author's story as read.
        close(app);
        return;
    };
    v.sources
        .shown
        .retain(|peer, id| visible.get(peer).is_some_and(|e| e.contains(*id)));
    v.index = index;
    v.queue = queue;
}
