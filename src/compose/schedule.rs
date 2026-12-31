use crate::compose::model::{ComposerMode, SendOptions, ValidationError};

pub const SCHEDULED_UNTIL_ONLINE_TIMESTAMP: i32 = 0x7fff_fffe;
pub const DEFAULT_SCHEDULE_DELAY_SECONDS: i32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleTime {
    At(i32),
    WhenOnline,
}

impl ScheduleTime {
    pub fn timestamp(self) -> i32 {
        match self {
            Self::At(timestamp) => timestamp,
            Self::WhenOnline => SCHEDULED_UNTIL_ONLINE_TIMESTAMP,
        }
    }

    pub fn from_timestamp(timestamp: i32) -> Self {
        if timestamp == SCHEDULED_UNTIL_ONLINE_TIMESTAMP {
            Self::WhenOnline
        } else {
            Self::At(timestamp)
        }
    }

    pub fn validate(self, now: i32) -> Result<(), ValidationError> {
        match self {
            Self::At(timestamp) if timestamp == SCHEDULED_UNTIL_ONLINE_TIMESTAMP => {
                Err(ValidationError::InvalidScheduleTime)
            }
            Self::At(timestamp) if timestamp <= now => Err(ValidationError::InvalidScheduleTime),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScheduleOptions {
    pub time: Option<ScheduleTime>,
    pub repeat_period_seconds: Option<i32>,
    pub silent: bool,
}

impl ScheduleOptions {
    pub fn at(timestamp: i32) -> Self {
        Self {
            time: Some(ScheduleTime::At(timestamp)),
            ..Default::default()
        }
    }

    pub fn when_online() -> Self {
        Self {
            time: Some(ScheduleTime::WhenOnline),
            ..Default::default()
        }
    }

    pub fn validate(self, now: i32) -> Result<(), ValidationError> {
        if self.repeat_period_seconds.is_some() && self.time.is_none() {
            return Err(ValidationError::ScheduleRepeatWithoutDate);
        }
        if self.repeat_period_seconds.is_some_and(|period| period <= 0) {
            return Err(ValidationError::InvalidScheduleRepeatPeriod);
        }
        if let Some(time) = self.time {
            time.validate(now)?;
        }
        Ok(())
    }

    pub fn apply_to(self, options: &mut SendOptions) {
        options.scheduled = self.time.map(ScheduleTime::timestamp);
        options.schedule_repeat_period = self.repeat_period_seconds;
        options.silent |= self.silent;
    }

    pub fn clear_from(self, options: &mut SendOptions) {
        options.scheduled = None;
        options.schedule_repeat_period = None;
    }
}

pub fn default_schedule_time(now: i32) -> Option<i32> {
    now.checked_add(DEFAULT_SCHEDULE_DELAY_SECONDS)
}

pub fn scheduled_composer_mode(edit_message_id: Option<i32>) -> ComposerMode {
    match edit_message_id {
        Some(message_id) => ComposerMode::ScheduledEdit { message_id },
        None => ComposerMode::Scheduled,
    }
}
