//! Exercise the actual NTgCalls dispatcher and the Telegram participant path.
//! No pool runner, saved session, remote address or physical device.
use super::*;
use grammers_tl_types::{Deserializable, Serializable};

const ME: i64 = 11;
const OTHER: i64 = 22;
const ROOM: i64 = -123;

fn user(id: i64, name: &str) -> e::User {
    let mut bytes = Vec::new();
    let mut write = |b: &[u8]| bytes.extend_from_slice(b);
    3u32.serialize(&mut write); // access_hash, first_name
    0u32.serialize(&mut write);
    id.serialize(&mut write);
    1i64.serialize(&mut write);
    name.to_owned().serialize(&mut write);
    t::User::from_bytes(&bytes).unwrap().into()
}

fn participant(id: i64, source: i32) -> e::GroupCallParticipant {
    t::GroupCallParticipant {
        muted: true,
        left: false,
        can_self_unmute: true,
        just_joined: true,
        versioned: true,
        min: false,
        muted_by_you: false,
        volume_by_admin: false,
        is_self: id == ME,
        video_joined: false,
        peer: t::PeerUser { user_id: id }.into(),
        date: 10,
        active_date: None,
        source,
        volume: None,
        about: Some(format!("Bio {id}")),
        raise_hand_rating: None,
        video: None,
        presentation: None,
        paid_stars_total: None,
    }
    .into()
}

async fn room(kind: Kind) -> Result<Active> {
    Ok(room_with_transport(kind).await?.0)
}

async fn pending_room(kind: Kind) -> Result<Active> {
    let session = Arc::new(SqliteSession::open(":memory:").await?);
    let pool = grammers_mtsender::SenderPool::new(session.clone(), 1);
    let client = Client::new(pool.handle);
    let (sender, _rx) = mpsc::channel(16);
    let context = eframe::egui::Context::default();
    let media = Media::with_devices(
        context.clone(),
        ntg::MediaDevices {
            microphone: vec![],
            speaker: vec![],
            camera: vec![],
            screen: vec![],
        },
    );
    let net = Network {
        owner: ME,
        client,
        session,
        events: EventSender { sender, context },
    };
    let id = if kind == Kind::Conference { ME } else { ROOM };
    let mut call = Active::with_media(
        &net,
        &Preferences::default(),
        id,
        kind,
        Attempt::new(true, false),
        media,
    );
    call.group.handle = Some(t::InputGroupCall {
        id: 1234,
        access_hash: 4321,
    });
    call.view.room.join_as = ME;
    call.group
        .remember(&net.client, vec![user(ME, "Me")], vec![]);
    Ok(call)
}

async fn room_with_transport(kind: Kind) -> Result<(Active, String)> {
    let mut call = pending_room(kind).await?;
    let id = call.view.peer_id;
    call.stage(Stage::Connecting);
    let payload = if kind == Kind::Conference {
        call.media.engine.create_p2p_call(id).await?;
        call.media
            .engine
            .init_conference(id, ME, None)
            .await?
            .payload
    } else {
        call.media.engine.create_call(id).await?
    };
    call.initialized = true;
    call.media
        .capture(id, &call.prefs, true, false, None, true)
        .await?;
    call.media.playback(id, &call.prefs).await?;
    call.group.source = Some(ssrc(&payload)?);
    Ok((call, payload))
}

// Use ephemeral parameters from the native engine. Without remote ICE
// candidates this exercises the RTC parser and channel setup entirely offline.
fn rtc_answer(payload: &str) -> Result<String> {
    let offer: serde_json::Value = serde_json::from_str(payload)?;
    Ok(serde_json::json!({
        "transport":{
            "ufrag":offer["ufrag"],"pwd":offer["pwd"],
            "fingerprints":offer["fingerprints"],"candidates":[]
        },
        "audio":{"payload-types":[{"id":111,"name":"opus","clockrate":48000,"channels":2,
            "parameters":{},"rtcp-fbs":[]}],"rtp-hdrexts":[]},
        "video":{"payload-types":[{"id":100,"name":"VP8","clockrate":90000,
            "parameters":{},"rtcp-fbs":[]}],"rtp-hdrexts":[]}
    })
    .to_string())
}

// Control case for the old failure: keep the native dispatch contract
// explicit when upgrading the bundled NTgCalls 3.0.7.
#[tokio::test]
async fn conference_only_operation_reproduces_the_reported_group_error() -> Result<()> {
    let mut call = room(Kind::Group { broadcast: false }).await?;
    let mapping = ntg::SsrcMapping {
        user_id: OTHER,
        ssrc: 101,
    };
    let error = call
        .media
        .engine
        .update_audio_ssrc_mappings(ROOM, &[mapping])
        .await
        .unwrap_err();
    call.remote_end = true;
    call.finish().await;
    assert!(error.to_string().contains("Invalid call type"), "{error}");
    Ok(())
}

