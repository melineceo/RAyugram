//! HistoryView::TranslateTracker. The initial pass runs in history order.
//! Visible messages and their resolved replies then refresh the sample in
//! batches. Recognition stays local even when an external provider is selected.
use super::{Message, RAyugramApp as App, languages, offered_language};
use crate::ui::emoji_panel::emoji;
use eframe::egui;
use std::collections::HashMap;

type Key = (i64, i32);
const ENOUGH: usize = 10;
const MAX_CHECK: usize = 100;

struct Sample {
    text: String,
    language: Option<String>,
    generation: u64,
    processed: bool,
}

#[derive(Default)]
pub(super) struct Tracker {
    items: HashMap<Key, Sample>,
    generation: u64,
    limit: usize,
    initial: Option<(usize, i32, i32, u64)>,
    // Keep only the IDs of the current viewport, not a second message history.
    visible: Vec<(i32, Option<i64>)>,
    replies: usize,
    updated: bool,
    skip: Vec<String>,
    pub(super) offered: Option<String>,
    pub(super) automatic: bool,
}

pub(in crate::ui) fn candidate(message: &Message, automatic: bool) -> bool {
    if message.id <= 0
        || message.is_service
        || message.text_is_card_title()
        || message.local_deleted
        || (!automatic && message.filter_meta.out.unwrap_or(message.outgoing))
        || message.filter_meta.empty_original
    {
        return false;
    }
    let mut text = message.text.trim_start();
    while !text.is_empty() {
        let Some(icon) = emoji::find(text) else {
            return true;
        };
        text = text[usize::from(icon.byte_len)..].trim_start();
    }
    false
}

