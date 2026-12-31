//! WorkingHours in data/business/data_business_common.cpp. All ranges are
//! half-open Telegram minute offsets from Monday, including overnight shifts.
use super::{Client, e, t};
use crate::media::presentation::geo::GeoPoint;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

type Range = (i32, i32);
const DAY: i32 = 1440;
const WEEK: i32 = DAY * 7;
const OVERNIGHT: i32 = 6 * 60;
#[derive(Clone, Debug, Default)]
pub(crate) struct Details {
    pub address: String,
    pub point: Option<GeoPoint>,
    pub hours: Option<Hours>,
}
#[derive(Clone, Debug)]
pub(crate) struct Hours {
    ranges: Vec<Range>,
    offset: Option<i32>,
    fallback_open: bool,
}

static ZONES: Mutex<Option<(Instant, Vec<t::Timezone>)>> = Mutex::const_new(None);

async fn zone(client: &Client, id: &str) -> Option<i32> {
    let mut cache = ZONES.lock().await;
    if cache
        .as_ref()
        .is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(3600))
    {
        let list = super::super::store_settings::timezone_list(client)
            .await
            .ok()?;
        *cache = Some((Instant::now(), list));
    }
    cache
        .as_ref()?
        .1
        .iter()
        .find(|tz| tz.id == id)
        .map(|tz| tz.utc_offset / 60)
}

impl Details {
    pub(super) async fn read(client: &Client, user: &t::UserFull) -> Option<Box<Self>> {
        let mut value = Self::default();
        if let Some(e::BusinessLocation::Location(address)) = &user.business_location {
            value.address = address.address.trim().replace(['\n', '\r'], " ");
            if let Some(e::GeoPoint::Point(point)) = &address.geo_point {
                value.point = GeoPoint::from_raw(point);
            }
        }
        if let Some(e::BusinessWorkHours::Hours(h)) = &user.business_work_hours {
            let ranges = merged(
                h.weekly_open
                    .iter()
                    .map(|e::BusinessWeeklyOpen::Open(r)| (r.start_minute, r.end_minute))
                    .filter(|&(a, b)| (0..WEEK).contains(&a) && b > a && b <= WEEK + DAY)
                    .collect(),
            );
            if !ranges.is_empty() {
                let offset =
                    tokio::time::timeout(Duration::from_secs(2), zone(client, &h.timezone_id))
                        .await
                        .ok()
                        .flatten();
                value.hours = Some(Hours {
                    ranges,
                    offset,
                    fallback_open: h.open_now,
                });
            }
        }
        (value.hours.is_some() || !value.address.is_empty()).then(|| Box::new(value))
    }
}

fn merged(mut ranges: Vec<Range>) -> Vec<Range> {
    ranges.sort_unstable();
    let mut out: Vec<Range> = Vec::new();
    for (from, to) in ranges {
        if let Some(last) = out.last_mut()
            && last.1 >= from
        {
            last.1 = last.1.max(to);
        } else if from < to {
            out.push((from, to));
        }
    }
    out
}
fn day(ranges: &[Range], index: i32) -> Vec<Range> {
    let base = index * DAY;
    let mut result = Vec::new();
    for &(a, b) in ranges {
        for shift in [-WEEK, 0, WEEK] {
            let (a, b) = (a + shift - base, b + shift - base);
            if a < DAY && b > 0 {
                result.push((a, b));
            }
        }
    }
    merged(result)
        .into_iter()
        .filter_map(|(a, b)| {
            if a <= 0 && b >= DAY {
                return Some((0, DAY));
            }
            if a < 0 && a > -DAY && b <= OVERNIGHT {
                return None;
            }
            Some((
                a.max(0),
                if a <= 0 || b > DAY + OVERNIGHT {
                    b.min(DAY)
                } else {
                    b
                },
            ))
        })
        .collect()
}
pub(crate) fn all_day(row: &[Range]) -> bool {
    row.first()
        .is_some_and(|&(a, b)| a == 0 && (DAY - 1..=DAY).contains(&b))
}

impl Hours {
    pub fn different(&self, local: i32) -> bool {
        self.offset.is_some_and(|tz| tz != local)
            && self
                .ranges
                .iter()
                .any(|(a, b)| a % DAY != 0 || b % DAY != 0)
    }
    pub fn opens_in(&self, local: i32, now: i32) -> Option<i32> {
        let Some(zone) = self.offset else {
            return self.fallback_open.then_some(0);
        };
        let now = (now - local + zone).rem_euclid(WEEK);
        self.ranges
            .iter()
            .map(|(a, b)| {
                let passed = (now - a).rem_euclid(WEEK);
                if passed < b - a { 0 } else { WEEK - passed }
            })
            .min()
    }
    pub fn days(&self, local: i32, mine: bool) -> [Vec<Range>; 7] {
        let original: [Vec<Range>; 7] = std::array::from_fn(|n| day(&self.ranges, n as i32));
        if !mine || !self.different(local) {
            return original;
        }
        let shift = local - self.offset.unwrap_or(local);
        // A day marked as open 24 hours stays attached to its weekday.
        let mut adjusted = Vec::new();
        for (index, row) in original.iter().enumerate() {
            let offset = index as i32 * DAY + shift;
            if all_day(row) {
                continue;
            }
            adjusted.extend(row.iter().map(|(a, b)| (a + offset, b + offset)));
        }
        std::array::from_fn(|n| {
            if all_day(&original[n]) {
                vec![(0, DAY)]
            } else {
                day(&adjusted, n as i32)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overnight_shift_crosses_the_week_before_the_local_clock_changes() {
        let hours = Hours {
            ranges: vec![(WEEK - 60, WEEK + 90)],
            offset: Some(180),
            fallback_open: false,
        };
        assert_eq!(hours.opens_in(240, 90), Some(0));
        assert_eq!(hours.opens_in(240, 150), Some(WEEK - 150));
        let days = hours.days(240, false);
        assert!(days[0].is_empty());
        assert_eq!(days[6], [(DAY - 60, DAY + 90)]);
        assert_eq!(hours.days(240, true)[0], [(0, 150)]);
    }
    #[test]
    fn full_day_is_never_broken_by_the_timezone_button() {
        let hours = Hours {
            ranges: vec![(0, 1439), (DAY + 600, DAY + 660)],
            offset: Some(-120),
            fallback_open: false,
        };
        assert!(hours.different(0));
        let days = hours.days(0, true);
        assert!(all_day(&days[0]));
        assert_eq!(days[1], [(720, 780)]);
        assert_eq!(hours.opens_in(0, DAY + 700), Some(20));
        assert!(!hours.different(-120));
        assert!(all_day(&day(&[(0, WEEK)], 3)));
    }
}
