use super::*;
use crate::{
    telegram::{Command, TelegramHandle},
    ui::voice::player,
};

fn sample(id: i32, round: bool) -> Message {
    let mut msg = history_test_message(id);
    msg.sender = Some(format!("Sender {id}"));
    msg.media=Some(serde_json::from_value(serde_json::json!({
            "id":10000+id, "kind":if round{crate::model::MediaKind::Video}else{crate::model::MediaKind::Audio},
            "width":384,"height":384,"round":round,"media_unread":false,
            "file_size":60000,"duration":3.,"mime_type":if round{"video/mp4"}else{"audio/ogg"},
            "voice_waveform":if round{None}else{Some(vec![1,2,3])},
            "thumbnail_only":false,"spoiler":false
        })).unwrap());
    msg
}

#[test]
fn detached_notes_follow_session_and_discard_stale_media_and_closed_sources() {
    let mut app = tests::app();
    app.open_peer_window(51);
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    app.histories.entry(51).or_default().messages =
        [sample(9, true), sample(8, false), sample(6, false)].into();
    app.with_chat_window(0, |child, _| {
        child.play_voice(51, 8);
    });
    let Some((51, 8, token)) = app.voice.pending else {
        panic!("missing shared note")
    };
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::LoadVoice {
            chat_id: 51,
            message_id: 8,
            media_id: 10008,
            ..
        })
    ));
    assert_eq!(player::adjacent(&app, (51, 8), false), Some(6));
    assert_eq!(player::adjacent(&app, (51, 8), true), Some(9));
    assert!(player::valid(&app, (51, 8)));
    app.with_chat_window(0, |child, _| {
        assert_eq!(child.voice.pending, Some((51, 8, token)));
    });
    app.chat_windows.entries.clear();
    app.handle_event(Event::VoiceLoaded {
        chat_id: 51,
        message_id: 8,
        request_id: token + 1,
        result: Err("stale".into()),
    });
    assert_eq!(app.voice.pending, Some((51, 8, token)));
    app.histories.get_mut(&51).unwrap().messages[1]
        .media
        .as_mut()
        .unwrap()
        .id = 4;
    assert!(!player::valid(&app, (51, 8)));
    app.handle_event(Event::VoiceLoaded {
        chat_id: 51,
        message_id: 8,
        request_id: token,
        result: Err("stale".into()),
    });
    assert_eq!(app.voice.active_note(), None);
    assert!(
        app.status_notice
            .as_ref()
            .is_none_or(|(msg, _)| msg != "stale")
    );
    app.play_voice(51, 6);
    assert!(player::valid(&app, (51, 6)));
    app.auth_generation += 1;
    assert!(!player::valid(&app, (51, 6)));
    let ctx = app.context.clone();
    player::tick(&mut app, &ctx);
    assert!(app.voice.active_note().is_none());
}

#[cfg(windows)]
#[test]
#[ignore = "opens the default output for silent PCM"]
fn silent_voice_output_controls_and_automatic_transition() {
    use crate::ui::shortcuts::MediaKey;
    let mut app = tests::app();
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    app.settings.music = serde_json::from_value(serde_json::json!({"muted":true})).unwrap();
    app.histories.entry(51).or_default().messages =
        [sample(6, false), sample(8, false), sample(9, true)].into();
    app.play_voice(51, 6);
    let Some((_, _, request_id)) = app.voice.pending else {
        panic!()
    };
    let _ = rx.try_recv();
    let pcm = vec![0_i16; crate::media::voice::RATE * 3];
    app.handle_event(Event::VoiceLoaded {
        chat_id: 51,
        message_id: 6,
        request_id,
        result: Ok(pcm),
    });
    let ctx = app.context.clone();
    let current = |a: &RAyugramApp| a.voice.playing.as_ref().unwrap().1.progress();
    assert!(app.voice.playing.is_some(), "{:?}", app.status_notice);
    let started = Instant::now();
    while current(&app) <= 0.01 && started.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(current(&app) > 0.);
    player::tick(&mut app, &ctx);
    assert!(matches!(
        rx.try_recv(),
        Ok(Command::PeerProfilePage {
            chat: 51,
            request: crate::telegram::peer_info::Request::VoiceWindow { center: 6, .. },
            ..
        })
    ));
    assert!(player::shortcut(&mut app, MediaKey::Pause));
    assert!(!app.voice.playing.as_ref().unwrap().1.playing());
    player::seek(&mut app, (51, 6), player::Action::Preview(0.7));
    assert_eq!(current(&app), 0.7);
    player::seek(&mut app, (51, 6), player::Action::Seek(0.45));
    assert!(app.voice.playing.as_ref().unwrap().1.playing());
    assert!((0.45..0.65).contains(&current(&app)));
    assert!(player::shortcut(&mut app, MediaKey::Play));
    assert!(app.voice.playing.as_ref().unwrap().1.playing());
    player::seek(&mut app, (51, 6), player::Action::Seek(1.));
    player::tick(&mut app, &ctx);
    let Ok(Command::LoadVoice {
        chat_id: 51,
        message_id: 8,
        media_id: 10008,
        loading,
        ..
    }) = rx.try_recv()
    else {
        panic!("missing automatic transition");
    };
    assert!(matches!(loading.cancel.has_changed(), Ok(false)));
    assert_eq!(app.voice.active_note(), Some((51, 8)));
    assert!(player::shortcut(&mut app, MediaKey::PlayPause));
    assert!(app.voice.active_note().is_none());
    assert!(loading.cancel.has_changed().is_err());
}

#[test]
fn switching_notes_cancels_rpc_and_progress_belongs_only_to_selected_note() {
    let mut app = tests::app();
    let (handle, mut rx) = TelegramHandle::capture();
    app.worker = Some(handle);
    app.histories.entry(51).or_default().messages = [sample(6, false), sample(8, false)].into();
    app.play_voice(51, 6);
    let Ok(Command::LoadVoice {
        loading,
        request_id,
        ..
    }) = rx.try_recv()
    else {
        panic!()
    };
    loading
        .progress
        .store(15000, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(app.voice.received((51, 6)), Some(15000));
    assert_eq!(app.voice.fraction((51, 6), Some(60000)), 0.25);
    assert_eq!(app.voice.received((51, 8)), None);
    app.play_voice(51, 8);
    let Ok(Command::LoadVoice { loading: next, .. }) = rx.try_recv() else {
        panic!()
    };
    assert!(loading.cancel.has_changed().is_err());
    app.handle_event(Event::VoiceLoaded {
        chat_id: 51,
        message_id: 6,
        request_id,
        result: Err("late".to_owned()),
    });
    assert_eq!(app.voice.received((51, 8)), Some(0));
    assert!(matches!(next.cancel.has_changed(), Ok(false)));
    app.play_voice(51, 8);
    assert!(next.cancel.has_changed().is_err());
    assert!(app.voice.active_note().is_none());
    assert!(rx.try_recv().is_err());
}
