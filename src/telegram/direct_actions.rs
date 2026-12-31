//! Messages sent to a channel use a parent inbox and one saved dialog
//! per sender. A ban belongs to the linked broadcast, not to that inbox.
use super::{channel_tools, group_admin};
use anyhow::{Context, Result, ensure};
use grammers_client::Client;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Inspect,
    Restrict(bool),
    Unread(bool),
    Remove,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Effect {
    Access(Option<bool>),
    Unread(bool),
    Removed,
}

#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub inbox: i64,
    pub broadcast: i64,
    pub id: i64,
    pub peer: e::InputPeer,
    pub top: i32,
}

fn channel_id(id: i64) -> Option<i64> {
    (id > 0)
        .then(|| PeerId::channel_unchecked(id))
        .and_then(|p| p.bot_api_dialog_id())
}

fn topic_id(peer: &e::InputPeer) -> Option<i64> {
    match peer {
        e::InputPeer::User(v) => Some(v.user_id),
        e::InputPeer::UserFromMessage(v) => Some(v.user_id),
        e::InputPeer::Channel(v) => channel_id(v.channel_id),
        e::InputPeer::ChannelFromMessage(v) => channel_id(v.channel_id),
        _ => None,
    }
}

pub(crate) fn matches_sender(inbox: i64, sender: i64, peer: &e::InputPeer) -> bool {
    if sender == 0 || sender == inbox || topic_id(peer) != Some(sender) {
        return false;
    }
    match peer {
        e::InputPeer::UserFromMessage(p) => p.msg_id > 0 && topic_id(&p.peer) == Some(inbox),
        e::InputPeer::ChannelFromMessage(p) => p.msg_id > 0 && topic_id(&p.peer) == Some(inbox),
        _ => true,
    }
}

impl Target {
    fn valid(&self, account: i64, parent: &e::InputPeer, channel: &e::InputPeer) -> bool {
        if self.top <= 0
            || self.id == account
            || self.id == 0
            || self.inbox == self.broadcast
            || !matches!(parent, e::InputPeer::Channel(_))
            || !matches!(channel, e::InputPeer::Channel(_))
            || topic_id(parent) != Some(self.inbox)
            || topic_id(channel) != Some(self.broadcast)
            || topic_id(&self.peer) != Some(self.id)
        {
            return false;
        }
        match &self.peer {
            e::InputPeer::UserFromMessage(p) => {
                p.msg_id == self.top && topic_id(&p.peer) == Some(self.inbox)
            }
            e::InputPeer::ChannelFromMessage(p) => {
                p.msg_id == self.top && topic_id(&p.peer) == Some(self.inbox)
            }
            _ => true,
        }
    }

    fn remove(&self, parent: e::InputPeer) -> f::messages::DeleteSavedHistory {
        f::messages::DeleteSavedHistory {
            parent_peer: Some(parent),
            peer: self.peer.clone(),
            max_id: 0,
            min_date: None,
            max_date: None,
        }
    }

    fn mark(&self, parent: e::InputPeer, unread: bool) -> f::messages::MarkDialogUnread {
        f::messages::MarkDialogUnread {
            parent_peer: Some(parent),
            unread,
            peer: t::InputDialogPeer {
                peer: self.peer.clone(),
            }
            .into(),
        }
    }

    fn read(&self, parent: e::InputPeer) -> f::messages::ReadSavedHistory {
        f::messages::ReadSavedHistory {
            parent_peer: parent,
            peer: self.peer.clone(),
            max_id: self.top,
        }
    }
}

fn restriction(kick: bool, user: bool) -> e::ChatBannedRights {
    let mut rights = group_admin::unrestricted();
    if kick {
        rights.view_messages = true;
        rights.until_date = i32::MAX;
        if user {
            rights.send_stickers = true;
            rights.send_gifs = true;
            rights.send_games = true;
            rights.send_inline = true;
            rights.send_photos = true;
            rights.send_videos = true;
            rights.send_roundvideos = true;
            rights.send_audios = true;
            rights.send_voices = true;
            rights.send_docs = true;
            rights.send_plain = true;
            rights.embed_links = true;
        }
    }
    rights.into()
}

// Do not offer a ban for an owner, an administrator we cannot edit,
// or a participant whose restrictions we failed to fetch.
async fn access(
    client: &Client,
    broadcast: PeerRef,
    target: &Target,
    owner: bool,
) -> Result<Option<bool>> {
    use e::ChannelParticipant as P;
    let result = client
        .invoke(&f::channels::GetParticipant {
            channel: broadcast.into(),
            participant: target.peer.clone(),
        })
        .await;
    let data = match result {
        Ok(e::channels::ChannelParticipant::Participant(data)) => data,
        Err(e) if e.is("USER_NOT_PARTICIPANT") => return Ok(Some(false)),
        Err(e) => return Err(e.into()),
    };
    Ok(match data.participant {
        P::Creator(_) | P::ParticipantSelf(_) => None,
        P::Admin(p) if !owner && !p.can_edit => None,
        P::Banned(p) => {
            let e::ChatBannedRights::Rights(rights) = p.banned_rights;
            Some(rights.view_messages)
        }
        _ => Some(false),
    })
}

