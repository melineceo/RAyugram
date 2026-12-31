use anyhow::{Context, Result, ensure};
use grammers_client::{Client, peer::Peer};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};

use super::{Loaded, name, peer_list, raw_channel};
use crate::telegram::profile::{Presence, presence_from_raw};

mod exceptions;
mod log_ban;
mod ordinary;
mod removed;
use crate::telegram::group_admin::permissions::Bans;
pub use exceptions::{Exception, Restriction};

const PAGE: i32 = 50;

#[derive(Clone, Debug)]
pub enum Request {
    List {
        offset: i32,
        list: List,
    },
    Apply(Change),
    Inspect(PeerRef),
    InspectAdmin(PeerRef),
    LogBan {
        user: PeerRef,
        was_admin: bool,
        report: Option<i32>,
    },
    Restrict(Restriction),
    Restore {
        user: PeerRef,
        previous: Exception,
        invite: bool,
    },
    Rank {
        user: PeerRef,
        previous: Role,
        rank: String,
    },
    Remove {
        user: PeerRef,
        previous: Role,
        outside: bool,
    },
}

#[derive(Clone, Debug)]
pub enum List {
    Admins,
    Members(String),
    Roster(String),
    Exceptions(String),
    Removed(String),
    Candidates(String),
}

#[derive(Clone, Debug)]
pub enum Page {
    Participants {
        rows: Vec<Participant>,
        next: Option<i32>,
        access: Option<Access>,
    },
    Inspected(Box<Participant>, Access),
    Saved,
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub peer: Peer,
    pub title: String,
    pub date: i32,
}

