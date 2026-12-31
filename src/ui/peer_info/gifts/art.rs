//! Profile gifts use their model at the size of the destination, not
//! the inline emoji (48px) texture. One cache belongs to one open profile.
use super::*;
use crate::{media::DecodedMedia, telegram::Command, ui::MediaContent};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use tokio::sync::oneshot::{self, error::TryRecvError};

const MAX_PENDING: usize = 2;
const MAX_BYTES: usize = 24 * 1024 * 1024;
const MAX_ITEMS: usize = 64;

struct Entry {
    id: i64,
    side: u32,
    frame: MediaContent,
    tint: Option<Color32>,
    compacted: bool,
    hot: bool,
}

struct Loading {
    id: i64,
    side: u32,
    result: oneshot::Receiver<Result<DecodedMedia, String>>,
}

#[derive(Default)]
pub(super) struct Art {
    ready: VecDeque<Entry>,
    pending: Vec<Loading>,
    failed: HashMap<i64, Instant>,
}

// StickerPremiumMark::ComputeImageColor, RectPart::Center. Decoded
// RGBA is straight-alpha here, while Qt starts with premultiplied pixels.
fn center_color(image: &image::RgbaImage, side: u32) -> Option<Color32> {
    let h = side.min(image.height());
    let w = side.min(image.width());
    let left = (image.width() - w) / 2;
    let top = (image.height() - h) / 2;
    let mut sum = [0u64; 3];
    let mut weight = 0;
    for y in top..top + h {
        for x in left..left + w {
            let px = image.get_pixel(x, y);
            let a = u64::from(px[3]);
            weight += a;
            for (value, color) in sum.iter_mut().zip(px.0) {
                *value += u64::from(color) * a;
            }
        }
    }
    if weight == 0 {
        return None;
    }
    let [r, g, b] = sum.map(|v| (v / weight) as u8);
    Some(Color32::from_rgb(r, g, b))
}

