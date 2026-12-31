//! A shared audio queue has message identities. Two posts containing the
//! same song must have independent positions, permissions and download links.
//! Keep only the sliding slice, not the dialog or the profile view, alive.
use super::*;
use crate::model::Message;
use crate::telegram::peer_info::{
    Page, Request as Lookup,
    music::{WINDOW, playable},
};
use std::collections::HashSet;

pub(super) struct History {
    rows: Vec<Message>,
    center: i32,
    topic: Option<i32>,
}

pub(in crate::ui) fn song(m: &Message) -> Option<&Document> {
    if m.id <= 0 || m.local_deleted || m.is_service {
        return None;
    }
    let file = m.media.as_ref()?;
    if file.spoiler
        || file.ttl_seconds.is_some()
        || file.archived
        || file.round
        || file.voice_waveform.is_some()
    {
        return None;
    }
    let doc = file.song.as_deref()?;
    (file.id == doc.id() && playable(doc)).then_some(doc)
}

fn slice(
    peer: i64,
    mut candidates: Vec<Message>,
    key: (i32, i64),
    topic: Option<i32>,
) -> Option<(queue::Queue, History)> {
    candidates.retain(|m| song(m).is_some());
    candidates.sort_by_key(|m| m.id);
    candidates.dedup_by_key(|m| m.id);
    let at = candidates
        .iter()
        .position(|m| m.id == key.0 && song(m).is_some_and(|d| d.id() == key.1))?;
    let lo = at.saturating_sub(WINDOW as usize);
    candidates.truncate(at + WINDOW as usize + 1);
    candidates.drain(..lo);
    let tracks = candidates
        .iter()
        .map(|m| song(m).unwrap().clone())
        .collect();
    let queue = queue::Queue::at(peer, tracks, at - lo);
    Some((
        queue,
        History {
            rows: candidates,
            center: key.0,
            topic,
        },
    ))
}
impl Music {
    pub(in crate::ui) fn history_queue(&self) -> bool {
        self.history.is_some()
    }
    pub(in crate::ui) fn post(&self, index: usize) -> Option<&Message> {
        self.history.as_ref()?.rows.get(index)
    }
    pub(crate) fn source_message(&self, chat: i64, id: i32) -> Option<&Message> {
        if self.queue.peer != chat {
            return None;
        }
        let history = &self.history.as_ref()?.rows;
        history
            .binary_search_by_key(&id, |r| r.id)
            .ok()
            .map(|i| &history[i])
    }
    pub(in crate::ui) fn message_state(
        &self,
        key: (i64, i32),
        doc: i64,
    ) -> Option<(bool, Option<f32>)> {
        if self.queue.peer != key.0 || self.post(self.active_index())?.id != key.1 {
            return None;
        }
        self.track_state(doc)
    }
    pub(in crate::ui) fn elapsed(&self, key: (i64, i32), doc: i64) -> Option<i32> {
        self.message_state(key, doc)?;
        self.played_time().map(|(seconds, _)| seconds)
    }
    pub(crate) fn deleted(&mut self, scope: Option<i64>, ids: &HashSet<i32>) {
        let peer = self.queue.peer;
        if !scope.map_or_else(|| crate::telegram::non_channel_dialog(peer), |v| v == peer) {
            return;
        }
        let Some(state) = self.history.as_ref() else {
            return;
        };
        if state.rows.iter().all(|m| !ids.contains(&m.id)) {
            return;
        }
        let key = (
            state.rows[self.active_index()].id,
            self.queue.current().unwrap().id(),
        );
        let mut state = self.history.take().unwrap();
        self.page_token = None;
        state.rows.retain(|m| !ids.contains(&m.id));
        if let Some((next, h)) = slice(peer, state.rows, key, state.topic) {
            self.queue = next;
            self.history = Some(h);
        } else {
            self.stop();
        }
    }
    pub(super) fn replace_slice(&mut self, page: Page) -> Result<(), String> {
        let Page::Media(rows, _) = page else {
            return Err("Не удалось обновить список аудиофайлов".into());
        };
        let Some(h) = self.history.as_ref() else {
            return Ok(());
        };
        let selected = &h.rows[self.active_index()];
        let key = (selected.id, self.queue.current().unwrap().id());
        let mut updated = rows
            .into_iter()
            .map(|item| item.message)
            .collect::<Vec<_>>();
        if let Some(current) = updated.iter().find(|m| m.id == key.0) {
            if song(current).is_none_or(|doc| doc.id() != key.1) {
                // The author replaced this file while its old contents were playing.
                self.stop();
                return Ok(());
            }
        } else {
            updated.push(selected.clone());
        }
        if let Some((queue, mut next)) = slice(self.queue.peer, updated, key, h.topic) {
            next.center = h.center;
            let changed = h
                .rows
                .iter()
                .map(|m| m.id)
                .ne(next.rows.iter().map(|m| m.id));
            // Retain the shuffled order if only Telegram file references changed.
            if changed {
                self.queue = queue;
                self.peek = Default::default();
            } else {
                self.queue.refresh_tracks(queue);
            }
            self.history = Some(next);
        }
        Ok(())
    }
}
pub(in crate::ui) fn from_message(app: &mut App, chat: &Chat, id: i32) {
    play_in(app, chat, id, false);
}

