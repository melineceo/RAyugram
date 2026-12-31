use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use grammers_client::{
    Client,
    peer::{Peer, User},
};
use grammers_mtsender::InvocationError;
use grammers_session::{
    Session,
    storages::SqliteSession,
    types::{PeerId, PeerInfo},
};
use grammers_tl_types as tl;
use tokio::task::JoinSet;

use super::{LoadedDialog, TaskOutput, chat_from_peer};

// ApiWrap::requestMoreDialogs uses the same page sizes in both lists.
const FIRST_PAGE: i32 = 20;
const NEXT_PAGE: i32 = 500;

pub fn spawn_archive(
    tasks: &mut JoinSet<TaskOutput>,
    client: Client,
    session: Arc<SqliteSession>,
    generation: u64,
) {
    tasks.spawn(async move {
        let result = load_archive(&client, &session).await;
        TaskOutput::Archive { generation, result }
    });
}

const ARCHIVE_FOLDER_ID: i32 = 1;

pub(super) type DialogCursor = (i32, i32, tl::enums::InputPeer);
pub(super) type DialogPage = (Vec<LoadedDialog>, Option<DialogCursor>);

async fn load_archive(
    client: &Client,
    session: &SqliteSession,
) -> Result<Vec<LoadedDialog>, InvocationError> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut cursor = None;
    loop {
        let (page, next) = load_page(client, session, ARCHIVE_FOLDER_ID, cursor.as_ref()).await?;
        all.extend(page.into_iter().filter(|d| seen.insert(d.id)));
        if next.is_none() {
            break;
        }
        cursor = next;
    }
    Ok(all)
}

pub(super) async fn load_page(
    client: &Client,
    session: &SqliteSession,
    folder_id: i32,
    cursor: Option<&DialogCursor>,
) -> Result<DialogPage, InvocationError> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut pins = HashMap::new();
    let request = page_request(folder_id, cursor);
    let (response, pinned) = if cursor.is_none() {
        let (response, pinned) = tokio::try_join!(
            client.invoke(&request),
            super::pinned_dialogs(client, folder_id),
        )?;
        (response, Some(pinned))
    } else {
        (client.invoke(&request).await?, None)
    };
    // A dialog response describes the current tail, not the last update this
    // client processed. Preserve existing checkpoints for gap recovery.
    let mut known_updates = session
        .updates_state()
        .await
        .map_err(session_error)?
        .channels
        .into_iter()
        .map(|channel| channel.id)
        .collect::<HashSet<_>>();
    if let Some(pinned) = pinned {
        pins = super::pinned_order_from_dialogs(&pinned.dialogs);
        append_dialogs(
            client,
            session,
            folder_id,
            pinned.dialogs,
            &pinned.messages,
            pinned.users,
            pinned.chats,
            &pins,
            &mut result,
            &mut seen,
            &mut known_updates,
        )
        .await?;
    }
    let (dialogs, messages, users, chats, sliced) = match response {
        tl::enums::messages::Dialogs::Dialogs(d) => {
            (d.dialogs, d.messages, d.users, d.chats, false)
        }
        tl::enums::messages::Dialogs::Slice(d) => (d.dialogs, d.messages, d.users, d.chats, true),
        tl::enums::messages::Dialogs::NotModified(_) => {
            return Err(InvocationError::Dropped(
                "unexpected unchanged dialogs with empty hash",
            ));
        }
    };
    let next = append_dialogs(
        client,
        session,
        folder_id,
        dialogs,
        &messages,
        users,
        chats,
        &pins,
        &mut result,
        &mut seen,
        &mut known_updates,
    )
    .await?;
    let next = next.filter(|next| sliced && cursor != Some(next));
    Ok((result, next))
}
fn page_request(
    folder_id: i32,
    cursor: Option<&DialogCursor>,
) -> tl::functions::messages::GetDialogs {
    let (offset_date, offset_id, offset_peer) =
        cursor
            .cloned()
            .unwrap_or((0, 0, tl::enums::InputPeer::Empty));
    tl::functions::messages::GetDialogs {
        exclude_pinned: true,
        folder_id: Some(folder_id),
        offset_date,
        offset_id,
        offset_peer,
        limit: if offset_date == 0 {
            FIRST_PAGE
        } else {
            NEXT_PAGE
        },
        hash: 0,
    }
}