impl Art {
    fn poll(&mut self, ctx: &egui::Context) {
        let mut i = 0;
        while i < self.pending.len() {
            let decoded = match self.pending[i].result.try_recv() {
                Ok(Ok(raw)) => Some(raw),
                Err(TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                _ => None,
            };
            let Loading { id, side, .. } = self.pending.swap_remove(i);
            let loaded = decoded.and_then(|raw| {
                let tint = raw
                    .frames
                    .first()
                    .and_then(|image| center_color(image, raw.width * 28 / 80));
                let frame = crate::ui::media_content(ctx, raw, id, 0)?;
                Some(Entry {
                    id,
                    side,
                    frame,
                    tint,
                    compacted: false,
                    hot: false,
                })
            });
            if let Some(entry) = loaded {
                self.ready.retain(|e| e.id != id);
                self.ready.push_back(entry);
                self.trim();
            } else {
                self.failed.insert(id, Instant::now());
            }
        }
    }

    fn trim(&mut self) {
        while self.ready.len() > MAX_ITEMS {
            self.ready.pop_front();
        }
        let mut bytes = self
            .ready
            .iter()
            .map(|e| e.frame.byte_size())
            .sum::<usize>();
        // Keep a still instead of repeatedly evicting and decoding a
        // visible tile. Hovering it can request the full animation again.
        for entry in &mut self.ready {
            if bytes <= MAX_BYTES {
                return;
            }
            if entry.frame.frames.len() > 1 {
                while entry.frame.frames.len() > 1 {
                    bytes = bytes.saturating_sub(entry.frame.reduce_preview_frames());
                }
                entry.compacted = true;
            }
        }
        while bytes > MAX_BYTES {
            let Some(old) = self.ready.pop_front() else {
                break;
            };
            bytes = bytes.saturating_sub(old.frame.byte_size());
        }
    }

    pub(super) fn paint(
        &mut self,
        ui: &egui::Ui,
        app: &RAyugramApp,
        item: &Item,
        rect: Rect,
        hover: bool,
    ) -> Option<Color32> {
        if !ui.is_rect_visible(rect) || app.ayu.streamer_mode {
            return None;
        }
        self.poll(ui.ctx());
        let id = item.doc.id();
        let side = (rect.width() * ui.ctx().pixels_per_point())
            .ceil()
            .clamp(80., 240.) as u32;
        let animate = crate::ui::power::effective(ui.ctx()).chat_stickers;
        let hover = hover && animate;
        let mut needs = true;
        let mut tint = None;
        if let Some(i) = self.ready.iter().position(|e| e.id == id) {
            let mut entry = self.ready.remove(i).unwrap();
            needs = entry.side < side || (entry.compacted && hover);
            tint = entry.tint;
            let media = &mut entry.frame;
            if hover && !entry.hot {
                media.started = Instant::now();
            }
            entry.hot = hover;
            let (frame, delay) = if animate && !hover && media.started.elapsed() >= media.duration {
                (media.frames.last().unwrap(), None)
            } else {
                media.frame_with_loop(animate, hover)
            };
            let size = frame.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let dst = Rect::from_center_size(rect.center(), size * scale);
            ui.painter().image(
                frame.id(),
                dst,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            if let Some(delay) = delay {
                ui.ctx().request_repaint_after(delay);
            }
            self.ready.push_back(entry);
        } else {
            app.emoji_panel.media.paint_loaded_preview(
                ui,
                item,
                rect,
                false,
                false,
                Color32::WHITE,
            );
        }
        self.failed
            .retain(|_, when| when.elapsed() < Duration::from_secs(30));
        if needs
            && self.pending.len() < MAX_PENDING
            && !self.failed.contains_key(&id)
            && !self.pending.iter().any(|load| load.id == id)
        {
            let (reply, result) = oneshot::channel();
            self.pending.push(Loading { id, side, result });
            app.send(Command::GiftArtwork {
                item: item.clone(),
                side,
                reply,
            });
        }
        tint
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::{TelegramHandle, stickers::test_item};
    #[test]
    fn visible_models_are_bounded_deduplicated_and_upgrade_for_the_details_box() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let (tx, mut rx) = TelegramHandle::capture();
        app.worker = Some(tx);
        app.ayu.streamer_mode = false;
        let mut cache = Art::default();
        let paint = |cache: &mut Art, ids: &[i64], side: f32| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for &id in ids {
                    cache.paint(
                        ui,
                        &app,
                        &test_item(id),
                        Rect::from_min_size(pos2(20., 20.), Vec2::splat(side)),
                        false,
                    );
                }
            });
            output.textures_delta.clear();
        };
        paint(&mut cache, &[1, 1, 2, 3, 4], 80.);
        assert_eq!(cache.pending.len(), MAX_PENDING);
        for n in [1, 2] {
            let Command::GiftArtwork { item, side, reply } = rx.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!((item.doc.id(), side), (n, 80));
            let raw = DecodedMedia {
                width: side,
                height: side,
                frames: vec![image::RgbaImage::from_pixel(
                    side,
                    side,
                    image::Rgba([150, 70, 32, 200]),
                )],
                deadlines: vec![Duration::from_millis(10)],
                duration: Duration::from_millis(10),
            };
            assert!(reply.send(Ok(raw)).is_ok());
        }
        paint(&mut cache, &[1, 2, 2, 1], 80.);
        assert_eq!(cache.ready.len(), 2);
        assert_eq!(cache.ready[0].tint, Some(Color32::from_rgb(150, 70, 32)));
        assert!(rx.try_recv().is_err());
        paint(&mut cache, &[1], 120.);
        let Command::GiftArtwork { item, side, reply } = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((item.doc.id(), side), (1, 120));
        drop(cache);
        assert!(reply.is_closed());
    }

    #[test]
    fn mark_uses_only_visible_center_pixels() {
        let mut img = image::RgbaImage::from_pixel(80, 80, image::Rgba([255, 0, 0, 255]));
        for x in 26..54 {
            for y in 26..54 {
                img.put_pixel(x, y, image::Rgba([0, 255, 255, 0]));
            }
        }
        assert_eq!(center_color(&img, 28), None);
        img.put_pixel(40, 40, image::Rgba([10, 60, 215, 128]));
        assert_eq!(center_color(&img, 28), Some(Color32::from_rgb(10, 60, 215)));
    }
}
