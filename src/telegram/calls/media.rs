//! The NTgCalls instance belongs to a single call and is only touched by
//! its worker. Callbacks must never await a network operation or the UI.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use eframe::egui;
use ntgcalls as ntg;
use tokio::sync::mpsc;

use crate::{media::voice::AudioDevice, ui::settings_media::Preferences};

pub(super) enum Signal {
    Filtered(Option<Vec<u8>>),
    Data(Vec<u8>),
    Connection(ntg::ConnectionInfo),
    Source(ntg::RemoteSource),
    Ended(ntg::StreamDevice),
    Participants(Vec<u32>),
    Block(Vec<u8>),
    Subchain(ntg::SubchainRequest),
    Fingerprint(String),
    Time,
    Part(ntg::SegmentPartRequest),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct VideoKey {
    pub local: bool,
    pub screen: bool,
    pub source: i64,
}

#[derive(Clone)]
pub struct Frame {
    pub at: Instant,
    pub data: ntg::Frame,
}

/// The paint thread can only hold the latest frame per source. A minimised
/// viewport or a resize must not accumulate seconds of unpainted video.
#[derive(Default, Clone)]
pub struct Video(Arc<Mutex<HashMap<VideoKey, Arc<Frame>>>>);

impl std::fmt::Debug for Video {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Video")
    }
}

impl Video {
    pub fn frames(&self) -> Vec<(VideoKey, Arc<Frame>)> {
        let Ok(mut frames) = self.0.lock() else { return vec![] };
        frames.retain(|_, f| f.at.elapsed() < Duration::from_secs(3));
        let mut video = frames.iter().map(|(&key, data)| (key, data.clone())).collect::<Vec<_>>();
        video.sort_by_key(|(key,_)| (key.local, !key.screen, key.source));
        video
    }

    pub(super) fn remove(&self, local: bool, source: Option<i64>, screen: bool) {
        if let Ok(mut frames) = self.0.lock() {
            frames.retain(|key, _| !(key.local == local && key.screen == screen && source.is_none_or(|s| s == key.source)));
        }
    }

    fn update(&self, key: VideoKey, data: ntg::Frame) {
        let (w,h) = (usize::from(data.frame_data.width),usize::from(data.frame_data.height));
        if w == 0 || h == 0 || w > 8192 || h > 8192 || w*h > 16_777_216 || data.data.len() != w*h+2*w.div_ceil(2)*h.div_ceil(2) { return; }
        if let Ok(mut frames) = self.0.lock() {
            if frames.len() >= 12 && !frames.contains_key(&key) {
                if let Some(old) = frames.iter().min_by_key(|(_,f)|f.at).map(|(key,_)|*key) {
                    frames.remove(&old);
                }
            }
            frames.insert(key, Arc::new(Frame{at:Instant::now(),data}));
        }
    }
}

/// Only the devices available to a call belong in the picker. Window names
/// and screen ids are never exposed until screen sharing is requested.
#[derive(Clone,Debug,Default)]
pub struct Devices {
    pub inputs: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub cameras: Vec<(String, String)>,
}

fn physical(device:&ntg::DeviceInfo)->bool {
    // NTgCalls WinCoreDeviceModule reserves the first two indexed rows for
    // eConsole and eCommunications. They are routing roles, not hardware.
    #[cfg(windows)]
    if let Ok(meta) = serde_json::from_str::<serde_json::Value>(&device.metadata)
        && meta.get("index").and_then(|v|v.as_u64()).is_some_and(|i| i < 2)
    {
        return false;
    }
    true
}

fn camera_id(device:&ntg::DeviceInfo)->Option<String>{
    serde_json::from_str::<serde_json::Value>(&device.metadata).ok()?
        .get("id")?.as_str().filter(|s|!s.is_empty()).map(str::to_owned)
}

impl Devices {
    pub(super) fn list(all:&ntg::MediaDevices)->Self{
        fn named(items:&[ntg::DeviceInfo])->Vec<AudioDevice>{
            let mut seen=std::collections::HashMap::new();
            items.iter().filter(|d|physical(d)).map(|d|{
                let count=seen.entry(d.name.as_str()).or_insert(0usize);
                let entry=AudioDevice{name:d.name.clone(),occurrence:*count};
                *count+=1;
                entry
            }).collect()
        }
        Self{
            inputs:named(&all.microphone),outputs:named(&all.speaker),
            cameras:all.camera.iter().filter_map(|d|Some((camera_id(d)?,d.name.clone()))).collect(),
        }
    }
}

pub(super) struct Media {
    pub engine: ntg::NTgCalls,
    pub devices: ntg::MediaDevices,
    pub video: Video,
    signals: mpsc::UnboundedReceiver<Signal>,
    filtered: Option<crate::media::voice::noise::Filtered>,
}

impl Media {
    pub(super) fn new(ctx: egui::Context) -> Result<Self> {
        Ok(Self::with_devices(ctx, ntg::NTgCalls::get_media_devices()?))
    }

