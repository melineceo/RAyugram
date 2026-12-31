//! MainMenu's night cover. Metrics from window_main_menu and Ui::Snowflakes.
use std::{collections::hash_map::RandomState, hash::BuildHasher, time::Duration};

use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::ui::{power, theme::Embedded};

fn season(date: NaiveDate) -> bool {
    matches!((date.month(), date.day()), (12, 24..=31) | (1, 1))
}

#[derive(Clone, Copy)]
struct Particle {
    start: Vec2,
    travel: Vec2,
    born: f64,
    lifetime: f64,
    radius: Option<f32>,
}

impl Particle {
    fn position(self, rect: Rect, time: f64) -> (Pos2, Color32) {
        let t = ((time - self.born) / self.lifetime).clamp(0., 1.) as f32;
        let opacity = (t / 0.02).min(1.) * (1. - (t - 0.02).max(0.) / 0.98);
        let position = rect.min + rect.size() * self.start + t * self.travel;
        (position, Color32::from_gray(230).gamma_multiply(opacity))
    }
}

// At least 600 ms between births and at most 10.5 s per particle.
const CAPACITY: usize = 18;
#[derive(Clone)]
struct Snow {
    slots: [Option<Particle>; CAPACITY],
    random: RandomState,
    sequence: u64,
    now: f64,
    next: f64,
    previous: Option<(u64, f64)>,
}

impl Default for Snow {
    fn default() -> Self {
        let mut snow = Self {
            slots: [None; CAPACITY],
            random: RandomState::new(),
            sequence: 0,
            now: 0.,
            next: -10500.,
            previous: None,
        };
        // Prepopulate even when the interface animations are disabled.
        snow.spawn();
        snow
    }
}

impl Snow {
    fn spawn(&mut self) {
        while self.next <= self.now {
            let born = self.next;
            self.sequence += 1;
            let [interval, angle, speed, life, scale, x, y, kind] =
                self.random.hash_one(self.sequence).to_le_bytes();
            self.next += 600. + f64::from(interval % 200);
            let radians = f32::from(70 + angle % 40).to_radians();
            let particle = Particle {
                start: Vec2::new(f32::from(x % 100), f32::from(y % 70) - 10.) * 0.01,
                travel: Vec2::angled(radians) * f32::from(140 + speed % 28),
                born,
                lifetime: 10000. + f64::from(life),
                radius: (kind & 1 == 0).then(|| 3. * f32::from(60 + scale % 100) / 100.),
            };
            if let Some(slot) = self
                .slots
                .iter_mut()
                .find(|slot| slot.is_none_or(|p| p.born + p.lifetime <= born))
            {
                *slot = Some(particle);
            }
        }
    }

    fn tick(&mut self, frame: u64, seconds: f64, running: bool) {
        let last = self.previous;
        self.previous = running.then_some((frame, seconds));
        if running
            && let Some((old_frame, old_time)) = last
            && frame.saturating_sub(old_frame) <= 1
        {
            self.now += ((seconds - old_time) * 1000.).clamp(0., 100.);
            self.spawn();
        }
    }
}

pub(super) fn paint(ui: &egui::Ui, rect: Rect, theme: Embedded, shown: bool) {
    if !matches!(theme, Embedded::Night | Embedded::NightGreen)
        || !season(Local::now().date_naive())
        || !ui.is_rect_visible(rect)
    {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect);
    let running = shown && ui.is_enabled() && power::effective(ui.ctx()).interface;
    let frame = ui.ctx().cumulative_frame_nr();
    let seconds = ui.input(|i| i.time);
    let id = ui.make_persistent_id("main-menu-snow");
    let (now, slots) = ui.data_mut(|data| {
        let snow = data.get_temp_mut_or_insert_with(id, Snow::default);
        snow.tick(frame, seconds, running);
        (snow.now, snow.slots)
    });
    for particle in slots.into_iter().flatten() {
        let (pos, color) = particle.position(rect, now);
        if !rect.expand(7.).contains(pos) || color.a() == 0 {
            continue;
        }
        if let Some(radius) = particle.radius {
            painter.circle_filled(pos, radius, color);
        } else {
            let stroke = Stroke::new(1., color);
            for i in 0..6 {
                let arm = Vec2::angled(
                    i as f32 * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2,
                );
                painter.line_segment([pos, pos + 6. * arm], stroke);
                let fork = pos + 4. * arm;
                let cross = arm.rot90() * 3.0_f32.sqrt();
                painter.line_segment([fork, fork + arm + cross], stroke);
                painter.line_segment([fork, fork + arm - cross], stroke);
            }
        }
    }
    if running {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_calendar_inclusive_boundaries() {
        for (month, day, visible) in [
            (12, 23, false),
            (12, 24, true),
            (12, 31, true),
            (1, 1, true),
            (1, 2, false),
            (6, 25, false),
        ] {
            assert_eq!(
                season(NaiveDate::from_ymd_opt(2026, month, day).unwrap()),
                visible
            );
        }
    }

    #[test]
    fn static_when_disabled_and_no_replay_after_hidden() {
        let mut snow = Snow::default();
        assert!(snow.slots.iter().flatten().count() >= 13);
        snow.tick(0, 0., true);
        snow.tick(1, 1., false);
        snow.tick(2, 10., true);
        snow.tick(50, 100., true);
        assert_eq!(snow.now, 0.);
        for frame in 51..=5050 {
            snow.tick(frame, 100. + (frame - 50) as f64 / 50., true);
            assert!(snow.next > snow.now);
            assert!(
                snow.slots
                    .iter()
                    .flatten()
                    .filter(|p| p.born + p.lifetime > snow.now)
                    .count()
                    >= 12
            );
        }
        assert!((snow.now - 100_000.).abs() < 0.1);
    }
}
