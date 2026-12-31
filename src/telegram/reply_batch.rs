//! ApiWrap::resolveMessageDatas coalesces reads. Keep a separate peer for
//! every chat: grammers verifies that each returned message belongs to it.
use super::{
    Client, Event, EventSender, InvocationError, PeerId, PeerRef, SqliteSession, TelegramMessage,
    connection::recovery::interrupted, convert_message, story_peer,
};
use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};
use tokio::time::Instant;

const COLLECT: Duration = Duration::from_millis(5);
const LIMIT: usize = 100; // Client::get_messages_by_id

#[derive(Default)]
pub(super) struct Queue {
    queued: HashMap<i64, BTreeSet<i32>>,
    deadline: Option<Instant>,
}

impl Queue {
    pub(super) fn push(&mut self, chat: i64, id: i32) {
        self.queued.entry(chat).or_default().insert(id);
        self.deadline
            .get_or_insert_with(|| Instant::now() + COLLECT);
    }

    // Other worker commands and live events remain responsive. Neither a
    // second preview nor cancellation of this select arm extends the window.
    pub(super) async fn ready(&self) {
        match self.deadline {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending::<()>().await,
        }
    }

    pub(super) fn take(&mut self) -> impl Iterator<Item = (i64, Vec<i32>)> + use<> {
        self.deadline = None;
        std::mem::take(&mut self.queued)
            .into_iter()
            .map(|(chat, ids)| (chat, ids.into_iter().collect()))
    }
}

// A transport interruption and a transient server response leave the preview
// pending. Never shorten Telegram's own wait (mtp_instance.cpp).
fn retry_after(error: &InvocationError) -> Option<Duration> {
    match error {
        InvocationError::Rpc(rpc)
            if matches!(rpc.name.as_str(), "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT") =>
        {
            Some(
                Duration::from_secs(u64::from(rpc.value.unwrap_or(5).max(1)))
                    + Duration::from_millis(10),
            )
        }
        InvocationError::Rpc(rpc) if rpc.code >= 500 || rpc.code < 0 => Some(Duration::ZERO),
        e if interrupted(e) => Some(Duration::ZERO),
        _ => None,
    }
}

fn pending(chat_id: i64, message_id: i32, retry_after: Duration) -> Event {
    Event::ReplyInterrupted {
        chat_id,
        message_id,
        retry_after,
    }
}

fn result(chat_id: i64, message_id: i32, message: Option<TelegramMessage>) -> Event {
    let preview = message.map(|message| crate::model::ReplyPreview {
        message: convert_message(&message),
    });
    Event::ReplyLoaded {
        chat_id,
        message_id,
        preview,
    }
}

pub(super) async fn load(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    chat: i64,
    ids: &[i32],
    events: &EventSender,
) {
    let Ok(peer) = story_peer(session, cached, chat).await else {
        // A valid peer can still be on its way from the first dialog page.
        let waiting = PeerId::from_bot_api_dialog_id(chat).is_some();
        for &id in ids {
            events.send(if waiting {
                pending(chat, id, Duration::ZERO)
            } else {
                result(chat, id, None)
            });
        }
        return;
    };
    fetch(
        chat,
        ids,
        |part| client.get_messages_by_id(peer, part),
        |e| events.send(e),
    )
    .await;
}

async fn fetch<'ids, F: Future<Output = Result<Vec<Option<TelegramMessage>>, InvocationError>>>(
    chat: i64,
    ids: &'ids [i32],
    mut get: impl FnMut(&'ids [i32]) -> F,
    mut emit: impl FnMut(Event) -> bool,
) {
    let mut rest = ids;
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at(rest.len().min(LIMIT));
        match get(chunk).await {
            Ok(rows) => {
                // grammers preserves the input order, including missing rows.
                let mut iter = rows.into_iter();
                for &id in chunk {
                    let event = match iter.next() {
                        Some(row) => result(chat, id, row),
                        None => pending(chat, id, Duration::ZERO),
                    };
                    if !emit(event) {
                        return;
                    }
                }
            }
            Err(e) => {
                if let Some(delay) = retry_after(&e) {
                    // No further chunks while Telegram asks us to wait.
                    for &id in rest {
                        if !emit(pending(chat, id, delay)) {
                            return;
                        }
                    }
                    return;
                }
                for &id in chunk {
                    if !emit(result(chat, id, None)) {
                        return;
                    }
                }
            }
        }
        rest = tail;
    }
}

#[cfg(test)]
mod tests;
