use std::{io::Cursor, time::Duration};

use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use sk_vpx_sys::{ColorSpace, Decoder, Frame};
use webm_iterable::{
    WebmIterator,
    matroska_spec::{Block, Master, MatroskaSpec as Tag, SimpleBlock},
};

use super::DecodedMedia;

pub(super) const MAGIC: &[u8] = b"\x1a\x45\xdf\xa3";
const MAX_BYTES: usize = 2 * 1024 * 1024;
const FRAME_BUDGET: usize = 5 * 1024 * 1024;
const MAX_TIME: u64 = 6_000_000_000;

struct Packet {
    color: Vec<u8>,
    alpha: Option<Vec<u8>>,
    time: u64,
}

pub(crate) fn decode(bytes: &[u8], side: u32) -> Result<DecodedMedia> {
    ensure!(
        bytes.starts_with(MAGIC) && bytes.len() <= MAX_BYTES && side > 0,
        "Invalid sticker video"
    );
    let stored = [
        Tag::TrackEntry(Master::Start),
        Tag::BlockGroup(Master::Start),
    ];
    let mut tags = WebmIterator::new(Cursor::new(bytes), &stored);
    tags.set_max_allowable_tag_size(Some(bytes.len()));
    let mut scale = 1_000_000;
    let mut cluster = 0u64;
    let mut track = None;
    let mut frame_time = 33_333_333;
    let mut packets = Vec::new();
    for tag in tags {
        let tag = tag?;
        let (timestamp, frames, alpha) = match &tag {
            Tag::TimestampScale(value) => {
                scale = *value;
                continue;
            }
            Tag::Timestamp(value) => {
                cluster = *value;
                continue;
            }
            Tag::TrackEntry(Master::Full(fields)) if track.is_none() => {
                if fields
                    .iter()
                    .any(|field| matches!(field, Tag::CodecID(codec) if codec == "V_VP9"))
                {
                    for field in fields {
                        match field {
                            Tag::TrackNumber(value) => track = Some(*value),
                            Tag::DefaultDuration(value) => {
                                frame_time = (*value).clamp(1_000_000, 1_000_000_000)
                            }
                            _ => {}
                        }
                    }
                }
                continue;
            }
            Tag::SimpleBlock(_) => {
                let block = SimpleBlock::try_from(&tag)?;
                if Some(block.track) != track || block.lacing.is_some() {
                    continue;
                }
                (block.timestamp, block.raw_frame_data().to_vec(), None)
            }
            Tag::BlockGroup(Master::Full(fields)) => {
                let Some(tag) = fields.iter().find(|tag| matches!(tag, Tag::Block(_))) else {
                    continue;
                };
                let block = Block::try_from(tag)?;
                if Some(block.track) != track || block.lacing.is_some() {
                    continue;
                }
                (
                    block.timestamp,
                    block.raw_frame_data().to_vec(),
                    alpha_packet(fields).map(<[u8]>::to_vec),
                )
            }
            _ => continue,
        };
        let time = cluster
            .saturating_add_signed(i64::from(timestamp))
            .saturating_mul(scale);
        if packets
            .last()
            .is_some_and(|packet: &Packet| time < packet.time)
        {
            continue;
        }
        ensure!(packets.len() < 240, "Too many sticker video frames");
        packets.push(Packet {
            color: frames,
            alpha,
            time,
        });
    }
    let first = packets.first().context("Sticker video has no VP9 frames")?;
    let end = packets.last().unwrap().time.saturating_sub(first.time);
    ensure!(end <= MAX_TIME, "Sticker video is too long");
    if frame_time == 33_333_333 && packets.len() > 1 {
        frame_time = (end / (packets.len() - 1) as u64).clamp(1_000_000, 1_000_000_000);
    }
    let duration = Duration::from_nanos(end + frame_time);
    let max_frames = (FRAME_BUDGET / (side as usize * side as usize * 4)).max(1);
    let sample_time = (duration.as_nanos() as u64)
        .div_ceil(max_frames as u64)
        .max(41_666_666);
    let mut color = Decoder::new()?;
    color.set_memory_limit(18 * 1024 * 1024);
    let mut alpha = if packets.iter().any(|packet| packet.alpha.is_some()) {
        let mut decoder = Decoder::new()?;
        decoder.set_memory_limit(18 * 1024 * 1024);
        Some(decoder)
    } else {
        None
    };
    let mut frames = Vec::new();
    let mut deadlines = Vec::new();
    let mut next_sample = 0;
    for packet in &packets {
        check_size(&packet.color)?;
        let visible = color.decode(&packet.color)?;
        let opacity = match (&mut alpha, packet.alpha.as_deref()) {
            (Some(decoder), Some(data)) => {
                check_size(data)?;
                decoder.decode(data)?;
                decoder.frame()
            }
            _ => None,
        };
        let time = packet.time - first.time;
        if !visible || time < next_sample || frames.len() == max_frames {
            continue;
        }
        if let Some(frame) = color.frame() {
            let image = rgba(frame, opacity, side)?;
            if !frames.is_empty() {
                deadlines.push(Duration::from_nanos(time));
            }
            frames.push(image);
            next_sample = time + sample_time;
        }
    }
    let (width, height) = frames
        .first()
        .context("Sticker video produced no frames")?
        .dimensions();
    deadlines.push(duration);
    Ok(DecodedMedia {
        frames,
        deadlines,
        duration,
        width,
        height,
    })
}