pub(super) async fn execute(
    client: &Client,
    account: i64,
    inbox: PeerRef,
    channel: PeerRef,
    target: &Target,
    action: Action,
    current: impl Fn() -> bool,
) -> Result<Effect> {
    let unavailable = "Чат недоступен";
    let parent = e::InputPeer::from(inbox);
    ensure!(
        current() && target.valid(account, &parent, &channel.into()),
        "{unavailable}"
    );
    let broadcast = super::resolve::peer(client, channel).await?;
    let c = channel_tools::raw_channel(&broadcast).context(unavailable)?;
    let admin = c
        .admin_rights
        .as_ref()
        .map(|e::ChatAdminRights::Rights(r)| r);
    ensure!(
        current()
            && c.broadcast
            && !c.left
            && !c.min
            && c.linked_monoforum_id.and_then(channel_id) == Some(target.inbox)
            && (c.creator || admin.is_some_and(|r| r.manage_direct_messages)),
        "{unavailable}"
    );
    match action {
        Action::Inspect | Action::Restrict(_) => {
            let kicked = if c.creator || admin.is_some_and(|r| r.ban_users) {
                access(client, channel, target, c.creator).await?
            } else {
                None
            };
            if let Action::Restrict(kick) = action {
                ensure!(
                    current() && kicked == Some(!kick),
                    "Права участника изменились"
                );
                client
                    .invoke(&f::channels::EditBanned {
                        channel: channel.into(),
                        participant: target.peer.clone(),
                        banned_rights: restriction(kick, target.id > 0),
                    })
                    .await?;
                return Ok(Effect::Access(Some(kick)));
            }
            Ok(Effect::Access(kicked))
        }
        Action::Unread(unread) => {
            if !unread {
                ensure!(
                    client.invoke(&target.read(parent.clone())).await?,
                    "Сообщения не отмечены прочитанными"
                );
            }
            ensure!(
                current() && client.invoke(&target.mark(parent, unread)).await?,
                "Telegram не подтвердил изменение"
            );
            Ok(Effect::Unread(unread))
        }
        Action::Remove => {
            // Check that the dialog being confirmed has not been replaced by a newer one.
            let response = client
                .invoke(&f::messages::GetSavedDialogsById {
                    parent_peer: Some(parent.clone()),
                    ids: vec![target.peer.clone()],
                })
                .await?;
            let rows = match response {
                e::messages::SavedDialogs::Dialogs(v) => v.dialogs,
                e::messages::SavedDialogs::Slice(v) => v.dialogs,
                _ => Vec::new(),
            };
            ensure!(
                rows.iter()
                    .any(|v| matches!(v,e::SavedDialog::MonoForumDialog(d)
                if super::peer_id(&d.peer)==target.id && d.top_message==target.top)),
                "Переписка изменилась"
            );
            let delete = target.remove(parent);
            loop {
                ensure!(current(), "Сеанс изменился");
                let e::messages::AffectedHistory::History(change) = client.invoke(&delete).await?;
                if change.offset <= 0 {
                    break;
                }
            }
            Ok(Effect::Removed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: i64) -> e::InputPeer {
        t::InputPeerChannel {
            channel_id: id,
            access_hash: 842,
        }
        .into()
    }

    #[test]
    fn direct_actions_scoped_to_both_inbox_and_sender() {
        let parent = channel(100);
        let target = Target {
            inbox: channel_id(100).unwrap(),
            broadcast: channel_id(101).unwrap(),
            id: 17,
            peer: t::InputPeerUser {
                user_id: 17,
                access_hash: 1,
            }
            .into(),
            top: 34,
        };
        assert!(target.valid(1, &parent, &channel(101)));
        assert!(!target.valid(17, &parent, &channel(101)));
        assert!(!target.valid(1, &channel(101), &parent));
        assert!(!target.valid(1, &parent, &parent));
        let remove = target.remove(parent.clone());
        assert_eq!(remove.parent_peer, Some(parent.clone()));
        assert_eq!(remove.peer, target.peer);
        assert_eq!(remove.max_id, 0);
        let read = target.read(parent.clone());
        assert_eq!(read.max_id, 34);
        assert_eq!(read.parent_peer, parent);
        assert_eq!(read.peer, target.peer);
        let mark = target.mark(parent.clone(), true);
        assert!(mark.unread);
        assert_eq!(mark.parent_peer, Some(parent));
        assert!(matches!(mark.peer,e::InputDialogPeer::Peer(p) if p.peer==target.peer));
    }

    #[test]
    fn direct_actions_ban_and_unban_have_distinct_restrictions() {
        let e::ChatBannedRights::Rights(kick) = restriction(true, true);
        assert!(kick.view_messages && kick.send_photos && kick.embed_links && kick.send_plain);
        assert_eq!(kick.until_date, i32::MAX);
        let e::ChatBannedRights::Rights(channel) = restriction(true, false);
        assert!(channel.view_messages && !channel.send_plain);
        let e::ChatBannedRights::Rights(none) = restriction(false, true);
        assert_eq!(none, group_admin::unrestricted());
    }
}
