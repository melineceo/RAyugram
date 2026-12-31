//! Only the history row which still needs this preview starts a new read.
//! Missing messages use the normal negative cache, interrupted reads do not.
use super::{Duration, HashMap, Instant, MAX_CACHED_MESSAGES};
type Key = (i64, i32);

#[derive(Default)]
pub(super) struct Queue(HashMap<Key, (Instant, u8)>);

impl Queue {
    pub(super) fn interrupted(&mut self, key: Key, now: Instant, minimum: Duration) -> Duration {
        if self.0.len() >= MAX_CACHED_MESSAGES * 4
            && !self.0.contains_key(&key)
            && let Some(old) = self
                .0
                .iter()
                .min_by_key(|(_, (until, _))| *until)
                .map(|(k, _)| *k)
        {
            self.0.remove(&old);
        }
        let (until, step) = self.0.entry(key).or_insert((now, 0));
        let pause = Duration::from_secs(1 << *step).max(minimum);
        *step = (*step + 1).min(6);
        *until = now + pause;
        pause
    }
    pub(super) fn delay(&self, key: Key, now: Instant) -> Option<Duration> {
        self.0
            .get(&key)?
            .0
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())
    }
    pub(super) fn forget(&mut self, key: Key) {
        self.0.remove(&key);
    }
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::RAyugramApp,
        telegram::{Command, Event, TelegramHandle},
    };

    #[test]
    fn only_retries_interrupted_previews_and_never_caches_them_as_deleted() {
        let ctx = eframe::egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let (worker, mut requests) = TelegramHandle::capture();
        app.worker = Some(worker);
        app.connecting = false;
        let key = (-1_000_000_000_884, 72);
        let (chat_id, message_id) = key;
        app.load_reply(chat_id, message_id);
        assert!(matches!(
            requests.try_recv(),
            Ok(Command::LoadReply { message_id: 72, .. })
        ));
        app.handle_event(Event::ReplyInterrupted {
            chat_id,
            message_id,
            retry_after: Duration::ZERO,
        });
        assert!(!app.loading_replies.contains(&key));
        assert!(!app.reply_previews.contains_key(&key));
        for _ in 0..10 {
            app.load_reply(chat_id, message_id);
        }
        assert!(requests.try_recv().is_err());
        app.reply_retries.clear();
        app.load_reply(chat_id, message_id);
        assert!(matches!(
            requests.try_recv(),
            Ok(Command::LoadReply { message_id: 72, .. })
        ));
        app.handle_event(Event::ReplyLoaded {
            chat_id,
            message_id,
            preview: None,
        });
        app.handle_event(Event::ReplyInterrupted {
            chat_id,
            message_id,
            retry_after: Duration::ZERO,
        });
        app.load_reply(chat_id, message_id);
        assert!(matches!(app.reply_previews.get(&key), Some(None)));
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn delay_is_bounded_and_independent_per_chat() {
        let mut queue = Queue::default();
        let key = (5, 17);
        let mut clock = Instant::now();
        for seconds in [1, 2, 4, 8, 16, 32, 64, 64] {
            let pause = Duration::from_secs(seconds);
            assert_eq!(queue.interrupted(key, clock, Duration::ZERO), pause);
            assert_eq!(queue.delay(key, clock), Some(pause));
            assert_eq!(queue.delay((6, 17), clock), None);
            clock += pause;
            assert!(queue.delay(key, clock).is_none());
        }
        queue.forget(key);
        assert_eq!(
            queue.interrupted(key, clock, Duration::ZERO),
            Duration::from_secs(1)
        );
        let flood = Duration::from_secs(125);
        assert_eq!(queue.interrupted(key, clock, flood), flood);
        assert_eq!(
            queue.delay(key, clock + Duration::from_secs(124)),
            Some(Duration::from_secs(1))
        );
    }
}
