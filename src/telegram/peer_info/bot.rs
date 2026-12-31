pub mod program;
pub(crate) mod invite;
use crate::telegram::channel_tools::admins::{Access, Change, Participant, Rights};
use super::{Client, Peer, PeerKind, PeerRef, User, e, f, t};
use crate::telegram::store_settings;
use crate::telegram::{SqliteSession, group_admin, story_peer};
use anyhow::{Context, Result, bail, ensure};
use crate::telegram::settings_profile::photo::Upload;

// UserData::setBotInfo accepts a missing user_id but never another
// peer's commands, policy URL or buttons.
fn peer_bot_info(user_id: i64, value: Option<&e::BotInfo>) -> Option<&t::BotInfo> {
    let e::BotInfo::Info(info) = value?;
    info.user_id.is_none_or(|id| id == user_id).then_some(info)
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub name: String,
    pub editable: bool,
    pub setup_limits: Option<(i32, i32)>,
    pub community: Option<i64>,
    pub linked_peer: Option<Peer>,
    pub blockable: bool,
    pub has_app: bool,
    pub blocked: bool,
    pub no_groups: bool,
    pub monthly: Option<i32>,
    pub commands: Vec<String>,
    pub policy: Option<String>,
    pub usernames: Vec<t::Username>,
    pub group_rights: Option<e::ChatAdminRights>,
    pub channel_rights: Option<e::ChatAdminRights>,
    pub program: Option<Program>,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub commission: i32,
    pub months: Option<i32>,
    pub daily: Option<String>,
    pub end: Option<i32>,
}

// lang_tag.cpp FormatCreditsAmountRounded uses two decimal places.
pub(in crate::telegram) fn rounded_average(amount: &e::StarsAmount) -> Option<String> {
    let e::StarsAmount::Amount(a) = amount else {
        return None;
    };
    let nanos = i128::from(a.amount) * 1_000_000_000 + i128::from(a.nanos);
    if nanos <= 0 {
        return None;
    }
    let c = (nanos + 5_000_000) / 10_000_000;
    Some(if c % 100 == 0 {
        (c / 100).to_string()
    } else {
        format!("{},{:02}", c / 100, c % 100)
            .trim_end_matches('0')
            .to_owned()
    })
}

pub(super) fn setup_limits(config: &std::collections::HashMap<String,i32>) -> Option<(i32, i32)> {
    if config.get("starref_program_allowed")!=Some(&1) { return None; }
    let min = config.get("starref_min_commission_permille").copied().unwrap_or(1).clamp(1,998);
    let max = config.get("starref_max_commission_permille").copied().unwrap_or(900).clamp(min+1,999);
    Some((min, max))
}

impl Details {
    pub fn title<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.name.is_empty() {
            fallback
        } else {
            &self.name
        }
    }
    pub(super) fn parse(user: &e::User, full: &t::UserFull) -> Option<Self> {
        let e::User::User(u) = user else { return None };
        if !u.bot {
            return None;
        }
        let info = peer_bot_info(u.id, full.bot_info.as_ref());
        let usernames = bot_usernames(u);
        let invite = invite::available(u);
        let rights = |flags: &e::ChatAdminRights| invite && Rights::from_raw(flags)!=Rights::default();
        Some(Self {
            name: u.first_name.clone().unwrap_or_default(),
            editable: u.bot_can_edit,
            setup_limits: None,
            community: u.linked_community_id,
            linked_peer: None,
            blockable: !u.is_self && !u.support && u.id != 489000,
            has_app: u.bot_has_main_app,
            no_groups: !invite || u.bot_nochats,
            monthly: u.bot_active_users,
            blocked: full.blocked,
            usernames,
            commands: info
                .and_then(|i| i.commands.as_ref())
                .into_iter()
                .flatten()
                .map(|e::BotCommand::Command(c)| c.command.clone())
                .collect(),
            policy: info
                .and_then(|i| i.privacy_policy_url.clone())
                .filter(|s| !s.is_empty()),
            group_rights: full.bot_group_admin_rights.as_ref().filter(|r| !u.bot_nochats && rights(r)).cloned(),
            channel_rights: full.bot_broadcast_admin_rights.as_ref().filter(|r| rights(r)).cloned(),
            program: full
                .starref_program
                .as_ref()
                .map(|e::StarRefProgram::Program(p)| Program {
                    commission: p.commission_permille,
                    months: p.duration_months,
                    end: p.end_date,
                    daily: p.daily_revenue_per_user.as_ref().and_then(rounded_average),
                }),
        })
    }
    pub fn command(&self, name: &str) -> Option<&str> {
        self.commands
            .iter()
            .find(|c| c.eq_ignore_ascii_case(name))
            .map(String::as_str)
    }

}

