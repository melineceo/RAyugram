use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage, imageops::FilterType};
use std::{
    io::{Cursor, Read},
    sync::Arc,
};

const MAX_BYTES: usize = 32 * 1024 * 1024;
pub fn decode(bytes: &[u8], limit: u32) -> Result<RgbaImage> {
    ensure!(bytes.len() <= MAX_BYTES, "Изображение слишком велико");
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode()?;
    let (w, h) = (image.width(), image.height());
    if w > 40 * h {
        image = image.crop_imm((w - 40 * h) / 2, 0, 40 * h, h);
    }
    if h > 40 * w {
        image = image.crop_imm(0, (h - 40 * w) / 2, w, 40 * w);
    }
    if image.width() > limit || image.height() > limit {
        image = image.thumbnail(limit, limit);
    }
    Ok(image.to_rgba8())
}

fn vector(bytes: &[u8], size: u32) -> Result<RgbaImage> {
    let mut xml = Vec::new();
    let data = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut xml)?;
        ensure!(xml.len() <= MAX_BYTES, "Узор слишком велик");
        xml.as_slice()
    } else {
        bytes
    };
    let mut options = resvg::usvg::Options::default();
    // Telegram patterns are self-contained; linked external resources are unnecessary.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = resvg::usvg::Tree::from_data(data, &options)?;
    let natural = tree.size();
    let scale = (size as f32 / natural.width().max(natural.height())).min(1.);
    let mut pix = resvg::tiny_skia::Pixmap::new(
        (natural.width() * scale).round().max(1.) as u32,
        (natural.height() * scale).round().max(1.) as u32,
    )
    .context("Некорректный размер узора")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    Ok(RgbaImage::from_fn(pix.width(), pix.height(), |x, y| {
        let c = pix.pixel(x, y).unwrap().demultiply();
        Rgba([c.red(), c.green(), c.blue(), c.alpha()])
    }))
}

/// Only multi-colour Telegram gradients are rotated. Keep the original pattern
/// (compressed SVG or image), not a stack of rendered frames.
#[derive(Clone, Debug)]
pub struct Gradient {
    colors: Vec<i32>,
    intensity: i32,
    mask: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Rendered {
    pub bitmap: Arc<RgbaImage>,
    pub gradient: Option<Arc<Gradient>>,
}

impl Gradient {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut out = serde_json::to_vec(&(&self.colors, self.intensity))?;
        out.push(b'\n');
        out.extend_from_slice(&self.mask);
        Ok(out)
    }
    pub fn decode(data: &[u8]) -> Option<Self> {
        let split = data.iter().take(96).position(|v| *v == b'\n')?;
        let (colors, intensity): (Vec<i32>, i32) = serde_json::from_slice(&data[..split]).ok()?;
        let mask = data.get(split + 1..)?;
        ((3..=4).contains(&colors.len()) && mask.len() <= MAX_BYTES).then(|| Self{
            colors, intensity, mask: mask.to_owned()
        })
    }
    pub fn phase(&self, step: u8) -> Result<RgbaImage> {
        let mask = if self.mask.is_empty() {
            None
        } else {
            Some(decode(&self.mask, 2960).or_else(|_| vector(&self.mask,2960))?)
        };
        composite(&self.colors, self.intensity, 0, step, mask, false)
    }
}

pub fn prepare(paper: &super::Paper, data: Option<Vec<u8>>, small: bool) -> Result<Rendered> {
    let bitmap = Arc::new(render(paper, data.as_deref(), small)?);
    let gradient = (!small && (3..=4).contains(&paper.colors.len())
        && (paper.pattern || data.is_none())).then(|| Arc::new(Gradient {
        colors: paper.colors.clone(), intensity: paper.intensity, mask: data.unwrap_or_default(),
    }));
    Ok(Rendered { bitmap, gradient })
}

pub fn render(paper: &super::Paper, bytes: Option<&[u8]>, small: bool) -> Result<RgbaImage> {
    let limit = if small { 210 } else { 2960 };
    let image = match bytes {
        Some(data) => Some(decode(data, limit).or_else(|e| {
            if paper.pattern { vector(data, limit) } else { Err(e) }
        })?),
        None => None,
    };
    if !paper.pattern && let Some(image) = image {
        return Ok(image);
    }
    composite(&paper.colors, paper.intensity, paper.rotation, 0, image, small)
}

