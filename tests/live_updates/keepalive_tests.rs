use super::keepalive::Keepalive;
use grammers_mtsender::{ReadError, ServerAddr, connect_with_auth};
use grammers_tl_types::{self as tl, Serializable};
use std::{io, time::Duration};
use tokio::{
    io::AsyncReadExt,
    net::TcpListener,
    time::{Instant, timeout},
};

fn pong(ping_id: i64) -> Vec<u8> {
    tl::enums::Pong::Pong(tl::types::Pong { msg_id: 7, ping_id }).to_bytes()
}

#[test]
fn only_the_current_pong_rearms_the_original_thirty_second_schedule() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let mut timer = Keepalive::new(start);
    assert_eq!(timer.deadline(), at(30));
    assert!(timer.tick(at(29), || panic!()).unwrap().is_none());
    let (ping, tx) = timer.tick(at(30), || 40).unwrap().unwrap();
    assert_eq!((ping.ping_id, ping.disconnect_delay), (40, 60));
    assert_eq!(timer.deadline(), at(75));
    tx.send(Ok(pong(40))).unwrap();
    assert!(timer.tick(at(42), || panic!()).unwrap().is_none());
    assert_eq!(timer.deadline(), at(60));
    let (_, tx) = timer.tick(at(60), || 41).unwrap().unwrap();
    tx.send(Ok(pong(40))).unwrap();
    assert_eq!(
        timer.tick(at(61), || panic!()).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn pending_probe_cannot_be_postponed_by_incoming_commands_or_a_resume() {
    let start = Instant::now();
    let mut timer = Keepalive::new(start);
    let resume = start + Duration::from_secs(1200);
    let (_, _open) = timer.tick(resume, || 1).unwrap().unwrap();
    let end = resume + Duration::from_secs(45);
    for s in 0..45 {
        assert!(
            timer
                .tick(resume + Duration::from_secs(s), || panic!())
                .unwrap()
                .is_none()
        );
        assert_eq!(timer.deadline(), end);
    }
    assert_eq!(
        timer.tick(end, || panic!()).err().unwrap().kind(),
        io::ErrorKind::TimedOut
    );
}

#[test]
fn a_delayed_pong_restores_one_probe_and_a_dropped_reply_ends_the_wait() {
    let start = Instant::now();
    let mut timer = Keepalive::new(start);
    let (_, tx) = timer
        .tick(start + Duration::from_secs(30), || 2)
        .unwrap()
        .unwrap();
    tx.send(Ok(pong(2))).unwrap();
    let now = start + Duration::from_secs(73);
    let (ping, tx) = timer.tick(now, || 3).unwrap().unwrap();
    assert_eq!(ping.ping_id, 3);
    assert_eq!(timer.deadline(), now + Duration::from_secs(45));
    drop(tx);
    assert!(timer.tick(now, || panic!()).is_err());
}

#[tokio::test]
#[ignore = "Exercises 75 seconds of real socket timers, no Telegram connection"]
async fn silent_loopback_terminates_despite_an_established_tcp_socket() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let mut sender = connect_with_auth(
        grammers_mtproto::transport::Abridged::new(),
        ServerAddr::Tcp { address },
        [42; 256],
    )
    .await
    .unwrap();
    let (mut stream, _) = listener.accept().await.unwrap();
    // The listener reads everything but never closes the socket or replies.
    let start = Instant::now();
    let mut bytes = 0;
    let mut buf = [0; 4096];
    let failure = timeout(Duration::from_secs(85), async {
        loop {
            tokio::select! {
                result=sender.step()=>if let Err(error)=result {break error;},
                incoming=stream.read(&mut buf)=>{
                    let n=incoming.unwrap();
                    assert_ne!(n,0);
                    bytes+=n;
                }
            }
        }
    })
    .await
    .expect("stalled socket did not report a timeout");
    assert!(matches!(failure,ReadError::Io(ref e) if e.kind()==io::ErrorKind::TimedOut));
    assert!(bytes > 0);
    assert!(start.elapsed() >= Duration::from_secs(74));
}
