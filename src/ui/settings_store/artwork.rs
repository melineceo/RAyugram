use eframe::egui::{self, Align2, Color32, Rect, Sense, Vec2};

use super::super::{
    assets,
    theme::{color, semibold},
};

mod mini_stars;

pub(super) const COVER_HEIGHT: &str = "settings-store-cover-height";
pub(in crate::ui) const STAR_SVG: &str =
    include_str!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/settings/star.svg");

pub(super) fn affiliate_cover(ui: &mut egui::Ui, cover: Rect, logo: Rect, obscured: bool) {
    mini_stars::paint(
        ui,
        cover,
        logo,
        "affiliate",
        [color("premiumButtonBg1"), color("premiumButtonBg2")],
        obscured,
    );
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(COVER_HEIGHT), cover.height()));
}

pub(in crate::ui) fn giveaway_stars(ui: &egui::Ui, cover: Rect, logo: Rect) {
    mini_stars::paint(ui,cover,logo,"boosts-giveaway",[color("premiumButtonBg1"),color("premiumButtonBg2")],false);
}

pub(in crate::ui) fn prize_button_stars(ui: &egui::Ui, button:Rect, fg:Color32) {
    let logo = Rect::from_center_size(button.center(), Vec2::new((button.width()-30.).max(1.),button.height()) / Vec2::new(3.,2.));
    mini_stars::paint(ui,button,logo,"prize-button",[fg.gamma_multiply(0.3),fg], false);
}

pub(in crate::ui) fn invoice_stars(ui: &egui::Ui, cover: Rect, logo: Rect) {
    mini_stars::paint(ui,cover,logo,"invoice-credits",[color("creditsBg1"),color("creditsBg2")],false);
}

pub(super) enum StarFill {
    Premium,
    Credits,

    White,
}

pub(super) fn draw_source_star(ui: &egui::Ui, rect: Rect, name: &'static str, fill: StarFill) {
    let (inks, offsets): ([Color32; 3], &[f32]) = match fill {
        StarFill::Premium => (
            [
                color("premiumButtonBg1"),
                color("premiumButtonBg2"),
                color("premiumButtonBg3"),
            ],
            &[0., 0.6, 1.],
        ),
        StarFill::Credits => (
            [
                color("creditsBg1"),
                color("creditsBg2"),
                Color32::TRANSPARENT,
            ],
            &[0., 1.],
        ),
        StarFill::White => ([Color32::WHITE; 3], &[]),
    };
    let scale = ui.ctx().pixels_per_point();
    // Resize the existing texture during the cover transition.
    let pixels = if name == "premium-cover-star" { Vec2::new(84., 81.) } else { rect.size() };
    let size = [
        (pixels.x * scale).ceil() as u32,
        (pixels.y * scale).ceil() as u32,
    ];
    let key = egui::Id::unique(("settings-source-star", name));
    let texture = ui
        .data(|data| data.get_temp::<([u32; 2], [Color32; 3], egui::TextureHandle)>(key))
        .filter(|(pixels, colors, _)| *pixels == size && *colors == inks)
        .map(|(_, _, texture)| texture)
        .unwrap_or_else(|| {
            let pixels = raster_star(size, inks, offsets, false);
            let image = egui::ColorImage::from_rgba_premultiplied(
                [size[0] as usize, size[1] as usize],
                pixels.data(),
            );
            let texture = ui
                .ctx()
                .load_texture(name, image, egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(key, (size, inks, texture.clone())));
            texture
        });
    super::super::paint_icon(ui.painter(), &texture, rect, Color32::WHITE);
}

