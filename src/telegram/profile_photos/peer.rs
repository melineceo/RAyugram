//! Peer userpics do not belong to the authenticated user's photo history.
//! Keep the absolute peer identity even if the selected history changes.
use super::{Client, Data, Item, PAGE, Reply, e, f, rpc_error, t};
use crate::telegram::{channel_settings, peer_info, settings_profile::photo::Upload};
use grammers_session::types::{PeerKind, PeerRef};
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Bot,
    Group,
    Channel,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub peer: PeerRef,
    pub owner: Owner,
    pub editable: bool,
    pub cover_report: bool,
    pub personal: Option<i64>,
}

impl Target {
    pub fn id(self) -> Option<i64> {
        self.peer.id.bot_api_dialog_id()
    }
    pub fn can_change(self) -> bool {
        self.editable
            && matches!(
                (self.owner, self.peer.id.kind()),
                (Owner::Channel, PeerKind::Channel)
                    | (Owner::Group, PeerKind::Channel | PeerKind::Chat)
            )
    }
    pub fn can_report(self, id: i64) -> bool {
        id != 0
            && self.personal != Some(id)
            && !self.can_change()
            && !matches!(self.id(), None | Some(777000))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Picture {
    pub target: Target,
    pub current: Option<Item>,
}

fn photo(src: Option<&e::Photo>) -> Option<Item> {
    match src {
        Some(e::Photo::Photo(p)) if p.id != 0 => Some(Arc::new(p.clone())),
        _ => None,
    }
}

impl Picture {
    pub fn bot(peer: PeerRef, user: &t::User, full: &t::UserFull) -> Option<Self> {
        if !user.bot || user.deleted || user.is_self || peer.id.bot_api_dialog_id() != Some(user.id)
        {
            return None;
        }
        let personal = photo(full.personal_photo.as_ref());
        let target = Target {
            peer,
            owner: Owner::Bot,
            editable: false,
            cover_report: personal.is_none()
                && !user.bot_can_edit
                && !user.support
                && !matches!(user.id, 777000 | 489000 | 1271266957),
            personal: personal.as_ref().map(|p| p.id),
        };
        Some(Self {
            target,
            current: personal
                .or_else(|| photo(full.profile_photo.as_ref()))
                .or_else(|| photo(full.fallback_photo.as_ref())),
        })
    }
    pub fn chat(peer: PeerRef, broadcast: bool, editable: bool, src: Option<&e::Photo>) -> Self {
        Self {
            target: Target {
                peer,
                owner: if broadcast {
                    Owner::Channel
                } else {
                    Owner::Group
                },
                editable,
                cover_report: false,
                personal: None,
            },
            current: photo(src),
        }
    }
}

fn chat_list(peer: PeerRef, before: i32) -> f::messages::Search {
    f::messages::Search {
        peer: peer.into(),
        q: String::new(),
        from_id: None,
        saved_peer_id: None,
        saved_reaction: None,
        top_msg_id: None,
        filter: e::MessagesFilter::InputMessagesFilterChatPhotos,
        min_date: 0,
        max_date: 0,
        offset_id: before,
        add_offset: 0,
        limit: PAGE,
        max_id: 0,
        min_id: 0,
        hash: 0,
    }
}

fn parse_chat(messages: Vec<e::Message>, count: Option<i32>, before: i32) -> Data {
    let mut last = None;
    let more = count.is_some_and(|n| before != 0 || n > messages.len() as i32);
    let mut photos = Vec::new();
    for message in messages {
        let e::Message::Service(s) = message else {
            continue;
        };
        if s.id <= 0 || (before != 0 && s.id >= before) {
            continue;
        }
        last = Some(i64::from(s.id));
        if let e::MessageAction::ChatEditPhoto(a) = s.action
            && let e::Photo::Photo(p) = a.photo
            && p.id != 0
        {
            photos.push(Arc::new(p));
        }
    }
    Data::List {
        count: count.unwrap_or(photos.len() as i32).max(0),
        photos,
        after: last.filter(|_| more),
    }
}

pub(super) async fn list(client: &Client, target: Target, after: i64) -> Reply {
    if matches!(target.peer.id.kind(), PeerKind::User) {
        let request = f::photos::GetUserPhotos {
            user_id: target.peer.into(),
            ..super::list(after)
        };
        return client
            .invoke(&request)
            .await
            .map(|r| super::parse_list(r, after))
            .map_err(|e| rpc_error(&e));
    }
    let before = i32::try_from(after).map_err(|_| "Недоступное сообщение.")?;
    let response = client
        .invoke(&chat_list(target.peer, before))
        .await
        .map_err(|e| rpc_error(&e))?;
    use e::messages::Messages as Page;
    let (messages, count) = match response {
        Page::Messages(p) => (p.messages, None),
        Page::Slice(p) => (p.messages, Some(p.count)),
        Page::ChannelMessages(p) => (p.messages, Some(p.count)),
        Page::NotModified(_) => (Vec::new(), None),
    };
    Ok(parse_chat(messages, count, before))
}

pub(crate) enum Edit {
    Upload(Upload),
    Set(Item),
    Remove(i64),
    Report {
        photo: Item,
        reason: e::ReportReason,
        comment: String,
    },
}

pub(crate) struct Change {
    pub target: Target,
    pub expected: Option<i64>,
    pub edit: Edit,
}

impl Change {
    fn validate(&self, actual: &Picture) -> Result<(), String> {
        if self.target.peer.id != actual.target.peer.id || self.target.owner != actual.target.owner
        {
            return Err("Недоступный чат.".into());
        }
        if let Edit::Report { photo, comment, .. } = &self.edit {
            return if self.target.can_report(photo.id)
                && actual.target.can_report(photo.id)
                && comment.encode_utf16().count() <= 512
            {
                Ok(())
            } else {
                Err("Жалоба недоступна.".into())
            };
        }
        if !self.target.can_change() || !actual.target.can_change() {
            return Err("У вас нет прав для изменения фотографии.".into());
        }
        if self.expected != actual.current.as_ref().map(|p| p.id)
            || matches!(&self.edit,Edit::Remove(id) if Some(*id)!=self.expected || *id==0)
            || matches!(&self.edit,Edit::Set(p) if p.id==0 || Some(p.id)==self.expected)
        {
            return Err("Фотография изменилась. Откройте её заново.".into());
        }
        Ok(())
    }
}

fn report(
    peer: PeerRef,
    photo: &t::Photo,
    reason: e::ReportReason,
    message: String,
) -> f::account::ReportProfilePhoto {
    f::account::ReportProfilePhoto {
        peer: peer.into(),
        photo_id: super::input(photo),
        reason,
        message,
    }
}

pub(super) async fn apply(client: &Client, change: Change) -> Reply {
    let peer = change.target.peer;
    let actual = peer_info::load(client, peer)
        .await
        .map_err(|e| e.to_string())?
        .picture
        .ok_or("Недоступный чат.")?;
    change.validate(&actual)?;
    let photo = match change.edit {
        Edit::Report {
            photo,
            reason,
            comment,
        } => {
            let sent = client
                .invoke(&report(peer, &photo, reason, comment))
                .await
                .map_err(|e| rpc_error(&e))?;
            return if sent {
                Ok(Data::PeerChanged)
            } else {
                Err("Не удалось отправить жалобу.".into())
            };
        }
        Edit::Upload(upload) => upload.chat_photo(client).await?,
        Edit::Set(photo) => t::InputChatPhoto {
            id: super::input(&photo),
        }
        .into(),
        Edit::Remove(_) => e::InputChatPhoto::Empty,
    };
    channel_settings::edit_photo(client, peer, photo)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Data::PeerChanged)
}
