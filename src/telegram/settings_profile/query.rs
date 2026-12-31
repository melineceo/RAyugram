//! Read-only requests have the lifetime of the open editor. Dropping its receiver
//! cancels stale checks on a keystroke, a dialog close or a change of account.
use super::*;
use tl::{enums as e, functions as f};
use tokio::sync::oneshot;

#[derive(Clone, Debug, PartialEq)]
pub enum Availability {
    Free,
    Taken,
    Invalid,
    ForSale,
}
type Tx<T> = oneshot::Sender<Result<T, String>>;

#[derive(Debug)]
pub enum Query {
    Channels(Tx<Vec<ChannelChoice>>),
    Username {
        username: String,
        reply: Tx<Availability>,
    },
}

impl Query {
    pub(in crate::telegram) async fn run(self, client: &Client) {
        match self {
            Self::Channels(mut reply) => tokio::select! {
                biased;
                _=reply.closed()=>(),
                result=channels(client)=>{let _=reply.send(result);}
            },
            Self::Username {
                username,
                mut reply,
            } => tokio::select! {
                biased;
                _=reply.closed()=>(),
                result=check(client,&username)=>{let _=reply.send(result);}
            },
        }
    }
}

async fn check(client: &Client, username: &str) -> Result<Availability, String> {
    let name = normalized_username(username);
    if name.is_empty() || validate_username(name).is_err() {
        return Ok(Availability::Invalid);
    }
    let request = f::account::CheckUsername {
        username: name.into(),
    };
    match client.invoke(&request).await {
        Ok(true) => Ok(Availability::Free),
        Ok(false) => Ok(Availability::Taken),
        Err(grammers_mtsender::InvocationError::Rpc(ref err))
            if err.name == "USERNAME_OCCUPIED" =>
        {
            Ok(Availability::Taken)
        }
        Err(grammers_mtsender::InvocationError::Rpc(ref err)) if err.name == "USERNAME_INVALID" => {
            Ok(Availability::Invalid)
        }
        Err(grammers_mtsender::InvocationError::Rpc(ref err))
            if err.name == "USERNAME_PURCHASE_AVAILABLE" =>
        {
            Ok(Availability::ForSale)
        }
        Err(e) => Err(super::super::rpc_error(&e)),
    }
}

async fn channels(client: &Client) -> Result<Vec<ChannelChoice>, String> {
    let mut seen = std::collections::HashSet::new();
    let result = client
        .invoke(&f::channels::GetAdminedPublicChannels {
            by_location: false,
            check_limit: false,
            for_personal: true,
            for_community_peer: false,
        })
        .await
        .map_err(|e| super::super::rpc_error(&e))?;
    let chats = match result {
        e::messages::Chats::Chats(result) => result.chats,
        e::messages::Chats::Slice(result) => result.chats,
    };
    let channels = chats
        .into_iter()
        .filter_map(|chat| match chat {
            e::Chat::Channel(channel) if channel.broadcast && seen.insert(channel.id) => {
                Some(ChannelChoice {
                    access_hash: channel.access_hash?,
                    subscribers: channel.participants_count,
                    channel: PersonalChannel {
                        id: channel.id,
                        title: channel.title,
                    },
                })
            }
            _ => None,
        })
        .collect();
    Ok(channels)
}
