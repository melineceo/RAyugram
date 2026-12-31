//! Stories::loadViewsSlice and loadReactionsSlice expose different data:
//! self gets the view log, channel administrators only get reactions.
use crate::{
    reactions::model::ReactionId,
    telegram::{avatars, peer_id, reactions::reaction_from_tl},
};
use anyhow::{Result, ensure};
use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions::stories as f};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Viewed,
    Forwarded(i32),
    Reposted(i32),
}
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub peer: Peer,
    pub id: i64,
    pub title: String,
    pub date: i32,
    pub reaction: Option<ReactionId>,
    pub kind: Kind,
}
#[derive(Debug, Clone)]
pub(crate) struct Page {
    pub rows: Vec<Row>,
    pub views: Option<i32>,
    pub reactions: i32,
    pub next: Option<String>,
}

type Entry = (i64, i32, Option<ReactionId>, Kind);
fn forwarded(raw: e::Message) -> Option<Entry> {
    let e::Message::Message(m) = raw else {
        return None;
    };
    Some((peer_id(&m.peer_id), m.date, None, Kind::Forwarded(m.id)))
}
fn reposted(peer: e::Peer, story: e::StoryItem) -> Option<Entry> {
    let e::StoryItem::Item(item) = story else {
        return None;
    };
    Some((peer_id(&peer), item.date, None, Kind::Reposted(item.id)))
}
fn view(row: e::StoryView) -> Option<Entry> {
    match row {
        e::StoryView::View(v) => Some((
            v.user_id,
            v.date,
            v.reaction.as_ref().and_then(reaction_from_tl),
            Kind::Viewed,
        )),
        e::StoryView::PublicForward(f) => forwarded(f.message),
        e::StoryView::PublicRepost(r) => reposted(r.peer_id, r.story),
    }
}
fn reaction(row: e::StoryReaction) -> Option<Entry> {
    match row {
        e::StoryReaction::Reaction(r) => Some((
            peer_id(&r.peer_id),
            r.date,
            reaction_from_tl(&r.reaction),
            Kind::Viewed,
        )),
        e::StoryReaction::PublicForward(f) => forwarded(f.message),
        e::StoryReaction::PublicRepost(r) => reposted(r.peer_id, r.story),
    }
}

pub(in crate::telegram) async fn load(
    client: &Client,
    peer: PeerRef,
    id: i32,
    offset: String,
) -> Result<Page> {
    ensure!(id > 0 && offset.len() < 4096, "Недоступная история");
    let (entries, views, reactions, users, chats, next) = if peer.id == PeerId::self_user() {
        let e::stories::StoryViewsList::List(r) = client
            .invoke(&f::GetStoryViewsList {
                just_contacts: false,
                reactions_first: true,
                forwards_first: false,
                peer: peer.into(),
                q: None,
                id,
                offset: offset.clone(),
                limit: 50,
            })
            .await?;
        (
            r.views.into_iter().filter_map(view).collect::<Vec<_>>(),
            Some(r.views_count),
            r.reactions_count,
            r.users,
            r.chats,
            r.next_offset,
        )
    } else {
        ensure!(
            peer.id.kind() == PeerKind::Channel,
            "Недостаточно прав на просмотр"
        );
        let e::stories::StoryReactionsList::List(r) = client
            .invoke(&f::GetStoryReactionsList {
                forwards_first: false,
                peer: peer.into(),
                id,
                reaction: None,
                offset: (!offset.is_empty()).then(|| offset.clone()),
                limit: 50,
            })
            .await?;
        (
            r.reactions.into_iter().filter_map(reaction).collect(),
            None,
            r.count,
            r.users,
            r.chats,
            r.next_offset,
        )
    };
    let peers = users
        .into_iter()
        .map(|u| Peer::User(User::from_raw(client, u)))
        .chain(chats.into_iter().map(|v| Peer::from_raw(client, v)))
        .filter_map(|p| Some((p.id().bot_api_dialog_id()?, p)))
        .collect::<HashMap<_, _>>();
    let rows = entries
        .into_iter()
        .filter_map(|(id, date, reaction, kind)| {
            let peer = peers.get(&id)?.clone();
            let title = avatars::peer_title(&peer)?;
            Some(Row {
                peer,
                id,
                title,
                date,
                reaction,
                kind,
            })
        })
        .collect();
    Ok(Page {
        rows,
        views,
        reactions,
        next: next.filter(|s| !s.is_empty() && s != &offset),
    })
}
