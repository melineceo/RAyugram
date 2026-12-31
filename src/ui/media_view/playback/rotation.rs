//! The MFPlay surface has no rotation transform. For a rotated view, decode video
//! frames separately and draw them with egui. MFPlay remains the clock and audio.
use std::{os::windows::ffi::OsStrExt, sync::mpsc, thread};

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_UNEXPECTED},
        Media::MediaFoundation::*,
        System::{
            Com::{
                COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
                StructuredStorage::PROPVARIANT,
            },
            Variant::VT_I8,
        },
    },
    core::{GUID, PCWSTR, Result},
};

use crate::telegram::media_view::PlaybackSource;

pub(in crate::ui) struct Frames {
    request: mpsc::SyncSender<i64>,
    result: mpsc::Receiver<Result<ColorImage>>,
    last_requested: Option<i64>,
    texture: Option<TextureHandle>,
    // Story overlays offer "Copy frame" for the displayed frame only.
    // Keep the same allocation as the texture upload, not a second decode.
    snapshot: Option<std::sync::Arc<ColorImage>>,
    retain_snapshot: bool,
}

impl Frames {
    pub(in crate::ui) fn start(
        file: PlaybackSource,
        context: egui::Context,
    ) -> std::io::Result<Self> {
        Self::start_scaled(file, context, usize::MAX)
    }

    // Compositing hover controls over the native PiP surface only needs
    // a texture at the size of that panel. Keep full pixels for copy/rotate.
    pub(in crate::ui::media_view) fn start_scaled(
        file: PlaybackSource,
        context: egui::Context,
        limit: usize,
    ) -> std::io::Result<Self> {
        let (request, commands) = mpsc::sync_channel(1);
        let (frames, result) = mpsc::sync_channel(2);
        thread::Builder::new()
            .name("media-view-rotation".into())
            .spawn(move || {
                let work = decode_scaled(file, commands, &frames, &context, limit.max(1));
                if let Err(error) = work {
                    let _ = frames.try_send(Err(error));
                    context.request_repaint();
                }
            })?;
        Ok(Self {
            request,
            result,
            last_requested: None,
            texture: None,
            snapshot: None,
            retain_snapshot: false,
        })
    }

    pub(in crate::ui) fn retain_snapshot(&mut self, allowed: bool) {
        self.retain_snapshot = allowed;
        if !allowed {
            self.snapshot = None;
        }
    }
    pub(in crate::ui) fn snapshot(&self) -> Option<&ColorImage> {
        self.snapshot.as_deref()
    }

    pub(in crate::ui) fn update(&mut self, context: &egui::Context, position: f32) -> Result<()> {
        let position = (f64::from(position.max(0.)) * 10_000_000.) as i64;
        if self
            .last_requested
            .is_none_or(|last| last.abs_diff(position) >= 160_000)
            && self.request.try_send(position).is_ok()
        {
            self.last_requested = Some(position);
        }
        let mut latest = None;
        loop {
            match self.result.try_recv() {
                Ok(frame) => latest = Some(frame?),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(windows::core::Error::new(
                        E_FAIL,
                        "Прервано декодирование видео",
                    ));
                }
            }
        }
        if let Some(image) = latest {
            let image = std::sync::Arc::new(image);
            if self.retain_snapshot {
                self.snapshot = Some(image.clone());
            }
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(context.load_texture("rotated-video", image, TextureOptions::LINEAR));
            }
            context.request_repaint();
        }
        Ok(())
    }

    pub(in crate::ui) fn handle(&self) -> Option<&TextureHandle> {
        self.texture.as_ref()
    }

    pub(super) fn texture(&self) -> Option<egui::TextureId> {
        self.texture.as_ref().map(TextureHandle::id)
    }
}

struct Foundation;

impl Foundation {
    fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self)
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub(super) fn decode_frames(
    source: PlaybackSource,
    requests: mpsc::Receiver<i64>,
    frames: &mpsc::SyncSender<Result<ColorImage>>,
    context: &egui::Context,
) -> Result<()> {
    decode_scaled(source, requests, frames, context, usize::MAX)
}

