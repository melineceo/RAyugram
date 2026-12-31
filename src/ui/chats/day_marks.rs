//! HistoryInner::scrollDateCheck and ListWidget::enumerateDates.
//! The in-place and floating date are different positions of the same badge.
use super::{
    MSG_MARGIN_BOTTOM, MSG_SERVICE_MARGIN, day_pill_size, paint_day_pill_at, service_width,
};
use eframe::egui::{self, Pos2, Rect, Sense, Vec2};
use std::{sync::Arc, time::Duration};

#[derive(Default)]
pub(super) struct DayMarks {
    rows: Vec<(Rect, Arc<egui::Galley>)>,
}

#[derive(Clone, Default)]
struct ScrollDate {
    day: Option<String>,
    until: f64,
    crossed_day: bool,
}

impl ScrollDate {
    fn update(&mut self, now: f64, current: Option<&str>, delta: f32, list: bool) -> f64 {
        if now >= self.until {
            self.crossed_day = false;
        }
        match (self.day.as_deref(), current) {
            (Some(_), Some(_)) if delta < -0.5 => {
                self.until = now + if list { 1. } else { 0.8 };
                self.crossed_day = false;
            }
            (Some(prev), Some(next)) if delta > 0.5 => {
                if prev != next {
                    self.crossed_day = true;
                    self.until = now + 3.;
                } else if !self.crossed_day {
                    self.until = now;
                }
            }
            (_, None) | (None, _) => {
                self.until = now;
                self.crossed_day = false;
            }
            _ => {}
        }
        if current != self.day.as_deref() {
            self.day = current.map(str::to_owned);
        }
        (self.until - now).max(0.)
    }
}

fn badge_top(natural: f32, visible: f32, end: f32, height: f32) -> f32 {
    natural
        .max(visible + MSG_SERVICE_MARGIN[1])
        .min(end - height)
}

pub(super) fn jump_offset(top: f32, height: f32, viewport: f32) -> f32 {
    // The leading date belongs to the first item. A tall item starts at the top.
    (top - ((viewport - height) * 0.5).floor().max(0.)).max(0.)
}

pub(super) fn layout(ui: &mut egui::Ui, day: &str, wide: bool) -> (Rect, Arc<egui::Galley>) {
    let (galley, size) = day_pill_size(ui, day);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(
            service_width(ui.available_width(), wide),
            MSG_SERVICE_MARGIN[1] + size.y + MSG_SERVICE_MARGIN[3],
        ),
        Sense::hover(),
    );
    let origin = Pos2::new(
        area.center().x - size.x * 0.5,
        area.top() + MSG_SERVICE_MARGIN[1],
    );
    (Rect::from_min_size(origin, size), galley)
}

impl DayMarks {
    pub(super) fn reserve(&mut self, ui: &mut egui::Ui, day: &str, wide: bool) {
        self.rows.push(layout(ui, day, wide));
    }

    pub(super) fn paint(
        &self,
        ui: &egui::Ui,
        id: egui::Id,
        viewport: Rect,
        delta: f32,
        list: bool,
    ) {
        let count = self
            .rows
            .partition_point(|(r, _)| r.top() <= viewport.top() + MSG_SERVICE_MARGIN[1]);
        let current = count.checked_sub(1).map(|idx| self.rows[idx].1.text());
        let now = ui.input(|i| i.time);
        let remaining = ui.data_mut(|d| {
            d.get_temp_mut_or_default::<ScrollDate>(id)
                .update(now, current, delta, list)
        });
        if remaining > 0. {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(remaining));
        }
        let opacity = ui.ctx().animate_bool_with_time(
            id.with("fade"),
            remaining > 0.,
            crate::ui::power::interface_duration(ui.ctx(), 0.2),
        );
        let painter = ui.painter_at(viewport);
        for index in count.saturating_sub(1)..self.rows.len() {
            let (rect, galley) = &self.rows[index];
            if rect.top() >= viewport.bottom() {
                break;
            }
            let end = self.rows.get(index + 1).map_or(f32::INFINITY, |(next, _)| {
                next.top() - MSG_SERVICE_MARGIN[1] - MSG_MARGIN_BOTTOM
            });
            let top = badge_top(rect.top(), viewport.top(), end, rect.height());
            let alpha = if top < rect.bottom() { 1. } else { opacity };
            if alpha > 0. && top + rect.height() > viewport.top() {
                paint_day_pill_at(
                    &painter,
                    galley.clone(),
                    rect.size(),
                    rect.center().x,
                    top,
                    alpha,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_floating_date_at_rest_or_during_a_downward_scroll_within_one_day() {
        let mut state = ScrollDate::default();
        let day = Some("21 декабря");
        assert_eq!(state.update(1., day, 500., false), 0.);
        assert_eq!(state.update(2., day, 1., false), 0.);
        assert!((state.update(3., day, -7., false) - 0.8).abs() < 0.001);
        assert_eq!(state.update(3.1, day, 2., false), 0.);
        assert_eq!(state.update(4., day, -7., true), 1.);
        assert_eq!(state.update(5., day, 0., true), 0.);
        assert_eq!(state.update(6., Some("22 декабря"), 12., true), 3.);
        assert_eq!(state.update(8., Some("22 декабря"), 12., true), 1.);
        assert_eq!(state.update(9., Some("22 декабря"), 0., true), 0.);
    }

    #[test]
    fn badge_cannot_cover_the_next_day_and_scroll_respects_whole_item() {
        assert_eq!(badge_top(130., 78., 240., 25.), 130.);
        assert_eq!(badge_top(0., 78., 240., 25.), 88.);
        assert_eq!(badge_top(0., 78., 99., 25.), 74.);
        assert_eq!(jump_offset(200., 60., 101.), 180.);
        assert_eq!(jump_offset(200., 110., 101.), 200.);
        assert_eq!(jump_offset(10., 10., 101.), 0.);
    }
}
