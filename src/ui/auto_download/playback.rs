use super::*;
use crate::{
    telegram::{Command, media_view::PlaybackSource},
    ui::media_view::Frames,
};
use tokio::sync::oneshot::{self, error::TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct Visible {
    chat: i64,
    message: i32,
    media: i64,
    size: u64,
    duration: f32,
}

impl Visible {
    pub(in crate::ui) fn new(chat: i64, message: i32, m: &MediaPreview) -> Option<Self> {
        if !matches!(m.kind, MediaKind::Gif | MediaKind::Video)
            || m.spoiler
            || m.ttl_seconds.is_some()
            || !matches!(m.mime_type.as_deref()?, "video/mp4" | "video/quicktime")
        {
            return None;
        }
        let duration = m.duration? as f32;
        let size = m.file_size?;
        (duration.is_finite() && duration > 0. && size > 0).then_some(Self {
            chat,
            message,
            media: m.id,
            size,
            duration,
        })
    }
}

#[derive(Default)]
pub(crate) struct Playback(Vec<(Visible, State)>);
enum State {
    Waiting(Instant),
    Loading(oneshot::Receiver<PlaybackSource>),
    Playing(Frames, Option<Instant>),
    Failed,
}

impl Playback {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
    pub(in crate::ui) fn texture(&self, item: Visible) -> Option<&egui::TextureHandle> {
        self.0.iter().find_map(|(key, state)| match state {
            State::Playing(frames, _) if *key == item => frames.handle(),
            _ => None,
        })
    }
    pub(in crate::ui) fn progress(&self, item: Visible) -> Option<f32> {
        self.0.iter().find_map(|(key, state)| match state {
            State::Playing(frames, Some(start)) if *key == item && frames.handle().is_some() => {
                Some((start.elapsed().as_secs_f32() % item.duration) / item.duration)
            }
            _ => None,
        })
    }
    pub(in crate::ui) fn update(app: &mut RAyugramApp, ctx: &egui::Context, visible: Vec<Visible>) {
        if app.show_settings
            || app.show_menu
            || app.media_viewer.is_some()
            || crate::ui::stories::is_open(app)
            || ctx.input(|i| i.viewport().minimized == Some(true))
        {
            app.autoplay.clear();
            return;
        }
        // Never keep decoders (or loops polling for frames) in an offscreen chat.
        app.autoplay.0.retain(|(item, _)| visible.contains(item));
        for item in visible {
            if app.autoplay.0.len() >= 2 {
                break;
            }
            if !app.autoplay.0.iter().any(|(key, _)| *key == item) {
                app.autoplay.0.push((item, State::Waiting(Instant::now())));
            }
        }
        let mut commands = Vec::new();
        for (item, state) in &mut app.autoplay.0 {
            match state {
                State::Waiting(since) => {
                    // Don't fetch every file crossed during a quick scroll.
                    if since.elapsed() >= Duration::from_millis(180) {
                        let (reply, rx) = oneshot::channel();
                        commands.push(Command::InlineVideo {
                            account: app.account.id,
                            chat: item.chat,
                            message: item.message,
                            media: item.media,
                            size: item.size,
                            cacheable: false,
                            reply,
                        });
                        *state = State::Loading(rx);
                    }
                }
                State::Loading(rx) => match rx.try_recv() {
                    Ok(source) => {
                        *state = Frames::start(source, ctx.clone())
                            .map_or(State::Failed, |frames| State::Playing(frames, None))
                    }
                    Err(TryRecvError::Closed) => *state = State::Failed,
                    Err(TryRecvError::Empty) => {}
                },
                State::Playing(frames, start) => {
                    let position = start.map_or(0., |t| t.elapsed().as_secs_f32() % item.duration);
                    if frames.update(ctx, position).is_err() {
                        *state = State::Failed;
                    } else if frames.handle().is_some() {
                        start.get_or_insert_with(Instant::now);
                    }
                }
                State::Failed => continue,
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        for mut command in commands {
            if let Command::InlineVideo { chat, message, cacheable, .. } = &mut command {
                *cacheable = app.message(*chat,*message).is_some_and(|m| app.allows_copy(*chat,m));
            }
            app.send(command);
        }
    }
}
