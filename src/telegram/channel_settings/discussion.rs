//! The discussion picker has a separate, explicit confirmation step. Selecting
//! an existing supergroup only changes the draft. Migration and creation return
//! a new peer, whereas the link itself belongs to EditPeerInfoBox::save.
use super::*;
use crate::telegram::settings_profile::photo::Upload;

#[derive(Clone, Debug)]
pub struct Group {
    pub peer: PeerRef,
    pub title: String,
    pub username: Option<String>,
    pub raw: Option<Peer>,
    pub hidden: bool,
    pub forum: bool,
}

impl Group {
    fn from_peer(peer: PeerRef, raw: Peer, hidden: bool, forum: bool) -> Self {
        let username = raw
            .username()
            .filter(|s| !s.is_empty())
            .or_else(|| raw.usernames().into_iter().find(|s| !s.is_empty()))
            .map(str::to_owned);
        Self {
            peer,
            title: raw.name().unwrap_or_default().into(),
            username,
            raw: Some(raw),
            hidden,
            forum,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Groups,
    Inspect(PeerRef),
    Migrate(PeerRef),
    Create {
        title: String,
        about: String,
        photo: Option<Upload>,
    },
}

#[derive(Clone, Debug)]
pub enum Page {
    Groups(Vec<Group>),
    Confirm(Group),
    Selected(Group, Option<String>),
}

impl Page {
    pub(in crate::telegram) fn peers(&self) -> Vec<Peer> {
        let groups = match self {
            Self::Groups(v) => v.as_slice(),
            Self::Confirm(one) | Self::Selected(one, _) => std::slice::from_ref(one),
        };
        groups.iter().filter_map(|g| g.raw.clone()).collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub previous: Option<PeerId>,
    pub target: Option<PeerRef>,
    pub reveal_history: bool,
}

impl Change {
    pub(super) fn between(a: &Manage, b: &Manage) -> Option<Self> {
        let previous = a.discussion.as_ref().map(|g| g.peer.id);
        let target = b.discussion.as_ref().map(|g| g.peer);
        (previous != target.map(|g| g.id)).then_some(Self {
            previous,
            target,
            reveal_history: b.discussion.as_ref().is_some_and(|g| g.hidden),
        })
    }

    pub(super) fn rpc(self, original: &Manage) -> Result<f::channels::SetDiscussionGroup> {
        ensure!(
            original.edit_discussion
                && original.peer.id.kind() == PeerKind::Channel
                && (original.broadcast || self.target.is_none() && self.previous.is_some()),
            "Нельзя изменить группу обсуждения"
        );
        ensure!(
            original.discussion.as_ref().map(|g| g.peer.id) == self.previous,
            "Связь с группой изменилась. Откройте настройки заново."
        );
        ensure!(
            self.target
                .is_none_or(|p| p.id.kind() == PeerKind::Channel && p.id != original.peer.id),
            "Группа недоступна"
        );
        let input = self
            .target
            .map(Into::into)
            .unwrap_or(e::InputChannel::Empty);
        let owner = original.peer.into();
        let (broadcast, group) = if original.broadcast {
            (owner, input)
        } else {
            (input, owner)
        };
        Ok(f::channels::SetDiscussionGroup { broadcast, group })
    }

    pub(super) async fn apply(self, client: &Client, original: &Manage) -> Result<()> {
        let rpc = self.rpc(original)?;
        if let Some(target) = self.target {
            let next = inspect(client, target).await?;
            ensure!(
                !next.forum,
                "Группу с темами нельзя использовать для обсуждений"
            );
            if next.hidden {
                ensure!(
                    self.reveal_history,
                    "Видимость истории изменилась. Выберите группу заново."
                );
                client
                    .invoke(&f::channels::TogglePreHistoryHidden {
                        channel: target.into(),
                        enabled: false,
                    })
                    .await?;
            }
        }
        ensure!(
            client.invoke(&rpc).await?,
            "Telegram не сохранил группу обсуждения"
        );
        Ok(())
    }
}

pub(super) fn editable(
    channel: &t::Channel,
    rights: &super::super::channel_tools::MenuRights,
    hidden: bool,
    can_edit_history: bool,
) -> bool {
    if channel.broadcast {
        rights.edit_info
    } else {
        channel.megagroup
            && rights.pin_messages
            && (channel.creator || channel.admin_rights.is_some())
            && (!hidden || can_edit_history)
    }
}

pub(super) async fn linked(client: &Client, chats: &[e::Chat], id: Option<i64>) -> Option<Group> {
    let id = id?;
    let chat = chats
        .iter()
        .find(|raw| match raw {
            e::Chat::Channel(c) => c.id == id,
            e::Chat::ChannelForbidden(c) => c.id == id,
            _ => false,
        })?
        .clone();
    let forum = matches!(&chat,e::Chat::Channel(c) if c.forum);
    let raw = Peer::from_raw(client, chat);
    let peer = raw.to_ref().await.ok().flatten()?;
    Some(Group::from_peer(peer, raw, false, forum))
}

async fn list(client: &Client) -> Result<Vec<Group>> {
    let response = client
        .invoke(&f::channels::GetGroupsForDiscussion {})
        .await?;
    let chats = match response {
        e::messages::Chats::Chats(v) => v.chats,
        e::messages::Chats::Slice(v) => v.chats,
    };
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    for chat in chats {
        let (basic, forum) = match &chat {
            e::Chat::Channel(c) if c.megagroup => (false, c.forum),
            e::Chat::Chat(c) if !c.deactivated && c.migrated_to.is_none() => (true, false),
            _ => continue,
        };
        let raw = Peer::from_raw(client, chat);
        if let Ok(Some(peer)) = raw.to_ref().await
            && seen.insert(peer.id)
        {
            groups.push(Group::from_peer(peer, raw, basic, forum));
        }
    }
    Ok(groups)
}

async fn inspect(client: &Client, peer: PeerRef) -> Result<Group> {
    ensure!(peer.id.kind() == PeerKind::Channel, "Группа недоступна");
    let (data, _, chats) = full(client, peer).await?;
    let full = data.context("Не удалось получить информацию о группе")?;
    let raw = chats
        .into_iter()
        .find(|c| {
            matches!(c,e::Chat::Channel(c)
        if c.megagroup && c.id==peer.id.bare_id_unchecked())
        })
        .context("Группа недоступна")?;
    let forum = matches!(&raw,e::Chat::Channel(c) if c.forum);
    Ok(Group::from_peer(
        peer,
        Peer::from_raw(client, raw),
        full.hidden_prehistory,
        forum,
    ))
}

fn creation(title: String, about: String, ttl: i32) -> Result<f::channels::CreateChannel> {
    let title = title.trim();
    let about = about.trim();
    ensure!(
        !title.is_empty()
            && title.encode_utf16().count() <= 128
            && about.encode_utf16().count() <= 255,
        "Проверьте название и описание группы"
    );
    Ok(f::channels::CreateChannel {
        broadcast: false,
        megagroup: true,
        for_import: false,
        forum: false,
        title: title.into(),
        about: about.into(),
        geo_point: None,
        address: None,
        ttl_period: Some(ttl),
    })
}

pub(super) async fn load(client: &Client, channel: PeerRef, request: Request) -> Result<Page> {
    match request {
        Request::Groups => Ok(Page::Groups(list(client).await?)),
        Request::Inspect(peer) => Ok(Page::Confirm(inspect(client, peer).await?)),
        Request::Migrate(peer) => {
            let owner = manage(client, channel).await?;
            ensure!(
                owner.broadcast && owner.edit_discussion,
                "Нельзя изменить группу обсуждения"
            );
            ensure!(
                peer.id.kind() == PeerKind::Chat
                    && list(client).await?.iter().any(|g| g.peer.id == peer.id),
                "Группа недоступна"
            );
            let (raw, peer) = basic::upgrade(client, peer).await?;
            Ok(Page::Selected(
                Group::from_peer(peer, raw, true, false),
                None,
            ))
        }
        Request::Create {
            title,
            about,
            photo,
        } => {
            let owner = manage(client, channel).await?;
            ensure!(
                owner.broadcast && owner.edit_discussion,
                "Нельзя изменить группу обсуждения"
            );
            let e::DefaultHistoryTtl::Ttl(ttl) =
                client.invoke(&f::messages::GetDefaultHistoryTtl {}).await?;
            let rpc = creation(title, about, ttl.period)?;
            let picture = match photo {
                Some(upload) => Some(
                    upload
                        .chat_photo(client)
                        .await
                        .map_err(anyhow::Error::msg)?,
                ),
                None => None,
            };
            let chats = match client.invoke(&rpc).await? {
                e::Updates::Updates(v) => v.chats,
                e::Updates::Combined(v) => v.chats,
                _ => Vec::new(),
            };
            let raw = chats
                .into_iter()
                .find(
                    |chat| matches!(chat,e::Chat::Channel(c) if c.megagroup && c.creator && !c.min),
                )
                .context("Откройте созданную группу заново")?;
            let raw = Peer::from_raw(client, raw);
            let peer = raw
                .to_ref()
                .await
                .map_err(anyhow::Error::msg)?
                .context("Откройте созданную группу заново")?;
            // Never repeat a successful CreateChannel just because its cover failed.
            let warning = if let Some(photo) = picture {
                client
                    .invoke(&f::channels::EditPhoto {
                        channel: peer.into(),
                        photo,
                    })
                    .await
                    .err()
                    .map(|err| err.to_string())
            } else {
                None
            };
            Ok(Page::Selected(
                Group::from_peer(peer, raw, true, false),
                warning,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discussion_chat_is_always_a_megagroup_and_inherits_the_default_ttl() {
        assert!(creation("  ".into(), String::new(), 0).is_err());
        let rpc = creation("  Test Chat ".into(), "About".into(), 3600).unwrap();
        assert_eq!(rpc.title, "Test Chat");
        assert!(!rpc.forum && !rpc.broadcast && rpc.megagroup);
        assert_eq!(rpc.ttl_period, Some(3600));
    }
}
