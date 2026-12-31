//! Window::MessagesToUnpin / Window::UnpinMessages. A selection must never
//! become UnpinAllMessages, even when every visible pin was selected.
use super::{Client, Page, PeerRef, Reply, Result, e};
use crate::telegram::{message_actions, rpc_error};
use std::collections::BTreeSet;

fn valid(ids: &[i32]) -> bool {
    (1..=100).contains(&ids.len()) && ids[0] > 0 && ids.windows(2).all(|w| w[0] < w[1])
}

pub(super) async fn send(
    client: &Client,
    peer: PeerRef,
    account: i64,
    ids: Vec<i32>,
    current: impl Fn() -> bool,
) -> Result<Reply> {
    anyhow::ensure!(
        account > 0 && current() && valid(&ids),
        "Список закреплённых сообщений изменился"
    );
    if peer.id.bot_api_dialog_id() != Some(account) {
        let Page::Details(d) = super::super::details(client, peer).await?.page else {
            anyhow::bail!("Не удалось проверить права")
        };
        anyhow::ensure!(
            d.private_pin || d.rights.is_some_and(|r| r.pin_messages),
            "Недостаточно прав для открепления сообщений"
        );
    }
    anyhow::ensure!(current(), "Сеанс изменился");
    let live = client
        .get_messages_by_id(peer, &ids)
        .await?
        .into_iter()
        .flatten()
        .filter(|m| {
            m.peer_id() == peer.id && m.pinned() && matches!(&m.raw, e::Message::Message(_))
        })
        .map(|m| m.id())
        .collect();
    Ok(apply(&ids, &live, current, |id| async move {
        message_actions::set_pinned(client, peer, id, false)
            .await
            .map_err(|e| rpc_error(&e))
    })
    .await)
}

// Wait for each acknowledgement and surface partial success. Replaying a
// failed batch could unpin a post another administrator just pinned again.
async fn apply<F, Fut>(
    ids: &[i32],
    live: &BTreeSet<i32>,
    current: impl Fn() -> bool,
    mut update: F,
) -> Reply
where
    F: FnMut(i32) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let mut done = Vec::new();
    let mut error = None;
    for &id in ids {
        if !current() {
            break;
        }
        if live.contains(&id)
            && let Err(reason) = update(id).await
        {
            error = Some(reason);
            break;
        }
        // This id is now absent from the server's pinned set, including
        // messages already unpinned by another administrator.
        done.push(id);
    }
    Reply::Unpinned { ids: done, error }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, future::ready};
    #[test]
    fn reject_invalid_duplicate_and_unbounded_selections() {
        assert!(!valid(&[]) && !valid(&[0]) && !valid(&[-1, 1]));
        assert!(!valid(&[1, 1]) && !valid(&[7, 1]));
        assert!(valid(&(1..=100).collect::<Vec<_>>()));
        assert!(!valid(&(1..=101).collect::<Vec<_>>()));
    }
    #[tokio::test]
    async fn skip_unselected_and_stale_pins_and_stop_on_error() {
        let mut sent = vec![];
        let result = apply(
            &[1, 2, 5, 7],
            &[1, 3, 5, 7, 9].into(),
            || true,
            |id| {
                sent.push(id);
                ready(if id == 5 {
                    Err("lost permission".into())
                } else {
                    Ok(())
                })
            },
        )
        .await;
        assert_eq!(sent, [1, 5]);
        assert!(
            matches!(result,Reply::Unpinned{ids,error:Some(e)} if ids==[1,2] && e=="lost permission")
        );
    }
    #[tokio::test]
    async fn switching_sessions_aborts_the_remaining_requests() {
        let active = Cell::new(true);
        let result = apply(
            &[1, 2, 3],
            &[1, 2, 3].into(),
            || active.get(),
            |id| {
                assert_eq!(id, 1);
                active.set(false);
                ready(Ok(()))
            },
        )
        .await;
        assert!(matches!(result,Reply::Unpinned{ids,error:None} if ids==[1]));
    }
}
