use super::*;
use crate::telegram::settings_security::labels::tr;
use crate::telegram::{
    channel_settings,
    channel_tools::{
        self, MenuRights,
        admins::{self, Access, Change, Rights},
    },
};

// Profile::InviteToChatButton and AddBotToGroupBoxController::Scope::All.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Section {
    Channels,
    Managed,
    Groups,
}
impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Channels => tr("lng_bot_channels_manage", "Каналы под моим управлением"),
            Self::Managed => tr("lng_bot_groups_manage", "Группы под моим управлением"),
            Self::Groups => tr("lng_bot_groups", "Группы"),
        }
    }
}
pub(super) fn available(user: &t::User) -> bool {
    user.bot && !user.support && !user.deleted && !matches!(user.id, 489000 | 1271266957)
}
impl Details {
    pub fn invite_label(&self) -> Option<&'static str> {
        match (self.no_groups, self.channel_rights.is_some()) {
            (true, false) => None,
            (true, true) => Some(tr("lng_profile_invite_to_channel", "Добавить в канал")),
            (false, true) => Some(tr(
                "lng_profile_add_bot_as_admin",
                "Добавить в группу или канал",
            )),
            (false, false) => Some(tr("lng_profile_invite_to_group", "Добавить в группу")),
        }
    }
    pub fn invite_about(&self) -> Option<&'static str> {
        match (
            !self.no_groups && self.group_rights.is_some(),
            self.channel_rights.is_some(),
        ) {
            (true, true) => Some(tr(
                "lng_profile_add_bot_as_admin_about",
                "Этот бот может управлять группой или каналом.",
            )),
            (true, false) => Some(tr(
                "lng_profile_invite_to_group_about",
                "Этот бот может управлять группой.",
            )),
            (false, true) => Some(tr(
                "lng_profile_invite_to_channel_about",
                "Этот бот может управлять каналом.",
            )),
            _ => None,
        }
    }
    pub fn requested_rights(&self, broadcast: bool) -> Option<Rights> {
        if broadcast {
            self.channel_rights.as_ref()
        } else if !self.no_groups {
            self.group_rights.as_ref()
        } else {
            None
        }
        .map(Rights::from_raw)
        .filter(|rights| *rights != Rights::default())
    }
    pub fn section(&self, broadcast: bool, menu: MenuRights) -> Option<Section> {
        if !menu.joined || (!broadcast && self.no_groups) {
            return None;
        }
        if self.requested_rights(broadcast).is_some()
            && menu
                .bot_admin
                .is_some_and(|a| a.can_add && a.group != broadcast)
        {
            Some(if broadcast {
                Section::Channels
            } else {
                Section::Managed
            })
        } else {
            (!broadcast && menu.invite_members).then_some(Section::Groups)
        }
    }
}
pub(super) async fn inspect(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    target_id: i64,
) -> Result<Reply> {
    let target = story_peer(session, None, target_id).await?;
    let loaded = admins::load(client, target, admins::Request::InspectAdmin(peer)).await?;
    let channel_tools::Page::Admins(admins::Page::Inspected(user, access)) = loaded.page else {
        bail!("Не удалось получить права администратора")
    };
    ensure!(
        user.bot_reads_messages.is_some() && access.can_edit(&user),
        "Нет прав для добавления администратора"
    );
    ensure!(!access.group || access.invite, "{}", cannot_add());
    Ok(Reply::InviteAdmin(target_id, access, user))
}

pub(crate) fn cannot_add() -> &'static str {
    tr(
        "lng_error_cant_add_member",
        "Вы не можете добавить бота в эту группу. Попросите об этом администратора группы.",
    )
}

