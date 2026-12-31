//! Raster output for peer_qr_box and the logged-out proxy tile. Keep an
//! uncoloured coverage mask for the live preview. Only the 64px background
//! needs to change on each tick of the ten-second gradient animation.
use super::Palette;
use crate::telegram::wallpapers::render::small_gradient;
use crate::ui::{avatar::letter_font_size, text_outline::text_path, theme::avatar_gradient};
use eframe::egui::{Color32, ColorImage};
use image::{
    GrayImage, Luma, Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use qrcodegen::{QrCode, QrCodeEcc};
use resvg::tiny_skia as sk;
use std::sync::Arc;

pub(super) const SIDE: u32 = 244;
pub(super) const MARGIN: u32 = 36;
pub(super) const WIDTH: u32 = SIDE + 2 * MARGIN;
pub(super) const PHOTO: u32 = 72;
const FONT: &[u8] = include_bytes!("../../../assets/fonts/OpenSans-SemiBold.ttf");
const PLANE: &[u8] =
    include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/plane_white.svg");

#[derive(Clone)]
pub(super) struct Content {
    pub(super) data: Arc<QrCode>,
    pub(super) label: String,
}
impl Content {
    pub(super) fn new(link: &str, label: String, simple: bool) -> Option<Self> {
        let ecc = if simple {
            QrCodeEcc::Quartile
        } else {
            QrCodeEcc::Medium
        };
        let data = QrCode::encode_text(link, ecc).ok()?;
        Some(Self {
            data: Arc::new(data),
            label: label.to_uppercase(),
        })
    }
    pub(super) fn font_index(&self) -> usize {
        if self.label.is_empty() {
            return 7;
        }
        (0..15)
            .rev()
            .find(|&i| measure(&self.label, font_size(i)) <= SIDE as f32)
            .unwrap_or_default()
    }
}

fn font_size(index: usize) -> f32 {
    (14 + index * 2) as f32
}

fn measure(label: &str, size: f32) -> f32 {
    use skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, Size},
    };
    let font = FontRef::new(FONT).expect("bundled Open Sans");
    let metrics = font.glyph_metrics(Size::new(size), LocationRef::default());
    let glyphs = font.charmap();
    label
        .chars()
        .filter_map(|c| metrics.advance_width(glyphs.map(c)?))
        .sum()
}

fn rounded(x: f32, y: f32, side: f32, radius: f32) -> f32 {
    let cut = side / 2. - radius;
    let dx = ((x - side / 2.).abs() - cut).max(0.);
    let dy = ((y - side / 2.).abs() - cut).max(0.);
    radius - (dx * dx + dy * dy).sqrt()
}
fn alpha(coverage: f32) -> u8 {
    ((coverage + 0.5).clamp(0., 1.) * 255.).round() as u8
}

fn plane(side: u32, simple: bool) -> GrayImage {
    if simple {
        let resource = include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/intro_qr_plane.png"
        );
        let mask = image::load_from_memory(resource)
            .expect("intro_qr_plane")
            .into_luma8();
        let mut center = GrayImage::new(side, side);
        imageops::overlay(
            &mut center,
            &mask,
            (i64::from(side) - i64::from(mask.width())) / 2,
            (i64::from(side) - i64::from(mask.height())) / 2,
        );
        return center;
    }
    let svg = resvg::usvg::Tree::from_data(PLANE, &Default::default()).expect("Telegram plane");
    let mut pixmap = sk::Pixmap::new(side, side).unwrap();
    let k = side as f32 / svg.size().width();
    resvg::render(&svg, sk::Transform::from_scale(k, k), &mut pixmap.as_mut());
    GrayImage::from_fn(side, side, |x, y| {
        Luma([pixmap.pixel(x, y).unwrap().alpha()])
    })
}