fn raster_star(
    size: [u32; 2],
    inks: [Color32; 3],
    offsets: &[f32],
    outlined: bool,
) -> resvg::tiny_skia::Pixmap {
    use std::fmt::Write;
    let svg = if offsets.is_empty() {
        STAR_SVG.replace("gradientPlaceholder", "")
    } else {
        let mut gradient =
            String::from("<linearGradient id='Gradient2' x1='0' y1='1' x2='1' y2='0'>");
        for (offset, ink) in offsets.iter().zip(inks) {
            let _ = write!(
                gradient,
                "<stop offset='{offset}' stop-color='#{:02x}{:02x}{:02x}'/>",
                ink.r(),
                ink.g(),
                ink.b()
            );
        }
        gradient.push_str("</linearGradient>");
        STAR_SVG
            .replace("gradientPlaceholder", &gradient)
            .replace("#fff", "url(#Gradient2)")
    };
    let svg = if outlined {
        let ink = inks[2];
        let stroke = format!("stroke=\"#{:02x}{:02x}{:02x}\"", ink.r(), ink.g(), ink.b());
        svg.replace("stroke=\"none\"", &stroke)
            .replace("stroke-width=\"1\"", "stroke-width=\"3\"")
            .replace("viewBox=\"0 0 84 81\"", "viewBox=\"-3 -3 90 87\"")
    } else {
        svg
    };
    let tree =
        resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("AyuGram settings star");
    let mut pixels = resvg::tiny_skia::Pixmap::new(size[0], size[1]).expect("positive star size");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            size[0] as f32 / tree.size().width(),
            size[1] as f32 / tree.size().height(),
        ),
        &mut pixels.as_mut(),
    );
    pixels
}

/// Ui::CreditsWhiteDoubledIcon in the 42 px boost and giveaway userpics.
pub(in crate::ui) fn white_credits(ui:&egui::Ui,center:egui::Pos2) {
    use resvg::tiny_skia::{BlendMode, Pixmap, PixmapPaint, Transform};
    let scale=ui.ctx().pixels_per_point();
    let size=(42.*scale).ceil().max(1.) as u32;
    let id=egui::Id::unique(("boost-white-stars",size));
    let tex=ui.data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
        let side=(size/2).max(1);
        let star=raster_star([side,side],[Color32::WHITE;3],&[],false);
        let mut pixels=Pixmap::new(size,size).expect("nonempty boost icon");
        let start=(size-side) as f32/2.;
        let shift=1.9*scale;
        let move_to=Transform::from_translate;
        let paint=PixmapPaint::default();
        pixels.draw_pixmap(0,0,star.as_ref(),&paint,move_to(start+shift,start),None);
        for row in pixels.data_mut().chunks_exact_mut(size as usize * 4) {
            row[..(size as usize / 2) * 4].fill(0);
        }
        let erase=PixmapPaint{blend_mode:BlendMode::DestinationOut,..Default::default()};
        for k in 0..16{
            let p=Vec2::angled(std::f32::consts::TAU*k as f32/16.)*(1.6*scale);
            pixels.draw_pixmap(0,0,star.as_ref(),&erase,move_to(start-shift+p.x,start+p.y),None);
        }
        pixels.draw_pixmap(0,0,star.as_ref(),&paint,move_to(start-shift,start),None);
        let image=egui::ColorImage::from_rgba_premultiplied([size as usize;2],pixels.data());
        let tex=ui.ctx().load_texture("boost-white-stars",image,egui::TextureOptions::LINEAR);
        ui.data_mut(|d|d.insert_temp(id,tex.clone()));
        tex
    });
    assets::paint_icon(ui.painter(),&tex,Rect::from_center_size(center,Vec2::splat(42.)),Color32::WHITE);
}

/// The front star cuts a small transparent outline through the stars behind it.
pub(in crate::ui) fn credits_stack(ui: &egui::Ui, origin: egui::Pos2, count: usize) -> f32 {
    use resvg::tiny_skia::{BlendMode, Pixmap, PixmapPaint, Transform};
    const HEIGHT: f32 = 20.;
    const SHIFT: f32 = 3.;
    let count = count.clamp(1, 24);
    let width = HEIGHT + SHIFT * (count - 1) as f32;
    let scale = ui.ctx().pixels_per_point();
    let raster = [
        (width * scale).ceil() as u32,
        (HEIGHT * scale).ceil() as u32,
    ];
    let inks = [
        color("creditsBg1"),
        color("creditsBg2"),
        color("creditsStroke"),
    ];
    let id = egui::Id::unique(("stars-topup-stack", count));
    let texture = ui
        .data(|data| data.get_temp::<([u32; 2], [Color32; 3], egui::TextureHandle)>(id))
        .filter(|(size, colors, _)| *size == raster && *colors == inks)
        .map(|(_, _, texture)| texture)
        .unwrap_or_else(|| {
            let outline = 0.6;
            let side = ((HEIGHT - 2. * outline) * scale).ceil().max(1.) as u32;
            let star = raster_star([side, side], inks, &[0., 1.], true);
            let mut image = Pixmap::new(raster[0], raster[1]).expect("positive star stack size");
            let clear = PixmapPaint {
                blend_mode: BlendMode::DestinationOut,
                ..Default::default()
            };
            let normal = PixmapPaint::default();
            for index in (0..count).rev() {
                let x = ((SHIFT * index as f32 + outline) * scale).round() as i32;
                let y = (outline * scale).round() as i32;
                if index + 1 < count {
                    let gap = (outline * scale).round().max(1.) as i32;
                    for (dx, dy) in [
                        (-1, -1),
                        (-1, 0),
                        (-1, 1),
                        (0, -1),
                        (0, 1),
                        (1, -1),
                        (1, 0),
                        (1, 1),
                    ] {
                        image.draw_pixmap(
                            x + dx * gap,
                            y + dy * gap,
                            star.as_ref(),
                            &clear,
                            Transform::identity(),
                            None,
                        );
                    }
                }
                image.draw_pixmap(x, y, star.as_ref(), &normal, Transform::identity(), None);
            }
            let image = egui::ColorImage::from_rgba_premultiplied(
                [raster[0] as usize, raster[1] as usize],
                image.data(),
            );
            let texture =
                ui.ctx()
                    .load_texture("stars-topup-stack", image, egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id, (raster, inks, texture.clone())));
            texture
        });
    let rect = Rect::from_min_size(
        origin - egui::vec2(0., HEIGHT / 2.),
        egui::vec2(width, HEIGHT),
    );
    super::super::paint_icon(ui.painter(), &texture, rect, Color32::WHITE);
    width
}