fn member_request(target: PeerRef, bot: PeerRef, access: Access) -> Result<Member> {
    ensure!(
        access.group && access.invite && bot.id.kind() == PeerKind::User,
        "{}",
        cannot_add()
    );
    Ok(match target.id.kind() {
        PeerKind::Chat if access.basic => Member::Basic(f::messages::AddChatUser {
            chat_id: target.id.bare_id_unchecked(),
            user_id: bot.into(),
            fwd_limit: 0,
        }),
        PeerKind::Channel if !access.basic => Member::Group(f::channels::InviteToChannel {
            channel: target.into(),
            users: vec![bot.into()],
        }),
        _ => bail!("Неверный тип диалога"),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::channel_tools::admins::Right;
    use grammers_session::types::PeerId;

    #[test]
    fn managed_sections_require_both_the_bot_request_and_own_permissions() {
        let mut menu = MenuRights {
            joined: true,
            invite_members: true,
            ..Default::default()
        };
        let mut details = Details::default();
        let rights = Rights::from_flags(&[Right::Delete]).into_raw();
        assert_eq!(details.section(false, menu), Some(Section::Groups));
        assert_eq!(details.section(true, menu), None);
        details.group_rights = Some(rights.clone());
        details.channel_rights = Some(rights);
        assert_eq!(details.section(false, menu), Some(Section::Groups));
        assert_eq!(details.section(true, menu), None);
        menu.bot_admin = Some(Access::for_owner_test(true));
        assert_eq!(details.section(false, menu), Some(Section::Managed));
        menu.bot_admin = Some(Access::for_owner_test(false));
        assert_eq!(details.section(true, menu), Some(Section::Channels));
        details.no_groups = true;
        assert_eq!(details.section(false, menu), None);
        assert_eq!(details.invite_label(), Some("Добавить в канал"));
        menu.joined = false;
        assert_eq!(details.section(true, menu), None);
    }

    #[test]
    fn group_invites_send_one_bot_with_no_history_and_cannot_target_broadcasts() {
        let peer = |id| PeerRef {
            id,
            auth: Default::default(),
        };
        let bot = peer(PeerId::user(26).unwrap());
        let basic = peer(PeerId::chat(32).unwrap());
        let group = peer(PeerId::channel_unchecked(82));
        let mut access = Access::for_owner_test(true);
        assert!(member_request(group, bot, access).is_err());
        access.invite = true;
        let Member::Group(request) = member_request(group, bot, access).unwrap() else {
            panic!()
        };
        assert_eq!(request.users.len(), 1);
        assert!(matches!(&request.users[0],e::InputUser::User(u) if u.user_id==26));
        access.group = false;
        assert!(member_request(group, bot, access).is_err());
        access.group = true;
        access.basic = true;
        let Member::Basic(request) = member_request(basic, bot, access).unwrap() else {
            panic!()
        };
        assert_eq!((request.chat_id, request.fwd_limit), (32, 0));
        assert!(matches!(request.user_id,e::InputUser::User(u) if u.user_id==26));
        assert!(member_request(group, bot, access).is_err());
        assert!(member_request(basic, group, access).is_err());
    }
}

enum Member {
    Basic(f::messages::AddChatUser),
    Group(f::channels::InviteToChannel),
}

pub(super) async fn submit(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    target_id: i64,
    change: Option<Box<Change>>,
) -> Result<Reply> {
    let target = story_peer(session, None, target_id).await?;
    ensure!(
        matches!(target.id.kind(), PeerKind::Chat | PeerKind::Channel),
        "Неверный тип диалога"
    );
    let (bot, current) = tokio::try_join!(get_bot(client, peer), async {
        Ok::<_, anyhow::Error>(crate::telegram::resolve::peer(client, target).await?)
    })?;
    let access = Access::for_peer(&current).context("Чат недоступен")?;
    ensure!(
        available(&bot) && (!access.group || (!bot.bot_nochats && access.invite)),
        "{}",
        cannot_add()
    );
    if let Some(mut change) = change {
        ensure!(
            change.user.id == peer.id && change.rights.is_some() && access.can_add,
            "Нет прав для добавления администратора"
        );
        change.user = peer;
        // Recheck the saved snapshot and the limits of the current administrator.
        // Also handles a basic chat being upgraded to a supergroup on promotion.
        let result = admins::load(client, target, admins::Request::Apply(*change)).await?;
        return match result.page {
            channel_tools::Page::Admins(admins::Page::Saved) => Ok(Reply::Invited),
            channel_tools::Page::Settings(channel_settings::Page::Migrated { group, error }) => {
                Ok(Reply::Upgraded(group, error))
            }
            _ => bail!("Не удалось добавить администратора"),
        };
    }
    let e::messages::InvitedUsers::Users(result) = match member_request(target, peer, access)? {
        Member::Basic(request) => client.invoke(&request).await?,
        Member::Group(request) => client.invoke(&request).await?,
    };
    ensure!(
        result.missing_invitees.is_empty(),
        "Не удалось добавить бота"
    );
    Ok(Reply::Invited)
}
