use anyhow::{Context, Result};
use grammers_client::{Client, peer::Peer};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::collections::HashSet;

pub(crate) mod invite_links;
pub(crate) mod appearance;
pub(crate) mod permissions;
pub(crate) mod welcome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topics {
    Disabled,
    Tabs,
    List,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub topics: Option<Topics>,
    pub history_hidden: Option<bool>,
    pub restrictions: Option<Restrictions>,
    pub permission_locks: permissions::Bans,
    pub reactions: Option<(e::ChatReactions, Option<i32>)>,
    pub paid_reactions: Option<bool>,
    pub appearance: bool,
    pub can_set_stickers: bool,
    pub welcome: Option<bool>,
    pub invites: bool,
    pub invite_count: Option<i32>,
    pub join_requests: i32,
    pub admins: Option<i32>,
    pub view_admins: bool,
    pub members: Option<i32>,
    pub view_members: bool,
    pub removed: Option<i32>,
    pub exceptions: Option<i32>,
    pub paid_available: bool,
    pub view_removed: bool,
    pub community: Option<Option<i64>>,
    pub linked_peer: Option<Peer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Restrictions {
    pub rights: t::ChatBannedRights,
    pub slowmode: i32,
    pub boosts: i32,
    pub paid: i64,
}

#[derive(Clone, Debug)]
pub struct ReactionOptions {
    pub active: Vec<crate::reactions::model::ReactionId>,
    pub max: u16,
    pub level: usize,
    pub custom_limit: usize,
}

#[derive(Clone, Debug)]
pub enum Request {
    Reactions { broadcast: bool },
    Appearance(appearance::Request),
    SaveReactions {
        available: e::ChatReactions,
        limit: Option<i32>,
        paid: Option<bool>,
    },
    InviteLinks(invite_links::Request),
    Welcome(welcome::Request),

    Contacts,
    SearchInvitees(String),
    InviteUsers { users: Vec<Peer>, pass_history: bool },
    ExportInviteLink,

    Communities,
    Link {
        community: i64,
        visible: bool,
        remove: bool,
    },
    CreateCommunity {
        photo: Option<std::sync::Arc<[u8]>>,
        title: String,
        visible: bool,
    },
    DeleteGroup,
}



#[derive(Clone, Debug)]
pub enum Page {
    Reactions(ReactionOptions),
    Appearance(appearance::Page),
    InviteLinks(invite_links::Page),
    Welcome(welcome::Page),

    Contacts(InviteCandidates),
    InviteSearch(String, Vec<Peer>),
    Invited { added: Vec<i64>, missing: Vec<i64> },
    InviteLink(t::ChatInviteExported),
    Communities(Vec<Peer>),
    CommunityRequestSent,
    CommunityPhotoFailed,
    Changed,

