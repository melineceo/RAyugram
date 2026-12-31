//! Audio notes and round video share one session queue. Keep the exact
//! originating post while a shared-media window closes or the history pages.
use super::{RAyugramApp as App, State, notes};
use crate::{
    model::Message,
    telegram::{
        Command,
        peer_info::{Page, Request, music::WINDOW},
    },
    ui::shortcuts::MediaKey,
};
use eframe::egui;
use std::time::Duration;

type Key = (i64, i32);
#[derive(Clone, Copy)]
pub(crate) enum Action {
    Toggle,
    Preview(f32),
    Seek(f32),
    CancelSeek,
}

struct Playlist {
    owner: (i64, u64),
    peer: i64,
    topic: Option<i32>,
    rows: Vec<Message>,
    selected: (i32, i64),
    center: i32,
    request: Option<u64>,
    viewport: egui::ViewportId,
}

#[derive(Default)]
pub(super) struct Queue {
    list: Option<Box<Playlist>>,
    drag: Option<egui::ViewportId>,
    loading: Option<(
        tokio::sync::watch::Sender<()>,
        std::sync::Arc<std::sync::atomic::AtomicU64>,
    )>,
}

fn id(row: &Message) -> Option<i64> {
    if !notes::available(row) {
        return None;
    }
    Some(row.media.as_ref()?.id)
}
fn bounded(rows: &mut Vec<Message>, center: i32) {
    rows.retain(notes::available);
    rows.sort_by_key(|m| m.id);
    rows.dedup_by_key(|m| m.id);
    let pos = rows.partition_point(|m| m.id < center);
    rows.truncate(pos + WINDOW as usize + 1);
    rows.drain(..pos.saturating_sub(WINDOW as usize));
}
impl Playlist {
    fn find(&self, msg: i32) -> Option<usize> {
        self.rows.binary_search_by_key(&msg, |m| m.id).ok()
    }
}
impl State {
    pub(crate) fn transfer(&mut self) -> crate::telegram::extras::MusicLoad {
        let (sender, cancel) = tokio::sync::watch::channel(());
        let progress = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        // Dropping the sender cancels the RPC even when the chat window is gone.
        self.queue.loading = Some((sender, progress.clone()));
        crate::telegram::extras::MusicLoad { progress, cancel }
    }
    pub(crate) fn received(&self, key: Key) -> Option<u64> {
        self.pending.filter(|(p, id, _)| (*p, *id) == key)?;
        Some(
            self.queue
                .loading
                .as_ref()?
                .1
                .load(std::sync::atomic::Ordering::Relaxed),
        )
    }
    pub(crate) fn fraction(&self, key: Key, total: Option<u64>) -> f32 {
        self.received(key)
            .zip(total.filter(|n| *n > 0))
            .map_or(0., |(n, total)| n.min(total) as f32 / total as f32)
    }
    pub(crate) fn stop_notes(&mut self) {
        self.pending = None;
        self.playing = None;
        self.queue = Queue::default();
        #[cfg(windows)]
        {
            self.round = None;
        }
    }
    // Capturing and reviewing drafts belongs to the window. Playback
    // follows the session, even when the initiating window is closed.
    pub(crate) fn exchange_playback(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(&mut self.pending, &mut other.pending);
        swap(&mut self.playing, &mut other.playing);
        swap(&mut self.queue, &mut other.queue);
        #[cfg(windows)]
        swap(&mut self.round, &mut other.round);
    }
    pub(crate) fn active_note(&self) -> Option<Key> {
        #[cfg(windows)]
        if let Some(r) = &self.round {
            return Some(r.key);
        }
        self.pending
            .map(|(c, i, _)| (c, i))
            .or_else(|| self.playing.as_ref().map(|(k, _)| *k))
    }
    pub(crate) fn source(&self, owner: (i64, u64), chat: i64, msg: i32) -> Option<&Message> {
        let q = self.queue.list.as_ref()?;
        if q.owner != owner || q.peer != chat {
            return None;
        }
        q.rows.get(q.find(msg)?)
    }
    pub(crate) fn page(&self, peer: i64, token: u64) -> bool {
        self.queue
            .list
            .as_ref()
            .is_some_and(|q| q.peer == peer && q.request == Some(token))
    }
    pub(super) fn prune(&mut self, removed: impl Fn(Key) -> bool) {
        if let Some(q) = &mut self.queue.list {
            if removed((q.peer, q.selected.0)) {
                self.stop_notes();
            } else {
                q.rows.retain(|m| !removed((q.peer, m.id)));
                // Responses received after a delete must not restore the message.
                if q.request.take().is_some() {
                    q.center = 0;
                }
            }
        }
    }
}

