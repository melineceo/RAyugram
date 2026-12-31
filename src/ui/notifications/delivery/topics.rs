//! Data::NotifySettings::request(thread) resolves a topic only if the server
//! did not already supply settings in the forum list. A missing field in
//! resolved settings inherits the group setting; an unknown topic must wait.
use super::{App, Command, DELIVERY_GRACE, HashMap, Hub, Instant, Target};
use crate::telegram::settings_notifications::PeerValues;

const LIMIT: usize = 512;

#[derive(Default)]
pub(super) struct Topics {
    rules: HashMap<(i64, i32), (Instant, Rule)>,
    serial: u64,
}

#[derive(Clone, Copy)]
enum Rule {
    Requested(u64),
    Ready(PeerValues),
}

impl Topics {
    fn insert(&mut self, key: (i64, i32), rule: Rule, now: Instant) {
        if self.rules.len() >= LIMIT
            && !self.rules.contains_key(&key)
            && let Some(oldest) = self
                .rules
                .iter()
                .min_by_key(|(_, (when, _))| *when)
                .map(|(id, _)| *id)
        {
            self.rules.remove(&oldest);
        }
        self.rules.insert(key, (now, rule));
    }

    pub(super) fn reset(&mut self) {
        // Keep serial monotonic: a late pre-reconnect response is obsolete.
        self.rules.clear();
    }

    pub(super) fn values(&self, chat: i64, topic: i32) -> Option<PeerValues> {
        match self.rules.get(&(chat, topic)) {
            Some((_, Rule::Ready(values))) => Some(*values),
            _ => None,
        }
    }
}

pub(super) fn resolve(app: &mut App, target: Target, now: Instant) -> bool {
    let Some(topic) = target.forum else {
        return true;
    };
    let key = (target.chat, topic);
    let topics = &mut app.alerts.traffic.topics;
    match topics.rules.get(&key) {
        Some((_, Rule::Ready(_))) => return true,
        Some((at, Rule::Requested(_))) if now.saturating_duration_since(*at) < DELIVERY_GRACE => {
            return false;
        }
        _ => {}
    }
    topics.serial = topics.serial.wrapping_add(1);
    let request = topics.serial;
    topics.insert(key, Rule::Requested(request), now);
    app.send(Command::TopicNotify {
        account: target.account,
        generation: target.generation,
        chat: target.chat,
        topic,
        request,
    });
    false
}

impl Hub {
    pub(crate) fn seed_topic(&mut self, chat: i64, topic: i32, values: Option<PeerValues>) {
        if let Some(values) = values
            && self.traffic.topics.values(chat, topic).is_none()
        {
            self.set_topic(chat, topic, None, values);
        }
    }

    pub(crate) fn set_topic(
        &mut self,
        chat: i64,
        topic: i32,
        request: Option<u64>,
        values: PeerValues,
    ) -> bool {
        let topics = &mut self.traffic.topics;
        let key = (chat, topic);
        // A push can overtake getNotifySettings. Never undo a newer mute.
        if let Some(request) = request
            && !matches!(topics.rules.get(&key), Some((_, Rule::Requested(id))) if *id == request)
        {
            return false;
        }
        topics.insert(key, Rule::Ready(values), Instant::now());
        true
    }

    pub(crate) fn read_topic(&mut self, chat: i64, topic: i32, max_id: i32) {
        self.traffic.retain(|alert| {
            alert.chat != chat || alert.target.forum != Some(topic) || alert.target.message > max_id
        });
    }

    pub(super) fn dismiss_target(&mut self, target: Target) {
        if let Some(topic) = target.forum {
            self.read_topic(target.chat, topic, target.message);
        } else {
            self.read(target.chat);
        }
    }
}
