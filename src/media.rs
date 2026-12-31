#[cfg(windows)]
pub mod camera;
#[cfg(windows)]
pub mod round;
pub mod dimensions;
pub mod presentation;
pub(crate) mod sticker_video;
pub(crate) mod sticker_encode;
pub mod stories;
pub mod voice;
pub(crate) mod chime;

use std::{io::Cursor, time::Duration};

use image::{
    AnimationDecoder, ImageDecoder, ImageReader, Limits, RgbaImage, codecs::gif::GifDecoder,
};

use crate::model::MediaKind;

const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_IMAGE_ALLOC: u64 = 64 * 1024 * 1024;
const MAX_GIF_FRAMES: usize = 120;
const MAX_GIF_PIXELS: u64 = 8_000_000;

#[derive(Clone, Debug)]
pub struct DecodedMedia {
    pub frames: Vec<RgbaImage>,
    pub deadlines: Vec<Duration>,
    pub duration: Duration,
    pub width: u32,
    pub height: u32,
}

pub fn decode(bytes: &[u8], kind: MediaKind) -> Option<DecodedMedia> {
    decode_with_image_side(bytes, kind, 860)
}

pub(crate) fn decode_with_image_side(
    bytes: &[u8],
    kind: MediaKind,
    side: u32,
) -> Option<DecodedMedia> {
    if kind == MediaKind::Sticker && bytes.starts_with(sticker_video::MAGIC) {
        sticker_video::decode(bytes, 256).ok()
    } else if kind == MediaKind::Gif {
        decode_gif(bytes)
    } else {
        decode_image_at(bytes, side).map(|image| {
            let (width, height) = image.dimensions();
            DecodedMedia {
                frames: vec![image],
                deadlines: vec![Duration::ZERO],
                duration: Duration::ZERO,
                width,
                height,
            }
        })
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC);
    limits
}

fn valid_dimensions(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_SIDE
        && height <= MAX_SIDE
        && u64::from(width)
            .checked_mul(u64::from(height))
            .is_some_and(|pixels| pixels <= MAX_PIXELS)
}

pub fn decode_image(bytes: &[u8]) -> Option<RgbaImage> {
    decode_image_at(bytes, 860)
}

fn decode_image_at(bytes: &[u8], side: u32) -> Option<RgbaImage> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if !valid_dimensions(width, height) {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits());
    let mut image = reader.decode().ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    let scale = (side.max(1) as f32 / width.max(height) as f32).min(1.0);
    if scale < 1.0 {
        image = image::imageops::resize(
            &image,
            ((width as f32 * scale).round() as u32).max(1),
            ((height as f32 * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        );
    }
    Some(image)
}

#[test]
fn history_preview_caps_decoded_pixels_without_changing_aspect_ratio() {
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::new(800, 400)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();

    let preview = decode_with_image_side(png.get_ref(), MediaKind::Photo, 512).unwrap();
    assert_eq!(preview.frames[0].dimensions(), (512, 256));
    assert_eq!((preview.width, preview.height), (512, 256));
    assert_eq!(
        decode_image(png.get_ref()).unwrap().dimensions(),
        (800, 400)
    );
}

fn decode_gif(bytes: &[u8]) -> Option<DecodedMedia> {
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    if !valid_dimensions(width, height) {
        return None;
    }
    decoder.set_limits(limits()).ok()?;
    let pixels = u64::from(width) * u64::from(height);
    let mut frames = Vec::new();
    let mut deadlines = Vec::new();
    let mut duration = Duration::ZERO;
    let scale = (640.0 / width as f32).min(640.0 / height as f32).min(1.0);
    for (index, frame) in decoder.into_frames().enumerate() {
        if index >= MAX_GIF_FRAMES || pixels.saturating_mul((index + 1) as u64) > MAX_GIF_PIXELS {
            return None;
        }
        let frame = frame.ok()?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let millis = if numerator == 0 || denominator == 0 {
            100
        } else {
            u64::from(numerator)
                .checked_div(u64::from(denominator))?
                .max(10)
        };
        duration = duration.checked_add(Duration::from_millis(millis))?;
        deadlines.push(duration);
        let mut image = frame.into_buffer();
        if image.width() != width || image.height() != height {
            return None;
        }
        if scale < 1.0 {
            image = image::imageops::resize(
                &image,
                ((width as f32 * scale).round() as u32).max(1),
                ((height as f32 * scale).round() as u32).max(1),
                image::imageops::FilterType::Triangle,
            );
        }
        frames.push(image);
    }
    if frames.is_empty() {
        return None;
    }
    let (width, height) = frames[0].dimensions();
    Some(DecodedMedia {
        frames,
        deadlines,
        duration,
        width,
        height,
    })
}

pub fn decode_avatar(bytes: &[u8]) -> Option<RgbaImage> {
    let mut image = decode_image(bytes)?;
    let side = image.width().min(image.height());
    if side == 0 {
        return None;
    }
    image = image::imageops::crop_imm(
        &image,
        (image.width() - side) / 2,
        (image.height() - side) / 2,
        side,
        side,
    )
    .to_image();
    if side > 184 {
        image = image::imageops::resize(&image, 184, 184, image::imageops::FilterType::Lanczos3);
    }
    Some(image)
}