// Evaluate signed coverage in module coordinates. At each corner the two
// orthogonal joins decide the outer arc. Three dark neighbours produce the
// corresponding inner arc. Never change a data cell's sample at its centre.
fn matrix(data: &QrCode, side: u32, simple: bool) -> GrayImage {
    let n = data.size();
    let cut = if simple { (n / 3) | 1 } else { (n / 4 - 1) | 1 };
    let first = (n - cut) / 2;
    let dark = |x: i32, y: i32| {
        (!(first..n - first).contains(&x) || !(first..n - first).contains(&y))
            && data.get_module(x, y)
    };
    let scale = side as f32 / n as f32;
    let mut mask = GrayImage::from_fn(side, side, |x, y| {
        let u = (x as f32 + 0.5) / scale;
        let v = (y as f32 + 0.5) / scale;
        let (x, y) = (u as i32, v as i32);
        if (y < 7 && (x < 7 || x >= n - 7)) || (x < 7 && y >= n - 7) {
            let u = if x < 7 { u } else { u - (n - 7) as f32 };
            let v = if y < 7 { v } else { v - (n - 7) as f32 };
            let ring = rounded(u, v, 7., 2.).min(-rounded(u - 1., v - 1., 5., 1.5));
            return Luma([alpha(scale * ring.max(rounded(u - 2., v - 2., 3., 1.)))]);
        }
        let (dx, dy) = (u.fract() - 0.5, v.fract() - 0.5);
        let (i, j) = (
            x + if dx < 0. { -1 } else { 1 },
            y + if dy < 0. { -1 } else { 1 },
        );
        let (h, v) = (dark(i, y), dark(x, j));
        let distance = 0.5 - (dx * dx + dy * dy).sqrt();
        let coverage = if dark(x, y) {
            if h || v { 255 } else { alpha(distance * scale) }
        } else if h && v && dark(i, j) {
            alpha(-distance * scale)
        } else {
            0
        };
        Luma([coverage])
    });
    let logo = if simple {
        44.min(side)
    } else {
        side - 2 * ((side as f32 * 0.4125) as u32)
    };
    let start = (side - logo) / 2;
    let plane = plane(logo, simple);
    for (x, y, pixel) in plane.enumerate_pixels() {
        let circle = alpha(rounded(
            x as f32 + 0.5,
            y as f32 + 0.5,
            logo as f32,
            logo as f32 * 0.5,
        ));
        mask.put_pixel(
            x + start,
            y + start,
            Luma([circle.saturating_sub(pixel[0])]),
        );
    }
    mask
}

/// The mini icon is a cut-out in the white card. Use the same gradient
/// as the underlying tile, including through antialiased icon pixels.
pub(super) fn tile(palette: &Palette, card: Color32) -> ColorImage {
    use std::sync::OnceLock;
    static ICON: OnceLock<RgbaImage> = OnceLock::new();
    let icon = ICON.get_or_init(|| {
        image::load_from_memory(include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/qr_mini@2x.png"
        )).expect("profileQrIcon").into_rgba8()
    });
    let mut bg = imageops::resize(&gradient(palette, 0.), 140, 140, FilterType::Triangle);
    let fg = card.to_array();
    for (x,y,pixel) in bg.enumerate_pixels_mut() {
        let dx = (x as f32 - 69.5).abs() - 25.;
        let dy = (y as f32 - 69.5).abs() - 25.;
        let coverage = (12.5 - dx.max(0.).hypot(dy.max(0.))).clamp(0.,1.);
        if coverage == 0. {continue;}
        let ix = x as i32 - (140 - icon.width() as i32) / 2;
        let iy = y as i32 - (140 - icon.height() as i32) / 2;
        let hole = icon.get_pixel_checked(ix as u32, iy as u32)
            .map_or(0.,|p| f32::from(p[0])*f32::from(p[3]) / 65025.);
        let mix = coverage*(1.-hole);
        for i in 0..3 {
            pixel[i]=(mix * f32::from(fg[i]) + (1.-mix) * f32::from(pixel[i])).round() as u8;
        }
    }
    color_image(&bg)
}

pub(super) fn gradient(palette: &Palette, phase: f32) -> RgbaImage {
    small_gradient(palette, phase as usize % 8, phase.fract())
}

