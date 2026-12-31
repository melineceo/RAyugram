use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use eframe::egui;
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    },
    core::{GUID, PWSTR},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub id: String,
    pub name: String,
}

pub(super) struct MediaFoundation;

impl MediaFoundation {
    pub(super) fn enter() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error.into());
            }
        }
        Ok(Self)
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn devices() -> Result<Vec<(Camera, IMFActivate)>> {
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attrs = attributes.context("Не удалось обнаружить камеры")?;
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let mut array = std::ptr::null_mut();
        let mut len = 0;
        MFEnumDeviceSources(&attrs, &mut array, &mut len)?;
        if array.is_null() {
            return Ok(Vec::new());
        }
        let mut items = Vec::with_capacity(len as usize);
        for item in std::slice::from_raw_parts_mut(array, len as usize) {
            if let Some(item) = item.take()
                && let Ok(id) = device_string(
                    &item,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
            {
                let name = device_string(&item, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                    .unwrap_or_else(|_| id.clone());
                items.push((Camera { id, name }, item));
            }
        }
        CoTaskMemFree(Some(array.cast()));
        Ok(items)
    }
}

fn device_string(item: &IMFAttributes, key: &GUID) -> Result<String> {
    unsafe {
        let mut chars = PWSTR::null();
        let mut len = 0;
        item.GetAllocatedString(key, &mut chars, &mut len)?;
        let value = if chars.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(chars.0, len as usize))
        };
        CoTaskMemFree(Some(chars.0.cast()));
        Ok(value)
    }
}

pub fn list() -> Result<Vec<Camera>> {
    let _media = MediaFoundation::enter()?;
    Ok(devices()?.into_iter().map(|(camera, _)| camera).collect())
}

static PREVIEW_ACTIVE: AtomicBool = AtomicBool::new(false);

type PreviewFrame = Result<egui::ColorImage, String>;

pub struct Preview {
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<PreviewFrame>>>,
}

