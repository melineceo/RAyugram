use anyhow::{Context, Result, ensure};
use eframe::egui;
use egui::ColorImage;
use openh264::{
    decoder::{DecodeOptions, Decoder, Flush},
    formats::YUVSource,
};
use std::io::Cursor;

pub(super) const MAX_PREFIX: usize = 2 * 1024 * 1024;

/// An MP4 with its moov before its mdat can supply a cover without fetching the entire video.
pub(super) fn first(bytes: &[u8], file_size: u64, side: u32) -> Result<ColorImage> {
    ensure!(bytes.len() <= MAX_PREFIX, "Видеообложка слишком велика");
    let mut mp4 = mp4::Mp4Reader::read_header(Cursor::new(bytes), file_size)?;
    cover(&mut mp4, side)
}

pub(in crate::telegram) fn cover<R: std::io::Read + std::io::Seek>(
    mp4: &mut mp4::Mp4Reader<R>,
    side: u32,
) -> Result<ColorImage> {
    let t = mp4
        .tracks()
        .values()
        .find(|t| matches!(t.media_type(), Ok(mp4::MediaType::H264)))
        .context("Видеодорожка H.264 отсутствует")?;
    ensure!(
        t.sample_count() > 0 && (1..=4096).contains(&t.width()) && (1..=4096).contains(&t.height()),
        "Некорректный размер видео"
    );
    let stbl = &t.trak.mdia.minf.stbl;
    ensure!(
        stbl.stsz.sample_size as usize <= MAX_PREFIX
            && stbl
                .stsz
                .sample_sizes
                .iter()
                .take(8)
                .all(|n| *n as usize <= MAX_PREFIX),
        "Слишком большой видеокадр"
    );
    let avcc = &stbl
        .stsd
        .avc1
        .as_ref()
        .context("Отсутствует конфигурация H.264")?
        .avcc;
    let width = usize::from(avcc.length_size_minus_one) + 1;
    ensure!((1..=4).contains(&width), "Некорректный формат H.264");
    let mut annex = Vec::new();
    for u in avcc
        .sequence_parameter_sets
        .iter()
        .chain(&avcc.picture_parameter_sets)
    {
        annex.extend([0, 0, 0, 1]);
        annex.extend_from_slice(&u.bytes);
    }
    let track = t.track_id();
    let count = t.sample_count().min(8);
    let mut decoder = Decoder::new()?;
    for index in 1..=count {
        let Some(sample) = mp4.read_sample(track, index)? else {
            break;
        };
        append_packet(&mut annex, &sample.bytes, width)?;
        if let Some(frame) = decoder.decode(&annex)? {
            return copy(&frame, side);
        }
        annex.clear();
    }
    for frame in decoder.flush_remaining()? {
        return copy(&frame, side);
    }
    anyhow::bail!("Первый кадр видео пока недоступен")
}
fn append_packet(annex: &mut Vec<u8>, packet: &[u8], width: usize) -> Result<()> {
    let mut buf = packet;
    while !buf.is_empty() {
        let prefix = buf.get(..width).context("Обрезанный заголовок H.264")?;
        let n = prefix
            .iter()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b));
        buf = &buf[width..];
        ensure!(n > 0 && n <= buf.len(), "Обрезанный видеокадр");
        annex.extend([0, 0, 0, 1]);
        annex.extend_from_slice(&buf[..n]);
        buf = &buf[n..];
    }
    Ok(())
}

fn copy(frame: &openh264::decoder::DecodedYUV<'_>, side: u32) -> Result<ColorImage> {
    let (w, h) = frame.dimensions();
    ensure!(
        w > 0 && h > 0 && w <= 4096 && h <= 4096,
        "Некорректный размер кадра"
    );
    let mut data = vec![0; w * h * 3];
    frame.write_rgb8(&mut data);
    let img =
        image::RgbImage::from_raw(w as u32, h as u32, data).context("Ошибка чтения видеокадра")?;
    let img = image::DynamicImage::ImageRgb8(img)
        .thumbnail(side, side)
        .into_rgb8();
    Ok(ColorImage::from_rgb(
        [img.width() as _, img.height() as _],
        img.as_raw(),
    ))
}
#[test]
fn sibling_cover_is_a_real_decoded_frame() {
    let bytes = include_bytes!("../../ui/stories/test-h264.mp4");
    let im = first(bytes, bytes.len() as u64, 128).unwrap();
    assert!(im.width() > 1 && im.height() > 1 && im.width().max(im.height()) <= 128);
    assert!(im.pixels.iter().any(|p| *p != egui::Color32::BLACK));
}

#[cfg(windows)]
pub(crate) fn snapshot(
    source: &super::super::media_view::PlaybackSource,
    seconds: f32,
) -> Result<ColorImage> {
    use super::super::media_view::PlaybackSource;
    match source {
        PlaybackSource::File(file) => {
            let file = std::fs::File::open(&file.0)?;
            let len = file.metadata()?.len();
            at(std::io::BufReader::new(file), len, seconds)
        }
        PlaybackSource::Stream(s) => {
            let (reader, len) = s.samples();
            at(reader, len, seconds)
        }
    }
}