impl Tracker {
    fn record(&mut self, peer: i64, m: &Message) {
        let key = (peer, m.id);
        if let Some(entry) = self.items.get_mut(&key) {
            entry.generation = self.generation;
            if entry.text == m.text {
                return;
            }
        }
        self.updated = true;
        self.items.insert(
            key,
            Sample {
                text: m.text.clone(),
                language: None,
                generation: self.generation,
                processed: false,
            },
        );
    }
    fn add(&mut self, app: &App, chat: i64, m: &Message) {
        if let Some(reply) = &m.reply_to {
            let peer = reply.peer_id.unwrap_or(chat);
            let automatic = if peer == chat {
                self.automatic
            } else {
                app.chats
                    .iter()
                    .chain(&app.archived_chats)
                    .any(|c| c.id == peer && c.auto_translation)
            };
            let id = reply.message_id;
            if let Some(parent) = app
                .message(peer, id)
                .or_else(|| Some(&app.reply_previews.get(&(peer, id))?.as_ref()?.message))
                && candidate(parent, automatic)
            {
                // Dependencies are limited to one level, even for loops.
                self.record(peer, parent);
            }
        }
        self.record(chat, m);
    }
    fn finish(&mut self, previous: usize) {
        let added = self.items.len().saturating_sub(previous);
        if added == 0 {
            return;
        }
        self.limit = self.limit.max(ENOUGH + added);
        while self.items.len() > self.limit {
            let oldest = self.items.values().map(|i| i.generation).min().unwrap();
            self.items.retain(|_, item| item.generation != oldest);
        }
    }
    pub(super) fn seed(&mut self, app: &App, chat: i64, automatic: bool) {
        if self.automatic != automatic {
            *self = Self {
                automatic,
                ..Default::default()
            };
        }
        let Some(h) = app.histories.get(&chat) else {
            return;
        };
        let key = (
            h.messages.len(),
            h.messages.front().map_or(0, |m| m.id),
            h.messages.back().map_or(0, |m| m.id),
            h.replacements,
        );
        if self.initial == Some(key) {
            return;
        }
        let replaced = self
            .initial
            .replace(key)
            .is_some_and(|old| old.3 != h.replacements);
        let before = self.items.len();
        if replaced {
            // Revisit the visible range on the next paint even if its IDs
            // stayed the same. Leave recognized, unchanged samples intact.
            self.visible.clear();
        }
        self.items.retain(|&(peer, id), sample| {
            if peer != chat {
                return true;
            }
            if !h.ids.contains(&id) {
                return app
                    .reply_previews
                    .get(&(peer, id))
                    .is_some_and(Option::is_some);
            }
            !replaced
                || h.messages
                    .iter()
                    .find(|m| m.id == id)
                    .is_some_and(|m| m.text == sample.text && candidate(m, automatic))
        });
        if replaced && self.items.is_empty() {
            self.offered = None;
        }
        self.updated |= before != self.items.len();
        if self.items.len() >= ENOUGH {
            return;
        }
        self.generation += 1;
        let previous = self.items.len();
        for m in h.messages.iter().take(MAX_CHECK) {
            if candidate(m, automatic) {
                self.add(app, chat, m);
                if self.items.len() >= ENOUGH {
                    break;
                }
            }
        }
        self.finish(previous);
    }
    fn visible(&mut self, app: &App, chat: i64, ids: Vec<(i32, Option<i64>)>) -> bool {
        if self.visible == ids && self.replies == app.reply_previews.len() {
            return false;
        }
        self.replies = app.reply_previews.len();
        self.generation += 1;
        let previous = self.items.len();
        for &(id, _) in &ids {
            if let Some(m) = app.message(chat, id) {
                self.add(app, chat, m);
            }
        }
        self.visible = ids;
        self.finish(previous);
        self.items.values().any(|s| !s.processed)
    }
    pub(super) fn update(&mut self, ctx: &egui::Context, skip: &[String]) {
        if !self.updated && self.skip == skip {
            return;
        }
        // Windows ELS is synchronous. Keep its work bounded on the render thread.
        if let Some(sample) = self.items.values_mut().find(|s| !s.processed) {
            sample.language = languages::recognize(&sample.text);
            sample.processed = true;
            if self.items.values().any(|s| !s.processed) {
                ctx.request_repaint();
                return;
            }
        }
        if self.items.len() >= 6 {
            self.offered = offered_language(self.items.values().map(|s| s.language.clone()), skip);
        }
        self.skip.clear();
        self.skip.extend_from_slice(skip);
        self.updated = false;
    }
    #[cfg(test)]
    pub(super) fn recognized(&mut self, peer: i64, m: &Message, language: &str) {
        self.record(peer, m);
        let item = self.items.get_mut(&(peer, m.id)).unwrap();
        item.processed = true;
        item.language = Some(language.into());
        self.limit = ENOUGH * 2;
    }
}

