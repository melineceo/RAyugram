#[cfg(windows)]
use std::time::{Duration, Instant};
use std::{collections::VecDeque, sync::Arc};

use eframe::egui::{self, Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Vec2, pos2, vec2};

use super::{
    Query, RAyugramApp, Request,
    artwork::{masks, pill, premium_gradient},
    request,
};
#[cfg(windows)]
use crate::ui::stories::video::Player;
use crate::{
    telegram::{store_settings::PromoVideo, stories::VideoFile},
    ui::{
        assets::load_adaptive_mask,
        paint_icon,
        theme::{color, semibold},
    },
};

#[cfg(windows)]
mod particles;

pub(super) struct Slide<'a> {
    pub key: String,
    pub title: &'a str,
    pub about: &'a str,
}

#[derive(Default)]
pub(super) struct State {
    entry: String,
    index: usize,
    files: VecDeque<(i64, Arc<VideoFile>)>,
    #[cfg(windows)]
    playback: Option<Playback>,
    #[cfg(windows)]
    failed: Option<i64>,
    #[cfg(windows)]
    preview: Option<(i64, Option<egui::TextureHandle>)>,
    #[cfg(windows)]
    field: Option<particles::Field>,
}

#[cfg(windows)]
struct Playback {
    id: i64,
    player: Player,
    launched: Instant,
    last_check: Instant,
    ready: bool,
    aspect: Option<f32>,
    progress: f32,
}

impl State {
    pub(super) fn store_video(&mut self, id: i64, file: Arc<VideoFile>) {
        if self.files.len() == 2 {
            self.files.pop_front();
        }
        self.files.push_back((id, file));
    }
}