    Deleted,
}

#[derive(Clone, Debug)]
pub struct InviteCandidates {
    pub contacts: Vec<Peer>,
    pub members: HashSet<i64>,
    pub count: i32,
    pub limit: i32,
    // Only basic chats offer to forward their last 100 messages on invite.
    pub basic_title: Option<String>,
    pub link: Option<t::ChatInviteExported>,
    pub can_export: bool,
}

fn contact(client: &Client, raw: e::User) -> Option<Peer> {
    let user = grammers_client::peer::User::from_raw(client, raw);
    (!user.is_self() && !user.deleted()).then_some(Peer::User(user))
}

async fn invite_candidates(client: &Client, peer: PeerRef) -> Result<InviteCandidates> {
    let contacts = f::contacts::GetContacts { hash: 0 };
    let config = f::help::GetConfig {};
    let (contacts, config, details) = tokio::try_join!(
        async { Ok::<_, anyhow::Error>(client.invoke(&contacts).await?) },
        async { Ok(client.invoke(&config).await?) },
        super::channel_settings::full(client, peer)
    )?;
    let e::Config::Config(config) = config;
    let (channel, basic, chats) = details;
    let mut members = HashSet::new();
    let (count, can_export, exported, limit, basic_title) = if let Some(full) = basic {
        let chat = chats.into_iter().find_map(|raw| match raw {
            e::Chat::Chat(chat) if chat.id == full.id => Some(chat),
            _ => None,
        }).context("Telegram не вернул права доступа к группе")?;
        let rights = super::channel_tools::chat_rights(&chat);
        anyhow::ensure!(rights.invite_members, "У вас нет прав на добавление участников");
        let can_export = chat.creator
            || matches!(chat.admin_rights, Some(e::ChatAdminRights::Rights(r)) if r.invite_users);
        if let e::ChatParticipants::Participants(list) = full.participants {
            members.extend(list.participants.into_iter().map(|item| match item {
                e::ChatParticipant::Creator(p) => p.user_id,
                e::ChatParticipant::Admin(p) => p.user_id,
                e::ChatParticipant::Participant(p) => p.user_id,
            }));
        }
        (chat.participants_count.max(1), can_export, full.exported_invite, config.megagroup_size_max, Some(chat.title))
    } else {
        let full = channel.context("Telegram не вернул сведения о группе")?;
        let channel = chats.into_iter().find_map(|raw| match raw {
            e::Chat::Channel(channel) if channel.id == full.id => Some(channel),
            _ => None,
        }).context("Telegram не вернул права доступа к группе")?;
        anyhow::ensure!(super::channel_tools::channel_can_invite(&channel), "У вас нет прав на добавление участников");
        let can_export = channel.creator
            || matches!(channel.admin_rights, Some(e::ChatAdminRights::Rights(rights)) if rights.invite_users);
        let mut count = full.participants_count.or(channel.participants_count).unwrap_or_default();
        if let Ok(e::channels::ChannelParticipants::Participants(page)) = client.invoke(
                &f::channels::GetParticipants {
                    channel: peer.into(),
                    filter: e::ChannelParticipantsFilter::ChannelParticipantsRecent,
                    offset: 0,
                    limit: config.chat_size_max,
                    hash: 0,
                }).await
        {
            count = count.max(page.count);
            members.extend(page.participants.into_iter().filter_map(|row| match row {
                e::ChannelParticipant::Participant(row) => Some(row.user_id),
                e::ChannelParticipant::ParticipantSelf(row) => Some(row.user_id),
                e::ChannelParticipant::Creator(row) => Some(row.user_id),
                e::ChannelParticipant::Admin(row) => Some(row.user_id),
                _ => None,
            }));
        }
        let limit = if channel.megagroup { config.megagroup_size_max } else { config.chat_size_max };
        (count, can_export, full.exported_invite, limit, None)
    };
    let link = match exported {
        Some(e::ExportedChatInvite::ChatInviteExported(invite)) if can_export && !invite.revoked => Some(invite),
        _ => None,
    };
    let mut contacts = match contacts {
        e::contacts::Contacts::Contacts(list) => list.users.into_iter()
            .filter_map(|user| contact(client, user)).collect::<Vec<_>>(),
        e::contacts::Contacts::NotModified => Vec::new(),
    };
    contacts.sort_by_cached_key(|peer| match peer {
        Peer::User(user) => crate::text::names::sort_key(&crate::text::names::peer::display_name(
            user.first_name(), user.last_name(),
        )),
        _ => Vec::new(),
    });
    Ok(InviteCandidates {
        contacts,
        count: count.max(members.len() as i32),
        members,
        limit,
        basic_title,
        link,
        can_export,
    })
}

pub fn settings(channel: &t::Channel, full: &t::ChannelFull) -> Option<Group> {
    if channel.monoforum {
        return None;
    }
    let admin = channel
        .admin_rights
        .as_ref()
        .map(|e::ChatAdminRights::Rights(rights)| rights);
    let can = |check: fn(&t::ChatAdminRights) -> bool| channel.creator || admin.is_some_and(check);
    let public = channel.username.is_some()
        || channel
            .usernames
            .as_ref()
            .is_some_and(|names| names.iter().any(|e::Username::Username(name)| name.active));
    Some(Group {
        topics: (channel.megagroup && channel.creator).then_some(if !channel.forum {
            Topics::Disabled
        } else if channel.forum_tabs {
            Topics::Tabs
        } else {
            Topics::List
        }),
        history_hidden: (channel.megagroup && can(|rights| rights.ban_users)
            && (!public || (channel.creator && full.can_set_username)))
            .then_some(full.hidden_prehistory),
        permission_locks: permissions::Bans::admin_locks(channel.creator, admin, public || full.linked_chat_id.is_some()),
        restrictions: (channel.megagroup && !channel.gigagroup && can(|rights| rights.ban_users)).then(|| Restrictions {
            rights: channel
                .default_banned_rights
                .as_ref()
                .map(|e::ChatBannedRights::Rights(rights)| rights.clone())
                .unwrap_or_else(unrestricted),
            slowmode: full.slowmode_seconds.unwrap_or(0),
            boosts: full.boosts_unrestrict.unwrap_or(0),
            paid: full.send_paid_messages_stars.unwrap_or(0),
        }),
        reactions: can(|rights| rights.change_info).then(|| {
            (
                full.available_reactions
                    .clone()
                    .unwrap_or(e::ChatReactions::None),
                full.reactions_limit,
            )
        }),
        paid_reactions: channel.broadcast.then_some(full.paid_reactions_available),
        appearance: can(|rights| rights.change_info),
        can_set_stickers: channel.megagroup && full.can_set_stickers,
        welcome: (can(|rights| rights.manage_welcome_messages) && (channel.megagroup || !channel.left))
            .then_some(full.has_welcome_messages),
        invites: can(|rights| rights.invite_users),
        invite_count: None,
        join_requests: full.requests_pending.unwrap_or_default().max(0),
        admins: full.admins_count,
        view_admins: channel.megagroup || channel.creator || admin.is_some(),
        members: full.participants_count.or(channel.participants_count),
        view_members: full.can_view_participants && (!full.participants_hidden || channel.creator || admin.is_some()),
        removed: full.kicked_count,
        exceptions: full.banned_count,
        paid_available: full.paid_messages_available,
        view_removed: !channel.megagroup || channel.gigagroup,
        community: channel.creator.then_some(channel.linked_community_id),
        linked_peer: None,
    })
}

pub(super) fn unrestricted() -> t::ChatBannedRights {
    t::ChatBannedRights {
        view_messages: false,
        send_messages: false,
        send_media: false,
        send_stickers: false,
        send_gifs: false,
        send_games: false,
        send_inline: false,
        embed_links: false,
        send_polls: false,
        change_info: false,
        invite_users: false,
        pin_messages: false,
        manage_topics: false,
        send_photos: false,
        send_videos: false,
        send_roundvideos: false,
        send_audios: false,
        send_voices: false,
        send_docs: false,
        send_plain: false,
        edit_rank: false,
        send_reactions: false,
        manage_linked_peers: false,
        until_date: 0,
    }
}

pub async fn save_restrictions(
    client: &Client,
    peer: PeerRef,
    old: Restrictions,
    new: Restrictions,
) -> Result<()> {
    anyhow::ensure!(peer.id.kind() == PeerKind::Channel
        || (peer.id.kind() == PeerKind::Chat && old.slowmode == new.slowmode && old.boosts == new.boosts && old.paid == new.paid),
        "Для этой группы настройка недоступна");
    if old.rights != new.rights {
        client
            .invoke(&f::messages::EditChatDefaultBannedRights {
                peer: peer.into(),
                banned_rights: new.rights.into(),
            })
            .await?;
    }
    if old.slowmode != new.slowmode {
        client
            .invoke(&f::channels::ToggleSlowMode {
                channel: peer.into(),
                seconds: new.slowmode,
            })
            .await?;
    }
    if old.boosts != new.boosts {
        client
            .invoke(&f::channels::SetBoostsToUnblockRestrictions {
                channel: peer.into(),
                boosts: new.boosts,
            })
            .await?;
    }
    if old.paid != new.paid {
        client
            .invoke(&f::channels::UpdatePaidMessagesPrice {
                channel: peer.into(),
                broadcast_messages_allowed: false,
                send_paid_messages_stars: new.paid,
            })
            .await?;
    }
    Ok(())
}

pub(super) async fn search_invitees(client:&Client,query:&str)->Result<Vec<Peer>> {
    let e::contacts::Found::Found(result) = client.invoke(&f::contacts::Search {
        q: query.to_owned(), limit: 20, bots: false, broadcasts: false,
    }).await?;
    let mut users = super::saved::peer_map(client, result.users, Vec::new());
    Ok(result.my_results.into_iter().chain(result.results)
        .filter_map(|raw| users.remove(&super::peer_id(&raw)))
        .filter(|peer| matches!(peer, Peer::User(user) if !user.is_self() && !user.deleted()))
        .collect())
}

fn add_to_chat(chat_id:i64, user:PeerRef, pass_history:bool)->f::messages::AddChatUser {
    // Api::ChatParticipants::add. History sharing applies to basic chats alone.
    f::messages::AddChatUser { chat_id, user_id:user.into(), fwd_limit:if pass_history{100}else{0} }
}

pub(super) async fn add_people(client:&Client,peer:PeerRef,users:&[PeerRef],pass_history:bool)->Result<(Vec<i64>,Vec<i64>)> {
    use grammers_session::types::PeerKind;
    anyhow::ensure!(!users.is_empty() && users.iter().all(|u|u.id.kind()==PeerKind::User),"Выберите участников");
    let mut missing=Vec::new();
    let mut accept=|e::messages::InvitedUsers::Users(data):e::messages::InvitedUsers|{
        missing.extend(data.missing_invitees.into_iter().map(|e::MissingInvitee::Invitee(row)|row.user_id));
    };
    match peer.id.kind(){
        PeerKind::Chat=>{
            for &user in users{
                accept(client.invoke(&add_to_chat(peer.id.bare_id_unchecked(),user,pass_history)).await?);
            }
        }
        PeerKind::Channel=>{
            // Api::ChatParticipants::add limits each channels.inviteToChannel.
            for batch in users.chunks(100) {
                accept(client.invoke(&f::channels::InviteToChannel{
                    channel:peer.into(),users:batch.iter().copied().map(Into::into).collect(),
                }).await?);
            }
        }
        _=>anyhow::bail!("Группа недоступна"),
    }
    let added=users.iter().filter_map(|user| user.id.bot_api_dialog_id())
        .filter(|id|!missing.contains(id)).collect();
    Ok((added,missing))
}

// A modal can outlive a change of owner or a link made on another device.
fn validate_subject(owner:bool, linked:Option<i64>, expected:Option<i64>)->Result<()> {
    anyhow::ensure!(owner, "Нет прав на изменение сообщества");
    anyhow::ensure!(linked==expected,"Привязка сообщества изменилась. Откройте настройки заново.");
    Ok(())
}

async fn check_community(client:&Client,peer:PeerRef,expected:Option<i64>)->Result<Option<Peer>>{
    if peer.id.kind()==PeerKind::User {
        let user=super::peer_info::bot::editable_bot(client,peer).await?;
        validate_subject(user.bot_can_edit,user.linked_community_id,expected)?;
        return Ok(None);
    }
    anyhow::ensure!(peer.id.kind()==PeerKind::Channel,"Сообщество недоступно");
    let (_,_,chats)=super::channel_settings::full(client,peer).await?;
    let subject=chats.iter().find_map(|chat|match chat{
        e::Chat::Channel(channel) if channel.id==peer.id.bare_id_unchecked()=>Some(channel),
        _=>None,
    }).context("Чат недоступен")?;
    validate_subject(subject.creator && !subject.monoforum && !subject.left,subject.linked_community_id,expected)?;
    Ok(linked_community(client,&chats,expected))
}

pub(super) fn linked_community(client:&Client,chats:&[e::Chat],id:Option<i64>)->Option<Peer>{
    let id=id?;
    chats.iter().find(|chat|matches!(chat,e::Chat::Community(c) if c.id==id))
        .map(|chat|Peer::from_raw(client,chat.clone()))
}

#[cfg(test)]
#[test]
fn community_submission_requires_current_ownership_and_exact_previous_link(){
    for id in [None,Some(14),Some(21)] {
        for expected in [None,Some(14),Some(21)] {
            assert!(validate_subject(false,id,expected).is_err());
            assert_eq!(validate_subject(true,id,expected).is_ok(),id==expected);
        }
    }
}

pub async fn run(client: &Client, peer: PeerRef, request: Request) -> Result<Page> {
    match request {
        Request::Appearance(request) => appearance::run(client, peer, request).await.map(Page::Appearance),
        Request::Reactions { broadcast } => {
            let list = f::messages::GetAvailableReactions { hash: 0 };
            let (available, limits) = tokio::join!(client.invoke(&list), async {
                if !broadcast {
                    return Ok::<_, anyhow::Error>((1, 0, 0));
                }
                let request = f::premium::GetBoostsStatus { peer: peer.into() };
                let (cfg, result) = tokio::join!(
                    super::channel_settings::config_numbers(client),
                    client.invoke(&request),
                );
                let e::premium::BoostsStatus::Status(status) = result?;
                let max = cfg.get("reactions_uniq_max").copied().unwrap_or(11);
                let hard = cfg.get("boosts_channel_level_max").copied().unwrap_or(99);
                Ok((max.clamp(1, i32::from(u16::MAX)) as u16, status.level.max(0) as usize, hard.max(0) as usize))
            });
            let (max, level, custom_limit) = limits?;
            let e::messages::AvailableReactions::Reactions(result) = available? else {
                anyhow::bail!("Telegram не вернул доступные реакции");
            };
            let active = result.reactions.into_iter().filter_map(|e::AvailableReaction::Reaction(item)| {
                (!item.inactive).then_some(crate::reactions::model::ReactionId::Emoji(item.reaction))
            }).collect();
            Ok(Page::Reactions(ReactionOptions { active, max, level, custom_limit }))
        }
        Request::SaveReactions { available, limit, paid } => {
            client
                .invoke(&f::messages::SetChatAvailableReactions {
                    peer: peer.into(),
                    available_reactions: available,
                    reactions_limit: limit,
                    paid_enabled: paid,
                })
                .await?;
            Ok(Page::Changed)
        }
        Request::InviteLinks(request) => invite_links::run(client, peer, request).await.map(Page::InviteLinks),
        Request::Welcome(request) => welcome::run(client,peer,request).await.map(Page::Welcome),

        Request::Contacts => invite_candidates(client, peer).await.map(Page::Contacts),
        Request::SearchInvitees(query) => {
            let rows=search_invitees(client,&query).await?;
            Ok(Page::InviteSearch(query,rows))
        }
        Request::InviteUsers { users: selected, pass_history } => {
            let mut users = Vec::with_capacity(selected.len());
            for user in selected {
                let reference = user.to_ref().await.map_err(anyhow::Error::msg)?
                    .context("Пользователь недоступен")?;
                users.push(reference);
            }
            let (added, missing) = add_people(client, peer, &users, pass_history).await?;
            Ok(Page::Invited { added, missing })
        }
        Request::ExportInviteLink => {
            let result = client.invoke(&f::messages::ExportChatInvite {
                peer: peer.into(), legacy_revoke_permanent: false, request_needed: false,
                expire_date: None, usage_limit: None, title: None, subscription_pricing: None,
            }).await?;
            let e::ExportedChatInvite::ChatInviteExported(invite) = result else {
                anyhow::bail!("Telegram не вернул ссылку");
            };
            Ok(Page::InviteLink(invite))
        }

        Request::Communities => communities(client).await.map(Page::Communities),
        Request::Link {
            community,
            visible,
            remove,
        } => {
            let target=if let Some(target)=check_community(client,peer,remove.then_some(community)).await? {
                target
            } else {
                communities(client).await?.into_iter()
                    .find(|peer| peer.id().bare_id()==Some(community))
                    .context("Сообщество недоступно")?
            };
            let channel = target
                .to_ref()
                .await
                .map_err(anyhow::Error::msg)?
                .context("Сообщество ещё не синхронизировано")?;
            let result = client
                .invoke(&community_link(peer.into(), channel.into(), visible, remove))
                .await;
            if matches!(&result, Err(error) if error.is("COMMUNITY_REQUEST_CREATED")) {
                return Ok(Page::CommunityRequestSent);
            }
            result?;
            Ok(Page::Changed)
        }
        Request::CreateCommunity { title, visible, photo } => {
            let request = community_create(peer.into(), &title, visible)?;
            check_community(client,peer,None).await?;
            create_with_photo(
                request,
                photo,
                async |request| Ok(client.invoke(&request).await?),
                async |bytes| {
                    let size = bytes.len();
                    Ok(client.upload_stream(&mut std::io::Cursor::new(bytes), size, "photo.jpg".into()).await?.raw)
                },
                async |request| {
                    client.invoke(&request).await?;
                    Ok(())
                },
            ).await
        }
        Request::DeleteGroup => {
            client
                .invoke(&f::channels::DeleteChannel {
                    channel: peer.into(),
                })
                .await?;
            Ok(Page::Deleted)
        }
    }
}

fn community_create(peer: e::InputPeer, name: &str, visible: bool) -> Result<f::communities::Create> {
    let title = name.trim();
    anyhow::ensure!(!title.is_empty() && title.encode_utf16().count() <= 128, "Проверьте название сообщества");
    Ok(f::communities::Create { title: title.into(), about: None, hidden: !visible, peer })
}

fn community_link(peer: e::InputPeer, community: e::InputChannel, visible: bool, remove: bool) -> f::communities::TogglePeerLink {
    f::communities::TogglePeerLink {
        visible: visible && !remove,
        hidden: !visible && !remove,
        deleted: remove,
        community,
        peer,
    }
}

#[cfg(test)]
#[test]
fn community_writes_encode_target_and_exclusive_visibility_on_the_wire() {
    use grammers_tl_types::Serializable;
    let peer = || t::InputPeerUser { user_id: 42, access_hash: 352 }.into();
    let channel = || t::InputChannel { channel_id: 17, access_hash: 354 }.into();
    fn flags(request: &impl Serializable) -> u32 {
        let mut bytes = Vec::new();
        request.serialize(&mut |chunk| bytes.extend_from_slice(chunk));
        u32::from_le_bytes(bytes[4..8].try_into().unwrap())
    }
    for visible in [true, false] {
        let create = community_create(peer(), "  Test  ", visible).unwrap();
        assert_eq!(create.title, "Test");
        assert!(matches!(create.peer, e::InputPeer::User(ref user) if user.user_id == 42));
        assert_eq!(flags(&create), if visible { 0 } else { 2 });
        for remove in [true, false] {
            let link = community_link(peer(), channel(), visible, remove);
            assert!(matches!(link.community, e::InputChannel::Channel(ref c) if c.channel_id == 17));
            assert!(matches!(link.peer, e::InputPeer::User(ref user) if user.user_id == 42));
            let expected = if remove { 4 } else if visible { 1 } else { 2 };
            assert_eq!(flags(&link), expected);
        }
    }
    assert!(community_create(peer(), "  ", false).is_err());
    assert!(community_create(peer(), &"a".repeat(129), true).is_err());
}

fn created_community(result: &e::Updates) -> Option<t::InputChannel> {
    let chats = match result {
        e::Updates::Updates(u) => &u.chats,
        e::Updates::Combined(u) => &u.chats,
        _ => return None,
    };
    let mut candidates = chats.iter().filter_map(|c| match c {
        e::Chat::Community(c) if c.creator && !c.left => Some(t::InputChannel {
            channel_id: c.id, access_hash: c.access_hash?,
        }),
        _ => None,
    });
    let only = candidates.next()?;
    candidates.next().is_none().then_some(only)
}

#[cfg(test)]
#[test]
fn community_photo_requires_one_owned_target_with_an_access_hash() {
    let community = |id, creator, left, access_hash| e::Chat::Community(t::Community {
        id, creator, left, access_hash, min: false, collapsed_in_dialogs: false,
        title: "Test".to_owned(), photo: e::ChatPhoto::Empty, date: 0, admin_rights: None,
        default_banned_rights: None,
    });
    let mut chats = vec![
        community(1, false, false, Some(123)),
        community(2, true, true, Some(234)),
        community(3, true, false, None),
    ];
    let updates = |chats| e::Updates::Updates(t::Updates {
        chats, updates: Vec::new(), users: Vec::new(), date: 0, seq: 0,
    });
    assert!(created_community(&updates(chats.clone())).is_none());
    chats.push(community(4, true, false, Some(456)));
    let channel = created_community(&updates(chats.clone())).unwrap();
    assert_eq!((channel.channel_id, channel.access_hash), (4, 456));
    let combined = e::Updates::Combined(t::UpdatesCombined {
        chats: chats.clone(), updates: Vec::new(), users: Vec::new(), date: 0, seq: 1, seq_start: 0,
    });
    assert_eq!(created_community(&combined).unwrap().channel_id, 4);
    chats.push(community(5, true, false, Some(567)));
    assert!(created_community(&updates(chats)).is_none());
}

// Separate the irreversible create from its optional follow-up. The callbacks
// also let tests drive the real request sequence without a Telegram session.
async fn create_with_photo(
    request: f::communities::Create,
    photo: Option<std::sync::Arc<[u8]>>,
    create: impl AsyncFnOnce(f::communities::Create) -> Result<e::Updates>,
    upload: impl AsyncFnOnce(std::sync::Arc<[u8]>) -> Result<e::InputFile>,
    edit: impl AsyncFnOnce(f::channels::EditPhoto) -> Result<()>,
) -> Result<Page> {
    let result = create(request).await?;
    let Some(bytes) = photo else { return Ok(Page::Changed) };
    let Some(channel) = created_community(&result) else {
        return Ok(Page::CommunityPhotoFailed);
    };
    let Ok(file) = upload(bytes).await else {
        return Ok(Page::CommunityPhotoFailed);
    };
    let updated = edit(f::channels::EditPhoto {
        channel: channel.into(),
        photo: t::InputChatUploadedPhoto {
            file: Some(file), video: None, video_start_ts: None, video_emoji_markup: None,
        }.into(),
    }).await;
    Ok(if updated.is_ok() { Page::Changed } else { Page::CommunityPhotoFailed })
}

#[cfg(test)]
#[tokio::test]
async fn community_writes_only_upload_to_the_new_community_and_never_retry_creation() {
    use std::sync::Arc;
    use grammers_tl_types::Serializable;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode(&[20, 45, 255], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
    let jpeg: Arc<[u8]> = jpeg.into();
    for (failure, expected) in [
        ("create", vec!["create"]),
        ("no-photo", vec!["create"]),
        ("no-target", vec!["create"]),
        ("upload", vec!["create", "upload"]),
        ("edit", vec!["create", "upload", "edit"]),
        ("none", vec!["create", "upload", "edit"]),
    ] {
        let calls = std::cell::RefCell::new(Vec::new());
        let peer = t::InputPeerUser { user_id: 42, access_hash: 352 }.into();
        let result = create_with_photo(
            community_create(peer, "Test", false).unwrap(),
            (failure != "no-photo").then(|| jpeg.clone()),
            async |request| {
                calls.borrow_mut().push("create");
                assert!(request.hidden);
                anyhow::ensure!(failure != "create", "create failed");
                Ok(e::Updates::Updates(t::Updates {
                    chats: vec![e::Chat::Community(t::Community {
                        id: 19, creator: failure != "no-target", left: false, access_hash: Some(50),
                        min: false, collapsed_in_dialogs: false, title: request.title,
                        photo: e::ChatPhoto::Empty, date: 0, admin_rights: None,
                        default_banned_rights: None,
                    })],
                    updates: vec![], users: vec![], date: 0, seq: 0,
                }))
            },
            async |bytes| {
                calls.borrow_mut().push("upload");
                assert_eq!(bytes, jpeg);
                anyhow::ensure!(failure != "upload", "upload failed");
                Ok(t::InputFile { id: 30, name: "photo.jpg".into(), parts: 1, md5_checksum: String::new() }.into())
            },
            async |request| {
                calls.borrow_mut().push("edit");
                let mut data = vec![];
                request.serialize(&mut |part| data.extend_from_slice(part));
                assert!(data.windows(9).any(|part| part == b"photo.jpg"));
                assert!(matches!(request.channel, e::InputChannel::Channel(c) if c.channel_id == 19 && c.access_hash == 50));
                let e::InputChatPhoto::InputChatUploadedPhoto(photo) = request.photo else { panic!() };
                assert!(photo.file.is_some() && photo.video.is_none() && photo.video_emoji_markup.is_none());
                anyhow::ensure!(failure != "edit", "edit failed");
                Ok(())
            },
        ).await;
        assert_eq!(calls.into_inner(), expected);
        match failure {
            "create" => assert!(result.is_err()),
            "no-photo" | "none" => assert!(matches!(result, Ok(Page::Changed))),
            _ => assert!(matches!(result, Ok(Page::CommunityPhotoFailed))),
        }
    }
}

pub async fn invite_count(client: &Client, peer: PeerRef) -> Result<i32> {
    let e::messages::ExportedChatInvites::Invites(result) = client
        .invoke(&f::messages::GetExportedChatInvites {
            revoked: false,
            peer: peer.into(),
            admin_id: e::InputUser::UserSelf,
            offset_date: None,
            offset_link: None,
            limit: 1,
        })
        .await?;
    Ok(result.count)
}

async fn communities(client: &Client) -> Result<Vec<Peer>> {
    let result = client
        .invoke(&f::communities::GetJoinedCommunities {})
        .await?;
    let chats = match result {
        e::messages::Chats::Chats(r) => r.chats,
        e::messages::Chats::Slice(r) => r.chats,
    };
    Ok(chats
        .into_iter()
        .filter_map(|chat| {
            matches!(&chat, e::Chat::Community(community) if !community.left)
                .then(|| Peer::from_raw(client, chat))
        })
        .collect())
}



#[cfg(test)]
#[test]
fn basic_chat_invites_set_history_limit_only_on_explicit_request(){
    let user:e::InputPeer=t::InputPeerUser{user_id:51,access_hash:28}.into();
    for (share,limit) in [(true,100),(false,0)]{
        let request=add_to_chat(17,PeerRef::from(&user),share);
        assert_eq!(request.chat_id,17);
        assert_eq!(request.fwd_limit,limit);
        assert!(matches!(request.user_id,e::InputUser::User(value) if value.user_id==51 && value.access_hash==28));
    }
}
