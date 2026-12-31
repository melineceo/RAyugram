//! Camera frames and microphone use the same clock (captured audio duration).
//! Encode on a worker only after the user has confirmed the target.
use super::{
    camera::{MediaFoundation, Preview},
    voice::Recording,
};
use anyhow::{Context, Result, ensure};
use eframe::egui;
use image::codecs::jpeg::JpegEncoder;
use windows::{
    Win32::Media::MediaFoundation::*,
    core::{GUID, HSTRING},
};
const SIDE: usize = 384;
const FPS: usize = 15;
const RATE: usize = 48000;
const TICKS: usize = 10_000_000;

pub struct Camera {
    source: Preview,
    texture: Option<egui::TextureHandle>,
    frames: Vec<(usize, Vec<u8>)>,
}
impl Camera {
    pub fn open(device: Option<String>, ctx: &egui::Context) -> Result<Self> {
        Ok(Self {
            source: Preview::try_start(device, ctx.clone())?.context("Камера уже используется")?,
            frames: vec![],
            texture: None,
        })
    }
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        seconds: f64,
    ) -> Result<Option<egui::TextureHandle>> {
        let index = (seconds * FPS as f64) as usize;
        if let Some(frame) = self.source.take_frame() {
            let frame = frame.map_err(anyhow::Error::msg)?;
            let square = crop(&frame);
            if self.frames.last().is_none_or(|(last, _)| index > *last) {
                let mut jpeg = Vec::new();
                JpegEncoder::new_with_quality(&mut jpeg, 86).encode(
                    &square,
                    SIDE as u32,
                    SIDE as u32,
                    image::ExtendedColorType::Rgb8,
                )?;
                self.frames.push((index, jpeg));
            }
            let image = egui::ColorImage::from_rgb([SIDE, SIDE], &square);
            if let Some(t) = self.texture.as_mut() {
                t.set(image, Default::default())
            } else {
                self.texture = Some(ctx.load_texture("round-preview", image, Default::default()));
            }
        }
        Ok(self.texture.clone())
    }
    pub fn finish(self, audio: Recording) -> Result<Video> {
        ensure!(self.frames.len() >= 2, "Камера ещё не готова");
        Ok(Video {
            frames: self.frames,
            audio,
        })
    }
}
pub struct Video {
    frames: Vec<(usize, Vec<u8>)>,
    audio: Recording,
}
#[cfg(test)]
pub(crate) fn empty_recording_for_confirmation() -> Video {
    Video {
        frames: Vec::new(),
        audio: Recording {
            samples: Vec::new(),
            rate: 48000,
        },
    }
}