    pub(super) fn with_devices(ctx: egui::Context, devices: ntg::MediaDevices) -> Self {
        let mut engine = ntg::NTgCalls::new();
        let video = Video::default();
        let store = video.clone();
        let (events,signals) = mpsc::unbounded_channel();
        macro_rules! listen {
            ($method:ident, $variant:ident) => {{
                let tx = events.clone();
                engine.$method(move |_, value| { let _ = tx.send(Signal::$variant(value)); });
            }};
        }
        listen!(on_signaling_data,Data);
        listen!(on_connection_change,Connection);
        listen!(on_remote_source_change,Source);
        listen!(on_outbound_block,Block);
        listen!(on_subchain_request,Subchain);
        listen!(on_update_emojis,Fingerprint);
        listen!(on_request_broadcast_part,Part);
        let tx = events.clone();
        engine.on_request_participants(move |_, request| { let _ = tx.send(Signal::Participants(request.ssrcs)); });
        let tx = events.clone();
        engine.on_request_broadcast_timestamp(move |_| { let _ = tx.send(Signal::Time); });
        engine.on_stream_end(move |_, _, device| { let _ = events.send(Signal::Ended(device)); });
        engine.on_frames(move |_,mode,device,frames| {
            if !matches!(device, ntg::StreamDevice::Camera | ntg::StreamDevice::Screen) { return; }
            for data in frames {
                store.update(VideoKey {
                    local: mode == ntg::StreamMode::Capture,
                    screen: device == ntg::StreamDevice::Screen,
                    source: data.ssrc,
                },data);
            }
            ctx.request_repaint();
        });
        Self {engine, devices, video, signals, filtered:None}
    }

    pub(super) async fn next(&mut self)->Option<Signal>{
        if let Some(source)=self.filtered.as_mut(){
            tokio::select!{
                signal=self.signals.recv()=>signal,
                pcm=source.next()=>Some(Signal::Filtered(pcm)),
            }
        }else{
            self.signals.recv().await
        }
    }

    pub(super) async fn playback(&self, id:i64, prefs:&Preferences) -> Result<()> {
        let receive = ntg::VideoDescription{
            media_source: ntg::MediaSource::External,
            width:-1,height:-1,fps:0,input:String::new(),keep_open:false,
        };
        // In PLAYBACK the microphone slot is the peer's incoming audio.
        // The speaker slot is for capturing desktop sound, never enable it here.
        let sound = audio(&self.devices.speaker, prefs.call_devices().output.as_ref());
        self.engine.set_stream_sources(id, ntg::StreamMode::Playback, &ntg::MediaDescription {
            microphone:sound,speaker:None,camera:Some(receive.clone()),screen:Some(receive),
        }).await?;
        Ok(())
    }

    pub(super) async fn capture(&mut self, id:i64, prefs:&Preferences, muted:bool, video:bool, screen:Option<&str>, group:bool) -> Result<()> {
        let selected=prefs.call_devices().input;
        let filtering=group && !muted && prefs.noise_suppression;
        let mut replacement=None;
        let microphone = if muted { None } else if filtering {
            if self.filtered.as_ref().is_none_or(|source|source.device!=selected){
                replacement=Some(crate::media::voice::noise::Filtered::open(selected.as_ref())?);
            }
            Some(ntg::AudioDescription{media_source:ntg::MediaSource::External,sample_rate:48000,channel_count:1,input:String::new(),keep_open:false})
        } else {
            Some(audio(&self.devices.microphone, selected.as_ref()).context("Микрофон не найден")?)
        };
        let camera = if video {
            let selected = prefs.camera.as_deref();
            let device = selected.and_then(|id|self.devices.camera.iter().find(|entry|{
                camera_id(entry).is_some_and(|s|s.eq_ignore_ascii_case(id))
            })).or_else(||self.devices.camera.first()).context("Камера не найдена")?;
            Some(ntg::VideoDescription{media_source:ntg::MediaSource::Device,width:1280,height:720,fps:30,input:device.metadata.clone(),keep_open:false})
        } else { None };
        let desktop = if let Some(source) = screen {
            ensure!(self.devices.screen.iter().any(|d| d.metadata == source),"Экран недоступен");
            Some(ntg::VideoDescription{media_source:ntg::MediaSource::Desktop,width:1280,height:720,fps:20,input:source.to_owned(),keep_open:false})
        } else { None };
        if muted { self.filtered=None; self.engine.mute(id).await?; }
        self.engine.set_stream_sources(id, ntg::StreamMode::Capture, &ntg::MediaDescription {
            microphone, speaker:None, camera, screen:desktop,
        }).await?;
        if !filtering || replacement.is_some(){self.filtered=replacement;}
        if !muted { self.engine.unmute(id).await?; }
        if !video { self.video.remove(true,None,false); }
        if screen.is_none() { self.video.remove(true,None,true); }
        Ok(())
    }
}

fn audio(devices:&[ntg::DeviceInfo],selected:Option<&AudioDevice>) -> Option<ntg::AudioDescription> {
    let default = devices.first()?;
    let source = selected.and_then(|entry| devices.iter().filter(|d| d.name == entry.name && physical(d)).nth(entry.occurrence)).unwrap_or(default);
    Some(ntg::AudioDescription {
        media_source:ntg::MediaSource::Device, sample_rate:48000,channel_count:1,
        input:source.metadata.clone(),keep_open:false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_and_disconnected_devices_resolve_like_the_settings_chooser() {
        let list = ["default","a","b"].map(|metadata|ntg::DeviceInfo{name:if metadata=="default"{"System"}else{"USB"}.into(),metadata:metadata.into()});
        let mut selected = AudioDevice{name:"USB".into(),occurrence:1};
        assert_eq!(audio(&list,Some(&selected)).unwrap().input,"b");
        selected.occurrence = 2;
        assert_eq!(audio(&list,Some(&selected)).unwrap().input,"default");
        assert!(audio(&[],None).is_none());
    }
}