#[cfg(windows)]
fn at(reader: impl std::io::Read + std::io::Seek, len: u64, seconds: f32) -> Result<ColorImage> {
    let mut mp4 = mp4::Mp4Reader::read_header(reader, len)?;
    let t = mp4
        .tracks()
        .values()
        .find(|t| matches!(t.media_type(), Ok(mp4::MediaType::H264)))
        .context("Видеодорожка H.264 отсутствует")?;
    let count = t.sample_count();
    ensure!(
        (1..=4096).contains(&t.width())
            && (1..=4096).contains(&t.height())
            && count > 0
            && t.timescale() > 0
            && seconds.is_finite()
    );
    let stbl = &t.trak.mdia.minf.stbl;
    // stts contains runs of equal sample duration (in media ticks).
    // Start at the preceding sync sample, not at the start of the file.
    let mut ticks = (f64::from(seconds.max(0.)) * f64::from(t.timescale())) as u64;
    let mut target = 1u32;
    for run in &stbl.stts.entries {
        let delta = u64::from(run.sample_delta);
        let span = delta * u64::from(run.sample_count);
        if ticks == 0 {
            break;
        }
        if ticks < span {
            target = target.saturating_add((ticks / delta) as u32);
            break;
        }
        target = target.saturating_add(run.sample_count);
        ticks -= span;
    }
    let target = target.min(count);
    // Some encoders omit stss for an entire GOP, even when the intermediate
    // samples depend on the first IDR. Don't start decoding at a P/B slice.
    let sync = stbl.stss.as_ref().filter(|s| !s.entries.is_empty());
    let start = sync.map_or(target.saturating_sub(600).max(1), |s| {
        s.entries
            .iter()
            .copied()
            .rev()
            .find(|&n| n <= target)
            .unwrap_or(1)
    });
    ensure!(start > 0 && target - start <= 600);
    let end = count.min(target.saturating_add(18));
    if stbl.stsz.sample_size == 0 {
        let sizes = stbl
            .stsz
            .sample_sizes
            .get((start - 1) as usize..end as usize)
            .context("Неполная таблица сэмплов")?;
        ensure!(sizes.iter().all(|&v| v as usize <= 4 * MAX_PREFIX));
    } else {
        ensure!(stbl.stsz.sample_size as usize <= 4 * MAX_PREFIX);
    }
    let avcc = &stbl
        .stsd
        .avc1
        .as_ref()
        .context("Нет конфигурации H.264")?
        .avcc;
    let width = usize::from(avcc.length_size_minus_one) + 1;
    ensure!((1..=4).contains(&width));
    let mut annex = Vec::new();
    for unit in avcc
        .sequence_parameter_sets
        .iter()
        .chain(&avcc.picture_parameter_sets)
    {
        annex.extend([0, 0, 0, 1]);
        annex.extend_from_slice(&unit.bytes);
    }
    let id = t.track_id();
    let may_need_sync = sync.is_none() && target > 32;
    let mut decoder = Decoder::new()?;
    let mut index = start;
    if may_need_sync {
        let mut size = 0;
        let mut packet = Vec::new();
        for n in (start.max(2)..=target).rev() {
            let Some(sample) = mp4.read_sample(id, n)? else {
                break;
            };
            size += sample.bytes.len();
            if size > 16 * 1024 * 1024 {
                break;
            }
            packet.clear();
            append_packet(&mut packet, &sample.bytes, width)?;
            if packet
                .windows(5)
                .any(|w| w[..4] == [0, 0, 0, 1] && w[4] & 0x1f == 5)
            {
                index = n;
                break;
            }
        }
    }
    let pixels = |frame: &openh264::decoder::DecodedYUV<'_>| -> Result<ColorImage> {
        let (w, h) = frame.dimensions();
        ensure!((1..=4096).contains(&w) && (1..=4096).contains(&h));
        let mut data = vec![0; w * h * 3];
        frame.write_rgb8(&mut data);
        Ok(ColorImage::from_rgb([w, h], &data))
    };
    for n in index..=end {
        let Some(sample) = mp4.read_sample(id, n)? else {
            break;
        };
        append_packet(&mut annex, &sample.bytes, width)?;
        let options = DecodeOptions::default().flush_after_decode(Flush::NoFlush);
        if let Some(frame) = decoder.decode_with_options(&annex, options)? {
            if index >= target {
                return pixels(&frame);
            }
            index += 1;
        }
        annex.clear();
    }
    for frame in decoder.flush_remaining()? {
        if index >= target {
            return pixels(&frame);
        }
        index += 1;
    }
    anyhow::bail!("Не удалось прочитать кадр")
}
#[cfg(windows)]
#[test]
fn avc_snapshot_can_use_both_first_and_last_samples() {
    let bytes = include_bytes!("../../ui/stories/test-h264.mp4");
    for time in [0., 0.7, 1.8, 2.] {
        let frame = at(Cursor::new(bytes), bytes.len() as u64, time).unwrap();
        assert_eq!(frame.size, [64, 64]);
        assert!(frame.pixels.iter().any(|p| *p != egui::Color32::BLACK));
    }
}
