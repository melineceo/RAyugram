//! Voice queue playback for video notes. A silent history loop never owns the
//! audio device. On demand MFPlay owns the clock; the history paints frames
//! at that clock so the round mask, scroll clip and other layers stay intact.
use super::{RAyugramApp as App, notes};
use crate::{
    telegram::{Command, media_view::PlaybackSource},
    ui::{media_view::Frames, shortcuts::MediaKey, stories::video::Player},
};
use eframe::egui::{self, TextureHandle};
use std::time::{Duration, Instant};
use tokio::sync::oneshot::{self, error::TryRecvError};

type Key = (i64, i32);

struct Running {
    clock: Player,
    frames: Frames,
    started: bool,
    rate: u8,
    seek: Option<Seek>,
}

#[derive(Clone, Copy)]
enum Seek {
    Queued,
    Submitted(Instant),
}

impl Running {
    // MFPlay acknowledges pause asynchronously. Suspending an outstanding
    // seek keeps its frame and queues its exact audio position for resume.
    fn suspend(&mut self) -> anyhow::Result<()> {
        if !matches!(self.seek, Some(Seek::Queued)) {
            self.clock.playing(false)?;
        }
        if self.seek.is_some() {
            self.seek = Some(Seek::Queued);
        }
        Ok(())
    }

    fn resume(&self) -> anyhow::Result<()> {
        if self.seek.is_none() {
            self.clock.playing(true)?;
        }
        Ok(())
    }
}

fn caught_up(target: f32, position: f32, delay: Duration, rate: u8) -> bool {
    // GetPosition can return the previous frame for several polls, in
    // either direction, especially with an HTTP stream. Allow one video
    // frame of clock granularity in addition to the elapsed play time.
    position >= target - 0.04
        && position <= target + 0.04 + delay.as_secs_f32() * f32::from(rate) / 10.
}

enum State {
    Waiting(oneshot::Receiver<PlaybackSource>),
    Running(Running),
}

pub(crate) struct Round {
    pub(in crate::ui) key: Key,
    media: i64,
    account: (i64, u64),
    started: Instant,
    pub(in crate::ui) playing: bool,
    pub(in crate::ui) elapsed: f32,
    pub(in crate::ui) length: f32,
    pub(in crate::ui) seeking: Option<f32>,
    state: State,
    heard: bool,
}

pub(crate) use super::player::Action;

impl Round {
    pub(in crate::ui) fn texture(&self) -> Option<&TextureHandle> {
        if let State::Running(active) = &self.state {
            active.frames.handle()
        } else {
            None
        }
    }

    pub(in crate::ui) fn waiting(&self) -> bool {
        !matches!(&self.state,State::Running(v) if v.started && v.frames.handle().is_some())
    }

    pub(in crate::ui) fn progress(&self) -> f32 {
        self.seeking
            .unwrap_or_else(|| (self.elapsed / self.length.max(0.01)).clamp(0., 1.))
    }

    fn control(&mut self, action: Action) -> anyhow::Result<()> {
        let State::Running(active) = &mut self.state else {
            return Ok(());
        };
        match action {
            Action::Toggle => {
                if !self.playing {
                    active.resume()?;
                } else if self.seeking.is_none() {
                    active.suspend()?;
                }
                self.playing = !self.playing;
                self.seeking = None;
            }
            Action::Preview(ratio) => {
                if self.playing && self.seeking.is_none() {
                    active.suspend()?;
                }
                self.seeking = Some(ratio.clamp(0., 1.));
            }
            Action::Seek(ratio) => {
                if self.playing && self.seeking.is_none() {
                    active.suspend()?;
                }
                // Commit only the latest requested position at the next
                // playback tick. If the user paused in the meantime, the
                // separate video decoder stays exactly at this frame.
                self.elapsed =
                    (self.length * ratio.clamp(0., 1.)).min((self.length - 0.03).max(0.));
                active.seek = Some(Seek::Queued);
                self.seeking = None;
                self.playing = true;
            }
            Action::CancelSeek => {
                if self.seeking.take().is_some() && self.playing {
                    active.resume()?;
                }
            }
        }
        Ok(())
    }

