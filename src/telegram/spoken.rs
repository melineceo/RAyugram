//! Content receipts and transcription of voice and round video messages.
//! Neither of these operations advances the read cursor of a conversation.
use super::{Client, PeerId, PeerRef, SqliteSession, display_error, story_peer, tl};
use grammers_session::types::PeerKind;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Request {
    Trials,
    Listen(i64, i32),
    Transcribe(i64, i32),
}

impl Request {
    pub(super) fn chat(self) -> Option<i64> {
        match self {
            Self::Trials => None,
            Self::Listen(c, _) | Self::Transcribe(c, _) => Some(c),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Trials {
    pub count: i32,
    pub until: i32,
    pub max: i32,
    pub level: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct Transcript {
    pub token: i64,
    pub pending: bool,
    pub text: String,
    pub remains: Option<i32>,
    pub until: Option<i32>,
}

#[derive(Clone, Debug)]
pub(crate) enum Reply {
    Trials(Trials),
    // A global account message id only identifies non-channel messages.
    Listened {
        chat: Option<i64>,
        ids: Vec<i32>,
    },
    Transcript {
        chat: i64,
        message: i32,
        result: Result<Transcript, String>,
        update: bool,
    },
}

pub(super) fn change(raw: &tl::enums::Update) -> Option<Reply> {
    use tl::enums::Update;
    match raw {
        Update::ReadMessagesContents(data) => Some(Reply::Listened {
            chat: None,
            ids: data.messages.clone(),
        }),
        Update::ChannelReadMessagesContents(data) => Some(Reply::Listened {
            chat: Some(PeerId::channel(data.channel_id)?.bot_api_dialog_id()?),
            ids: data.messages.clone(),
        }),
        Update::TranscribedAudio(data) => Some(Reply::Transcript {
            chat: PeerId::from(data.peer.clone()).bot_api_dialog_id()?,
            message: data.msg_id,
            update: true,
            result: Ok(Transcript {
                token: data.transcription_id,
                pending: data.pending,
                text: data.text.clone(),
                remains: None,
                until: None,
            }),
        }),
        _ => None,
    }
}

pub(super) async fn handle(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    active: &AtomicU64,
    generation: u64,
    request: Request,
) -> Option<Reply> {
    if active.load(Ordering::SeqCst) != generation {
        return None;
    }
    if matches!(request, Request::Trials) {
        let values = super::channel_settings::config_numbers(client).await;
        let get = |key: &str, default: i32| values.get(key).copied().unwrap_or(default).max(0);
        return Some(Reply::Trials(Trials {
            count: get("transcribe_audio_trial_weekly_number", 0),
            until: get("transcribe_audio_trial_cooldown_until", 0),
            max: get("transcribe_audio_trial_duration_max", 300),
            level: get("group_transcribe_level_min", 6),
        }));
    }
    let chat = request.chat()?;
    let peer = story_peer(session, cached, chat).await;
    if active.load(Ordering::SeqCst) != generation {
        return None;
    }
    match request {
        Request::Listen(_, message) if message > 0 => {
            let peer = peer.ok()?;
            let id = vec![message];
            if peer.id.kind() == PeerKind::Channel {
                client
                    .invoke(&tl::functions::channels::ReadMessageContents {
                        channel: peer.into(),
                        id,
                    })
                    .await
                    .ok()?;
            } else {
                client
                    .invoke(&tl::functions::messages::ReadMessageContents { id })
                    .await
                    .ok()?;
            }
            Some(Reply::Listened {
                chat: Some(chat),
                ids: vec![message],
            })
        }
        Request::Transcribe(_, message) if message > 0 => {
            let result = async {
                let peer = peer?;
                let tl::enums::messages::TranscribedAudio::Audio(data) = client
                    .invoke(&tl::functions::messages::TranscribeAudio {
                        peer: peer.into(),
                        msg_id: message,
                    })
                    .await?;
                Ok::<_, anyhow::Error>(Transcript {
                    token: data.transcription_id,
                    pending: data.pending,
                    text: data.text,
                    remains: data.trial_remains_num,
                    until: data.trial_remains_until_date,
                })
            }
            .await
            .map_err(|error| display_error(&error));
            Some(Reply::Transcript {
                chat,
                message,
                result,
                update: false,
            })
        }
        _ => None,
    }
}
