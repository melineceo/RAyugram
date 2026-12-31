//! OverlayWidget keeps story controls, caption and masks on top of the video.
//! Use the media player's clock, with a composited frame instead of a child
//! window which would obscure the overlays and trim the video when paused.
use super::*;
use crate::ui::media_view::PlaybackPreferences;

#[cfg(windows)]
pub(super) struct Clip {
    clock: video::Player,
    frames: crate::ui::media_view::Frames,
    started: Instant,
    running: bool,
    volume: Option<(f32, bool)>,
    activity: crate::ui::media_view::VideoActivity,
}

#[cfg(windows)]
impl Clip {
    fn new(
        ctx: &egui::Context,
        source: crate::telegram::media_view::PlaybackSource,
        owner: isize,
        copy: bool,
        duration: Option<f64>,
    ) -> anyhow::Result<Self> {
        let clock = video::Player::open_viewer(source.clone(), owner)?.with_duration_hint(duration);
        let mut frames = crate::ui::media_view::Frames::start(source, ctx.clone())?;
        frames.retain_snapshot(copy);
        Ok(Self {
            clock,
            frames,
            started: Instant::now(),
            running: false,
            volume: None,
            activity: Default::default(),
        })
    }
    fn tick(
        &mut self,
        ctx: &egui::Context,
        paused: bool,
        prefs: PlaybackPreferences,
    ) -> anyhow::Result<Option<(f32, f32)>> {
        if self.frames.handle().is_none() || !self.clock.ready() {
            ctx.request_repaint_after(Duration::from_millis(33));
            self.frames.update(ctx, 0.)?;
            anyhow::ensure!(
                self.started.elapsed() < Duration::from_secs(18),
                "Истекло время подготовки видео"
            );
            return Ok(None);
        }
        let volume = (prefs.volume.clamp(0.01, 1.), prefs.muted);
        if self.volume != Some(volume) && self.clock.has_audio() != Some(false) {
            self.clock.set_volume(volume.0)?;
            self.clock.set_muted(volume.1)?;
            self.volume = Some(volume);
        }
        if self.running == paused || (!paused && self.clock.pending_start()) {
            self.clock.playing(!paused)?;
            self.running = !paused;
        }
        let (pos, len) = self.clock.position()?;
        self.frames.update(ctx, pos)?;
        self.activity.frame(pos, !paused);
        if !paused {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        Ok(Some((pos, len)))
    }
}

impl Viewer {
    pub(crate) fn last_video_activity(&self) -> Option<Instant> {
        #[cfg(windows)]
        if let Some(clip) = &self.clip {
            return clip.activity.at;
        }
        None
    }

    pub(super) fn copy_image(&self) -> Option<&egui::ColorImage> {
        let c = self.content.as_ref().filter(|c| c.can_download)?;
        match &c.media {
            StoryMedia::Photo(image) => Some(image),
            #[cfg(windows)]
            StoryMedia::Video(_) => self.clip.as_ref()?.frames.snapshot(),
            #[cfg(not(windows))]
            StoryMedia::Video(_) => None,
        }
    }

    pub(super) fn has_audio(&self) -> bool {
        if !self.content.as_ref().is_some_and(|c| c.has_sound) {
            return false;
        }
        #[cfg(windows)]
        if self.clip.as_ref().and_then(|c| c.clock.has_audio()) == Some(false) {
            return false;
        }
        true
    }

