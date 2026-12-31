use std::collections::HashMap;

use grammers_session::storages::SqliteSession;
use tl::{enums, functions, types};

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Audience {
    pub all_except: bool,
    pub categories: [bool; 4],
    pub users: Vec<i64>,
    pub excluded: Vec<i64>,
    pub references: HashMap<i64, PeerRef>,
}

impl Default for Audience {
    fn default() -> Self {
        Self {
            all_except: true,
            categories: [false; 4],
            users: Vec::new(),
            excluded: Vec::new(),
            references: HashMap::new(),
        }
    }
}

impl Audience {
    pub fn from_messages(value: &enums::BusinessRecipients) -> Self {
        let enums::BusinessRecipients::Recipients(value) = value;
        Self {
            all_except: value.exclude_selected,
            categories: [
                value.existing_chats,
                value.new_chats,
                value.contacts,
                value.non_contacts,
            ],
            users: value.users.clone().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn from_bot(value: enums::BusinessBotRecipients) -> Self {
        let enums::BusinessBotRecipients::Recipients(value) = value;
        Self {
            all_except: value.exclude_selected,
            categories: [
                value.existing_chats,
                value.new_chats,
                value.contacts,
                value.non_contacts,
            ],
            users: value.users.unwrap_or_default(),
            excluded: value.exclude_users.unwrap_or_default(),
            references: HashMap::new(),
        }
    }

    pub fn valid(&self) -> bool {
        self.all_except || !self.users.is_empty() || self.categories.contains(&true)
    }

    async fn input_users(
        &self,
        session: &SqliteSession,
        ids: &[i64],
    ) -> Result<Option<Vec<enums::InputUser>>> {
        let mut result = Vec::with_capacity(ids.len());
        for id in ids {
            let peer = super::super::story_peer(session, self.references.get(id).copied(), *id)
                .await
                .with_context(|| format!("Не удалось получить доступ к чату {id}"))?;
            result.push(peer.into());
        }
        Ok((!result.is_empty()).then_some(result))
    }

    async fn messages(&self, session: &SqliteSession) -> Result<enums::InputBusinessRecipients> {
        ensure!(self.valid(), "Выберите получателей");
        let [existing_chats, new_chats, contacts, non_contacts] = self.categories;
        Ok(types::InputBusinessRecipients {
            existing_chats,
            new_chats,
            contacts,
            non_contacts,
            exclude_selected: self.all_except,
            users: self.input_users(session, &self.users).await?,
        }
        .into())
    }

    async fn bot(&self, session: &SqliteSession) -> Result<enums::InputBusinessBotRecipients> {
        ensure!(self.valid(), "Выберите чаты, доступные боту");
        let [existing_chats, new_chats, contacts, non_contacts] = self.categories;
        Ok(types::InputBusinessBotRecipients {
            existing_chats,
            new_chats,
            contacts,
            non_contacts,
            exclude_selected: self.all_except,
            users: self.input_users(session, &self.users).await?,
            exclude_users: if self.all_except {
                None
            } else {
                self.input_users(session, &self.excluded).await?
            },
        }
        .into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AutomationChange {
    Greeting(Option<(i32, Audience, i32)>),
    Away(Option<(i32, Audience, enums::BusinessAwayMessageSchedule, bool)>),
}

impl AutomationChange {
    pub fn is_current(&self, data: &Business) -> bool {
        fn matches(audience: &Audience, current: &enums::BusinessRecipients) -> bool {
            let enums::BusinessRecipients::Recipients(current) = current;
            audience.all_except == current.exclude_selected
                && audience.categories
                    == [
                        current.existing_chats,
                        current.new_chats,
                        current.contacts,
                        current.non_contacts,
                    ]
                && audience.users == current.users.as_deref().unwrap_or_default()
        }
        match self {
            Self::Greeting(None) => data.greeting.is_none(),
            Self::Away(None) => data.away.is_none(),
            Self::Greeting(Some((id, audience, days))) => {
                data.greeting.as_ref().is_some_and(|current| {
                    *id == current.shortcut_id
                        && *days == current.no_activity_days
                        && matches(audience, &current.recipients)
                })
            }
            Self::Away(Some((id, audience, schedule, offline))) => {
                data.away.as_ref().is_some_and(|current| {
                    *id == current.shortcut_id
                        && *schedule == current.schedule
                        && *offline == current.offline_only
                        && matches(audience, &current.recipients)
                })
            }
        }
    }

    pub fn apply(self, data: &mut Business) {
        fn to_raw(audience: Audience) -> enums::BusinessRecipients {
            let [existing_chats, new_chats, contacts, non_contacts] = audience.categories;
            types::BusinessRecipients {
                existing_chats,
                new_chats,
                contacts,
                non_contacts,
                exclude_selected: audience.all_except,
                users: (!audience.users.is_empty()).then_some(audience.users),
            }
            .into()
        }
        match self {
            Self::Greeting(value) => {
                data.greeting = value.map(|(shortcut_id, audience, no_activity_days)| {
                    types::BusinessGreetingMessage {
                        shortcut_id,
                        recipients: to_raw(audience),
                        no_activity_days,
                    }
                })
            }
            Self::Away(value) => {
                data.away = value.map(|(shortcut_id, audience, schedule, offline_only)| {
                    types::BusinessAwayMessage {
                        shortcut_id,
                        recipients: to_raw(audience),
                        schedule,
                        offline_only,
                    }
                })
            }
        }
    }
}

pub(super) async fn save_messages(
    client: &Client,
    session: &SqliteSession,
    change: AutomationChange,
) -> Result<Reply> {
    let updated = match &change {
        AutomationChange::Greeting(value) => {
            let message = if let Some((shortcut_id, audience, days)) = value {
                ensure!(
                    [7, 14, 21, 28].contains(days),
                    "Недопустимый перерыв в общении"
                );
                Some(
                    types::InputBusinessGreetingMessage {
                        shortcut_id: *shortcut_id,
                        recipients: audience.messages(session).await?,
                        no_activity_days: *days,
                    }
                    .into(),
                )
            } else {
                None
            };
            client
                .invoke(&functions::account::UpdateBusinessGreetingMessage { message })
                .await?
        }
        AutomationChange::Away(value) => {
            let message = if let Some((shortcut_id, audience, schedule, offline_only)) = value {
                if let enums::BusinessAwayMessageSchedule::Custom(value) = schedule {
                    ensure!(
                        value.start_date < value.end_date,
                        "Конец периода должен быть позже начала"
                    );
                }
                Some(
                    types::InputBusinessAwayMessage {
                        shortcut_id: *shortcut_id,
                        recipients: audience.messages(session).await?,
                        schedule: schedule.clone(),
                        offline_only: *offline_only,
                    }
                    .into(),
                )
            } else {
                None
            };
            client
                .invoke(&functions::account::UpdateBusinessAwayMessage { message })
                .await?
        }
    };
    ensure!(updated, "Telegram не изменил автоответ");
    Ok(Reply::AutomationSaved(change))
}

#[derive(Clone, Debug)]
pub struct BusinessBot {
    pub peer: Recipient,
    pub audience: Audience,
    pub rights: types::BusinessBotRights,
}

fn bot_person(client: &Client, user: enums::User, eligible_only: bool) -> Option<Recipient> {
    let enums::User::User(raw) = &user else {
        return None;
    };
    if raw.deleted || !raw.bot || (eligible_only && !raw.bot_business) || raw.access_hash.is_none()
    {
        return None;
    }
    let (id, reference, username) = (raw.id, PeerRef::from(raw), raw.username.clone());
    let flags = crate::telegram::PeerFlags::from(raw);
    let user = grammers_client::peer::User::from_raw(client, user);
    Some(Recipient {
        flags,
        id,
        reference,
        title: user.full_name(),
        username,
        online: false,
    })
}

pub(super) async fn cache_users(client: &Client, session: &SqliteSession, users: &[enums::User]) {
    use grammers_client::peer::{Peer, User};
    use grammers_session::{Session, types::PeerInfo};
    // Search results can precede the chat list. Keep a usable access hash
    // for LoadAvatar, and never overwrite it with a min user.
    let peers = users
        .iter()
        .filter(|u| {
            matches!(u,enums::User::User(user)
        if !user.min && !user.deleted && user.access_hash.is_some())
        })
        .map(|u| PeerInfo::from(&Peer::User(User::from_raw(client, u.clone()))))
        .collect();
    let _ = session.cache_peers(peers).await;
}

pub(super) async fn connected(client: &Client, session: &SqliteSession) -> Result<Reply> {
    let enums::account::ConnectedBots::Bots(result) = client
        .invoke(&functions::account::GetConnectedBots {})
        .await?;
    cache_users(client, session, &result.users).await;
    let mut users: HashMap<_, _> = result
        .users
        .into_iter()
        .map(|user| (user.id(), user))
        .collect();
    let mut bots = Vec::with_capacity(result.connected_bots.len());
    for enums::ConnectedBot::Bot(bot) in result.connected_bots {
        let peer = users
            .remove(&bot.bot_id)
            .and_then(|user| bot_person(client, user, false))
            .context("Telegram не прислал данные подключённого бота")?;
        let enums::BusinessBotRights::Rights(rights) = bot.rights;
        bots.push(BusinessBot {
            peer,
            audience: Audience::from_bot(bot.recipients),
            rights,
        });
    }
    Ok(Reply::BusinessBots(bots))
}

// ResolveUsername and Search answer different questions. The order of
// users in the payload is unrelated to the order of my_results/results.
fn ranked_bots(
    exact: Option<Recipient>,
    found: impl IntoIterator<Item = Recipient>,
) -> Vec<Recipient> {
    let mut ids = std::collections::HashSet::new();
    exact
        .into_iter()
        .chain(found)
        .filter(|bot| ids.insert(bot.id))
        .take(3)
        .collect()
}

pub(super) async fn find_bot(
    client: &Client,
    session: &SqliteSession,
    search: String,
) -> Result<Reply> {
    let query = functions::contacts::Search {
        broadcasts: false,
        bots: false,
        q: search.clone(),
        limit: 20,
    };
    let (exact, directory) = tokio::join!(client.resolve_username(&search), client.invoke(&query));
    // Either request can succeed on its own (invalid or partial username,
    // too short a search). Preserve real connectivity errors if both failed.
    if let (Err(err), Err(other)) = (&exact, &directory)
        && !err.is("USERNAME_INVALID")
        && !other.is("QUERY_TOO_SHORT")
    {
        return Err(anyhow::anyhow!("{err}"));
    }
    let mut unsupported = false;
    let exact = match exact {
        Ok(Some(grammers_client::peer::Peer::User(user))) => {
            unsupported = matches!(&user.raw, enums::User::User(raw)
                if !raw.deleted && raw.bot && !raw.bot_business);
            bot_person(client, user.raw, true)
        }
        _ => None,
    };
    if let Ok(enums::contacts::Found::Found(response)) = &directory {
        cache_users(client, session, &response.users).await;
    }
    let found = directory
        .into_iter()
        .flat_map(|enums::contacts::Found::Found(response)| {
            let mut users = response
                .users
                .into_iter()
                .map(|u| (u.id(), u))
                .collect::<HashMap<_, _>>();
            response
                .my_results
                .into_iter()
                .chain(response.results)
                .filter_map(move |peer| match peer {
                    enums::Peer::User(id) => users
                        .remove(&id.user_id)
                        .and_then(|user| bot_person(client, user, true)),
                    _ => None,
                })
        });
    let peers = ranked_bots(exact, found);
    unsupported &= peers.is_empty();
    Ok(Reply::FoundBusinessBot {
        search,
        peers,
        unsupported,
    })
}

pub(super) async fn save_bot(
    client: &Client,
    session: &SqliteSession,
    bot: BusinessBot,
    disconnect: bool,
) -> Result<Reply> {
    let audience = if disconnect {
        Audience::default()
    } else {
        bot.audience.clone()
    };
    client
        .invoke(&functions::account::UpdateConnectedBot {
            deleted: disconnect,
            rights: (!disconnect).then(|| bot.rights.clone().into()),
            bot: bot.peer.reference.into(),
            recipients: audience.bot(session).await?,
        })
        .await?;
    Ok(Reply::BusinessBotSaved { bot, disconnect })
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::types::{PeerAuth, PeerId};

    fn recipient(id: i64) -> Recipient {
        Recipient {
            flags: Default::default(),
            id,
            reference: PeerRef {
                id: PeerId::from_bot_api_dialog_id(id).unwrap(),
                auth: PeerAuth::default(),
            },
            title: id.to_string(),
            username: None,
            online: false,
        }
    }
    #[test]
    fn business_results_keep_exact_then_my_then_global_and_cap_at_three() {
        let ranked = ranked_bots(Some(recipient(5)), [3, 5, 8, 3, 9].map(recipient));
        assert_eq!(ranked.iter().map(|p| p.id).collect::<Vec<_>>(), [5, 3, 8]);
    }
    #[tokio::test]
    async fn access_rules_keep_exclusions_separate_and_reject_empty_whitelists() {
        let db = SqliteSession::open(":memory:").await.unwrap();
        let mut a = Audience {
            all_except: false,
            ..Default::default()
        };
        assert!(a.bot(&db).await.is_err());
        a.categories = [false, true, false, false];
        a.users = vec![7];
        a.excluded = vec![8];
        a.references = [7, 8]
            .map(|id| (id, recipient(id).reference))
            .into_iter()
            .collect();
        let enums::InputBusinessBotRecipients::Recipients(request) = a.bot(&db).await.unwrap();
        assert!(request.new_chats && !request.existing_chats && !request.exclude_selected);
        assert_eq!(request.users, Some(vec![recipient(7).reference.into()]));
        assert_eq!(
            request.exclude_users,
            Some(vec![recipient(8).reference.into()])
        );
        a.all_except = true;
        let enums::InputBusinessBotRecipients::Recipients(request) = a.bot(&db).await.unwrap();
        assert!(request.exclude_selected && request.exclude_users.is_none());
    }
}
