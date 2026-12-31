//! SearchFromController uses a member list first, then local users and
//! contacts.search. A public chat matching the query is not a possible user.
use super::{Client, DiscussionAuthor, Loaded, Page, Peer, PeerRef, Request, peer_name};
use std::collections::{HashMap, HashSet};

pub(in crate::telegram) struct Candidates {
    query: String,
    local: Vec<DiscussionAuthor>,
}

pub(in crate::telegram) fn take(
    request: &mut Request,
    peers: &HashMap<i64, PeerRef>,
) -> Option<Candidates> {
    let Request::DiscussionAuthors { query, local, .. } = request else {
        return None;
    };
    if query.is_empty() {
        return None;
    }
    let local = local
        .drain(..)
        .filter_map(|(id, title)| {
            let peer = *peers.get(&id)?;
            (peer.id.kind() == super::PeerKind::User).then_some(DiscussionAuthor {
                id,
                title,
                peer,
                display: None,
                status: None,
            })
        })
        .collect();
    Some(Candidates {
        query: query.clone(),
        local,
    })
}

fn ordered(
    rows: &mut Vec<DiscussionAuthor>,
    local: Vec<DiscussionAuthor>,
    global: Vec<DiscussionAuthor>,
) {
    let mut seen = rows.iter().map(|r| r.id).collect::<HashSet<_>>();
    let mut public: HashMap<_, _> = global.iter().map(|r| (r.id, r)).collect();
    for row in local {
        if seen.insert(row.id) {
            rows.push(public.remove(&row.id).cloned().unwrap_or(row));
        }
    }
    rows.extend(global.into_iter().filter(|r| seen.insert(r.id)));
}

pub(in crate::telegram) async fn complete(
    client: &Client,
    result: &mut Loaded,
    candidates: Candidates,
) {
    let Page::DiscussionAuthors(rows, None) = &mut result.page else {
        return;
    };
    let mut global = Vec::new();
    use crate::telegram::search::{Scope, contacts_search};
    if let Ok(mut page) = contacts_search(client, Scope::Chats, candidates.query, 20).await {
        for id in page.my_chats.into_iter().chain(page.found_chats) {
            let Some(peer @ Peer::User(_)) = page.peers.remove(&id) else {
                continue;
            };
            let Ok(Some(reference)) = peer.to_ref().await else {
                continue;
            };
            let status = peer.username().map(|name| (format!("@{name}"), false));
            global.push(DiscussionAuthor {
                id,
                peer: reference,
                title: peer_name(&peer),
                display: Some(Box::new(peer.clone())),
                status,
            });
            result.peers.push(peer);
        }
    }
    ordered(rows, candidates.local, global);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn participants_precede_dialogs_and_the_public_directory() {
        let row = |id| DiscussionAuthor {
            id,
            title: id.to_string(),
            peer: PeerRef {
                id: super::super::PeerId::user(id).unwrap(),
                auth: grammers_session::types::PeerAuth::default(),
            },
            display: None,
            status: None,
        };
        let mut rows = vec![row(8)];
        ordered(
            &mut rows,
            vec![row(6), row(8), row(1)],
            vec![row(2), row(8), row(6), row(9)],
        );
        assert_eq!(
            rows.into_iter().map(|r| r.id).collect::<Vec<_>>(),
            [8, 6, 1, 2, 9]
        );
    }
}
