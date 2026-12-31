//! A single requested channel can include associated chats (notably the
//! parent of a channel inbox). grammers 0.12 asserts a singleton result
//! for GetChannels and GetChats. Match on the typed peer ID instead.
use grammers_client::{Client, peer::Peer};
use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use grammers_tl_types::{enums as e, functions as f};

fn matching_chat(response: e::messages::Chats, id: PeerId) -> Result<e::Chat, InvocationError> {
    let chats = match response {
        e::messages::Chats::Chats(page) => page.chats,
        e::messages::Chats::Slice(page) => page.chats,
    };
    chats
        .into_iter()
        .find(|chat| PeerRef::from(chat).id == id)
        .ok_or(InvocationError::Dropped(
            "response did not contain peer matching the input id",
        ))
}

pub(super) async fn peer(client: &Client, target: PeerRef) -> Result<Peer, InvocationError> {
    // InputUserSelf is a sentinel. resolve_peer looks up the response by
    // the requested key, but GetUsers returns our actual numeric user ID.
    if target.id == PeerId::self_user() {
        return client.get_me().await.map(Peer::User);
    }
    let response = match target.id.kind() {
        PeerKind::User => return client.resolve_peer(target).await,
        PeerKind::Chat => {
            client
                .invoke(&f::messages::GetChats {
                    id: vec![target.into()],
                })
                .await?
        }
        PeerKind::Channel => {
            client
                .invoke(&f::channels::GetChannels {
                    id: vec![target.into()],
                })
                .await?
        }
    };
    matching_chat(response, target.id).map(|chat| Peer::from_raw(client, chat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::types as t;

    fn channel(id: i64, inbox: bool) -> e::Chat {
        let mut c = super::super::channel_tools::rights_tests::channel();
        c.id = id;
        c.broadcast = !inbox;
        c.megagroup = inbox;
        c.monoforum = inbox;
        c.linked_monoforum_id = Some(if inbox { 12 } else { 23 });
        e::Chat::Channel(c)
    }

    #[test]
    fn inbox_and_broadcast_can_arrive_in_either_order() {
        let inbox = channel(23, true);
        let parent = channel(12, false);
        for chats in [
            vec![inbox.clone(), parent.clone()],
            vec![parent.clone(), inbox.clone()],
        ] {
            let full = t::messages::Chats {
                chats: chats.clone(),
            };
            assert_eq!(
                matching_chat(full.into(), PeerId::channel(23).unwrap()).unwrap(),
                inbox
            );
            let slice = t::messages::ChatsSlice { count: 2, chats };
            assert_eq!(
                matching_chat(slice.into(), PeerId::channel(12).unwrap()).unwrap(),
                parent
            );
        }
    }

    #[test]
    fn no_fallback_to_another_peer_with_the_same_bare_id() {
        let group = e::Chat::Empty(t::ChatEmpty { id: 12 });
        let full = t::messages::Chats {
            chats: vec![group.clone(), channel(23, true)],
        };
        assert_eq!(
            matching_chat(full.clone().into(), PeerId::chat(12).unwrap()).unwrap(),
            group
        );
        assert!(matching_chat(full.into(), PeerId::channel(12).unwrap()).is_err());
        let empty = t::messages::Chats { chats: vec![] };
        assert!(matching_chat(empty.into(), PeerId::channel(23).unwrap()).is_err());
    }
}
