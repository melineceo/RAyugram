//! Render only the selected bubbles. Each callback crops the app framebuffer
//! before returning it, so long selections don't need a taller native window.
use super::{App, Chat, Rect, Vec2, color, egui, history_menu};
use crate::ui::{appearance, chats};
use egui::{ColorImage, Context};
use std::sync::mpsc;

pub(super) struct Capture {
    save: bool,
    scale: f32,
    size: [usize; 2],
    pixels: Vec<egui::Color32>,
    pending: Option<mpsc::Receiver<ColorImage>>,
}

impl Capture {
    fn new(save: bool, size: Vec2, scale: f32) -> Option<Self> {
        let [w, h] = [size.x, size.y].map(|v| (v * scale).round() as usize);
        if w == 0 || h == 0 || w.checked_mul(h)? > 32 * 1024 * 1024 {
            return None;
        }
        Some(Self {
            save,
            scale,
            size: [w, h],
            pixels: Vec::new(),
            pending: None,
        })
    }

    fn rows(&self) -> usize {
        self.pixels.len() / self.size[0]
    }

    // At the end ScrollArea clamps the offset. Skip rows already captured
    // instead of duplicating the overlap in the final PNG.
    fn crop(&self, full: Rect, clip: Rect) -> Option<([usize; 2], [usize; 2])> {
        let [w, h] = self.size;
        let [x, y] = [full.min.x, full.min.y].map(|v| (v * self.scale).round() as i64);
        let y = y + self.rows() as i64;
        let last = (clip.bottom() * self.scale).round() as i64;
        if x < 0
            || y < 0
            || y >= last
            || x < (clip.left() * self.scale).round() as i64
            || y < (clip.top() * self.scale).round() as i64
            || x + w as i64 > (clip.right() * self.scale).round() as i64
        {
            return None;
        }
        Some((
            [x as usize, y as usize],
            [w, (h - self.rows()).min((last - y) as usize)],
        ))
    }