fn decode_scaled(
    source: PlaybackSource,
    requests: mpsc::Receiver<i64>,
    frames: &mpsc::SyncSender<Result<ColorImage>>,
    context: &egui::Context,
    limit: usize,
) -> Result<()> {
    let _foundation = Foundation::start()?;
    let path: Vec<u16> = match &source {
        PlaybackSource::File(file) => file.0.as_os_str().encode_wide().chain([0]).collect(),
        PlaybackSource::Stream(stream) => stream.url.encode_utf16().chain([0]).collect(),
    };
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.ok_or(E_UNEXPECTED)?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(PCWSTR(path.as_ptr()), &attributes)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        let output = MFCreateMediaType()?;
        output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(VIDEO, None, &output)?;
        let mut last_frame = None;
        let mut previous = None;
        let mut at_end = false;
        while let Ok(target) = requests.recv() {
            // A sample may be ahead of the requested timestamp, especially
            // for low-frame-rate notes. Only a backward jump in the *clock*
            // requires rewinding. Don't touch the reader again past EOS.
            let backwards = previous
                .replace(target)
                .is_some_and(|last: i64| target < last - 160_000);
            if at_end && !backwards {
                continue;
            }
            let seek = backwards
                || last_frame.map_or(target > 30_000_000, |last: i64| target > last + 10_000_000);
            if seek {
                let mut position = PROPVARIANT::default();
                let value = &mut *position.Anonymous.Anonymous;
                value.vt = VT_I8;
                value.Anonymous.hVal = (target - 10_000_000).max(0);
                reader.SetCurrentPosition(&GUID::zeroed(), &position)?;
                last_frame = None;
                at_end = false;
            }
            if last_frame.is_some_and(|last| target <= last) {
                continue;
            }
            let mut candidate = None;
            loop {
                let mut sample = None;
                let mut flags = 0;
                let mut timestamp = 0;
                if let Err(error) = reader.ReadSample(
                    VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                ) {
                    // Some decoders return an end-of-stream error on the
                    // read following the last valid sample, instead of a flag.
                    if (candidate.is_some() || last_frame.is_some())
                        && error.code() == MF_E_END_OF_STREAM
                    {
                        at_end = true;
                        break;
                    }
                    return Err(error);
                }
                at_end = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
                if let Some(sample) = sample {
                    candidate = Some((timestamp, sample));
                    if timestamp + 175_000 >= target {
                        break;
                    }
                }
                if at_end {
                    break;
                }
            }
            if let Some((timestamp, sample)) = candidate {
                let image = copy_frame(&reader, &sample, limit)?;
                if frames.send(Ok(image)).is_err() {
                    break;
                }
                context.request_repaint();
                last_frame = Some(timestamp);
            } else if last_frame.is_none() {
                return Err(windows::core::Error::new(
                    E_FAIL,
                    "Декодер не вернул кадр видеосообщения",
                ));
            }
        }
    }
    Ok(())
}