macro_rules! masks {
    ($name:literal) => {
        [
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                ".png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                "@2x.png"
            ))
            .as_slice(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                $name,
                "@3x.png"
            ))
            .as_slice(),
        ]
    };
}
pub(super) use masks;

#[derive(Clone, Copy)]
pub(super) enum FeatureIcon {
    Png([&'static [u8]; 3]),
    Svg(&'static [u8]),
    SvgLayers([&'static [u8]; 3]),
}

impl FeatureIcon {
    pub(super) fn texture(self, ui: &egui::Ui, name: &'static str) -> egui::TextureHandle {
        match self {
            Self::Png(masks) => assets::load_adaptive_mask(ui.ctx(), name, masks),
            Self::Svg(_) | Self::SvgLayers(_) => {
                let size = 24 * ui.ctx().pixels_per_point().ceil().clamp(1.0, 3.0) as u32;
                let key = egui::Id::unique(("settings-store-svg", name, size));
                if let Some(texture) = ui.data(|data| data.get_temp::<egui::TextureHandle>(key)) {
                    return texture;
                }
                let texture = match self {
                    Self::Svg(source) => assets::load_svg_mask(ui.ctx(), name, source, size),
                    Self::SvgLayers(layers) => {
                        let mut mask = resvg::tiny_skia::Pixmap::new(size, size)
                            .expect("positive settings icon size");
                        for source in layers {
                            let svg = resvg::usvg::Tree::from_data(source, &Default::default())
                                .expect("AyuGram layered icon");
                            // settingsPremiumIconAiCompose places 20 px layers at (2, 2).
                            let scale = size as f32 / 24.;
                            let transform = resvg::tiny_skia::Transform::from_row(
                                20. * scale / svg.size().width(),
                                0.,
                                0.,
                                20. * scale / svg.size().height(),
                                2. * scale,
                                2. * scale,
                            );
                            resvg::render(&svg, transform, &mut mask.as_mut());
                        }
                        let image = image::RgbaImage::from_fn(size, size, |x, y| {
                            image::Rgba([255, 255, 255, mask.pixel(x, y).unwrap().alpha()])
                        });
                        assets::load_image(ui.ctx(), name, image)
                    }
                    Self::Png(_) => unreachable!(),
                };
                ui.data_mut(|data| data.insert_temp(key, texture.clone()));
                texture
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Cover {
    Premium { top: f32 },
    Business,
    Stars,
}

pub(in crate::ui) fn premium_gradient(position: f32) -> Color32 {
    if position < 0.6 {
        color("premiumButtonBg1").lerp_to_gamma(color("premiumButtonBg2"), position / 0.6)
    } else {
        color("premiumButtonBg2").lerp_to_gamma(color("premiumButtonBg3"), (position - 0.6) / 0.4)
    }
}

pub(super) fn feature_gradient(position: f32) -> Color32 {
    let stops = [
        (0., color("premiumIconBg1")),
        (0.28, color("premiumIconBg2")),
        (0.55, color("premiumButtonBg2")),
        (0.75, color("premiumButtonBg1")),
        (1., color("premiumIconBg3")),
    ];
    stops
        .windows(2)
        .find_map(|pair| {
            let [(start, first), (end, last)] = pair else {
                return None;
            };
            (position <= *end)
                .then(|| first.lerp_to_gamma(*last, (position - start) / (end - start)))
        })
        .unwrap_or(stops[4].1)
}

// Ui::Premium::TopBar::resizeEvent. The body disappears before the title.
fn premium_progress(full: f32, visible: f32) -> (f32, f32) {
    const COMPACT: f32 = 56.;
    const BODY_PART: f32 = 0.90;
    let title = ((visible - COMPACT) / (full - COMPACT).max(1.)).clamp(0., 1.);
    (title, (1. - (1. - title) / BODY_PART).max(0.))
}

#[test]
fn premium_cover_collapses_inside_the_client_rect() {
    assert_eq!(premium_progress(238., 238.), (1., 1.));
    assert_eq!(premium_progress(238., 56.), (0., 0.));
    assert_eq!(premium_progress(202., -5.), (0., 0.));
    let (title, body) = premium_progress(238., 178.);
    assert!((title - 122. / 182.).abs() < 0.001);
    assert!((84. * body - 53.).abs() < 1.);
    assert_eq!(premium_progress(238., 60.).1, 0.);
}

pub fn draw_cover(
    ui: &mut egui::Ui,
    cover: Cover,
    title: &str,
    about: &str,
    links: &[(String, String)],
    obscured: bool,
) {
    // defaultPremiumCover and premiumAboutTextStyle.
    const ABOUT_TOP: f32 = 162.0;
    let about_width = if cover == Cover::Stars {
        236.0
    } else {
        (ui.available_width() - 44.0).max(120.0)
    };
    let mut job = egui::text::LayoutJob::default();
    job.halign = egui::Align::Center;
    job.wrap.max_width = about_width;
    let text_color = if cover == Cover::Stars {
        color("windowBoldFg")
    } else {
        color("premiumButtonFg")
    };
    let normal = egui::TextFormat {
        font_id: egui::FontId::proportional(12.0),
        color: text_color,
        line_height: Some(18.0),
        ..Default::default()
    };
    let mut remaining = about;
    let mut link_positions = Vec::with_capacity(links.len());
    for (label, url) in links {
        if let Some((before, after)) = remaining.split_once(label) {
            job.append(before, 0.0, normal.clone());
            let start = job.text.chars().count();
            job.append(
                &label.replace(' ', "\u{a0}"),
                0.0,
                egui::TextFormat {
                    underline: egui::Stroke::new(1.0, text_color),
                    ..normal.clone()
                },
            );
            link_positions.push((start, job.text.chars().count(), url));
            remaining = after;
        }
    }
    job.append(remaining, 0.0, normal);
    let about_galley = ui.painter().layout_job(job);
    let height = if cover == Cover::Business {
        202.
    } else {
        (ABOUT_TOP + about_galley.size().y + 22.).max(202.)
    };
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(COVER_HEIGHT), height));
    let (mut rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let (progress, body) = if let Cover::Premium { top } = cover {
        rect.min.y = top.max(rect.top());
        let progress = premium_progress(height, rect.height());
        if progress.0 <= 0. { return; }
        progress
    } else { (1., 1.) };
    if !ui.is_rect_visible(rect) {
        return;
    }
    let bg = color("boxBg");
    let night = matches!(
        super::super::theme::Embedded::current(),
        super::super::theme::Embedded::Night | super::super::theme::Embedded::NightGreen
    );
    if cover == Cover::Stars {
        ui.painter().rect_filled(rect, 0, bg);
    } else if night {
        let shadow = color("shadowFg");
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(rect.left_top(), bg);
        mesh.colored_vertex(rect.right_top(), bg);
        mesh.colored_vertex(rect.right_bottom(), bg.gamma_multiply(0.80));
        mesh.colored_vertex(rect.left_bottom(), bg.gamma_multiply(0.80));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
        ui.painter().rect_filled(rect, 0, shadow);
        ui.painter().rect_filled(rect, 0, shadow);
    } else {
        let mut mesh = egui::Mesh::default();
        for index in 0..=10 {
            let fraction = index as f32 / 10.;
            let x = egui::lerp(rect.x_range(), fraction);
            mesh.colored_vertex(egui::pos2(x, rect.top()), premium_gradient(fraction));
            mesh.colored_vertex(egui::pos2(x, rect.bottom()), premium_gradient(fraction));
            if index > 0 {
                let end = index * 2;
                mesh.add_triangle(end - 2, end - 1, end);
                mesh.add_triangle(end - 1, end + 1, end);
            }
        }
        ui.painter().add(mesh);
    }
    let center = egui::pos2(rect.center().x, rect.top() + 80.);
    // The source defaultPremiumCover places its 84 × 81 artwork 37 px down.
    let logo = Rect::from_center_size(
        egui::pos2(center.x, rect.top() + 77.5 * body),
        Vec2::new(84., 81.) * body,
    );
    let mut faded = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    faded.set_clip_rect(ui.clip_rect().intersect(rect));
    faded.multiply_opacity(body);
    match cover {
        Cover::Stars => {
            let logo = logo.translate(egui::vec2(0., 2.));
            mini_stars::paint(
                ui,
                rect,
                logo,
                "credits",
                [color("creditsBg1"), color("creditsBg2")],
                obscured,
            );
            draw_source_star(ui, logo, "credits-cover-star", StarFill::Credits);
        }
        Cover::Premium { .. } if body <= 0. => {}
        Cover::Premium { .. } => {
            let (inks, fill) = if night {
                (
                    [color("premiumButtonBg1"), color("premiumButtonBg2")],
                    StarFill::Premium,
                )
            } else {
                ([color("premiumButtonFg"); 2], StarFill::White)
            };
            mini_stars::paint(&faded, rect, logo, "premium", inks, obscured);
            draw_source_star(&faded, logo, "premium-cover-star", fill);
        }
        Cover::Business => {
            mini_stars::paint(
                ui,
                rect,
                logo,
                "business",
                [color("premiumButtonFg"); 2],
                obscured,
            );
            let key = egui::Id::unique("settings-business-logo");
            let texture = ui
                .data(|data| data.get_temp::<egui::TextureHandle>(key))
                .unwrap_or_else(|| {
                    let png = include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/art/business_logo.png"
                    );
                    let image = image::load_from_memory(png)
                        .expect("bundled business cover")
                        .into_rgba8();
                    let texture = assets::load_image(ui.ctx(), "settings-business-logo", image);
                    ui.data_mut(|data| data.insert_temp(key, texture.clone()));
                    texture
                });
            super::super::paint_icon(ui.painter(), &texture, logo, Color32::WHITE);
        }
    }
    let text = if cover == Cover::Stars {
        color("windowBoldFg")
    } else {
        color("premiumButtonFg")
    };
    if matches!(cover, Cover::Premium { .. }) {
        let galley = ui.painter().layout_no_wrap(
            title.to_owned(), semibold(16. * (1. + 0.15 * progress)), text,
        );
        let x = egui::lerp((rect.left() + 60.)..=(center.x - galley.size().x / 2.), progress);
        let y = rect.top() + egui::lerp(28.0..=147., progress) - galley.size().y / 2.;
        ui.painter_at(rect).galley(egui::pos2(x, y), galley, text);
    } else {
        ui.painter().text(
            egui::pos2(center.x, rect.top() + 147.),
            Align2::CENTER_CENTER,
            title,
            semibold(if cover == Cover::Stars { 15. } else { 18. }),
            text,
        );
    }
    if body <= 0. { return; }
    let about_position = egui::pos2(rect.center().x, rect.top() + ABOUT_TOP - 118. * (1. - body));
    for (start, end, url) in link_positions {
        let left = about_galley.pos_from_cursor(egui::text::CCursor {
            index: egui::text::CharIndex(start),
            prefer_next_row: true,
        });
        let right = about_galley.pos_from_cursor(egui::text::CCursor::new(end));
        let hit = left.union(right).translate(about_position.to_vec2()).intersect(rect);
        if !hit.is_positive() { continue; }
        if ui
            .interact(
                hit,
                ui.make_persistent_id(("cover-link", start)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    faded.painter()
        .galley(about_position, about_galley, Color32::PLACEHOLDER);
}

pub(super) fn feature_row(
    ui: &mut egui::Ui,
    title: &str,
    about: &str,
    name: &'static str,
    icon: FeatureIcon,
    position: f32,
    badge: Option<&str>,
) -> egui::Response {
    let galley = layout_description(ui, about, 105.0);
    let response = ui.allocate_response(
        Vec2::new(ui.available_width(), 30. + galley.size().y),
        Sense::click(),
    );
    let rect = response.rect;
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(
                rect,
                0,
                color(if response.is_pointer_button_down_on() {
                    "windowBgRipple"
                } else {
                    "windowBgOver"
                }),
            );
        }
        // Feature rows use title.y + title.height - ascent (5 + 18 - 14),
        // independent of settingsPremiumPreviewIconPosition in the preview.
        let icon_rect =
            Rect::from_min_size(rect.left_top() + egui::vec2(20., 9.), Vec2::splat(24.));
        ui.painter()
            .rect_filled(icon_rect, 6, feature_gradient(position));
        let icon = icon.texture(ui, name);
        super::super::paint_icon(ui.painter(), &icon, icon_rect, color("settingsIconFg"));
        let title_position = rect.left_top() + egui::vec2(59., 5.);
        let title_galley =
            ui.painter()
                .layout_no_wrap(title.to_owned(), semibold(13.), color("windowBoldFg"));
        if let Some(badge) = badge {
            let label = ui.painter().layout_no_wrap(
                badge.to_owned(),
                semibold(10.),
                color("windowFgActive"),
            );
            let badge_rect = Rect::from_min_size(
                title_position + egui::vec2(title_galley.size().x + 4., 1.),
                label.size() + egui::vec2(8., 2.),
            );
            if badge_rect.right() <= rect.right() - 46. {
                ui.painter()
                    .rect_filled(badge_rect, 4, color("windowBgActive"));
                ui.painter().galley(
                    badge_rect.min + egui::vec2(4., 1.),
                    label,
                    Color32::PLACEHOLDER,
                );
            }
        }
        ui.painter()
            .galley(title_position, title_galley, Color32::PLACEHOLDER);
        ui.painter().galley(
            rect.left_top() + egui::vec2(59., 24.),
            galley,
            Color32::PLACEHOLDER,
        );
        let arrow = assets::load_adaptive_mask(
            ui.ctx(),
            "settings-premium-arrow",
            masks!("settings/premium/arrow"),
        );
        let arrow_rect = Rect::from_center_size(
            rect.right_center() - egui::vec2(25., 1.),
            arrow.size_vec2() / ui.ctx().pixels_per_point().ceil(),
        );
        super::super::paint_icon(
            ui.painter(),
            &arrow,
            arrow_rect,
            color(if response.hovered() {
                "menuIconFgOver"
            } else {
                "menuIconFg"
            }),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn layout_description(
    ui: &egui::Ui,
    text: &str,
    horizontal_padding: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - horizontal_padding).max(48.0);
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            line_height: Some(18.0),
            color: color("windowSubTextFg"),
            ..Default::default()
        },
    );
    ui.painter().layout_job(job)
}

pub fn pill(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    height: f32,
    gradient: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui.allocate_response(
        Vec2::new(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if gradient && enabled {
        let radius = height * 0.5;
        let key = egui::Id::unique((
            "settings-store-gradient",
            color("premiumButtonBg1"),
            color("premiumButtonBg2"),
            color("premiumButtonBg3"),
        ));
        let texture = ui
            .data(|data| data.get_temp::<egui::TextureHandle>(key))
            .unwrap_or_else(|| {
                let image = egui::ColorImage::new(
                    [101, 1],
                    (0..=100)
                        .map(|i| premium_gradient(i as f32 / 100.))
                        .collect(),
                );
                let texture = ui.ctx().load_texture(
                    "settings-store-gradient",
                    image,
                    egui::TextureOptions::LINEAR,
                );
                ui.data_mut(|data| data.insert_temp(key, texture.clone()));
                texture
            });
        let tint = if response.hovered() {
            Color32::from_gray(239)
        } else {
            Color32::WHITE
        };
        ui.painter().add(
            egui::epaint::RectShape::filled(response.rect, radius, tint).with_texture(
                texture.id(),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            ),
        );
    } else {
        let fill = if !enabled {
            "windowBgOver"
        } else if response.hovered() {
            "activeButtonBgOver"
        } else {
            "activeButtonBg"
        };
        ui.painter()
            .rect_filled(response.rect, height * 0.5, color(fill));
    }
    ui.painter().text(
        response.rect.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(14.),
        color(if !enabled {
            "windowSubTextFg"
        } else if gradient {
            "premiumButtonFg"
        } else {
            "activeButtonFg"
        }),
    );
    response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    })
}