#[derive(Clone, Debug)]
pub struct Participant {
    pub id: i64,
    pub reference: Option<PeerRef>,
    pub peer: Option<Peer>,
    pub invited_by_me: bool,
    pub exception: Option<Exception>,
    pub outside: bool,
    pub title: String,
    pub usernames: Vec<String>,
    pub role: Role,
    pub is_self: bool,
    pub bot_reads_messages: Option<bool>,
    pub presence: Presence,
    pub promoted_by: Option<Actor>,
    pub can_edit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Owner(Admin),
    Admin(Admin),
    Member(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admin {
    pub rights: Rights,
    pub rank: String,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub outside: bool,
    pub exception: Option<Exception>,
    pub user: PeerRef,
    pub previous: Role,
    pub rights: Option<Rights>,
    pub rank: Option<String>,
}

impl Role {
    pub fn rank(&self) -> &str {
        match self {
            Self::Member(rank) => rank,
            Self::Admin(admin) | Self::Owner(admin) => &admin.rank,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights(u32);

macro_rules! rights {
    ($($variant:ident => $field:ident),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub enum Right { $($variant),+ }

        impl Rights {
            const ALL: Self = Self($( (1 << Right::$variant as u32) )|+);

            pub(crate) fn from_raw(e::ChatAdminRights::Rights(raw): &e::ChatAdminRights) -> Self {
                let mut rights = Self::default();
                $(rights.set(Right::$variant, raw.$field);)+
                rights
            }

            pub(crate) fn into_raw(self) -> e::ChatAdminRights {
                t::ChatAdminRights { $($field: self.has(Right::$variant)),+ }.into()
            }
        }
    };
}

rights! {
    Info => change_info,
    Post => post_messages,
    Edit => edit_messages,
    Delete => delete_messages,
    Ban => ban_users,
    Invite => invite_users,
    Pin => pin_messages,
    AddAdmins => add_admins,
    Anonymous => anonymous,
    Call => manage_call,
    Other => other,
    Topics => manage_topics,
    PostStories => post_stories,
    EditStories => edit_stories,
    DeleteStories => delete_stories,
    Direct => manage_direct_messages,
    Ranks => manage_ranks,
    Linked => manage_linked_peers,
    Welcome => manage_welcome_messages,
}

impl Rights {
    pub(crate) fn union(self, other:Self)->Self { Self(self.0 | other.0) }

    pub fn has(self, right: Right) -> bool {
        self.0 & (1 << right as u32) != 0
    }

    pub fn set(&mut self, right: Right, checked: bool) {
        let bit = 1 << right as u32;
        self.0 = (self.0 & !bit) | if checked { bit } else { 0 };
    }

    pub(crate) fn from_flags(flags: &[Right]) -> Self {
        Self(
            flags
                .iter()
                .fold(0, |bits, right| bits | (1 << *right as u32)),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub can_add: bool,
    pub group: bool,
    pub forum: bool,
    pub allowed: Rights,
    pub always_enabled: Rights,
    creator: bool,
    pub basic: bool,
    edit_own_rank: bool,
    pub invite: bool,
    pub gigagroup: bool,
    pub defaults: Bans,
}

impl Access {
    pub(in crate::telegram) fn for_peer(peer: &Peer) -> Option<Self> {
        if let Peer::Group(group) = peer
            && let e::Chat::Chat(chat) = &group.raw
        {
            return ordinary::access(chat);
        }
        Self::for_channel(raw_channel(peer)?)
    }

    pub(super) fn for_basic(chat: &t::Chat) -> Option<Self> {
        ordinary::access(chat)
    }

    pub(super) fn for_channel(channel: &t::Channel) -> Option<Self> {
        if channel.left || channel.monoforum {
            return None;
        }
        let allowed = if channel.creator {
            Rights::ALL
        } else {
            channel
                .admin_rights
                .as_ref()
                .map_or_else(Rights::default, Rights::from_raw)
        };
        let mut always_enabled = Rights::default();
        if channel.megagroup
            && let Some(e::ChatBannedRights::Rights(bans)) = &channel.default_banned_rights
        {
            always_enabled.set(Right::Info, !bans.change_info);
            always_enabled.set(Right::Pin, !bans.pin_messages);
        }
        Some(Self {
            can_add: !channel.left && !channel.monoforum && allowed.has(Right::AddAdmins),
            group: channel.megagroup,
            forum: channel.forum,
            allowed,
            always_enabled,
            defaults: Bans::defaults(
                channel.default_banned_rights.as_ref(),
                channel.username.is_some()
                    || channel
                        .usernames
                        .as_ref()
                        .is_some_and(|v| v.iter().any(|e::Username::Username(x)| x.active)),
            ),
            creator: channel.creator,
            basic: false,
            edit_own_rank: channel.creator
                || channel.admin_rights.is_some()
                || !(channel
                    .default_banned_rights
                    .as_ref()
                    .is_some_and(|e::ChatBannedRights::Rights(r)| r.edit_rank)
                    || channel
                        .banned_rights
                        .as_ref()
                        .is_some_and(|e::ChatBannedRights::Rights(r)| r.edit_rank)),
            invite: super::channel_can_invite(channel),
            gigagroup: channel.gigagroup,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(allowed: Rights) -> Self {
        Self {
            can_add: true,
            group: true,
            forum: false,
            allowed,
            always_enabled: Rights::default(),
            creator: false,
            basic: false,
            edit_own_rank: false,
            invite: false,
            gigagroup: false,
            defaults: Bans::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_owner_test(group: bool) -> Self {
        Self {
            creator: true,
            group,
            ..Self::for_test(Rights::ALL)
        }
    }

    pub fn new_admin_rights(self) -> Rights {
        use Right::*;
        if self.basic {
            return ordinary::default_rights(false);
        }
        let shared = Rights::from_flags(&[
            Info,
            Delete,
            Ban,
            Invite,
            Call,
            PostStories,
            EditStories,
            DeleteStories,
            Welcome,
        ]);
        let specific = if self.group {
            Rights::from_flags(&[Pin, Ranks])
        } else {
            Rights::from_flags(&[Post, Edit, Direct])
        };
        let mut rights = Rights((shared.0 | specific.0) & self.allowed.0);
        rights.set(Topics, self.forum && self.allowed.has(Topics));
        rights
    }

    pub fn can_edit(self, user: &Participant) -> bool {
        self.can_add
            && user.reference.is_some()
            && !user.is_self
            && match &user.role {
                Role::Owner(_) => false,
                Role::Admin(_) => self.creator || user.can_edit,
                Role::Member(_) => true,
            }
    }

    pub fn own_admin(self, user: &Participant) -> bool {
        self.creator
            && user.is_self
            && matches!(user.role, Role::Owner(_))
            && user.reference.is_some()
    }

    pub fn can_tag(self, user: &Participant) -> bool {
        self.group
            && user.reference.is_some()
            && if user.is_self {
                self.edit_own_rank
            } else {
                self.allowed.has(Right::Ranks)
                    && match &user.role {
                        Role::Owner(_) => false,
                        Role::Admin(_) => self.creator || user.can_edit,
                        Role::Member(_) => true,
                    }
            }
    }

    pub fn exceptions(self) -> bool {
        self.group
            && !self.gigagroup
            && (!self.basic || self.creator)
            && self.allowed.has(Right::Ban)
    }
    pub fn can_restrict(self, user: &Participant) -> bool {
        user.reference.is_some()
            && !user.is_self
            && self.allowed.has(Right::Ban)
            && match user.role {
                Role::Owner(_) => false,
                Role::Admin(_) => self.creator || user.can_edit,
                Role::Member(_) => true,
            }
    }

    pub fn can_kick(self, user: &Participant) -> bool {
        self.can_restrict(user)
            || (self.basic
                && !user.is_self
                && user.reference.is_some()
                && user.invited_by_me
                && matches!(user.role, Role::Member(_)))
    }

    pub fn can_save_rights(self, rights: Rights) -> bool {
        rights != Rights::default() || self.allowed.has(Right::Other)
    }
}

struct Membership {
    id: i64,
    role: Role,
    can_edit: bool,
    promoted_by: Option<(i64, i32)>,
    invited_by: Option<i64>,
    exception: Option<Exception>,
    outside: bool,
}

impl Membership {
    fn from_channel(participant: e::ChannelParticipant) -> Option<Self> {
        Self::parse(participant, false)
    }

    fn parse(participant: e::ChannelParticipant, removed: bool) -> Option<Self> {
        let mut exception = None;
        let (id, role, can_edit, promoted_by) = match participant {
            e::ChannelParticipant::Banned(value) => {
                let id = crate::telegram::peer_id(&value.peer);
                let e::ChatBannedRights::Rights(raw) = value.banned_rights;
                if id == i64::MIN || raw.view_messages != removed || (!removed && id <= 0) {
                    return None;
                }
                exception = Some(Exception {
                    removed,
                    bans: Bans::read(&raw),
                    until: raw.until_date,
                    since: value.date,
                    by: value.kicked_by,
                });
                (
                    id,
                    Role::Member(value.rank.unwrap_or_default()),
                    false,
                    Some((value.kicked_by, value.date)),
                )
            }
            e::ChannelParticipant::Creator(value) => (
                value.user_id,
                Role::Owner(Admin {
                    rights: Rights::from_raw(&value.admin_rights),
                    rank: value.rank.unwrap_or_default(),
                }),
                false,
                None,
            ),
            e::ChannelParticipant::Admin(value) => (
                value.user_id,
                Role::Admin(Admin {
                    rights: Rights::from_raw(&value.admin_rights),
                    rank: value.rank.unwrap_or_default(),
                }),
                value.can_edit,
                Some((value.promoted_by, value.date)),
            ),
            e::ChannelParticipant::Participant(value) => (
                value.user_id,
                Role::Member(value.rank.unwrap_or_default()),
                false,
                None,
            ),
            e::ChannelParticipant::ParticipantSelf(value) => (
                value.user_id,
                Role::Member(value.rank.unwrap_or_default()),
                false,
                None,
            ),
            _ => return None,
        };
        Some(Self {
            id,
            role,
            can_edit,
            promoted_by,
            invited_by: None,
            exception,
            outside: false,
        })
    }

    async fn with_user(self, peers: &[Peer], include_self: bool) -> Option<Participant> {
        let promoted_by = self.promoted_by.and_then(|(id, date)| {
            let peer = peers
                .iter()
                .find(|peer| peer.id().bot_api_dialog_id() == Some(id))?;
            Some(Actor {
                peer: peer.clone(),
                title: name(peers, id),
                date,
            })
        });
        if self.id < 0 && self.exception.is_some_and(|e| e.removed) {
            let peer = peers
                .iter()
                .find(|p| p.id().bot_api_dialog_id() == Some(self.id))?;
            return Some(Participant {
                id: self.id,
                reference: peer.to_ref().await.ok().flatten(),
                peer: Some(peer.clone()),
                invited_by_me: false,
                exception: self.exception,
                outside: false,
                title: name(peers, self.id),
                usernames: peer.username().map(str::to_owned).into_iter().collect(),
                role: self.role,
                is_self: false,
                bot_reads_messages: None,
                presence: Presence::Unknown,
                promoted_by,
                can_edit: false,
            });
        }
        let user = peers.iter().find_map(|peer| match peer {
            Peer::User(user) if user.id().bare_id() == Some(self.id) => Some(user),
            _ => None,
        })?;
        let administrator = !matches!(&self.role, Role::Member(_));
        if !include_self && !administrator && (user.is_self() || user.deleted()) {
            return None;
        }
        let mut usernames: Vec<_> = user.usernames().into_iter().map(str::to_owned).collect();
        usernames.extend(user.username().map(str::to_owned));
        Some(Participant {
            id: self.id,
            exception: self.exception,
            outside: self.outside,
            peer: Some(Peer::User(user.clone())),
            invited_by_me: self.invited_by.is_some_and(|id| {
                peers.iter().any(
                    |p| matches!(p, Peer::User(me) if me.is_self() && me.id().bare_id()==Some(id)),
                )
            }),
            reference: user
                .to_ref()
                .await
                .ok()
                .flatten()
                .filter(|_| !user.deleted() || self.exception.is_some_and(|e| e.removed)),
            title: name(peers, self.id),
            usernames,
            role: self.role,
            is_self: user.is_self(),
            bot_reads_messages: user.is_bot().then(|| administrator || !user.bot_privacy()),
            presence: presence_from_raw(user.status()),
            promoted_by,
            can_edit: self.can_edit,
        })
    }
}

pub(in crate::telegram) async fn load(
    client: &Client,
    peer: PeerRef,
    request: Request,
) -> Result<Loaded> {
    ensure!(
        matches!(peer.id.kind(), PeerKind::Channel | PeerKind::Chat),
        "Список администраторов недоступен"
    );
    match request {
        Request::List { offset, list } if peer.id.kind() == PeerKind::Chat => {
            ensure!(offset == 0, "Группа недоступна");
            let (members, peers, access) = ordinary::load(client, peer).await?;
            let mut page = participant_page(members, peers, &list, None, Some(access)).await;
            if let List::Members(query) | List::Roster(query) | List::Candidates(query) = &list
                && !query.is_empty()
                && let super::Page::Admins(Page::Participants { rows, .. }) = &mut page.page
            {
                let query = query.to_lowercase();
                rows.retain(|row| {
                    row.title.to_lowercase().contains(&query)
                        || row
                            .usernames
                            .iter()
                            .any(|n| n.to_lowercase().starts_with(&query))
                });
            }
            exceptions::extend(client, &mut page, &list, offset).await?;
            Ok(page)
        }
        Request::List { offset, list } => {
            let access = async {
                if offset == 0
                    && matches!(
                        list,
                        List::Admins | List::Roster(_) | List::Exceptions(_) | List::Removed(_)
                    )
                {
                    crate::telegram::resolve::peer(client, peer)
                        .await
                        .ok()
                        .as_ref()
                        .and_then(Access::for_peer)
                } else {
                    None
                }
            };
            let get_participants = f::channels::GetParticipants {
                channel: peer.into(),
                filter: match &list {
                    List::Admins => e::ChannelParticipantsFilter::ChannelParticipantsAdmins,
                    List::Removed(query) => {
                        t::ChannelParticipantsKicked { q: query.clone() }.into()
                    }
                    List::Exceptions(query) => {
                        t::ChannelParticipantsBanned { q: query.clone() }.into()
                    }
                    List::Roster(query) | List::Members(query) | List::Candidates(query)
                        if query.is_empty() =>
                    {
                        e::ChannelParticipantsFilter::ChannelParticipantsRecent
                    }
                    List::Roster(query) | List::Members(query) | List::Candidates(query) => {
                        t::ChannelParticipantsSearch { q: query.clone() }.into()
                    }
                },
                offset,
                limit: PAGE,
                hash: 0,
            };
            let (result, access) = tokio::join!(client.invoke(&get_participants), access);
            let e::channels::ChannelParticipants::Participants(result) = result? else {
                return Ok(participant_page(Vec::new(), Vec::new(), &list, None, access).await);
            };
            let next = offset.saturating_add(result.participants.len() as i32);
            let next = (next < result.count && next > offset).then_some(next);
            let members = result
                .participants
                .into_iter()
                .filter_map(|participant| {
                    Membership::parse(participant, matches!(list, List::Removed(_)))
                })
                .collect();
            let peers = peer_list(client, result.users, result.chats);
            let access = access.or_else(|| {
                peers
                    .iter()
                    .find(|item| item.id() == peer.id)
                    .and_then(Access::for_peer)
            });
            let mut page = participant_page(members, peers, &list, next, access).await;
            exceptions::extend(client, &mut page, &list, offset).await?;
            Ok(page)
        }
        Request::LogBan {
            user,
            was_admin,
            report,
        } => log_ban::apply(client, peer, user, was_admin, report).await,
        Request::Restore {
            user,
            previous,
            invite,
        } => removed::restore(client, peer, user, previous, invite).await,
        Request::Inspect(user) | Request::InspectAdmin(user) => {
            let admin = matches!(request, Request::InspectAdmin(_));
            let (access, person) = lookup_inner(client, peer, user, true, admin).await?;
            let peers = person.peer.clone().into_iter().collect();
            Ok(Loaded {
                page: super::Page::Admins(Page::Inspected(Box::new(person), access)),
                peers,
            })
        }
        Request::Restrict(edit) => exceptions::save(client, peer, edit).await,
        Request::Apply(change) => apply(client, peer, change).await,
        Request::Rank {
            user,
            previous,
            rank,
        } => {
            let (access, target) = target(client, peer, user).await?;
            ensure!(
                access.can_tag(&target) && target.role == previous,
                "Права участника изменились"
            );
            save_rank(client, peer, user, previous.rank(), &rank).await?;
            Ok(super::Page::Admins(Page::Saved).into())
        }
        Request::Remove {
            user,
            previous,
            outside,
        } => {
            let (access, target) = lookup(client, peer, user, outside).await?;
            ensure!(target.outside == outside, "Участие в группе изменилось");
            ensure!(
                access.can_kick(&target) && target.role == previous,
                "Права участника изменились"
            );
            if access.basic {
                client
                    .invoke(&f::messages::DeleteChatUser {
                        chat_id: peer.id.bare_id_unchecked(),
                        user_id: user.into(),
                        revoke_history: false,
                    })
                    .await?;
            } else {
                client
                    .invoke(&f::channels::EditBanned {
                        channel: peer.into(),
                        participant: user.into(),
                        banned_rights: log_ban::kicked(user.id.kind()),
                    })
                    .await?;
            }
            Ok(super::Page::Admins(Page::Saved).into())
        }
    }
}

async fn participant_page(
    mut members: Vec<Membership>,
    peers: Vec<Peer>,
    list: &List,
    next: Option<i32>,
    access: Option<Access>,
) -> Loaded {
    if matches!(list, List::Exceptions(_) | List::Removed(_)) {
        members.retain(|m| {
            m.exception
                .is_some_and(|e| e.removed == matches!(list, List::Removed(_)))
        });
    }
    if matches!(list, List::Admins) {
        members.retain(|member| !matches!(&member.role, Role::Member(_)));
        // ParticipantsBoxController preserves channel page order.
        if access.is_some_and(|a| a.basic) {
            members.sort_by_key(|member| !matches!(&member.role, Role::Owner(_)));
        }
    }
    let mut rows = Vec::with_capacity(members.len());
    for member in members {
        if let Some(row) = member
            .with_user(
                &peers,
                matches!(
                    list,
                    List::Roster(_) | List::Candidates(_) | List::Removed(_)
                ),
            )
            .await
        {
            rows.push(row);
        }
    }
    Loaded {
        page: super::Page::Admins(Page::Participants { rows, next, access }),
        peers,
    }
}

async fn save_rank(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    old: &str,
    rank: &str,
) -> Result<()> {
    if old != rank {
        ensure!(
            rank.encode_utf16().count() <= 16 && !rank.chars().any(char::is_control),
            "Некорректный тег"
        );
        client
            .invoke(&f::messages::EditChatParticipantRank {
                peer: peer.into(),
                participant: user.into(),
                rank: rank.to_owned(),
            })
            .await?;
    }
    Ok(())
}

async fn target(client: &Client, peer: PeerRef, user: PeerRef) -> Result<(Access, Participant)> {
    lookup(client, peer, user, false).await
}

async fn lookup(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    external: bool,
) -> Result<(Access, Participant)> {
    lookup_inner(client, peer, user, external, false).await
}

async fn lookup_inner(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    external: bool,
    admin: bool,
) -> Result<(Access, Participant)> {
    ensure!(user.id.kind() == PeerKind::User, "Пользователь недоступен");
    let missing = "Участник больше не доступен в этом чате";
    if peer.id.kind() == PeerKind::Chat {
        let (members, peers, access) = ordinary::load(client, peer).await?;
        let Some(membership) = members
            .into_iter()
            .find(|m| Some(m.id) == user.id.bare_id())
        else {
            ensure!(external, missing);
            return Ok((access, exceptions::outside(client, user).await?));
        };
        return Ok((
            access,
            membership.with_user(&peers, true).await.context(missing)?,
        ));
    }
    let request = f::channels::GetParticipant {
        channel: peer.into(),
        participant: user.into(),
    };
    let (current, target) = tokio::join!(
        crate::telegram::resolve::peer(client, peer),
        client.invoke(&request)
    );
    let access =
        Access::for_peer(&current?).context("Права управления администраторами недоступны")?;
    if external && target.as_ref().is_err_and(|e| e.is("USER_NOT_PARTICIPANT")) {
        return Ok((access, exceptions::outside(client, user).await?));
    }
    let e::channels::ChannelParticipant::Participant(result) = target?;
    let peers = peer_list(client, result.users, result.chats);
    if external && let e::ChannelParticipant::Left(p) = &result.participant {
        ensure!(
            Some(crate::telegram::peer_id(&p.peer)) == user.id.bare_id(),
            "Пользователь недоступен"
        );
        return Ok((access, exceptions::outside(client, user).await?));
    }
    let kicked = admin
        && matches!(&result.participant,e::ChannelParticipant::Banned(b) if matches!(&b.banned_rights, e::ChatBannedRights::Rights(raw) if raw.view_messages));
    let membership = if kicked {
        Membership::parse(result.participant, true)
    } else {
        Membership::from_channel(result.participant)
    }
    .context(missing)?;
    ensure!(
        Some(membership.id) == user.id.bare_id(),
        "Пользователь недоступен"
    );
    Ok((
        access,
        membership.with_user(&peers, true).await.context(missing)?,
    ))
}

// A participant can join, be restricted or be unbanned while the editor
// is open. Do not turn a save on one state into a different operation.
fn validate_membership(
    access: Access,
    target: &Participant,
    outside: bool,
    exception: Option<Exception>,
) -> Result<()> {
    ensure!(
        target.outside == outside && target.exception == exception,
        "Участие в группе изменилось. Откройте список заново."
    );
    if outside || exception.is_some_and(|e| e.removed) {
        ensure!(access.invite, "Нет прав на приглашение пользователя");
    }
    if exception.is_some() {
        ensure!(
            access.can_restrict(target),
            "Нет прав на снятие ограничений"
        );
    }
    Ok(())
}

async fn basic_admin(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    promote: bool,
    outside: bool,
) -> Result<()> {
    let edit = f::messages::EditChatAdmin {
        chat_id: peer.id.bare_id_unchecked(),
        user_id: user.into(),
        is_admin: promote,
    };
    let result = match client.invoke(&edit).await {
        Err(e) if promote && outside && e.is("USER_NOT_PARTICIPANT") => {
            // SaveChatAdmin only retries after the explicit invitation prompt.
            let (_, missing) =
                crate::telegram::group_admin::add_people(client, peer, &[user], true).await?;
            ensure!(
                missing.is_empty(),
                "Не удалось пригласить пользователя в группу"
            );
            client.invoke(&edit).await?
        }
        result => result?,
    };
    ensure!(result, "Telegram не изменил права");
    Ok(())
}

async fn apply(client: &Client, peer: PeerRef, change: Change) -> Result<Loaded> {
    let Change {
        user,
        outside,
        exception,
        previous,
        rights,
        rank,
    } = change;
    let (access, target) = lookup_inner(client, peer, user, outside, true).await?;
    validate_membership(access, &target, outside, exception)?;
    ensure!(
        rank.as_deref()
            .is_none_or(|s| s.encode_utf16().count() <= 16 && !s.chars().any(char::is_control)),
        "Некорректный тег"
    );
    let owner = access.own_admin(&target);
    if owner {
        let Role::Owner(current) = &target.role else {
            unreachable!()
        };
        let mut permitted = current.rights;
        permitted.set(
            Right::Anonymous,
            rights.is_some_and(|r| r.has(Right::Anonymous)),
        );
        ensure!(
            access.group && previous == target.role && rights == Some(permitted),
            "Нельзя изменить эти права владельца"
        );
        if permitted == current.rights {
            if let Some(rank) = rank.as_deref() {
                save_rank(client, peer, user, &current.rank, rank).await?;
            }
            return Ok(super::Page::Admins(Page::Saved).into());
        }
    } else {
        ensure!(
            access.can_edit(&target),
            "У вас нет прав для этого действия"
        );
    }
    let demote = rights.is_none();
    ensure!(
        !demote || matches!(previous, Role::Admin(_)),
        "Нельзя снять права с этого участника"
    );
    let desired = if let Some(mut rights) = rights {
        rights.set(
            Right::Other,
            rights.has(Right::Other) || access.allowed.has(Right::Other),
        );
        rights
    } else {
        Rights::default()
    };
    ensure!(
        demote || access.can_save_rights(desired),
        "Выберите хотя бы одно право администратора"
    );
    let changed = "Права участника уже изменились. Откройте список администраторов снова";
    if target.role != previous {
        let already_applied = match &target.role {
            Role::Member(_) => demote,
            Role::Admin(admin) => {
                !demote
                    && admin.rights == desired
                    && rank.as_ref().is_none_or(|rank| rank == &admin.rank)
            }
            Role::Owner(_) => false,
        };
        ensure!(already_applied, "{changed}");
        return Ok(super::Page::Admins(Page::Saved).into());
    }
    let current = match &previous {
        Role::Admin(admin) | Role::Owner(admin) => admin.rights,
        _ => Rights::default(),
    };
    ensure!(
        demote || ((current.0 ^ desired.0) & !access.allowed.0 == 0),
        "У вас нет прав для этого действия"
    );
    if access.basic && (demote || desired == ordinary::default_rights(false)) {
        if demote || matches!(previous, Role::Member(_)) {
            basic_admin(client, peer, user, !demote, outside).await?;
        }
        if let Some(rank) = rank.as_deref() {
            save_rank(client, peer, user, previous.rank(), rank).await?;
        }
    } else {
        let edit = |channel: PeerRef| f::channels::EditAdmin {
            channel: channel.into(),
            user_id: user.into(),
            admin_rights: desired.into_raw(),
            rank: if demote { Some(String::new()) } else { rank },
        };
        if access.basic {
            let (group, upgraded) =
                crate::telegram::channel_settings::basic::upgrade(client, peer).await?;
            let error = client
                .invoke(&edit(upgraded))
                .await
                .err()
                .map(|err| err.to_string());
            return Ok(Loaded {
                peers: vec![group.clone()],
                page: super::Page::Settings(crate::telegram::channel_settings::Page::Migrated {
                    group,
                    error,
                }),
            });
        }
        client.invoke(&edit(peer)).await?;
    }
    Ok(super::Page::Admins(Page::Saved).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_administrator_rights_respect_scope_and_round_trip_to_telegram() {
        let access = Access {
            can_add: true,
            group: true,
            forum: true,
            allowed: Rights::from_flags(&[
                Right::AddAdmins,
                Right::Delete,
                Right::Topics,
                Right::Pin,
            ]),
            always_enabled: Rights::default(),
            creator: false,
            basic: false,
            edit_own_rank: false,
            invite: false,
            gigagroup: false,
            defaults: Bans::default(),
        };
        let rights = access.new_admin_rights();
        let e::ChatAdminRights::Rights(wire) = rights.into_raw();
        assert!(wire.delete_messages && wire.manage_topics && wire.pin_messages);
        assert!(!wire.add_admins && !wire.post_messages && !wire.ban_users);
        assert_eq!(Rights::from_raw(&wire.into()), rights);
        assert!(!access.can_save_rights(Rights::default()));
    }
}
