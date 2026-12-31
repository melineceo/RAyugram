use super::{Client, Flow, PeerRef, Result, SqliteSession, Tab, Unit, amount, e, f};
use crate::{
    model::Chat,
    telegram::{
        discovery_chat,
        store_settings::{self, Transaction},
    },
};
use grammers_client::peer::{Peer, User};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Ledger {
    pub tab: Tab,
    pub rows: Vec<Record>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Record {
    pub tx: Transaction,
    pub actor: Option<Arc<Chat>>,
    pub amount: i128,
    pub period: Option<(i32, i32)>,
    pub pending: bool,
    pub failed: bool,
    pub refund: bool,
}

impl Ledger {
    pub fn append(&mut self, mut page: Ledger) {
        if page.tab != self.tab {
            return;
        }
        let mut ids: HashSet<_> = self
            .rows
            .iter()
            .filter(|r| !r.tx.id.is_empty())
            .map(|r| (r.tx.id.clone(), r.tx.outgoing, r.refund))
            .collect();
        page.rows.retain(|r| {
            r.tx.id.is_empty() || ids.insert((r.tx.id.clone(), r.tx.outgoing, r.refund))
        });
        self.rows.append(&mut page.rows);
        self.next = page.next.filter(|s| Some(s) != self.next.as_ref());
    }
}

fn request(peer: e::InputPeer, tab: Tab, offset: String) -> f::payments::GetStarsTransactions {
    let limit = match tab {
        Tab::Ton if offset.is_empty() => 10,
        Tab::Ton => 40,
        Tab::Stars(_) => 100,
    };
    f::payments::GetStarsTransactions {
        inbound: tab == Tab::Stars(Flow::In),
        outbound: tab == Tab::Stars(Flow::Out),
        ascending: false,
        ton: tab == Tab::Ton,
        subscription_id: None,
        peer,
        offset,
        limit,
    }
}

pub(super) async fn fetch(
    client: &Client,
    session: &SqliteSession,
    peer: PeerRef,
    tab: Tab,
    offset: String,
) -> Result<Ledger> {
    let e::payments::StarsStatus::Status(page) = client
        .invoke(&request(peer.into(), tab, offset.clone()))
        .await?;
    let owner = peer.id.bot_api_dialog_id();
    let mut paths = HashMap::new();
    for chat in &page.chats {
        if let e::Chat::Channel(c) = chat
            && c.broadcast
        {
            let id = crate::telegram::peer_id(
                &grammers_tl_types::types::PeerChannel { channel_id: c.id }.into(),
            );
            let path = c
                .username
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("c/{}", c.id));
            paths.insert(id, path);
        }
    }
    let peers = page
        .users
        .iter()
        .map(|raw| Peer::User(User::from_raw(client, raw.clone())))
        .chain(
            page.chats
                .iter()
                .map(|raw| Peer::from_raw(client, raw.clone())),
        );
    let mut actors = HashMap::new();
    for actor in peers {
        if let Some(id) = actor.id().bot_api_dialog_id() {
            actors.insert(
                id,
                Arc::new(discovery_chat(&actor, super::super::title(&actor))),
            );
        }
    }
    let names = store_settings::cache_names(client, session, page.users, page.chats).await;
    let next = page.next_offset.filter(|s| !s.is_empty() && s != &offset);
    let mut rows = Vec::new();
    for e::StarsTransaction::Transaction(raw) in page.history.unwrap_or_default() {
        let (unit, value) = amount(&raw.amount);
        if unit != tab.unit() {
            continue;
        }
        let (pending, failed, refund) = (raw.pending, raw.failed, raw.refund);
        let period = raw.ads_proceeds_from_date.zip(raw.ads_proceeds_to_date);
        let msg = raw.msg_id.filter(|n| *n > 0);
        let reaction = raw.reaction;
        let mut tx = store_settings::transaction(raw, &names, &paths);
        let actor = tx.peer.and_then(|id| actors.get(&id)).cloned();
        tx.outgoing = value < 0;
        if unit == Unit::Stars {
            if reaction && !pending && !failed && !refund {
                tx.description = "Звёздная реакция".into();
            }
            // In a channel ledger the payer and the author of the post differ.
            if let Some(msg) = msg
                && let Some(id) = owner
                && peer.id.kind() == super::PeerKind::Channel
                && (reaction || value > 0)
            {
                let path = paths
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("c/{}", peer.id.bare_id_unchecked()));
                tx.post = Some((msg, format!("t.me/{path}/{msg}"), reaction));
            }
        }
        rows.push(Record {
            tx,
            actor,
            amount: value,
            period,
            pending,
            failed,
            refund,
        });
    }
    Ok(Ledger { tab, rows, next })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_flags_and_cursors_are_separate_for_each_ledger() {
        for flow in [Flow::In, Flow::Out, Flow::All] {
            let q = request(e::InputPeer::PeerSelf, Tab::Stars(flow), "cursor".into());
            assert!(!q.ton && !q.ascending && q.subscription_id.is_none());
            assert_eq!(
                (q.inbound, q.outbound, q.limit),
                (flow == Flow::In, flow == Flow::Out, 100)
            );
            assert_eq!(q.offset, "cursor");
        }
        let first = request(e::InputPeer::PeerSelf, Tab::Ton, String::new());
        let next = request(e::InputPeer::PeerSelf, Tab::Ton, "2".into());
        assert!(first.ton && next.ton && !first.inbound && !next.outbound);
        assert_eq!((first.limit, next.limit), (10, 40));
        let mut ledger = Ledger {
            tab: Tab::Ton,
            rows: vec![],
            next: Some("next".into()),
        };
        ledger.append(Ledger {
            tab: Tab::Stars(Flow::All),
            rows: vec![],
            next: None,
        });
        assert_eq!(ledger.next.as_deref(), Some("next"));
        ledger.append(ledger.clone());
        assert_eq!(ledger.next, None);
    }
}