    // Returns true only after normal EOF. Dropping a waiting receiver
    // cancels the worker, dropping Running releases both stream readers.
    fn advance(
        &mut self,
        ctx: &egui::Context,
        owner: isize,
        prefs: crate::ui::extras::music::Preferences,
    ) -> anyhow::Result<bool> {
        if self.waiting() {
            anyhow::ensure!(
                self.started.elapsed() < Duration::from_secs(32),
                "Время ожидания видеосообщения истекло"
            );
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if let State::Waiting(rx) = &mut self.state {
            let file = match rx.try_recv() {
                Ok(source) => source,
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Closed) => anyhow::bail!("Не удалось загрузить видеосообщение"),
            };
            self.state = State::Running(Running {
                clock: Player::open_viewer(file.clone(), owner)?
                    .with_duration_hint(Some(self.length.into())),
                frames: Frames::start(file, ctx.clone())?,
                started: false,
                rate: 10,
                seek: None,
            });
        }
        let State::Running(active) = &mut self.state else {
            return Ok(false);
        };
        if !active.started {
            active.frames.update(ctx, 0.)?;
            if !active.clock.ready() || active.frames.handle().is_none() {
                return Ok(false);
            }
            active.clock.set_volume(prefs.level())?;
            active.clock.set_muted(prefs.muted)?;
            active.clock.playing(true)?;
            active.started = true;
        }
        let rate = prefs.voice_rate.clamp(5, 25);
        if active.rate != rate {
            if active.clock.set_rate(f32::from(rate) / 10.).is_ok() {
                active.rate = rate;
            }
        }
        if self.playing && self.seeking.is_none() {
            ctx.request_repaint_after(Duration::from_millis(33));
            if matches!(active.seek, Some(Seek::Queued)) {
                active.clock.seek_to_play(self.elapsed)?;
                active.seek = Some(Seek::Submitted(Instant::now()));
            } else if active.seek.is_none() && active.clock.pending_start() {
                active.clock.playing(true)?;
            }
            if let Some(Seek::Submitted(at)) = active.seek {
                anyhow::ensure!(
                    at.elapsed() < Duration::from_secs(32),
                    "Время ожидания видеосообщения истекло"
                );
            }
            if let Ok((elapsed, len)) = active.clock.position()
                && len > 0.
                && match active.seek {
                    Some(Seek::Submitted(at)) => {
                        caught_up(self.elapsed, elapsed, at.elapsed(), active.rate)
                    }
                    _ => true,
                }
            {
                if active.seek.take().is_some() {
                    active.clock.finish_seek()?;
                }
                self.length = len;
                self.elapsed = elapsed;
                if elapsed >= len {
                    return Ok(true);
                }
            }
        }
        active.frames.update(
            ctx,
            self.seeking
                .map_or(self.elapsed, |ratio| ratio * self.length),
        )?;
        Ok(false)
    }

    pub(in crate::ui) fn volume(&self, level: f32, muted: bool) -> anyhow::Result<()> {
        if let State::Running(active) = &self.state {
            active.clock.set_volume(level)?;
            active.clock.set_muted(muted)?;
        }
        Ok(())
    }
}

pub(in crate::ui) fn current(app: &App, key: Key) -> Option<&Round> {
    app.voice.round.as_ref().filter(|r| r.key == key)
}

pub(in crate::ui) use super::player::adjacent;

pub(crate) fn perform(app: &mut App, key: Key, action: Action) {
    if app.voice.recording.is_some() || app.passcode.locked() {
        return;
    }
    if let Some(round) = app.voice.round.as_mut().filter(|r| r.key == key) {
        if round.waiting() && matches!(action, Action::Toggle) {
            app.voice.round = None;
        } else if let Err(e) = round.control(action) {
            app.voice_error(e.to_string());
        }
        return;
    }
    if !matches!(action, Action::Toggle) {
        return;
    }
    let Some(message) = app
        .message_for_action(key.0, key.1)
        .filter(|m| notes::available(m))
    else {
        return;
    };
    let Some(media) = message.media.as_ref().filter(|v| v.round) else {
        return;
    };
    let Some(size) = media.file_size.filter(|s| *s > 0) else {
        app.voice_error("Видеосообщение недоступно".to_string());
        return;
    };
    let media_id = media.id;
    let length = media.duration.unwrap_or_default() as f32;
    let cacheable = app.allows_copy(key.0, message);
    let (reply, rx) = oneshot::channel();
    if super::player::begin(app, key) != Some(media_id) {
        return;
    }
    app.extras.music.pause();
    app.voice.stop_review_playback();
    app.voice.pending = None;
    app.voice.playing = None;
    app.voice.round = Some(Round {
        key,
        media: media_id,
        account: (app.account.id, app.auth_generation),
        started: Instant::now(),
        playing: true,
        elapsed: 0.,
        length,
        seeking: None,
        state: State::Waiting(rx),
        heard: false,
    });
    app.send(Command::InlineVideo {
        account: app.account.id,
        chat: key.0,
        message: key.1,
        media: media_id,
        size,
        cacheable,
        reply,
    });
    app.context.request_repaint();
}

pub(in crate::ui) fn shortcut(app: &mut App, button: MediaKey) -> bool {
    let Some(round) = &app.voice.round else {
        return false;
    };
    let key = round.key;
    match button {
        MediaKey::Stop => app.voice.round = None,
        MediaKey::Pause if !round.playing => (),
        MediaKey::Play if round.playing => (),
        MediaKey::Next | MediaKey::Previous => {
            let Some(id) = adjacent(app, key, button == MediaKey::Next) else {
                return false;
            };
            app.play_voice(key.0, id);
        }
        _ => perform(app, key, Action::Toggle),
    }
    true
}

