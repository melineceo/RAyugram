use super::*;
use crate::telegram::peer_info;
use std::io;

fn disconnected() -> anyhow::Error {
    InvocationError::Io(io::ErrorKind::ConnectionAborted.into()).into()
}

#[test]
fn transport_retries_back_off_but_rpc_and_session_errors_do_not_restart() {
    let mut timer = Recovery::default();
    for seconds in [1, 2, 4, 8, 16, 32, 64, 64, 64] {
        assert_eq!(
            timer.delay(&disconnected()),
            Some(Duration::from_secs(seconds))
        );
    }
    let flood = InvocationError::Rpc(grammers_mtsender::RpcError {
        code: 420,
        name: "FLOOD_WAIT".into(),
        value: Some(130),
        caused_by: None,
    });
    assert_eq!(timer.delay(&flood.into()), None);
    assert_eq!(timer.delay(&InvocationError::InvalidDc.into()), None);
    assert_eq!(timer.delay(&anyhow::anyhow!("session error")), None);
}

fn events() -> (EventSender, mpsc::Receiver<Event>) {
    let (sender, receive) = mpsc::channel(4);
    (
        EventSender {
            sender,
            context: Default::default(),
        },
        receive,
    )
}

#[tokio::test]
async fn offline_profile_and_overview_get_errors_on_their_own_tokens() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (events, mut replies) = events();
    tx.send(Command::PeerInfo {
        account: 12,
        chat: -66,
        token: 10,
    })
    .unwrap();
    tx.send(Command::PeerProfilePage {
        account: 12,
        chat: -66,
        token: 11,
        request: peer_info::Request::Overview {
            stories: true,
            balance: false,
            ton: false,
            dark: true,
        },
    })
    .unwrap();
    tx.send(Command::Shutdown).unwrap();
    let mut timer = Recovery::default();
    assert!(matches!(
        timer.wait(&disconnected(), &mut rx, &events).await,
        Some(ConnectionControl::Shutdown)
    ));
    assert!(matches!(
        replies.try_recv(),
        Ok(Event::PeerInfo {
            account: 12,
            chat: -66,
            token: 10,
            result: Err(_)
        })
    ));
    assert!(matches!(
        replies.try_recv(),
        Ok(Event::PeerProfilePage {
            account: 12,
            chat: -66,
            token: 11,
            result: Err(_)
        })
    ));
    assert!(replies.try_recv().is_err());
}

#[tokio::test]
async fn changed_route_interrupts_backoff_and_elapsed_login_is_retryable() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (events, _) = events();
    let timeout = tokio::time::timeout(Duration::ZERO, std::future::pending::<()>())
        .await
        .unwrap_err();
    let failure = anyhow::Error::from(timeout).context("Тайм-аут подключения к Telegram");
    let mut timer = Recovery::default();
    tx.send(Command::Reconnect {
        settings: Default::default(),
    })
    .unwrap();
    assert!(matches!(
        timer.wait(&failure, &mut rx, &events).await,
        Some(ConnectionControl::Reconnect(_))
    ));
    assert_eq!(timer.failures, 1);
    drop(tx);
    assert!(matches!(
        timer
            .wait(
                &anyhow::anyhow!("invalid local configuration"),
                &mut rx,
                &events
            )
            .await,
        Some(ConnectionControl::Shutdown)
    ));
}

#[tokio::test]
async fn ordinary_profile_read_keeps_the_real_error_and_retries_unattended() {
    let result = peer_info::read_profile(async { Err::<(), _>("CHANNEL_PRIVATE".into()) }).await;
    assert_eq!(result.unwrap_err(), "CHANNEL_PRIVATE");
    let (_tx, mut rx) = mpsc::unbounded_channel();
    let (events, _) = events();
    let mut timer = Recovery::default();
    let error = disconnected();
    assert!(
        tokio::time::timeout(Duration::from_secs(3), timer.wait(&error, &mut rx, &events))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn warm_channel_reads_use_current_session_without_granting_writes() {
    use crate::telegram::{
        PeerInfo, Session, SqliteSession,
        channel_tools::{self as c, Request as R},
        giveaway,
    };
    use grammers_session::types::PeerAuth;
    let id = -1_000_000_000_640i64;
    let db = SqliteSession::open(":memory:").await.unwrap();
    assert!(c::resolve_read_peer(&db, id, &R::Details).await.is_none());
    db.cache_peer(PeerInfo::Channel {
        id: 640,
        auth: Some(PeerAuth::from_hash(123)),
        kind: None,
    })
    .await
    .unwrap();
    assert_eq!(
        c::resolve_read_peer(&db, id, &R::Details)
            .await
            .unwrap()
            .id
            .bot_api_dialog_id(),
        Some(id)
    );
    assert!(
        c::resolve_read_peer(&db, id, &R::Giveaway(giveaway::Request::Info(5)))
            .await
            .is_some()
    );
    for request in [
        R::Giveaway(giveaway::Request::Apply("isolated".into())),
        R::ForumMode(true),
        R::Pins(c::pins::Query::UnpinAll {
            latest: 9,
            count: 2,
        }),
    ] {
        assert!(c::resolve_read_peer(&db, id, &request).await.is_none());
    }
    let second = SqliteSession::open(":memory:").await.unwrap();
    assert!(
        c::resolve_read_peer(&second, id, &R::Details)
            .await
            .is_none()
    );
}

#[tokio::test]
async fn offline_commands_release_views_and_never_replay_writes() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (events, mut replies) = events();
    tx.send(Command::ChannelTools {
        chat: -42,
        token: 17,
        request: crate::telegram::channel_tools::Request::ForumMode(true),
    })
    .unwrap();
    tx.send(Command::HistoryMenu {
        chat: -42,
        token: 18,
        request: crate::telegram::history_menu::Request::Jump,
    })
    .unwrap();
    tx.send(Command::LoadReply {
        chat_id: -42,
        message_id: 22,
    })
    .unwrap();
    tx.send(Command::Reconnect {
        settings: Default::default(),
    })
    .unwrap();
    let mut timer = Recovery::default();
    assert!(matches!(
        timer.wait(&disconnected(), &mut rx, &events).await,
        Some(ConnectionControl::Reconnect(_))
    ));
    assert!(matches!(
        replies.try_recv(),
        Ok(Event::ChannelTools {
            chat: -42,
            token: 17,
            result: Err(_)
        })
    ));
    assert!(matches!(
        replies.try_recv(),
        Ok(Event::HistoryMenu {
            chat: -42,
            token: 18,
            result: Err(_)
        })
    ));
    assert!(matches!(
        replies.try_recv(),
        Ok(Event::ReplyInterrupted {
            chat_id: -42,
            message_id: 22,
            retry_after: Duration::ZERO,
        })
    ));
    assert!(replies.try_recv().is_err());
    assert!(rx.try_recv().is_err());
}
