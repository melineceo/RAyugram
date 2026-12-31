use super::{Details, Program};
use anyhow::{Context, Result, ensure};

// star_ref_setup.cpp keeps the full scale visible while preventing decreases.
pub const FOREVER: i32 = 999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    pub commission: i32,
    pub months: Option<i32>,
    pub end: Option<i32>,
}

impl From<&Program> for Terms {
    fn from(program: &Program) -> Self {
        Self {
            commission: program.commission,
            months: program.months.filter(|&m| m > 0),
            end: program.end,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Draft {
    published: Option<Terms>,
    pub commissions: Vec<i32>,
    pub durations: Vec<i32>,
    pub commission: u16,
    pub duration: u16,
    pub min_commission: u16,
    pub min_duration: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct Update {
    published: Option<Terms>,
    pub commission: i32,
    pub months: Option<i32>,
}

impl Details {
    fn published(&self) -> Option<Terms> {
        self.program
            .as_ref()
            .filter(|p| p.commission > 0)
            .map(Terms::from)
    }
}

fn index(values: &mut Vec<i32>, start: i32) -> u16 {
    match values.binary_search(&start) {
        Ok(i) => i as u16,
        Err(i) => {
            values.insert(i, start);
            i as u16
        }
    }
}

impl Draft {
    pub fn new(bot: &Details) -> Option<Self> {
        if !bot.editable {
            return None;
        }
        let (min, max) = bot.setup_limits?;
        let published = bot.published();
        let active = published.is_some_and(|p| p.end.is_none());
        let start = published.map_or(200, |p| p.commission).clamp(min, max);
        let mut commissions = ((min + 9) / 10..=max / 10)
            .map(|percent| percent * 10)
            .collect();
        let commission = index(&mut commissions, start);
        let mut durations = vec![1, 3, 6, 12, 24, 36, FOREVER];
        let months = published
            .and_then(|p| p.months)
            .unwrap_or(if active { FOREVER } else { 12 });
        let duration = index(&mut durations, months);
        Some(Self {
            published,
            commissions,
            durations,
            commission,
            duration,
            min_commission: if active { commission } else { 0 },
            min_duration: if active { duration } else { 0 },
        })
    }
    pub fn active(&self) -> bool {
        self.published.is_some_and(|p| p.end.is_none())
    }
    pub fn wait_seconds(&self, now: i64) -> i64 {
        self.published
            .and_then(|p| p.end)
            .map_or(0, |end| (i64::from(end) - now).max(0))
    }
    pub fn update(&self, stop: bool) -> Update {
        let duration = self.durations[usize::from(self.duration)];
        Update {
            published: self.published,
            commission: if stop {
                0
            } else {
                self.commissions[usize::from(self.commission)]
            },
            months: (!stop && duration != FOREVER).then_some(duration),
        }
    }
}

impl Update {
    pub(super) fn validate(&self, bot: &Details, now: i64) -> Result<()> {
        let current = Draft::new(bot).context("Управление программой недоступно.")?;
        ensure!(
            self.published == current.published,
            "Условия программы изменились. Откройте настройки заново."
        );
        ensure!(
            current.wait_seconds(now) == 0,
            "Предыдущая программа ещё завершается."
        );
        if self.commission == 0 {
            ensure!(
                current.active() && self.months.is_none(),
                "Нет активной программы."
            );
            return Ok(());
        }
        ensure!(
            current.commissions[usize::from(current.min_commission)..].contains(&self.commission)
                && current.durations[usize::from(current.min_duration)..]
                    .contains(&self.months.unwrap_or(FOREVER))
                && self.months != Some(FOREVER),
            "Выбранные условия недоступны."
        );
        if let Some(active) = current.published.filter(|p| p.end.is_none()) {
            ensure!(
                self.commission >= active.commission
                    && self.months.unwrap_or(FOREVER) >= active.months.unwrap_or(FOREVER),
                "Нельзя уменьшать комиссию или срок действия."
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn owner() -> Details {
        Details {
            editable: true,
            setup_limits: Some((1, 800)),
            ..Default::default()
        }
    }
    #[test]
    fn create_rechecks_limits_ownership_and_terms_at_submission() {
        let mut bot = owner();
        let draft = Draft::new(&bot).unwrap();
        assert_eq!(
            (draft.commissions[0], draft.commissions.last()),
            (10, Some(&800))
        );
        let update = draft.update(false);
        assert_eq!((update.commission, update.months), (200, Some(12)));
        assert!(update.validate(&bot, 0).is_ok());
        assert!(draft.update(true).validate(&bot, 0).is_err());
        bot.editable = false;
        assert!(update.validate(&bot, 0).is_err());
        assert!(Draft::new(&bot).is_none());
        bot.editable = true;
        bot.setup_limits = Some((1, 100));
        assert!(update.validate(&bot, 0).is_err());
        bot.setup_limits = None;
        assert!(update.validate(&bot, 0).is_err());
    }
    #[test]
    fn published_fractional_commission_and_nonstandard_period_survive_roundtrip() {
        let mut bot = owner();
        bot.program = Some(Program {
            commission: 25,
            months: Some(9),
            end: None,
            daily: None,
        });
        let mut d = Draft::new(&bot).unwrap();
        assert_eq!(d.durations, [1, 3, 6, 9, 12, 24, 36, FOREVER]);
        assert_eq!(&d.commissions[..4], &[10, 20, 25, 30]);
        assert!(d.update(true).validate(&bot, 1).is_ok());
        d.commission -= 1;
        assert!(d.update(false).validate(&bot, 1).is_err());
        d.commission += 2;
        d.duration -= 1;
        assert!(d.update(false).validate(&bot, 1).is_err());
        d.duration += 2;
        let upd = d.update(false);
        bot.program.as_mut().unwrap().daily = Some("5".into());
        assert!(upd.validate(&bot, 1).is_ok());
        bot.program.as_mut().unwrap().months = None;
        assert!(upd.validate(&bot, 1).is_err());
        let mut unlimited = Draft::new(&bot).unwrap();
        assert_eq!(unlimited.min_duration, 6);
        assert_eq!(unlimited.update(false).months, None);
        unlimited.duration = 5;
        assert!(unlimited.update(false).validate(&bot, 1).is_err());
    }
    #[test]
    fn ending_program_only_allows_another_launch_after_the_cooldown() {
        let mut bot = owner();
        bot.program = Some(Program {
            commission: 300,
            months: None,
            end: Some(200),
            daily: None,
        });
        let d = Draft::new(&bot).unwrap();
        assert_eq!(d.wait_seconds(150), 50);
        assert!(!d.active());
        assert!(d.update(true).validate(&bot, 201).is_err());
        assert!(d.update(false).validate(&bot, 199).is_err());
        assert!(d.update(false).validate(&bot, 200).is_ok());
        bot.program = None;
        assert!(d.update(false).validate(&bot, 201).is_err());
    }
}
