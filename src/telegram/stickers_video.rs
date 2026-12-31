use crate::media::DecodedMedia;
use anyhow::{Context, Result, ensure};
use image::{Rgba, RgbaImage};
use openh264::{
    decoder::{Decoder, DecoderConfig, Flush},
    formats::YUVSource,
};
use std::{io::Cursor, time::Duration};

/// Convert H.264 access units from AVCC length prefixes to Annex B.
fn annex_b(mut payload: &[u8], length_size: usize, out: &mut Vec<u8>) -> Result<()> {
    while !payload.is_empty() {
        let prefix = payload
            .get(..length_size)
            .context("Некорректный заголовок H.264")?;
        let length = prefix
            .iter()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b));
        payload = &payload[length_size..];
        let unit = payload
            .get(..length)
            .context("Некорректная длина блока H.264")?;
        ensure!(!unit.is_empty(), "Пустой блок H.264");
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
        payload = &payload[length..];
    }
    Ok(())
}
fn scaled(frame: &impl YUVSource, side: u32) -> Result<RgbaImage> {
    let (w, h) = frame.dimensions();
    ensure!(
        w > 0 && h > 0 && w <= 4096 && h <= 4096,
        "Некорректный размер кадра H.264"
    );
    let scale = (side as f32 / (w.max(h) as f32)).min(1.);
    let (width, height) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    let (sy, su, sv) = frame.strides();
    Ok(RgbaImage::from_fn(width, height, |x, y| {
        let x = x as usize * w / width as usize;
        let y = y as usize * h / height as usize;
        let l = (i32::from(frame.y()[y * sy + x]) - 16).max(0) * 298;
        let u = i32::from(frame.u()[(y / 2) * su + x / 2]) - 128;
        let v = i32::from(frame.v()[(y / 2) * sv + x / 2]) - 128;
        let byte = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
        Rgba([
            byte(l + 409 * v),
            byte(l - 100 * u - 208 * v),
            byte(l + 516 * u),
            255,
        ])
    }))
}

#[path="stickers_video/edit.rs"]
pub(crate) mod edit;

pub fn decode(bytes:&[u8],side:u32)->Result<DecodedMedia>{
    preview(bytes,side,12*1024*1024,18.)
}

pub(super) fn preview(bytes:&[u8],side:u32,bytes_limit:usize,fps:f64)->Result<DecodedMedia>{
    preview_for(bytes,side,bytes_limit,fps,Usage::Sticker).map(|(media,_)|media)
}

#[derive(Clone, Copy, PartialEq)]
enum Usage {Sticker, Profile}
impl Usage {
    fn seconds(self)->u64{if self==Self::Profile{180}else{15}}
}
pub(crate) const PROFILE_SOURCE_LIMIT:usize=128*1024*1024;

/// The editing proxy is bounded independently of the size of the original.
/// Only the selected interval is transcoded, from the original bytes.
pub(crate) fn profile_preview(bytes:&[u8])->Result<(DecodedMedia,f64,u64)>{
    let (media,info)=preview_for(bytes,512,80*1024*1024,24.,Usage::Profile)?;
    ensure!(media.width.max(media.height)<=10*media.width.min(media.height),"Проверьте пропорции видео.");
    let seconds=media.duration.as_secs_f64();
    let fps=(f64::from(info.samples)/seconds).min(30.);
    Ok((media,fps,(8. * info.bytes as f64 / seconds) as u64))
}

struct VideoStats { samples: u32, bytes: usize }

fn preview_for(bytes:&[u8],side:u32,bytes_limit:usize,fps:f64,usage:Usage)->Result<(DecodedMedia,VideoStats)>{
    let side=side.clamp(1,4096);
    let mut images=Vec::new();
    let pixel_limit=(bytes_limit/(4*side as usize*side as usize)).max(1);
    let (width,height,duration,stats)=visit(bytes,usage,|index,total,span,start,_,frame|{
        let budget=pixel_limit.min((span.as_secs_f64()*fps).ceil() as usize).max(1);
        if images.is_empty() || (images.len()<budget && index%total.div_ceil(budget)==0){
            images.push((start,scaled(frame,side)?));
        }
        Ok(())
    })?;
    ensure!(!images.is_empty(),"Нет доступных кадров видео.");
    let deadlines=images.iter().skip(1).map(|(at,_)|*at).chain([duration]).collect();
    Ok((DecodedMedia{duration,deadlines,frames:images.into_iter().map(|(_,frame)|frame).collect(),width,height},stats))
}

