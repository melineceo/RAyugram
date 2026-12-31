//! Script the phone.* responses on the normal MTProto boundary. The voice
//! engine still allocates its own SSRC and parses the RTC join response.
use super::*;
use grammers_tl_types::Identifiable;
use std::sync::Mutex;

#[derive(Default)]
struct Server {
    active: Option<i32>,
    attempts: Vec<i32>,
    leaves: Vec<i32>,
    duplicate: bool,
    cancel: Option<Arc<Attempt>>,
}

fn verify_room(input: e::InputGroupCall) {
    assert!(matches!(input,e::InputGroupCall::Call(h) if h.id==1234 && h.access_hash==4321));
}

impl Server {
    fn rpc(&mut self, bytes: &[u8]) -> Result<Vec<u8>> {
        let tag = u32::from_le_bytes(bytes[..4].try_into()?);
        let body = &bytes[4..];
        match tag {
            f::phone::JoinGroupCall::CONSTRUCTOR_ID => {
                let join = f::phone::JoinGroupCall::from_bytes(body)?;
                verify_room(join.call);
                assert!(matches!(join.join_as, e::InputPeer::PeerSelf));
                assert!(join.muted && join.video_stopped);
                assert!(join.public_key.is_none() && join.block.is_none());
                let e::DataJson::Json(data) = join.params;
                let source = ssrc(&data.data)?;
                self.attempts.push(source);
                if std::mem::take(&mut self.duplicate) {
                    bail!("GROUPCALL_SSRC_DUPLICATE_MUCH");
                }
                if let Some(a) = self.cancel.take() {
                    a.cancel();
                }
                self.active = Some(source);
                Ok(e::Updates::Updates(t::Updates {
                    updates: vec![
                        t::UpdateGroupCallConnection {
                            presentation: false,
                            params: t::DataJson {
                                data: rtc_answer(&data.data)?,
                            }
                            .into(),
                        }
                        .into(),
                    ],
                    chats: vec![],
                    users: vec![],
                    date: 1,
                    seq: 1,
                })
                .to_bytes())
            }
            f::phone::GetGroupParticipants::CONSTRUCTOR_ID => {
                let req = f::phone::GetGroupParticipants::from_bytes(body)?;
                verify_room(req.call);
                assert!(matches!(req.ids.as_slice(), [e::InputPeer::PeerSelf]));
                let participants: Vec<_> =
                    self.active.iter().map(|s| participant(ME, *s)).collect();
                Ok(
                    e::phone::GroupParticipants::Participants(t::phone::GroupParticipants {
                        count: participants.len() as i32,
                        participants,
                        next_offset: String::new(),
                        chats: vec![],
                        users: vec![user(ME, "Me")],
                        version: 1,
                    })
                    .to_bytes(),
                )
            }
            f::phone::CheckGroupCall::CONSTRUCTOR_ID => {
                let req = f::phone::CheckGroupCall::from_bytes(body)?;
                verify_room(req.call);
                assert_eq!(req.sources, [*self.attempts.last().unwrap()]);
                Ok(Vec::<i32>::new().to_bytes())
            }
            f::phone::LeaveGroupCall::CONSTRUCTOR_ID => {
                let leave = f::phone::LeaveGroupCall::from_bytes(body)?;
                verify_room(leave.call);
                self.leaves.push(leave.source);
                assert_eq!(self.active, Some(leave.source), "left a different device");
                self.active = None;
                Ok(e::Updates::TooLong.to_bytes())
            }
            _ => panic!("unexpected call request {tag:#x}"),
        }
    }
}

async fn run(
    server: Server,
    scenario: impl AsyncFnOnce(Arc<Mutex<Server>>) -> Result<()>,
) -> Result<()> {
    let server = Arc::new(Mutex::new(server));
    let state = server.clone();
    TEST_CALL_RPC
        .scope(
            Box::new(move |request| state.lock().unwrap().rpc(request)),
            scenario(server),
        )
        .await
}

const GROUP: Kind = Kind::Group { broadcast: false };

#[tokio::test]
async fn free_and_previously_connected_accounts_join_once_and_leave_only_their_source() -> Result<()>
{
    for old in [None, Some(-99)] {
        run(
            Server {
                active: old,
                ..Default::default()
            },
            async |server| {
                let mut call = pending_room(GROUP).await?;
                let mut original = vec![participant(OTHER, 45)];
                if let Some(s) = old {
                    original.push(participant(ME, s));
                }
                call.members(original, true).await?;
                call.join().await?;
                let source = call.group.source.unwrap();
                assert_eq!(call.view.stage, Stage::Connecting);
                assert_eq!(call.view.room.members.len(), 2);
                assert!(call.view.room.members[0].me);
                assert!(call.view.muted && !call.view.camera && !call.view.sharing);
                call.group_control(Control::Muted(false)).await?;
                assert!(call.view.muted);
                if let Some(old) = old {
                    let e::GroupCallParticipant::Participant(mut prior) = participant(ME, old);
                    prior.left = true;
                    call.members(vec![prior.into()], false).await?;
                }
                assert_eq!(call.group.source, Some(source));
                assert!(call.group.recover_after.is_none());
                call.control(Control::Leave { end_for_all: false }).await?;
                call.finish().await;
                assert!(call.media.engine.calls().await?.is_empty());
                let log = server.lock().unwrap();
                assert_eq!(log.attempts, [source]);
                assert_eq!(log.leaves, [source]);
                Ok(())
            },
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn ssrc_collision_and_missing_source_get_new_transports_but_never_reclaim_another_device()
-> Result<()> {
    run(
        Server {
            duplicate: true,
            ..Default::default()
        },
        async |server| {
            let mut call = pending_room(GROUP).await?;
            call.join().await?;
            assert_eq!(server.lock().unwrap().attempts.len(), 2);
            let source = call.group.source.unwrap();
            call.recover_source(source, LostSource::ParticipantLeft)
                .await?;
            assert_eq!(server.lock().unwrap().attempts.len(), 2);
            // checkGroupCall no longer sees the transport, even if a stale
            // participant row still points to the original source.
            call.group.next_check = Some(Instant::now());
            call.group_tick().await;
            let fresh = call.group.source.unwrap();
            assert_ne!(fresh, source);
            assert_eq!(server.lock().unwrap().attempts.len(), 3);
            let replacement = fresh.wrapping_add(1);
            server.lock().unwrap().active = Some(replacement);
            call.group.recover_after = Some(Instant::now());
            call.group_tick().await;
            assert!(call.remote_end && call.view.stage == Stage::Ended);
            call.finish().await;
            let log = server.lock().unwrap();
            assert_eq!(log.attempts.len(), 3);
            assert_ne!(log.attempts[0], log.attempts[1]);
            assert!(log.leaves.is_empty());
            assert_eq!(log.active, Some(replacement));
            Ok(())
        },
    )
    .await
}

#[tokio::test]
async fn cancelling_while_join_is_pending_releases_the_acknowledged_source() -> Result<()> {
    let mut call = pending_room(GROUP).await?;
    let server = Server {
        cancel: Some(call.view.attempt.clone()),
        ..Default::default()
    };
    run(server, async move |server| {
        call.join().await?;
        assert_eq!(call.view.stage, Stage::Ended);
        let source = call.group.source.unwrap();
        call.finish().await;
        let log = server.lock().unwrap();
        assert_eq!(log.attempts, [source]);
        assert_eq!(log.leaves, [source]);
        Ok(())
    })
    .await
}
