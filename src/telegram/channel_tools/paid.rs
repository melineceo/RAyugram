//! Metadata and delivery for Stars on channel posts. Preparing the box
//! is read-only. Privacy-only changes use a different Telegram method.
use super::{Loaded, Page, peer_list};
use crate::{
    reactions::model::ReactionsUpdate,
    telegram::{peer_id, reactions, store_settings},
};
use anyhow::{Context, Result, ensure};
use grammers_client::{Client, peer::Peer};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};

#[derive(Clone, Debug)]
pub struct Request {
    pub account: i64,
    pub generation: u64,
    pub message: i32,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub enum Action {
    Prepare {
        source: i64,
        channel: Option<PeerRef>,
    },
    Deliver {
        count: i32,
        privacy: Option<e::PaidReactionPrivacy>,
    },
}

#[derive(Clone, Debug)]
pub struct Sender {
    pub id: i64,
    pub privacy: e::PaidReactionPrivacy,
    pub premium_required: bool,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub maximum: i32,
    pub balance: String,
    pub available: i64,
    pub default: i64,
    pub send_as: Vec<Sender>,
    pub people: Vec<Peer>,
    pub latest: Option<ReactionsUpdate>,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Options(Box<Options>),
    Done(Option<ReactionsUpdate>),
}

fn shown_id(value: &e::PaidReactionPrivacy, account: i64) -> Option<i64> {
    use e::{InputPeer as I, PaidReactionPrivacy as P};
    match value {
        P::Anonymous => Some(0),
        P::Default => Some(account),
        P::Peer(v) => match &v.peer {
            I::PeerSelf => Some(account),
            I::User(p) => Some(p.user_id),
            I::Chat(p) => PeerId::chat(p.chat_id)?.bot_api_dialog_id(),
            I::Channel(p) => PeerId::channel(p.channel_id)?.bot_api_dialog_id(),
            _ => None,
        },
    }
}

fn privacy_update(value: e::Updates) -> Option<e::PaidReactionPrivacy> {
    let changes = match value {
        e::Updates::Updates(d) => d.updates,
        e::Updates::Combined(d) => d.updates,
        e::Updates::UpdateShort(d) => vec![d.update],
        _ => return None,
    };
    changes.into_iter().rev().find_map(|item| match item {
        e::Update::PaidReactionPrivacy(p) => Some(p.private),
        _ => None,
    })
}

fn decode_reactions(
    client: &Client,
    peer: PeerRef,
    message: i32,
    raw: e::Updates,
    peers: &mut Vec<Peer>,
) -> Option<ReactionsUpdate> {
    let batch = reactions::ReactionBatch::from_rpc(raw)?;
    peers.extend(peer_list(client, batch.users, batch.chats));
    let row =
        batch.updates.into_iter().rev().find(|u| {
            u.msg_id == message && Some(peer_id(&u.peer)) == peer.id.bot_api_dialog_id()
        })?;
    let e::MessageReactions::Reactions(reactions) = row.reactions;
    Some(reactions::update_from_tl(&reactions))
}

async fn prepare(
    client: &Client,
    peer: PeerRef,
    channel: Option<PeerRef>,
    account: i64,
    message: i32,
) -> Result<Loaded> {
    // As in ShowPaidReactionDetails, use the original channel's send-as
    // identities for its post at the top of the linked discussion.
    let send_as_req = f::channels::GetSendAs {
        for_paid_reactions: true,
        for_live_stories: false,
        peer: channel.unwrap_or(peer).into(),
    };
    let balance_req = f::payments::GetStarsStatus {
        ton: false,
        peer: e::InputPeer::PeerSelf,
    };
    let (status, private, allowed, latest) = tokio::join!(
        client.invoke(&balance_req),
        client.invoke(&f::messages::GetPaidReactionPrivacy {}),
        client.invoke(&send_as_req),
        reactions::get_messages_reactions(client, peer, vec![message]),
    );
    let e::payments::StarsStatus::Status(status) = status?;
    let e::StarsAmount::Amount(amount) = &status.balance else {
        anyhow::bail!("Ожидался баланс звёзд")
    };
    let available = amount
        .amount
        .saturating_sub(i64::from(amount.nanos < 0))
        .max(0);
    let balance = store_settings::stars_number(&status.balance, false);
    let maximum = 10_000; // Replaced by appConfig when the chooser opens.
    // An unavailable privacy choice cannot silently become a public reaction.
    let privacy = privacy_update(private?).context("Не удалось загрузить видимость реакции")?;
    let default = shown_id(&privacy, account).context("Не удалось определить отправителя")?;
    let mut send_as = vec![Sender {
        id: account,
        privacy: e::PaidReactionPrivacy::Default,
        premium_required: false,
    }];
    let mut peers = Vec::new();
    if let Ok(e::channels::SendAsPeers::Peers(data)) = allowed {
        peers = peer_list(client, data.users, data.chats);
        for e::SendAsPeer::Peer(opt) in data.peers {
            let id = peer_id(&opt.peer);
            if id == 0 || send_as.iter().any(|sender| sender.id == id) {
                continue;
            }
            let Some(p) = peers
                .iter()
                .find(|p| p.id().bot_api_dialog_id() == Some(id))
            else {
                continue;
            };
            let Ok(Some(reference)) = p.to_ref().await else {
                continue;
            };
            let privacy = e::PaidReactionPrivacy::Peer(t::PaidReactionPrivacyPeer {
                peer: reference.into(),
            });
            send_as.push(Sender {
                id,
                privacy,
                premium_required: opt.premium_required,
            });
        }
    }
    let latest = latest
        .ok()
        .and_then(|raw| decode_reactions(client, peer, message, raw, &mut peers));
    if default != 0 && !send_as.iter().any(|p| p.id == default) {
        send_as.push(Sender {
            id: default,
            privacy,
            premium_required: false,
        });
    }
    let options = Options {
        maximum,
        balance,
        available,
        default,
        send_as,
        people: peers.clone(),
        latest,
    };
    Ok(Loaded {
        page: Page::Paid(Reply::Options(Box::new(options))),
        peers,
    })
}

// Telegram requires a recent timestamp in the upper half of this
// identifier. The lower half differentiates independent sends in one second.
fn random_id() -> i64 {
    let stamp = chrono::Utc::now().timestamp() as u64;
    ((stamp << 32) | (uuid::Uuid::new_v4().as_u128() as u64 & 0xffff_fffc)) as i64
}
enum Method {
    Send(f::messages::SendPaidReaction),
    Privacy(f::messages::TogglePaidReactionPrivacy),
}

fn method(
    peer: PeerRef,
    message: i32,
    count: i32,
    privacy: Option<e::PaidReactionPrivacy>,
) -> Result<Method> {
    ensure!(
        peer.id.kind() == PeerKind::Channel && message > 0 && count >= 0,
        "Реакция недоступна"
    );
    if count == 0 {
        Ok(Method::Privacy(f::messages::TogglePaidReactionPrivacy {
            peer: peer.into(),
            msg_id: message,
            private: privacy.context("Не выбрана видимость реакции")?,
        }))
    } else {
        Ok(Method::Send(f::messages::SendPaidReaction {
            peer: peer.into(),
            msg_id: message,
            count,
            random_id: random_id(),
            private: privacy,
        }))
    }
}

pub(super) async fn load(client: &Client, peer: PeerRef, request: Request) -> Result<Loaded> {
    ensure!(
        request.account > 0 && request.message > 0 && peer.id.kind() == PeerKind::Channel,
        "Реакция недоступна"
    );
    let message = request.message;
    let mut peers = Vec::new();
    let raw = match request.action {
        Action::Prepare { channel, .. } => {
            return prepare(client, peer, channel, request.account, message).await;
        }
        Action::Deliver { count, privacy } => match method(peer, message, count, privacy)? {
            Method::Privacy(query) => {
                ensure!(
                    client.invoke(&query).await?,
                    "Не удалось обновить видимость реакции"
                );
                reactions::get_messages_reactions(client, peer, vec![message])
                    .await
                    .ok()
            }
            Method::Send(mut query) => {
                // A timeout can follow a successful charge. A new id is
                // only safe after an explicit RANDOM_ID_EXPIRED refusal.
                Some(match client.invoke(&query).await {
                    Err(grammers_mtsender::InvocationError::Rpc(e))
                        if e.name == "RANDOM_ID_EXPIRED" =>
                    {
                        query.random_id = random_id();
                        client.invoke(&query).await?
                    }
                    other => other?,
                })
            }
        },
    };
    let update = raw.and_then(|raw| decode_reactions(client, peer, message, raw, &mut peers));
    Ok(Loaded {
        page: Page::Paid(Reply::Done(update)),
        peers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_privacy_anonymity_and_channel_are_distinct() {
        use e::PaidReactionPrivacy as P;
        assert_eq!(shown_id(&P::Default, 42), Some(42));
        assert_eq!(shown_id(&P::Anonymous, 42), Some(0));
        let channel = P::Peer(t::PaidReactionPrivacyPeer {
            peer: e::InputPeer::Channel(t::InputPeerChannel {
                channel_id: 74,
                access_hash: 123,
            }),
        });
        assert_eq!(shown_id(&channel, 42), Some(-1_000_000_000_074));
        let hidden = privacy_update(e::Updates::UpdateShort(t::UpdateShort {
            date: 1,
            update: e::Update::PaidReactionPrivacy(t::UpdatePaidReactionPrivacy {
                private: P::Anonymous,
            }),
        }))
        .unwrap();
        assert!(matches!(hidden, P::Anonymous));
    }

    #[test]
    fn price_and_private_flag_are_separate_and_zero_never_charges() {
        use e::PaidReactionPrivacy as P;
        let peer = PeerRef {
            id: PeerId::channel(73).unwrap(),
            auth: grammers_session::types::PeerAuth::from_hash(123),
        };
        let before = chrono::Utc::now().timestamp();
        let Method::Send(send) = method(peer, 53, 550, Some(P::Anonymous)).unwrap() else {
            panic!()
        };
        assert_eq!((send.msg_id, send.count), (53, 550));
        assert!(matches!(send.private, Some(P::Anonymous)));
        assert!(matches!(send.peer,e::InputPeer::Channel(c) if c.channel_id==73));
        assert!((before..=chrono::Utc::now().timestamp()).contains(&(send.random_id >> 32)));
        assert_eq!(send.random_id & 3, 0);
        assert!(
            matches!(method(peer,53,1,None).unwrap(),Method::Send(q) if q.private.is_none() && q.count==1)
        );
        assert!(
            matches!(method(peer,53,0,Some(P::Default)).unwrap(),Method::Privacy(q) if q.msg_id==53 && matches!(q.private,P::Default))
        );
        assert!(method(peer, 53, 0, None).is_err());
        assert!(method(peer, 53, -1, None).is_err());
        assert!(method(peer, -5, 1, None).is_err());
        assert!(
            method(
                PeerRef {
                    id: PeerId::user(93).unwrap(),
                    ..peer
                },
                52,
                1,
                None
            )
            .is_err()
        );
    }
}
