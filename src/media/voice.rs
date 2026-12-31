use std::{
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use anyhow::{Context, Result, ensure};
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use ogg::{PacketReader, PacketWriteEndInfo, PacketWriter};
use opura::{
    celt::{FrameSize, input::InputRate},
    decoder::OpusDecoder,
    encoder::{EncodeOptions, OpusEncoder},
    silk::{decoder::PcmChannels, resampler::OutputRate},
};

pub(crate) mod noise;
mod tempo;

pub const RATE: usize = 48_000;
const FRAME: usize = RATE / 50;
pub const MAX_SECONDS: usize = 20 * 60;
pub const MAX_REMOTE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct AudioDevice {
    pub name: String,
    pub occurrence: usize,
}

fn named_devices(input: bool) -> Result<Vec<(AudioDevice, Device)>> {
    let host = cpal::default_host();
    let devices: Vec<_> = if input {
        host.input_devices()?.collect()
    } else {
        host.output_devices()?.collect()
    };
    let mut counts = std::collections::HashMap::<String, usize>::new();
    Ok(devices
        .into_iter()
        .filter_map(|device| {
            let name = device.name().ok()?;
            let count = counts.entry(name.clone()).or_default();
            let id = AudioDevice {
                name,
                occurrence: *count,
            };
            *count += 1;
            Some((id, device))
        })
        .collect())
}

pub fn devices(input: bool) -> Result<Vec<AudioDevice>> {
    Ok(named_devices(input)?
        .into_iter()
        .map(|(id, _)| id)
        .collect())
}

fn resolve(input: bool, preferred: Option<&AudioDevice>) -> Option<Device> {
    if let Some(id) = preferred
        && let Ok(devices) = named_devices(input)
        && let Some((_, device)) = devices.into_iter().find(|(entry, _)| entry == id)
    {
        return Some(device);
    }
    let host = cpal::default_host();
    if input {
        host.default_input_device()
    } else {
        host.default_output_device()
    }
}

#[derive(Clone, Debug)]
pub struct Recording {
    pub samples: Vec<i16>,
    pub rate: usize,
}

impl Recording {
    pub fn duration_seconds(&self) -> u64 {
        self.samples.len() as u64 / (self.rate.max(1) as u64)
    }

    pub fn display_waveform(&self) -> Vec<u8> {
        pack_waveform(&self.samples)
    }

    pub fn playback(&self, preferred: Option<&AudioDevice>) -> Result<Playback> {
        Playback::start(resample(&self.samples, self.rate, RATE), preferred)
    }
}

pub struct VoicePacket {
    pub ogg: Vec<u8>,
    pub duration: i32,
    pub waveform: Vec<u8>,
}

pub struct Capture {
    stream: Stream,
    samples: Arc<Mutex<Vec<i16>>>,
    rate: usize,
    failed: Arc<AtomicBool>,
}

impl Capture {
    pub fn start(preferred: Option<&AudioDevice>) -> Result<Self> {
        Self::open(preferred, MAX_SECONDS)
    }

    fn open(preferred: Option<&AudioDevice>, max_seconds: usize) -> Result<Self> {
        let device = resolve(true, preferred).context("Микрофон недоступен")?;
        let supported = device.default_input_config()?;
        let format = supported.sample_format();
        let config = supported.config();
        let rate = config.sample_rate.0 as usize;
        ensure!(
            (8_000..=192_000).contains(&rate) && config.channels > 0,
            "Формат микрофона недоступен"
        );
        let samples = Arc::new(Mutex::new(Vec::new()));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match format {
            SampleFormat::F32 => input::<f32>(&device, &config, &samples, &failed, max_seconds)?,
            SampleFormat::I16 => input::<i16>(&device, &config, &samples, &failed, max_seconds)?,
            SampleFormat::U16 => input::<u16>(&device, &config, &samples, &failed, max_seconds)?,
            SampleFormat::I32 => input::<i32>(&device, &config, &samples, &failed, max_seconds)?,
            _ => anyhow::bail!("Формат микрофона недоступен"),
        };
        stream.play().context("Не удалось начать запись")?;
        Ok(Self {
            stream,
            samples,
            rate,
            failed,
        })
    }

    pub fn duration(&self) -> f64 {
        self.samples
            .lock()
            .map_or(0.0, |samples| samples.len() as f64 / self.rate as f64)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn finish(self) -> Result<Recording> {
        let Self {
            stream,
            samples,
            rate,
            failed,
        } = self;
        drop(stream);
        ensure!(
            !failed.load(Ordering::Relaxed),
            "Запись прервана из-за ошибки микрофона"
        );
        let mut samples = samples
            .lock()
            .map_err(|_| anyhow::anyhow!("Не удалось получить запись"))?;
        ensure!(
            samples.len() >= rate * 3 / 10,
            "Удерживайте кнопку для записи"
        );
        Ok(Recording {
            samples: std::mem::take(&mut samples),
            rate,
        })
    }
}

pub struct InputMeter {
    _stream: Stream,
    peak: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
}

impl InputMeter {
    pub fn start(preferred: Option<&AudioDevice>) -> Result<Self> {
        let device = resolve(true, preferred).context("Микрофон недоступен")?;
        let supported = device.default_input_config()?;
        let config = supported.config();
        let peak = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => meter_stream::<f32>(&device, &config, &peak, &failed)?,
            SampleFormat::I16 => meter_stream::<i16>(&device, &config, &peak, &failed)?,
            SampleFormat::U16 => meter_stream::<u16>(&device, &config, &peak, &failed)?,
            SampleFormat::I32 => meter_stream::<i32>(&device, &config, &peak, &failed)?,
            _ => anyhow::bail!("Формат микрофона недоступен"),
        };
        stream.play().context("Не удалось проверить микрофон")?;
        Ok(Self {
            _stream: stream,
            peak,
            failed,
        })
    }

    pub fn take_level(&self) -> f32 {
        self.peak.swap(0, Ordering::Relaxed) as f32 / 32768.
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

fn meter_stream<T>(
    device: &Device,
    config: &StreamConfig,
    peak: &Arc<AtomicUsize>,
    failed: &Arc<AtomicBool>,
) -> Result<Stream>
where
    T: SizedSample,
    i16: FromSample<T>,
{
    let peak = Arc::clone(peak);
    let failed = Arc::clone(failed);
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _| {
            let level = data
                .iter()
                .map(|sample| sample.to_sample::<i16>().unsigned_abs())
                .max()
                .unwrap_or(0);
            peak.fetch_max(usize::from(level), Ordering::Relaxed);
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )?)
}

fn input<T>(
    device: &Device,
    config: &StreamConfig,
    samples: &Arc<Mutex<Vec<i16>>>,
    failed: &Arc<AtomicBool>,
    max_seconds: usize,
) -> Result<Stream>
where
    T: SizedSample,
    i16: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let max = config.sample_rate.0 as usize * max_seconds;
    let samples = Arc::clone(samples);
    let failed = Arc::clone(failed);
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _| {
            if let Ok(mut samples) = samples.lock() {
                let remaining = max.saturating_sub(samples.len());
                samples.extend(data.chunks_exact(channels).take(remaining).map(|frame| {
                    let sum: i64 = frame
                        .iter()
                        .map(|sample| i64::from(sample.to_sample::<i16>()))
                        .sum();
                    (sum / channels as i64) as i16
                }));
            }
        },
        move |_| {
            failed.store(true, Ordering::Relaxed);
        },
        None,
    )?)
}

