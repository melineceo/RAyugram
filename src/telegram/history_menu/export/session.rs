//! Only one takeout can be active for a session. Allow the task to send
//! finishTakeoutSession(false) before the worker tears down its transport.
use super::Control;
use crate::telegram::{Event, EventSender};
use std::{sync::Arc, time::Duration};
use tokio::sync::oneshot;

#[derive(Default)]
pub(in crate::telegram) struct Session {
    active: Option<(Arc<Control>, oneshot::Receiver<()>)>,
}

pub(in crate::telegram) struct Ticket {
    _done: oneshot::Sender<()>,
    notify: Option<(EventSender, i64, u64)>,
}

impl Session {
    pub(in crate::telegram) fn start(
        &mut self,
        control: &Arc<Control>,
        events: &EventSender,
        chat: i64,
        token: u64,
    ) -> Option<Ticket> {
        if let Some((_, done)) = &mut self.active
            && matches!(done.try_recv(), Err(oneshot::error::TryRecvError::Empty))
        {
            return None;
        }
        let (signal, done) = oneshot::channel();
        self.active = Some((control.clone(), done));
        Some(Ticket {
            _done: signal,
            notify: Some((events.clone(), chat, token)),
        })
    }

    pub(in crate::telegram) async fn stop(&mut self) {
        let Some((control, mut done)) = self.active.take() else {
            return;
        };
        if matches!(done.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            control.cancel();
            // The network may be gone already. Never hold the reconnect path
            // indefinitely waiting for an RPC that cannot be delivered.
            let _ = tokio::time::timeout(Duration::from_secs(2), done).await;
        }
    }
}

impl Ticket {
    pub(in crate::telegram) fn complete(mut self) {
        self.notify = None;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        // Even an aborted/panicking task must not leave a spinning panel.
        if let Some((events, chat, token)) = self.notify.take() {
            // A synchronous Drop must not block a stopped runtime if the
            // event queue is full. The UI also checks worker termination.
            let event = Event::HistoryMenu {
                chat,
                token,
                result: Err("Соединение прервано. Повторите экспорт.".into()),
            };
            if let Err(tokio::sync::mpsc::error::TrySendError::Full(event)) =
                events.sender.try_send(event)
                && let Ok(handle) = tokio::runtime::Handle::try_current()
            {
                handle.spawn(async move {
                    let _ = events.sender.send(event).await;
                    events.context.request_repaint();
                });
            } else {
                events.context.request_repaint();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender() -> (EventSender, tokio::sync::mpsc::Receiver<Event>) {
        let (sender, recv) = tokio::sync::mpsc::channel(4);
        (
            EventSender {
                sender,
                context: Default::default(),
            },
            recv,
        )
    }

    #[tokio::test]
    async fn cancellation_waits_for_cleanup_and_reconnect_doesnt_poison_the_next_export() {
        let (events, mut result) = sender();
        let mut session = Session::default();
        let first = Arc::new(Control::default());
        let ticket = session.start(&first, &events, 41, 1).unwrap();
        assert!(session.start(&first, &events, 41, 2).is_none());
        let task = tokio::spawn(async move {
            first.wake.notified().await;
            assert!(first.cancelled());
            ticket.complete();
        });
        session.stop().await;
        assert!(task.is_finished());
        task.await.unwrap();
        assert!(result.try_recv().is_err());
        let second = Arc::new(Control::default());
        session.start(&second, &events, 42, 3).unwrap().complete();
        session.stop().await;
        assert!(!second.cancelled());
    }

    #[tokio::test]
    async fn dropped_task_releases_the_export_and_notifies_the_exact_dialog_once() {
        let (events, mut result) = sender();
        let mut session = Session::default();
        let control = Arc::new(Control::default());
        let ticket = session.start(&control, &events, 53, 9).unwrap();
        drop(ticket);
        assert!(matches!(
            result.try_recv(),
            Ok(Event::HistoryMenu {
                chat: 53,
                token: 9,
                result: Err(_)
            })
        ));
        session.start(&control, &events, 53, 10).unwrap().complete();
        assert!(result.try_recv().is_err());
    }
}
