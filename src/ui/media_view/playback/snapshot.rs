//! The native renderer clears its surface when the presentation stops.
//! Read just one decoded sample near EOF. This also works for the range
//! stream, without downloading a second full copy to a temporary file.
use crate::telegram::media_view::PlaybackSource;
use eframe::egui::{self, ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    sync::mpsc::{self, Receiver},
    thread,
};

type Pending = Receiver<windows::core::Result<ColorImage>>;

fn read(
    source: PlaybackSource,
    seconds: f32,
    ctx: &Context,
    turns: u8,
) -> std::io::Result<Pending> {
    let (output, images) = mpsc::channel();
    let ctx = ctx.clone();
    let viewport = ctx.viewport_id();
    thread::Builder::new()
        .name("media-frame".into())
        .spawn(move || {
            let (send, request) = mpsc::channel();
            let (tx, rx) = mpsc::sync_channel(1);
            let time = (f64::from(seconds.max(0.)) * 10_000_000.) as i64;
            let _ = send.send(time);
            drop(send);
            let frame = super::rotation::decode_frames(source.clone(), request, &tx, &ctx)
                .and_then(|()| {
                    rx.try_recv()
                        .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
                })
                .or_else(|native| {
                    crate::telegram::stories::frame::snapshot(&source, seconds).map_err(|_| native)
                })
                .map(|image| rotate(image, turns));
            if output.send(frame).is_ok() {
                ctx.request_repaint_of(viewport);
            }
        })?;
    Ok(images)
}

pub(super) fn rotate(mut image: ColorImage, turns: u8) -> ColorImage {
    if turns % 4 == 0 {
        return image;
    }
    if turns % 4 == 2 {
        image.pixels.reverse();
        return image;
    }
    let [w, h] = image.size;
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for x in 0..w {
        for y in (0..h).rev() {
            pixels.push(image.pixels[y * w + x]);
        }
    }
    if turns % 4 == 3 {
        pixels.reverse();
    }
    ColorImage::new([h, w], pixels)
}

#[derive(Default)]
pub(super) struct Stills {
    requested: bool,
    end: Option<Pending>,
    texture: Option<TextureHandle>,
    copy: Option<Pending>,
    frozen: Option<Pending>,
    paused_frame: Option<TextureHandle>,
    freezing: bool,
    failed: Option<std::time::Instant>,
    pub(super) ended: bool,
}

impl Stills {
    pub(super) fn update(
        &mut self,
        ctx: &Context,
        source: &PlaybackSource,
        pos: f32,
        duration: f32,
    ) {
        if !self.requested
            && duration.is_finite()
            && duration > 0.
            && pos > 0.
            && duration - pos <= 0.75
        {
            self.requested = true;
            self.end = read(source.clone(), duration, ctx, 0).ok();
        }
        if let Some(rx) = &self.end {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok(frame)) => {
                    self.texture =
                        Some(ctx.load_texture("video-last-frame", frame, TextureOptions::LINEAR));
                    ctx.request_repaint();
                }
                _ => {}
            }
            self.end = None;
        }
    }

    pub(super) fn freeze(&mut self, ctx: &Context, at: Option<(&PlaybackSource, f32)>) {
        let Some((file, pos)) = at.filter(|_| !self.ended) else {
            self.frozen = None;
            self.paused_frame = None;
            self.freezing = false;
            return;
        };
        if !self.freezing {
            self.freezing = true;
            self.frozen = read(file.clone(), pos, ctx, 0).ok();
        }
        if let Some(rx) = &self.frozen {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok(frame)) => {
                    self.paused_frame =
                        Some(ctx.load_texture("video-pause", frame, TextureOptions::LINEAR));
                    ctx.request_repaint();
                }
                _ => {}
            }
            self.frozen = None;
        }
    }

    pub(super) fn texture(&self) -> Option<egui::TextureId> {
        if let Some(image) = &self.paused_frame {
            return Some(image.id());
        }
        self.texture
            .as_ref()
            .filter(|_| self.ended)
            .map(TextureHandle::id)
    }

    pub(super) fn copy(&mut self, source: &PlaybackSource, seconds: f32, turns: u8, ctx: &Context) {
        if self.copy.is_some() {
            return;
        }
        self.failed = None;
        match read(source.clone(), seconds, ctx, turns) {
            Ok(rx) => self.copy = Some(rx),
            Err(_) => self.failed = Some(std::time::Instant::now()),
        }
    }

    pub(super) fn finish_copy(&mut self, ui: &egui::Ui, allowed: bool, rect: egui::Rect) {
        if !allowed {
            self.copy = None;
            return;
        }
        if let Some(rx) = &self.copy {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok(frame)) => ui.ctx().copy_image(frame),
                _ => self.failed = Some(std::time::Instant::now()),
            }
            self.copy = None;
        }
        if let Some(at) = self.failed {
            if at.elapsed().as_secs() >= 3 {
                self.failed = None;
                return;
            }
            let area = egui::Rect::from_center_size(rect.center(), egui::vec2(249., 38.));
            ui.painter()
                .rect_filled(area, 6., crate::ui::theme::color("mediaviewSaveMsgBg"));
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Не удалось скопировать кадр",
                egui::FontId::proportional(13.),
                egui::Color32::WHITE,
            );
            ui.ctx().request_repaint_after(
                std::time::Duration::from_secs(3).saturating_sub(at.elapsed()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_of_copied_frame_follows_display_quarter_turns() {
        let image = ColorImage::new([2, 3], (0..6).map(egui::Color32::from_gray).collect());
        let one = rotate(image.clone(), 1);
        assert_eq!(one.size, [3, 2]);
        assert_eq!(
            one.pixels.iter().map(|p| p.r()).collect::<Vec<_>>(),
            [4, 2, 0, 5, 3, 1]
        );
        assert_eq!(rotate(one, 3).pixels, image.pixels);
        assert_eq!(rotate(image.clone(), 2).pixels[0].r(), 5);
    }

    #[test]
    fn last_frame_decodes_after_eof_and_is_retained_only_while_stopped() {
        let path =
            std::env::temp_dir().join(format!("rayugram-last-frame-{}.mp4", std::process::id()));
        std::fs::write(&path, include_bytes!("../../stories/test-h264.mp4")).unwrap();
        let source = PlaybackSource::File(std::sync::Arc::new(
            crate::telegram::stories::VideoFile(path),
        ));
        let ctx = Context::default();
        let sample = read(source.clone(), 2., &ctx, 0)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(sample.size, [64, 64]);
        let mut frames = Stills::default();
        frames.update(&ctx, &source, 0.2, 2.);
        assert!(!frames.requested);
        frames.update(&ctx, &source, 1.5, 2.);
        {
            let start = std::time::Instant::now();
            while frames.end.is_some() && start.elapsed().as_secs() < 6 {
                frames.update(&ctx, &source, 2., 2.);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert!(frames.texture().is_none());
        frames.ended = true;
        assert!(frames.texture().is_some());
        frames.ended = false;
        assert!(frames.texture().is_none());
        let frame = read(source, 0.75, &ctx, 0)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert!(
            frame
                .pixels
                .iter()
                .any(|p| p.r() > 20 || p.b() > 20 || p.g() > 20)
        );
    }
}