unsafe fn copy_frame(
    reader: &IMFSourceReader,
    sample: &IMFSample,
    limit: usize,
) -> Result<ColorImage> {
    unsafe {
        let format = reader.GetCurrentMediaType(VIDEO)?;
        let dimensions = format.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (width, height) = ((dimensions >> 32) as usize, dimensions as u32 as usize);
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(E_FAIL.into());
        }
        // RGB32 from Source Reader is BGRX. The stride can run bottom-up.
        let stride = format
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map_or(-((width * 4) as i32), |value| value as i32);
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut bytes = std::ptr::null_mut();
        let mut length = 0;
        buffer.Lock(&mut bytes, None, Some(&mut length))?;
        let stride_abs = stride.unsigned_abs() as usize;
        let image = if !bytes.is_null()
            && stride_abs >= width * 4
            && stride_abs * (height - 1) + width * 4 <= length as usize
        {
            let bytes = std::slice::from_raw_parts(bytes, length as usize);
            let step = width.max(height).div_ceil(limit);
            let w = width.div_ceil(step);
            let h = height.div_ceil(step);
            let mut pixels = Vec::with_capacity(w * h);
            for row in (0..height).step_by(step) {
                let offset = stride_abs * if stride < 0 { height - 1 - row } else { row };
                let line = &bytes[offset..offset + width * 4];
                if step == 1 {
                    pixels.extend(
                        line.chunks_exact(4)
                            .map(|pixel| Color32::from_rgb(pixel[2], pixel[1], pixel[0])),
                    );
                } else {
                    pixels.extend(
                        line.chunks(4 * step)
                            .map(|pixel| Color32::from_rgb(pixel[2], pixel[1], pixel[0])),
                    );
                }
            }
            Ok(ColorImage::new([w, h], pixels))
        } else {
            Err(E_FAIL.into())
        };
        buffer.Unlock()?;
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_end_reuses_the_last_frame_and_allows_a_rewind() {
        let path = std::env::temp_dir().join(format!("rayugram-rewind-{}.mp4", std::process::id()));
        std::fs::write(&path, include_bytes!("../../stories/test-h264-aac.mp4")).unwrap();
        let source = PlaybackSource::File(std::sync::Arc::new(
            crate::telegram::stories::VideoFile(path.clone()),
        ));
        let (send, positions) = mpsc::channel();
        let (frames, output) = mpsc::sync_channel(96);
        for i in (0..61).chain(0..4) {
            send.send(i * 330_000).unwrap();
        }
        drop(send);
        decode_frames(source, positions, &frames, &egui::Context::default()).unwrap();
        let frames = output.try_iter().collect::<Result<Vec<_>>>().unwrap();
        assert!(frames.len() > 4 && frames.len() < 50);
        assert_eq!(frames[0].size, frames.last().unwrap().size);
        assert!(!path.exists());
    }

    #[test]
    fn pip_overlay_bounds_the_texture_of_the_decoded_frame() {
        let path =
            std::env::temp_dir().join(format!("rayugram-pip-frame-{}.mp4", std::process::id()));
        std::fs::write(&path, include_bytes!("../../stories/test-h264-aac.mp4")).unwrap();
        let file = PlaybackSource::File(std::sync::Arc::new(crate::telegram::stories::VideoFile(
            path.clone(),
        )));
        let (tx, rx) = mpsc::channel();
        tx.send(4_000_000).unwrap();
        drop(tx);
        let (output, result) = mpsc::sync_channel(1);
        decode_scaled(file, rx, &output, &egui::Context::default(), 32).unwrap();
        let image = result.recv().unwrap().unwrap();
        assert!(image.size.into_iter().all(|v| v > 0 && v <= 32));
        assert_eq!(image.pixels.len(), image.size[0] * image.size[1]);
        assert!(!path.exists());
    }

    #[test]
    fn rotated_view_decodes_frame_at_playback_position() {
        let path =
            std::env::temp_dir().join(format!("rayugram-rotation-{}.mp4", std::process::id()));
        std::fs::write(&path, include_bytes!("../../stories/test-h264-aac.mp4")).unwrap();
        let source = PlaybackSource::File(std::sync::Arc::new(
            crate::telegram::stories::VideoFile(path.clone()),
        ));
        let (request, positions) = mpsc::channel();
        let (output, result) = mpsc::sync_channel(2);
        request.send(7_500_000).unwrap();
        drop(request);
        decode_frames(source, positions, &output, &egui::Context::default()).unwrap();
        let frame = result.try_recv().unwrap().unwrap();
        assert!(frame.size[0] > 0 && frame.size[1] > 0);
        assert_eq!(frame.pixels.len(), frame.size[0] * frame.size[1]);
        assert!(!path.exists());
    }
}