pub(in crate::ui) fn observe(
    ctx: &egui::Context,
    app: &mut App,
    chat: i64,
    ids: Vec<(i32, Option<i64>)>,
) {
    if app.translation.chat != Some(chat)
        || !app.settings.translation.chats
        || app.ayu.streamer_mode
    {
        return;
    }
    let mut tracker = std::mem::take(&mut app.translation.tracker);
    if tracker.visible(app, chat, ids) {
        ctx.request_repaint();
    }
    app.translation.tracker = tracker;
    if app.translation.active(chat) {
        let ids: Vec<_> = app
            .translation
            .tracker
            .visible
            .iter()
            .map(|(id, _)| *id)
            .collect();
        super::request_text(app, chat, &ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{ReplyPreview, ReplyTo},
        ui::chats::tests::text_message,
    };
    fn incoming(id: i32) -> Message {
        let mut m = text_message(id);
        m.outgoing = false;
        m
    }
    #[test]
    fn original_flags_caption_and_emoji_match_history_item() {
        let mut m = text_message(1);
        assert!(!candidate(&m, false));
        assert!(candidate(&m, true));
        m.filter_meta.out = Some(false);
        assert!(candidate(&m, false));
        m.text = " \t👨‍👩‍👧‍👧   🔥\n💯 ".into();
        assert!(!candidate(&m, false));
        m.text.push('!');
        assert!(candidate(&m, false));
        m.text = "Видео".into();
        m.filter_meta.empty_original = true;
        assert!(!candidate(&m, true));
        m.filter_meta.empty_original = false;
        m.is_service = true;
        assert!(!candidate(&m, true));
    }
    #[test]
    fn sampling_moves_by_whole_viewports_and_reuses_unedited_messages() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        let h = app.histories.entry(4).or_default();
        for id in 1..=30 {
            h.messages.push_back(incoming(id));
            h.ids.insert(id);
        }
        let mut t = Tracker::default();
        t.seed(&app, 4, false);
        assert_eq!(t.items.len(), 10);
        assert!(t.items.contains_key(&(4, 1)) && !t.items.contains_key(&(4, 30)));
        let ids = |a, b| (a..=b).map(|id| (id, None)).collect();
        t.visible(&app, 4, ids(11, 20));
        assert_eq!(t.items.len(), 20);
        t.visible(&app, 4, ids(19, 23));
        assert_eq!(t.items.len(), 13);
        let generation = t.generation;
        assert!(!t.visible(&app, 4, ids(19, 23)));
        assert_eq!(generation, t.generation);
        let m = &mut app.histories.get_mut(&4).unwrap().messages[22];
        m.text = "Changed".into();
        m.edit_date = Some(314);
        t.visible(&app, 4, vec![(23, Some(314))]);
        assert_eq!(t.items[&(4, 23)].text, "Changed");
        assert!(app.translation.pending.is_none());
    }
    #[test]
    fn same_id_refresh_rechecks_metadata_and_text_without_recognizing_the_rest_again() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        let h = app.histories.entry(4).or_default();
        h.insert_initial((1..=12).map(incoming).collect(), false);
        let mut tracker = Tracker::default();
        tracker.seed(&app, 4, false);
        tracker.recognized(4, &incoming(2), "en");
        let visible = vec![(12, None)];
        assert!(tracker.visible(&app, 4, visible.clone()));
        let h = app.histories.get_mut(&4).unwrap();
        let mut own = incoming(1);
        own.filter_meta.out = Some(true);
        h.push(own);
        let mut new = incoming(12);
        new.text = "New text, unchanged edit timestamp".into();
        h.push(new);
        tracker.seed(&app, 4, false);
        tracker.visible(&app, 4, visible);
        assert!(!tracker.items.contains_key(&(4, 1)));
        assert_eq!(
            tracker.items[&(4, 12)].text,
            "New text, unchanged edit timestamp"
        );
        assert_eq!(tracker.items[&(4, 2)].language.as_deref(), Some("en"));
        assert!(tracker.items[&(4, 2)].processed);
        let generation = tracker.generation;
        tracker.seed(&app, 4, false);
        assert_eq!(generation, tracker.generation);
        app.translation.tracker = tracker;
        app.close_chat();
        assert!(app.translation.tracker.items.is_empty());
    }
    #[test]
    fn initial_scan_stops_at_100_and_counts_resolved_replies_once() {
        let ctx = egui::Context::default();
        let mut app = App::isolated(&ctx);
        let h = app.histories.entry(4).or_default();
        for id in 1..=110 {
            let mut m = if id <= 98 {
                text_message(id)
            } else {
                incoming(id)
            };
            m.reply_to = Some(ReplyTo {
                message_id: 99,
                peer_id: Some(8),
                top_message_id: None,
                manual_quote: false,
                quote_text: None,
                quote_entities: vec![],
            });
            h.messages.push_back(m);
            h.ids.insert(id);
        }
        app.reply_previews.insert(
            (8, 99),
            Some(ReplyPreview {
                message: incoming(99),
            }),
        );
        let mut t = Tracker::default();
        t.seed(&app, 4, false);
        assert_eq!(t.items.len(), 3);
        assert!(t.items.contains_key(&(4, 99)) && t.items.contains_key(&(8, 99)));
        assert!(!t.items.contains_key(&(4, 101)));
    }
}
