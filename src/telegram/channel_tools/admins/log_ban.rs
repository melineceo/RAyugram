//! Context actions in the supergroup log use a peer and, only for
//! "ban and report", the original Telegram message id (never the log id).
use super::*;

// ChannelData::KickedRestrictedRights. A posting channel can only
// be blocked from viewing. A user also gets the individual media flags.
pub(super) fn kicked(kind: PeerKind) -> e::ChatBannedRights {
    let individual = kind == PeerKind::User;
    t::ChatBannedRights {
        view_messages: true,
        send_stickers: individual,
        send_gifs: individual,
        send_games: individual,
        send_inline: individual,
        send_photos: individual,
        send_videos: individual,
        send_roundvideos: individual,
        send_audios: individual,
        send_voices: individual,
        send_docs: individual,
        send_plain: individual,
        embed_links: individual,
        until_date: i32::MAX,
        ..crate::telegram::group_admin::unrestricted()
    }
    .into()
}

type Ban = (f::channels::EditBanned, Option<f::channels::ReportSpam>);

fn prepare(
    peer: PeerRef,
    user: PeerRef,
    access: Access,
    participant: &Participant,
    was_admin: bool,
    report: Option<i32>,
) -> Result<Ban> {
    ensure!(
        peer.id.kind() == PeerKind::Channel
            && user.id.kind() == PeerKind::User
            && participant.reference.is_some_and(|p| p.id == user.id)
            && access.group
            && !access.basic
            && access.can_restrict(participant)
            && matches!(participant.role, Role::Admin(_)) == was_admin
            && (!was_admin || participant.can_edit)
            && !participant.exception.is_some_and(|e| e.removed),
        "Права участника изменились"
    );
    commands(peer, user, report)
}

fn prepare_sender(
    peer: PeerRef,
    sender: PeerRef,
    access: Access,
    was_admin: bool,
    report: Option<i32>,
) -> Result<Ban> {
    ensure!(
        peer.id.kind() == PeerKind::Channel
            && sender.id.kind() == PeerKind::Channel
            && sender.id != peer.id
            && sender.auth.hash() != 0
            && !was_admin
            && access.group
            && !access.basic
            && access.allowed.has(Right::Ban),
        "Права участника изменились"
    );
    commands(peer, sender, report)
}

fn commands(peer: PeerRef, user: PeerRef, report: Option<i32>) -> Result<Ban> {
    ensure!(report.is_none_or(|id| id > 0), "Сообщение недоступно");
    let ban = f::channels::EditBanned {
        channel: peer.into(),
        participant: user.into(),
        banned_rights: kicked(user.id.kind()),
    };
    Ok((
        ban,
        report.map(|id| f::channels::ReportSpam {
            channel: peer.into(),
            participant: user.into(),
            id: vec![id],
        }),
    ))
}

pub(super) async fn apply(
    client: &Client,
    peer: PeerRef,
    user: PeerRef,
    was_admin: bool,
    report: Option<i32>,
) -> Result<Loaded> {
    let (ban, report) = if user.id.kind() == PeerKind::Channel {
        let current = crate::telegram::resolve::peer(client, peer).await?;
        let access = Access::for_peer(&current).context("Права управления недоступны")?;
        prepare_sender(peer, user, access, was_admin, report)?
    } else {
        let (access, target) = lookup_inner(client, peer, user, true, true).await?;
        prepare(peer, user, access, &target, was_admin, report)?
    };
    client.invoke(&ban).await?;
    if let Some(report) = report {
        let result = client.invoke(&report).await;
        ensure!(
            matches!(result, Ok(true)),
            "Пользователь заблокирован, но жалобу отправить не удалось"
        );
    }
    Ok(super::super::Page::Admins(Page::Saved).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::types::PeerId;
    #[test]
    fn posting_channel_never_uses_a_user_restriction_or_the_current_group() {
        use grammers_session::types::{PeerAuth, PeerId};
        let channel = |bare| PeerRef {
            id: PeerId::channel(bare).unwrap(),
            auth: PeerAuth::from_hash(123),
        };
        let group = channel(42);
        let sender = channel(33);
        let mut rights = Access::for_owner_test(true);
        let (ban, report) = prepare_sender(group, sender, rights, false, Some(39)).unwrap();
        assert_eq!(report.unwrap().id, [39]);
        assert!(matches!(ban.participant,e::InputPeer::Channel(c) if c.channel_id==33));
        let e::ChatBannedRights::Rights(r) = ban.banned_rights;
        assert!(r.view_messages && !r.send_plain && !r.send_photos && !r.send_stickers);
        assert_eq!(r.until_date, i32::MAX);
        assert!(prepare_sender(group, group, rights, false, None).is_err());
        assert!(prepare_sender(group, sender, rights, true, None).is_err());
        assert!(prepare_sender(group, sender, rights, false, Some(0)).is_err());
        assert!(
            prepare_sender(
                group,
                PeerRef {
                    auth: Default::default(),
                    ..sender
                },
                rights,
                false,
                None
            )
            .is_err()
        );
        rights.allowed.set(Right::Ban, false);
        assert!(prepare_sender(group, sender, rights, false, None).is_err());
    }

    #[test]
    fn log_moderation_only_reports_the_selected_post_after_checking_the_current_role() {
        let peer = PeerRef {
            id: PeerId::channel(65).unwrap(),
            auth: Default::default(),
        };
        let user = PeerRef {
            id: PeerId::user(70).unwrap(),
            auth: Default::default(),
        };
        let mut target = Participant {
            id: 70,
            reference: Some(user),
            peer: None,
            invited_by_me: false,
            exception: None,
            outside: false,
            title: "Участник".into(),
            usernames: vec![],
            role: Role::Member(String::new()),
            is_self: false,
            bot_reads_messages: None,
            presence: Presence::Unknown,
            promoted_by: None,
            can_edit: false,
        };
        let group = Access::for_owner_test(true);
        let (ban, report) = prepare(peer, user, group, &target, false, None).unwrap();
        let e::ChatBannedRights::Rights(r) = ban.banned_rights;
        assert!(r.view_messages && report.is_none());
        assert_eq!(r.until_date, i32::MAX);
        assert!(
            r.send_inline && r.send_photos && r.send_plain && r.send_roundvideos && r.embed_links
        );
        assert!(!r.manage_topics && !r.change_info && !r.send_polls);
        let (_, report) = prepare(peer, user, group, &target, false, Some(17)).unwrap();
        assert_eq!(report.unwrap().id, vec![17]);
        assert!(prepare(peer, user, group, &target, false, Some(0)).is_err());
        assert!(
            prepare(
                peer,
                user,
                Access::for_owner_test(false),
                &target,
                false,
                None
            )
            .is_err()
        );
        assert!(prepare(peer, user, group, &target, true, None).is_err());
        target.is_self = true;
        assert!(prepare(peer, user, group, &target, false, None).is_err());
        target.is_self = false;
        target.role = Role::Admin(Admin {
            rights: Rights::ALL,
            rank: String::new(),
        });
        assert!(prepare(peer, user, group, &target, false, None).is_err());
        assert!(prepare(peer, user, group, &target, true, None).is_err());
        target.can_edit = true;
        assert!(prepare(peer, user, group, &target, true, None).is_ok());
    }
}
