//! The local "joined" service entry from History::applyDialog and
//! Api::ChatParticipants::requestSelf. The dialog cursor, read markers,
//! message id and timestamp always belong to the real server message.
use super::{LoadedDialog, TaskOutput, channel_tools};
use crate::model::{Chat, JoinNotice};
use grammers_client::{Client, peer::Peer};
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::{OnceCell, Semaphore},
    task::JoinSet,
    time::timeout,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    account: i64,
    id: i64,
    date: i32,
    group: bool,
}

impl Request {
    fn from_dialog(account: i64, dialog: &LoadedDialog) -> Option<Self> {
        let channel = channel_tools::raw_channel(dialog.peer.as_ref()?)?;
        if channel.creator || channel.left || channel.monoforum || account <= 0 {
            return None;
        }
        let request = Self {
            account,
            id: dialog.id,
            group: channel.megagroup,
            date: channel.date,
        };
        request.matches(&dialog.chat).then_some(request)
    }

    fn matches(self, chat: &Chat) -> bool {
        self.id == chat.id
            && chat.top_message > 0
            && chat.timestamp > 0
            && chat.timestamp <= i64::from(self.date)
            && !chat.direct_messages
            && !(self.group && chat.preview_style.join_service)
    }
}

pub(super) fn is_join_service<'a>(
    action: &e::MessageAction,
    author: Option<&Peer>,
    peer: impl Fn(grammers_session::types::PeerId) -> Option<&'a Peer>,
) -> bool {
    use e::MessageAction as A;
    match action {
        A::ChatAddUser(add) => add.users.iter().any(|id| {
            grammers_session::types::PeerId::user(*id)
                .and_then(&peer)
                .is_some_and(|p| matches!(p, Peer::User(u) if u.is_self()))
        }),
        A::ChatJoinedByLink(_) | A::ChatJoinedByRequest | A::ChatJoinedViaCommunity(_) => {
            matches!(author, Some(Peer::User(u)) if u.is_self())
        }
        A::ChannelMigrateFrom(_) => true,
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ResultRow {
    Joined(Arc<JoinNotice>),
    Forbidden,
}

#[derive(Debug, Clone)]
pub(crate) struct Update {
    request: Request,
    pub(crate) row: ResultRow,
}

impl Update {
    pub(crate) fn chat(&self) -> i64 {
        self.request.id
    }
    pub(crate) fn eligible(&self, account: i64, chat: &Chat) -> bool {
        self.request.account == account && self.request.matches(chat)
    }
}

pub(super) struct Reply {
    generation: u64,
    serial: u64,
    request: Request,
    outcome: Outcome,
}

struct Entry {
    serial: u64,
    request: Request,
    notice: Option<Arc<JoinNotice>>,
}

pub(super) struct Resolver {
    generation: u64,
    serial: u64,
    active: HashMap<i64, Entry>,
    limit: Arc<Semaphore>,
    labels: Arc<OnceCell<Labels>>,
}

impl Default for Resolver {
    fn default() -> Self {
        Self {
            generation: 0,
            serial: 0,
            active: HashMap::new(),
            limit: Arc::new(Semaphore::new(2)),
            labels: Arc::default(),
        }
    }
}

impl Resolver {
    // One lookup per membership, even when a filter page overlaps the
    // archive. A change to the participant invalidates in-flight work.
    pub(super) fn forget(&mut self, id: i64) {
        self.active.remove(&id);
    }

    pub(super) fn observe(
        &mut self,
        tasks: &mut JoinSet<TaskOutput>,
        client: &Client,
        account: i64,
        generation: u64,
        dialog: &mut LoadedDialog,
    ) {
        if self.generation != generation {
            self.active.clear();
            self.generation = generation;
        }
        let Some(request) = Request::from_dialog(account, dialog) else {
            self.forget(dialog.id);
            return;
        };
        if let Some(entry) = self
            .active
            .get(&request.id)
            .filter(|e| e.request == request)
        {
            dialog.chat.preview_style.joined.clone_from(&entry.notice);
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        let serial = self.serial;
        self.active.insert(
            request.id,
            Entry {
                serial,
                request,
                notice: None,
            },
        );
        let (client, reference, limit, labels) = (
            client.clone(),
            dialog.reference,
            self.limit.clone(),
            self.labels.clone(),
        );
        tasks.spawn(async move {
            let Ok(_slot) = limit.acquire_owned().await else {
                return TaskOutput::None;
            };
            let outcome = timeout(
                Duration::from_secs(15),
                resolve(&client, request, reference, &labels),
            )
            .await
            .unwrap_or(Outcome::Retry);
            TaskOutput::Joined(Reply {
                generation,
                serial,
                request,
                outcome,
            })
        });
    }

    pub(super) fn finish(&mut self, generation: u64, reply: Reply) -> Option<Update> {
        let Reply {
            generation: requested,
            serial,
            request,
            outcome,
        } = reply;
        if generation != requested || self.generation != requested {
            return None;
        }
        let entry = self.active.get_mut(&request.id)?;
        if serial != entry.serial || request != entry.request {
            return None;
        }
        let row = match outcome {
            Outcome::Known(None) => return None,
            Outcome::Known(Some(notice)) => {
                let notice = Arc::new(notice);
                entry.notice = Some(notice.clone());
                ResultRow::Joined(notice)
            }
            Outcome::Forbidden => {
                self.forget(request.id);
                ResultRow::Forbidden
            }
            Outcome::Retry => {
                self.forget(request.id);
                return None;
            }
        };
        Some(Update { request, row })
    }
}

enum Outcome {
    Known(Option<JoinNotice>),
    Forbidden,
    Retry,
}

type Labels = HashMap<String, String>;
const KEYS: [(&str, &str); 6] = [
    ("lng_action_add_you", "{from} пригласил(а) Вас в канал"),
    (
        "lng_action_add_you_group",
        "{from} пригласил(а) Вас в группу",
    ),
    (
        "lng_action_you_joined_by_request",
        "Ваша заявка на вступление в группу одобрена",
    ),
    ("lng_action_user_joined", "{from} теперь в группе"),
    (
        "lng_action_you_joined_by_request_channel",
        "Ваша заявка на вступление в канал одобрена",
    ),
    ("lng_action_you_joined", "Вы подписались на канал"),
];

async fn labels(client: &Client) -> Labels {
    let request = f::langpack::GetStrings {
        lang_pack: "tdesktop".into(),
        lang_code: "ru".into(),
        keys: KEYS.iter().map(|&(key, _)| key.to_owned()).collect(),
    };
    let Ok(Ok(items)) = timeout(Duration::from_secs(4), client.invoke(&request)).await else {
        return Labels::new();
    };
    items
        .into_iter()
        .filter_map(|s| match s {
            e::LangPackString::String(v) if !v.value.trim().is_empty() => Some((v.key, v.value)),
            _ => None,
        })
        .collect()
}

fn notice(
    request: Request,
    data: t::channels::ChannelParticipant,
    labels: &Labels,
) -> Option<JoinNotice> {
    use e::ChannelParticipant as P;
    let (id, date, via) = match data.participant {
        P::ParticipantSelf(p) if p.user_id == request.account => {
            (p.inviter_id, p.date, p.via_request)
        }
        P::Admin(p) if p.user_id == request.account && p.is_self => (p.inviter_id?, p.date, false),
        P::Creator(p) if p.user_id == request.account => (p.user_id, request.date, false),
        _ => return None,
    };
    if id <= 0 || date <= 0 {
        return None;
    }
    let (key, fallback) = KEYS[match (id == request.account, request.group, via) {
        (false, false, _) => 0,
        (false, true, _) => 1,
        (true, true, true) => 2,
        (true, true, false) => 3,
        (true, false, true) => 4,
        (true, false, false) => 5,
    }];
    let template = labels.get(key).map_or(fallback, String::as_str);
    let (text, link) = if let Some((prefix, suffix)) = template.split_once("{from}") {
        let user = data.users.iter().find_map(|u| match u {
            e::User::User(u) if u.id == id => Some(u),
            _ => None,
        })?;
        let name = if user.deleted {
            "Удалённый аккаунт".to_owned()
        } else {
            [user.first_name.as_deref(), user.last_name.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        if name.is_empty() {
            return None;
        }
        (
            format!("{prefix}{name}{suffix}"),
            Some((id, prefix.len()..prefix.len() + name.len())),
        )
    } else {
        (template.to_owned(), None)
    };
    Some(JoinNotice {
        date: i64::from(date),
        text,
        link,
    })
}

async fn resolve(
    client: &Client,
    request: Request,
    peer: PeerRef,
    strings: &OnceCell<Labels>,
) -> Outcome {
    let get = f::channels::GetParticipant {
        channel: peer.into(),
        participant: e::InputPeer::PeerSelf,
    };
    match client.invoke(&get).await {
        Ok(e::channels::ChannelParticipant::Participant(data)) => Outcome::Known(notice(
            request,
            data,
            strings.get_or_init(|| labels(client)).await,
        )),
        Err(e) if e.is("CHANNEL_PRIVATE") || e.is("USER_BANNED_IN_CHANNEL") => Outcome::Forbidden,
        Err(_) => Outcome::Retry,
    }
}

#[cfg(test)]
pub(crate) fn test_update(id: i64, row: ResultRow) -> Update {
    Update {
        request: Request {
            id,
            account: 7,
            date: 180,
            group: false,
        },
        row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANNEL: i64 = -1000000000042;
    const REQUEST: Request = Request {
        id: CHANNEL,
        account: 7,
        date: 180,
        group: false,
    };

    fn self_data() -> t::channels::ChannelParticipant {
        t::channels::ChannelParticipant {
            participant: e::ChannelParticipant::ParticipantSelf(t::ChannelParticipantSelf {
                via_request: false,
                user_id: 7,
                inviter_id: 7,
                date: 160,
                subscription_until_date: None,
                rank: None,
            }),
            users: Vec::new(),
            chats: Vec::new(),
        }
    }

    fn joined() -> JoinNotice {
        notice(REQUEST, self_data(), &Labels::new()).unwrap()
    }

    #[test]
    fn dialog_joined_uses_own_participant_date_not_channel_or_post_date() {
        let message = joined();
        assert_eq!(message.date, 160);
        assert_eq!(message.text, "Вы подписались на канал");
        assert!(message.link.is_none());
        assert!(
            notice(
                Request {
                    account: 9,
                    ..REQUEST
                },
                self_data(),
                &Labels::new()
            )
            .is_none()
        );
        let mut data = self_data();
        if let e::ChannelParticipant::ParticipantSelf(p) = &mut data.participant {
            p.via_request = true;
        }
        let pack = Labels::from([(
            "lng_action_you_joined_by_request_channel".into(),
            "Одобрено".into(),
        )]);
        assert_eq!(notice(REQUEST, data, &pack).unwrap().text, "Одобрено");
    }

    #[test]
    fn dialog_joined_stale_membership_does_not_mark_as_inaccessible() {
        let mut resolver = Resolver {
            generation: 5,
            ..Default::default()
        };
        resolver.active.insert(
            CHANNEL,
            Entry {
                request: REQUEST,
                serial: 2,
                notice: None,
            },
        );
        let make = |serial| Reply {
            generation: 5,
            serial,
            request: REQUEST,
            outcome: Outcome::Forbidden,
        };
        assert!(resolver.finish(6, make(2)).is_none());
        assert!(resolver.finish(5, make(1)).is_none());
        resolver.forget(CHANNEL);
        assert!(resolver.finish(5, make(2)).is_none());
    }
}
