//! AyuGram ChatData::defaultAdminRights and ParticipantsAdditionalData.
//! A basic group only has a boolean admin flag, not a set of individual grants.
use super::*;

pub(super) fn default_rights(creator: bool) -> Rights {
    use Right::*;
    let mut rights = Rights::from_flags(&[Other, Info, Delete, Ban, Invite, Pin, Call, Welcome]);
    rights.set(AddAdmins, creator);
    rights
}

pub(super) fn access(chat: &t::Chat) -> Option<Access> {
    if chat.left || chat.deactivated || chat.migrated_to.is_some() {
        return None;
    }
    let allowed = if chat.creator {
        Rights::ALL
    } else {
        chat.admin_rights
            .as_ref()
            .map_or_else(Rights::default, Rights::from_raw)
    };
    let bans = chat
        .default_banned_rights
        .as_ref()
        .map(|e::ChatBannedRights::Rights(r)| r);
    let mut always_enabled = Rights::default();
    always_enabled.set(Right::Info, bans.is_none_or(|r| !r.change_info));
    always_enabled.set(Right::Pin, bans.is_none_or(|r| !r.pin_messages));
    Some(Access {
        basic: true,
        defaults: Bans::defaults(chat.default_banned_rights.as_ref(), false),
        creator: chat.creator,
        can_add: chat.creator,
        group: true,
        forum: false,
        allowed,
        always_enabled,
        invite: super::super::chat_can_invite(chat),
        gigagroup: false,
        edit_own_rank: chat.creator
            || chat.admin_rights.is_some()
            || bans.is_none_or(|r| !r.edit_rank),
    })
}

fn membership(raw: e::ChatParticipant) -> Membership {
    let (id, role, invited_by) = match raw {
        e::ChatParticipant::Creator(row) => (
            row.user_id,
            Role::Owner(Admin {
                rights: default_rights(true),
                rank: row.rank.unwrap_or_default(),
            }),
            None,
        ),
        e::ChatParticipant::Admin(row) => (
            row.user_id,
            Role::Admin(Admin {
                rights: default_rights(false),
                rank: row.rank.unwrap_or_default(),
            }),
            Some(row.inviter_id),
        ),
        e::ChatParticipant::Participant(row) => (
            row.user_id,
            Role::Member(row.rank.unwrap_or_default()),
            Some(row.inviter_id),
        ),
    };
    Membership {
        id,
        role,
        invited_by,
        exception: None,
        outside: false,
        can_edit: false,
        promoted_by: None,
    }
}