    pub(super) fn playback(
        &mut self,
        ui: &egui::Ui,
        paused: bool,
        prefs: PlaybackPreferences,
        card: Rect,
    ) -> f32 {
        let mut duration = 5.;
        let mut texture = None;
        if let Some(content) = &self.content
            && self.error.is_none()
        {
            match &content.media {
                StoryMedia::Photo(image) => {
                    let now = Instant::now();
                    if let Some(old) = self.last_tick.replace(now)
                        && !paused
                        && self.was_running
                    {
                        self.elapsed += now.duration_since(old).as_secs_f32();
                    }
                    self.was_running = !paused;
                    if !paused {
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                    }
                    texture = Some(
                        self.texture
                            .get_or_insert_with(|| {
                                ui.ctx().load_texture(
                                    format!("story-{}", self.token),
                                    image.clone(),
                                    egui::TextureOptions::LINEAR,
                                )
                            })
                            .clone(),
                    );
                }
                StoryMedia::Video(source) => {
                    #[cfg(windows)]
                    {
                        let result = (|| -> anyhow::Result<()> {
                            if self.clip.is_none() {
                                self.clip = Some(Clip::new(
                                    ui.ctx(),
                                    source.clone(),
                                    self.owner,
                                    content.can_download,
                                    content.duration,
                                )?);
                            }
                            let clip = self.clip.as_mut().unwrap();
                            if let Some((elapsed, len)) = clip.tick(ui.ctx(), paused, prefs)? {
                                self.elapsed = elapsed;
                                duration = len;
                            }
                            texture = clip.frames.handle().cloned();
                            Ok(())
                        })();
                        if let Err(error) = result {
                            self.clip = None;
                            self.error = Some(format!("Не удалось воспроизвести видео: {error}"));
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = (source, prefs);
                        self.error = Some("Видеопроигрыватель недоступен на этой платформе".into());
                    }
                }
            }
        }
        let waiting = texture.is_none();
        let cover = self
            .covers
            .get(&self.queue[self.index])
            .and_then(|c| match c {
                Cover::Ready(t) => Some(t),
                _ => None,
            });
        ui.painter().rect_filled(card, 8., Color32::BLACK);
        if let Some(frame) = texture.as_ref().or(cover) {
            // Keep the editor's background (including a baked-in blur) intact.
            // Never stretch the source or cut off a non-portrait story.
            let size = frame.size_vec2();
            let scale = (card.width() / size.x).min(card.height() / size.y);
            let fitted = Rect::from_center_size(card.center(), (size * scale).round());
            let uv = Rect::from_min_max(
                ((card.min - fitted.min) / fitted.size()).to_pos2(),
                ((card.max - fitted.min) / fitted.size()).to_pos2(),
            );
            ui.painter().with_clip_rect(fitted).add(
                egui::epaint::RectShape::filled(card, 8., Color32::WHITE)
                    .with_texture(frame.id(), uv),
            );
        }
        if waiting && self.error.is_none() {
            ui.painter()
                .circle_filled(card.center(), 20., Color32::from_black_alpha(90));
            egui::Spinner::new()
                .size(30.)
                .color(Color32::WHITE)
                .paint_at(ui, Rect::from_center_size(card.center(), Vec2::splat(32.)));
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        if duration > 0. && self.error.is_none() {
            (self.elapsed / duration).clamp(0., 1.)
        } else {
            0.
        }
    }
}

#[derive(Default)]
pub(super) struct Volume {
    hovering: Option<Instant>,
}

impl Volume {
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        button: Pos2,
        sound: bool,
        prefs: &mut PlaybackPreferences,
        blocked: bool,
    ) -> bool {
        use super::visuals::{Symbol, control};
        let rect = Rect::from_min_size(button - Vec2::splat(20.), egui::vec2(40., 135.));
        let over = Rect::from_center_size(button, Vec2::splat(40.));
        let now = Instant::now();
        let hovering = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| over.contains(p) || self.hovering.is_some() && rect.contains(p));
        if !sound || blocked {
            self.hovering = None;
        } else if hovering {
            self.hovering = Some(now);
        } else if self
            .hovering
            .is_some_and(|t| now.duration_since(t) > Duration::from_millis(200))
        {
            self.hovering = None;
        }
        let old = *prefs;
        let shown = if prefs.muted || !sound {
            0.
        } else {
            prefs.volume
        };
        if self.hovering.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(201));
            ui.painter()
                .rect_filled(rect, 20., super::super::theme::color("mediaviewSaveMsgBg"));
            let track = Rect::from_min_size(button + egui::vec2(-6., 20.), egui::vec2(12., 75.));
            let response = ui
                .interact(
                    track.expand2(egui::vec2(8., 0.)),
                    ui.scope_id().with("stories-volume-slider"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if (response.is_pointer_button_down_on() || response.clicked() || response.dragged())
                && let Some(p) = response.interact_pointer_pos()
            {
                let value = ((track.bottom() - p.y) / track.height()).clamp(0., 1.);
                prefs.muted = value == 0.;
                if !prefs.muted {
                    prefs.volume = value;
                }
                self.hovering = Some(now);
            }
            let x = button.x;
            let y = track.bottom() - track.height() * shown;
            ui.painter()
                .vline(x, track.y_range(), (3., Color32::from_white_alpha(105)));
            ui.painter()
                .vline(x, y..=track.bottom(), (3., Color32::WHITE));
            ui.painter()
                .circle_filled(egui::pos2(x, y), 6., Color32::WHITE);
        }
        let icon = if shown <= 0. {
            Symbol::Mute
        } else if shown < 0.5 {
            Symbol::Low
        } else {
            Symbol::Volume
        };
        if control(
            ui,
            button,
            Vec2::splat(40.),
            icon,
            if !sound {
                "Без звука"
            } else if prefs.muted {
                "Включить звук"
            } else {
                "Выключить звук"
            },
        ) && sound
            && !blocked
        {
            prefs.muted = !prefs.muted;
        }
        old != *prefs
    }
}