pub(crate) fn tick(app: &mut App, ctx: &egui::Context, owner: isize) {
    let Some(mut round) = app.voice.round.take() else {
        return;
    };
    let key = round.key;
    if round.account != (app.account.id, app.auth_generation)
        || app.passcode.locked()
        || app.signing_out
        || app.voice.recording.is_some()
        || app.message_for_action(key.0, key.1).is_some_and(|m| {
            !notes::available(m) || m.media.as_ref().is_none_or(|f| f.id != round.media)
        })
    {
        return;
    }
    if round.seeking.is_some()
        && super::player::waveform_owner(app, ctx)
        && !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
    {
        let _ = round.control(Action::CancelSeek);
    }
    match round.advance(ctx, owner, app.settings.music) {
        Err(error) => app.voice_error(error.to_string()),
        Ok(false) => {
            if !round.heard
                && !round.waiting()
                && round.elapsed > 0.
                && matches!(&round.state, State::Running(active) if active.seek.is_none())
            {
                notes::listened(app, key);
                round.heard = true;
            }
            app.voice.round = Some(round);
        }
        Ok(true) => {
            if let Some(id) = adjacent(app, key, true) {
                app.play_voice(key.0, id);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn only_accepts_clock_samples_near_the_new_video_note_position() {
    let delay = Duration::from_millis(100);
    assert!(caught_up(1., 1.02, delay, 10));
    assert!(caught_up(1., 1.25, delay, 25));
    assert!(caught_up(0.8, 0.7999, delay, 5));
    assert!(!caught_up(0.8, 0.96, delay, 5));
    assert!(!caught_up(0.8, 0.15, delay, 10));
    assert!(!caught_up(0.15, 0.8, delay, 10));
}

#[cfg(test)]
#[test]
fn seek_pause_resume_and_end_of_real_note_release_both_stream_readers() {
    use crate::telegram::stories::VideoFile;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };
    let ctx = egui::Context::default();
    let mut app = App::isolated(&ctx);
    app.settings.music.muted = true;
    let path = std::env::temp_dir().join(format!(
        "rayugram-note-{}-{}.mp4",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    std::fs::write(&path, include_bytes!("../stories/test-h264-aac.mp4")).unwrap();
    let (reply, rx) = oneshot::channel();
    assert!(
        reply
            .send(PlaybackSource::File(std::sync::Arc::new(VideoFile(
                path.clone()
            ))))
            .is_ok()
    );
    app.voice.round = Some(Round {
        key: (4123, 7),
        media: 3123,
        account: (app.account.id, app.auth_generation),
        started: Instant::now(),
        playing: true,
        elapsed: 0.,
        length: 2.,
        seeking: None,
        state: State::Waiting(rx),
        heard: false,
    });
    let now = Instant::now();
    let mut stage = 0;
    let mut paused_at = now;
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        tick(&mut app, &ctx, 0);
        let Some(round) = app.voice.round.as_mut() else {
            break;
        };
        if round.elapsed > 0.08 && stage == 0 {
            assert!(round.texture().is_some());
            assert!(round.heard);
            round.control(Action::Toggle).unwrap();
            assert!(!round.playing);
            round.control(Action::Preview(0.53)).unwrap();
            assert!((round.progress() - 0.53).abs() < 0.001);
            round.control(Action::Seek(0.53)).unwrap();
            assert!(round.playing);
            assert!(round.seeking.is_none());
            round.control(Action::Toggle).unwrap();
            assert!(!round.playing);
            paused_at = Instant::now();
            stage = 1;
        } else if stage == 1 && paused_at.elapsed() >= Duration::from_millis(200) {
            // The MP4 has a non-integer duration. Use the duration reported
            // by the actual media clock, including its audio track.
            assert!(!round.playing);
            assert!((round.progress() - 0.53).abs() < 0.04, "{}", round.elapsed);
            round.control(Action::Toggle).unwrap();
            assert!(round.playing);
            stage = 2;
        } else if stage == 2 && round.elapsed > 0.93 {
            // Verify actual forward motion after resuming the native clock.
            assert!(round.playing);
            assert!(round.elapsed < round.length);
            round.control(Action::Seek(0.7)).unwrap();
            round.control(Action::Preview(0.14)).unwrap();
            round.control(Action::Seek(0.14)).unwrap();
            assert!(round.playing);
            assert!((round.progress() - 0.14).abs() < 0.001);
            stage = 3;
        } else if stage == 3 && round.elapsed > 0.29 {
            // A previous sample around 0.93 must not move us back to
            // the old frame while seeking toward the beginning.
            assert!(round.elapsed < 0.85, "stale sample {}", round.elapsed);
            assert!(matches!(&round.state, State::Running(s) if s.seek.is_none()));
            stage = 4;
        }
        assert!(
            now.elapsed().as_secs() < 10,
            "stage {stage}, {},{}",
            round.elapsed,
            round.length
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(stage, 4, "{:?}", app.status_notice);
    assert!(app.status_notice.is_none(), "{:?}", app.status_notice);
    while path.exists() && now.elapsed().as_secs() < 12 {
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(!path.exists());
}