/// Obtain presentation order before invoking the editor. Only the compressed
/// samples are retained, so exporting never allocates a full-resolution filmstrip.
fn visit(bytes:&[u8],usage:Usage,mut frame:impl FnMut(usize,usize,Duration,Duration,Duration,
    &openh264::decoder::DecodedYUV<'_>)->Result<()>)->Result<(u32,u32,Duration,VideoStats)>{
    match usage{
        Usage::Sticker=>ensure!(bytes.len() <= 12 * 1024 * 1024, "GIF слишком велик"),
        Usage::Profile=>ensure!(bytes.len()<=PROFILE_SOURCE_LIMIT,"Видео больше 128 МБ."),
    }
    let mut mp4 = mp4::Mp4Reader::read_header(Cursor::new(bytes), bytes.len() as u64)?;
    let track = mp4
        .tracks()
        .values()
        .find(|t| matches!(t.media_type(), Ok(mp4::MediaType::H264)))
        .context("Нет видеодорожки H.264")?;
    let n = track.sample_count();
    let (width, height) = (u32::from(track.width()), u32::from(track.height()));
    ensure!(
        n > 0
            && n <= if usage==Usage::Profile{14_400}else{900}
            && track.timescale() > 0
            && width > 0
            && height > 0
            && width <= 4096
            && height <= 4096,
        "Формат GIF не поддерживается"
    );
    let duration = Duration::try_from_secs_f64(
        track.trak.mdia.mdhd.duration as f64 / f64::from(track.timescale())
    ).context("Некорректная длительность видео")?;
    ensure!(
        duration > Duration::ZERO && duration <= Duration::from_secs(usage.seconds()),
        "Слишком длинная анимация"
    );
    let clock = track.timescale();
    let track_id = track.track_id();
    let stbl = &track.trak.mdia.minf.stbl;
    ensure!(
        stbl.stsz.sample_size as usize <= bytes.len()
            && stbl
                .stsz
                .sample_sizes
                .iter()
                .all(|s| *s as usize <= bytes.len()),
        "Слишком большой блок H.264"
    );
    let avcc = &stbl
        .stsd
        .avc1
        .as_ref()
        .context("Отсутствует описание кодека")?
        .avcc;
    let length_size = usize::from(avcc.length_size_minus_one) + 1;
    ensure!((1..=4).contains(&length_size), "Некорректная длина NAL");
    let mut units = Vec::new();
    for unit in avcc
        .sequence_parameter_sets
        .iter()
        .chain(&avcc.picture_parameter_sets)
    {
        units.extend_from_slice(&[0, 0, 0, 1]);
        units.extend_from_slice(&unit.bytes);
    }
    let mut timings=Vec::with_capacity(n as usize);
    let mut samples=Vec::with_capacity(n as usize);
    let mut remaining=bytes.len();
    for ordinal in 1..=n {
        let sample = mp4
            .read_sample(track_id, ordinal)?
            .context("Отсутствуют данные кадра")?;
        let start = i64::try_from(sample.start_time)?
            .checked_add(i64::from(sample.rendering_offset))
            .context("Некорректная временная метка")?;
        timings.push((start, sample.duration));
        remaining=remaining.checked_sub(sample.bytes.len()).context("Некорректный объём выборок MP4")?;
        samples.push(sample.bytes);
    }
    timings.sort_by_key(|t| t.0);
    let first = timings[0].0;
    let (last, span) = *timings.last().unwrap();
    let last = last
        .checked_add(i64::from(span))
        .context("Некорректная длительность")?;
    let time = |t: i64| {
        Duration::from_secs_f64((t.saturating_sub(first).max(0) as f64) / f64::from(clock))
    };
    // Composition offsets can move B-frames past the stream's declared end.
    // FFmpeg uses the sample durations (stts) for the video editor timeline.
    let duration = if usage == Usage::Profile {
        let ticks: u64 = timings.iter().map(|row| u64::from(row.1)).sum();
        Duration::from_secs_f64(ticks as f64 / f64::from(clock))
    } else {
        time(last)
    };
    ensure!(
        duration > Duration::ZERO && duration <= Duration::from_secs(usage.seconds()+1),
        "Некорректное время GIF"
    );
    let mut decoder = Decoder::with_api_config(
        openh264::OpenH264API::from_source(),
        DecoderConfig::new().flush_after_decode(Flush::NoFlush),
    )?;
    let mut index=0;
    let mut accept=|decoded:&openh264::decoder::DecodedYUV<'_>|->Result<()>{
        let start=time(timings.get(index).context("Лишний кадр MP4")?.0);
        let end=timings.get(index+1).map_or(duration,|row|time(row.0));
        if start < end.min(duration) {
            frame(index,timings.len(),duration,start,end.min(duration),decoded)?;
        }
        index+=1;
        Ok(())
    };
    for bytes in samples{
        annex_b(&bytes,length_size,&mut units)?;
        if let Some(decoded)=decoder.decode(&units)?{accept(&decoded)?;}
        units.clear();
    }
    for decoded in decoder.flush_remaining()?{accept(&decoded)?;}
    ensure!(index==timings.len(),"Неполная последовательность кадров");
    Ok((width,height,duration,VideoStats{
        // Zero-length priming samples do not contribute a frame to the nominal cadence.
        samples:timings.iter().filter(|row|row.1!=0).count() as u32,
        bytes:bytes.len()-remaining,
    }))
}
#[test]
fn decodes_timed_h264_gallery_frames_from_memory() {
    let decoded = decode(include_bytes!("../ui/stories/test-h264.mp4"), 160).unwrap();
    assert!(decoded.frames.len() > 5);
    assert!(decoded.deadlines.windows(2).all(|f| f[0] < f[1]));
    assert_ne!(
        decoded.frames[0].get_pixel(0, 0),
        decoded.frames.last().unwrap().get_pixel(0, 0)
    );
}
