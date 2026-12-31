use std::time::Duration;

pub const SINGLE_VIEW_TTL_SECONDS: i32 = i32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ttl {
    After(Duration),
    SingleView,
}

impl Ttl {
    pub fn from_seconds(seconds: Option<i32>) -> Option<Self> {
        match seconds {
            Some(SINGLE_VIEW_TTL_SECONDS) => Some(Self::SingleView),
            Some(value) if value > 0 => Some(Self::After(Duration::from_secs(value as u64))),
            _ => None,
        }
    }

    pub fn seconds(self) -> i32 {
        match self {
            Self::After(duration) => duration.as_secs().min(i32::MAX as u64 - 1) as i32,
            Self::SingleView => SINGLE_VIEW_TTL_SECONDS,
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::After(duration) => Some(duration),
            Self::SingleView => None,
        }
    }

    pub fn is_single_view(self) -> bool {
        self == Self::SingleView
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtlStatus {
    Covered,
    Running { destroy_at: i64 },
    Expired,
    Consumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TtlState {
    pub ttl: Ttl,
    pub status: TtlStatus,
}

impl TtlState {
    pub fn covered(ttl: Ttl) -> Self {
        Self {
            ttl,
            status: TtlStatus::Covered,
        }
    }

    pub fn running(ttl: Ttl, destroy_at: i64) -> Self {
        Self {
            ttl,
            status: TtlStatus::Running { destroy_at },
        }
    }

    pub fn remaining(self, now: i64) -> Option<Duration> {
        match self.status {
            TtlStatus::Running { destroy_at } => Some(Duration::from_secs(
                destroy_at.saturating_sub(now).max(0) as u64,
            )),
            TtlStatus::Expired | TtlStatus::Consumed => Some(Duration::ZERO),
            TtlStatus::Covered => self.ttl.duration(),
        }
    }

    pub fn is_expired(self, now: i64) -> bool {
        match self.status {
            TtlStatus::Expired | TtlStatus::Consumed => true,
            TtlStatus::Running { destroy_at } => destroy_at <= now,
            TtlStatus::Covered => false,
        }
    }

    pub fn progress(self, now: i64) -> Option<f32> {
        let total = self.ttl.duration()?.as_secs_f32();
        if total <= 0.0 {
            return None;
        }
        let remaining = self.remaining(now)?.as_secs_f32();
        Some((remaining / total).clamp(0.0, 1.0))
    }
}
