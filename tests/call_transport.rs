//! Transport tests use in-process signaling and generated media. They never
//! open a Telegram session, microphone, camera or screen capture.
#[path = "../src/telegram/calls/dh.rs"]
mod dh;
#[path = "../src/telegram/calls/transport.rs"]
mod transport;

use ntgcalls::{AudioDescription, MediaDescription, MediaSource, NTgCalls, StreamMode};
use ntgcalls::{ConnectionState, FrameData, StreamDevice, VideoDescription, VideoRotation};
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

fn config() -> ntgcalls::DhConfig {
    dh::checked(3, dh::PRIME.to_vec(), vec![6; 256]).unwrap()
}

fn silent() -> MediaDescription {
    MediaDescription {
        microphone: Some(AudioDescription {
            media_source: MediaSource::External,
            sample_rate: 48000,
            channel_count: 1,
            input: String::new(),
            keep_open: false,
        }),
        speaker: None,
        camera: None,
        screen: None,
    }
}

#[test]
fn reject_untrusted_dh_parameters_before_native_exchange() {
    let c = config();
    assert!(dh::checked(1, c.p.clone(), c.random.clone()).is_none());
    assert!(dh::checked(3, vec![0; 256], c.random).is_none());
    assert!(dh::checked(3, c.p, vec![0; 255]).is_none());
}

async fn pair(a: &NTgCalls, b: &NTgCalls) -> anyhow::Result<()> {
    let c = config();
    a.create_p2p_call(2).await?;
    b.create_p2p_call(1).await?;
    // Real direct calls initialize the exchange before opening a media device.
    let hash = a.init_exchange(2, &c, None).await?;
    assert_eq!(hash.len(), 32);
    let gb = b.init_exchange(1, &c, Some(&hash)).await?;
    let confirm = a.exchange_keys(2, &gb, 0).await?;
    assert!(
        b.exchange_keys(1, &confirm.g_a_or_b, confirm.key_fingerprint ^ 1)
            .await
            .is_err()
    );
    let answered = b
        .exchange_keys(1, &confirm.g_a_or_b, confirm.key_fingerprint)
        .await?;
    assert_eq!(answered.key_fingerprint, confirm.key_fingerprint);
    let emojis = a.get_emojis_fingerprint(2).await?;
    assert_eq!(emojis, b.get_emojis_fingerprint(1).await?);
    assert_eq!(emojis.graphemes(true).count(), 4);
    Ok(())
}