pub(super) async fn load(
    client: &Client,
    peer: PeerRef,
) -> Result<(Vec<Membership>, Vec<Peer>, Access)> {
    ensure!(peer.id.kind() == PeerKind::Chat, "Группа недоступна");
    let chat_id = peer.id.bare_id_unchecked();
    let e::messages::ChatFull::Full(data) =
        client.invoke(&f::messages::GetFullChat { chat_id }).await?;
    let missing = "Список участников недоступен";
    let e::ChatFull::Full(info) = data.full_chat else {
        anyhow::bail!(missing)
    };
    let e::ChatParticipants::Participants(list) = info.participants else {
        anyhow::bail!(missing)
    };
    ensure!(info.id == chat_id && list.chat_id == chat_id, missing);
    let access = data
        .chats
        .iter()
        .find_map(|raw| match raw {
            e::Chat::Chat(chat) if chat.id == chat_id => access(chat),
            _ => None,
        })
        .context(missing)?;
    Ok((
        list.participants.into_iter().map(membership).collect(),
        peer_list(client, data.users, data.chats),
        access,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::channel_settings::basic::tests::chat;
    fn participant(id: i64, role: Role, is_self: bool) -> Participant {
        let input: e::InputPeer = t::InputPeerUser {
            user_id: id,
            access_hash: 17,
        }
        .into();
        Participant {
            id,
            reference: Some(PeerRef::from(&input)),
            peer: None,
            invited_by_me: false,
            exception: None,
            outside: false,
            title: "Test".into(),
            usernames: vec![],
            role,
            is_self,
            bot_reads_messages: None,
            presence: Presence::Unknown,
            promoted_by: None,
            can_edit: false,
        }
    }
    #[test]
    fn restrictions_recheck_authority_and_do_not_convert_on_an_unchanged_save() {
        use crate::telegram::group_admin::permissions::Rule;
        let access = access(&chat()).unwrap();
        let mut user = participant(2, Role::Member(String::new()), false);
        let mut edit = Restriction {
            user: user.reference.unwrap(),
            previous: user.role.clone(),
            exception: None,
            outside: false,
            defaults: access.defaults,
            bans: access.defaults,
            until: 0,
            tag: None,
        };
        assert!(edit.validate(access, &user, 100).unwrap().is_none());
        edit.bans.allow(Rule::Text, false, access.defaults);
        edit.until = 86500;
        let raw = edit.validate(access, &user, 100).unwrap().unwrap();
        assert!(raw.send_plain && raw.embed_links && !raw.view_messages && raw.until_date == 86500);
        assert!(edit.validate(access, &user, 87000).is_err());
        let mut changed = access;
        changed.allowed.set(Right::Ban, false);
        assert!(edit.validate(changed, &user, 100).is_err());
        user.is_self = true;
        assert!(edit.validate(access, &user, 100).is_err());
        user.is_self = false;
        user.role = Role::Admin(Admin {
            rank: String::new(),
            rights: default_rights(false),
        });
        assert!(edit.validate(access, &user, 100).is_err());
        user.role = edit.previous.clone();
        user.exception = Some(Exception {
            removed: false,
            bans: edit.bans,
            until: 0,
            by: 4,
            since: 99,
        });
        assert!(edit.validate(access, &user, 100).is_err());
        edit.exception = user.exception;
        edit.bans = edit.defaults;
        assert_eq!(
            edit.validate(access, &user, 100).unwrap(),
            Some(crate::telegram::group_admin::unrestricted())
        );
    }
    #[test]
    fn promotion_rechecks_participation_invite_and_restriction_before_writing() {
        let mut a = Access::for_test(Rights::from_flags(&[Right::Ban, Right::AddAdmins]));
        let mut user = participant(2, Role::Member(String::new()), false);
        user.outside = true;
        assert!(validate_membership(a, &user, true, None).is_err());
        a.invite = true;
        assert!(validate_membership(a, &user, true, None).is_ok());
        user.outside = false;
        assert!(validate_membership(a, &user, true, None).is_err());
        user.exception = Some(Exception {
            removed: true,
            bans: Bans::default(),
            since: 1,
            until: 0,
            by: 20,
        });
        assert!(validate_membership(a, &user, false, None).is_err());
        assert!(validate_membership(a, &user, false, user.exception).is_ok());
        a.invite = false;
        assert!(validate_membership(a, &user, false, user.exception).is_err());
        user.exception.as_mut().unwrap().removed = false;
        assert!(validate_membership(a, &user, false, user.exception).is_ok());
        a.allowed.set(Right::Ban, false);
        assert!(validate_membership(a, &user, false, user.exception).is_err());
    }

    #[test]
    fn basic_grants_and_own_tag_do_not_allow_removing_the_owner() {
        let rules = access(&chat()).unwrap();
        let own = membership(
            t::ChatParticipantCreator {
                user_id: 1,
                rank: Some("Owner".into()),
            }
            .into(),
        );
        let owner = participant(1, own.role, true);
        assert_eq!(owner.role.rank(), "Owner");
        assert!(rules.own_admin(&owner) && rules.can_tag(&owner));
        assert!(!rules.can_edit(&owner) && !rules.can_restrict(&owner) && !rules.can_kick(&owner));
        let user = participant(2, Role::Member(String::new()), false);
        assert!(rules.can_tag(&user) && rules.can_edit(&user) && rules.can_kick(&user));
        let rights = rules.new_admin_rights();
        assert_eq!(rights, default_rights(false));
        for right in [
            Right::Ban,
            Right::Delete,
            Right::Call,
            Right::Info,
            Right::Invite,
            Right::Welcome,
            Right::Pin,
            Right::Other,
        ] {
            assert!(rights.has(right));
        }
        for right in [
            Right::AddAdmins,
            Right::PostStories,
            Right::Ranks,
            Right::Topics,
            Right::Anonymous,
        ] {
            assert!(!rights.has(right));
        }
    }

    #[test]
    fn basic_admin_cannot_kick_owner_promote_or_modify_other_admin() {
        let mut c = chat();
        c.creator = false;
        c.admin_rights = Some(default_rights(false).into_raw());
        let rules = access(&c).unwrap();
        assert!(!rules.can_add);
        let admin = Admin {
            rights: default_rights(false),
            rank: String::new(),
        };
        let owner = participant(1, Role::Owner(admin.clone()), false);
        let colleague = participant(3, Role::Admin(admin), false);
        for user in [owner, colleague] {
            assert!(!rules.can_kick(&user) && !rules.can_edit(&user) && !rules.can_tag(&user));
        }
        let regular = participant(4, Role::Member(String::new()), false);
        assert!(rules.can_kick(&regular) && !rules.can_edit(&regular));
        c.left = true;
        assert!(access(&c).is_none());
    }
}