fn composite(values:&[i32], intensity:i32, rotation:i32, step:u8, image:Option<RgbaImage>, small:bool) -> Result<RgbaImage>{
    let colors: Vec<[u8; 3]> = values.iter()
        .map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8]).collect();
    let colors = if colors.is_empty() {
        &[[213, 223, 233]][..]
    } else {
        &colors
    };
    let (width, height) = image.as_ref().map(|i| i.dimensions()).unwrap_or(if small {
        (108, 193)
    } else {
        (720, 1280)
    });
    // ChatTheme uses half steps, 675/720 of a revolution for each send.
    let mut background = if step != 0 && colors.len() >= 3 {
        let half = (16 - usize::from(step % 16)) % 16;
        let small = small_gradient(colors, half/2, (half%2) as f32 * 0.5);
        image::imageops::resize(&small, width, height, FilterType::Triangle)
    } else {
        gradient(colors, rotation, width, height)
    };
    if let Some(mask) = image {
        let opacity = (intensity as f32 / 100.).clamp(-1., 1.);
        let invert = opacity > 0.
            && (0..3)
                .map(|ch| {
                    colors.iter().map(|c| u32::from(c[ch])).sum::<u32>() / colors.len() as u32
                })
                .max()
                .unwrap_or(255)
                <= 76;
        for (bg, fg) in background.pixels_mut().zip(mask.pixels()) {
            let alpha = f32::from(fg[3]) / 255.;
            for ch in 0..3 {
                let dst = f32::from(bg[ch]) / 255.;
                let src = f32::from(if invert { 255 - fg[ch] } else { fg[ch] }) / 255.;
                let mixed = if opacity < 0. {
                    dst * alpha * (-opacity)
                } else {
                    let g = if dst <= 0.25 {
                        ((16. * dst - 12.) * dst + 4.) * dst
                    } else {
                        dst.sqrt()
                    };
                    let soft = if src <= 0.5 {
                        dst - (1. - 2. * src) * dst * (1. - dst)
                    } else {
                        dst + (2. * src - 1.) * (g - dst)
                    };
                    dst + (soft - dst) * alpha * opacity
                };
                bg[ch] = (255. * mixed.clamp(0., 1.)).round() as u8;
            }
        }
    }
    Ok(background)
}

// lib_ui/image/image_prepare.cpp, GenerateLinearGradient and the stationary
// phase of GenerateSmallComplexGradient (64x64 before interpolation).
fn gradient(colors: &[[u8; 3]], rotation: i32, w: u32, h: u32) -> RgbaImage {
    let phase = (rotation.clamp(0, 315) / 45) as usize;
    if colors.len() == 1 {
        let [r, g, b] = colors[0];
        return RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255]));
    }
    if colors.len() == 2 {
        let (w0, h0) = (w as f32, h as f32);
        let (start, end) = [
            ((0., 0.), (0., h0)),
            ((w0, 0.), (0., h0)),
            ((w0, 0.), (0., 0.)),
            ((w0, h0), (0., 0.)),
            ((0., h0), (0., 0.)),
            ((0., h0), (w0, 0.)),
            ((0., 0.), (w0, 0.)),
            ((0., 0.), (w0, h0)),
        ][phase];
        let (dx, dy) = (end.0 - start.0, end.1 - start.1);
        return RgbaImage::from_fn(w, h, |x, y| {
            let t = (((x as f32 + 0.5 - start.0) * dx + (y as f32 + 0.5 - start.1) * dy)
                / (dx * dx + dy * dy))
                .clamp(0., 1.);
            Rgba(std::array::from_fn(|i| {
                if i == 3 {
                    255
                } else {
                    (colors[0][i] as f32 * (1. - t) + colors[1][i] as f32 * t).round() as u8
                }
            }))
        });
    }
    let small=small_gradient(colors,phase,0.);
    image::imageops::resize(&small, w, h, FilterType::Triangle)
}

// The profile QR gradient interpolates between the same eight anchor phases.
pub(crate) fn small_gradient(colors:&[[u8;3]],phase:usize,progress:f32)->RgbaImage {
    let points = [
        (0.8, 0.1),
        (0.6, 0.2),
        (0.35, 0.25),
        (0.25, 0.6),
        (0.2, 0.9),
        (0.4, 0.8),
        (0.65, 0.75),
        (0.75, 0.4),
    ];
    RgbaImage::from_fn(64, 64, |x, y| {
        let (x, y) = (x as f32 / 64. - 0.5, y as f32 / 64. - 0.5);
        let (sin, cos) = (0.35f32.powi(2) * (x * x + y * y) * 6.4).sin_cos();
        let (x, y) = (
            (0.5 + x * cos - y * sin).clamp(0., 1.),
            (0.5 + x * sin + y * cos).clamp(0., 1.),
        );
        let mut rgb = [0.; 3];
        let mut sum = 0.;
        for (i, color) in colors.iter().take(4).enumerate() {
            let k = (phase + 2 * i) % 8;
            let (cx,cy) = points[k];
            let (nx,ny) = points[(k+1)%8];
            let (cx,cy) = (cx+progress*(nx-cx),cy+progress*(ny-cy));
            let weight = (0.9 - (x - cx).hypot(y - (1. - cy))).max(0.).powi(4);
            for ch in 0..3 {
                rgb[ch] += weight * f32::from(color[ch]);
            }
            sum += weight;
        }
        Rgba([
            (rgb[0] / sum) as u8,
            (rgb[1] / sum) as u8,
            (rgb[2] / sum) as u8,
            255,
        ])
    })
}

