//! HistoryView::CornerButtons stores a trail of message ids per open history.
//! A page replacement may evict the origin. Keep its id, not the message or
//! its media, so a return can load the original context again.
use super::RAyugramApp;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Stack {
    origins: Vec<i32>,
    // The context loader has one outstanding request for this pane.
    pending: Option<i32>,
}

impl Stack {
    pub(super) fn clear(&mut self) {
        self.origins.clear();
        self.cancel_pending();
    }

    pub(super) fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub(super) fn deleted(&mut self, ids: &HashSet<i32>) {
        self.origins.retain(|id| !ids.contains(id));
        self.pending.take_if(|id| ids.contains(id));
    }

    pub(super) fn reached(&mut self, target: i32) {
        while self.origins.last() == Some(&target) {
            self.origins.pop();
        }
        if let Some(origin) = self.pending.take() {
            self.remember(origin);
        }
    }

    fn remember(&mut self, origin: i32) {
        if self.origins.last() != Some(&origin) {
            self.origins.push(origin);
        }
    }
}

impl RAyugramApp {
    pub(super) fn regular_history(&self, chat: i64) -> bool {
        self.selected_chat == Some(chat)
            && self.discussion(chat).is_none()
            && !self.channel_tools.pins.active(chat)
            && !self.scheduled.active(chat)
            && self.history_menu.deleted != Some(chat)
            && self.forum.topic_id(chat).is_none()
            && self.direct_topics.peer(chat, None).is_none()
    }

    pub(crate) fn reply_return(&self, chat: i64) -> Option<i32> {
        let id = self.reply_returns.origins.last().copied()?;
        self.regular_history(chat).then_some(id)
    }

    pub(crate) fn follow_reply(&mut self, chat: i64, origin: i32, target: i32) {
        if !self.regular_history(chat)
            || origin <= 0
            || target <= 0
            || target == origin
            || self.message(chat, origin).is_none_or(|m| m.local_deleted)
        {
            self.open_saved_original(chat, target);
            return;
        }
        self.pending_open_peer = None;
        self.open_search_message(chat, target);
        if matches!(self.pending_search_context, Some((peer, id, _)) if (peer, id) == (chat, target))
        {
            self.reply_returns.pending = Some(origin);
        } else if self.message(chat, target).is_some() {
            self.reply_returns.remember(origin);
        }
    }

    pub(crate) fn passed_reply(&mut self, chat: i64, origin: i32) {
        if self.reply_return(chat) == Some(origin) && self.pending_search_context.is_none() {
            self.reply_returns.origins.pop();
            self.context.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests;
