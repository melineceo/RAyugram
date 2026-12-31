use super::*;
use crate::telegram::profile::Presence;
use crate::telegram::{channel_tools::admins, peer_id};

#[derive(Clone, Debug)]
pub struct Choice {
    pub reference: PeerRef,
    pub title: String,
    pub username: Option<String>,
    pub group: bool,
    pub(crate) flags: crate::telegram::PeerFlags,
    pub members: Option<i32>,
    pub presence: Option<Presence>,
}
impl Choice {
    pub fn id(&self) -> i64 {
        self.reference.id.bot_api_dialog_id().unwrap_or_default()
    }
    pub fn is_private(&self) -> bool {
        self.reference.id.kind() == PeerKind::Channel
            && self.username.as_deref().is_none_or(str::is_empty)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub users: bool,
    pub query: String,
    pub offset: i32,
}
#[derive(Clone, Debug)]
pub struct Matches {
    pub choices: Vec<Choice>,
    pub next: Option<i32>,
    pub broadcasts: HashMap<i64, PeerRef>,
}

pub(super) async fn load(
    client: &Client,
    peer: PeerRef,
    search: Search,
) -> Result<(Reply, Vec<Peer>)> {
    ensure!(
        search.offset >= 0 && search.query.len() <= 1024,
        "Некорректный запрос"
    );
    if search.users {
        let request = admins::Request::List {
            offset: search.offset,
            list: admins::List::Roster(search.query),
        };
        let loaded = admins::load(client, peer, request).await?;
        let Page::Admins(admins::Page::Participants { rows, next, .. }) = loaded.page else {
            anyhow::bail!("Список получателей недоступен");
        };
        let choices=rows.into_iter().filter_map(|row|{
            let reference=row.reference?;
            if row.is_self || !matches!(row.peer.as_ref(),Some(Peer::User(u)) if !u.is_self() && !u.is_bot() && !u.deleted()){return None;}
            Some(Choice{reference,title:row.title,username:row.usernames.into_iter().next(),group:false,flags:crate::telegram::peer_flags(row.peer.as_ref()?),members:None,presence:Some(row.presence)})
        }).collect();
        return Ok((
            Reply::Choices(Matches {
                choices,
                next,
                broadcasts: HashMap::new(),
            }),
            loaded.peers,
        ));
    }
    let raw = if search.query.trim().is_empty() {
        match client.invoke(&f::stories::GetChatsToSend {}).await? {
            e::messages::Chats::Chats(v) => v.chats,
            e::messages::Chats::Slice(v) => v.chats,
        }
    } else {
        let e::contacts::Found::Found(result) = client
            .invoke(&f::contacts::Search {
                q: search.query,
                limit: 50,
                bots: false,
                broadcasts: false,
            })
            .await?;
        let mut raw: HashMap<_, _> = result
            .chats
            .into_iter()
            .filter_map(|p| {
                let id = Peer::from_raw(client, p.clone()).id().bot_api_dialog_id()?;
                Some((id, p))
            })
            .collect();
        result
            .my_results
            .into_iter()
            .chain(result.results)
            .filter_map(|id| raw.remove(&peer_id(&id)))
            .collect()
    };
    let mut choices = vec![];
    let mut peers = vec![];
    let mut seen = HashSet::new();
    for chat in raw {
        let e::Chat::Channel(c) = &chat else {
            continue;
        };
        if c.id == peer.id.bare_id_unchecked() || !seen.insert(c.id) {
            continue;
        }
        let other = Peer::from_raw(client, chat.clone());
        if let Some(reference) = other.to_ref().await.ok().flatten() {
            choices.push(Choice {
                reference,
                title: c.title.clone(),
                group: c.megagroup,
                flags: crate::telegram::peer_flags(&other),
                members: c.participants_count,
                username: other.username().map(str::to_owned),
                presence: None,
            });
            peers.push(other);
        }
    }
    Ok((
        Reply::Choices(Matches {
            choices,
            next: None,
            broadcasts: HashMap::new(),
        }),
        peers,
    ))
}