pub(super) fn show(
    ui: &egui::Ui,
    app: &mut RAyugramApp,
    entry: &str,
    slides: &[Slide<'_>],
    subscribe: bool,
) -> bool {
    if app.store_settings.carousel.entry != entry {
        app.store_settings.carousel.entry = entry.to_owned();
        app.store_settings.carousel.index = slides
            .iter()
            .position(|slide| slide.key == entry)
            .unwrap_or(0);
    }
    let index = app.store_settings.carousel.index.min(slides.len() - 1);
    let slide = &slides[index];
    let promo = app.store_settings.premium.as_ref();
    let video_key = if slide.key == "unique_reactions" {
        "infinite_reactions"
    } else {
        slide.key.as_str()
    };
    let video = promo.and_then(|promo| promo.videos.get(video_key)).cloned();
    let url = promo
        .filter(|promo| subscribe && !promo.purchase_blocked)
        .and_then(|promo| promo.subscribe_url(None, video_key));
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 16.).clamp(1., 364.);
    let height = (screen.height() - 175.).clamp(60., 312.);
    let mut next = index;
    let id = egui::Id::unique("premium-video-preview");
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(
            Align2::CENTER_CENTER,
            crate::ui::window::dialog_offset(ui.ctx()),
        ))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().item_spacing.x = 0.;
            let (stage, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            gradient(ui, stage);
            media(ui, app, stage, video_key, video);
            let close = Rect::from_min_size(stage.right_top() - vec2(54., 0.), Vec2::splat(54.));
            if icon_button(ui, close, "close", masks!("info/info_close"), false) {
                ui.close();
            }
            if slides.len() > 1 {
                let left =
                    Rect::from_center_size(stage.left_center() + vec2(26., 0.), vec2(52., 56.));
                let right = left.translate(vec2(width - 52., 0.));
                let arrow = masks!("info/info_back");
                let previous = icon_button(ui, left, "previous", arrow, false)
                    || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft));
                let following = icon_button(ui, right, "next", arrow, true)
                    || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight));
                if previous {
                    next = (index + slides.len() - 1) % slides.len();
                } else if following {
                    next = (index + 1) % slides.len();
                }
            }
            ui.add_space(19.);
            label(
                ui,
                width,
                slide.title,
                semibold(17.),
                color("windowBoldFg"),
                false,
            );
            ui.add_space(8.);
            label(
                ui,
                width,
                slide.about,
                FontId::proportional(12.),
                color("membersAboutLimitFg"),
                true,
            );
            ui.add_space(8.);
            if slides.len() > 1 {
                ui.add_space(5.);
                let (row, _) = ui.allocate_exact_size(vec2(width, 14.), Sense::hover());
                let slot = (width / slides.len() as f32).min(14.);
                let left = row.center().x - slot * slides.len() as f32 * 0.5;
                for position in 0..slides.len() {
                    let center = pos2(left + (position as f32 + 0.5) * slot, row.center().y);
                    let hit = Rect::from_center_size(center, vec2(slot, 14.));
                    let response = ui
                        .interact(hit, ui.scope_id().with(("slide", position)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let ink = if index == position {
                        premium_gradient(position as f32 / (slides.len() - 1) as f32)
                    } else {
                        color("windowBgRipple")
                    };
                    ui.painter().circle_filled(center, 3., ink);
                    if response.clicked() {
                        next = position;
                    }
                }
                ui.add_space(6.);
            }
            if let Some(url) = &url {
                ui.add_space(8.);
                ui.vertical_centered(|ui| {
                    if pill(
                        ui,
                        "Подключить Telegram Premium",
                        width - 32.,
                        44.,
                        true,
                        true,
                    )
                    .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
                ui.add_space(12.);
            } else {
                if crate::ui::history_menu::footer(ui, "Закрыть", false, false, false, true).0
                {
                    ui.close();
                }
            }
        });
    let close = modal.should_close();
    if next != index || close {
        #[cfg(windows)]
        {
            app.store_settings.carousel.playback = None;
            app.store_settings.carousel.failed = None;
            app.store_settings.carousel.preview = None;
            app.store_settings.carousel.field = None;
        }
        app.store_settings.carousel.index = next;
        ui.ctx().request_repaint();
    }
    close
}

fn label(ui: &mut egui::Ui, width: f32, text: &str, font: FontId, ink: Color32, balance: bool) {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, (width - 36.).max(1.));
    job.halign = egui::Align::Center;
    // PremiumPreviewAbout uses 12 px Open Sans with a 17 px line box.
    for run in &mut job.sections {
        run.format.line_height = Some(if balance { 17. } else { 23. });
    }
    let text = ui.fonts_mut(|fonts| {
        let mut galley = fonts.layout_job(job.clone());
        let lines = galley.rows.len();
        // Keep the original line count while narrowing the description, as FlatLabel does.
        if balance && lines > 1 {
            let mut low = (job.wrap.max_width / 2.).max(240.);
            let mut high = job.wrap.max_width;
            while high - low > 1. {
                job.wrap.max_width = (low + high) / 2.;
                let candidate = fonts.layout_job(job.clone());
                if candidate.rows.len() == lines {
                    high = job.wrap.max_width;
                    galley = candidate;
                } else {
                    low = job.wrap.max_width;
                }
            }
        }
        galley
    });
    let (line, _) = ui.allocate_exact_size(vec2(width, text.size().y), Sense::hover());
    ui.painter().galley(line.center_top(), text, ink);
}

