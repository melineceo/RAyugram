use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::{
    telegram::media_view::PlaybackSource,
    ui::{assets::MediaContent, channel_tools::resource, theme::color},
};

#[cfg(windows)]
pub(in crate::ui) mod rotation;
#[cfg(windows)]
mod snapshot;
#[cfg(windows)]
pub(super) fn rotate_image(image: egui::ColorImage, turns: u8) -> egui::ColorImage {
    snapshot::rotate(image, turns)
}
mod input;
pub(in crate::ui) mod speed;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub(in crate::ui) volume: f32,
    pub(in crate::ui) muted: bool,
    rate: f32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 0.9,
            muted: false,
            rate: 1.,
        }
    }
}

// AyuGram updates the idle clock on UpdateVideo, never because a
// paused, buffering or finished player merely requested another paint.
#[derive(Default)]
pub(in crate::ui) struct VideoActivity {
    position: f32,
    pub(in crate::ui) at: Option<Instant>,
}

impl VideoActivity {
    pub(in crate::ui) fn frame(&mut self, position: f32, playing: bool) {
        if playing && position.is_finite() && position > 0. && position != self.position {
            self.at = Some(Instant::now());
        }
        self.position = position;
    }
}

pub(super) struct State {
    paused: bool,
    pub(super) duration_hint: Option<f64>,
    pub(super) activity: VideoActivity,
    #[cfg(windows)]
    stills: snapshot::Stills,
    volume: f32,
    muted: bool,
    rate: f32,
    speed_menu: speed::Menu,
    input: input::Input,
    seek_preview: Option<f32>,
    #[cfg(windows)]
    rotated: Option<rotation::Frames>,
    #[cfg(windows)]
    rotation_error: Option<Instant>,
    elapsed: Duration,
    running: Option<Instant>,
    #[cfg(windows)]
    player: Option<crate::ui::stories::video::Player>,
    #[cfg(windows)]
    native_running: bool,
    #[cfg(windows)]
    loading_at: Option<Instant>,
    error: Option<String>,
}

impl State {
    pub(super) fn new(preferences: Preferences) -> Self {
        Self {
            paused: false,
            duration_hint: None,
            activity: Default::default(),
            #[cfg(windows)]
            stills: Default::default(),
            volume: preferences.volume.clamp(0.01, 1.),
            muted: preferences.muted,
            rate: preferences.rate.clamp(0.5, 2.5),
            speed_menu: speed::Menu::default(),
            input: Default::default(),
            seek_preview: None,
            #[cfg(windows)]
            rotated: None,
            #[cfg(windows)]
            rotation_error: None,
            elapsed: Duration::ZERO,
            running: None,
            #[cfg(windows)]
            player: None,
            #[cfg(windows)]
            native_running: false,
            #[cfg(windows)]
            loading_at: None,
            error: None,
        }
    }
    pub(super) fn preferences(&self) -> Preferences {
        Preferences {
            volume: self.volume,
            muted: self.muted,
            rate: self.input.saved(self.rate),
        }
    }

    pub(super) fn settings_open(&self) -> bool {
        self.speed_menu.is_open()
    }

    #[cfg(windows)]
    pub(super) fn rotate_video(&mut self, ui: &egui::Ui, file: &PlaybackSource, turns: u8) -> bool {
        self.rotation_error = None;
        if turns == 0 {
            self.rotated = None;
            return true;
        }
        if self.rotated.is_none() {
            match rotation::Frames::start(file.clone(), ui.ctx().clone()) {
                Ok(frames) => self.rotated = Some(frames),
                Err(_) => {
                    self.rotation_error = Some(Instant::now());
                    return false;
                }
            }
        }
        true
    }

    #[cfg(windows)]
    pub(super) fn freeze(&mut self, ui: &egui::Ui, sharing: bool) {
        let at = self
            .player
            .as_ref()
            .filter(|_| sharing && self.rotated.is_none())
            .and_then(|p| Some((p.source(), self.position()?)));
        self.stills.freeze(ui.ctx(), at);
    }

