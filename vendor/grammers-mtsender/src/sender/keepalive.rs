//! AyuGram mtproto/session_private.cpp: ping_delay_disconnect and sendPingByTimer.
//! Keep the outstanding probe on the sender itself. The pool is allowed to
//! cancel step() on every incoming command, even with a pending socket read.
use crate::InvocationError;
use grammers_tl_types::{self as tl, Deserializable};
use std::{io, time::Duration};
use tokio::{sync::oneshot, time::Instant};

const INTERVAL: Duration = Duration::from_secs(30);
const RESPONSE_LIMIT: Duration = Duration::from_secs(45);
const SERVER_DISCONNECT: i32 = 60;

type Reply = Result<Vec<u8>, InvocationError>;

pub(super) struct Keepalive {
    next: Instant,
    pending: Option<(i64, oneshot::Receiver<Reply>)>,
}

impl Keepalive {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            next: now + INTERVAL,
            pending: None,
        }
    }

    pub(super) fn deadline(&self) -> Instant {
        self.next
    }

    pub(super) fn tick(
        &mut self,
        now: Instant,
        generate: impl FnOnce() -> i64,
    ) -> io::Result<Option<(tl::functions::PingDelayDisconnect, oneshot::Sender<Reply>)>> {
        if let Some((expected, reply)) = self.pending.as_mut() {
            // The sender has already correlated the outer message id. Only
            // the pong for this exact ping may clear its watchdog.
            match reply.try_recv() {
                Ok(Ok(body))
                    if matches!(
                        tl::enums::Pong::from_bytes(&body),
                        Ok(tl::enums::Pong::Pong(pong)) if pong.ping_id == *expected
                    ) =>
                {
                    self.pending = None;
                    self.next -= RESPONSE_LIMIT - INTERVAL;
                }
                Err(oneshot::error::TryRecvError::Empty) if now < self.next => return Ok(None),
                Err(oneshot::error::TryRecvError::Empty) => {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
        if now < self.next {
            return Ok(None);
        }
        // If the PC was suspended, send a single probe instead of replaying
        // the entire elapsed interval.
        let ping_id = generate();
        let (tx, rx) = oneshot::channel();
        self.pending = Some((ping_id, rx));
        self.next = now + RESPONSE_LIMIT;
        Ok(Some((
            tl::functions::PingDelayDisconnect {
                ping_id,
                disconnect_delay: SERVER_DISCONNECT,
            },
            tx,
        )))
    }
}