pub(crate) fn begin(app: &mut App, key: Key) -> Option<i64> {
    if app.passcode.locked() || app.signing_out || app.voice.recording.is_some() || key.1 <= 0 {
        return None;
    }
    let owner = (app.account.id, app.auth_generation);
    let message = app.message_for_action(key.0, key.1)?;
    let doc = id(message)?;
    let gallery = app.peer_info.media_message(key.0, key.1).is_some();
    let topic = if gallery {
        None
    } else {
        app.composer_topic(key.0)
    };
    let viewport = app.context.viewport_id();
    let current = app.voice.queue.list.as_deref();
    if current.is_some_and(|q| {
        q.owner == owner
            && q.peer == key.0
            && (q.topic == topic || app.message(key.0, key.1).is_none() && !gallery)
            && q.find(key.1).is_some_and(|at| id(&q.rows[at]) == Some(doc))
    }) {
        let q = app.voice.queue.list.as_mut()?;
        q.selected = (key.1, doc);
        q.viewport = viewport;
        app.voice.queue.drag = None;
        app.voice.queue.loading = None;
        return Some(doc);
    }
    let mut rows = vec![message.clone()];
    let collect = |row: &&Message| row.id != key.1 && notes::available(row);
    let mut context = if gallery {
        app.peer_info
            .media
            .iter()
            .map(|r| &r.message)
            .filter(collect)
            .collect::<Vec<_>>()
    } else {
        app.visible_history(key.0)
            .into_iter()
            .flat_map(|h| h.messages.iter())
            .filter(collect)
            .collect()
    };
    context.sort_unstable_by_key(|m| m.id.abs_diff(key.1));
    rows.extend(context.into_iter().take(2 * WINDOW as usize).cloned());
    bounded(&mut rows, key.1);
    app.voice.queue = Queue {
        list: Some(Box::new(Playlist {
            owner,
            peer: key.0,
            topic,
            rows,
            selected: (key.1, doc),
            center: 0,
            request: None,
            viewport,
        })),
        drag: None,
        loading: None,
    };
    Some(doc)
}
pub(crate) fn valid(app: &App, key: Key) -> bool {
    let Some(q) = app.voice.queue.list.as_deref() else {
        return false;
    };
    q.owner == (app.account.id, app.auth_generation)
        && (q.peer, q.selected.0) == key
        && !app.passcode.locked()
        && !app.signing_out
        && app.voice.recording.is_none()
        && app.message_for_action(key.0, key.1).and_then(id) == Some(q.selected.1)
}
pub(crate) fn adjacent(app: &App, key: Key, next: bool) -> Option<i32> {
    if let Some(q) = app
        .voice
        .queue
        .list
        .as_ref()
        .filter(|q| q.peer == key.0 && q.owner == (app.account.id, app.auth_generation))
        && let Some(pos) = q.find(key.1)
    {
        let live = |m: &&Message| app.message_for_action(key.0, m.id).and_then(id) == id(m);
        return if next {
            q.rows[pos + 1..].iter().find(live)
        } else {
            q.rows[..pos].iter().rev().find(live)
        }
        .map(|m| m.id);
    }
    let tracks = app
        .visible_history(key.0)?
        .messages
        .iter()
        .filter(|v| notes::available(v))
        .map(|row| row.id);
    if next {
        tracks.filter(|&i| i > key.1).min()
    } else {
        tracks.filter(|&i| i < key.1).max()
    }
}
fn prefetch(app: &mut App) {
    let Some(q) = app.voice.queue.list.as_deref() else {
        return;
    };
    if q.request.is_some()
        || q.find(q.center)
            .zip(q.find(q.selected.0))
            .is_some_and(|(x, y)| x.abs_diff(y) < 28)
    {
        return;
    }
    let token = app.next_request_id();
    let q = app.voice.queue.list.as_mut().unwrap();
    let chat = q.peer;
    q.center = q.selected.0;
    q.request = Some(token);
    let request = Request::VoiceWindow {
        center: q.center,
        topic: q.topic,
    };
    app.send(Command::PeerProfilePage {
        account: app.account.id,
        chat,
        token,
        request,
    });
}