fn crop(frame: &egui::ColorImage) -> Vec<u8> {
    let [w, h] = frame.size;
    let s = w.min(h);
    let mut rgb = Vec::with_capacity(SIDE * SIDE * 3);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let c = frame[((w - s) / 2 + x * s / SIDE, (h - s) / 2 + y * s / SIDE)];
            rgb.extend_from_slice(&[c.r(), c.g(), c.b()]);
        }
    }
    rgb
}
fn nv12(jpeg: &[u8]) -> Result<Vec<u8>> {
    let rgb = image::load_from_memory(jpeg)?.into_rgb8();
    ensure!(
        rgb.dimensions() == (SIDE as u32, SIDE as u32),
        "Неверный размер кадра"
    );
    let mut buf = vec![0; SIDE * SIDE * 3 / 2];
    for (i, pixel) in rgb.pixels().enumerate() {
        let [r, g, b] = pixel.0.map(i32::from);
        buf[i] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
        if i % 2 == 0 && (i / SIDE) % 2 == 0 {
            let uv = SIDE * SIDE + (i / SIDE / 2) * SIDE + i % SIDE;
            buf[uv] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
            buf[uv + 1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
        }
    }
    Ok(buf)
}
fn format(video: bool, output: bool) -> Result<IMFMediaType> {
    let (kind, codec): (_, GUID) = match (video, output) {
        (true, true) => (MFMediaType_Video, MFVideoFormat_H264),
        (true, false) => (MFMediaType_Video, MFVideoFormat_NV12),
        (false, true) => (MFMediaType_Audio, MFAudioFormat_AAC),
        (false, false) => (MFMediaType_Audio, MFAudioFormat_PCM),
    };
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &kind)?;
        t.SetGUID(&MF_MT_SUBTYPE, &codec)?;
        if video {
            t.SetUINT64(&MF_MT_FRAME_SIZE, ((SIDE as u64) << 32) | SIDE as u64)?;
            t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            if output {
                t.SetUINT32(&MF_MT_AVG_BITRATE, 800_000)?;
            }
        } else {
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(
                &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                if output { 12000 } else { (RATE * 2) as u32 },
            )?;
            if !output {
                t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            }
        }
        Ok(t)
    }
}
fn write(writer: &IMFSinkWriter, id: u32, data: &[u8], start: usize, end: usize) -> Result<()> {
    unsafe {
        let len = u32::try_from(data.len())?;
        let buffer = MFCreateMemoryBuffer(len)?;
        let mut ptr = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        // Lock exposes the entire fresh buffer until Unlock.
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(len)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(start as i64)?;
        sample.SetSampleDuration((end - start) as i64)?;
        writer.WriteSample(id, &sample)?;
    }
    Ok(())
}
struct Temporary(std::path::PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
impl Video {
    pub fn encode(self) -> Result<(Vec<u8>, f64)> {
        let _mf = MediaFoundation::enter()?;
        let temp = Temporary(std::env::temp_dir().join(format!("{}.mp4", uuid::Uuid::new_v4())));
        let (writer, video, audio) = unsafe {
            let w = MFCreateSinkWriterFromURL(&HSTRING::from(temp.0.as_os_str()), None, None)?;
            let v = w.AddStream(&format(true, true)?)?;
            let a = w.AddStream(&format(false, true)?)?;
            w.SetInputMediaType(v, &format(true, false)?, None)?;
            w.SetInputMediaType(a, &format(false, false)?, None)?;
            w.BeginWriting()?;
            (w, v, a)
        };
        let pcm = super::voice::resample(&self.audio.samples, self.audio.rate, RATE);
        let pcm = &pcm[..pcm.len().min(RATE * 60)];
        ensure!(
            pcm.len() >= RATE / 2 && !self.frames.is_empty(),
            "Слишком короткое видеосообщение"
        );
        let mut current = 0;
        let mut frame = nv12(&self.frames[0].1)?;
        for (i, chunk) in pcm.chunks(RATE / FPS).enumerate() {
            while current + 1 < self.frames.len() && self.frames[current + 1].0 <= i {
                current += 1;
                frame = nv12(&self.frames[current].1)?;
            }
            let t = i * TICKS / FPS;
            let end = (i * RATE / FPS + chunk.len()) * TICKS / RATE;
            write(&writer, video, &frame, t, end)?;
            write(
                &writer,
                audio,
                &chunk
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect::<Vec<_>>(),
                t,
                end,
            )?;
        }
        unsafe {
            writer.Finalize()?;
        }
        drop(writer);
        Ok((std::fs::read(&temp.0)?, pcm.len() as f64 / RATE as f64))
    }
}
#[test]
fn synthetic_round_video_has_real_audio_and_video() {
    let mut jpeg = vec![];
    JpegEncoder::new(&mut jpeg)
        .encode(
            &vec![128; SIDE * SIDE * 3],
            SIDE as u32,
            SIDE as u32,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    let v = Video {
        frames: vec![(0, jpeg)],
        audio: Recording {
            rate: RATE,
            samples: vec![0; RATE],
        },
    };
    let (bytes, duration) = v.encode().unwrap();
    assert_eq!(duration, 1.);
    for atom in [b"ftyp", b"moov", b"mdat", b"avc1", b"mp4a"] {
        assert!(bytes.windows(4).any(|s| s == atom));
    }
}
