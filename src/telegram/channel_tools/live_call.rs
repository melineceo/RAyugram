//! Non-participating preview. Viewing a history never starts the call client,
//! requests join-as identities, or opens microphone/camera devices.
use super::{Client, Loaded, Page, Result, e, f, peer_list, t};
use crate::telegram::peer_id;

#[derive(Clone, Debug)]
pub struct Summary {
    pub input: t::InputGroupCall,
    pub count: i32,
    pub schedule: Option<i32>,
    pub title: String,
    pub rtmp: bool,
    pub listeners_hidden: bool,
    pub version: i32,
}

impl Summary {
    fn from_call(call: &t::GroupCall) -> Self {
        Self {
            input: t::InputGroupCall {
                id: call.id,
                access_hash: call.access_hash,
            },
            count: call.participants_count.max(0),
            schedule: call.schedule_date.filter(|d| *d > 0),
            title: call.title.clone().unwrap_or_default(),
            rtmp: call.rtmp_stream,
            listeners_hidden: call.listeners_hidden,
            version: call.version,
        }
    }

    pub fn visible(&self) -> bool {
        self.count > 0 || self.schedule.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Participant {
    pub id: i64,
    pub name: String,
    pub recent: i32,
    pub can_speak: bool,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub summary: Summary,
    pub people: Vec<Participant>,
}

#[derive(Clone, Debug)]
pub enum Change {
    Updated(Option<i64>, Summary),
    Ended(Option<i64>, i64),
    Members {
        call: i64,
        version: i32,
        changes: Vec<(i64, bool, bool)>,
    },
    Speaking {
        chat: i64,
        peer: i64,
    },
}

pub fn change(update: &e::Update) -> Option<Change> {
    use grammers_session::types::PeerId;
    match update {
        e::Update::GroupCall(update) => {
            let chat = update
                .peer
                .as_ref()
                .map(peer_id)
                .filter(|id| *id < 0 && *id != i64::MIN);
            match &update.call {
                e::GroupCall::Call(c) if !c.conference => {
                    Some(Change::Updated(chat, Summary::from_call(c)))
                }
                e::GroupCall::Discarded(c) => Some(Change::Ended(chat, c.id)),
                _ => None,
            }
        }
        e::Update::GroupCallParticipants(update) => {
            let e::InputGroupCall::Call(call) = &update.call else {
                return None;
            };
            Some(Change::Members {
                call: call.id,
                version: update.version,
                changes: update
                    .participants
                    .iter()
                    .map(|e::GroupCallParticipant::Participant(p)| {
                        (peer_id(&p.peer), p.left, p.just_joined)
                    })
                    .collect(),
            })
        }
        e::Update::ChannelUserTyping(v)
            if matches!(v.action, e::SendMessageAction::SpeakingInGroupCallAction) =>
        {
            Some(Change::Speaking {
                chat: PeerId::channel(v.channel_id)?.bot_api_dialog_id()?,
                peer: peer_id(&v.from_id),
            })
        }
        e::Update::ChatUserTyping(v)
            if matches!(v.action, e::SendMessageAction::SpeakingInGroupCallAction) =>
        {
            Some(Change::Speaking {
                chat: PeerId::chat(v.chat_id)?.bot_api_dialog_id()?,
                peer: peer_id(&v.from_id),
            })
        }
        _ => None,
    }
}
fn participant_input(dialog: i64) -> Option<e::InputPeer> {
    use grammers_session::types::{PeerId, PeerKind};
    let id = PeerId::from_bot_api_dialog_id(dialog)?;
    let bare = id.bare_id()?;
    // Data::GroupCall::requestUnknownParticipants resolves an identity
    // relative to this call, even if we have never opened that peer's dialog.
    Some(match id.kind() {
        PeerKind::User => t::InputPeerUser {
            user_id: bare,
            access_hash: 0,
        }
        .into(),
        PeerKind::Chat => t::InputPeerChat { chat_id: bare }.into(),
        PeerKind::Channel => t::InputPeerChannel {
            channel_id: bare,
            access_hash: 0,
        }
        .into(),
    })
}

pub(crate) const SPEAKER_LIMIT: usize = 50;

pub(super) async fn speakers(
    client: &Client,
    input: t::InputGroupCall,
    ids: Vec<i64>,
) -> Result<Loaded> {
    let requested = ids
        .iter()
        .copied()
        .filter_map(participant_input)
        .take(SPEAKER_LIMIT)
        .collect::<Vec<_>>();
    if requested.is_empty() {
        return Ok(Page::LiveSpeakers(Vec::new()).into());
    }
    let e::phone::GroupParticipants::Participants(data) = client
        .invoke(&f::phone::GetGroupParticipants {
            call: e::InputGroupCall::Call(input),
            ids: requested,
            sources: Vec::new(),
            offset: String::new(),
            limit: SPEAKER_LIMIT as i32,
        })
        .await?;
    let peers = peer_list(client, data.users, data.chats);
    let mut found = participants(data.participants, &peers);
    found.retain(|p| p.can_speak && ids.contains(&p.id));
    // This is a partial lookup. Its count cannot replace the total number
    // of participants and its result must not be treated as a full reload.
    Ok(Loaded {
        page: Page::LiveSpeakers(found),
        peers,
    })
}

fn participants(raw: Vec<e::GroupCallParticipant>, peers: &[super::Peer]) -> Vec<Participant> {
    let mut people: Vec<Participant> = Vec::new();
    for e::GroupCallParticipant::Participant(p) in raw {
        let user = peer_id(&p.peer);
        if p.left || user == i64::MIN || people.iter().any(|a| a.id == user) {
            continue;
        }
        let Some(peer) = peers
            .iter()
            .find(|a| a.id().bot_api_dialog_id() == Some(user))
        else {
            continue;
        };
        let name = match peer {
            grammers_client::peer::Peer::User(u) if u.deleted() => "Удалённый аккаунт".into(),
            grammers_client::peer::Peer::User(u) => u.full_name(),
            peer => peer.name().unwrap_or_default().to_owned(),
        };
        people.push(Participant {
            id: user,
            name,
            recent: p.date.max(p.active_date.unwrap_or_default()),
            can_speak: !p.muted || p.can_self_unmute,
        });
    }
    people.sort_by_key(|a| std::cmp::Reverse(a.recent));
    people
}

pub(super) async fn load(client: &Client, input: t::InputGroupCall) -> Result<Loaded> {
    // Data::GroupCall::reload uses three preview participants. The total is
    // participants_count, never the length of this slice.
    let id = input.id;
    let response = client
        .invoke(&f::phone::GetGroupCall {
            call: e::InputGroupCall::Call(input),
            limit: 3,
        })
        .await;
    let e::phone::GroupCall::Call(data) = match response {
        Ok(data) => data,
        Err(err) if err.is("GROUPCALL_INVALID") || err.is("GROUPCALL_FORBIDDEN") => {
            return Ok(Page::LiveCall(None).into());
        }
        Err(err) => return Err(err.into()),
    };
    let e::GroupCall::Call(call) = data.call else {
        return Ok(Page::LiveCall(None).into());
    };
    anyhow::ensure!(call.id == id && !call.conference, "Чат изменился");
    let peers = peer_list(client, data.users, data.chats);
    let people = participants(data.participants, &peers);
    let room = Snapshot {
        summary: Summary::from_call(&call),
        people,
    };
    Ok(Loaded {
        page: Page::LiveCall(Some(room)),
        peers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_uses_typed_call_participants_not_cached_profile_hashes() {
        assert!(
            matches!(participant_input(75),Some(e::InputPeer::User(p)) if p.user_id==75 && p.access_hash==0)
        );
        assert!(matches!(participant_input(-75),Some(e::InputPeer::Chat(p)) if p.chat_id==75));
        assert!(
            matches!(participant_input(-1_000_000_000_075),Some(e::InputPeer::Channel(p)) if p.channel_id==75 && p.access_hash==0)
        );
        assert!(participant_input(0).is_none());
    }

    fn call() -> t::GroupCall {
        t::GroupCall {
            join_muted: false,
            can_change_join_muted: false,
            join_date_asc: false,
            schedule_start_subscribed: false,
            can_start_video: false,
            record_video_active: false,
            rtmp_stream: false,
            listeners_hidden: false,
            conference: false,
            creator: false,
            messages_enabled: false,
            can_change_messages_enabled: false,
            min: false,
            id: 701,
            access_hash: 77,
            participants_count: 6,
            title: Some("Тема".into()),
            stream_dc_id: None,
            record_start_date: None,
            schedule_date: None,
            unmuted_video_count: None,
            unmuted_video_limit: 30,
            version: 20,
            invite_link: None,
            send_paid_messages_stars: None,
            default_send_as: None,
        }
    }

    #[test]
    fn push_maps_channel_or_basic_chat_without_confusing_conferences() {
        let update = |peer, call| {
            t::UpdateGroupCall {
                live_story: false,
                peer,
                call,
            }
            .into()
        };
        let channel: e::Peer = t::PeerChannel { channel_id: 88 }.into();
        let group: e::Peer = t::PeerChat { chat_id: 88 }.into();
        for (peer, expected) in [(channel, -1_000_000_000_088), (group, -88)] {
            let Some(Change::Updated(Some(id), info)) =
                change(&update(Some(peer.clone()), call().into()))
            else {
                panic!()
            };
            assert_eq!(
                (id, info.count, info.input.id, info.version),
                (expected, 6, 701, 20)
            );
            let end = t::GroupCallDiscarded {
                id: 701,
                access_hash: 77,
                duration: 37,
            };
            assert!(
                matches!(change(&update(Some(peer),end.into())),Some(Change::Ended(Some(id),701)) if id==expected)
            );
        }
        let conference = t::GroupCall {
            conference: true,
            ..call()
        };
        assert!(change(&update(None, conference.into())).is_none());
        let actor = t::PeerUser { user_id: 109 };
        let speak = t::UpdateChannelUserTyping {
            channel_id: 88,
            top_msg_id: None,
            from_id: actor.into(),
            action: e::SendMessageAction::SpeakingInGroupCallAction,
        };
        assert!(matches!(
            change(&speak.into()),
            Some(Change::Speaking {
                chat: -1_000_000_000_088,
                peer: 109
            })
        ));
    }
}
