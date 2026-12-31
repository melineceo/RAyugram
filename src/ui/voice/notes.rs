//! Session-wide state shared by the main history and detached chat windows.
use super::RAyugramApp;
use crate::{
    model::{MediaPreview, Message},
    telegram::{
        Command, clock,
        spoken::{Reply, Request, Transcript, Trials},
    },
};
use grammers_session::types::{PeerId, PeerKind};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

type Key = (i64, i32);
#[derive(Default)]
pub(crate) struct Notes {
    trials: Option<Trials>,
    requested: Option<Instant>,
    // A local listen is also valid in ghost mode, even after history is re-fetched.
    heard: HashSet<(Key, i64)>,
    order: VecDeque<(Key, i64)>,
    transcripts: HashMap<Key, Entry>,
}

struct Entry {
    media: i64,
    requested: Instant,
    shown: bool,
    result: Option<Result<Transcript, String>>,
    early: Option<Transcript>,
}

impl Entry {
    fn waiting(&self) -> bool {
        self.result.is_none() && self.requested.elapsed() < Duration::from_secs(30)
    }
    fn apply(&mut self, result: Result<Transcript, String>, update: bool) {
        if update {
            let Ok(reply) = result else { return };
            match &mut self.result {
                Some(Ok(current)) if current.pending && current.token == reply.token => {
                    *current = reply
                }
                None => self.early = Some(reply),
                _ => {}
            }
        } else if let Ok(initial) = &result
            && initial.pending
            && let Some(early) = self.early.take().filter(|t| t.token == initial.token)
        {
            self.result = Some(Ok(early));
        } else {
            self.result = Some(result);
            self.early = None;
        }
    }
}

impl Notes {
    fn remember(&mut self, item: (Key, i64)) {
        if self.heard.insert(item) {
            self.order.push_back(item);
            if self.order.len() > 4096
                && let Some(old) = self.order.pop_front()
            {
                self.heard.remove(&old);
            }
        }
    }

    pub(in crate::ui) fn unread(&self, key: Key, media: &MediaPreview) -> bool {
        media.media_unread && !self.heard.contains(&(key, media.id))
    }

    pub(in crate::ui) fn needs_trials(&self) -> bool {
        self.trials.is_none()
            && self
                .requested
                .is_none_or(|at| at.elapsed() > Duration::from_secs(60))
    }

    pub(in crate::ui) fn supports(&self, premium: bool) -> bool {
        premium
            || self
                .trials
                .as_ref()
                .is_some_and(|t| t.count > 0 || t.until > 0)
    }

    pub(in crate::ui) fn can_show(&self, premium: bool, level: i32, m: &MediaPreview) -> bool {
        if premium {
            return true;
        }
        if m.round {
            return self.supports(false);
        }
        self.trials.as_ref().is_some_and(|t| {
            (self.supports(false) || (level > 0 && level >= t.level))
                && m.duration.unwrap_or_default() <= t.max as f64
        })
    }

    pub(in crate::ui) fn locked(&self, premium: bool, group_level: i32) -> bool {
        !premium
            && self.trials.as_ref().is_some_and(|t| {
                t.count <= 0
                    && (group_level <= 0 || group_level < t.level)
                    && t.until as i64 > clock::server_time()
            })
    }

    pub(in crate::ui) fn loading(&self, key: Key) -> bool {
        self.transcripts.get(&key).is_some_and(Entry::waiting)
    }

    pub(in crate::ui) fn text(&self, key: Key, media: &MediaPreview) -> Option<&str> {
        let entry = self.transcripts.get(&key)?;
        if !entry.shown || entry.media != media.id {
            return None;
        }
        match entry.result.as_ref()? {
            Ok(t) if !t.text.is_empty() => Some(&t.text),
            Ok(t) if t.pending => Some("…"),
            Ok(_) => Some("Речь не распознана"),
            Err(e) if e.contains("MSG_VOICE_TOO_LONG") => {
                Some("Это голосовое сообщение слишком длинное.")
            }
            Err(_) => Some("Ошибка"),
        }
    }

    pub(in crate::ui) fn partial(&self, key: Key) -> bool {
        self.transcripts
            .get(&key)
            .is_some_and(|e| matches!(&e.result,Some(Ok(t)) if t.pending))
    }
}

fn command(app: &RAyugramApp, request: Request) {
    app.send(Command::Spoken {
        account: app.account.id,
        generation: app.auth_generation,
        request,
    });
}

pub(in crate::ui) fn trials(app: &mut RAyugramApp) {
    if !app.account.premium && app.notes.needs_trials() {
        app.notes.requested = Some(Instant::now());
        command(app, Request::Trials);
    }
}

pub(in crate::ui) fn available(message: &Message) -> bool {
    message.id > 0
        && !message.local_deleted
        && message.media.as_ref().is_some_and(|m| {
            (m.round || m.voice_waveform.is_some())
                && !m.spoiler
                && !m.archived
                && m.ttl_seconds.is_none()
        })
}