#[cfg(test)]
#[test]
fn dialog_pages_keep_folder_and_all_three_offsets_on_retry() {
    let first = page_request(0, None);
    assert_eq!(first.limit, 20);
    assert_eq!(page_request(1, None).limit, first.limit);
    assert_eq!(first.folder_id, Some(0));
    assert!(first.exclude_pinned);
    let peer = tl::enums::InputPeer::Chat(tl::types::InputPeerChat { chat_id: 123 });
    let cursor = (555, 42, peer);
    let next = page_request(1, Some(&cursor));
    assert_eq!(next, page_request(1, Some(&cursor)));
    assert_eq!(next.limit, 500);
    assert_eq!(page_request(0, Some(&cursor)).limit, next.limit);
    assert_eq!(next.folder_id, Some(1));
    assert_eq!((next.offset_date, next.offset_id, next.offset_peer), cursor);
}
#[allow(clippy::too_many_arguments)]
async fn append_dialogs(
    client: &Client,
    session: &SqliteSession,
    folder_id: i32,
    dialogs: Vec<tl::enums::Dialog>,
    messages: &[tl::enums::Message],
    users: Vec<tl::enums::User>,
    chats: Vec<tl::enums::Chat>,
    pins: &HashMap<i64, usize>,
    result: &mut Vec<LoadedDialog>,
    seen: &mut HashSet<i64>,
    known_updates: &mut HashSet<i64>,
) -> std::result::Result<Option<DialogCursor>, InvocationError> {
    let mut peers_by_id = HashMap::new();
    for user in users {
        let peer = Peer::User(User::from_raw(client, user));
        peers_by_id.insert(peer.id(), peer);
    }
    // Keep the membership flags before grammers normalizes forbidden channels.
    // getDialogs and getPeerDialogs must agree on History::shouldBeInChatList.
    let mut presence = HashMap::with_capacity(chats.len());
    for chat in chats {
        let state = super::filters::DialogPresence::for_chat(&chat);
        let peer = Peer::from_raw(client, chat);
        presence.insert(peer.id(), state);
        peers_by_id.insert(peer.id(), peer);
    }

    let mut page_cursor = None;
    // Numeric message ids are not unique across channels. Index the page
    // once by both keys rather than scanning it again for every dialog.
    let summaries = messages
        .iter()
        .filter_map(|m| message_key(m).map(|key| (key, m)))
        .collect::<HashMap<_, _>>();
    let mut new_peers = Vec::with_capacity(dialogs.len());
    for dialog in dialogs {
        let tl::enums::Dialog::Dialog(raw) = dialog else {
            continue;
        };
        let peer_id = PeerId::from(raw.peer.clone());
        let id = peer_id.bot_api_dialog_id().unwrap_or_default();
        let Some(peer) = peers_by_id.get(&peer_id).cloned() else {
            continue;
        };
        let Some(reference) = peer.to_ref().await.map_err(InvocationError::Session)? else {
            continue;
        };
        if let tl::enums::Peer::Channel(channel) = &raw.peer
            && let Some(pts) = raw.pts
            && known_updates.insert(channel.channel_id)
        {
            session
                .set_update_state(grammers_session::types::UpdateState::Channel {
                    id: channel.channel_id,
                    pts,
                })
                .await
                .map_err(session_error)?;
        }
        let mut chat = chat_from_peer(&peer, &tl::enums::Dialog::Dialog(raw.clone()));
        if let Some(message) = summaries.get(&(peer_id, chat.top_message)) {
            super::set_dialog_preview(&mut chat, message, |id| peers_by_id.get(&id));
        }
        advance_offset(
            &mut page_cursor,
            chat.timestamp as i32,
            raw.top_message,
            reference.into(),
        );
        // Advance the cursor even past a non-list entry at the end of a page.
        let status = presence.get(&peer_id).copied().unwrap_or_default();
        if !status.visible(raw.pinned || pins.contains_key(&id), raw.top_message)
            || raw.folder_id.is_some_and(|folder| folder != folder_id)
            || !seen.insert(id)
        {
            continue;
        }
        new_peers.push(PeerInfo::from(&peer));
        chat.pin_order = pins
            .get(&id)
            .copied()
            .or_else(|| chat.pinned.then_some(result.len()));
        let mut filter = super::filter_from_peer(&peer, &tl::enums::Dialog::Dialog(raw), id);
        filter.folder_id = Some(folder_id);
        result.push(LoadedDialog {
            id,
            reference,
            chat,
            filter,
            peer: Some(peer),
        });
    }
    session
        .cache_peers(new_peers)
        .await
        .map_err(session_error)?;
    Ok(page_cursor)
}

fn session_error(error: impl std::error::Error + Send + Sync + 'static) -> InvocationError {
    InvocationError::Session(Box::new(error))
}

// ApiWrap::updateDialogsOffset always uses the final peer/id pair. If a
// deleted or unavailable message has no date, keep the last known date.
fn advance_offset(
    cursor: &mut Option<DialogCursor>,
    date: i32,
    id: i32,
    peer: tl::enums::InputPeer,
) {
    if id > 0 {
        let date = if date > 0 {
            date
        } else {
            cursor.as_ref().map_or(0, |c| c.0)
        };
        if date > 0 {
            *cursor = Some((date, id, peer));
        }
    }
}

#[test]
fn dialog_pages_missing_tail_date_uses_last_peer_but_does_not_restart() {
    let a = tl::enums::InputPeer::Chat(tl::types::InputPeerChat { chat_id: 31 });
    let b = tl::enums::InputPeer::Chat(tl::types::InputPeerChat { chat_id: 44 });
    let mut cursor = None;
    advance_offset(&mut cursor, 0, 21, a.clone());
    assert!(cursor.is_none());
    advance_offset(&mut cursor, 500, 24, a.clone());
    advance_offset(&mut cursor, 0, 25, b.clone());
    advance_offset(&mut cursor, 490, 0, a);
    assert_eq!(cursor, Some((500, 25, b)));
}

fn message_key(message: &tl::enums::Message) -> Option<(PeerId, i32)> {
    match message {
        tl::enums::Message::Message(m) => Some((PeerId::from(m.peer_id.clone()), m.id)),
        tl::enums::Message::Service(m) => Some((PeerId::from(m.peer_id.clone()), m.id)),
        tl::enums::Message::Empty(_) => None,
    }
}

pub(super) fn raw_summary(
    chat: &mut crate::model::Chat,
    messages: &[tl::enums::Message],
    peer_id: PeerId,
    peers: &HashMap<PeerId, Peer>,
) {
    if let Some(message) = messages
        .iter()
        .find(|m| message_key(m) == Some((peer_id, chat.top_message)))
    {
        super::set_dialog_preview(chat, message, |id| peers.get(&id));
    }
}
