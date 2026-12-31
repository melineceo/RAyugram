//! editor/editor_layer_widget.cpp renders the parent before showing the layer.
//! Only the current egui viewport is sampled. No disk, desktop or upload path.
use crate::ui::theme::color;
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, Ui};
use std::sync::{Arc, OnceLock};

pub(in crate::ui) struct Backdrop(Arc<OnceLock<TextureHandle>>);

impl Backdrop {
    pub fn request(ctx: &egui::Context) -> Self {
        let slot = Arc::new(OnceLock::new());
        let weak = Arc::downgrade(&slot);
        let client = ctx.clone();
        let c = color("windowBg");
        let night =
            u16::from(c.r().max(c.g()).max(c.b())) + u16::from(c.r().min(c.g()).min(c.b())) < 255;
        let scale = ctx.pixels_per_point();
        ctx.request_screenshot(move |image| {
            if weak.strong_count() == 0 {
                return;
            }
            std::thread::spawn(move || {
                let image = prepare(&image, scale, night);
                if let Some(slot) = weak.upgrade() {
                    let _ = slot.set(client.load_texture(
                        "profile-editor-background",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                    client.request_repaint();
                }
            });
        });
        Self(slot)
    }
    pub fn paint(&self, ui: &Ui, rect: Rect) {
        if let Some(texture) = self.0.get() {
            let screen = ui.ctx().viewport_rect();
            let uv = Rect::from_min_max(
                ((rect.min - screen.min) / screen.size()).to_pos2(),
                ((rect.max - screen.min) / screen.size()).to_pos2(),
            );
            ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
        } else {
            ui.painter().rect_filled(rect, 0., color("windowBg"));
            ui.painter()
                .rect_filled(rect, 0., Color32::from_rgba_unmultiplied(16, 16, 16, 128));
        }
    }
}

fn prepare(input: &ColorImage, scale: f32, night: bool) -> ColorImage {
    let [w, h] = input.size;
    if w == 0 || h == 0 {
        return ColorImage::filled([1, 1], Color32::from_gray(16));
    }
    let cell = ((4. * scale).round() as usize)
        .max(1)
        .max(w.max(h).div_ceil(1536));
    let (width, height) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut down = ColorImage::filled([width, height], Color32::BLACK);
    // The original uses an overlay of rgb(16,16,16) at alpha 128/192.
    let alpha = if night { 128 } else { 192 };
    for (index, target) in down.pixels.iter_mut().enumerate() {
        let x = (index % width) * cell;
        let y = (index / width) * cell;
        let mut channels = [0u64; 3];
        let end = (x + cell).min(w);
        let bottom = (y + cell).min(h);
        for j in y..bottom {
            for pixel in &input.pixels[j * w + x..j * w + end] {
                channels[0] += u64::from(pixel.r());
                channels[1] += u64::from(pixel.g());
                channels[2] += u64::from(pixel.b());
            }
        }
        let count = ((end - x) * (bottom - y)) as u64;
        let [r, g, b] =
            channels.map(|v| ((v * (255 - alpha) / count + 16 * alpha + 127) / 255) as u8);
        *target = Color32::from_rgb(r, g, b);
    }
    if width > 24 && height > 24 {
        // Two 25-wide box filters yield the radius-24 triangular kernel.
        convolve(&mut down, width, height, 1, width);
        convolve(&mut down, height, width, width, 1);
    }
    down
}

fn convolve(img: &mut ColorImage, len: usize, rows: usize, step: usize, stride: usize) {
    let mut prefix = vec![[0u32; 3]; len + 49];
    let mut sums = vec![[0u32; 3]; len + 25];
    for row in 0..rows {
        for j in 0..len + 48 {
            let c = img.pixels[row * stride + j.saturating_sub(24).min(len - 1) * step];
            let rgb = [c.r(), c.g(), c.b()];
            prefix[j + 1] = std::array::from_fn(|k| prefix[j][k] + u32::from(rgb[k]));
        }
        for j in 0..len + 24 {
            sums[j + 1] = std::array::from_fn(|k| sums[j][k] + prefix[j + 25][k] - prefix[j][k]);
        }
        for j in 0..len {
            let [r, g, b]: [u8; 3] =
                std::array::from_fn(|k| ((sums[j + 25][k] - sums[j][k]) / 625) as u8);
            img.pixels[row * stride + j * step] = Color32::from_rgb(r, g, b);
        }
    }
}

#[test]
fn parent_is_downsampled_and_blurred_without_dark_edges() {
    let mut image = ColorImage::filled([401, 251], Color32::WHITE);
    for y in 0..251 {
        image.pixels[y * 401..y * 401 + 200].fill(Color32::BLACK);
    }
    let result = prepare(&image, 1., true);
    assert_eq!(result.size, [101, 63]);
    let at = |x: usize| result.pixels[31 * 101usize + x].r();
    assert_eq!((at(0), at(100)), (8, 135));
    assert!(at(26) < at(48) && at(48) < at(50) && at(50) < at(74));
    let day = prepare(&image, 1., false);
    assert!(day.pixels.last().unwrap().r() < at(100));
}