fn alpha_packet(fields: &[Tag]) -> Option<&[u8]> {
    let additions = fields.iter().find_map(|field| match field {
        Tag::BlockAdditions(Master::Full(children)) => Some(children),
        _ => None,
    })?;
    additions.iter().find_map(|field| {
        let Tag::BlockMore(Master::Full(children)) = field else {
            return None;
        };
        if children
            .iter()
            .any(|field| matches!(field, Tag::BlockAddID(id) if *id != 1))
        {
            return None;
        }
        children.iter().find_map(|field| match field {
            Tag::BlockAdditional(data) => Some(data.as_slice()),
            _ => None,
        })
    })
}

fn check_size(data: &[u8]) -> Result<()> {
    ensure!(
        sk_vpx_sys::peek(data).is_none_or(|info| info.width <= 1024 && info.height <= 1024),
        "Sticker video frame is too large"
    );
    Ok(())
}

fn rgba(frame: Frame<'_>, alpha: Option<Frame<'_>>, side: u32) -> Result<RgbaImage> {
    let (width, height) = (frame.width, frame.height);
    ensure!(
        width > 0 && height > 0 && width <= 1024 && height <= 1024,
        "Invalid sticker video dimensions"
    );
    let alpha = alpha.filter(|a| (a.width, a.height) == (width, height));
    let longest = width.max(height).max(side);
    let out_width = (width * side / longest).max(1);
    let out_height = (height * side / longest).max(1);
    let [y, u, v] = frame.planes;
    let (kr, kb) = match frame.color_space {
        ColorSpace::Bt709 => (0.2126, 0.0722),
        ColorSpace::Bt2020 => (0.2627, 0.0593),
        _ => (0.299, 0.114),
    };
    let kg = 1.0 - kr - kb;
    let (y_min, y_scale, uv_scale) = if frame.full_range {
        (0.0, 1.0, 1.0)
    } else {
        (16.0, 255.0 / 219.0, 255.0 / 224.0)
    };
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    Ok(RgbaImage::from_fn(out_width, out_height, |x, row| {
        let x = (x * width / out_width) as usize;
        let row = (row * height / out_height) as usize;
        let luma = (f32::from(y.row(row)[x]) - y_min) * y_scale;
        let cb =
            (f32::from(u.row(row * u.height / y.height)[x * u.width / y.width]) - 128.0) * uv_scale;
        let cr =
            (f32::from(v.row(row * v.height / y.height)[x * v.width / y.width]) - 128.0) * uv_scale;
        image::Rgba([
            byte(luma + (2.0 - 2.0 * kr) * cr),
            byte(luma - (2.0 - 2.0 * kb) * kb / kg * cb - (2.0 - 2.0 * kr) * kr / kg * cr),
            byte(luma + (2.0 - 2.0 * kb) * cb),
            alpha.map_or(255, |alpha| alpha.planes[0].row(row)[x]),
        ])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vp9_sticker_preserves_transparency_and_timing() {
        let bytes = include_bytes!("../../tests/fixtures/sticker-alpha.webm");
        let media = decode(bytes, 16).unwrap();
        assert_eq!((media.width, media.height), (16, 16));
        assert_eq!(media.duration, Duration::from_millis(500));
        assert_eq!(media.frames.len(), 5);
        assert_eq!(media.deadlines[0], Duration::from_millis(100));
        assert_eq!(media.deadlines.last(), Some(&media.duration));
        assert_eq!(media.frames[0].get_pixel(0, 0)[3], 0);
        let red = media.frames[0].get_pixel(8, 8);
        assert_eq!(red[3], 255);
        assert!(red[0] >= 240 && red[1] <= 10 && red[2] <= 10);
        assert!(decode(&bytes[..24], 16).is_err());
    }
}