impl Preview {
    pub fn try_start(camera: Option<String>, ctx: egui::Context) -> Result<Option<Self>> {
        if PREVIEW_ACTIVE.swap(true, Ordering::AcqRel) {
            return Ok(None);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let latest = Arc::new(Mutex::new(None));
        let latest_worker = Arc::clone(&latest);
        let worker = std::thread::Builder::new()
            .name("rayugram-camera".into())
            .spawn(move || {
                struct Reset;
                impl Drop for Reset {
                    fn drop(&mut self) {
                        PREVIEW_ACTIVE.store(false, Ordering::Release);
                    }
                }
                let reset = Reset;
                let publish = |frame| {
                    if let Ok(mut latest) = latest_worker.lock() {
                        *latest = Some(frame);
                        ctx.request_repaint();
                    }
                };
                if let Err(error) = capture(camera, &stop_worker, |frame| {
                    publish(Ok(frame));
                }) {
                    publish(Err(format!("{error:#}")));
                }
                drop(reset);
                ctx.request_repaint();
            });
        if let Err(error) = worker {
            PREVIEW_ACTIVE.store(false, Ordering::Release);
            return Err(error.into());
        }
        Ok(Some(Self { stop, latest }))
    }

    pub fn take_frame(&self) -> Option<PreviewFrame> {
        self.latest.lock().ok()?.take()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn capture(
    camera: Option<String>,
    stop: &AtomicBool,
    mut publish: impl FnMut(egui::ColorImage),
) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let _media = MediaFoundation::enter()?;
    let devices = devices()?;
    let (_, activate) = devices
        .iter()
        .find(|(item, _)| camera.as_ref() == Some(&item.id))
        .or_else(|| devices.first())
        .context("Камера недоступна")?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    unsafe {
        let source = activate.ActivateObject::<IMFMediaSource>()?;
        let result = read_preview(&source, stop, &mut publish);
        let _ = source.Shutdown();
        let _ = activate.ShutdownObject();
        result
    }
}

fn read_preview(
    source: &IMFMediaSource,
    stop: &AtomicBool,
    publish: &mut impl FnMut(egui::ColorImage),
) -> Result<()> {
    const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.context("Не удалось создать предпросмотр")?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(source, &attrs)?;
        let mut best = None;
        for index in 0..128 {
            let Ok(native) = reader.GetNativeMediaType(STREAM, index) else {
                break;
            };
            let Ok(size) = native.GetUINT64(&MF_MT_FRAME_SIZE) else {
                continue;
            };
            let (w, h) = ((size >> 32) as u32, size as u32);
            if w == 0 || h == 0 || w > 1920 || h > 1080 {
                continue;
            }
            let aspect_error = (w * 9).abs_diff(h * 16) * 100 / (h * 16);
            let score = (aspect_error, w.abs_diff(640) + h.abs_diff(360));
            if best.as_ref().is_none_or(|(previous, _)| score < *previous) {
                best = Some((score, native));
            }
        }
        let (_, native) = best.context("Камера не поддерживает разрешение предпросмотра")?;
        reader.SetCurrentMediaType(STREAM, None, &native)?;
        let rgb = MFCreateMediaType()?;
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(STREAM, None, &rgb)?;
        let mut last: Option<Instant> = None;
        while !stop.load(Ordering::Acquire) {
            let mut flags = 0;
            let mut sample = None;
            reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                bail!("Сигнал камеры прерван");
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            if let Some(sample) = sample
                && last.is_none_or(|time| time.elapsed() >= Duration::from_millis(60))
            {
                let media_type = reader.GetCurrentMediaType(STREAM)?;
                let size = media_type.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (w, h) = ((size >> 32) as usize, size as u32 as usize);
                let stride = media_type
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map_or((w * 4) as i32, |s| s as i32);
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let frame = if data.is_null() {
                    None
                } else {
                    convert(std::slice::from_raw_parts(data, len as usize), w, h, stride)
                };
                buffer.Unlock()?;
                publish(frame.context("Камера вернула повреждённый кадр")?);
                last = Some(Instant::now());
            }
        }
        Ok(())
    }
}

fn convert(bytes: &[u8], width: usize, height: usize, stride: i32) -> Option<egui::ColorImage> {
    let step = stride.unsigned_abs() as usize;
    if width == 0
        || height == 0
        || width > 1920
        || height > 1080
        || step < width * 4
        || step.checked_mul(height)? > bytes.len()
    {
        return None;
    }
    let mut image = egui::ColorImage::filled([width, height], egui::Color32::BLACK);
    for y in 0..height {
        let offset = (if stride < 0 { height - 1 - y } else { y }) * step;
        for (pixel, bgra) in image.pixels[y * width..(y + 1) * width]
            .iter_mut()
            .zip(bytes[offset..offset + width * 4].chunks_exact(4))
        {
            *pixel = egui::Color32::from_rgb(bgra[2], bgra[1], bgra[0]);
        }
    }
    Some(image)
}

#[test]
#[ignore = "uses a live camera; run explicitly on a machine with a camera"]
fn camera_preview_reopens_after_drop_without_recording() {
    let ctx = egui::Context::default();
    assert!(!list().unwrap().is_empty());
    for _ in 0..2 {
        let preview = Preview::try_start(None, ctx.clone())
            .unwrap()
            .expect("camera busy");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut count = 0;
        while count < 2 {
            assert!(Instant::now() < deadline, "no camera frames");
            if let Some(result) = preview.take_frame() {
                let frame = result.expect("camera preview failed");
                assert!(frame.width() > 0 && frame.height() > 0);
                assert_eq!(frame.pixels.len(), frame.width() * frame.height());
                count += 1;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        drop(preview);
        let deadline = Instant::now() + Duration::from_secs(5);
        while PREVIEW_ACTIVE.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline, "camera was not released");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn camera_frame_handles_padding_orientation_and_truncation() {
    let bytes = [
        0, 0, 255, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255,
    ];
    assert_eq!(
        convert(&bytes, 1, 2, -8).unwrap().pixels,
        [egui::Color32::BLUE, egui::Color32::RED]
    );
    assert!(convert(&bytes[..10], 1, 2, 8).is_none());
}
