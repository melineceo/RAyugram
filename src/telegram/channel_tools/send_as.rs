//! Publication identities. Message authors have their own list in Telegram,
//! separate from paid reaction identities and live stream participants.
use super::{Loaded, Page, peer_list, peer_name, raw_channel};
use crate::telegram::{attachments::Restrictions, peer_id};
use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DefaultAuthor {
    Personal,
    Anonymous,
}

// Main::SendAsPeers::shouldChoose, Data::CanSendAnything(peer, false)
// and PeerData::amAnonymous. A broadcast with signatures and a broadcast
// with signature *profiles* have different initial identities.
pub(super) fn availability(channel: &t::Channel, bans: Restrictions) -> Option<DefaultAuthor> {
    if channel.monoforum || channel.left && (!channel.has_link || channel.join_to_send) {
        return None;
    }
    let admin = channel
        .admin_rights
        .as_ref()
        .map(|e::ChatAdminRights::Rights(r)| r);
    if channel.broadcast {
        if !(channel.signatures || channel.signature_profiles)
            || !(channel.creator || admin.is_some_and(|r| r.post_messages))
        {
            return None;
        }
        return Some(if channel.signature_profiles {
            DefaultAuthor::Personal
        } else {
            DefaultAuthor::Anonymous
        });
    }
    if !channel.megagroup
        || !channel.creator
            && admin.is_none()
            && bans.other
            && bans.photos
            && bans.polls
            && bans.all_files()
            && super::channel_restricted(channel, |r| {
                r.send_messages || r.send_media || r.send_voices
            })
            && super::channel_restricted(channel, |r| {
                r.send_messages || r.send_media || r.send_roundvideos
            })
    {
        return None;
    }
    Some(if admin.is_some_and(|r| r.anonymous) {
        DefaultAuthor::Anonymous
    } else {
        DefaultAuthor::Personal
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Room {
    pub account: i64,
    pub generation: u64,
    pub chat: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Author {
    room: Room,
    id: i64,
    reference: PeerRef,
}

impl Author {
    pub(in crate::telegram) fn for_peer(
        self,
        peer: PeerRef,
        current: &(dyn Fn(i64, u64) -> bool + Sync),
    ) -> Result<e::InputPeer> {
        ensure!(
            current(self.room.account, self.room.generation)
                && peer.id.bot_api_dialog_id() == Some(self.room.chat),
            "Проверьте, от чьего имени отправляется сообщение."
        );
        self.input(self.room)
            .context("Выберите отправителя заново.")
    }

    pub(crate) fn id(self) -> i64 {
        self.id
    }

    fn input(self, room: Room) -> Option<e::InputPeer> {
        if self.room != room || room.account <= 0 || room.chat >= 0 {
            return None;
        }
        if self.id == room.account {
            return (self.reference.id == PeerId::self_user()).then_some(e::InputPeer::PeerSelf);
        }
        (self.reference.id.kind() == PeerKind::Channel
            && self.reference.id.bot_api_dialog_id() == Some(self.id))
        .then(|| self.reference.into())
    }

    #[cfg(test)]
    pub(crate) fn fixture(room: Room, channel: Option<i64>) -> Self {
        let id = channel.map_or_else(PeerId::self_user, PeerId::channel_unchecked);
        Self {
            room,
            id: if channel.is_some() {
                id.bot_api_dialog_id().unwrap()
            } else {
                room.account
            },
            reference: PeerRef {
                id,
                auth: Default::default(),
            },
        }
    }
}

/// A stale identity must fail the send rather than publish under another name.
pub(crate) fn input(
    author: Option<Author>,
    account: i64,
    generation: u64,
    chat: i64,
    direct: bool,
) -> Result<Option<e::InputPeer>, String> {
    author
        .map(|a| {
            a.input(Room {
                account,
                generation,
                chat,
            })
            .filter(|_| !direct)
            .ok_or_else(|| "Проверьте, от чьего имени отправляется сообщение.".to_owned())
        })
        .transpose()
}

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Personal,
    Anonymous,
    Channel(Option<i32>),
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub author: Author,
    pub title: String,
    pub kind: Kind,
    pub premium_required: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Request {
    pub room: Room,
    pub choose: Option<i64>,
    pub premium: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Reply {
    pub room: Room,
    pub rows: Vec<Row>,
    pub saved: Option<i64>,
}

fn save_request(
    peer: PeerRef,
    req: Request,
    rows: &[Row],
) -> Result<Option<f::messages::SaveDefaultSendAs>> {
    let Some(chosen) = req.choose else {
        return Ok(None);
    };
    ensure!(
        peer.id.kind() == PeerKind::Channel && peer.id.bot_api_dialog_id() == Some(req.room.chat),
        "Чат изменился."
    );
    let row = rows
        .iter()
        .find(|row| row.author.id == chosen)
        .filter(|_| rows.len() > 1)
        .context("Отправитель больше недоступен.")?;
    ensure!(
        req.premium || !row.premium_required,
        "Требуется Telegram Premium."
    );
    Ok(Some(f::messages::SaveDefaultSendAs {
        peer: peer.into(),
        send_as: row
            .author
            .input(req.room)
            .context("Отправитель изменился.")?,
    }))
}

async fn run(
    client: &Client,
    peer: PeerRef,
    req: Request,
    current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Loaded> {
    let room = req.room;
    let active = || current(room.account, room.generation);
    ensure!(
        active()
            && room.account > 0
            && peer.id.kind() == PeerKind::Channel
            && peer.id.bot_api_dialog_id() == Some(room.chat),
        "Чат недоступен."
    );
    let e::channels::SendAsPeers::Peers(data) = client
        .invoke(&f::channels::GetSendAs {
            for_paid_reactions: false,
            for_live_stories: false,
            peer: peer.into(),
        })
        .await?;
    let peers = peer_list(client, data.users, data.chats);
    let mut rows = Vec::<Row>::new();
    for e::SendAsPeer::Peer(item) in data.peers {
        let id = peer_id(&item.peer);
        if id == 0 || rows.iter().any(|row| row.author.id == id) {
            continue;
        }
        let (reference, title, kind) = if id == room.account {
            (
                PeerRef {
                    id: PeerId::self_user(),
                    auth: Default::default(),
                },
                String::new(),
                Kind::Personal,
            )
        } else {
            let Some(p) = peers
                .iter()
                .find(|p| p.id().bot_api_dialog_id() == Some(id))
            else {
                continue;
            };
            let Some(channel) = raw_channel(p) else {
                continue;
            };
            let Some(reference) = p.to_ref().await.map_err(anyhow::Error::from_boxed)? else {
                continue;
            };
            let kind = if channel.megagroup {
                Kind::Anonymous
            } else {
                Kind::Channel(channel.participants_count)
            };
            (reference, peer_name(p), kind)
        };
        let author = Author {
            room,
            id,
            reference,
        };
        if author.input(room).is_some() {
            rows.push(Row {
                author,
                title,
                kind,
                premium_required: item.premium_required,
            });
        }
    }
    // Re-read the server list when applying a selection: the user may have
    // lost permission to post in that channel while the chooser was open.
    if let Some(change) = save_request(peer, req, &rows)? {
        ensure!(active(), "Аккаунт изменился.");
        ensure!(
            client.invoke(&change).await?,
            "Не удалось сохранить отправителя."
        );
    }
    ensure!(active(), "Аккаунт изменился.");
    Ok(Loaded {
        page: Page::SendAs(Reply {
            room,
            rows,
            saved: req.choose,
        }),
        peers,
    })
}

pub(super) async fn load(
    client: &Client,
    peer: PeerRef,
    request: Request,
    current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Loaded> {
    tokio::time::timeout(Duration::from_secs(20), run(client, peer, request, current))
        .await
        .context("Нет ответа от Telegram.")?
}

#[cfg(test)]
mod tests;
