#![allow(dead_code)]

pub(crate) mod tags;
use grammers_client::Client;
use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use crate::reactions::model::{
    ReactionCount, ReactionId, ReactionsUpdate, RecentReaction, TopReactor,
};

pub(crate) struct ReactionBatch {
    pub updates: Vec<tl::types::UpdateMessageReactions>,
    pub users: Vec<tl::enums::User>,
    pub chats: Vec<tl::enums::Chat>,
}

impl ReactionBatch {
    pub fn from_rpc(result: tl::enums::Updates) -> Option<Self> {
        use tl::enums::Updates;
        let (updates, users, chats) = match result {
            Updates::Updates(data) => (data.updates, data.users, data.chats),
            Updates::Combined(data) => (data.updates, data.users, data.chats),
            Updates::UpdateShort(data) => (vec![data.update], Vec::new(), Vec::new()),
            _ => return None,
        };
        Some(Self {
            updates: updates.into_iter().filter_map(|update| match update {
                tl::enums::Update::MessageReactions(data) => Some(data),
                _ => None,
            }).collect(),
            users,
            chats,
        })
    }
}

pub fn reaction_from_tl(reaction: &tl::enums::Reaction) -> Option<ReactionId> {
    match reaction {
        tl::enums::Reaction::Empty => None,
        tl::enums::Reaction::Emoji(data) if data.emoticon.is_empty() => None,
        tl::enums::Reaction::Emoji(data) => Some(ReactionId::Emoji(data.emoticon.clone())),
        tl::enums::Reaction::CustomEmoji(data) => Some(ReactionId::CustomEmoji(data.document_id)),
        tl::enums::Reaction::Paid => Some(ReactionId::Paid),
    }
}

pub fn reaction_to_tl(reaction: &ReactionId) -> tl::enums::Reaction {
    match reaction {
        ReactionId::Emoji(emoticon) => tl::types::ReactionEmoji {
            emoticon: emoticon.clone(),
        }
        .into(),
        ReactionId::CustomEmoji(document_id) => tl::types::ReactionCustomEmoji {
            document_id: *document_id,
        }
        .into(),
        ReactionId::Paid => tl::enums::Reaction::Paid,
    }
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub ordered: Vec<ReactionId>,
    pub active: Vec<ReactionId>,
    // The selector uses select_animation (and its sticker alt for search).
    // Keep only file references here. Visible cells share the sticker cache.
    pub animations: std::collections::HashMap<ReactionId,super::stickers::Item>,
}

pub async fn catalog(client: &Client) -> Result<Catalog, InvocationError> {
    use tl::{enums as e, functions::messages as f};
    let top = f::GetTopReactions { limit: 14, hash: 0 };
    let recent = f::GetRecentReactions { limit: 40, hash: 0 };
    let available = f::GetAvailableReactions { hash: 0 };
    let (top, recent, available) = tokio::join!(
        client.invoke(&top),
        client.invoke(&recent),
        client.invoke(&available),
    );
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for page in [top, recent] {
        if let Ok(e::messages::Reactions::Reactions(page)) = page {
            for reaction in page.reactions.iter().filter_map(reaction_from_tl) {
                if reaction != ReactionId::Paid && seen.insert(reaction.clone()) {
                    result.push(reaction);
                }
            }
        }
    }
    let mut active = Vec::new();
    let mut animations = std::collections::HashMap::new();
    if let e::messages::AvailableReactions::Reactions(page) = available? {
        for e::AvailableReaction::Reaction(reaction) in page.reactions {
            let id = ReactionId::Emoji(reaction.reaction.clone());
            // LookupTemporary searches every known reaction, including inactive
            // ones still attached to old posts. Only active ones can be picked.
            if let Some(mut item) = super::stickers::Item::from_raw(reaction.select_animation) {
                if item.emoji.is_empty() {
                    item.emoji = reaction.reaction;
                }
                animations.insert(id.clone(), item);
            }
            if !reaction.inactive {
                active.push(id.clone());
                if seen.insert(id.clone()) { result.push(id); }
            }
        }
    }
    Ok(Catalog { ordered: result, active, animations })
}

