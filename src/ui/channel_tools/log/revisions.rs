//! AyuGram's MessageHistory::Section for a single edited post.
//! The date, text selection and userpic layout are shared with AdminLog.
//! Local row ids are never Telegram event/message ids or moderation targets.
use super::*;
use crate::{
    ayu::database::RevisionReceiver,
    model::{Message, MessageRevision},
    telegram::channel_tools::log::{Part, Person},
    text::entities::TextWithEntities,
};
use std::{
    collections::HashMap,
    sync::{Arc, mpsc::TryRecvError},
};

pub(super) struct Source {
    account: (i64, u64),
    message: i32,
    protected: bool,
    pub(super) pending: Option<RevisionReceiver>,
    before: Option<i64>,
    pub(super) signatures: HashMap<i64, String>,
}

impl Source {
    pub(super) fn matches(&self, app: &App, chat: i64) -> bool {
        self.account == (app.account.id, app.auth_generation)
            && (app.selected_chat == Some(chat) || app.discussion(chat).is_some())
            && app.message(chat, self.message).is_some_and(|m| {
                app.has_revisions(chat, m) && self.protected == !app.allows_copy(chat, m)
            })
    }

    pub(super) fn request(&mut self, app: &App, chat: i64) {
        if self.pending.is_none() {
            self.pending = app.revision_page(chat, self.message, self.before);
        }
    }

    fn entry(
        &mut self,
        app: &App,
        chat: &Chat,
        current: &Message,
        id: i64,
        revision: MessageRevision,
    ) -> Event {
        let sender = revision.sender_id.or(current.sender_id).unwrap_or(chat.id);
        let peer = if sender == chat.id {
            Some(chat)
        } else {
            app.chats
                .iter()
                .chain(&app.archived_chats)
                .find(|peer| peer.id == sender)
        };
        let name = peer
            .map(|p| app.chat_display_title(p))
            .or_else(|| app.saved_authors.get(&sender).map(|a| a.name.as_str()))
            .or(current
                .sender
                .as_deref()
                .filter(|_| current.sender_id == Some(sender)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| tr("lng_deleted", "Удалённый аккаунт"));
        let author = Arc::new(Person {
            id: sender,
            name: name.to_owned(),
            username: peer.and_then(|p| p.username.clone()),
            color: peer
                .and_then(|p| p.name_color)
                .or(current.sender_name_color),
            background_emoji: current.sender_background_emoji,
            hash: 0,
            is_self: sender == app.account.id,
        });
        if let Some(value) = revision.post_author.filter(|v| !v.is_empty()) {
            self.signatures.insert(id, value);
        }
        let date = if revision.saved_at > 0 {
            revision.saved_at
        } else {
            revision.edit_date.unwrap_or(revision.timestamp)
        };
        Event {
            id,
            date: date.clamp(0, i32::MAX as i64) as i32,
            actor: author.clone(),
            notice: TextWithEntities::default(),
            deleted: false,
            // history_item.cpp builds a text-only local message from the
            // saved entities. It never borrows media from the current post.
            part: Some(Part {
                author,
                text: revision.formatted,
                original: None,
                media: None,
                giveaway: None,
                form: None,
                message_id: None,
                topic: None,
                reply: None,
                keyboard: None,
                sent: None,
                protected: self.protected,
            }),
        }
    }
}

pub(in crate::ui) fn open(app: &mut App, chat: i64, message: i32) {
    let Some(current) = app
        .message(chat, message)
        .filter(|m| app.has_revisions(chat, m))
    else {
        return;
    };
    if app.selected_chat != Some(chat) && app.discussion(chat).is_none() {
        return;
    }
    let mut source = Source {
        account: (app.account.id, app.auth_generation),
        message,
        protected: !app.allows_copy(chat, current),
        pending: None,
        before: None,
        signatures: HashMap::new(),
    };
    source.request(app, chat);
    let mut screen = Screen::new(chat);
    screen.first = false;
    screen.pages.done = source.pending.is_none();
    screen.revisions = Some(source);
    app.emoji_panel.change_chat();
    app.channel_tools.log = Some(screen);
    app.context.request_repaint();
}

impl Screen {
    pub(super) fn poll_revisions(&mut self, app: &App, chat: &Chat) {
        let Some(source) = self.revisions.as_mut() else {
            return;
        };
        let Some(message) = app.message(chat.id, source.message) else {
            return;
        };
        if self.pages.rows.is_empty() {
            // In a session without a database these are the only copies.
            for (i, row) in app
                .unsaved_revisions(chat.id, source.message)
                .iter()
                .enumerate()
            {
                let key = i64::MAX / 2 + i as i64;
                let entry = source.entry(app, chat, message, key, row.clone());
                self.pages.rows.insert(key, entry);
            }
        }
        let Some(rx) = source.pending.as_ref() else {
            return;
        };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                app.context.request_repaint_after(Duration::from_millis(80));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(()),
            Ok(result) => result,
        };
        source.pending = None;
        match result {
            Ok(page) => {
                source.before = page.before;
                self.pages.done = page.before.is_none();
                for (id, row) in page.rows {
                    let entry = source.entry(app, chat, message, id, row);
                    self.pages.rows.insert(id, entry);
                }
                self.view.invalidate();
                if self.pages.rows.is_empty() && !self.pages.done {
                    source.request(app, chat.id);
                }
            }
            Err(()) => {
                self.error = Some((
                    "Не удалось открыть локальную историю".into(),
                    Direction::Older,
                ));
            }
        }
        app.context.request_repaint();
    }
}