pub(crate) fn page(app: &mut App, result: Result<Page, String>) {
    let Some(q) = app.voice.queue.list.as_mut() else {
        return;
    };
    q.request = None;
    if q.owner != (app.account.id, app.auth_generation) {
        return;
    }
    let Ok(Page::Media(page, _)) = result else {
        return;
    };
    let mut rows = page.into_iter().map(|row| row.message).collect::<Vec<_>>();
    let (current, doc) = q.selected;
    if let Some(found) = rows.iter().find(|m| m.id == current) {
        if id(found) != Some(doc) {
            app.voice.stop_notes();
            return;
        }
    } else if let Some(at) = q.find(current) {
        rows.push(q.rows[at].clone());
    } else {
        return;
    }
    bounded(&mut rows, current);
    q.rows = rows;
}

pub(crate) fn seek(app: &mut App, key: Key, action: Action) {
    if app.passcode.locked() || app.signing_out || app.voice.active_note() != Some(key) {
        return;
    }
    app.voice.queue.drag = matches!(action, Action::Preview(_)).then(|| app.context.viewport_id());
    #[cfg(windows)]
    if app.voice.round.is_some() {
        super::round::perform(app, key, action);
        return;
    }
    let Some((_, voice)) = app.voice.playing.as_mut() else {
        return;
    };
    let result = match action {
        Action::Toggle => voice.toggle(),
        Action::Preview(v) => voice.preview(v),
        Action::Seek(v) => voice.seek(v),
        Action::CancelSeek => voice.cancel_seek(),
    };
    if let Err(e) = result {
        app.voice_error(e.to_string());
    }
}
pub(crate) fn shortcut(app: &mut App, key: MediaKey) -> bool {
    let Some(note) = app.voice.active_note() else {
        return false;
    };
    if app.voice.recording.is_some() || app.passcode.locked() || app.signing_out {
        return false;
    }
    #[cfg(windows)]
    if app.voice.round.is_some() {
        return super::round::shortcut(app, key);
    }
    match key {
        MediaKey::Stop => app.voice.stop_notes(),
        MediaKey::Next | MediaKey::Previous => {
            let Some(next) = adjacent(app, note, key == MediaKey::Next) else {
                return false;
            };
            app.play_voice(note.0, next);
        }
        MediaKey::Play
            if app.voice.pending.is_some()
                || app.voice.playing.as_ref().is_some_and(|p| p.1.playing()) =>
        {
            ()
        }
        _ if app.voice.pending.is_some() => app.voice.stop_notes(),
        MediaKey::Pause if !app.voice.playing.as_ref().is_some_and(|p| p.1.playing()) => (),
        _ => seek(app, note, Action::Toggle),
    }
    true
}

pub(crate) fn waveform_owner(app: &App, ctx: &egui::Context) -> bool {
    let Some(active) = app.voice.queue.drag else {
        return true;
    };
    active == ctx.viewport_id() || ctx.input(|i| !i.raw.viewports.contains_key(&active))
}

pub(in crate::ui) fn show_float(app: &App, ctx: &egui::Context) -> bool {
    let Some(q) = app.voice.queue.list.as_ref() else {
        return true;
    };
    q.viewport == ctx.viewport_id()
        || (ctx.viewport_id() == egui::ViewportId::ROOT
            && ctx.input(|i| !i.raw.viewports.contains_key(&q.viewport)))
}

pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(key) = app.voice.active_note() else {
        app.voice.queue = Queue::default();
        return;
    };
    if app.voice.queue.list.is_some() && !valid(app, key) {
        app.voice.stop_notes();
        return;
    }
    if app.voice.pending.is_some() {
        ctx.request_repaint_after(Duration::from_millis(80));
        return;
    }
    prefetch(app);
    let Some((_, voice)) = app.voice.playing.as_ref() else {
        return;
    };
    if voice.failed() {
        app.voice.stop_notes();
        app.voice_error("Устройство вывода звука недоступно".into());
    } else if voice.seeking().is_some() {
        if waveform_owner(app, ctx)
            && !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
        {
            seek(app, key, Action::CancelSeek);
        }
    } else if voice.progress() >= 1. {
        let next = adjacent(app, key, true);
        if let Some(id) = next {
            app.play_voice(key.0, id);
        } else {
            app.voice.stop_notes();
        }
    } else if voice.playing() {
        ctx.request_repaint_after(Duration::from_millis(45));
    }
}