pub(in crate::ui) fn from_panel(app: &mut App, chat: &Chat, id: i32) {
    play_in(app, chat, id, true);
}

fn play_in(app: &mut App, chat: &Chat, id: i32, panel: bool) {
    if app.voice.recording.is_some()
        || app.ayu.streamer_mode
        || app.passcode.locked()
        || app.signing_out
    {
        return;
    }
    let Some(selected) = app.message_for_action(chat.id, id) else {
        return;
    };
    let Some(doc) = song(selected) else {
        return;
    };
    let key = (id, doc.id());
    let m = &app.extras.music;
    if m.message_state((chat.id, id), key.1).is_some() {
        app.voice.stop_notes();
        shortcut(
            app,
            if m.pending {
                MediaKey::Stop
            } else {
                MediaKey::PlayPause
            },
        );
        return;
    }
    let gallery = app.peer_info.media_message(chat.id, id).is_some();
    let topic = if panel {
        if m.source_message(chat.id, id).is_none() {
            return;
        }
        m.history.as_ref().and_then(|h| h.topic)
    } else {
        (!gallery).then(|| app.composer_topic(chat.id)).flatten()
    };
    let m = &mut app.extras.music;
    if let Some(q) = m
        .history
        .as_ref()
        .filter(|h| h.topic == topic && m.queue.peer == chat.id)
        && let Some(index) = q
            .rows
            .iter()
            .position(|v| v.id == id && song(v).is_some_and(|d| d.id() == key.1))
    {
        m.queue.select_index(index);
    } else {
        let mut candidates = vec![app.message_for_action(chat.id, id).unwrap().clone()];
        let eligible = |msg: &&Message| msg.id != id && song(msg).is_some();
        let others: Box<dyn Iterator<Item = &Message> + '_> = if gallery {
            Box::new(app.peer_info.media.iter().map(|row| &row.message))
        } else {
            Box::new(
                app.visible_history(chat.id)
                    .into_iter()
                    .flat_map(|h| h.messages.iter()),
            )
        };
        let mut available = others.filter(eligible).collect::<Vec<_>>();
        available.sort_unstable_by_key(|m| m.id.abs_diff(id));
        candidates.extend(available.into_iter().take(2 * WINDOW as usize).cloned());
        let Some((queue, mut h)) = slice(chat.id, candidates, key, topic) else {
            return;
        };
        h.center = 0;
        let m = &mut app.extras.music;
        m.history = Some(h);
        m.queue = queue;
        m.saved.clear();
        m.next_page = None;
        m.page_token = None;
        m.peek = Default::default();
        m.origin = Some(chat.clone());
    }
    app.voice.stop_notes();
    app.voice.stop_review_playback();
    download(app);
}
pub(super) fn prefetch(app: &mut App) {
    let m = &app.extras.music;
    let Some(h) = &m.history else {
        return;
    };
    let at = m.active_index();
    if m.page_token.is_some()
        || h.rows
            .iter()
            .position(|r| r.id == h.center)
            .is_some_and(|index| index.abs_diff(at) < 28)
    {
        return;
    }
    let chat = m.queue.peer;
    let center = h.rows[at].id;
    let request = Lookup::MusicWindow {
        center,
        topic: h.topic,
    };
    let token = app.next_request_id();
    let m = &mut app.extras.music;
    m.history.as_mut().unwrap().center = center;
    m.page_token = Some(token);
    app.send(Command::PeerProfilePage {
        account: app.account.id,
        chat,
        token,
        request,
    });
}