/// PrepareBlurredBackground / BlurLargeImage: two separable triangular
/// convolutions, 24px radius, clamped endpoints and integer truncation.
pub fn blur(image: &RgbaImage) -> RgbaImage {
    const R: i32 = 24;
    let image = if image.width() > 900 || image.height() > 900 {
        image::DynamicImage::ImageRgba8(image.clone())
            .thumbnail(900, 900)
            .into_rgba8()
    } else {
        image.clone()
    };
    if image.width() <= R as u32 || image.height() <= R as u32 {
        return image;
    }
    fn pass(input: &RgbaImage, horizontal: bool) -> RgbaImage {
        let (w, h) = input.dimensions();
        let (lines, n) = if horizontal { (h, w) } else { (w, h) };
        let mut output = input.clone();
        for line in 0..lines {
            let at = |i: i32| {
                let i = i.clamp(0, n as i32 - 1) as u32;
                if horizontal { (i, line) } else { (line, i) }
            };
            let mut weighted = [0; 3];
            let mut left = [0; 3];
            let mut right = [0; 3];
            for offset in -R..=R + 1 {
                let (x, y) = at(offset);
                let p = input.get_pixel(x, y);
                for ch in 0..3 {
                    let v = i32::from(p[ch]);
                    weighted[ch] += v * (R + 1 - offset.abs());
                    if offset <= 0 {
                        left[ch] += v;
                    } else {
                        right[ch] += v;
                    }
                }
            }
            for i in 0..n as i32 {
                let (x, y) = at(i);
                let out = output.get_pixel_mut(x, y);
                let sample = |offset| {
                    let (x, y) = at(i + offset);
                    input.get_pixel(x, y)
                };
                let (old, mid, new) = (sample(-R), sample(1), sample(R + 2));
                for ch in 0..3 {
                    out[ch] = (weighted[ch] / ((R + 1) * (R + 1))) as u8;
                    weighted[ch] += right[ch] - left[ch];
                    left[ch] += i32::from(mid[ch]) - i32::from(old[ch]);
                    right[ch] += i32::from(new[ch]) - i32::from(mid[ch]);
                }
            }
        }
        output
    }
    pass(&pass(&image, true), false)
}

pub fn png(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());
    image.write_to(&mut buffer, image::ImageFormat::Png)?;
    Ok(buffer.into_inner())
}

pub fn imported(path: &std::path::Path) -> Result<Arc<RgbaImage>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(Arc::new(decode(&bytes, 2960)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::wallpapers::Paper;
    use std::io::Write;

    #[test]
    fn server_svg_pattern_uses_telegram_soft_light_and_signed_intensity() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="2" height="2"/></svg>"#;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(svg).unwrap();
        let gzip = encoder.finish().unwrap();
        let mut paper = Paper {
            id: 19,
            access_hash: None,
            slug: String::new(),
            server_settings: None,
            pattern: true,
            dark: false,
            blurred: false,
            colors: vec![0x80a0c0],
            rotation: 0,
            intensity: 100,
            document: None,
        };
        let photo = render(&paper, Some(&gzip), false).unwrap();
        assert_eq!(photo.dimensions(), (4, 2));
        assert_eq!(photo.get_pixel(3, 0).0, [128, 160, 192, 255]);
        assert!(photo.get_pixel(0, 0)[0] < 128);
        paper.intensity = -100;
        let dark = render(&paper, Some(&gzip), false).unwrap();
        assert_eq!(dark.get_pixel(0, 0).0, [128, 160, 192, 255]);
        assert_eq!(dark.get_pixel(3, 0).0, [0, 0, 0, 255]);
        let rotation = gradient(&[[0, 0, 0], [255, 255, 255]], 90, 20, 6);
        assert!(rotation.get_pixel(0, 2)[0] > rotation.get_pixel(19, 2)[0]);
    }
}

#[test]
fn rotating_wallpaper_roundtrips_the_original_gradient_and_only_it() {
    let spec = Gradient {colors:vec![0x5623ff, 0xff6666, 0x228844], intensity: 25, mask:Vec::new()};
    let parsed = Gradient::decode(&spec.encode().unwrap()).unwrap();
    assert!(Gradient::decode(b"broken").is_none());
    assert!(Gradient::decode(b"[[1],0]\n").is_none());
    let first=parsed.phase(0).unwrap();
    assert_ne!(parsed.phase(1).unwrap().get_pixel(200,700),first.get_pixel(200,700));
    assert_eq!(first,parsed.phase(16).unwrap());
}
