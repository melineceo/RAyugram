//! ParticipantsBoxController::removeKicked and unkickParticipant. Removing
//! a restriction only clears rights. Re-inviting someone is a separate action.
use super::*;
use crate::telegram::group_admin;

fn validate(
    access: Access,
    user: PeerRef,
    previous: Exception,
    current: e::ChannelParticipant,
    invite: bool,
) -> Result<()> {
    let changed = "Права участника изменились";
    ensure!(
        !access.basic && access.allowed.has(Right::Ban),
        "Недостаточно прав"
    );
    let actual = Membership::parse(current, previous.removed).context(changed)?;
    ensure!(
        user.id.bot_api_dialog_id() == Some(actual.id) && actual.exception == Some(previous),
        changed
    );
    ensure!(
        !invite
            || previous.removed
                && user.id.kind() == PeerKind::User
                && access.group
                && access.invite,
        "Невозможно добавить участника"
    );
    Ok(())
}

pub(super) async fn restore(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    previous: Exception,
    invite: bool,
) -> Result<Loaded> {
    ensure!(peer.id.kind() == PeerKind::Channel, "Группа недоступна");
    let get = f::channels::GetParticipant {
        channel: peer.into(),
        participant: user.into(),
    };
    let (chat, row) = tokio::join!(
        crate::telegram::resolve::peer(client, peer),
        client.invoke(&get)
    );
    let access = Access::for_peer(&chat?).context("Нет прав на просмотр участников")?;
    let e::channels::ChannelParticipant::Participant(row) = row?;
    validate(access, user, previous, row.participant, invite)?;
    if invite {
        let (added, missing) = group_admin::add_people(client, peer, &[user], false).await?;
        ensure!(
            missing.is_empty() && added.len() == 1,
            "Не удалось добавить участника. Можно отправить ему пригласительную ссылку."
        );
    } else {
        client
            .invoke(&f::channels::EditBanned {
                channel: peer.into(),
                participant: user.into(),
                banned_rights: group_admin::unrestricted().into(),
            })
            .await?;
    }
    Ok(super::super::Page::Admins(Page::Saved).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(id: i64, removed: bool) -> e::ChannelParticipant {
        t::ChannelParticipantBanned {
            left: removed,
            peer: if id > 0 {
                t::PeerUser { user_id: id }.into()
            } else {
                t::PeerChannel { channel_id: -id }.into()
            },
            kicked_by: 422,
            date: 5768,
            rank: None,
            banned_rights: t::ChatBannedRights {
                view_messages: removed,
                send_plain: true,
                ..group_admin::unrestricted()
            }
            .into(),
        }
        .into()
    }
    #[test]
    fn removed_members_stay_separate_from_partial_restrictions_and_support_channels() {
        assert!(Membership::from_channel(raw(1, true)).is_none());
        assert!(Membership::parse(raw(1, false), true).is_none());
        let entry = Membership::parse(raw(-1234, true), true).unwrap();
        assert_eq!(entry.id, -1000000001234);
        assert_eq!(entry.promoted_by, Some((422, 5768)));
        assert!(entry.exception.unwrap().removed);
    }
    #[test]
    fn unban_revalidates_current_sanction_permissions_and_invite_scope() {
        let input: e::InputPeer = t::InputPeerUser {
            user_id: 12,
            access_hash: 1,
        }
        .into();
        let user = PeerRef::from(&input);
        let prev = Membership::parse(raw(12, true), true)
            .unwrap()
            .exception
            .unwrap();
        let mut access = Access::for_test(Rights::default());
        assert!(validate(access, user, prev, raw(12, true), false).is_err());
        access.allowed.set(Right::Ban, true);
        assert!(validate(access, user, prev, raw(12, true), false).is_ok());
        assert!(validate(access, user, prev, raw(12, false), false).is_err());
        assert!(validate(access, user, prev, raw(13, true), false).is_err());
        assert!(
            validate(
                access,
                user,
                Exception { since: 0, ..prev },
                raw(12, true),
                false
            )
            .is_err()
        );
        assert!(validate(access, user, prev, raw(12, true), true).is_err());
        access.invite = true;
        assert!(validate(access, user, prev, raw(12, true), true).is_ok());
        access.group = false;
        assert!(validate(access, user, prev, raw(12, true), true).is_err());
    }
}