#[derive(Clone, Copy, Debug)]
pub enum Manager {
    Intro,
    Commands,
    Settings,
}
impl Manager {
    pub fn parameter(self, username: &str) -> String {
        match self {
            Self::Intro => format!("{username}-intro"),
            Self::Commands => format!("{username}-commands"),
            Self::Settings => username.to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Save {
        name: Option<String>,
        about: Option<String>,
        photo: Option<Upload>,
    },
    Links,
    SaveLinks {
        previous: Vec<String>,
        order: Vec<String>,
        toggle: Option<(String, bool)>,
    },
    Program(program::Update),
    Block(bool),
    Manage(Manager, String),
    Community(group_admin::Request),
    InspectInvite(i64),
    Invite {
        target_id: i64,
        change: Option<Box<Change>>,
    },
    Existing(String),
    Referral {
        load_recipients: bool,
        bot: Option<PeerRef>,
        recipient: Option<Peer>,
        join: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Referral {
    pub url: String,
    pub participants: u32,
    pub commission: i32,
    pub months: Option<i32>,
}

fn active_referral(row: t::ConnectedBotStarRef, bot_id: i64) -> Option<Referral> {
    if row.revoked || row.bot_id != bot_id || row.url.trim().is_empty() {
        return None;
    }
    Some(Referral {
        url: row.url,
        participants: row.participants.clamp(0, i64::from(u32::MAX)) as u32,
        commission: row.commission_permille,
        months: row.duration_months,
    })
}

#[derive(Clone, Debug)]
pub enum Reply {
    Changed,
    Managed,
    InviteAdmin(i64, Access, Box<Participant>),
    Invited,
    Upgraded(Peer, Option<String>),
    CommunityRequested,
    CommunityPhotoFailed,
    Links { names: Vec<t::Username>, fragment: bool, error: Option<String> },
    Existing(Peer, store_settings::Programs),
    Communities(Vec<Peer>),
    Referral(Option<Referral>, Option<Vec<Peer>>),
}

fn bot_usernames(u: &t::User) -> Vec<t::Username> {
    let mut names = u
        .usernames
        .iter()
        .flatten()
        .map(|e::Username::Username(n)| n.clone())
        .collect::<Vec<_>>();
    if names.is_empty()
        && let Some(n) = &u.username
    {
        names.push(t::Username {
            username: n.clone(),
            editable: true,
            active: true,
            expired: false,
            deletable: false,
        });
    }
    names.sort_by_key(|n| !n.active);
    names
}

pub fn can_toggle(names: &[t::Username], name: &t::Username) -> bool {
    !name.expired
        && (!name.active
            || !name.editable
            || names
                .iter()
                .any(|other| other.active && !other.editable && !other.expired))
}

async fn fragment_available(client: &Client) -> bool {
    use e::{JsonobjectValue::JsonObjectValue, Jsonvalue::*};
    let Ok(e::help::AppConfig::Config(config)) =
        client.invoke(&f::help::GetAppConfig { hash: 0 }).await
    else {
        return false;
    };
    let JsonObject(root) = config.config else {
        return false;
    };
    root.value.iter().any(|JsonObjectValue(entry)| entry.key == "whitelisted_domains"
        && matches!(&entry.value, JsonArray(list) if list.value.iter().any(|entry|
            matches!(entry, JsonString(s) if s.value.trim_start_matches("https://").trim_end_matches('/') == "fragment.com"))))
}

async fn get_bot(client: &Client, peer: PeerRef) -> Result<t::User> {
    let users = client
        .invoke(&f::users::GetUsers {
            id: vec![peer.into()],
        })
        .await?;
    let Some(e::User::User(u)) = users.into_iter().next() else {
        bail!("Бот недоступен")
    };
    ensure!(u.bot && u.id == peer.id.bare_id_unchecked(), "Бот недоступен");
    Ok(u)
}

pub(in crate::telegram) async fn editable_bot(client: &Client, peer: PeerRef) -> Result<t::User> {
    let u = get_bot(client,peer).await?;
    ensure!(u.bot_can_edit, "Нет прав на редактирование бота");
    Ok(u)
}

async fn fetch_links(client: &Client, peer: PeerRef) -> Result<Vec<t::Username>> {
    Ok(bot_usernames(&editable_bot(client, peer).await?))
}

fn check_links(
    names: &[t::Username],
    order: &[String],
    toggle: &Option<(String, bool)>,
) -> Result<bool> {
    let active: Vec<_> = names
        .iter()
        .filter(|n| n.active)
        .map(|n| n.username.as_str())
        .collect();
    ensure!(
        active.len() == order.len()
            && order
                .iter()
                .enumerate()
                .all(|(i, n)| active.contains(&n.as_str()) && !order[..i].contains(n)),
        "Список ссылок изменился. Откройте его заново."
    );
    if let Some((username, show)) = toggle {
        ensure!(
            names
                .iter()
                .any(|n| n.username == *username && n.active != *show && can_toggle(names, n)),
            "Нельзя изменить доступность этой ссылки"
        );
    }
    Ok(active != order)
}

struct LinkChanges {
    reorder: Option<f::bots::ReorderUsernames>,
    toggle: Option<f::bots::ToggleUsername>,
}

fn checked_order(
    bot: e::InputUser,
    names: &[t::Username],
    previous: &[String],
    order: Vec<String>,
    toggle: Option<(String, bool)>,
) -> Result<LinkChanges> {
    let changes = link_changes(bot, names, order, toggle)?;
    ensure!(
        changes.reorder.is_none()
            || names
                .iter()
                .filter(|n| n.active)
                .map(|n| &n.username)
                .eq(previous),
        "Список ссылок изменился. Откройте его заново."
    );
    Ok(changes)
}

fn link_changes(
    bot: e::InputUser,
    names: &[t::Username],
    order: Vec<String>,
    toggle: Option<(String, bool)>,
) -> Result<LinkChanges> {
    let changed = check_links(names, &order, &toggle)?;
    Ok(LinkChanges {
        reorder: changed.then(|| f::bots::ReorderUsernames {
            bot: bot.clone(),
            order,
        }),
        toggle: toggle.map(|(username, active)| f::bots::ToggleUsername {
            bot,
            username,
            active,
        }),
    })
}

enum ReferralAction {
    Check(f::payments::GetConnectedStarRefBot),
    Join(f::payments::ConnectStarRefBot),
}

fn referral_action(peer: e::InputPeer, bot: e::InputUser, join: bool) -> ReferralAction {
    if join {
        ReferralAction::Join(f::payments::ConnectStarRefBot { peer, bot })
    } else {
        ReferralAction::Check(f::payments::GetConnectedStarRefBot { peer, bot })
    }
}

pub(in crate::telegram) async fn set_blocked(
    client: &Client, peer: PeerRef, block: bool, restart_bot: bool,
) -> Result<()> {
    ensure!(peer.id.kind()==PeerKind::User, "Недоступный пользователь");
    if block {
        ensure!(client.invoke(&f::contacts::Block {
            id: peer.into(), my_stories_from: false
        }).await?, "Не удалось заблокировать пользователя");
    } else {
        ensure!(client.invoke(&f::contacts::Unblock {
            id: peer.into(), my_stories_from: false
        }).await?, "Не удалось разблокировать пользователя");
        if restart_bot { start(client, peer, String::new()).await?; }
    }
    Ok(())
}

async fn start(client: &Client, peer: PeerRef, param: String) -> Result<()> {
    client
        .invoke(&f::messages::StartBot {
            bot: peer.into(),
            peer: peer.into(),
            random_id: uuid::Uuid::new_v4().as_u128() as i64,
            start_param: param,
        })
        .await?;
    Ok(())
}

pub(super) async fn run(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    action: Request,
) -> Result<Reply> {
    ensure!(peer.id.kind() == PeerKind::User, "Неверный тип диалога");
    match action {
        Request::Save { name, about, photo } => {
            ensure!(
                name.as_ref().is_none_or(|s| !s.trim().is_empty()),
                "Введите название бота"
            );
            ensure!(name.as_ref().is_none_or(|s| s.encode_utf16().count() <= 128)
                && about.as_ref().is_none_or(|s| s.encode_utf16().count() <= 255),
                "Слишком длинное название или описание бота");
            // Recheck ownership before uploading, even for a photo-only change.
            editable_bot(client, peer).await?;
            let upload = match photo {
                Some(photo) => Some(photo.bot_photo(client, peer.into()).await.map_err(anyhow::Error::msg)?),
                None => None,
            };
            if name.is_some() || about.is_some() {
                ensure!(
                    client
                        .invoke(&f::bots::SetBotInfo {
                            bot: Some(peer.into()),
                            lang_code: String::new(),
                            name,
                            about,
                            description: None
                        })
                        .await?,
                    "Не удалось сохранить данные бота"
                );
            }
            if let Some(upload) = upload {
                client.invoke(&upload).await?;
            }
        }
        Request::Links => {
            let (links, fragment) =
                tokio::join!(fetch_links(client, peer), fragment_available(client));
            return Ok(Reply::Links {names:links?,fragment,error:None});
        }
        Request::SaveLinks { previous, order, toggle } => {
            let names = fetch_links(client, peer).await?;
            let error = async {
                let changes = checked_order(peer.into(), &names, &previous, order, toggle)?;
                if let Some(request) = changes.reorder {
                    ensure!(client.invoke(&request).await?, "Не удалось изменить порядок ссылок");
                }
                if let Some(request) = changes.toggle {
                    ensure!(client.invoke(&request).await?, "Не удалось изменить ссылку");
                }
                Ok::<_,anyhow::Error>(())
            }.await.err().map(|err| format!("{err:#}"));
            // Reorder may succeed even when ToggleUsername fails. Always
            // refresh before the editor allows a second action.
            let (links, fragment) =
                tokio::join!(fetch_links(client, peer), fragment_available(client));
            return Ok(Reply::Links { names:links?, fragment, error });
        }
        Request::Program(update) => {
            let current = super::load(client, peer).await?.bot.context("Бот недоступен")?;
            update.validate(&current, chrono::Utc::now().timestamp())?;
            client
                .invoke(&f::bots::UpdateStarRefProgram {
                    bot: peer.into(),
                    commission_permille: update.commission,
                    duration_months: update.months,
                })
                .await?;
        }
        Request::Block(block) => set_blocked(client,peer,block,!block).await?,
        Request::Manage(kind, username) => {
            ensure!(
                !username.is_empty()
                    && username
                        .bytes()
                        .all(|x| x.is_ascii_alphanumeric() || x == b'_'),
                "Нет имени бота"
            );
            let owner=editable_bot(client,peer).await?;
            ensure!(bot_usernames(&owner).iter().any(|n|n.active && n.username.eq_ignore_ascii_case(&username)),
                "Имя бота изменилось. Откройте настройки заново.");
            let father = client
                .resolve_username("BotFather")
                .await?
                .context("BotFather не найден")?;
            let target = father
                .to_ref()
                .await
                .map_err(anyhow::Error::msg)?
                .context("BotFather недоступен")?;
            start(client, target, kind.parameter(&username)).await?;
            return Ok(Reply::Managed);
        }
        Request::Community(action) => {
            ensure!(
                matches!(
                    action,
                    group_admin::Request::Communities
                        | group_admin::Request::Link { .. }
                        | group_admin::Request::CreateCommunity { .. }
                ),
                "Недоступное действие"
            );
            match group_admin::run(client, peer, action).await? {
                group_admin::Page::Communities(items) => return Ok(Reply::Communities(items)),
                group_admin::Page::CommunityPhotoFailed => return Ok(Reply::CommunityPhotoFailed),
                group_admin::Page::CommunityRequestSent => return Ok(Reply::CommunityRequested),
                _ => {}
            }
        }
        Request::InspectInvite(target_id) => return invite::inspect(client, session, peer, target_id).await,
        Request::Invite { target_id, change } => return invite::submit(client, session, peer, target_id, change).await,

        Request::Existing(offset) => {
            let owner = client.resolve_peer(peer).await?;
            let store_settings::Reply::StarsPrograms(page) = store_settings::suggested_programs(
                client,
                session,
                Some(peer),
                store_settings::ProgramSort::Profit,
                offset,
            )
            .await?
            else {
                bail!("Не удалось загрузить программы")
            };
            return Ok(Reply::Existing(owner, page));
        }
        Request::Referral {
            load_recipients,
            bot,
            recipient,
            join,
        } => {
            let peer = bot.unwrap_or(peer);
            ensure!(
                peer.id.kind() == PeerKind::User
                    && recipient.as_ref().is_none_or(|p| p.id() != peer.id),
                "Неверный получатель комиссии"
            );
            let owner = match recipient {
                None => e::InputPeer::PeerSelf,
                Some(p) => p
                    .to_ref()
                    .await
                    .map_err(anyhow::Error::msg)?
                    .context("Получатель недоступен")?
                    .into(),
            };
            let (state, recipients) = tokio::join!(
                async {
                    match referral_action(owner, peer.into(), join) {
                        ReferralAction::Check(request) => client.invoke(&request).await,
                        ReferralAction::Join(request) => client.invoke(&request).await,
                    }
                },
                async {
                    if join || !load_recipients {
                        return None;
                    }
                    let (channels, bots) = tokio::join!(
                        client.invoke(&f::channels::GetAdminedPublicChannels {
                            by_location: false,
                            check_limit: false,
                            for_personal: false,
                            for_community_peer: false
                        }),
                        client.invoke(&f::bots::GetAdminedBots {})
                    );
                    // ResolveRecipients keeps either list usable if the other request fails.
                    let chats = match channels {
                        Ok(e::messages::Chats::Chats(v)) => v.chats,
                        Ok(e::messages::Chats::Slice(v)) => v.chats,
                        Err(_) => Vec::new(),
                    };
                    Some(chats.into_iter().filter(|chat|matches!(chat,e::Chat::Channel(c) if c.broadcast && (c.creator || matches!(&c.admin_rights,Some(e::ChatAdminRights::Rights(r)) if r.post_messages))))
                    .map(|c|Peer::from_raw(client,c))
                    .chain(bots.unwrap_or_default().into_iter().map(|u|Peer::User(User::from_raw(client,u)))).collect())
                }
            );
            let e::payments::ConnectedStarRefBots::Bots(data) = state?;
            let link =
                data.connected_bots
                    .into_iter()
                    .find_map(|e::ConnectedBotStarRef::Ref(c)| {
                        active_referral(c, peer.id.bare_id_unchecked())
                    });
            ensure!(!join || link.is_some(), "Не удалось получить ссылку");
            return Ok(Reply::Referral(link, recipients));
        }
    }
    Ok(Reply::Changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_belong_to_the_bot_being_viewed() {
        let bot = |user_id| e::BotInfo::Info(t::BotInfo {
            has_preview_medias: false,
            user_id,
            description: None,
            description_photo: None,
            description_document: None,
            commands: Some(vec![e::BotCommand::Command(t::BotCommand {
                ephemeral: false, command: "help".into(), description: "Help".into(),
            })]),
            menu_button: None,
            privacy_policy_url: None,
            app_settings: None,
            verifier_settings: None,
        });
        assert!(peer_bot_info(42, Some(&bot(Some(43)))).is_none());
        assert!(peer_bot_info(42, Some(&bot(None))).is_some());
        assert!(peer_bot_info(42, Some(&bot(Some(42)))).is_some());
    }

    #[test]
    fn linked_program_uses_only_the_active_entry_for_the_requested_bot() {
        let v=t::ConnectedBotStarRef{revoked:false, url:"https://t.me/example_bot?ref=example".into(),
            date:100,bot_id:22,commission_permille:150,duration_months:Some(36),participants:1452,revenue:0};
        assert!(active_referral(v.clone(),23).is_none());
        let link=active_referral(v.clone(),22).unwrap();
        assert_eq!((link.participants,link.commission,link.months),(1452,150,Some(36)));
        assert!(active_referral(t::ConnectedBotStarRef{revoked:true,..v},22).is_none());
    }

    #[test]
    fn bot_link_order_and_last_active_username_are_checked_against_server() {
        let name = |s: &str, editable, active| t::Username {
            username: s.into(),
            editable,
            active,
            expired: false,
            deletable: false,
        };
        let mut names = vec![
            name("first_bot", true, true),
            name("next", false, true),
            name("hidden", false, false),
        ];
        let order = vec!["next".into(), "first_bot".into()];
        assert!(check_links(&names, &order, &Some(("first_bot".into(), false))).unwrap());
        assert!(check_links(&names, &["first_bot".into(), "first_bot".into()], &None).is_err());
        assert!(check_links(&names, &["first_bot".into(), "hidden".into()], &None).is_err());
        names[1].active = false;
        assert!(check_links(&names, &order, &None).is_err());
        assert!(!can_toggle(&names, &names[0]));
        assert!(can_toggle(&names, &names[1]));
        assert!(
            !check_links(
                &names,
                &["first_bot".into()],
                &Some(("hidden".into(), true))
            )
            .unwrap()
        );
    }
    #[test]
    fn bot_username_writes_skip_unchanged_order_and_reject_stale_updates() {
        let bot = || {
            t::InputUser {
                user_id: 42,
                access_hash: 123,
            }
            .into()
        };
        let names = ["first_bot", "alias"].map(|raw| t::Username {
            username: raw.into(),
            active: true,
            editable: raw == "first_bot",
            expired: false,
            deletable: false,
        });
        let current = vec!["first_bot".into(), "alias".into()];
        let no_change = link_changes(bot(), &names, current.clone(), None).unwrap();
        assert!(no_change.reorder.is_none() && no_change.toggle.is_none());
        let hide = Some(("alias".into(), false));
        let changed = link_changes(bot(), &names, current, hide.clone()).unwrap();
        assert!(changed.reorder.is_none());
        let toggle = changed.toggle.unwrap();
        assert_eq!(toggle.username, "alias");
        assert!(!toggle.active);
        assert!(matches!(toggle.bot, e::InputUser::User(user) if user.user_id == 42));
        let order = vec!["alias".into(), "first_bot".into()];
        let changed = link_changes(bot(), &names, order.clone(), None).unwrap();
        assert_eq!(changed.reorder.unwrap().order, order);
        assert!(changed.toggle.is_none());
        assert!(link_changes(bot(), &names[..1], order, hide).is_err());
    }

    #[test]
    fn referral_view_is_read_only_and_join_targets_the_confirmed_peer() {
        let bot = || {
            t::InputUser {
                user_id: 42,
                access_hash: 123,
            }
            .into()
        };
        let peer = || {
            t::InputPeerChannel {
                channel_id: 25,
                access_hash: 44,
            }
            .into()
        };
        let ReferralAction::Check(check) = referral_action(peer(), bot(), false) else {
            panic!()
        };
        assert!(matches!(check.peer, e::InputPeer::Channel(c) if c.channel_id == 25));
        let ReferralAction::Join(join) = referral_action(peer(), bot(), true) else {
            panic!()
        };
        assert!(matches!(join.peer, e::InputPeer::Channel(c) if c.channel_id == 25));
        assert!(matches!(join.bot, e::InputUser::User(user) if user.user_id == 42));
    }

    #[test]
    fn command_visibility_and_group_restrictions() {
        let mut d = Details {
            commands: vec!["HeLp".into()],
            ..Default::default()
        };
        assert_eq!(d.command("help"), Some("HeLp"));
        assert_eq!(d.command("settings"), None);
        assert_eq!(d.invite_label(), Some("Добавить в группу"));
        d.no_groups = true;
        assert_eq!(d.invite_label(), None);
    }
    #[test]
    fn referral_income_rounds_across_boundaries() {
        let daily = |amount, nanos| rounded_average(&t::StarsAmount { amount, nanos }.into());
        assert_eq!(daily(0, 0), None);
        assert_eq!(daily(2, 452_631_579).as_deref(), Some("2,45"));
        assert_eq!(daily(2, 995_000_000).as_deref(), Some("3"));
        assert_eq!(daily(0, 295_000_000).as_deref(), Some("0,3"));
    }
    #[test]
    fn manager_parameters() {
        assert_eq!(Manager::Intro.parameter("demo_bot"), "demo_bot-intro");
        assert_eq!(Manager::Commands.parameter("demo_bot"), "demo_bot-commands");
        assert_eq!(Manager::Settings.parameter("demo_bot"), "demo_bot");
    }
}
