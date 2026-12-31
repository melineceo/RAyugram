//! CalendarBox with exportCalendarSizes and the separate month/year drums.
use super::{
    controls::{buttons, outside, panel_box},
    *,
};
use crate::ui::{assets, drum};
use chrono::{Datelike, Days, Months, TimeZone};

const MONTHS: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];

pub(super) fn unix(day: NaiveDate, hour: u32, minute: u32) -> Option<i64> {
    let t = day.and_hms_opt(hour, minute, 0)?;
    // For time zones skipping midnight, use the first actual instant of the day.
    (0..=180).find_map(|n| {
        let d = t.checked_add_signed(chrono::Duration::minutes(n))?;
        if d.date() != day {
            return None;
        }
        Local
            .from_local_datetime(&d)
            .earliest()
            .map(|v| v.timestamp())
    })
}

pub(super) struct Calendar {
    end: End,
    min: NaiveDate,
    max: NaiveDate,
    selected: NaiveDate,
    month: NaiveDate,
    first: NaiveDate,
    bottom: f32,
    scroll: f32,
    picker: Option<(i32, i32)>,
}

fn monday(day: NaiveDate) -> NaiveDate {
    day.checked_sub_days(Days::new(day.weekday().num_days_from_monday().into()))
        .unwrap_or(day)
}
fn start(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

impl Calendar {
    pub(super) fn new(end: End, options: &Options) -> Self {
        let min = (end == End::Till)
            .then(|| End::From.local(options))
            .flatten()
            .map_or_else(
                || NaiveDate::from_ymd_opt(2013, 8, 1).unwrap(),
                |v| v.date_naive(),
            );
        let max = (end == End::From)
            .then(|| End::Till.local(options))
            .flatten()
            .map_or_else(|| Local::now().date_naive(), |v| v.date_naive())
            .max(min);
        let selected = end.local(options).map_or_else(
            || {
                if end == End::Till && options.from.is_some() {
                    min
                } else {
                    max
                }
            },
            |v| v.date_naive().clamp(min, max),
        );
        let first = monday(start(min));
        let last = start(max)
            .checked_add_months(Months::new(1))
            .and_then(|d| d.pred_opt())
            .unwrap_or(max);
        let weeks = (monday(last) - first).num_weeks() + 1;
        let mut calendar = Self {
            end,
            min,
            max,
            selected,
            first,
            bottom: (weeks - 6).max(0) as f32 * 38.,
            scroll: 0.,
            picker: None,
            month: start(selected),
        };
        calendar.jump(selected);
        calendar
    }
    fn jump(&mut self, d: NaiveDate) {
        self.month = start(d.clamp(self.min, self.max));
        self.scroll =
            (((monday(self.month) - self.first).num_weeks() as f32) * 38.).clamp(0., self.bottom);
    }
    pub(super) fn back(&mut self) -> bool {
        self.picker.take().is_some()
    }

    fn choose_month(&mut self, ui: &mut Ui, r: Rect, mut year: i32, mut month: i32) {
        let body = super::controls::panel_body(r);
        ui.painter().rect_filled(body, 0., color("layerBg"));
        let box_area = super::controls::centered_panel(r, vec2(364., 262.));
        ui.painter().rect_filled(box_area, 6., color("boxBg"));
        let strip = Rect::from_min_size(box_area.min + vec2(24., 8.), vec2(316., 200.));
        let column = |n: f32| Rect::from_min_size(strip.min + vec2(n * 158., 0.), vec2(158., 200.));
        let key = drum::key_delta(ui);
        year = drum::drum(
            ui,
            column(1.),
            "years",
            year,
            self.min.year()..=self.max.year(),
            key,
            |v| v.to_string(),
        );
        let low = if year == self.min.year() {
            self.min.month() as i32
        } else {
            1
        };
        let high = if year == self.max.year() {
            self.max.month() as i32
        } else {
            12
        };
        month = drum::drum(ui, column(0.), "months", month, low..=high, 0, |v| {
            MONTHS[v as usize - 1].to_string()
        });
        drum::lines(ui, strip);
        if let Some(save) = buttons(ui, box_area, "Показать") {
            self.picker = None;
            if save && let Some(d) = NaiveDate::from_ymd_opt(year, month as u32, 1) {
                self.jump(d);
            }
        } else {
            self.picker = Some((year, month));
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, rect: Rect, options: &mut Options) -> bool {
        if let Some((year, month)) = self.picker {
            self.choose_month(ui, rect, year, month);
            return false;
        }
        let r = panel_box(ui, rect, 378., "");
        let title = ui
            .interact(
                Rect::from_min_size(r.min + vec2(15., 8.), vec2(196., 46.)),
                ui.scope_id().with("month-picker"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = r.min + vec2(26., 32.);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![p - vec2(0., 3.), p + vec2(5., 0.), p + vec2(0., 3.)],
            color("windowSubTextFg"),
            egui::Stroke::NONE,
        ));
        ui.painter().text(
            p + vec2(12., 0.),
            Align2::LEFT_CENTER,
            format!(
                "{} {} г.",
                MONTHS[self.month.month0() as usize],
                self.month.year()
            ),
            semibold(16.),
            color("boxTitleFg"),
        );
        if title.clicked() {
            self.picker = Some((self.month.year(), self.month.month() as i32));
        }
        let arrow = assets::load_adaptive_mask(
            ui.ctx(),
            "calendar-down",
            crate::ui::channel_tools::resource!("calendar_down"),
        );
        for prev in [true, false] {
            let enabled = if prev {
                self.month > start(self.min)
            } else {
                self.month < start(self.max)
            };
            let keys = if prev {
                [Key::ArrowLeft, Key::ArrowUp, Key::PageUp]
            } else {
                [Key::ArrowRight, Key::ArrowDown, Key::PageDown]
            };
            let center = r.min + vec2(if prev { 238. } else { 286. }, 32.);
            let response = ui.interact(
                Rect::from_center_size(center, Vec2::splat(44.)),
                ui.scope_id().with(("month", prev)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if enabled && response.hovered() {
                ui.painter()
                    .circle_filled(center, 22., color("windowBgOver"));
            }
            let uv = if prev {
                Rect::from_min_max(egui::pos2(0., 1.), egui::pos2(1., 0.))
            } else {
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.))
            };
            ui.painter().image(
                arrow.id(),
                Rect::from_center_size(center, Vec2::splat(16.)),
                uv,
                color(if enabled { "boxTitleFg" } else { "menuIconFg" }),
            );
            if ui.input(|i| i.key_pressed(if prev { Key::Home } else { Key::End })) {
                self.jump(if prev { self.min } else { self.max });
            } else if enabled
                && (response.clicked() || ui.input(|i| keys.iter().any(|key| i.key_pressed(*key))))
            {
                if let Some(date) = if prev {
                    self.month.checked_sub_months(Months::new(1))
                } else {
                    self.month.checked_add_months(Months::new(1))
                } {
                    self.jump(date);
                }
            }
        }
        let x = |n: usize| r.left() + 35. + 42. * n as f32;
        for (i, label) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
            .into_iter()
            .enumerate()
        {
            super::label(
                ui,
                egui::pos2(x(i), r.top() + 65.),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.),
                color("boxTitleAdditionalFg"),
            );
        }
        let grid = Rect::from_min_size(r.min + vec2(0., 96.), vec2(320., 228.));
        let mut updated = false;
        if ui.rect_contains_pointer(grid) {
            let delta = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            if delta != 0. {
                self.scroll = (self.scroll - delta).clamp(0., self.bottom);
                updated = true;
            }
        }
        if self.bottom > 0. {
            let track = Rect::from_min_size(grid.right_top() + vec2(-5., 3.), vec2(2., 222.));
            let thumb = (222. * 228. / (228. + self.bottom)).max(20.);
            let handle = ui.interact(
                track.expand2(vec2(3., 0.)),
                ui.scope_id().with("date-scroll"),
                Sense::click_and_drag(),
            );
            if let Some(at) = handle.interact_pointer_pos() {
                self.scroll = self.bottom
                    * ((at.y - track.top() - thumb / 2.) / (222. - thumb)).clamp(0., 1.);
                updated = true;
            }
            ui.painter().rect_filled(track, 1., color("scrollBg"));
            let top = track.min + vec2(0., (222. - thumb) * self.scroll / self.bottom);
            ui.painter().rect_filled(
                Rect::from_min_size(top, vec2(2., thumb)),
                1.,
                color("scrollBarBg"),
            );
        }
        let week = (self.scroll / 38.).floor() as u64;
        if updated && let Some(day) = self.first.checked_add_days(Days::new(7 * week + 21)) {
            self.month = start(day.clamp(self.min, self.max));
        }
        let painter = ui.painter_at(grid);
        for index in 0..49 {
            let center = egui::pos2(
                x(index % 7),
                grid.top() + 19. + (index / 7) as f32 * 38. - (self.scroll % 38.).round(),
            );
            let hit = Rect::from_center_size(center, Vec2::splat(34.)).intersect(grid);
            if !hit.is_positive() {
                continue;
            }
            let Some(day) = self
                .first
                .checked_add_days(Days::new(7 * week + index as u64))
            else {
                continue;
            };
            let enabled = (self.min..=self.max).contains(&day);
            let response = ui.interact(
                hit,
                ui.scope_id().with(("day", day)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if self.selected == day || enabled && response.hovered() {
                painter.circle_filled(
                    center,
                    16.,
                    color(if self.selected == day {
                        "msgOutBg"
                    } else {
                        "windowBgOver"
                    }),
                );
            }
            let active = self.selected == day || enabled && day.month() == self.month.month();
            painter.text(
                center,
                Align2::CENTER_CENTER,
                day.day(),
                FontId::proportional(13.),
                color(if active {
                    "windowFg"
                } else {
                    "boxTitleAdditionalFg"
                }),
            );
            if enabled
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                && let Some(date) = unix(day, 0, 0)
            {
                self.end.set(options, Some(date));
                return true;
            }
        }
        let bottom = Rect::from_min_size(r.left_bottom() - vec2(0., 54.), vec2(r.width(), 54.));
        if footer(ui, bottom, r.left() + 106., "Сбросить", true).0 {
            self.end.set(options, None);
            return true;
        }
        footer(ui, bottom, r.right() - 10., "Закрыть", true).0 || outside(ui, r)
    }
}
