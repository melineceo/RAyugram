//! Reconnect after a transport failure without replaying queued mutations.
//! See AyuGram MTProto SessionPrivate::retryByTimer. AutoSleep has already
//! handled the immediate I/O retries before reaching the session loop.
use super::super::{Command, ConnectionControl, Event, EventSender};
use grammers_mtsender::InvocationError;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Default)]
pub(in crate::telegram) struct Recovery {
    failures: u8,
}

impl Recovery {
    fn delay(&mut self, error: &anyhow::Error) -> Option<Duration> {
        // Local session, authentication, policy and server RPC errors need
        // explicit attention. Retrying these can also bypass FLOOD_WAIT.
        if !error.is::<tokio::time::error::Elapsed>()
            && !error
                .downcast_ref::<InvocationError>()
                .is_some_and(interrupted)
        {
            return None;
        }
        let delay = 1u64 << self.failures;
        self.failures = (self.failures + 1).min(6);
        Some(Duration::from_secs(delay))
    }

    pub(in crate::telegram) async fn wait(
        &mut self,
        error: &anyhow::Error,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        events: &EventSender,
    ) -> Option<ConnectionControl> {
        let delay = self.delay(error);
        let wake = async move {
            match delay {
                Some(duration) => tokio::time::sleep(duration).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::pin!(wake);
        loop {
            // Keep one deadline even when the UI is polling a visible chat.
            let command = tokio::select! {
                command=commands.recv()=>command,
                _=&mut wake=>return None,
            };
            match command {
                Some(Command::Reconnect { settings }) => {
                    return Some(ConnectionControl::Reconnect(settings));
                }
                Some(Command::Shutdown) | None => return Some(ConnectionControl::Shutdown),
                Some(command) => reject(command, events),
            }
        }
    }
}

/// Complete requests accepted before a failed login or during backoff. The
/// owner can dismiss the error or start a new read. Never replay a mutation.
pub(in crate::telegram) fn reject(command: Command, events: &EventSender) {
    let offline = || String::from("Соединение с Telegram было закрыто");
    events.send(match command {
        Command::PeerInfo {
            account,
            chat,
            token,
        } => Event::PeerInfo {
            account,
            chat,
            token,
            result: Err(offline()),
        },
        Command::PeerProfilePage {
            account,
            chat,
            token,
            ..
        } => Event::PeerProfilePage {
            account,
            chat,
            token,
            result: Err(offline()),
        },
        Command::ChannelTools { chat, token, .. } => Event::ChannelTools {
            chat,
            token,
            result: Err(offline()),
        },
        Command::HistoryMenu { chat, token, .. } => Event::HistoryMenu {
            chat,
            token,
            result: Err(offline()),
        },
        Command::LoadReply {
            chat_id,
            message_id,
        } => Event::ReplyInterrupted {
            chat_id,
            message_id,
            retry_after: Duration::ZERO,
        },
        _ => return,
    });
}

pub(in crate::telegram) fn interrupted(error: &InvocationError) -> bool {
    matches!(
        error,
        InvocationError::Io(_) | InvocationError::Dropped(_) | InvocationError::Transport(_)
    )
}

#[cfg(test)]
mod tests;
