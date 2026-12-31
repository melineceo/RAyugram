use anyhow::{Context, Result, ensure};
use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_session::{Session, types::{PeerAuth, PeerId, PeerRef}};
use grammers_tl_types as tl;
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PeerTarget {
    Username(String),
    Support,
    Id(i64),
    Community { id: i64, member: i64 },
    User { id: i64, access_hash: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Destination {
    Chat,
    /// Resolve an uncached peer without navigating until the window still
    /// awaiting it has validated the session and checked for user input.
    #[cfg(windows)]
    Restore,
    Profile,
    Mention,
    Author,
    Message(i32),
    TopicMessage { topic: i32, message: i32 },
}

pub async fn resolve(client: &Client, session: &grammers_session::storages::SqliteSession, target: PeerTarget) -> Result<Peer> {
    match target {
        PeerTarget::Username(username) => client
            .resolve_username(&username)
            .await?
            .context("Telegram не нашёл этот чат"),
        PeerTarget::Support => {
            let tl::enums::help::Support::Support(response) =
                client.invoke(&tl::functions::help::GetSupport {}).await?;
            Ok(Peer::User(User::from_raw(client, response.user)))
        }
        PeerTarget::Community { id, member } => {
            // Expanded communities have no row of their own. The full
            // member object carries the actual community and its peer auth.
            let member = PeerId::from_bot_api_dialog_id(member).context("Чат недоступен")?;
            let peer = session.peer_ref(member).await?.context("Чат недоступен")?;
            let chats = match member.kind() {
                grammers_session::types::PeerKind::User => {
                    let tl::enums::users::UserFull::Full(data) = client
                        .invoke(&tl::functions::users::GetFullUser { id: peer.into() })
                        .await?;
                    data.chats
                }
                grammers_session::types::PeerKind::Channel => {
                    let tl::enums::messages::ChatFull::Full(data) = client
                        .invoke(&tl::functions::channels::GetFullChannel { channel: peer.into() })
                        .await?;
                    data.chats
                }
                _ => anyhow::bail!("Чат недоступен"),
            };
            let chat = linked_community(chats, id).context("Сообщество недоступно")?;
            let peer = Peer::from_raw(client, chat);
            ensure!(peer.to_ref().await.ok().flatten().is_some(), "Сообщество недоступно");
            Ok(peer)
        }
        PeerTarget::Id(id) => {
            let id = PeerId::from_bot_api_dialog_id(id).context("Автор недоступен")?;
            let reference = session.peer_ref(id).await?.context("Автор недоступен")?;
            Ok(super::resolve::peer(client, reference).await?)
        }
        PeerTarget::User { id, access_hash } => {
            let id = PeerId::user(id).context("Пользователь недоступен")?;
            let reference = session.peer_ref(id).await?.unwrap_or(PeerRef {
                id,
                auth: PeerAuth::from_hash(access_hash),
            });
            Ok(super::resolve::peer(client, reference).await?)
        }
    }
}

fn linked_community(chats: Vec<tl::enums::Chat>, id: i64) -> Option<tl::enums::Chat> {
    chats.into_iter().find(|chat| matches!(chat, tl::enums::Chat::Community(raw)
        if super::community_dialog_id(Some(raw.id)) == Some(id)))
}

pub enum Action {
    Contacts,
    AddContact {
        first: String,
        last: String,
        phone: String,
    },
    Group {
        title: String,
        users: Vec<Peer>,
    },
    Channel {
        title: String,
        about: String,
    },
    SetUsername {
        peer: Peer,
        username: String,
    },
}

#[derive(Clone, Debug)]
pub struct ResultPage {
    pub peers: Vec<Peer>,
    pub outcome: Outcome,
}
#[derive(Clone, Debug)]
pub enum Outcome {
    Contacts,
    Added,
    Created { missed: usize, channel: bool },
    Username,
}

fn created(
    client: &Client,
    updates: tl::enums::Updates,
    missed: usize,
    channel: bool,
) -> ResultPage {
    let chats = match updates {
        tl::enums::Updates::Updates(updates) => updates.chats,
        tl::enums::Updates::Combined(updates) => updates.chats,
        _ => Vec::new(),
    };
    let peer = chats.into_iter().find(|chat| match chat {
        tl::enums::Chat::Chat(c) => !channel && c.creator,
        tl::enums::Chat::Channel(c) => c.creator && (c.broadcast == channel),
        _ => false,
    });
    ResultPage {
        peers: peer
            .map(|p| Peer::from_raw(client, p))
            .into_iter()
            .collect(),
        outcome: Outcome::Created { missed, channel },
    }
}

pub async fn execute(client: &Client, action: Action) -> Result<ResultPage> {
    match action {
        Action::Contacts => {
            let response = client
                .invoke(&tl::functions::contacts::GetContacts { hash: 0 })
                .await?;
            let tl::enums::contacts::Contacts::Contacts(data) = response else {
                anyhow::bail!("Telegram не вернул список контактов")
            };
            let ids: HashSet<_> = data
                .contacts
                .into_iter()
                .map(|c| {
                    let tl::enums::Contact::Contact(c) = c;
                    c.user_id
                })
                .collect();
            let peers = data
                .users
                .into_iter()
                .filter(|u| ids.contains(&u.id()))
                .map(|u| User::from_raw(client, u))
                .filter(|u| !u.is_self())
                .map(Peer::User)
                .collect();
            Ok(ResultPage {
                peers,
                outcome: Outcome::Contacts,
            })
        }
        Action::AddContact { first, last, phone } => {
            let input = tl::types::InputPhoneContact {
                client_id: 1,
                first_name: first,
                last_name: last,
                phone,
                note: None,
            };
            let tl::enums::contacts::ImportedContacts::Contacts(data) = client
                .invoke(&tl::functions::contacts::ImportContacts {
                    contacts: vec![input.into()],
                })
                .await?;
            ensure!(
                data.retry_contacts.is_empty(),
                "Telegram попросил добавить контакт позднее"
            );
            ensure!(
                !data.imported.is_empty(),
                "Telegram не нашёл контакт с этим номером"
            );
            let peers = data
                .users
                .into_iter()
                .map(|u| Peer::User(User::from_raw(client, u)))
                .collect();
            Ok(ResultPage {
                peers,
                outcome: Outcome::Added,
            })
        }
        Action::Group { title, users } => {
            ensure!(!users.is_empty(), "Выберите участников");
            let mut input = Vec::new();
            for peer in users {
                let reference = peer
                    .to_ref()
                    .await
                    .map_err(anyhow::Error::from_boxed)?
                    .context("Участник недоступен")?;
                input.push(reference.into());
            }
            let tl::enums::messages::InvitedUsers::Users(result) = client
                .invoke(&tl::functions::messages::CreateChat {
                    users: input,
                    title,
                    ttl_period: None,
                })
                .await?;
            Ok(created(
                client,
                result.updates,
                result.missing_invitees.len(),
                false,
            ))
        }
        Action::Channel { title, about } => {
            let result = client
                .invoke(&tl::functions::channels::CreateChannel {
                    broadcast: true,
                    megagroup: false,
                    for_import: false,
                    forum: false,
                    title,
                    about,
                    geo_point: None,
                    address: None,
                    ttl_period: None,
                })
                .await?;
            Ok(created(client, result, 0, true))
        }
        Action::SetUsername { peer, username } => {
            let reference = peer
                .to_ref()
                .await
                .map_err(anyhow::Error::from_boxed)?
                .context("Канал недоступен")?;
            let ok = client
                .invoke(&tl::functions::channels::UpdateUsername {
                    channel: reference.into(),
                    username,
                })
                .await?;
            ensure!(ok, "Telegram не сохранил ссылку");
            Ok(ResultPage {
                peers: vec![peer],
                outcome: Outcome::Username,
            })
        }
    }
}

#[test]
fn community_target_only_accepts_the_matching_typed_peer() {
    use tl::{enums as e, types as t};
    let id = super::community_dialog_id(Some(21)).unwrap();
    use tl::Deserializable;
    let raw = |n| e::Chat::Community(t::Community {
        id: n, creator: false, left: false, access_hash: Some(1), min: false,
        collapsed_in_dialogs: false, title: "test".into(), photo: e::ChatPhoto::Empty,
        date: 0, admin_rights: None, default_banned_rights: None,
    });
    let mut channel = super::channel_tools::rights_tests::channel();
    channel.id = 21;
    let other = e::Chat::Channel(channel.clone());
    assert!(linked_community(vec![other, raw(8)], id).is_none());
    assert!(matches!(linked_community(vec![raw(8), raw(21)], id), Some(e::Chat::Community(c)) if c.id == 21));
    assert!(super::community_dialog_id(None).is_none());
    assert!(super::community_dialog_id(Some(0)).is_none());
    channel.linked_community_id = Some(21);
    assert_eq!(super::channel_marks(&channel).linked_community, Some(id));
    let mut user = t::User::from_bytes(&[0; 16]).unwrap();
    user.linked_community_id = Some(21);
    assert_eq!(super::PeerFlags::from(&user).marks.linked_community, Some(id));
}
