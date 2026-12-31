//! Session-scoped equivalent of Api::Updates::updateOnline. The timer lives
//! with the connection so minimising to the tray cannot suspend an offline
//! transition, and an old connection cannot publish for a different user.
use super::{Client, Event, EventSender, TaskOutput, clock, tl};
use crate::model::Presence;
use std::time::{Duration, Instant};
use tokio::task::{AbortHandle, JoinSet};

const FOCUS: Duration = Duration::from_millis(1000);
const CHECK_IDLE: Duration = Duration::from_millis(900);
const GHOST_DELAY: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Input {
    pub account: i64,
    pub generation: u64,
    pub focused: bool,
    pub allow: bool,
    pub offline_after: bool,
    pub last_input: Instant,
}

impl Input {
    pub(super) fn current(self, account: i64, generation: u64) -> bool {
        account > 0 && self.account == account && self.generation == generation
    }

    pub(crate) fn changed(self, old: Option<Self>) -> bool {
        old.is_none_or(|old| {
            self != Self {
                last_input: self.last_input,
                ..old
            } || self.focused
                && self.last_input.saturating_duration_since(old.last_input)
                    >= Duration::from_secs(1)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timing {
    period: Duration,
    blur: Duration,
    idle: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            period: Duration::from_secs(120),
            blur: Duration::from_secs(5),
            idle: Duration::from_secs(30),
        }
    }
}

impl Timing {
    pub(super) fn from_config(period: i32, blur: i32, idle: i32) -> Self {
        let default = Self::default();
        let ms = |n: i32, fallback| {
            if n > 0 {
                Duration::from_millis(n as u64)
            } else {
                fallback
            }
        };
        Self {
            period: ms(period, default.period),
            blur: ms(blur, default.blur),
            idle: ms(idle, default.idle),
        }
    }
}

#[derive(Debug, Default)]
struct Schedule {
    timing: Timing,
    input: Option<Input>,
    focus_at: Option<Instant>,
    active: bool,
    online: bool,
    next: Option<Instant>,
    refresh: Option<Instant>,
    ghost: Option<Instant>,
    retry: Option<(Instant, bool)>,
    failures: u8,
    // Separate intent from acknowledgement. On a transport error an online
    // packet could still have reached the server and needs an offline later.
    may_be_online: bool,
}

fn first(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    a.into_iter().chain(b).min()
}
impl Schedule {
    fn set(&mut self, input: Input, now: Instant) {
        let was = self.input.replace(input);
        if was.map(|s| s.focused) != Some(input.focused) {
            self.focus_at = (input.focused != self.active).then_some(
                now + if input.focused {
                    FOCUS
                } else {
                    self.timing.blur
                },
            );
        }
        if !input.offline_after {
            self.ghost = None;
        } else if was.is_none_or(|s| !s.offline_after) {
            self.ghost = Some(now + GHOST_DELAY);
        }
        self.next = Some(now);
    }

    fn after_action(&mut self, now: Instant) {
        if self.input.is_some_and(|s| s.offline_after) {
            // AyuWorker runs every three seconds. Continuous input must
            // never postpone this packet indefinitely.
            self.ghost.get_or_insert(now + GHOST_DELAY);
            self.next = first(self.next, self.ghost);
        }
    }

    fn observe(&mut self, status: Presence, now: Instant) {
        match status {
            Presence::Online { .. } => self.after_action(now),
            Presence::Offline { .. } | Presence::Unknown
                if self.online && self.input.is_some_and(|s| s.allow && !s.offline_after) =>
            {
                self.refresh = Some(now);
                self.next = Some(now);
            }
            _ => {}
        }
    }

    fn advance(&mut self, now: Instant, activity: Option<Instant>) -> Option<bool> {
        self.next = None;
        let s = self.input?;
        if self.focus_at.is_some_and(|t| t <= now) {
            self.active = s.focused;
            self.focus_at = None;
        }
        self.next = first(self.focus_at, self.ghost);
        // A playing video or a recording also updates Application::lastNonIdleTime.
        let last = activity.map_or(s.last_input, |at| at.max(s.last_input));
        let idle = now.saturating_duration_since(last);
        let desired = self.active && s.allow && idle < self.timing.idle;
        if self.active && s.allow {
            let wait = if desired {
                self.timing.idle - idle
            } else {
                CHECK_IDLE
            };
            self.next = first(self.next, Some(now + wait));
        }
        let ghost = self.ghost.is_some_and(|t| now >= t);
        if ghost {
            self.ghost = None;
        }
        let changed = self.online != desired;
        let refresh = desired && self.refresh.is_none_or(|t| now >= t);
        let retry = self
            .retry
            .map(|(at, online)| {
                if online != desired && !(!online && s.offline_after && !changed) {
                    self.retry = None;
                    None
                } else {
                    self.next = first(self.next, Some(at));
                    Some((now >= at, online))
                }
            })
            .flatten();
        // Keep the regular online refresh clock independent from the forced
        // offline packet when the user enables both options explicitly.
        let online = if !desired && changed || ghost {
            false
        } else if let Some((due, value)) = retry {
            if !due {
                return None;
            }
            value
        } else if changed || refresh {
            true
        } else {
            if desired {
                self.next = first(self.next, self.refresh);
            }
            return None;
        };
        self.retry = None;
        self.online = desired;
        if online {
            self.may_be_online = true;
            self.refresh = Some(now + self.timing.period);
            if s.offline_after {
                self.after_action(now);
            }
        } else if !desired {
            self.refresh = None;
        }
        if desired {
            self.next = first(self.next, self.refresh);
        }
        Some(online)
    }

    fn result(&mut self, now: Instant, online: bool, success: bool) {
        if success {
            self.failures = 0;
            self.may_be_online = online;
        } else {
            let at = now + Duration::from_secs(2_u64 << self.failures.min(4));
            self.failures = self.failures.saturating_add(1);
            self.retry = Some((at, online));
            self.next = first(self.next, Some(at));
        }
    }
}

/// A push about the current user describes the account across *all* clients.
/// Never replace it with a synthetic timestamp from an older UpdateStatus RPC.
/// While refreshing an already confirmed online state, keep it only until the
/// next response or its original expiry. The notifications path still receives
/// every other-device timestamp immediately.
#[derive(Default)]
struct Feedback {
    changed_in_flight: bool,
    online_until: i64,
    deferred: Option<Presence>,
}

impl Feedback {
    fn publish(&mut self, value: Presence) -> Presence {
        self.deferred = None;
        self.online_until = match value {
            Presence::Online { expires } => i64::from(expires),
            _ => 0,
        };
        value
    }

    fn observe(&mut self, value: Presence, reassert: bool, now: i64) -> Option<Presence> {
        self.changed_in_flight = true;
        if reassert
            && self.online_until > now
            && matches!(value, Presence::Offline { .. } | Presence::Unknown)
        {
            self.deferred = Some(value);
            None
        } else {
            Some(self.publish(value))
        }
    }

    fn flush(&mut self) -> Option<Presence> {
        let value = self.deferred.take()?;
        Some(self.publish(value))
    }

    fn begin(&mut self, online: bool) -> Option<Presence> {
        self.changed_in_flight = false;
        if online { None } else { self.flush() }
    }

    fn completed(&mut self, confirmed: Option<Presence>) -> Option<Presence> {
        match confirmed {
            None => self.flush(),
            Some(_) if self.changed_in_flight => None,
            Some(value) => Some(self.publish(value)),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    plan: Schedule,
    feedback: Feedback,
    request: Option<AbortHandle>,
    serial: u64,
}
impl State {
    pub(super) fn configure(&mut self, timing: Timing) {
        self.plan.timing = timing;
        if self.plan.input.is_some() {
            self.plan.next = Some(Instant::now());
        }
    }
    pub(super) fn set(&mut self, s: Input) {
        self.plan.set(s, Instant::now());
    }
    pub(super) fn after_action(&mut self) {
        self.plan.after_action(Instant::now());
    }
    pub(super) fn observe(&mut self, p: Presence) -> Option<Presence> {
        self.plan.observe(p, Instant::now());
        let reassert = self.plan.online
            && self.plan.retry.is_none()
            && self
                .plan
                .input
                .is_some_and(|s| s.allow && s.focused && !s.offline_after);
        self.feedback.observe(p, reassert, clock::server_time())
    }
    pub(super) async fn wake(&self) {
        if let Some(at) = self.plan.next {
            tokio::time::sleep_until(at.into()).await;
        } else {
            std::future::pending::<()>().await;
        }
    }
    pub(super) fn poll(
        &mut self,
        client: &Client,
        tasks: &mut JoinSet<TaskOutput>,
        events: &EventSender,
    ) {
        let now = Instant::now();
        let activity = crate::security::Lock::system_input_time(now);
        let Some(online) = self.plan.advance(now, activity) else {
            return;
        };
        if let Some(value) = self.feedback.begin(online) {
            self.emit(events, value);
        }
        if let Some(old) = self.request.take() {
            old.abort();
        }
        self.serial = self.serial.wrapping_add(1);
        let serial = self.serial;
        let client = client.clone();
        self.request = Some(tasks.spawn(async move {
            let success = send(&client, online, Duration::from_secs(10)).await;
            TaskOutput::StatusSent {
                serial,
                online,
                success,
            }
        }));
    }
    pub(super) fn received(
        &mut self,
        serial: u64,
        online: bool,
        success: bool,
        events: &EventSender,
    ) {
        if self.serial != serial || self.request.take().is_none() {
            return;
        }
        self.plan.result(Instant::now(), online, success);
        let stamp = clock::server_time();
        let confirmed = success && (!online || self.plan.input.is_some_and(|s| s.allow));
        let presence = confirmed.then(|| {
            if online {
                Presence::Online {
                    expires: (stamp + self.plan.timing.period.as_secs() as i64)
                        .min(i64::from(i32::MAX)) as i32,
                }
            } else {
                Presence::Offline {
                    was_online: stamp as i32,
                }
            }
        });
        if let Some(value) = self.feedback.completed(presence) {
            self.emit(events, value);
        }
    }

    fn emit(&self, events: &EventSender, presence: Presence) {
        let Some(s) = self.plan.input else {
            return;
        };
        events.send(Event::PeerPresence {
            account: s.account,
            peer: s.account,
            generation: s.generation,
            presence,
        });
    }
    pub(super) async fn stop(&mut self, client: &Client, quit: bool) {
        if let Some(old) = self.request.take() {
            old.abort();
        }
        if quit && (self.plan.may_be_online || self.plan.ghost.is_some()) {
            send(client, false, Duration::from_millis(1400)).await;
        }
    }
}

async fn send(client: &Client, online: bool, deadline: Duration) -> bool {
    let req = tl::functions::account::UpdateStatus { offline: !online };
    match tokio::time::timeout(deadline, client.invoke(&req)).await {
        Ok(Ok(true)) => true,
        Ok(Err(e)) => {
            tracing::warn!("account.updateStatus failed: {e}");
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