    fn step(&mut self, ctx: &Context, full: Rect, clip: Rect) -> Result<bool, String> {
        let fail = || "Не удалось получить снимок. Повторите попытку.".to_owned();
        if self.scale != ctx.pixels_per_point()
            || self.size != [full.width(), full.height()].map(|v| (v * self.scale).round() as usize)
        {
            return Err(fail());
        }
        if let Some(rx) = self.pending.take() {
            match rx.try_recv() {
                Ok(part) => {
                    self.pixels.extend(part.pixels);
                    if self.rows() == self.size[1] {
                        let image = ColorImage::new(self.size, std::mem::take(&mut self.pixels));
                        if self.save {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("PNG", &["png"])
                                .set_file_name("Telegram.png")
                                .save_file()
                            {
                                let bytes: Vec<u8> =
                                    image.pixels.iter().flat_map(|p| p.to_array()).collect();
                                image::save_buffer_with_format(
                                    path,
                                    &bytes,
                                    image.width() as u32,
                                    image.height() as u32,
                                    image::ColorType::Rgba8,
                                    image::ImageFormat::Png,
                                )
                                .map_err(|e| e.to_string())?;
                            }
                        } else {
                            ctx.copy_image(image);
                        }
                        return Ok(true);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => self.pending = Some(rx),
                Err(_) => return Err(fail()),
            }
            ctx.request_repaint();
        } else {
            let ([x, y], [w, h]) = self.crop(full, clip).ok_or_else(fail)?;
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let repaint = ctx.clone();
            ctx.request_screenshot(move |image| {
                if x + w <= image.width() && y + h <= image.height() {
                    let _ = tx.send(image.region_by_pixels([x, y], [w, h]));
                }
                repaint.request_repaint();
            });
        }
        Ok(false)
    }
}

fn preview(ui: &mut egui::Ui, app: &mut App, chat: &Chat, ids: &[i32]) -> Rect {
    let simple = app.ayu.simple_quotes_and_replies;
    app.ayu.simple_quotes_and_replies = !app.ayu.message_shot_settings.show_colorful_replies;
    app.extras.rendering_shot = true;
    let body = egui::Frame::new().inner_margin(8.).show(ui, |ui| {
        ui.visuals_mut().disabled_alpha = 1.;
        ui.disable();
        ui.set_min_width(ui.available_width());
        let area = ui.clip_rect();
        ui.painter().rect_filled(area, 0., color("windowBg"));
        if app.ayu.message_shot_settings.show_background {
            appearance::paint_wallpaper(ui, &app.appearance, &app.assets.background, area, 0.);
        }
        for id in ids {
            if let Some(m) = app.message(chat.id, *id) {
                chats::shot_bubble(ui, app, chat, m);
            }
        }
    });
    app.extras.rendering_shot = false;
    app.ayu.simple_quotes_and_replies = simple;
    body.response.rect
}

pub(super) fn show(root: &egui::Ui, app: &mut App) {
    let Some((chat, ids)) = app.extras.shot.take() else {
        return;
    };
    let mut capture = app.extras.capture.take();
    if app.ayu.streamer_mode
        || !app.ayu.show_message_shot
        || ids.is_empty()
        || app.selected_chat != Some(chat.id)
        || ids.iter().any(|id| {
            app.message(chat.id, *id)
                .is_none_or(|m| !app.allows_copy(chat.id, m))
        })
    {
        return;
    }
    let modal = egui::Modal::new(egui::Id::unique("message-shot")).show(root.ctx(), |ui| {
        let size = ui.ctx().content_rect().size();
        ui.set_width((size.x.min(590.) - 60.).max(80.));
        ui.heading("Превью");
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("shot", chat.id, ids[0]))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height((size.y - 190.).max(56.).min(size.y * 0.55));
        if let Some(c) = &capture {
            scroll = scroll
                .vertical_scroll_offset(c.rows() as f32 / c.scale)
                .scroll_source(egui::scroll_area::ScrollSource::NONE);
        }
        let panel = scroll.show(ui, |ui| preview(ui, app, &chat, &ids));
        let full = panel.inner;
        if let Some(c) = &mut capture {
            match c.step(
                ui.ctx(),
                full,
                panel.inner_rect.intersect(ui.ctx().content_rect()),
            ) {
                Ok(true) => return true,
                Err(err) => {
                    app.global_error = Some(err);
                    return true;
                }
                _ => (),
            }
        }
        let mut options = app.ayu.message_shot_settings.clone();
        ui.add_enabled_ui(capture.is_none(), |ui| {
            egui::CollapsingHeader::new("Настройки").show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("shot-settings")
                    .max_height((size.y - panel.inner_rect.height() - 184.).max(46.))
                    .show(ui, |ui| {
                        for (name, value) in [
                            ("Показывать фон", &mut options.show_background),
                            ("Показывать дату", &mut options.show_date),
                            ("Показывать реакции", &mut options.show_reactions),
                            ("Показывать теги", &mut options.show_header_decorations),
                            (
                                "Показывать цветные ответы",
                                &mut options.show_colorful_replies,
                            ),
                            ("Раскрыть спойлеры", &mut options.reveal_spoilers),
                        ] {
                            appearance::toggle_row(ui, name, value, true);
                        }
                    });
            });
        });
        if options != app.ayu.message_shot_settings {
            app.update_ayu_settings(|s| s.message_shot_settings = options);
        }
        let (bar, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), egui::Sense::hover());
        let (save, left) = history_menu::footer_button(
            ui,
            bar,
            bar.right(),
            "Сохранить",
            false,
            capture.is_none(),
            true,
        );
        let (copy, _) = history_menu::footer_button(
            ui,
            bar,
            left - 6.,
            "В буфер",
            false,
            capture.is_none(),
            true,
        );
        if save || copy {
            capture = Capture::new(save, full.size(), ui.ctx().pixels_per_point());
            if capture.is_none() {
                app.global_error = Some("Слишком большой снимок".to_owned());
                return true;
            }
            ui.ctx().request_repaint();
        }
        false
    });
    if !modal.should_close() && !modal.inner {
        app.extras.shot = Some((chat, ids));
        app.extras.capture = capture;
    }
}