fn icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    key: &'static str,
    mask: [&'static [u8]; 3],
    flip: bool,
) -> bool {
    let response = ui
        .interact(rect, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let image = load_adaptive_mask(ui.ctx(), key, mask);
    let target = Rect::from_center_size(rect.center(), Vec2::splat(30.));
    let ink = color("premiumButtonFg");
    if flip {
        ui.painter().image(
            image.id(),
            target,
            Rect {
                min: pos2(1., 0.),
                max: pos2(0., 1.),
            },
            ink,
        );
    } else {
        paint_icon(ui.painter(), &image, target, ink);
    }
    response.clicked()
}

fn gradient(ui: &egui::Ui, rect: Rect) {
    const ROWS: u32 = 18;
    const COLUMNS: u32 = 9;
    let radius = 6.0_f32.min(rect.width() * 0.5);
    let blue = color("premiumButtonBg1");
    let purple = color("premiumButtonBg2");
    let pink = color("premiumButtonBg3");
    let mut mesh = egui::Mesh::default();
    for row in 0..=ROWS {
        let y = if row <= 3 {
            radius * row as f32 / 3.
        } else {
            radius + (rect.height() - radius) * (row - 3) as f32 / (ROWS - 3) as f32
        };
        let inset = radius
            - (radius * radius - (radius - y).max(0.).powi(2))
                .max(0.)
                .sqrt();
        for column in 0..=COLUMNS {
            let x = inset + (rect.width() - 2. * inset) * column as f32 / COLUMNS as f32;
            let t = (rect.width() + x - y) / (2. * rect.width());
            let ink = if t < 0.85 {
                blue.lerp_to_gamma(purple, ((t - 0.25) / 0.60).clamp(0., 1.))
            } else {
                purple.lerp_to_gamma(pink, ((t - 0.85) / 0.15).clamp(0., 1.))
            };
            mesh.colored_vertex(rect.left_top() + vec2(x, y), ink);
            if row != 0 && column != 0 {
                let d = row * (COLUMNS + 1) + column;
                let b = d - COLUMNS - 1;
                mesh.add_triangle(b - 1, b, d);
                mesh.add_triangle(b - 1, d, d - 1);
            }
        }
    }
    ui.painter().add(mesh);
}

#[cfg(windows)]
fn loading_star(ui: &egui::Ui, bounds: Rect, animate: bool) {
    let star = crate::ui::assets::load_svg_mask(
        ui.ctx(),
        "premium-preview-star",
        super::artwork::STAR_SVG.as_bytes(),
        156,
    );
    let opacity = if animate && crate::ui::power::effective(ui.ctx()).interface {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        let phase = ui.input(|i| i.time).rem_euclid(3.) / 3.;
        0.55 + 0.45 * (phase * std::f64::consts::TAU).cos()
    } else {
        1.
    };
    paint_icon(
        &ui.painter().with_clip_rect(bounds),
        &star,
        Rect::from_center_size(bounds.center(), vec2(77., 73.)),
        Color32::from_white_alpha((255. * opacity).round() as u8),
    );
}

#[cfg(windows)]
fn media(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    stage: Rect,
    key: &str,
    video: Option<PromoVideo>,
) {
    let to_top = matches!(key, "more_upload" | "no_ads" | "animated_emoji");
    let Some(video) = video else {
        // AyuGram still paints the themed background until videosUpdated.
        let side = stage.width().min(stage.height()).min(182.);
        let center = pos2(
            stage.center().x,
            if to_top {
                stage.top() + side / 2.
            } else {
                stage.bottom() - side / 2.
            },
        );
        particles::paint(
            &mut app.store_settings.carousel.field,
            ui,
            stage,
            Rect::from_center_size(center, Vec2::splat(side)),
            key,
            0.5,
        );
        return;
    };
    let aspect = app
        .store_settings
        .carousel
        .playback
        .as_ref()
        .filter(|playback| playback.id == video.id)
        .and_then(|playback| playback.aspect)
        .unwrap_or(video.aspect);
    let width = (stage.width() * 0.52)
        .min(182.)
        .min(stage.height() * aspect);
    let height = width / aspect;
    let y = if to_top {
        stage.top()
    } else {
        stage.bottom() - height
    };
    let picture = Rect::from_min_size(pos2(stage.center().x - width / 2., y), vec2(width, height));
    let rounding = if to_top {
        egui::CornerRadius {
            sw: 17,
            se: 17,
            ..Default::default()
        }
    } else {
        egui::CornerRadius {
            nw: 17,
            ne: 17,
            ..Default::default()
        }
    };
    let carousel = &mut app.store_settings.carousel;
    let progress = carousel
        .playback
        .as_ref()
        .filter(|p| p.id == video.id)
        .map_or(0.5, |p| p.progress);
    particles::paint(&mut carousel.field, ui, stage, picture, key, progress);
    // GenerateFrame traces 3 px outside the picture, first with a 12 px
    // translucent stroke, then with the 6.6 px black bezel.
    let frame = picture.expand(9.);
    let painter = ui.painter().with_clip_rect(stage);
    painter.rect_filled(
        frame,
        egui::CornerRadius {
            nw: rounding.nw + 9,
            ne: rounding.ne + 9,
            sw: rounding.sw + 9,
            se: rounding.se + 9,
        },
        Color32::from_black_alpha(128),
    );
    painter.rect_filled(
        picture.expand(6.3),
        egui::CornerRadius {
            nw: rounding.nw + 6,
            ne: rounding.ne + 6,
            sw: rounding.sw + 6,
            se: rounding.se + 6,
        },
        Color32::BLACK,
    );
    painter.rect_filled(picture, rounding, Color32::from_gray(19));

    let query = Query::PromoVideo(video.id);
    let state = &mut app.store_settings;
    if state
        .carousel
        .playback
        .as_ref()
        .is_some_and(|player| player.id != video.id)
    {
        state.carousel.playback = None;
    }
    let file = state
        .carousel
        .files
        .iter()
        .find(|(id, _)| *id == video.id)
        .map(|(_, file)| file.clone());
    let now = Instant::now();
    if state.carousel.playback.is_none()
        && state.carousel.failed != Some(video.id)
        && let (Some(file), Some(window)) = (file.as_ref(), state.window)
    {
        match Player::new(file.clone(), window) {
            Ok(player) => {
                state.carousel.playback = Some(Playback {
                    id: video.id,
                    player,
                    launched: now,
                    last_check: now,
                    ready: false,
                    aspect: None,
                    progress: 0.,
                })
            }
            Err(_) => state.carousel.failed = Some(video.id),
        }
    }
    if let Some(playback) = &mut state.carousel.playback {
        if !playback.ready && playback.player.ready() {
            playback.ready = playback
                .player
                .set_muted(true)
                .and_then(|()| playback.player.playing(true))
                .is_ok();
            if playback.ready {
                playback.aspect = playback.player.video_aspect();
            }
        }
        if playback.ready
            && playback
                .player
                .place_preview(picture, !to_top, ui.ctx().pixels_per_point())
                .is_ok()
        {
            let radial = key == "faster_download";
            if now.duration_since(playback.last_check)
                >= Duration::from_millis(if radial { 40 } else { 200 })
            {
                if let Ok((pos, len)) = playback.player.position()
                    && len > 0.
                    && pos.is_finite()
                {
                    playback.progress = (pos / len).clamp(0., 1.);
                }
                let _ = playback.player.rewind_if_ended();
                if playback.player.pending_start() {
                    let _ = playback.player.playing(true);
                }
                playback.last_check = now;
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return;
        }
        if now.duration_since(playback.launched) >= Duration::from_secs(10) {
            state.carousel.playback = None;
            state.carousel.failed = Some(video.id);
        }
    }
    let failed = state.carousel.failed == Some(video.id) || state.error.contains_key(&query);
    if failed {
        let target = Rect::from_center_size(picture.center(), vec2(width, 40.));
        let response = ui
            .interact(target, ui.scope_id().with("retry-video"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        painter.text(
            target.center(),
            Align2::CENTER_CENTER,
            "Повторить загрузку",
            semibold(12.),
            color("windowActiveTextFg"),
        );
        if let Some(error) = state.error.get(&query) {
            let _ = response.clone().on_hover_text(error);
        }
        if response.clicked() {
            state.carousel.failed = None;
            state.carousel.files.retain(|(id, _)| *id != video.id);
            state.error.remove(&query);
            ui.ctx().request_repaint();
        }
    } else {
        if state
            .carousel
            .preview
            .as_ref()
            .is_none_or(|(id, _)| *id != video.id)
        {
            let texture = video.blurred_preview().map(|rgba| {
                crate::ui::assets::load_image(
                    ui.ctx(),
                    "premium-preview-inline",
                    Arc::unwrap_or_clone(rgba),
                )
            });
            state.carousel.preview = Some((video.id, texture));
        }
        if let Some((_, Some(texture))) = &state.carousel.preview {
            egui::Image::new((texture.id(), picture.size()))
                .corner_radius(rounding)
                .paint_at(ui, picture);
        }
        loading_star(ui, picture, true);
    }
    if file.is_none()
        && !state.error.contains_key(&query)
        && !state
            .pending
            .keys()
            .any(|query| matches!(query, Query::PromoVideo(_)))
    {
        request(app, query, Request::PromoVideo(video));
    }
}

#[cfg(not(windows))]
fn media(
    ui: &mut egui::Ui,
    _app: &mut RAyugramApp,
    stage: Rect,
    _key: &str,
    _video: Option<PromoVideo>,
) {
    ui.painter().text(
        stage.center(),
        Align2::CENTER_CENTER,
        "Видеопредпросмотр доступен в Windows",
        FontId::proportional(13.),
        Color32::WHITE,
    );
}