    pub(super) fn rotated_texture(&self) -> Option<egui::TextureId> {
        #[cfg(windows)]
        {
            self.stills
                .texture()
                .or_else(|| self.rotated.as_ref()?.texture())
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    #[cfg(windows)]
    pub(super) fn rotation_failed(&self, ui: &egui::Ui, rect: Rect) -> bool {
        let Some(at) = self.rotation_error else {
            return false;
        };
        if at.elapsed() < Duration::from_secs(3) {
            let bounds = Rect::from_center_size(rect.center(), vec2(210., 38.));
            ui.painter()
                .rect_filled(bounds, 6., color("mediaviewSaveMsgBg"));
            ui.painter().text(
                bounds.center(),
                egui::Align2::CENTER_CENTER,
                "Не удалось повернуть видео",
                FontId::proportional(13.),
                Color32::WHITE,
            );
            ui.ctx().request_repaint_after(
                Duration::from_secs(3) - at.elapsed().min(Duration::from_secs(3)),
            );
        }
        true
    }

    #[cfg(windows)]
    fn update_rotation(&mut self, ui: &egui::Ui, position: f32) {
        if let Some(frames) = &mut self.rotated
            && frames.update(ui.ctx(), position).is_err()
        {
            self.rotated = None;
            self.rotation_error = Some(Instant::now());
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.error.is_some()
    }
    pub(super) fn video_aspect(&self) -> Option<f32> {
        self.video_dimensions().map(|size| size.x / size.y)
    }

    pub(super) fn video_dimensions(&self) -> Option<Vec2> {
        #[cfg(windows)]
        {
            self.player.as_ref()?.video_dimensions()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    pub(super) fn position(&self) -> Option<f32> {
        #[cfg(windows)]
        {
            let (at, total) = self.player.as_ref()?.position().ok()?;
            (total > 0. && at.is_finite()).then(|| at.clamp(0., total))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    pub(super) fn copy_frame(&mut self, ctx: &egui::Context, turns: u8) {
        #[cfg(windows)]
        if let Some(seconds) = self.position()
            && let Some(player) = &self.player
        {
            self.stills.copy(player.source(), seconds, turns, ctx);
        }
        #[cfg(not(windows))]
        let _ = (ctx, turns);
    }
    pub(super) fn finish_copy(&mut self, ui: &egui::Ui, allowed: bool, rect: Rect) {
        #[cfg(windows)]
        self.stills.finish_copy(ui, allowed, rect);
        #[cfg(not(windows))]
        let _ = (ui, allowed, rect);
    }
    pub(super) fn pause(&mut self) {
        if !self.paused {
            self.toggle();
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new(self.preferences());
    }

    pub(super) fn shortcut(&mut self, key: crate::ui::shortcuts::MediaKey) {
        use crate::ui::shortcuts::MediaKey::*;
        match key {
            Play | PlayPause => self.toggle(),
            Pause if !self.paused => self.toggle(),
            Stop => {
                self.paused = true;
                self.running = None;
                self.elapsed = Duration::ZERO;
                self.seek_preview = None;
                #[cfg(windows)]
                {
                    self.stills.ended = false;
                    if let Some(player) = &self.player
                        && let Err(e) = player.seek(0.)
                    {
                        self.error = Some(e.to_string());
                    }
                }
            }
            _ => (),
        }
    }

    pub(super) fn toggle(&mut self) {
        self.paused = !self.paused;
        #[cfg(windows)]
        if !self.paused {
            self.stills.ended = false;
        }
        if self.paused
            && let Some(started) = self.running.take()
        {
            self.elapsed += started.elapsed().mul_f32(self.rate);
        }
    }

    pub(super) fn image_frame<'a>(
        &mut self,
        media: &'a MediaContent,
    ) -> (&'a egui::TextureHandle, Option<Duration>) {
        if !self.paused {
            self.running.get_or_insert_with(Instant::now);
        }
        let elapsed = self.elapsed
            + self
                .running
                .map_or(Duration::ZERO, |start| start.elapsed().mul_f32(self.rate));
        let elapsed = elapsed.as_millis() % media.duration.as_millis().max(1);
        let index = media
            .deadlines
            .partition_point(|t| t.as_millis() <= elapsed)
            .min(media.frames.len() - 1);
        let delay = (!self.paused).then(|| {
            let ms = media.deadlines[index]
                .as_millis()
                .saturating_sub(elapsed)
                .max(1) as u64;
            Duration::from_millis(ms).div_f32(self.rate)
        });
        (&media.frames[index], delay)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        owner: isize,
        video: Option<&PlaybackSource>,
        bitmap_duration: Option<Duration>,
        picture: Rect,
        rect: Rect,
        gif: bool,
        allow_pip: bool,
        more_popup: Option<Rect>,
        video_fullscreen: &mut bool,
        chrome_visible: bool,
    ) -> bool {
        let bar = Rect::from_center_size(
            pos2(rect.center().x, rect.bottom() - 42.),
            vec2(rect.width().min(480.), CONTROLS_HEIGHT),
        );
        let center = pos2(bar.center().x, bar.top() + 22.);
        ui.interact(
            bar,
            ui.scope_id().with("viewer-transport"),
            egui::Sense::click(),
        );
        ui.painter()
            .rect_filled(bar, 9., color("mediaviewSaveMsgBg"));
        let (name, mask, label) = if self.paused {
            (
                "viewer-play",
                resource!("player/player_play_big"),
                "Воспроизвести",
            )
        } else {
            (
                "viewer-pause",
                resource!("player/player_pause_big"),
                "Пауза",
            )
        };
        if button(ui, name, center, 40., mask, label).clicked() {
            self.toggle();
        }
        let pip_available = allow_pip && video.is_some() && self.native_ready();
        if allow_pip
            && button(
                ui,
                if *video_fullscreen {
                    "viewer-video-restore"
                } else {
                    "viewer-video-fullscreen"
                },
                pos2(
                    bar.right() - if pip_available { 96. } else { 60. },
                    center.y,
                ),
                32.,
                if *video_fullscreen {
                    resource!("player/player_minimize")
                } else {
                    resource!("player/player_fullscreen")
                },
                if *video_fullscreen {
                    "Выйти из полноэкранного режима"
                } else {
                    "Полноэкранный режим"
                },
            )
            .clicked()
        {
            *video_fullscreen = !*video_fullscreen;
            ui.ctx().request_repaint();
        }
        let pip = pip_available
            && button(
                ui,
                "viewer-pip",
                pos2(bar.right() - 60., center.y),
                32.,
                resource!("player/player_pip"),
                "Картинка в картинке",
            )
            .clicked();
        let quality = self
            .video_dimensions()
            .map(|size| size.x.min(size.y).round() as u32)
            .unwrap_or(0);
        let hold_rect = self.input.paint(ui, rect);
        let (speed_popup, requested_rate) = if more_popup.is_some() {
            self.speed_menu = speed::Menu::default();
            (None, None)
        } else {
            self.speed_menu
                .show(ui, bar, self.input.saved(self.rate), quality)
        };
        if let Some(rate) = requested_rate {
            self.set_rate(rate);
        }
        self.show_volume(ui, bar);
        #[cfg(windows)]
        if let Some(file) = video
            && self.error.is_none()
            && owner != 0
        {
            let windowed = chrome_visible
                && !*video_fullscreen
                && !ui.input(|input| input.viewport().fullscreen.unwrap_or(false));
            let title = |offset: f32| {
                windowed.then(|| {
                    Rect::from_center_size(rect.right_top() + vec2(-offset, 16.), vec2(16., 16.))
                })
            };
            // The Windows video surface is above egui. Leave room for the
            // title icons without changing the video geometry in a small window.
            let covers = [
                speed_popup,
                more_popup,
                (*video_fullscreen && ui.opacity() > 0.).then_some(bar),
                title(22.),
                title(66.),
                title(110.),
                hold_rect,
            ];
            if let Err(error) = self.update_native(ui, file, owner, picture, gif, bar, covers) {
                self.player = None;
                self.error = Some(format!("Не удалось воспроизвести видео: {error}"));
            }
        }
        #[cfg(not(windows))]
        let _ = (video, owner, speed_popup, picture, gif);
        if let Some(duration) = bitmap_duration.filter(|duration| !duration.is_zero()) {
            let seconds = duration.as_secs_f32();
            let position = self.elapsed_time().as_secs_f32() % seconds;
            let seek = self
                .input
                .seek
                .take()
                .map(|s| s.target(position, seconds, None));
            if let Some((_, stay_paused)) = seek {
                self.paused = stay_paused;
            }
            if let Some(position) = self
                .timeline(ui, bar, position, seconds)
                .or(seek.map(|p| p.0))
            {
                self.elapsed = Duration::from_secs_f32(position);
                self.running = (!self.paused).then(Instant::now);
                ui.ctx().request_repaint();
            }
        } else if !self.native_ready() {
            self.timeline(ui, bar, 0., 0.);
        }
        if let Some(error) = &self.error {
            let label = ui.painter().layout(
                error.clone(),
                FontId::proportional(13.),
                Color32::WHITE,
                rect.width().min(400.),
            );
            let center = rect.center();
            let bounds = Rect::from_center_size(center, label.size() + vec2(22., 12.));
            ui.painter()
                .rect_filled(bounds, 6., color("mediaviewCaptionBg"));
            ui.painter()
                .galley(center - label.size() / 2., label, Color32::WHITE);
        }
        pip
    }

    fn native_ready(&self) -> bool {
        #[cfg(windows)]
        {
            self.player.as_ref().is_some_and(|player| player.ready())
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn elapsed_time(&self) -> Duration {
        self.elapsed
            + self
                .running
                .map_or(Duration::ZERO, |start| start.elapsed().mul_f32(self.rate))
    }

    fn set_rate(&mut self, rate: f32) {
        if self.rate == rate {
            return;
        }
        #[cfg(windows)]
        if let Some(player) = &self.player
            && player.ready()
            && player.set_rate(rate).is_err()
        {
            return;
        }
        self.elapsed = self.elapsed_time();
        self.running = self.running.map(|_| Instant::now());
        self.rate = rate;
    }

    fn show_volume(&mut self, ui: &egui::Ui, bar: Rect) {
        let level = if self.muted { 0. } else { self.volume };
        let (name, mask, hint) = if self.muted {
            (
                "viewer-unmute",
                resource!("player/player_volume_off"),
                "Включить звук",
            )
        } else if level < 0.5 {
            (
                "viewer-mute-quiet",
                resource!("player/player_volume_small"),
                "Выключить звук",
            )
        } else {
            (
                "viewer-mute",
                resource!("player/player_volume_on"),
                "Выключить звук",
            )
        };
        let toggle = button(ui, name, bar.left_top() + vec2(22., 22.), 32., mask, hint);
        let rail = Rect::from_min_size(bar.left_top() + vec2(41., 16.), vec2(75., 12.));
        let (_, requested) = media_slider(ui, "viewer-volume", rail, level, true);
        if toggle.clicked() {
            self.muted = !self.muted;
        } else if let Some(value) = requested {
            self.muted = value == 0.;
            if value > 0. {
                self.volume = value;
            }
        } else {
            return;
        }
        #[cfg(windows)]
        if let Some(player) = &self.player
            && player.has_audio() == Some(true)
        {
            let _ = player.set_volume(self.volume);
            let _ = player.set_muted(self.muted);
        }
    }

    fn timeline(&mut self, ui: &egui::Ui, bar: Rect, position: f32, length: f32) -> Option<f32> {
        let ink = color("mediaviewPlaybackProgressFg");
        let font = crate::ui::theme::semibold(12.);
        let shown = self.seek_preview.unwrap_or(position).clamp(0., length);
        let played = ui
            .painter()
            .layout_no_wrap(duration_text(shown), font.clone(), ink);
        let remaining = ui.painter().layout_no_wrap(
            time_left(length, shown),
            font,
            ink,
        );
        let slider = Rect::from_min_max(
            bar.left_top() + vec2(24. + played.size().x, 49.),
            bar.right_top() + vec2(-24. - remaining.size().x, 61.),
        );
        ui.painter()
            .galley(bar.left_top() + vec2(14., 46.), played, ink);
        ui.painter().galley(
            bar.right_top() + vec2(-14. - remaining.size().x, 46.),
            remaining,
            ink,
        );
        let (response, fraction) = media_slider(
            ui,
            "viewer-seek",
            slider,
            if length > 0. { shown / length } else { 0. },
            length > 0.,
        );
        self.seek_preview = fraction.map(|value| value * length);
        self.seek_preview
            .filter(|_| response.clicked() || response.drag_stopped())
    }

    #[cfg(windows)]
    pub(super) fn reparent(&self, owner: isize) -> windows::core::Result<()> {
        if let Some(player) = &self.player {
            player.reparent(owner)?;
        }
        Ok(())
    }

    #[cfg(windows)]
    pub(super) fn floating(
        &mut self,
        ui: &mut egui::Ui,
        owner: isize,
        rect: Rect,
        surface: &egui::Response,
        gif: bool,
        drag: &mut super::pip::placement::Drag,
        aspect: f32,
        turns: u8,
        panel: &mut super::pip::controls::State,
        corners: crate::ui::stories::video::Corners,
    ) -> windows::core::Result<super::pip::Outcome> {
        use super::pip::{
            Outcome,
            controls::{self, Layout},
        };
        let hovering = surface.contains_pointer()
            || ui.rect_contains_pointer(rect)
            || panel.seek.is_some()
            || ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let opacity = controls::fade(ui, "shown", hovering);
        let player = self.player.as_ref().unwrap();
        player.reparent(owner)?;
        let (position, duration) = player.position()?;
        self.activity.frame(position, !self.paused);
        if !gif {
            self.stills
                .update(ui.ctx(), player.source(), position, duration);
        }
        self.update_rotation(ui, position);
        let player = self.player.as_ref().unwrap();
        let at = (opacity > 0. && self.rotated.is_none() && !self.stills.ended).then_some(position);
        let overlay = panel.texture(ui, rect, player.source(), at);
        let texture = self.rotated_texture().or(overlay);
        if let Some(texture) = texture {
            let size = if turns % 2 == 0 {
                rect.size()
            } else {
                rect.size().yx()
            };
            super::paint_picture(
                ui,
                rect,
                Rect::from_center_size(rect.center(), size),
                texture,
                turns,
            );
        }
        let layout = Layout::new(rect);
        let sound = !gif && player.has_audio() == Some(true);
        let can_seek = !gif && duration > 0.;
        let dragged = drag.update(ui, owner, rect, aspect, |pos| {
            layout.on_control(pos, sound, can_seek)
        });
        let scale = ui.ctx().pixels_per_point();
        if texture.is_some() || self.stills.ended {
            player.place(Rect::ZERO, scale)?;
        } else {
            let show = opacity > 0.;
            // Reserve the icons if no composited frame is available yet.
            player.place_floating(
                rect,
                if show { 36. } else { 0. },
                if show && can_seek { 28. } else { 0. },
                if show { 16. } else { 0. },
                scale,
                corners,
            )?;
        }
        let mut sought = false;
        if opacity > 0. || hovering {
            ui.multiply_opacity(opacity);
            ui.painter().rect_filled(rect, 0., color("radialBg"));
            if controls::button(
                ui,
                "pip-close",
                layout.close,
                resource!("player/player_pip_close"),
            ) {
                return Ok(Outcome::Close);
            }
            if controls::button(
                ui,
                "pip-enlarge",
                layout.enlarge,
                resource!("player/player_pip_enlarge"),
            ) {
                return Ok(Outcome::Restore);
            }
            let (key, icon) = if self.paused {
                ("pip-play", resource!("player/player_pip_play"))
            } else {
                ("pip-pause", resource!("player/player_pip_pause"))
            };
            controls::icon(ui, key, rect, icon, surface.hovered());
            if sound {
                let level = if self.muted { 0. } else { self.volume };
                let (key, icon) = if level <= 0. {
                    ("pip-unmute", resource!("player/player_volume_off"))
                } else if level < 0.5 {
                    ("pip-volume-small", resource!("player/player_volume_small"))
                } else {
                    ("pip-mute", resource!("player/player_volume_on"))
                };
                let toggle = controls::button(ui, key, layout.sound, icon);
                let request = layout
                    .volume
                    .and_then(|r| controls::slider(ui, "pip-volume", r, level).1);
                if toggle || request.is_some() {
                    if toggle {
                        self.muted = level > 0.;
                        if self.volume == 0. {
                            self.volume = 1.;
                        }
                    } else if let Some(value) = request {
                        self.muted = value == 0.;
                        if value > 0. {
                            self.volume = value;
                        }
                    }
                    player.set_volume(self.volume)?;
                    player.set_muted(self.muted)?;
                }
            }
            if can_seek {
                let (response, request) =
                    controls::slider(ui, "pip-progress", layout.progress, position / duration);
                let when = request.map_or(position, |value| value * duration);
                for (text, align, corner, offset) in [
                    (
                        duration_text(when),
                        egui::Align2::LEFT_BOTTOM,
                        rect.left_bottom(),
                        vec2(6., -8.),
                    ),
                    (
                        time_left(duration, when),
                        egui::Align2::RIGHT_BOTTOM,
                        rect.right_bottom(),
                        vec2(-6., -8.),
                    ),
                ] {
                    ui.painter().text(
                        corner + offset,
                        align,
                        text,
                        FontId::proportional(11.),
                        color("mediaviewPipControlsFgOver"),
                    );
                }
                if request.is_some() && panel.begin_seek(self.paused, self.stills.ended) {
                    player.playing(false)?;
                    self.paused = true;
                    self.native_running = false;
                }
                if panel.seek.is_some()
                    && (response.clicked()
                        || response.drag_stopped()
                        || !ui.input(|i| i.pointer.primary_down()))
                {
                    let resume = panel.seek.take().unwrap();
                    let end = when >= duration;
                    player.seek(when)?;
                    self.stills.ended = end;
                    self.paused = end || !resume;
                    if !self.paused {
                        player.playing(true)?;
                    }
                    self.native_running = !self.paused;
                    sought = true;
                    ui.ctx().request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if can_seek && position >= duration && !sought && panel.seek.is_none() {
            self.paused = true;
            self.native_running = false;
            if !self.stills.ended {
                ui.ctx().request_repaint();
            }
            self.stills.ended = true;
        }
        if !dragged && surface.clicked() && !sought {
            let restore = surface.double_clicked();
            self.paused = panel.toggle(self.paused, restore);
            if !self.paused {
                self.stills.ended = false;
                player.rewind_if_ended()?;
            }
            player.playing(!self.paused)?;
            self.native_running = !self.paused;
            if restore {
                return Ok(Outcome::Restore);
            }
        }
        if !self.paused {
            if gif {
                player.rewind_if_ended()?;
            }
            ui.ctx().request_repaint_after(Duration::from_millis(35));
        }
        Ok(Outcome::Keep)
    }

    #[cfg(windows)]
    fn update_native(
        &mut self,
        ui: &mut egui::Ui,
        file: &PlaybackSource,
        owner: isize,
        picture: Rect,
        gif: bool,
        bar: Rect,
        covers: [Option<Rect>; 7],
    ) -> windows::core::Result<()> {
        if self.player.is_none() {
            let player = crate::ui::stories::video::Player::open_viewer(file.clone(), owner)?
                .with_duration_hint(self.duration_hint);
            self.player = Some(player);
            self.loading_at = Some(Instant::now());
        }
        let player = self.player.as_ref().unwrap();
        let scale = ui.ctx().pixels_per_point();
        player.reparent(owner)?;
        if !player.ready() {
            player.place(Rect::ZERO, scale)?;
            if self
                .loading_at
                .is_some_and(|started| started.elapsed() > Duration::from_secs(15))
            {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "Истекло время подготовки видео",
                ));
            }
            egui::Spinner::new().color(Color32::WHITE).paint_at(
                ui,
                Rect::from_center_size(picture.center(), Vec2::splat(30.)),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            return Ok(());
        }
        if self.rotated.is_some() || self.stills.ended {
            player.place(Rect::ZERO, scale)?;
        } else {
            player.place_in_viewer(picture, scale, covers)?;
        }
        if self.loading_at.is_some() {
            if player.has_audio() == Some(true) {
                player.set_volume(self.volume)?;
                player.set_muted(self.muted)?;
            }
            if self.rate != 1. {
                let _ = player.set_rate(self.rate);
            }
        }
        if self.native_running == self.paused || !self.paused && player.pending_start() {
            if !self.paused {
                player.rewind_if_ended()?;
            }
            if let Err(error) = player.playing(!self.paused) {
                if error.code() == windows::Win32::Media::MediaFoundation::MF_E_INVALIDREQUEST
                    && self
                        .loading_at
                        .is_some_and(|start| start.elapsed() < Duration::from_secs(15))
                {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                    return Ok(());
                }
                return Err(error);
            }
            self.native_running = !self.paused;
        }
        self.loading_at = None;
        if gif && !self.paused {
            player.rewind_if_ended()?;
        }
        let (position, length) = player.position()?;
        self.activity
            .frame(position, !self.paused && picture.is_positive());
        if !gif && picture.is_positive() {
            self.stills.update(ui.ctx(), file, position, length);
        }
        self.update_rotation(ui, position);
        let slider = self.timeline(ui, bar, position, length);
        let player = self.player.as_ref().unwrap();
        let keyboard = self
            .input
            .seek
            .take()
            .filter(|_| length.is_finite() && length > 0.)
            .map(|s| {
                let fps = matches!(s, input::Seek::Step(_))
                    .then(|| player.frame_rate())
                    .flatten();
                s.target(position, length, fps)
            });
        let request = slider.or_else(|| keyboard.map(|v| v.0));
        if let Some(position) = request {
            let resume = keyboard.is_some_and(|(_, paused)| !paused)
                || self.stills.ended && keyboard.is_none();
            if position >= length && !gif && length > 0. {
                if self.native_running {
                    player.playing(false)?;
                }
                self.native_running = false;
                self.paused = true;
                self.stills.update(ui.ctx(), file, length, length);
                self.stills.ended = true;
                player.seek(length)?;
            } else {
                player.seek(position)?;
                self.stills.ended = false;
                if resume && self.paused {
                    player.playing(true)?;
                    self.paused = false;
                    self.native_running = true;
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        if !gif && length > 0. && position >= length && !self.paused && request.is_none() {
            self.paused = true;
            self.native_running = false;
            self.stills.ended = true;
            ui.ctx().request_repaint();
        }
        if !self.paused {
            ui.ctx().request_repaint_after(Duration::from_millis(35));
        }
        Ok(())
    }
}

pub(super) const CONTROLS_HEIGHT: f32 = 72.;

// Both PlaybackControls and PiP subtract whole timestamps. Rounding the
// difference instead loses a second when paused between full seconds.
fn time_left(length: f32, position: f32) -> String {
    format!("−{}", duration_text(length.floor() - position.floor()))
}

fn duration_text(seconds: f32) -> String {
    let seconds = seconds.max(0.) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn media_slider(
    ui: &egui::Ui,
    id: &'static str,
    bounds: Rect,
    value: f32,
    enabled: bool,
) -> (egui::Response, Option<f32>) {
    let response = ui
        .interact(
            bounds,
            ui.scope_id().with(id),
            if enabled {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::hover()
            },
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let rail = bounds.shrink2(vec2(0., 4.5));
    let requested = response
        .interact_pointer_pos()
        .filter(|_| {
            response.is_pointer_button_down_on() || response.clicked() || response.drag_stopped()
        })
        .map(|pointer| ((pointer.x - rail.left()) / rail.width().max(1.)).clamp(0., 1.));
    let progress = requested.unwrap_or(value).clamp(0., 1.);
    let x = egui::lerp(rail.x_range(), progress);
    let hot = enabled && (response.hovered() || response.dragged());
    let active = color(if hot {
        "mediaviewPlaybackActiveOver"
    } else {
        "mediaviewPlaybackActive"
    });
    ui.painter()
        .rect_filled(rail, 1.5, color("mediaviewPlaybackInactive"));
    if progress > 0. {
        ui.painter().rect_filled(
            Rect::from_min_max(rail.min, pos2(x, rail.bottom())),
            1.5,
            active,
        );
    }
    if hot {
        ui.painter()
            .circle_filled(pos2(x, rail.center().y), 6., active);
    }
    (response, requested)
}

fn button(
    ui: &egui::Ui,
    id: &'static str,
    center: egui::Pos2,
    size: f32,
    mask: [&[u8]; 3],
    hint: &str,
) -> egui::Response {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let response = ui
        .interact(rect, ui.scope_id().with(id), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let ink = color(if response.hovered() {
        "mediaviewControlFg"
    } else {
        "mediaviewPlaybackActive"
    });
    paint_mask(ui, id, center, mask, ink);
    if hint.is_empty() || ui.opacity() == 0. {
        response
    } else {
        response.on_hover_text(hint)
    }
}

fn paint_mask(ui: &egui::Ui, id: &'static str, center: egui::Pos2, mask: [&[u8]; 3], ink: Color32) {
    let texture = crate::ui::assets::load_adaptive_mask(ui.ctx(), id, mask);
    let size = texture.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(center, size),
        Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
        ink,
    );
}

#[test]
fn only_advancing_video_frames_extend_the_idle_clock() {
    let mut clock = VideoActivity::default();
    clock.frame(0., true);
    clock.frame(42., false);
    clock.frame(42., true);
    assert!(clock.at.is_none());
    clock.frame(42.03, true);
    let mark = clock.at.unwrap();
    clock.frame(42.03, true);
    clock.frame(90., false);
    assert_eq!(clock.at, Some(mark));
}

#[test]
fn player_and_pip_preserve_the_displayed_duration_when_scrubbing() {
    assert_eq!(time_left(12.07, 9.25), "−00:03");
    assert_eq!(time_left(12.07, 9.999), "−00:03");
    assert_eq!(time_left(12.07, 10.), "−00:02");
    assert_eq!(time_left(12.07, 12.2), "−00:00");
    assert_eq!(time_left(3670.5, 69.75), "−1:00:01");
}