#[test]
fn stitches_overlapping_last_screenshot_at_fractional_dpi() {
    let mut c = Capture::new(false, Vec2::new(320., 360.), 1.25).unwrap();
    let clip = Rect::from_min_size(egui::pos2(40., 20.), Vec2::new(320., 200.));
    let rect = Rect::from_min_size(clip.min, Vec2::new(320., 360.));
    assert_eq!(c.crop(rect, clip), Some(([50, 25], [400, 250])));
    c.pixels.resize(400 * 250, egui::Color32::WHITE);
    assert_eq!(
        c.crop(rect.translate(Vec2::new(0., -160.)), clip),
        Some(([50, 75], [400, 200]))
    );
    assert!(
        c.crop(rect.translate(Vec2::new(-21., -160.)), clip)
            .is_none()
    );
    assert!(Capture::new(true, Vec2::splat(1e6), 1.0).is_none());
}

#[test]
fn preview_preserves_preferences_and_rechecks_content_protection() {
    use crate::ui::chats::tests::{private_chat, text_message};
    let ctx = Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 42;
    app.selected_chat = Some(17);
    app.ayu.show_message_shot = true;
    app.ayu.streamer_mode = false;
    app.ayu.simple_quotes_and_replies = true;
    app.ayu.message_shot_settings.show_colorful_replies = true;
    let chat = private_chat(17);
    app.chats.push(chat.clone());
    app.histories
        .entry(17)
        .or_default()
        .messages
        .push_back(text_message(12));
    app.extras.shot = Some((chat, vec![12]));
    let frame = |app: &mut App| {
        let mut out = ctx.run_ui(Default::default(), |root| show(root, app));
        out.textures_delta.clear();
    };
    frame(&mut app);
    frame(&mut app);
    assert!(app.extras.shot.is_some());
    assert!(app.ayu.simple_quotes_and_replies && !app.extras.rendering_shot);
    app.histories.get_mut(&17).unwrap().messages[0].no_forwards = true;
    frame(&mut app);
    assert!(app.extras.shot.is_none());
}

#[test]
fn copy_long_selection_uses_only_preview_and_stitches_all_rows() {
    use crate::ui::chats::tests::{private_chat, text_message};
    let ctx = Context::default();
    let mut app = App::isolated(&ctx);
    app.account.id = 42;
    app.selected_chat = Some(17);
    app.ayu.show_message_shot = true;
    app.ayu.streamer_mode = false;
    let chat = private_chat(17);
    app.chats.push(chat.clone());
    let ids: Vec<_> = (1..=32).collect();
    app.histories
        .entry(17)
        .or_default()
        .messages
        .extend(ids.iter().copied().map(text_message));
    app.extras.shot = Some((chat, ids));
    let mut button = None;
    let mut shots = 0;
    let mut received = false;
    for step in 0..35 {
        let events = if step == 3 || step == 4 {
            let pos = button.expect("copy button");
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: step == 3,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        } else {
            vec![]
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(802., 656.))),
                events,
                ..Default::default()
            },
            |root| show(root, &mut app),
        );
        out.textures_delta.clear();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.job.text == "В буфер"
            {
                button = Some(t.pos + Vec2::new(4., 8.));
            }
        }
        for view in out.viewport_output.into_values() {
            for cmd in view.commands {
                if let egui::ViewportCommand::Screenshot(cb) = cmd {
                    shots += 1;
                    cb.complete(std::sync::Arc::new(ColorImage::filled(
                        [802, 656],
                        egui::Color32::WHITE,
                    )));
                }
            }
        }
        for cmd in out.platform_output.commands {
            if let egui::OutputCommand::CopyImage(image) = cmd {
                assert!(image.height() > 656 && image.width() < 590);
                received = true;
            }
        }
        if app.extras.shot.is_none() {
            break;
        }
    }
    assert!(
        shots > 1 && received,
        "frames={shots}, error={:?}",
        app.global_error
    );
}