pub(in crate::ui) fn toggle(app: &mut RAyugramApp, key: Key, level: i32) {
    let Some(message) = app.message(key.0, key.1).filter(|m| available(m)) else {
        return;
    };
    let Some(media) = &message.media else {
        return;
    };
    if !app.notes.can_show(app.account.premium, level, media) {
        return;
    }
    let media_id = media.id;
    let duration = media.duration.unwrap_or_default();
    if let Some(entry) = app
        .notes
        .transcripts
        .get_mut(&key)
        .filter(|e| e.media == media_id)
    {
        if entry.waiting() {
            return;
        }
        if entry.result.is_some() {
            entry.shown = !entry.shown;
            return;
        }
    }
    if app.notes.locked(app.account.premium, level) {
        app.open_settings(crate::ui::SettingsPage::Premium);
        app.store_settings.voice_preview();
        return;
    }
    if !app.account.premium
        && app
            .notes
            .trials
            .as_ref()
            .is_some_and(|t| duration > t.max as f64)
    {
        app.voice_error("Это голосовое сообщение слишком длинное.".into());
        return;
    }
    if app.notes.transcripts.len() >= 256
        && let Some(old) = app
            .notes
            .transcripts
            .iter()
            .min_by_key(|(_, e)| (e.shown, e.requested))
            .map(|(&k, _)| k)
    {
        app.notes.transcripts.remove(&old);
    }
    app.notes.transcripts.insert(
        key,
        Entry {
            media: media_id,
            requested: Instant::now(),
            shown: true,
            result: None,
            early: None,
        },
    );
    command(app, Request::Transcribe(key.0, key.1));
}

fn listened_id(app: &RAyugramApp, key: Key) -> Option<i64> {
    let message = app.message_for_action(key.0, key.1)?;
    let media = message.media.as_ref()?;
    (available(message) && !message.outgoing && app.notes.unread(key, media)).then_some(media.id)
}

/// Only the user-initiated player calls this, never the silent scrolling preview.
pub(crate) fn listened(app: &mut RAyugramApp, key: Key) {
    let Some(id) = listened_id(app, key) else {
        return;
    };
    app.notes.remember((key, id));
    if app
        .ayu
        .ghost_profile(app.account.id as u64)
        .send_read_messages()
    {
        command(app, Request::Listen(key.0, key.1));
    }
}

fn matches_chat(scope: Option<i64>, chat: i64) -> bool {
    scope.map_or_else(
        || PeerId::from_bot_api_dialog_id(chat).is_some_and(|p| p.kind() != PeerKind::Channel),
        |id| id == chat,
    )
}

pub(crate) fn deleted(app: &mut RAyugramApp, scope: Option<i64>, ids: &HashSet<i32>) {
    let removed = |key: Key| ids.contains(&key.1) && matches_chat(scope, key.0);
    app.notes.transcripts.retain(|key, _| !removed(*key));
    app.notes.heard.retain(|(key, _)| !removed(*key));
    app.notes.order.retain(|(key, _)| !removed(*key));
    if app.voice.active_note().is_some_and(removed) {
        app.voice.stop_notes();
    } else if !ids.is_empty()
        && app
            .voice
            .active_note()
            .is_some_and(|k| matches_chat(scope, k.0))
    {
        app.voice.prune(removed);
    }
}

pub(crate) fn receive(app: &mut RAyugramApp, reply: Reply) {
    match reply {
        Reply::Trials(t) => app.notes.trials = Some(t),
        Reply::Listened { chat, ids } => {
            if ids.is_empty() {
                return;
            }
            let ids: HashSet<i32> = ids.into_iter().collect();
            let mut mark = |peer: i64, m: &mut Message| {
                if ids.contains(&m.id)
                    && let Some(media) = m
                        .media
                        .as_mut()
                        .filter(|m| m.round || m.voice_waveform.is_some())
                {
                    media.media_unread = false;
                    app.notes.remember(((peer, m.id), media.id));
                }
            };
            for (&peer, h) in app
                .histories
                .iter_mut()
                .filter(|(peer, _)| matches_chat(chat, **peer))
            {
                for m in &mut h.messages {
                    mark(peer, m);
                }
            }
            let pane = |app: &mut RAyugramApp| {
                if let Some(thread) = &mut app.channel_tools.discussion
                    && let Some(_peer) = thread
                        .chat()
                        .map(|chat| chat.id)
                        .filter(|id| matches_chat(chat, *id))
                {
                    for m in thread.messages_mut() {
                        if ids.contains(&m.id)
                            && let Some(media) = &mut m.media
                        {
                            media.media_unread = false;
                        }
                    }
                }
            };
            pane(app);
            app.for_each_child(pane);
        }
        Reply::Transcript {
            chat,
            message,
            result,
            update,
        } => {
            let key = (chat, message);
            let Some(entry) = app.notes.transcripts.get_mut(&key) else {
                return;
            };
            let mut notice = None;
            if !update
                && let Ok(t) = &result
                && let Some(trials) = app.notes.trials.as_mut()
            {
                if let Some(until) = t.until {
                    trials.until = until;
                }
                if let Some(count) = t.remains
                    && trials.count != count
                {
                    trials.count = count;
                    let when = clock::local_time(trials.until as i64)
                        .filter(|_| trials.until > 0)
                        .map_or(String::new(), |date| {
                            format!(" до {}", date.format("%d.%m"))
                        });
                    notice = Some(format!("Бесплатных расшифровок осталось{when} — {count}"));
                }
            }
            entry.apply(result, update);
            if let Some(text) = notice {
                app.voice_error(text);
            }
        }
    }
}
