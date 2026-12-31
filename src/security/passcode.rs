use std::{
    error::Error,
    fmt,
    time::{Duration, Instant},
};

pub const DEFAULT_AUTO_LOCK: Duration = Duration::from_secs(3600);
pub const LATE_LOCK_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasscodePolicy {
    pub auto_lock_after: Duration,
    pub late_grace: Duration,
}

impl Default for PasscodePolicy {
    fn default() -> Self {
        Self {
            auto_lock_after: DEFAULT_AUTO_LOCK,
            late_grace: LATE_LOCK_GRACE,
        }
    }
}

impl PasscodePolicy {
    pub fn new(auto_lock_after: Duration) -> Result<Self, PasscodeError> {
        if auto_lock_after.is_zero() {
            return Err(PasscodeError::ZeroAutoLock);
        }
        Ok(Self {
            auto_lock_after,
            ..Self::default()
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoLockDecision {
    Disabled,
    NoSession,
    AlreadyLocked,
    Lock,
    NotDue { at: Instant },
}

#[derive(Clone, Debug)]
pub struct PasscodeRuntime {
    policy: PasscodePolicy,
    has_passcode: bool,
    storage_unlocked: bool,
    ui_locked: bool,
    session_available: bool,
    failed_attempts: u32,
    last_failure: Option<Instant>,
    last_activity: Instant,
    should_lock_at: Option<Instant>,
}

impl PasscodeRuntime {
    pub fn new(
        has_passcode: bool,
        storage_unlocked: bool,
        session_available: bool,
        now: Instant,
        policy: PasscodePolicy,
    ) -> Self {
        Self {
            policy,
            has_passcode,
            storage_unlocked,
            ui_locked: has_passcode && !storage_unlocked,
            session_available,
            failed_attempts: 0,
            last_failure: None,
            last_activity: now,
            should_lock_at: None,
        }
    }

    pub fn is_ui_locked(&self) -> bool {
        self.ui_locked
    }

    pub fn is_storage_unlocked(&self) -> bool {
        self.storage_unlocked
    }

    pub fn has_passcode(&self) -> bool {
        self.has_passcode
    }

    #[cfg(test)]
    pub fn failed_attempts(&self) -> u32 {
        self.failed_attempts
    }

    pub fn set_policy(&mut self, policy: PasscodePolicy) {
        self.policy = policy;
        self.should_lock_at = None;
    }

    pub fn set_session_available(&mut self, available: bool) {
        self.session_available = available;
        if !available {
            self.should_lock_at = None;
        }
    }

    pub fn set_passcode_present(&mut self, present: bool, storage_unlocked: bool) {
        self.has_passcode = present;
        self.storage_unlocked = storage_unlocked;
        self.failed_attempts = 0;
        self.last_failure = None;
        self.should_lock_at = None;
        if present && !storage_unlocked {
            self.ui_locked = true;
        } else if !present {
            self.ui_locked = false;
        }
    }

    pub fn mark_storage_unlocked(&mut self) {
        self.storage_unlocked = true;
    }

    pub fn record_activity(&mut self, now: Instant) {
        if now > self.last_activity {
            self.last_activity = now;
            self.should_lock_at = None;
        }
    }

    pub fn retry_after(&self, now: Instant) -> Option<Duration> {
        let failures = self.failed_attempts;
        if failures < 3 {
            return None;
        }
        let required = match failures {
            3 => Duration::from_secs(5),
            4 => Duration::from_secs(10),
            5 => Duration::from_secs(15),
            6 => Duration::from_secs(20),
            7 => Duration::from_secs(25),
            _ => Duration::from_secs(30),
        };
        let elapsed = self
            .last_failure
            .map(|last| now.saturating_duration_since(last))
            .unwrap_or_default();
        (elapsed < required).then(|| required - elapsed)
    }

    pub fn can_attempt(&self, now: Instant) -> Result<(), Duration> {
        match self.retry_after(now) {
            Some(wait) => Err(wait),
            None => Ok(()),
        }
    }

    pub fn record_failed_attempt(&mut self, now: Instant) -> Result<(), Duration> {
        self.can_attempt(now)?;
        self.failed_attempts = self.failed_attempts.saturating_add(1);
        self.last_failure = Some(now);
        Ok(())
    }

    pub fn record_successful_unlock(&mut self, now: Instant) -> Result<(), PasscodeError> {
        if !self.storage_unlocked {
            return Err(PasscodeError::StorageLocked);
        }
        self.failed_attempts = 0;
        self.last_failure = None;
        self.ui_locked = false;
        self.last_activity = now;
        self.should_lock_at = None;
        Ok(())
    }

    pub fn lock_now(&mut self) -> bool {
        if !self.has_passcode || !self.session_available {
            return false;
        }
        self.ui_locked = true;
        self.should_lock_at = None;
        true
    }

    pub fn clear_passcode(&mut self) {
        self.set_passcode_present(false, self.storage_unlocked);
    }

    pub fn overdue(&self, now:Instant) -> bool {
        self.should_lock_at.is_some_and(|scheduled|
            scheduled.checked_add(self.policy.late_grace).is_some_and(|deadline| now > deadline))
    }

    pub fn evaluate_auto_lock(&mut self, now: Instant) -> AutoLockDecision {
        if !self.has_passcode {
            self.should_lock_at = None;
            return AutoLockDecision::Disabled;
        }
        if !self.session_available {
            self.should_lock_at = None;
            return AutoLockDecision::NoSession;
        }
        if self.ui_locked {
            self.should_lock_at = None;
            return AutoLockDecision::AlreadyLocked;
        }

        let elapsed = now.saturating_duration_since(self.last_activity);
        let timeout = self.policy.auto_lock_after;
        let late = self.overdue(now);
        if elapsed >= timeout || late {
            self.ui_locked = true;
            self.should_lock_at = None;
            return AutoLockDecision::Lock;
        }

        let remaining = timeout - elapsed;
        let Some(at) = now.checked_add(remaining) else {
            self.ui_locked = true;
            self.should_lock_at = None;
            return AutoLockDecision::Lock;
        };
        self.should_lock_at = Some(at);
        AutoLockDecision::NotDue { at }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasscodeError {
    ZeroAutoLock,
    StorageLocked,
}

impl fmt::Display for PasscodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroAutoLock => formatter.write_str("auto-lock timeout must be positive"),
            Self::StorageLocked => {
                formatter.write_str("system/UI unlock cannot unlock still-encrypted storage")
            }
        }
    }
}

impl Error for PasscodeError {}
