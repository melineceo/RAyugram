use std::{sync::Arc, time::Duration};

use grammers_mtsender::{InvocationError, SenderPool, UpdatesConfiguration, UpdatesReceiver};

#[path = "../vendor/grammers-mtsender/src/sender/keepalive.rs"]
mod keepalive;
#[path = "live_updates/keepalive_tests.rs"]
mod keepalive_tests;
use grammers_session::{
    Session, storages::MemorySession, types::UpdateState, updates::UpdatesLike,
};
use grammers_tl_types as tl;
use tokio::{
    sync::{mpsc, watch},
    time::timeout,
};

async fn receiver() -> (
    Arc<MemorySession>,
    UpdatesReceiver,
    mpsc::Sender<UpdatesLike>,
    watch::Sender<Vec<i64>>,
) {
    let session = Arc::new(MemorySession::default());
    for (id, pts) in [(12, 700), (34, 250)] {
        session
            .set_update_state(UpdateState::Channel { id, pts })
            .await
            .unwrap();
    }
    let pool = SenderPool::new(session.clone(), 1);
    let (sender, updates) = mpsc::channel(4);
    let (visible, active) = watch::channel(Vec::new());
    let receiver = UpdatesReceiver::create(
        pool.handle.thin,
        pool.handle.session,
        updates,
        UpdatesConfiguration {
            catch_up: true,
            active_channel: Some(active),
        },
    )
    .await
    .unwrap();
    (session, receiver, sender, visible)
}

fn short(update: impl Into<tl::enums::Update>) -> UpdatesLike {
    UpdatesLike::Updates(
        tl::types::UpdateShort {
            update: update.into(),
            date: 0,
        }
        .into(),
    )
}

fn deletion(channel_id: i64, pts: i32) -> tl::types::UpdateDeleteChannelMessages {
    tl::types::UpdateDeleteChannelMessages {
        channel_id,
        pts,
        pts_count: 1,
        messages: vec![17],
    }
}

#[tokio::test]
async fn saved_channels_do_not_block_socket_updates_on_startup() {
    let (session, mut receiver, sender, _visible) = receiver().await;
    sender.send(short(deletion(12, 701))).await.unwrap();
    let (batch, _, _) = timeout(Duration::from_secs(1), receiver.next())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&batch[0].0, tl::enums::Update::DeleteChannelMessages(update) if update.pts == 701)
    );

    receiver.sync_update_state().await.unwrap();
    let state = session.updates_state().await.unwrap();
    assert!(
        state
            .channels
            .iter()
            .any(|channel| channel.id == 12 && channel.pts == 701)
    );
    assert!(
        state
            .channels
            .iter()
            .any(|channel| channel.id == 34 && channel.pts == 250)
    );
}

#[tokio::test]
async fn stale_channel_signal_does_not_block_the_next_live_update() {
    let (_, mut receiver, sender, _visible) = receiver().await;
    sender
        .send(short(tl::types::UpdateChannelTooLong {
            channel_id: 12,
            pts: Some(699),
        }))
        .await
        .unwrap();
    sender.send(short(deletion(12, 701))).await.unwrap();

    let (batch, _, _) = timeout(Duration::from_secs(1), receiver.next())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&batch[0].0, tl::enums::Update::DeleteChannelMessages(update) if update.pts == 701)
    );
}


#[tokio::test]
async fn two_visible_channel_windows_keep_their_own_pts_when_one_closes() {
    let (session, mut receiver, sender, visible) = receiver().await;
    visible.send(vec![12, 34]).unwrap();
    for (id, pts) in [(12, 701), (34, 251), (12, 702), (34, 252)] {
        if id==34 && pts==252 {
            visible.send(vec![34]).unwrap();
        }
        sender.send(short(deletion(id, pts))).await.unwrap();
        let (batch,_,_)=timeout(Duration::from_secs(1),receiver.next()).await.unwrap().unwrap();
        assert!(matches!(&batch[0].0,tl::enums::Update::DeleteChannelMessages(update)
            if update.channel_id==id && update.pts==pts));
    }
    receiver.sync_update_state().await.unwrap();
    let state=session.updates_state().await.unwrap();
    for (id,pts) in [(12,702),(34,252)] {
        assert!(state.channels.iter().any(|c|c.id==id && c.pts==pts));
    }
}
