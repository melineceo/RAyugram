use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, ColorImage, Pos2, Rect, Vec2, pos2};

use super::color;

struct Word {
    text: String,
    line: u32,
    rect: Rect,
}

#[derive(Default)]
pub(super) struct State {
    pending: Option<Receiver<Vec<Word>>>,
    words: Vec<Word>,
    selection: Option<(usize, usize)>,
    visible: bool,
}

impl State {
    pub(super) fn read(&mut self, ctx: &egui::Context, image: ColorImage) {
        *self = Self::default();
        #[cfg(windows)]
        {
            let (send, receive) = mpsc::sync_channel(1);
            self.pending = Some(receive);
            queue(image, ctx.clone(), send);
        }
        #[cfg(not(windows))]
        let _ = (ctx, image, mpsc::sync_channel::<Vec<Word>>);
    }

    pub(super) fn toggle(&mut self) {
        self.visible = !self.visible;
        self.selection = None;
    }

    pub(super) fn ready(&mut self) -> bool {
        if let Some(receive) = &self.pending {
            match receive.try_recv() {
                Ok(words) => {
                    self.words = words;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        !self.words.is_empty()
    }

    pub(super) fn copy_selection(&self, ctx: &egui::Context) -> bool {
        let Some((a, b)) = self.selection else {
            return false;
        };
        let mut text = String::new();
        let mut previous_line = None;
        for word in &self.words[a.min(b)..=a.max(b)] {
            if let Some(line) = previous_line {
                text.push(if line == word.line { ' ' } else { '\n' });
            }
            text.push_str(&word.text);
            previous_line = Some(word.line);
        }
        ctx.copy_text(text);
        true
    }

    pub(super) fn selected(&self) -> bool {
        self.selection.is_some()
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        surface: &egui::Response,
        display: Rect,
        source_size: Vec2,
        rotation: u8,
    ) {
        if !self.visible || self.words.is_empty() {
            return;
        }
        let angle =
            egui::emath::Rot2::from_angle(f32::from(rotation) * std::f32::consts::FRAC_PI_2);
        let at = |word: &Word| {
            let transform = |p: Pos2| {
                let point = (p.to_vec2() - Vec2::splat(0.5)) * source_size;
                display.center() + angle * point
            };
            Rect::from_two_pos(transform(word.rect.min), transform(word.rect.max)).expand(1.)
        };
        let pointer = surface.interact_pointer_pos();
        let exact_word = |p: Pos2| self.words.iter().position(|word| at(word).contains(p));
        if surface.clicked() || surface.drag_started() {
            self.selection = pointer.and_then(exact_word).map(|index| (index, index));
        }
        if surface.dragged()
            && let Some(point) = pointer
            && let Some((first, _)) = self.selection
        {
            let nearest = self
                .words
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    at(a)
                        .distance_sq_to_pos(point)
                        .total_cmp(&at(b).distance_sq_to_pos(point))
                })
                .map(|(index, _)| index)
                .unwrap_or(first);
            self.selection = Some((first, nearest));
        }
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
            self.selection = Some((0, self.words.len() - 1));
        }
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::C)) {
            self.copy_selection(ui.ctx());
        }
        for (index, word) in self.words.iter().enumerate() {
            let selected = self
                .selection
                .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&index));
            let bounds = at(word).intersect(surface.rect);
            ui.painter().rect_filled(
                bounds,
                2.,
                color(if selected {
                    "activeButtonBg"
                } else {
                    "mediaviewCaptionBg"
                })
                .gamma_multiply(if selected { 0.45 } else { 0.3 }),
            );
        }
        if surface.hovered()
            && ui
                .input(|input| input.pointer.hover_pos())
                .and_then(exact_word)
                .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
    }

    pub(super) fn active(&self) -> bool {
        self.visible
    }
}

#[cfg(windows)]
fn queue(image: ColorImage, ctx: egui::Context, send: mpsc::SyncSender<Vec<Word>>) {
    use std::sync::{Condvar, Mutex, OnceLock};
    type Request = (ColorImage, egui::Context, mpsc::SyncSender<Vec<Word>>);
    static WORKER: OnceLock<(Mutex<Option<Request>>, Condvar)> = OnceLock::new();
    let (lock, signal) = WORKER.get_or_init(|| (Mutex::new(None), Condvar::new()));
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            loop {
                let mut pending = signal
                    .wait_while(lock.lock().unwrap(), |value| value.is_none())
                    .unwrap();
                let (image, ctx, result) = pending.take().unwrap();
                drop(pending);
                if result.send(recognize(image).unwrap_or_default()).is_ok() {
                    ctx.request_repaint();
                }
            }
        });
    });
    *lock.lock().unwrap() = Some((image, ctx, send));
    signal.notify_one();
}

#[cfg(windows)]
fn recognize(image: ColorImage) -> windows::core::Result<Vec<Word>> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Security::Cryptography::CryptographicBuffer,
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    };
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let _apartment = Apartment;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let max = OcrEngine::MaxImageDimension()? as usize;
    let [width, height] = image.size;
    let scale = (max as f32 / width.max(height) as f32).min(1.);
    let (small_width, small_height) = (
        (width as f32 * scale).round() as usize,
        (height as f32 * scale).round() as usize,
    );
    let mut pixels = Vec::with_capacity(small_width * small_height);
    for y in 0..small_height {
        for x in 0..small_width {
            let pixel = image.pixels[(y * height / small_height) * width + x * width / small_width];
            let gray = ((u32::from(pixel.r()) * 77
                + u32::from(pixel.g()) * 150
                + u32::from(pixel.b()) * 29)
                / 256) as u8;
            pixels.push(gray.saturating_add(255 - pixel.a()));
        }
    }
    let buffer = CryptographicBuffer::CreateFromByteArray(&pixels)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        small_width as i32,
        small_height as i32,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut output = Vec::new();
    for (line, row) in result.Lines()?.into_iter().enumerate() {
        for word in row.Words()? {
            let bounds = word.BoundingRect()?;
            let rect = Rect::from_min_size(
                pos2(
                    bounds.X / small_width as f32,
                    bounds.Y / small_height as f32,
                ),
                Vec2::new(
                    bounds.Width / small_width as f32,
                    bounds.Height / small_height as f32,
                ),
            );
            output.push(Word {
                text: word.Text()?.to_string(),
                line: line as u32,
                rect,
            });
        }
    }
    Ok(output)
}