#[tokio::test]
async fn occupied_voice_chat_and_broadcast_keep_their_native_group_handle() -> Result<()> {
    for broadcast in [false, true] {
        let (mut call, offer) = room_with_transport(Kind::Group { broadcast }).await?;
        let source = call.group.source.unwrap();
        assert_eq!(
            call.media.engine.get_call_type(ROOM).await?,
            ntg::CallType::Group
        );
        // The signed Telegram representation of an SSRC may be negative.
        let other = participant(OTHER, -4321);
        let delta = t::UpdateGroupCallParticipants {
            call: call.group.input()?,
            participants: vec![other.clone()],
            version: 1,
        };
        let updates = t::Updates {
            updates: vec![
                t::UpdateGroupCallConnection {
                    presentation: false,
                    params: t::DataJson {
                        data: if broadcast {
                            r#"{"stream":true}"#.into()
                        } else {
                            rtc_answer(&offer)?
                        },
                    }
                    .into(),
                }
                .into(),
                delta.into(),
            ],
            users: vec![user(OTHER, "Other")],
            chats: vec![],
            date: 10,
            seq: 1,
        };
        let raw = call.group.join_updates(&call.net.client, updates.into());
        call.connect_room(raw).await?;
        let mode = if broadcast {
            ntg::ConnectionMode::Stream
        } else {
            ntg::ConnectionMode::Rtc
        };
        assert_eq!(call.media.engine.get_connection_mode(ROOM).await?, mode);
        assert_eq!(call.view.stage, Stage::Connecting);
        assert_eq!(call.view.room.members.len(), 2);
        assert_eq!(call.view.room.members[0].name, "Me");
        assert_eq!(call.view.room.members[1].name, "Other");
        assert!(call.view.room.members[0].me);
        // No network or microphone is needed to replay this callback.
        call.signal(Signal::Connection(ntg::ConnectionInfo {
            state: ntg::ConnectionState::Connected,
            kind: ntg::ConnectionKind::Normal,
        }))
        .await?;
        call.members(vec![other.clone(), participant(ME, source)], true)
            .await?;
        assert_eq!(call.view.room.members[0].about, "Bio 11");
        call.members(vec![other.clone()], true).await?;
        assert_eq!(call.view.room.members[0].about, "Bio 11");
        assert_eq!(call.view.room.members[0].source, source);
        assert_eq!(call.view.stage, Stage::Connected);
        assert!(call.view.error.is_none());
        assert!(call.media.engine.get_state(ROOM).await?.muted);
        let e::GroupCallParticipant::Participant(mut left) = other;
        left.left = true;
        call.group_update(
            t::UpdateGroupCallParticipants {
                call: call.group.input()?,
                participants: vec![left.into()],
                version: 2,
            }
            .into(),
        )
        .await?;
        assert_eq!(call.view.room.members.len(), 1);
        assert!(call.view.room.members[0].me);
        call.members(vec![participant(ME, source.wrapping_add(1))], false)
            .await?;
        assert!(call.remote_end);
        assert_eq!(call.view.stage, Stage::Ended);
        call.finish().await;
        assert!(call.media.engine.calls().await?.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn conference_still_accepts_remote_audio_mappings() -> Result<()> {
    let mut call = room(Kind::Conference).await?;
    assert_eq!(
        call.media.engine.get_call_type(ME).await?,
        ntg::CallType::Conference
    );
    call.members(vec![participant(OTHER, 99)], false).await?;
    assert_eq!(call.view.room.members[1].source, 99);
    call.remote_end = true;
    call.finish().await;
    assert!(call.media.engine.calls().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn same_profile_handoff_ignores_old_events_and_yields_to_another_device() -> Result<()> {
    let mut call = room(Kind::Group { broadcast: false }).await?;
    let current = call.group.source.take().unwrap();
    let previous = current.wrapping_sub(1);
    let next = current.wrapping_add(1);
    // Before the join, getGroupCall can already include this peer in AyuGram.
    call.members(
        vec![participant(ME, previous), participant(OTHER, 10)],
        true,
    )
    .await?;
    call.group.accept_source(ME, current);
    let e::GroupCallParticipant::Participant(mut old_left) = participant(ME, previous);
    old_left.left = true;
    call.members(
        vec![
            participant(ME, current),
            old_left.into(),
            participant(ME, previous),
        ],
        false,
    )
    .await?;
    assert_eq!(call.view.room.members.len(), 2);
    assert_eq!(call.view.room.members[0].source, current);
    assert!(!call.view.stage.finished());
    assert!(call.group.recover_after.is_none());
    // Some updates contain only a minimal identity, and "left" for our
    // source can precede the device change in the same update.
    let e::GroupCallParticipant::Participant(mut left) = participant(ME, current);
    left.left = true;
    let e::GroupCallParticipant::Participant(mut replacement) = participant(ME, next);
    replacement.min = true;
    replacement.is_self = false;
    call.members(vec![left.into(), replacement.into()], false)
        .await?;
    assert_eq!(call.view.stage, Stage::Ended);
    assert!(call.remote_end);
    call.finish().await;
    assert!(call.media.engine.calls().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn empty_room_and_cancelled_attempt_do_not_start_another_join() -> Result<()> {
    let mut call = room(Kind::Group { broadcast: false }).await?;
    let source = call.group.source.unwrap();
    call.members(vec![], true).await?;
    assert_eq!(call.view.room.members.len(), 1);
    assert!(call.view.room.members[0].me);
    let e::GroupCallParticipant::Participant(mut left) = participant(ME, source);
    left.left = true;
    call.members(vec![left.into()], false).await?;
    assert!(call.group.recover_after.is_some());
    call.view.change(Control::Leave { end_for_all: false });
    call.group_tick().await;
    assert_eq!(call.view.stage, Stage::Ended);
    assert!(call.group.last_recovery.is_none());
    assert!(!call.remote_end);
    call.remote_end = true;
    call.finish().await;
    assert!(call.media.engine.calls().await?.is_empty());
    Ok(())
}

mod rpc;
