use std::{
    sync::atomic::{AtomicI64, Ordering},
    time::Duration,
};

use chrono::{DateTime, Local, Utc};
use grammers_client::Client;
use grammers_tl_types as tl;

static SERVER_SHIFT: AtomicI64 = AtomicI64::new(0);
// Defaults from MTP::ConfigFields until the session has fetched help.getConfig.
static CALL_RECEIVE: AtomicI64 = AtomicI64::new(20_000);
static CALL_RING: AtomicI64 = AtomicI64::new(90_000);
static CALL_CONNECT: AtomicI64 = AtomicI64::new(30_000);

pub(super) fn call_timeouts() -> [Duration; 3] {
    [&CALL_RECEIVE, &CALL_RING, &CALL_CONNECT]
        .map(|timeout| Duration::from_millis(timeout.load(Ordering::Relaxed) as u64))
}

pub(crate) fn server_time() -> i64 {
    server_timestamp(Utc::now().timestamp())
}

/// Converts a local clock sample to the same timeline as Telegram status fields.
pub(crate) fn server_timestamp(local: i64) -> i64 {
    local.saturating_add(SERVER_SHIFT.load(Ordering::Relaxed))
}

pub(super) async fn sync(client: &Client) -> (bool, super::presence::Timing) {
    let before = Utc::now().timestamp_millis();
    let Ok(Ok(tl::enums::Config::Config(config))) = tokio::time::timeout(
        Duration::from_secs(3),
        client.invoke(&tl::functions::help::GetConfig {}),
    )
    .await
    else {
        return (false, Default::default());
    };
    let timing = super::presence::Timing::from_config(
        config.online_update_period_ms,
        config.offline_blur_timeout_ms,
        config.offline_idle_timeout_ms,
    );
    let after = Utc::now().timestamp_millis();
    for (timeout, value) in [
        (&CALL_RECEIVE, config.call_receive_timeout_ms),
        (&CALL_RING, config.call_ring_timeout_ms),
        (&CALL_CONNECT, config.call_connect_timeout_ms),
    ] {
        if value > 0 {
            timeout.store(i64::from(value), Ordering::Relaxed);
        }
    }
    let Some(shift) = server_shift(i64::from(config.date), before, after) else {
        return (false, timing);
    };
    (SERVER_SHIFT.swap(shift, Ordering::Relaxed) != shift, timing)
}

fn server_shift(server: i64, before: i64, after: i64) -> Option<i64> {
    let rtt = after - before;
    if server <= 0 || !(0..=3000).contains(&rtt) {
        return None;
    }
    let local = (before + rtt / 2).div_euclid(1000);
    let offset = server - local;
    // Match Desktop's tolerance for small differences in clock and transit time.
    Some(if offset.abs() < 3 { 0 } else { offset })
}

pub(crate) fn local_time(timestamp: i64) -> Option<DateTime<Local>> {
    if timestamp <= 0 {
        return None;
    }
    let local_timestamp = timestamp.checked_sub(SERVER_SHIFT.load(Ordering::Relaxed))?;
    DateTime::from_timestamp(local_timestamp, 0).map(|date| date.with_timezone(&Local))
}

#[test]
fn uses_server_skew_without_treating_round_trip_noise_as_skew() {
    assert_eq!(
        server_shift(100 + 7 * 3600, 99_900, 100_300),
        Some(7 * 3600)
    );
    assert_eq!(server_shift(101, 99_900, 100_300), Some(0));
    assert_eq!(server_shift(98, 99_900, 100_300), Some(0));
    assert_eq!(server_shift(100, 98_000, 102_000), None);
}
