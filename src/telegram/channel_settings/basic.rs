//! Ordinary groups use messages.getFullChat. The channel-only parts of the
//! editor must not be inferred from a creator flag on a basic chat.
use super::*;
use crate::telegram::{
    channel_tools::chat_rights,
    group_admin::{Group, Restrictions, Topics, unrestricted},
};

pub(super) fn settings(peer: PeerRef, full: t::ChatFull, chats: &[e::Chat]) -> Result<Manage> {
    ensure!(
        peer.id.kind() == PeerKind::Chat && peer.id.bare_id() == Some(full.id),
        "Группа недоступна"
    );
    let chat = chats
        .iter()
        .find_map(|raw| match raw {
            e::Chat::Chat(chat) if chat.id == full.id => Some(chat),
            _ => None,
        })
        .context("Группа недоступна")?;
    let rights = chat_rights(chat);
    ensure!(rights.manage, "У вас нет прав для управления");
    let admin = chat
        .admin_rights
        .as_ref()
        .map(|e::ChatAdminRights::Rights(r)| r);
    let can = |check: fn(&t::ChatAdminRights) -> bool| chat.creator || admin.is_some_and(check);
    let (admins, members) = match &full.participants {
        e::ChatParticipants::Participants(list) => (
            Some(
                list.participants
                    .iter()
                    .filter(|item| {
                        matches!(
                            item,
                            e::ChatParticipant::Creator(_) | e::ChatParticipant::Admin(_)
                        )
                    })
                    .count() as i32,
            ),
            Some(list.participants.len() as i32),
        ),
        _ => (None, Some(chat.participants_count)),
    };
    let moderate_members = can(|r| r.ban_users);
    let invites = can(|r| r.invite_users);
    let group = Group {
        topics: chat.creator.then_some(Topics::Disabled),
        history_hidden: chat.creator.then_some(true),
        permission_locks: crate::telegram::group_admin::permissions::Bans::admin_locks(chat.creator, admin, false),
        restrictions: moderate_members.then(|| Restrictions {
            rights: chat
                .default_banned_rights
                .as_ref()
                .map(|e::ChatBannedRights::Rights(b)| b.clone())
                .unwrap_or_else(unrestricted),
            slowmode: 0,
            boosts: 0,
            paid: 0,
        }),
        reactions: can(|r| r.change_info).then(|| {
            (
                full.available_reactions.unwrap_or(e::ChatReactions::None),
                full.reactions_limit,
            )
        }),
        paid_reactions: None,
        appearance: false,
        can_set_stickers: false,
        welcome: can(|r| r.manage_welcome_messages).then_some(full.has_welcome_messages),
        invites,
        invite_count: None,
        join_requests: full.requests_pending.unwrap_or_default().max(0),
        admins,
        members,
        view_admins: rights.joined,
        view_members: rights.joined,
        removed: None,
        exceptions: None,
        paid_available: false,
        view_removed: false,
        community: None,
        linked_peer: None,
    };
    Ok(Manage {
        peer,
        group: Some(group),
        title: chat.title.clone(),
        about: full.about,
        info: rights.edit_info,
        broadcast: false,
        signatures: false,
        profiles: false,
        autotranslation: None,
        autotranslation_level: 0,
        level: 0,
        can_post: false,

        primary_invite: match full.exported_invite {
            Some(e::ExportedChatInvite::ChatInviteExported(invite))
                if invites && !invite.revoked =>
            {
                Some(invite)
            }
            _ => None,
        },
        all_invites: None,
        usernames: Default::default(),
        join_to_write: None,
        join_request: false,
        apply_join_request_to_invites: false,
        has_location: false,
        forum: false,
        topics_min_members: 200,
        name_color: None,
        profile_color: None,
        name_colors: vec![],
        profile_colors: vec![],
        creator: chat.creator,
        protected: chat.noforwards,
        public_name: String::new(),
        edit_type: chat.creator,
        discussion: None,
        edit_discussion: false,
        direct_price: None,
        charge: Default::default(),
        photo: None,
    })
}

/// See EditPeerInfoBox::saveUsername, saveHistoryVisibility, saveForum and
/// ShowEditPermissions. Renaming, changing the photo, protection, or default
/// bans can all be done without changing the group's identity.
pub(super) fn needs_upgrade(change: &Changes) -> bool {
    change
        .public_name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty())
        || matches!(change.topics, Some(Topics::Tabs | Topics::List))
        || change.history_hidden == Some(false)
        || matches!(change.join_request, Some((true, _)))
        || change
            .group_restrictions
            .as_ref()
            .is_some_and(|r| r.slowmode > 0 || r.boosts > 0 || r.paid > 0)
}

fn destination(chats: &[e::Chat], old: i64) -> Option<i64> {
    chats.iter().find_map(|raw| match raw {
        e::Chat::Chat(chat) if chat.id == old => match &chat.migrated_to {
            Some(e::InputChannel::Channel(c)) => Some(c.channel_id),
            _ => None,
        },
        _ => None,
    })
}

/// migrations return multiple peers. Only continue editing the one actually
/// linked to this chat. Never retry an irreversible migration after an error.
pub(in crate::telegram) async fn upgrade(client: &Client, old: PeerRef) -> Result<(Peer, PeerRef)> {
    ensure!(old.id.kind() == PeerKind::Chat, "Группа недоступна");
    let chat_id = old.id.bare_id_unchecked();
    let response = client.invoke(&f::messages::MigrateChat { chat_id }).await?;
    let chats = match response {
        e::Updates::Updates(u) => u.chats,
        e::Updates::Combined(u) => u.chats,
        _ => vec![],
    };
    let missing = "Не удалось получить обновлённую группу. Откройте её заново.";
    let expected = destination(&chats, chat_id);
    let mut candidates = chats.into_iter().filter(|raw| {
        matches!(raw,
        e::Chat::Channel(channel) if !channel.left && channel.megagroup && !channel.min
            && channel.access_hash.is_some() && expected.is_none_or(|id|id==channel.id))
    });
    let new = Peer::from_raw(client, candidates.next().context(missing)?);
    ensure!(candidates.next().is_none(), missing);
    let reference = new
        .to_ref()
        .await
        .map_err(anyhow::Error::msg)?
        .context(missing)?;
    if expected.is_none() {
        let (full, _, _) = full(client, reference).await?;
        ensure!(
            full.is_some_and(|info| info.migrated_from_chat_id == Some(chat_id)),
            missing
        );
    }
    Ok((new, reference))
}

#[cfg(test)]
pub(in crate::telegram) mod tests;