pub(crate) fn resample(samples: &[i16], from: usize, to: usize) -> Vec<i16> {
    if from == to {
        return samples.to_vec();
    }
    let count = samples.len() * to / from;
    (0..count)
        .map(|index| {
            let source = index * from;
            let base = source / to;
            let part = (source % to) as i64;
            let a = i64::from(samples[base]);
            let b = i64::from(*samples.get(base + 1).unwrap_or(&samples[base]));
            (a + (b - a) * part / to as i64) as i16
        })
        .collect()
}

pub fn encode(recording: Recording) -> Result<VoicePacket> {
    ensure!(
        (8_000..=192_000).contains(&recording.rate),
        "Некорректная частота записи"
    );
    ensure!(
        (recording.rate * 3 / 10..=recording.rate * MAX_SECONDS).contains(&recording.samples.len()),
        "Недопустимая длительность записи"
    );
    let mut pcm = if recording.rate == RATE {
        recording.samples
    } else {
        resample(&recording.samples, recording.rate, RATE)
    };
    let sample_count = pcm.len();
    let waveform = pack_waveform(&pcm);
    let duration = (sample_count.div_ceil(RATE)) as i32;
    let mut encoder = OpusEncoder::new(InputRate::Khz48, 1)?;
    let preskip = encoder.lookahead_48k() as u16;
    pcm.resize((sample_count + preskip as usize).div_ceil(FRAME) * FRAME, 0);
    let serial = 1;
    let mut writer = PacketWriter::new(Vec::new());
    let mut header = b"OpusHead\x01\x01".to_vec();
    header.extend(preskip.to_le_bytes());
    header.extend((RATE as u32).to_le_bytes());
    header.extend_from_slice(&[0, 0, 0]);
    writer.write_packet(header, serial, PacketWriteEndInfo::EndPage, 0)?;
    let vendor = b"RAyugram";
    let mut tags = b"OpusTags".to_vec();
    tags.extend((vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend(0_u32.to_le_bytes());
    writer.write_packet(tags, serial, PacketWriteEndInfo::EndPage, 0)?;
    let total = pcm.len() / FRAME;
    for (index, frame) in pcm.chunks_exact(FRAME).enumerate() {
        let packet = encoder.encode(
            FrameSize::Ms20,
            frame,
            250,
            EncodeOptions {
                bitrate: 24_000,
                ..Default::default()
            },
        )?;
        let eos = index + 1 == total;
        let end = if eos {
            PacketWriteEndInfo::EndStream
        } else {
            PacketWriteEndInfo::NormalPacket
        };
        let granule = if eos {
            sample_count + preskip as usize
        } else {
            (index + 1) * FRAME
        };
        writer.write_packet(packet.as_bytes().to_vec(), serial, end, granule as u64)?;
    }
    Ok(VoicePacket {
        ogg: writer.into_inner(),
        duration,
        waveform,
    })
}

pub fn decode(bytes: &[u8]) -> Result<Vec<i16>> {
    let mut reader = PacketReader::new(Cursor::new(bytes));
    let head = reader.read_packet_expected()?;
    ensure!(
        head.data.len() >= 19 && head.data.starts_with(b"OpusHead") && head.data[18] == 0,
        "Поддерживаются голосовые Ogg Opus",
    );
    let serial = head.stream_serial();
    let channels = match head.data[9] {
        1 => PcmChannels::Mono,
        2 => PcmChannels::Stereo,
        _ => anyhow::bail!("Формат голосового недоступен"),
    };
    let channel_count = head.data[9] as usize;
    let preskip = u16::from_le_bytes([head.data[10], head.data[11]]) as usize;
    let tags = reader.read_packet_expected()?;
    ensure!(
        tags.stream_serial() == serial && tags.data.starts_with(b"OpusTags"),
        "Повреждённый Ogg Opus"
    );
    let mut decoder = OpusDecoder::new(OutputRate::Khz48, channels)?;
    let mut out = Vec::new();
    let mut frame = vec![0_i16; RATE * 120 / 1000 * channel_count];
    let mut final_granule = None;
    while let Some(packet) = reader.read_packet()? {
        if packet.stream_serial() != serial {
            continue;
        }
        let samples = decoder.decode_into(&packet.data, &mut frame)?;
        let frames = samples / channel_count;
        ensure!(
            out.len() + frames <= RATE * MAX_SECONDS + RATE,
            "Голосовое сообщение слишком длинное"
        );
        out.extend(frame[..samples].chunks_exact(channel_count).map(|pcm| {
            (pcm.iter().map(|sample| i32::from(*sample)).sum::<i32>() / channel_count as i32) as i16
        }));
        if packet.last_in_stream() {
            final_granule = usize::try_from(packet.absgp_page()).ok();
            break;
        }
    }
    if let Some(end) = final_granule {
        out.truncate(end);
    }
    ensure!(out.len() > preskip, "Пустое голосовое сообщение");
    out.drain(..preskip);
    Ok(out)
}

fn pack_waveform(pcm: &[i16]) -> Vec<u8> {
    let peaks = std::array::from_fn::<_, 100, _>(|index| {
        let start = pcm.len() * index / 100;
        let end = pcm.len() * (index + 1) / 100;
        pcm[start..end]
            .iter()
            .map(|sample| usize::from(sample.unsigned_abs()))
            .max()
            .unwrap_or(0)
    });
    let scale = (peaks.iter().sum::<usize>() * 18 / 1000).max(2_500);
    let mut bytes = vec![0_u8; 64];
    for (index, peak) in peaks.into_iter().enumerate() {
        let sample = (peak * 31 / scale).min(31) as u16;
        let offset = index * 5;
        let bits = sample << (offset % 8);
        bytes[offset / 8] |= bits as u8;
        bytes[offset / 8 + 1] |= (bits >> 8) as u8;
    }
    bytes.truncate(63);
    bytes
}

pub fn waveform_at(bytes: &[u8], index: usize) -> f32 {
    let offset = index * 5;
    let available = bytes.get(offset / 8..).unwrap_or_default();
    let low = available.first().copied().unwrap_or(0);
    let high = available.get(1).copied().unwrap_or(0);
    ((u16::from_le_bytes([low, high]) >> (offset % 8)) & 31) as f32 / 31.0
}

pub struct Playback {
    stream: Stream,
    controls: Arc<tempo::Controls>,
    duration: f32,
    preview: Option<f32>,
    playing: bool,
    failed: Arc<AtomicBool>,
}

impl Playback {
    pub fn start(pcm: Vec<i16>, preferred: Option<&AudioDevice>) -> Result<Self> {
        Self::with_loop(pcm,preferred,false)
    }

    pub(crate) fn with_loop(pcm: Vec<i16>, preferred: Option<&AudioDevice>, repeat: bool) -> Result<Self> {
        Self::open(pcm, preferred, repeat, 10, 100)
    }

    pub(crate) fn note(pcm: Vec<i16>, preferred: Option<&AudioDevice>, rate: u8, level: u8) -> Result<Self> {
        Self::open(pcm, preferred, false, rate, level)
    }

    fn open(pcm: Vec<i16>, preferred: Option<&AudioDevice>, repeat: bool, speed: u8, gain: u8) -> Result<Self> {
        ensure!(!pcm.is_empty(), "Пустая аудиозапись");
        let device = resolve(false, preferred).context("Устройство вывода звука недоступно")?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let config = supported.config();
        let rate = config.sample_rate.0 as usize;
        ensure!(
            (8_000..=192_000).contains(&rate) && config.channels > 0,
            "Формат вывода звука недоступен"
        );
        let samples: Arc<[i16]> = if rate == RATE {
            pcm.into()
        } else {
            resample(&pcm, RATE, rate).into()
        };
        let total = samples.len();
        ensure!(total > 0 && total <= usize::MAX / 10, "Некорректная длина аудиозаписи");
        let controls = Arc::new(tempo::Controls::new(total, speed, gain));
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match format {
            SampleFormat::F32 => output::<f32>(&device, &config, samples, &controls, &failed, repeat)?,
            SampleFormat::I16 => output::<i16>(&device, &config, samples, &controls, &failed, repeat)?,
            SampleFormat::U16 => output::<u16>(&device, &config, samples, &controls, &failed, repeat)?,
            SampleFormat::I32 => output::<i32>(&device, &config, samples, &controls, &failed, repeat)?,
            _ => anyhow::bail!("Формат вывода звука недоступен"),
        };
        stream.play()?;
        Ok(Self {
            stream,
            controls,
            duration: total as f32 / rate as f32,
            preview: None,
            playing: true,
            failed,
        })
    }

    pub fn playing(&self) -> bool {
        self.playing && self.controls.progress() < 1.0 && !self.failed()
    }

    pub fn progress(&self) -> f32 {
        self.preview.unwrap_or_else(|| self.controls.progress())
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub(crate) fn duration(&self) -> f32 {
        self.duration
    }

    pub(crate) fn seeking(&self) -> Option<f32> {
        self.preview
    }

    pub(crate) fn adjust(&self, rate: u8, gain: u8) {
        self.controls.level.store(gain.min(100), Ordering::Relaxed);
        self.controls.rate.store(rate.clamp(5,25), Ordering::Relaxed);
    }

    pub(crate) fn preview(&mut self, ratio: f32) -> Result<()> {
        if self.preview.is_none() && self.playing() {
            self.stream.pause()?;
        }
        self.preview = Some(ratio.clamp(0.,1.));
        Ok(())
    }

    pub(crate) fn cancel_seek(&mut self) -> Result<()> {
        if self.preview.take().is_some() && self.playing() {
            self.stream.play()?;
        }
        Ok(())
    }

    pub(crate) fn seek(&mut self, ratio: f32) -> Result<()> {
        self.controls.seek(ratio);
        if self.preview.take().is_some() || !self.playing {
            self.stream.play()?;
        }
        self.playing = true;
        Ok(())
    }

    pub fn toggle(&mut self) -> Result<()> {
        self.preview = None;
        if self.playing() {
            self.stream.pause()?;
            self.playing = false;
        } else {
            if self.progress() >= 1.0 {
                self.controls.seek(0.);
            }
            self.stream.play()?;
            self.playing = true;
        }
        Ok(())
    }

    pub fn finish_if_done(&mut self) {
        if self.playing && !self.playing() {
            let _ = self.stream.pause();
            self.playing = false;
        }
    }
}

fn output<T>(
    device: &Device,
    config: &StreamConfig,
    samples: Arc<[i16]>,
    controls: &Arc<tempo::Controls>,
    failed: &Arc<AtomicBool>,
    repeat: bool,
) -> Result<Stream>
where
    T: SizedSample + FromSample<i16>,
{
    let channels = usize::from(config.channels);
    let controls = Arc::clone(controls);
    let mut reader = tempo::Reader::new(config.sample_rate.0 as usize);
    let failed = Arc::clone(failed);
    Ok(device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            reader.write(data, channels, &samples, &controls, repeat, T::from_sample);
        },
        move |_| {
            failed.store(true, Ordering::Relaxed);
        },
        None,
    )?)
}

#[cfg(test)]
#[test]
fn ogg_opus_round_trip_has_correct_duration_and_nonzero_telegram_waveform() {
    let samples = (0..RATE * 3 / 4)
        .map(|i| ((i as f32 * std::f32::consts::TAU * 440.0 / RATE as f32).sin() * 6_000.0) as i16)
        .collect();
    let voice = encode(Recording {
        samples,
        rate: RATE,
    })
    .unwrap();
    assert!(voice.ogg.starts_with(b"OggS"));
    assert_eq!(voice.duration, 1);
    assert_eq!(voice.waveform.len(), 63);
    assert!(waveform_at(&voice.waveform, 50) > 0.2);
    let restored = decode(&voice.ogg).unwrap();
    assert_eq!(restored.len(), RATE * 3 / 4);
    assert!(restored.iter().any(|sample| sample.unsigned_abs() > 1_000));
}