pub(super) fn color_image(image: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

fn text_mask(label: &str, width: u32, fontsize: f32, line_height: u32) -> GrayImage {
    let mut lines = Vec::<String>::new();
    let mut line = String::new();
    for ch in label.chars() {
        line.push(ch);
        if line.len() > ch.len_utf8() && measure(&line, fontsize) > width as f32 {
            line.pop();
            lines.push(std::mem::take(&mut line));
            line.push(ch);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    let height = line_height * lines.len() as u32;
    if height == 0 {
        return GrayImage::new(width, 0);
    }
    let mut bitmap = sk::Pixmap::new(width, height).unwrap();
    let mut paint = sk::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    for (i, line) in lines.iter().enumerate() {
        if let Some(path) = text_path(line, fontsize, FONT) {
            let x = (width as f32 - path.bounds().width()) / 2. - path.bounds().left();
            let y = (i as f32 + 0.5) * line_height as f32 + 0.36 * fontsize;
            bitmap.fill_path(
                &path,
                &paint,
                sk::FillRule::Winding,
                sk::Transform::from_translate(x, y),
                None,
            );
        }
    }
    GrayImage::from_fn(width, height, |x, y| {
        Luma([bitmap.pixel(x, y).unwrap().alpha()])
    })
}

pub(super) fn foreground(mask: &GrayImage, base: Color32) -> ColorImage {
    let mut image = ColorImage::filled(
        [mask.width() as usize, mask.height() as usize],
        Color32::TRANSPARENT,
    );
    for (pixel, &value) in image.pixels.iter_mut().zip(mask.as_raw()) {
        *pixel = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 255 - value)
    }
    image
}

pub(super) fn caption(data: &Content, index: usize, width: u32, scale: u32) -> GrayImage {
    let size = font_size(index) * scale as f32;
    text_mask(&data.label, width, size, (size * 1.362).round() as u32)
}
pub(super) fn preview(data: &Content) -> GrayImage {
    let pixel = SIDE / data.data.size() as u32;
    let mask = matrix(&data.data, pixel * data.data.size() as u32, false);
    imageops::resize(&mask, SIDE, SIDE, FilterType::Triangle)
}

#[derive(Clone)]
pub(super) struct Photo {
    pub(super) image: Option<Arc<RgbaImage>>,
    pub(super) name: String,
    pub(super) id: i64,
}
impl Photo {
    fn draw(&self, side: u32) -> RgbaImage {
        let mut pic = if let Some(image) = &self.image {
            let crop = image.width().min(image.height());
            let square = imageops::crop_imm(
                image.as_ref(),
                (image.width() - crop) / 2,
                (image.height() - crop) / 2,
                crop,
                crop,
            );
            imageops::resize(&*square, side, side, FilterType::Triangle)
        } else {
            let (a, b) = avatar_gradient(self.id);
            let initials = crate::model::initials(&self.name);
            let text = text_mask(&initials, side, letter_font_size(side as f32), side);
            RgbaImage::from_fn(side, side, |x, y| {
                let t = y as f32 / side as f32;
                let opacity = if y < text.height() {
                    f32::from(text.get_pixel(x, y)[0]) / 255.
                } else {
                    0.
                };
                Rgba(std::array::from_fn(|i| {
                    let c = (1. - t) * f32::from(a[i]) + t * f32::from(b[i]);
                    (c * (1. - opacity) + 255. * opacity) as u8
                }))
            })
        };
        for (x, y, pixel) in pic.enumerate_pixels_mut() {
            pixel[3] = pixel[3].min(alpha(rounded(
                x as f32 + 0.5,
                y as f32 + 0.5,
                side as f32,
                side as f32 / 2.,
            )));
        }
        pic
    }
}

pub(super) fn simple(data: &Content) -> RgbaImage {
    plain(&data.data, 320 - 24)
}

pub(super) fn login(payload: &str) -> Option<ColorImage> {
    let code = QrCode::encode_text(payload, QrCodeEcc::Quartile).ok()?;
    Some(color_image(&plain(&code, 180)))
}

fn plain(code: &QrCode, max: u32) -> RgbaImage {
    let n = code.size() as u32;
    let inner = n * (max / n).max(1);
    let side = inner + 24;
    let mask = matrix(code, inner, true);
    RgbaImage::from_fn(side, side, |x, y| {
        let a = alpha(rounded(x as f32 + 0.5, y as f32 + 0.5, side as f32, 8.));
        if (12..side - 12).contains(&x) && (12..side - 12).contains(&y) {
            let ink = mask.get_pixel(x - 12, y - 12)[0] as u32;
            let center = (x as i32 - side as i32 / 2).abs() <= 22
                && (y as i32 - side as i32 / 2).abs() <= 22;
            let paint = if center { [0x40, 0xa7, 0xe3] } else { [0; 3] };
            let [r, g, b] = paint.map(|v: u32| (255 - ((255 - v) * ink + 127) / 255) as u8);
            Rgba([r, g, b, a])
        } else {
            Rgba([255, 255, 255, a])
        }
    })
}

#[derive(Clone)]
pub(super) struct Share {
    pub(super) content: Content,
    pub(super) palette: Palette,
    pub(super) phase: f32,
    pub(super) photo: Option<Photo>,
    pub(super) transparent: bool,
    pub(super) quality: usize,
    pub(super) font: usize,
}

impl Share {
    pub(super) fn render(&self) -> RgbaImage {
        let k = 3 + self.quality as u32;
        let side = SIDE * k;
        let width = WIDTH * k;
        let modules = self.content.data.size() as u32;
        let ink = modules * (side / modules);
        let code = matrix(&self.content.data, ink, false);
        let text = caption(&self.content, self.font, ink + MARGIN * k, k);
        let (top, bottom) = margins(self.photo.is_some(), text.height(), k);
        let offset = if self.photo.is_some() {
            PHOTO * k / 2
        } else {
            0
        };
        let height = side + top + bottom + offset;
        let card_top = offset + k;
        let code_y = card_top + top;
        let mut image = RgbaImage::new(width, height);
        if !self.transparent {
            let radius = (12 * k) as f32;
            let inner = ink + 2 * MARGIN * k;
            for y in card_top..(code_y + ink + bottom).min(height) {
                for x in (width - inner) / 2..(width + inner) / 2 {
                    let dx = ((x as f32 + 0.5 - width as f32 / 2.).abs() - inner as f32 / 2.
                        + radius)
                        .max(0.);
                    let dy =
                        ((y as f32 + 0.5 - card_top as f32 - (top + ink + bottom) as f32 / 2.)
                            .abs()
                            - (top + ink + bottom) as f32 / 2.
                            + radius)
                            .max(0.);
                    let a = alpha(radius - (dx * dx + dy * dy).sqrt());
                    image.put_pixel(x, y, Rgba([255, 255, 255, a]));
                }
            }
        }
        let back = gradient(&self.palette, self.phase);
        let mut apply = |mask: &GrayImage, y0: u32, trim: u32| {
            if mask.height() == 0 {
                return;
            }
            let colors = imageops::resize(&back, mask.width(), ink, FilterType::Triangle);
            let x0 = (width - mask.width()) / 2;
            for (x, y, Luma([a])) in mask.enumerate_pixels() {
                if *a == 0 || y0 + y >= height {
                    continue;
                }
                let color = colors.get_pixel(x, (y + trim).min(ink - 1));
                let pixel = if self.transparent {
                    Rgba([color[0], color[1], color[2], *a])
                } else {
                    let mut out = *color;
                    for c in &mut out.0[..3] {
                        *c = 255 - ((u16::from(255 - *c) * u16::from(*a) + 127) / 255) as u8;
                    }
                    out
                };
                image.put_pixel(x + x0, y + y0, pixel);
            }
        };
        apply(&code, code_y, 0);
        apply(
            &text,
            code_y + ink + (bottom - text.height()) / 2,
            ink.saturating_sub(text.height()),
        );
        if let Some(pic) = &self.photo {
            imageops::overlay(
                &mut image,
                &pic.draw(PHOTO * k),
                i64::from((width - PHOTO * k) / 2),
                i64::from(k),
            );
        }
        image
    }
}

pub(super) fn margins(photo: bool, text: u32, k: u32) -> (u32, u32) {
    let top = if photo { 12 + PHOTO / 2 } else { MARGIN };
    let bottom = if text > 0 {
        12 * k + text
    } else if photo {
        (12 + PHOTO / 2) * k
    } else {
        MARGIN * k
    };
    (top * k, bottom)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intro_codes_survive_the_rounded_modules_and_plane() {
        for len in [43, 47, 48, 64, 72] {
            let link = format!("tg://login?token={}", &"ab7-Q_x2Uk".repeat(8)[..len]);
            let qr = QrCode::encode_text(&link, QrCodeEcc::Quartile).unwrap();
            let tile = plain(&qr, 180);
            assert!(tile.width() <= 204);
            assert_eq!(login(&link).unwrap().size, [tile.width() as usize; 2]);
            check(&tile, &link);
        }
    }
    const PROFILE: &str = "https://t.me/Example_1";
    const PROXY: &str = "tg://proxy?server=192.0.2.103&port=443&secret=ee00112233445566778899aabbccddeeff6578616d706c652e6f7267";
    fn check(image: &RgbaImage, link: &str) {
        // Scan the raster, including the plane and rounded finder patterns.
        // The decoder is independent of the encoder. Composite transparency
        // over white, as a receiver pasting into a light document would.
        use rxing::{
            BinaryBitmap, Luma8LuminanceSource, MultiFormatReader, Reader,
            common::GlobalHistogramBinarizer,
        };
        let luminance = |image: &RgbaImage| {
            image
                .pixels()
                .map(|p| {
                    let [r, g, b, a] = p.0;
                    let gray =
                        (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
                    (255 - (255 - gray) * u32::from(a) / 255) as u8
                })
                .collect::<Vec<_>>()
        };
        // Large uniform colour modules need a global threshold; local camera
        // binarizers only inspect a small neighbourhood within each module.
        let input =
            Luma8LuminanceSource::new(luminance(image), image.width(), image.height()).unwrap();
        let mut bitmap = BinaryBitmap::new(GlobalHistogramBinarizer::new(input));
        let raw = MultiFormatReader::default().decode(&mut bitmap).unwrap();
        assert_eq!(raw.getText(), link);
        let preview = imageops::resize(
            image,
            WIDTH,
            image.height() * WIDTH / image.width(),
            FilterType::Triangle,
        );
        let scaled = rxing::helpers::detect_in_luma(
            luminance(&preview),
            preview.width(),
            preview.height(),
            Some(rxing::BarcodeFormat::QR_CODE),
        )
        .unwrap();
        assert_eq!(scaled.getText(), link);
    }
    fn export(profile: bool) -> Share {
        let (link, label) = if profile {
            (PROFILE, "@Example_1")
        } else {
            (PROXY, "")
        };
        let content = Content::new(link, label.into(), false).unwrap();
        Share {
            font: content.font_index(),
            content,
            palette: [
                [85, 165, 255],
                [85, 165, 255],
                [167, 103, 255],
                [219, 92, 157],
            ],
            phase: 2.4,
            photo: profile.then(|| Photo {
                id: 42,
                image: Some(Arc::new(RgbaImage::from_pixel(
                    80,
                    90,
                    Rgba([40, 50, 60, 255]),
                ))),
                name: "Example".into(),
            }),
            transparent: false,
            quality: 0,
        }
    }
    #[test]
    fn profile_quality_and_transparency_roundtrip() {
        let mut card = export(true);
        assert_eq!(card.content.label, "@EXAMPLE_1");
        for quality in 0..=2 {
            let k = 3 + quality as u32;
            card.quality = quality;
            card.transparent = quality == 1;
            let bitmap = card.render();
            assert_eq!(bitmap.width(), 316 * k);
            assert_eq!(bitmap.get_pixel(158 * k, 37 * k).0, [40, 50, 60, 255]);
            assert_eq!(bitmap.get_pixel(15 * k, 145 * k)[3] == 0, card.transparent);
            check(&bitmap, PROFILE);
        }
    }
    #[test]
    fn proxy_card_and_before_login_tile_roundtrip() {
        let card = export(false);
        let image = card.render();
        assert_eq!(image.dimensions(), (948, 948));
        check(&image, PROXY);
        let plain = simple(&Content::new(PROXY, String::new(), true).unwrap());
        assert!(plain.width() <= 320);
        check(&plain, PROXY);
    }
    #[test]
    fn names_fit_and_sliders_offer_fifteen_sizes() {
        let short = Content::new(PROFILE, "@a".into(), false).unwrap();
        let long = Content::new(PROFILE, format!("@{}", "W".repeat(32)), false).unwrap();
        assert_eq!(short.font_index(), 14);
        assert_eq!(long.font_index(), 0);
        assert!(caption(&long, 14, 280, 1).height() > caption(&long, 0, 280, 1).height());
        assert_eq!(margins(false, 0, 1), (36, 36));
        assert_eq!(margins(true, 52, 1), (48, 64));
    }
}
