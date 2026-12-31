//! Website logins use distinct authorization hashes, unrelated to device sessions.
use crate::telegram::rpc_error;
use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_session::types::PeerRef;
use grammers_tl_types::{enums as e, functions as f, types::WebAuthorization};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Load,
    Disconnect { hash: i64, bot: i64, block: bool },
    DisconnectAll,
}

#[derive(Debug, Clone)]
pub struct Login {
    pub entry: WebAuthorization,
    pub name: String,
    pub peer: Option<PeerRef>,
}
#[derive(Debug, Clone)]
pub struct List {
    pub logins: Vec<Login>,
    pub block_error: Option<String>,
}

async fn load(client: &Client) -> Result<List, String> {
    let e::account::WebAuthorizations::Authorizations(data) = client
        .invoke(&f::account::GetWebAuthorizations {})
        .await
        .map_err(|e| rpc_error(&e))?;
    let peers = data
        .users
        .into_iter()
        .filter_map(|user| {
            let bot = Peer::User(User::from_raw(client, user));
            Some((bot.id().bot_api_dialog_id()?, bot))
        })
        .collect::<std::collections::HashMap<_, _>>();
    let mut logins = Vec::with_capacity(data.authorizations.len());
    for e::WebAuthorization::Authorization(entry) in data.authorizations {
        let peer = peers.get(&entry.bot_id);
        let name = peer
            .and_then(Peer::name)
            .filter(|name| !name.is_empty())
            .unwrap_or("Удалённый аккаунт")
            .to_owned();
        let peer = match peer {
            Some(peer) => peer.to_ref().await.ok().flatten(),
            None => None,
        };
        logins.push(Login { entry, name, peer });
    }
    logins.sort_by_key(|login| {
        std::cmp::Reverse(if login.entry.date_active == 0 {
            login.entry.date_created
        } else {
            login.entry.date_active
        })
    });
    Ok(List {
        logins,
        block_error: None,
    })
}

fn select(logins: &[Login], hash: i64, bot: i64, block: bool) -> Result<Option<PeerRef>, String> {
    let login = logins
        .iter()
        .find(|s| hash != 0 && s.entry.hash == hash && s.entry.bot_id == bot)
        .ok_or("Сайт уже отключён или данные входа изменились.")?;
    if block {
        Ok(Some(login.peer.ok_or("Не удалось получить данные бота.")?))
    } else {
        Ok(None)
    }
}

pub async fn run(client: &Client, action: Action) -> Result<List, String> {
    let (reset, block) = match action {
        Action::Load => return load(client).await,
        Action::DisconnectAll => (
            client.invoke(&f::account::ResetWebAuthorizations {}).await,
            None,
        ),
        Action::Disconnect { hash, bot, block } => {
            let reference = select(&load(client).await?.logins, hash, bot, block)?;
            (
                client
                    .invoke(&f::account::ResetWebAuthorization { hash })
                    .await,
                reference,
            )
        }
    };
    if !reset.map_err(|e| rpc_error(&e))? {
        return Err("Telegram не подтвердил отключение сайта.".into());
    }
    let error = if let Some(peer) = block {
        match client
            .invoke(&f::contacts::Block {
                my_stories_from: false,
                id: peer.into(),
            })
            .await
        {
            Ok(true) => None,
            Ok(false) => Some("Telegram не подтвердил блокировку бота.".to_owned()),
            Err(error) => Some(rpc_error(&error)),
        }
    } else {
        None
    };
    let mut list = load(client)
        .await
        .map_err(|e| format!("Сайт отключён. Не удалось обновить список: {e}"))?;
    list.block_error =
        error.map(|e| format!("Сайт отключён, но не удалось заблокировать бота. {e}"));
    Ok(list)
}

#[test]
fn web_authorizations_must_match_the_selected_login() {
    let entries = [Login {
        entry: WebAuthorization {
            hash: 18,
            bot_id: 91,
            domain: "example.org".into(),
            browser: "".into(),
            platform: "".into(),
            date_created: 0,
            date_active: 0,
            ip: "".into(),
            region: "".into(),
        },
        name: "Test".into(),
        peer: None,
    }];
    assert!(select(&entries, 18, 91, false).unwrap().is_none());
    assert!(select(&entries, 18, 91, true).is_err());
    assert!(select(&entries, 18, 19, false).is_err());
    assert!(select(&entries, 0, 91, false).is_err());
    assert!(select(&[], 18, 91, false).is_err());
}