#[tokio::test]
async fn native_encrypted_calls_and_muted_group_join_payload() -> anyhow::Result<()> {
    let protocol = NTgCalls::get_protocol()?;
    assert!(!protocol.library_versions.is_empty());
    assert!(protocol.min_layer <= protocol.max_layer);
    let (a, b) = (NTgCalls::new(), NTgCalls::new());
    pair(&a, &b).await?;
    a.stop(2).await?;
    b.stop(1).await?;
    let payload = a.create_call(-17).await?;
    let parameters: serde_json::Value = serde_json::from_str(&payload)?;
    assert!(parameters["ssrc"].is_number());
    assert!(parameters["fingerprints"].is_array());
    a.set_stream_sources(-17, StreamMode::Capture, &silent())
        .await?;
    a.mute(-17).await?;
    assert!(a.get_state(-17).await?.muted);
    a.unmute(-17).await?;
    assert!(!a.get_state(-17).await?.muted);
    a.stop(-17).await?;
    assert!(a.calls().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn fully_muted_room_without_capture_devices() -> anyhow::Result<()> {
    let media = NTgCalls::new();
    let id = -23;
    media.create_call(id).await?;
    media.mute(id).await?;
    media.set_stream_sources(id,StreamMode::Capture,&MediaDescription{
        microphone:None,speaker:None,camera:None,screen:None,
    }).await?;
    let video=VideoDescription{media_source:MediaSource::External,width:-1,height:-1,fps:0,input:String::new(),keep_open:false};
    media.set_stream_sources(id,StreamMode::Playback,&MediaDescription{
        microphone:None,speaker:None,camera:Some(video.clone()),screen:Some(video),
    }).await?;
    assert!(media.get_state(id).await?.muted);
    media.stop(id).await?;
    Ok(())
}

#[tokio::test]
#[ignore = "Requires local WebRTC/UDP interfaces, no Telegram or media devices"]
async fn two_peers_exchange_generated_audio_and_video() -> anyhow::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (mut a, mut b) = (NTgCalls::new(), NTgCalls::new());
    let (status, mut state) = tokio::sync::mpsc::unbounded_channel();
    for peer in [&mut a, &mut b] {
        let (tx, status) = (tx.clone(), status.clone());
        peer.on_signaling_data(move |to, data| {
            let _ = tx.send((to, data));
        });
        peer.on_connection_change(move |to, s| {
            let _ = status.send((to, s.state));
        });
    }
    let (mutes, mut flagged) = tokio::sync::mpsc::unbounded_channel();
    a.on_remote_source_change(move |_, source| {
        if source.device == StreamDevice::Microphone {
            let _ = mutes.send(source.state != ntgcalls::StreamStatus::Active);
        }
    });
    let (frames, mut received) = tokio::sync::mpsc::unbounded_channel();
    b.on_frames(move |_, mode, device, data| {
        if mode != StreamMode::Playback {
            return;
        }
        for frame in data {
            match device {
                StreamDevice::Microphone
                    if frame
                        .data
                        .chunks_exact(2)
                        .any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 100) =>
                {
                    let _ = frames.send(false);
                }
                StreamDevice::Camera
                    if frame.frame_data.width > 0
                        && frame.data.first().is_some_and(|y| *y > 32) =>
                {
                    let _ = frames.send(true);
                }
                _ => {}
            }
        }
    });
    pair(&a, &b).await?;
    let mut capture = silent();
    capture.camera = Some(VideoDescription {
        media_source: MediaSource::External,
        width: 160,
        height: 120,
        fps: 20,
        input: String::new(),
        keep_open: false,
    });
    a.set_stream_sources(2, StreamMode::Playback, &silent()).await?;
    a.set_stream_sources(2, StreamMode::Capture, &capture).await?;
    a.unmute(2).await?;
    // The muted listener must still receive a peer's media with no local input.
    b.set_stream_sources(1, StreamMode::Playback, &capture).await?;
    b.mute(1).await?;
    b.set_stream_sources(1, StreamMode::Capture, &MediaDescription {
        microphone: None,
        speaker: None,
        camera: None,
        screen: None,
    }).await?;
    let v = NTgCalls::get_protocol()?.library_versions;
    transport::connect(&b, 1, &[], &v, true, None, true).await?;
    assert!(b.get_state(1).await?.muted);
    transport::connect(&a, 2, &[], &v, true, None, false).await?;
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut connected = [false; 2];
    let mut media = [false; 2];
    let start = std::time::Instant::now();
    let pcm: Vec<u8> = (0..480)
        .flat_map(|i| {
            (((i as f32 * std::f32::consts::TAU / 48.).sin() * 10000.0) as i16).to_le_bytes()
        })
        .collect();
    let mut num = 0;
    // NTgCalls starts with an idling remote microphone (call_interface.hpp).
    // Only actual state changes produce a callback. Require the peer to see
    // both edges while video continues, without opening a capture device.
    let mut transitions = Vec::new();
    let mut toggled = false;
    while start.elapsed() < Duration::from_secs(15) && (media != [true; 2] || transitions.len() < 2) {
        tokio::select! {
            Some((to,data)) = rx.recv() => if to == 1 { a.send_signaling_data(2,&data).await? } else { b.send_signaling_data(1,&data).await? },
            Some((to,s)) = state.recv() => {connected[(to - 1) as usize] = s == ConnectionState::Connected;},
            Some(muted) = flagged.recv() => {
                transitions.push(muted);
                if !muted { b.mute(1).await?; }
            },
            Some(video) = received.recv() => media[usize::from(video)] = true,
            _ = tick.tick() => if connected == [true;2] {
                let frame = FrameData { absolute_capture_timestamp_ms: chrono::Utc::now().timestamp_millis(), rotation:VideoRotation::VideoRotation0, width:0,height:0};
                if !toggled && media == [true; 2] {
                    assert!(b.get_state(1).await?.muted);
                    b.unmute(1).await?;
                    toggled = true;
                }
                a.send_external_frame(2,StreamDevice::Microphone,&pcm,&frame).await?;
                if num % 5 == 0 {
                    let mut video = vec![128;160*120*3/2];
                    video[..160*120].fill(100 + ((num/5)%75) as u8);
                    a.send_external_frame(2,StreamDevice::Camera,&video,&FrameData {width:160,height:120,..frame}).await?;
                }
                num += 1;
            }
        }
    }
    assert!(b.get_state(1).await?.muted);
    a.mute(2).await?;
    assert!(a.get_state(2).await?.muted);
    a.stop(2).await?;
    b.stop(1).await?;
    assert_eq!(connected, [true, true], "WebRTC connection");
    assert_eq!(media, [true, true], "received audio and video");
    assert_eq!(transitions, [false, true], "peer sees remote unmute and mute");
    Ok(())
}