pub fn update_from_tl(data: &tl::types::MessageReactions) -> ReactionsUpdate {
    let counts = data
        .results
        .iter()
        .filter_map(|entry| {
            let tl::enums::ReactionCount::Count(data) = entry;
            let id = reaction_from_tl(&data.reaction)?;
            let count = u32::try_from(data.count).ok()?;
            Some(ReactionCount {
                id,
                count,
                my: data.chosen_order.is_some(),
                chosen_order: data.chosen_order,
            })
        })
        .collect();
    let recent = data
        .recent_reactions
        .iter()
        .flatten()
        .filter_map(|entry| {
            let tl::enums::MessagePeerReaction::Reaction(data) = entry;
            let id = reaction_from_tl(&data.reaction)?;
            Some((
                id,
                RecentReaction {
                    peer_id: peer_key(&data.peer_id),
                    date: data.date,
                    big: data.big,
                    unread: data.unread,
                    my: data.my,
                },
            ))
        })
        .collect();
    let top_reactors = data
        .top_reactors
        .iter()
        .flatten()
        .filter_map(|entry| {
            let tl::enums::MessageReactor::Reactor(data) = entry;
            Some(TopReactor {
                peer_id: data.peer_id.as_ref().map(peer_key),
                count: u32::try_from(data.count).ok()?,
                top: data.top,
                my: data.my,
                anonymous: data.anonymous,
            })
        })
        .collect();
    ReactionsUpdate {
        counts,
        recent,
        top_reactors,
        can_see_list: data.can_see_list,
        reactions_as_tags: data.reactions_as_tags,
        min: data.min,
    }
}

pub async fn send_reaction(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    chosen: &[ReactionId],
    big: bool,
    add_to_recent: bool,
) -> Result<tl::enums::Updates, InvocationError> {
    let reaction = chosen
        .iter()
        .filter(|reaction| !matches!(reaction, ReactionId::Paid))
        .map(reaction_to_tl)
        .collect::<Vec<_>>();
    let reaction = (!reaction.is_empty()).then_some(reaction);
    client
        .invoke(&tl::functions::messages::SendReaction {
            big,
            add_to_recent,
            peer: peer.into(),
            msg_id: message_id,
            reaction,
        })
        .await
}

pub async fn list_reactions(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    reaction: Option<ReactionId>,
    offset: Option<String>,
    limit: i32,
) -> Result<tl::enums::messages::MessageReactionsList, InvocationError> {
    client
        .invoke(&tl::functions::messages::GetMessageReactionsList {
            peer: peer.into(),
            id: message_id,
            reaction: reaction.as_ref().map(reaction_to_tl),
            offset,
            limit,
        })
        .await
}

pub async fn get_messages_reactions(
    client: &Client,
    peer: PeerRef,
    message_ids: Vec<i32>,
) -> Result<tl::enums::Updates, InvocationError> {
    client
        .invoke(&tl::functions::messages::GetMessagesReactions {
            peer: peer.into(),
            id: message_ids,
        })
        .await
}

pub async fn read_reactions(
    client: &Client,
    peer: PeerRef,
    top_message_id: Option<i32>,
    saved_peer: Option<PeerRef>,
) -> Result<tl::enums::messages::AffectedHistory, InvocationError> {
    client
        .invoke(&tl::functions::messages::ReadReactions {
            peer: peer.into(),
            top_msg_id: top_message_id,
            saved_peer_id: saved_peer.map(Into::into),
        })
        .await
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionListPage {
    pub count: i32,
    pub reactions: Vec<(ReactionId, RecentReaction)>,
    pub next_offset: Option<String>,
}

pub fn reaction_list_page_from_tl(
    result: tl::enums::messages::MessageReactionsList,
) -> ReactionListPage {
    match result {
        tl::enums::messages::MessageReactionsList::List(data) => ReactionListPage {
            count: data.count,
            reactions: data
                .reactions
                .iter()
                .filter_map(|entry| {
                    let tl::enums::MessagePeerReaction::Reaction(data) = entry;
                    let id = reaction_from_tl(&data.reaction)?;
                    Some((
                        id,
                        RecentReaction {
                            peer_id: peer_key(&data.peer_id),
                            date: data.date,
                            big: data.big,
                            unread: data.unread,
                            my: data.my,
                        },
                    ))
                })
                .collect(),
            next_offset: data.next_offset,
        },
    }
}

fn peer_key(peer: &tl::enums::Peer) -> i64 {
    PeerId::from(peer.clone())
        .bot_api_dialog_id()
        .unwrap_or_default()
}
