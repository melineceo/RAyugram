use anyhow::{Context, Result};
use grammers_client::{
    Client,
    media::{Document, Downloadable, Media, Photo, PhotoSize},
    peer::Peer,
};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};

pub(crate) mod admins;
pub(crate) mod live_call;
pub(crate) mod boosts;
pub(crate) mod log;
pub(crate) mod paid;
pub(crate) mod send_as;
pub(crate) mod pins;
pub(crate) mod statistics;
pub(super) mod authors;
#[cfg(test)]
pub(super) mod rights_tests;

const PAGE: i32 = 30;
pub const PINNED_PREVIEW_SIDE: u32 = 96;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tone {
    #[default]
    Default,
    None,
    Ringtone(i64),
}

impl Tone {
    pub fn from_raw(sound: Option<&e::NotificationSound>) -> Self {
        match sound {
            Some(e::NotificationSound::None) => Self::None,
            Some(e::NotificationSound::Ringtone(sound)) => Self::Ringtone(sound.id),
            _ => Self::Default,
        }
    }

    pub fn into_raw(self) -> e::NotificationSound {
        match self {
            Self::Default => e::NotificationSound::Default,
            Self::None => e::NotificationSound::None,
            Self::Ringtone(id) => t::NotificationSoundRingtone { id }.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AdminAccess {
    #[default]
    None,
    List,
    Log,
}

pub(super) fn raw_channel(peer: &Peer) -> Option<&t::Channel> {
    match peer {
        Peer::Channel(channel) => Some(&channel.raw),
        Peer::Group(group) => match &group.raw {
            e::Chat::Channel(channel) => Some(channel),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MenuRights {
    pub joined: bool,
    pub creator: bool,
    pub manage: bool,
    pub edit_info: bool,
    pub stories: bool,
    pub poll: bool,
    pub boost: bool,
    pub clear_history: Option<bool>,
    pub manage_direct: bool,
    pub restrict_participants: bool,
    pub manage_call: bool,
    pub manage_topics: bool,
    pub forum_tabs: bool,
    pub create_topics: bool,
    pub delete_topics: bool,
    pub empty_call: bool,
    pub active_call: bool,
    pub call_not_empty: bool,
    pub invite_members: bool,
    pub share_in_folder: bool,
    pub bot_admin: Option<admins::Access>,
    pub anonymous: bool,
    pub send_as: Option<send_as::DefaultAuthor>,
    pub pin_messages: bool,
    pub delete_messages: bool,
    pub post_messages: bool,
    pub edit_messages: bool,
    pub send_photos: bool,
    pub attachments: super::attachments::Restrictions,
}

fn chat_can_invite(chat: &t::Chat) -> bool {
    !chat.left && !chat.deactivated && chat.migrated_to.is_none()
        && (chat.creator || chat.admin_rights.as_ref().is_some_and(|e::ChatAdminRights::Rights(r)| r.invite_users)
        || !chat.default_banned_rights.as_ref().is_some_and(|e::ChatBannedRights::Rights(r)|r.invite_users))
}

// EditPeerInfoBox::Available and ChatData::canEditPermissions.
// Ordinary groups do not carry Channel flags or a channel access hash.
pub(super) fn chat_rights(chat:&t::Chat) -> MenuRights {
    let joined = !chat.left && !chat.deactivated && chat.migrated_to.is_none();
    let admin = chat.admin_rights.as_ref().map(|e::ChatAdminRights::Rights(r)|r);
    let edit_info = joined && (chat.creator || admin.is_some_and(|r|r.change_info)
        || !chat.default_banned_rights.as_ref().is_some_and(|e::ChatBannedRights::Rights(r)| r.change_info));
    MenuRights {
        manage: joined && (edit_info || chat.creator || admin.is_some_and(|r|r.ban_users)),
        joined,
        attachments: super::attachments::Restrictions::from_bans(|check| {
            !joined || !chat.creator && chat.admin_rights.is_none()
                && chat.default_banned_rights.as_ref().is_some_and(|e::ChatBannedRights::Rights(r)|check(r))
        }),
        creator: chat.creator,
        delete_messages: joined && (chat.creator || admin.is_some_and(|r|r.delete_messages)),
        edit_info,
        share_in_folder: chat.creator || chat.admin_rights.as_ref().is_some_and(|e::ChatAdminRights::Rights(r)|r.invite_users),
        invite_members: chat_can_invite(chat),
        bot_admin: admins::Access::for_basic(chat).filter(|a| a.can_add),
        pin_messages: joined
            && (chat.creator
                || chat
                    .admin_rights
                    .as_ref()
                    .is_some_and(|e::ChatAdminRights::Rights(rights)| rights.pin_messages)
                || !chat
                    .default_banned_rights
                    .as_ref()
                    .is_some_and(|e::ChatBannedRights::Rights(rights)| rights.pin_messages)),
        poll: joined
            && (chat.creator
                || chat.admin_rights.is_some()
                || !chat.default_banned_rights.as_ref().is_some_and(
                    |e::ChatBannedRights::Rights(rights)| {
                        rights.send_polls || rights.send_messages
                    },
                )),
        manage_call: joined
            && (chat.creator
                || chat
                    .admin_rights
                    .as_ref()
                    .is_some_and(|e::ChatAdminRights::Rights(rights)| rights.manage_call)),
        active_call: joined && chat.call_active,
        call_not_empty: joined && chat.call_not_empty,
        empty_call: joined && chat.call_active && !chat.call_not_empty,
        send_photos: joined
            && (chat.creator
                || chat.admin_rights.is_some()
                || !chat.default_banned_rights.as_ref().is_some_and(
                    |e::ChatBannedRights::Rights(rights)| {
                        rights.send_messages || rights.send_media || rights.send_photos
                    },
                )),
        ..Default::default()
    }
}

pub fn menu_rights(peer: &Peer) -> Option<MenuRights> {
    if let Peer::Group(group) = peer
        && let e::Chat::Chat(chat) = &group.raw
    {
        return Some(chat_rights(chat));
    }
    Some(channel_rights(raw_channel(peer)?))
}

// Both the menu and the participant editor use the same capability. Its
// calculation must only read raw flags: the menu itself contains admin access.
pub(super) fn channel_can_invite(channel: &t::Channel) -> bool {
    if channel.left || channel.monoforum {
        return false;
    }
    if !channel.megagroup {
        return channel.creator || channel.admin_rights.as_ref()
            .is_some_and(|e::ChatAdminRights::Rights(rights)| rights.invite_users);
    }
    !channel_restricted(channel, |rights| rights.invite_users)
}

fn channel_restricted(channel: &t::Channel, check: fn(&t::ChatBannedRights) -> bool) -> bool {
    channel.banned_rights.as_ref()
        .is_some_and(|e::ChatBannedRights::Rights(rights)| check(rights))
        || (channel.admin_rights.is_none() && !channel.creator
            && channel.default_banned_rights.as_ref()
                .is_some_and(|e::ChatBannedRights::Rights(rights)| check(rights)))
}

fn channel_rights(channel: &t::Channel) -> MenuRights {
    let admin = channel
        .admin_rights
        .as_ref()
        .map(|e::ChatAdminRights::Rights(rights)| rights);
    let creator = channel.creator;
    let allowed = |check: fn(&t::ChatAdminRights) -> bool| creator || admin.is_some_and(check);
    let joined = !channel.left;
    let ordinary = !channel.monoforum;
    let restricted = |check| channel_restricted(channel, check);
    let edit_info = if channel.megagroup {
        allowed(|r| r.change_info) || !restricted(|r| r.change_info)
    } else {
        allowed(|r| r.change_info)
    };
    let public = channel.username.is_some()
        || channel
            .usernames
            .as_ref()
            .is_some_and(|names| names.iter().any(|e::Username::Username(name)| name.active));
    let poll = if channel.broadcast {
        allowed(|r| r.post_messages)
    } else {
        !channel.forum && !restricted(|r| r.send_polls || r.send_messages)
    };
    let clear = allowed(|r| r.delete_messages);
    let mut attachments=super::attachments::Restrictions::from_bans(|check|{
        if channel.broadcast { !joined || !allowed(|r| r.post_messages) }
        else { !joined && channel.join_to_send || restricted(check) }
    });
    attachments.inline |= channel.send_paid_messages_stars.unwrap_or_default() > 0;
    MenuRights {
        joined,
        attachments,
        creator,
        manage: joined && ordinary && (creator || admin.is_some() || edit_info),
        edit_info: joined && ordinary && edit_info,
        stories: joined && ordinary && allowed(|r| r.edit_stories),
        poll: joined && ordinary && poll,
        boost: ordinary,
        clear_history: (joined
            && ordinary
            && (clear || (channel.megagroup && !public && !channel.forum)))
            .then_some(channel.broadcast),
        restrict_participants: joined && allowed(|r| r.ban_users),
        manage_direct: joined
            && ordinary
            && channel.broadcast
            && allowed(|r| r.manage_direct_messages),
        manage_call: joined && ordinary && allowed(|r| r.manage_call),
        manage_topics: joined && channel.forum && allowed(|r| r.manage_topics),
        forum_tabs: channel.forum && channel.forum_tabs,
        create_topics: joined && channel.forum && !restricted(|r| r.manage_topics),
        delete_topics: joined && channel.forum && allowed(|r| r.delete_messages),
        empty_call: joined && ordinary && channel.call_active && !channel.call_not_empty,
        active_call: channel.call_active,
        call_not_empty: channel.call_not_empty,
        bot_admin: admins::Access::for_channel(channel).filter(|a| a.can_add),
        invite_members: channel_can_invite(channel),
        share_in_folder: channel.creator
            || channel.admin_rights.as_ref().is_some_and(|e::ChatAdminRights::Rights(r)|r.invite_users)
            || (!channel.join_request && (channel.username.as_ref().is_some_and(|u|!u.is_empty())
                || channel.usernames.iter().flatten().any(|e::Username::Username(u)|u.active))),
        anonymous: admin.is_some_and(|rights| rights.anonymous),
        send_as: send_as::availability(channel, attachments),
        pin_messages: joined
            && if channel.megagroup {
                allowed(|r| r.pin_messages)
                    || (!public
                        && !channel.monoforum
                        && !channel
                            .default_banned_rights
                            .as_ref()
                            .is_some_and(|e::ChatBannedRights::Rights(rights)| rights.pin_messages)
                        && !channel
                            .banned_rights
                            .as_ref()
                            .is_some_and(|e::ChatBannedRights::Rights(rights)| rights.pin_messages))
            } else {
                allowed(|r| r.edit_messages)
            },
        delete_messages: clear,
        post_messages: allowed(|r| r.post_messages),
        edit_messages: allowed(|r| r.edit_messages),
        send_photos: joined
            && ordinary
            && if channel.broadcast {
                allowed(|r| r.post_messages)
            } else {
                !restricted(|rights| {
                    rights.send_messages || rights.send_media || rights.send_photos
                })
            },
    }
}

pub fn admin_access(peer: &Peer) -> AdminAccess {
    let Some(channel) = raw_channel(peer) else {
        return AdminAccess::None;
    };
    if channel.creator || channel.admin_rights.is_some() {
        AdminAccess::Log
    } else if channel.megagroup {
        AdminAccess::List
    } else {
        AdminAccess::None
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Settings(super::channel_settings::Request, Option<super::channel_settings::ComposeTarget>),
    Admins(admins::Request),
    Giveaway(super::giveaway::Request),
    Paid(paid::Request),
    SendAs(send_as::Request),
    Statistics(statistics::Query),
    Boosts(boosts::Query),
    Log(log::Query),
    LogTopics(Vec<i32>),
    Preview(Box<grammers_client::media::Media>),
    Details,
    LiveCall(t::InputGroupCall),
    LiveSpeakers(t::InputGroupCall, Vec<i64>),
    ForumMode(bool),
    Pins(pins::Query),
    PollVotes {
        message: i32,
        option: Vec<u8>,
        offset: Option<String>,
    },
    Comments {
        post: i32,
        before: i32,
        target: Option<DiscussionTarget>,
    },
    JumpDate { timestamp: i32, topic: Option<i32> },
    DiscussionAuthors {
        query: String,
        offset: i32,
        local: Vec<(i64,String)>,
    },
}

/// A warm startup can paint a cached dialog before the first network page
/// registers its peer. Only read requests may use this session's cached ref.
pub(super) async fn resolve_read_peer(
    session: &grammers_session::storages::SqliteSession,
    chat: i64,
    request: &Request,
) -> Option<PeerRef> {
    use super::giveaway::Request as Gift;
    match request {
        Request::SendAs(send_as::Request { choose: None, .. })
        | Request::Details | Request::LiveCall(_) | Request::LiveSpeakers(..) | Request::Log(_) | Request::LogTopics(_) | Request::Statistics(_)
        | Request::Settings(super::channel_settings::Request::Manage, _)
        | Request::Giveaway(Gift::Info(_) | Gift::Participants(..) | Gift::Picture(_) | Gift::Check(_) | Gift::OpenPrize(..) | Gift::Examples)
        | Request::Pins(pins::Query::Slice(_) | pins::Query::Thumbnail(_))
        | Request::Comments { .. } | Request::DiscussionAuthors { .. } | Request::PollVotes { .. } =>
            super::story_peer(session, None, chat).await.ok(),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub avatar: Option<i64>,
    pub title: String,
    pub text: String,
    pub date: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub default_send_as: Option<i64>,
    pub live_call: Option<t::InputGroupCall>,
    pub pinned: Option<Entry>,
    pub pinned_giveaway: bool,
    pub members: Option<i32>,
    pub can_view_stats: bool,
    pub stats_dc: Option<i32>,
    pub pinned_thumbnail: Option<crate::model::ChatPreviewThumbnail>,
    pub linked: Option<Peer>,
    pub direct: Option<Peer>,
    pub direct_id: Option<i64>,
    pub rights: Option<MenuRights>,
    pub admin_access: Option<AdminAccess>,
    pub forum_as_messages: bool,
    pub reactions: Option<e::ChatReactions>,
    pub paid_reactions: bool,
    pub reaction_limit: Option<i32>,
    pub private_pin: bool,
}

#[derive(Clone, Debug)]
pub struct DiscussionTarget {
    pub default_send_as: Option<i64>,
    pub chat: crate::model::Chat,
    pub peer: PeerRef,
    pub root: i32,
    pub rights: Option<MenuRights>,
    pub access: AdminAccess,
    pub writable: bool,
    pub available_reactions: Option<e::ChatReactions>,
    pub reaction_limit: Option<i32>,
    pub bot_commands: bool,
}

#[derive(Clone, Debug)]
pub struct DiscussionAuthor {
    pub display: Option<Box<Peer>>,
    pub id: i64,
    pub title: String,
    pub peer: PeerRef,
    pub status: Option<(String, bool)>,
}

#[derive(Clone, Debug)]
pub struct DiscussionPage {
    pub target: DiscussionTarget,
    pub roots: Vec<crate::model::Message>,
    pub rows: Vec<crate::model::Message>,
    pub media: Vec<(i32, Media)>,
    pub count: i32,
    pub has_older: bool,
}

#[derive(Clone, Debug)]
pub enum Page {
    Settings(super::channel_settings::Page),
    Admins(admins::Page),
    Giveaway(super::giveaway::Reply),
    Paid(paid::Reply),
    SendAs(send_as::Reply),
    Statistics(statistics::Reply),
    Boosts(boosts::Reply),
    Log(log::Batch),
    LogTopics(Vec<super::forum::Topic>),
    Preview(std::sync::Arc<image::RgbaImage>),
    Pins(pins::Reply),
    PollVotes(Vec<Entry>, Option<String>),
    Details(Details),
    LiveCall(Option<live_call::Snapshot>),
    LiveSpeakers(Vec<live_call::Participant>),
    /// A local dialog is visible before the network has supplied its peer.
    AwaitingPeer,
    ForumMode,
    Comments(DiscussionPage),
    DiscussionAuthors(Vec<DiscussionAuthor>, Option<i32>),
    Jump(Option<i32>),
}

pub struct Loaded {
    pub page: Page,
    pub peers: Vec<Peer>,
}

impl From<Page> for Loaded {
    fn from(page: Page) -> Self {
        Self {
            page,
            peers: Vec::new(),
        }
    }
}

pub async fn load(
    client: &Client, peer: PeerRef, request: Request, current: &(dyn Fn(i64, u64) -> bool + Sync),
) -> Result<Loaded> {
    Ok(match request {
        Request::Settings(request, thread) => {
            use super::channel_settings::{BoostOptions, Page as SettingsPage};

            let mut page = super::channel_settings::run(client, peer, request, thread, current).await?;
            let peers = match &mut page {
                SettingsPage::Migrated { group, .. } => vec![group.clone()],
                SettingsPage::Manage(data) => data.discussion.as_ref().and_then(|g|g.raw.clone()).into_iter()
                    .chain(data.group.as_ref().and_then(|g|g.linked_peer.clone())).collect(),
                SettingsPage::Discussion(data) => data.peers(),
                SettingsPage::BoostOptions(BoostOptions::Transfer { peers, .. }) => {
                    std::mem::take(peers)
                }
                SettingsPage::Group(super::group_admin::Page::Contacts(data)) => {
                    data.contacts.clone()
                }

                SettingsPage::Group(super::group_admin::Page::InviteSearch(_, rows)) => {
                    rows.clone()
                }
                SettingsPage::Group(super::group_admin::Page::Communities(rows)) => rows.clone(),
                SettingsPage::Group(super::group_admin::Page::InviteLinks(
                    super::group_admin::invite_links::Page::List { admins, active, revoked, .. },
                )) => admins.iter().map(|admin| admin.peer.clone()).chain(active.owner.clone().or_else(|| revoked.owner.clone())).collect(),
                SettingsPage::Group(super::group_admin::Page::InviteLinks(
                    super::group_admin::invite_links::Page::Usage { rows, .. }
                    | super::group_admin::invite_links::Page::Pending { rows, .. },
                )) => rows.iter().map(|row| row.peer.clone()).collect(),
                _ => Vec::new(),
            };
            Loaded {
                page: Page::Settings(page),
                peers,
            }
        }
        Request::Admins(request) => admins::load(client, peer, request).await?,
        Request::Paid(request) => paid::load(client, peer, request).await?,
        Request::SendAs(request) => send_as::load(client, peer, request, current).await?,
        Request::Giveaway(request) => super::giveaway::load(client, peer, request).await?,
        Request::Statistics(query) => statistics::load(client, peer, query).await?,
        Request::Boosts(query) => boosts::load(client,peer,query).await?,
        Request::Log(query) => log::load(client, peer, query).await?,
        Request::LogTopics(ids) => {
            let topics = super::forum::by_id(client, peer, ids).await.map_err(anyhow::Error::msg)?;
            Page::LogTopics(topics).into()
        }
        Request::Preview(media)=>{
            anyhow::ensure!(crate::media::presentation::present(&media).is_some_and(|m|m.ttl_seconds.is_none()),"Вложение недоступно");
            let data=super::download_preview(client,&media,512).await?;
            let image=tokio::task::spawn_blocking(move ||{
                crate::media::decode_with_image_side(&data,crate::model::MediaKind::Photo,512)
                    .and_then(|mut decoded|decoded.frames.pop())
            }).await?.ok_or_else(||anyhow::anyhow!("Не удалось загрузить миниатюру"))?;
            Page::Preview(std::sync::Arc::new(image)).into()
        }
        Request::Details => details(client, peer).await?,
        Request::LiveCall(input) => live_call::load(client, input).await?,
        Request::LiveSpeakers(input, ids) => live_call::speakers(client, input, ids).await?,
        Request::ForumMode(enabled) => {
            client
                .invoke(&f::channels::ToggleViewForumAsMessages {
                    channel: peer.into(),
                    enabled,
                })
                .await?;
            Page::ForumMode.into()
        }
        Request::Pins(query) => pins::load(client, peer, query, current).await?,
        Request::PollVotes {
            message,
            option,
            offset,
        } => poll_votes(client, peer, message, option, offset).await?,
        Request::Comments {
            post,
            before,
            target,
        } => comments(client, peer, post, before, target).await?,
        Request::DiscussionAuthors { query, offset, .. } => {
            use super::peer_info::Page as PeerPage;
            let PeerPage::Members(members, next) =
                super::peer_info::members(client, peer, query, offset)
                    .await?
            else {
                anyhow::bail!("Не удалось загрузить участников");
            };
            let mut rows = Vec::new();
            let mut peers = Vec::new();
            for member in members {
                let participant=member.participant;
                if let (Some(peer),Some(reference))=(participant.peer,participant.reference) {
                    rows.push(DiscussionAuthor{
                        display: Some(Box::new(peer.clone())),
                        id:participant.id,
                        title:peer_name(&peer),
                        peer:reference,
                        status:super::profile::presence_text(&participant.presence,chrono::Local::now()),
                    });
                    peers.push(peer);
                }
            }
            Loaded {
                page: Page::DiscussionAuthors(rows, next),
                peers,
            }
        }
        Request::JumpDate { timestamp: date, topic } => {
            let response = if let Some(msg_id) = topic {
                client.invoke(&f::messages::GetReplies {
                    peer: peer.into(),
                    msg_id,
                    offset_id: 0,
                    offset_date: date.saturating_sub(1),
                    add_offset: -1,
                    limit: 1,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                }).await?
            } else {
                client.invoke(&f::messages::GetHistory {
                    peer: peer.into(),
                    offset_id: 0,
                    offset_date: date.saturating_sub(1),
                    add_offset: -1,
                    limit: 1,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                })
                .await?
            };
            let (messages, _, _) = unpack(response);
            Page::Jump(messages.first().and_then(message_id)).into()
        }
    })
}


pub(super) async fn saved_tones(
    client: &Client,
) -> Result<Vec<(i64, String)>, grammers_mtsender::InvocationError> {
    let e::account::SavedRingtones::Ringtones(saved) = client
        .invoke(&f::account::GetSavedRingtones { hash: 0 })
        .await?
    else {
        return Ok(Vec::new());
    };
    Ok(super::settings_notifications::tones::documents(saved.ringtones))
}



async fn details(client: &Client, peer: PeerRef) -> Result<Loaded> {
    let mut live_call = None;
    let mut default_send_as = None;
    let mut can_view_stats = false;
    let mut stats_dc = None;
    let mut members = None;
    let mut paid_reactions = false;
    let mut reaction_limit = None;
    let (pin, link, forum_as_messages, reactions, private_pin, users, chats) = match peer.id.kind()
    {
        PeerKind::User => {
            let e::users::UserFull::Full(data) = client
                .invoke(&f::users::GetFullUser { id: peer.into() })
                .await?;
            let e::UserFull::Full(info) = data.full_user;
            (
                info.pinned_msg_id,
                None,
                false,
                None,
                info.can_pin_message,
                data.users,
                data.chats,
            )
        }
        kind => {
            let e::messages::ChatFull::Full(data) = if kind == PeerKind::Channel {
                client
                    .invoke(&f::channels::GetFullChannel {
                        channel: peer.into(),
                    })
                    .await?
            } else {
                client
                    .invoke(&f::messages::GetFullChat {
                        chat_id: peer.id.bare_id_unchecked(),
                    })
                    .await?
            };
            if let Some(e::InputGroupCall::Call(input)) = match &data.full_chat {
                e::ChatFull::ChannelFull(info) => info.call.as_ref(),
                e::ChatFull::Full(info) => info.call.as_ref(),
                _ => None,
            } {
                live_call = Some(input.clone());
            }
            if let e::ChatFull::ChannelFull(info) = &data.full_chat {
                default_send_as = info.default_send_as.as_ref().map(super::peer_id);
                can_view_stats = info.can_view_stats;
                stats_dc = info.stats_dc;
                members = info.participants_count;
                paid_reactions = info.paid_reactions_available;
                reaction_limit = info.reactions_limit;
            } else if let e::ChatFull::Full(info) = &data.full_chat
                && let e::ChatParticipants::Participants(list) = &info.participants
            {
                members = i32::try_from(list.participants.len()).ok();
            }
            let (pin, link, forum_as_messages, reactions) = match data.full_chat {
                e::ChatFull::ChannelFull(info) => (
                    info.pinned_msg_id,
                    info.linked_chat_id,
                    info.view_forum_as_messages,
                    info.available_reactions,
                ),
                e::ChatFull::Full(info) => {
                    reaction_limit = info.reactions_limit;
                    (info.pinned_msg_id, None, false, info.available_reactions)
                }
                _ => (None, None, false, None),
            };
            (
                pin,
                link,
                forum_as_messages,
                Some(reactions.unwrap_or(e::ChatReactions::None)),
                false,
                data.users,
                data.chats,
            )
        }
    };
    let peers = peer_list(client, users, chats);
    let source = peers.iter().find(|item| item.id() == peer.id);
    let rights = source.and_then(menu_rights);
    let admin_access = source.map(admin_access);
    let direct_id = source
        .and_then(raw_channel)
        .filter(|channel| channel.broadcast && channel.broadcast_messages_allowed)
        .and_then(|channel| channel.linked_monoforum_id)
        .and_then(|id| PeerId::channel_unchecked(id).bot_api_dialog_id());
    let direct = direct_id
        .and_then(|id| {
            peers
                .iter()
                .find(|item| item.id().bot_api_dialog_id() == Some(id))
        })
        .cloned();
    let linked = link.and_then(|id| {
        peers
            .iter()
            .find(|candidate| candidate.id() == PeerId::channel_unchecked(id))
            .cloned()
    });
    let message = if let Some(id) = pin {
        client
            .get_messages_by_id(peer, &[id])
            .await
            .ok()
            .and_then(|mut messages| messages.pop().flatten())
    } else {
        None
    };
    let pinned_thumbnail = match message
        .as_ref()
        .and_then(|msg| msg.media().map(|media| (msg.id(), media)))
    {
        Some((id, media)) => pinned_thumbnail(client, id, media).await,
        None => None,
    };
    let pinned = message.as_ref().map(|msg| entry(&msg.raw, &peers));
    Ok(Loaded {
        page: Page::Details(Details {
            default_send_as,
            live_call,
            pinned,
            pinned_thumbnail,
            members: members.or_else(|| source.and_then(raw_channel)?.participants_count),
            can_view_stats,
            stats_dc,
            pinned_giveaway: matches!(message.as_ref().map(|msg| &msg.raw),Some(e::Message::Message(raw))
                if matches!(raw.media, Some(e::MessageMedia::Giveaway(_) | e::MessageMedia::GiveawayResults(_)))),
            linked,
            direct,
            direct_id,
            rights,
            admin_access,
            forum_as_messages,
            reactions,
            paid_reactions,
            reaction_limit,
            private_pin,
        }),
        peers,
    })
}

async fn pinned_thumbnail(
    client: &Client,
    message_id: i32,
    media: Media,
) -> Option<crate::model::ChatPreviewThumbnail> {
    let sizes = match media {
        Media::Photo(photo) if !photo.raw.spoiler && photo.raw.ttl_seconds.is_none() => {
            photo.thumbs()
        }
        Media::Document(document)
            if !document.raw.spoiler && document.raw.ttl_seconds.is_none() =>
        {
            document.thumbs()
        }
        Media::Sticker(sticker) => sticker.document.thumbs(),
        Media::WebPage(page) => {
            let e::WebPage::Page(page) = page.raw.webpage else {
                return None;
            };
            if let Some(document) = page.document {
                Document::from_raw_media(t::MessageMediaDocument {
                    document: Some(document),
                    nopremium: false,
                    spoiler: false,
                    video: false,
                    round: false,
                    voice: false,
                    alt_documents: None,
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                })
                .thumbs()
            } else {
                Photo::from_raw(page.photo?).thumbs()
            }
        }
        _ => return None,
    };
    let decode =
        |bytes: Vec<u8>| super::decode_preview_thumbnail(message_id, &bytes, PINNED_PREVIEW_SIDE);
    if let Some(preview) = sizes
        .iter()
        .filter(|size| matches!(size, PhotoSize::Cached(_)))
        .filter_map(Downloadable::to_data)
        .find_map(decode)
    {
        return Some(preview);
    }
    let thumb = sizes
        .iter()
        .filter_map(|size| {
            let (width, height) = match size {
                PhotoSize::Size(size) => (size.width, size.height),
                PhotoSize::Progressive(size) => (size.width, size.height),
                _ => return None,
            };
            (width.max(height) <= 512 && (1..=128 * 1024).contains(&size.size()))
                .then_some((size, width.min(height).max(0) as u32))
        })
        .min_by_key(|(_, side)| {
            (
                *side < PINNED_PREVIEW_SIDE,
                side.abs_diff(PINNED_PREVIEW_SIDE),
            )
        });
    if let Some((thumb, _)) = thumb
        && let Ok(bytes) = super::download_with_limit(client, thumb, 128 * 1024).await
        && let Some(preview) = decode(bytes)
    {
        return Some(preview);
    }
    sizes
        .iter()
        .filter(|size| matches!(size, PhotoSize::Stripped(_)))
        .filter_map(Downloadable::to_data)
        .find_map(decode)
}

async fn poll_votes(
    client: &Client,
    peer: PeerRef,
    message: i32,
    option: Vec<u8>,
    offset: Option<String>,
) -> Result<Loaded> {
    let e::messages::VotesList::List(page) = client
        .invoke(&f::messages::GetPollVotes {
            peer: peer.into(),
            id: message,
            option: Some(option),
            offset,
            limit: PAGE,
        })
        .await?;
    let peers = peer_list(client, page.users, page.chats);
    let rows = page
        .votes
        .into_iter()
        .map(|vote| {
            let (peer, date) = match vote {
                e::MessagePeerVote::Vote(vote) => (vote.peer, vote.date),
                e::MessagePeerVote::InputOption(vote) => (vote.peer, vote.date),
                e::MessagePeerVote::Multiple(vote) => (vote.peer, vote.date),
            };
            let id = super::peer_id(&peer);
            Entry {
                id,
                avatar: Some(id),
                title: name(&peers, id),
                text: String::new(),
                date,
            }
        })
        .collect();
    Ok(Loaded {
        page: Page::PollVotes(rows, page.next_offset.filter(|offset| !offset.is_empty())),
        peers,
    })
}

async fn comments(
    client: &Client,
    channel: PeerRef,
    post: i32,
    before: i32,
    target: Option<DiscussionTarget>,
) -> Result<Loaded> {
    let mut roots = Vec::new();
    let mut root_media = Vec::new();
    let mut peers = Vec::new();
    let initial = target.is_none();
    let mut target = if let Some(target) = target {
        target
    } else {
        let e::messages::DiscussionMessage::Message(mut result) = client
            .invoke(&f::messages::GetDiscussionMessage {
                peer: channel.into(),
                msg_id: post,
            })
            .await?;
        peers = peer_list(client, result.users.clone(), result.chats.clone());
        let (group_id, first, album) = result
            .messages
            .iter()
            .find_map(|message| {
                let e::Message::Message(raw) = message else {
                    return None;
                };
                let peer = PeerId::from(raw.peer_id.clone());
                (peer != channel.id).then_some((peer, raw.id, raw.grouped_id))
            })
            .context("Сообщение не найдено")?;
        let group = peers
            .iter()
            .find(|peer| peer.id() == group_id)
            .context("Группа недоступна")?;
        let group_ref = group
            .to_ref()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .context("Группа недоступна")?;
        result.messages.retain(|message| {
            matches!(message, e::Message::Message(raw)
            if PeerId::from(raw.peer_id.clone()) == group_id
                && (raw.id == first || album.is_some() && raw.grouped_id == album))
        });
        let root = result
            .messages
            .iter()
            .filter_map(message_id)
            .min()
            .unwrap_or(first);
        let (history, _) = super::saved::convert_thread_page(
            client,
            group_ref,
            t::messages::Messages {
                messages: result.messages,
                topics: vec![],
                chats: result.chats,
                users: result.users,
            }
            .into(),
            false,
        );
        roots = history.messages;
        root_media = history.media;
        let source = peers.iter().find(|peer| peer.id() == channel.id);
        for item in &mut roots {
            let title = item
                .forwarded_from
                .as_ref()
                .and_then(|forward| forward.name.clone())
                .or_else(|| source.and_then(|peer| peer.name().map(str::to_owned)));
            if title.is_some() {
                item.sender = title;
            }
            item.sender_id = channel.id.bot_api_dialog_id();
            item.sender_name_color = source
                .and_then(super::name_color::peer_name_color)
                .or(item.sender_name_color);
            item.outgoing = false;
            item.forwarded_from = None;
            item.reply_to = None;
            item.replies = None;
        }
        let rights = menu_rights(group);
        let writable = raw_channel(group).is_some_and(|channel| {
            let banned = |rights: &e::ChatBannedRights| match rights {
                e::ChatBannedRights::Rights(rights) => {
                    rights.view_messages || rights.send_messages || rights.send_plain
                }
            };
            (!channel.join_to_send || !channel.left)
                && !channel.banned_rights.as_ref().is_some_and(banned)
                && (channel.creator
                    || channel.admin_rights.is_some()
                    || !channel.default_banned_rights.as_ref().is_some_and(banned))
        });
        let mut chat = super::discovery_chat(group, peer_name(group));
        chat.read_outbox_max_id = result.read_outbox_max_id.unwrap_or_default();
        DiscussionTarget {
            default_send_as: None,
            chat,
            peer: group_ref,
            root,
            rights,
            access: admin_access(group),
            writable,
            available_reactions: None,
            reaction_limit: None,
            bot_commands: false,
        }
    };
    let request = f::messages::GetReplies {
        peer: target.peer.into(),
        msg_id: target.root,
        offset_id: before,
        offset_date: 0,
        add_offset: 0,
        limit: super::MESSAGE_PAGE_SIZE as i32,
        max_id: 0,
        min_id: 0,
        hash: 0,
    };
    let (response, full) = tokio::join!(client.invoke(&request), async {
        if !initial {
            return None;
        }
        client
            .invoke(&f::channels::GetFullChannel {
                channel: target.peer.into(),
            })
            .await
            .ok()
    });
    if let Some(e::messages::ChatFull::Full(full)) = full {
        if let e::ChatFull::ChannelFull(info) = full.full_chat {
            if peers
                .iter()
                .find(|peer| peer.id() == target.peer.id)
                .and_then(raw_channel)
                .is_some_and(|group| group.megagroup && !group.forum && !group.left)
            {
                target.chat.read_outbox_max_id =
                    target.chat.read_outbox_max_id.max(info.read_outbox_max_id);
            }
            target.default_send_as = info.default_send_as.as_ref().map(super::peer_id);
            target.reaction_limit = info.reactions_limit;
            target.available_reactions =
                Some(info.available_reactions.unwrap_or(e::ChatReactions::None));
            target.bot_commands = info.bot_info.iter().any(|e::BotInfo::Info(bot)| {
                bot.commands
                    .as_ref()
                    .is_some_and(|commands| !commands.is_empty())
            });
            if let Some(id) = info.pinned_msg_id
                && let Some(root) = roots.iter_mut().find(|root| root.id == id)
            {
                root.pinned = true;
            }
        }
        peers.extend(peer_list(client, full.users, full.chats));
    }
    let (mut replies, count) =
        super::saved::convert_thread_page(client, target.peer, response?, true);
    peers.extend(replies.authors.drain(..).map(|(peer, _)| peer));
    replies
        .messages
        .retain(|message| message.id > target.root && (before == 0 || message.id < before));
    root_media.append(&mut replies.media);
    Ok(Loaded {
        page: Page::Comments(DiscussionPage {
            target,
            roots,
            rows: replies.messages,
            media: root_media,
            count,
            has_older: replies.has_more,
        }),
        peers,
    })
}

fn message_id(msg: &e::Message) -> Option<i32> {
    match msg {
        e::Message::Message(raw) => Some(raw.id),
        e::Message::Service(raw) => Some(raw.id),
        _ => None,
    }
}

fn entry(msg: &e::Message, peers: &[Peer]) -> Entry {
    let (avatar, date) = match msg {
        e::Message::Message(raw) => (raw.from_id.as_ref().or(Some(&raw.peer_id)), raw.date),
        e::Message::Service(raw) => (raw.from_id.as_ref(), raw.date),
        _ => (None, 0),
    };
    let avatar = avatar.map(super::peer_id);
    Entry {
        id: i64::from(message_id(msg).unwrap_or_default()),
        avatar,
        title: avatar.map(|id| name(peers, id)).unwrap_or_default(),
        text: body(msg),
        date,
    }
}

fn body(msg: &e::Message) -> String {
    match msg {
        e::Message::Message(raw) if !raw.message.is_empty() => super::preview::line(raw).0,
        e::Message::Message(raw) if matches!(raw.media, Some(e::MessageMedia::Giveaway(_) | e::MessageMedia::GiveawayResults(_))) =>
            raw.media.as_ref().and_then(super::giveaway::Giveaway::parse).map(|g|g.title()).unwrap_or_default(),
        e::Message::Message(raw) => raw
            .media
            .clone()
            .and_then(grammers_client::media::Media::from_raw)
            .as_ref()
            .map(|media| super::dialog_attachment(media).0)
            .unwrap_or_default(),
        e::Message::Service(raw) => super::service_text(raw),
        _ => String::new(),
    }
}

// Channels.getParticipants and the admin log also return people absent from
// the dialog list. Publish their usable references before the UI may request
// the profile and the photo independently. A min object must never replace
// a full reference. PeerInfo::auth filters such objects in grammers.
pub(super) fn remember_profile(
    peers: &mut std::collections::HashMap<i64, PeerRef>,
    info: grammers_session::types::PeerInfo,
) {
    let id = info.id();
    if let (Some(chat), Some(auth)) = (id.bot_api_dialog_id(), info.auth()) {
        peers.insert(chat, PeerRef { id, auth });
    }
}

pub(super) fn peer_list(client: &Client, users: Vec<e::User>, chats: Vec<e::Chat>) -> Vec<Peer> {
    users
        .into_iter()
        .map(|user| Peer::User(grammers_client::peer::User::from_raw(client, user)))
        .chain(chats.into_iter().map(|chat| Peer::from_raw(client, chat)))
        .collect()
}

pub(super) fn peer_name(peer: &Peer) -> String {
    match peer {
        Peer::User(user) => user.full_name(),
        _ => peer.name().unwrap_or_default().to_owned(),
    }
}

fn name(peers: &[Peer], id: i64) -> String {
    peers
        .iter()
        .find(|peer| peer.id().bot_api_dialog_id() == Some(id))
        .map(peer_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Удалённый аккаунт".into())
}

pub(super) fn unpack(response: e::messages::Messages) -> (Vec<e::Message>, Vec<e::User>, Vec<e::Chat>) {
    match response {
        e::messages::Messages::Messages(page) => (page.messages, page.users, page.chats),
        e::messages::Messages::Slice(page) => (page.messages, page.users, page.chats),
        e::messages::Messages::ChannelMessages(page) => (page.messages, page.users, page.chats),
        e::messages::Messages::NotModified(_) => Default::default(),
    }
}
