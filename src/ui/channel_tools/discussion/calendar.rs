use chrono::{Datelike, Days, Local, Months, NaiveDate};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2, pos2, vec2};

use super::Discussion;
use crate::ui::{
    assets,
    theme::{color, semibold},
};

pub(in crate::ui::channel_tools) fn show(
    ui: &egui::Ui,
    thread: &Discussion,
    group_date: Option<i64>,
    month: &mut NaiveDate,
    year: &mut Option<i32>,
    pending: bool,
    error: Option<&str>,
) -> (bool, Option<NaiveDate>) {
    let date = |timestamp| {
        chrono::DateTime::from_timestamp(timestamp, 0)
            .map(|date| date.with_timezone(&Local).date_naive())
    };
    let oldest = NaiveDate::from_ymd_opt(2013, 8, 1).unwrap();
    let selected = thread
        .history
        .messages
        .back()
        .and_then(|message| date(message.timestamp))
        .unwrap_or_else(|| Local::now().date_naive());
    let latest = group_date.and_then(date).unwrap_or(selected).max(selected);
    pick(ui, "discussion-calendar", oldest..=latest, selected, month, year, pending, error)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ui) fn pick(
    ui: &egui::Ui,
    salt: &'static str,
    allowed: std::ops::RangeInclusive<NaiveDate>,
    selected: NaiveDate,
    month: &mut NaiveDate,
    year: &mut Option<i32>,
    pending: bool,
    error: Option<&str>,
) -> (bool, Option<NaiveDate>) {
    let (oldest, latest) = allowed.into_inner();
    let earliest_month = oldest.with_day(1).unwrap_or(oldest);
    let width = (ui.ctx().content_rect().width() - 16.).clamp(190., 364.);
    let body = crate::ui::window::body_rect(ui);
    let id = egui::Id::unique(salt);
    let mut picked = None;
    let mut closed = false;
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ui.ctx(), |ui| {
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
            let (rect, area) = ui.allocate_exact_size(vec2(width, 390.), Sense::hover());
            let cell = (rect.width() - 28.) / 7.;
            let center_x = |column: usize| rect.left() + 14. + cell * (column as f32 + 0.5);
            let title = year.map_or_else(
                || format!("{} {} г.", MONTHS[month.month0() as usize], month.year()),
                |year| format!("{year} г."),
            );
            let title_hit = ui.interact(
                Rect::from_min_max(
                    rect.min + vec2(20., 8.),
                    pos2(center_x(5) - 25., rect.top() + 52.),
                ),
                area.id.with("month-picker"),
                Sense::click(),
            );
            let triangle = rect.min + vec2(29., 32.);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    triangle + vec2(0., -3.),
                    triangle + vec2(5., 0.),
                    triangle + vec2(0., 3.),
                ],
                color("windowSubTextFg"),
                egui::Stroke::NONE,
            ));
            ui.painter().text(
                rect.min + vec2(41., 32.),
                Align2::LEFT_CENTER,
                title,
                semibold(16.),
                color("boxTitleFg"),
            );
            if title_hit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *year = year.is_none().then_some(month.year());
            }
            let first = month.with_day(1).unwrap_or(*month);
            let arrows = assets::load_adaptive_mask(
                ui.ctx(),
                "calendar-down",
                crate::ui::channel_tools::resource!("calendar_down"),
            );
            for (index, direction) in [-1, 1].into_iter().enumerate() {
                let next_month = if direction < 0 {
                    first.checked_sub_months(Months::new(1))
                } else {
                    first.checked_add_months(Months::new(1))
                };
                let next_month = next_month.filter(|date| (earliest_month..=latest).contains(date));
                let next_year = year
                    .map(|year| year + direction)
                    .filter(|year| (oldest.year()..=latest.year()).contains(year));
                let enabled = if year.is_some() {
                    next_year.is_some()
                } else {
                    next_month.is_some()
                };
                let center = pos2(center_x(index + 5), rect.top() + 32.);
                let response = ui.interact(
                    Rect::from_center_size(center, Vec2::splat(44.)),
                    area.id.with(("nav", index)),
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
                let uv = if direction < 0 {
                    Rect::from_min_max(pos2(0., 1.), pos2(1., 0.))
                } else {
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))
                };
                ui.painter().image(
                    arrows.id(),
                    Rect::from_center_size(center, Vec2::splat(16.)),
                    uv,
                    color(if enabled { "boxTitleFg" } else { "menuIconFg" }),
                );
                if response.clicked() {
                    if let Some(next) = next_year {
                        *year = Some(next);
                    } else if let Some(next) = next_month {
                        *month = next;
                    }
                }
            }
            if let Some(current_year) = *year {
                for (index, title) in MONTHS.into_iter().enumerate() {
                    let Some(day) = NaiveDate::from_ymd_opt(current_year, index as u32 + 1, 1)
                    else {
                        continue;
                    };
                    let center = pos2(
                        rect.left() + (index % 3) as f32 * rect.width() / 3. + rect.width() / 6.,
                        rect.top() + 106. + (index / 3) as f32 * 64.,
                    );
                    let enabled = (earliest_month..=latest).contains(&day);
                    let response = ui.interact(
                        Rect::from_center_size(center, vec2(rect.width() / 3., 42.)),
                        area.id.with(("month", index)),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    ui.painter().text(
                        center,
                        Align2::CENTER_CENTER,
                        title,
                        FontId::proportional(13.),
                        color(if enabled {
                            "windowFg"
                        } else {
                            "windowSubTextFg"
                        }),
                    );
                    if response.clicked() {
                        *month = day;
                        *year = None;
                    }
                }
            } else {
                for (column, label) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
                    .into_iter()
                    .enumerate()
                {
                    ui.painter().text(
                        pos2(center_x(column), rect.top() + 65.),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.),
                        color("boxTitleAdditionalFg"),
                    );
                }
                let weekday = u64::from(first.weekday().num_days_from_monday());
                let last = first.checked_add_months(Months::new(1)).unwrap_or(first);
                let next_week = u64::from((7 - last.weekday().num_days_from_monday()) % 7);
                let from = first.checked_sub_days(Days::new(weekday)).unwrap_or(first);
                let latest_start = last
                    .checked_add_days(Days::new(next_week))
                    .and_then(|last| last.checked_sub_days(Days::new(42)));
                let from = if first>earliest_month && first.month() == latest.month() && first.year() == latest.year() {
                    latest_start.map_or(from, |date| date.min(from))
                } else {
                    from
                };
                for index in 0..42 {
                    let Some(day) = from.checked_add_days(Days::new(index as u64)) else {
                        continue;
                    };
                    let center = pos2(
                        center_x(index % 7),
                        rect.top() + 116. + (index / 7) as f32 * 40.,
                    );
                    let enabled = !pending && (oldest..=latest).contains(&day);
                    let response = ui.interact(
                        Rect::from_center_size(center, Vec2::splat(34.)),
                        area.id.with(("day", day)),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    if day == selected || enabled && response.hovered() {
                        ui.painter().circle_filled(
                            center,
                            17.,
                            color(if day == selected {
                                "msgOutBg"
                            } else {
                                "windowBgOver"
                            }),
                        );
                    }
                    ui.painter().text(
                        center,
                        Align2::CENTER_CENTER,
                        day.day(),
                        FontId::proportional(13.),
                        color(
                            if day.month() == month.month() && (oldest..=latest).contains(&day) {
                                "windowFg"
                            } else {
                                "boxTitleAdditionalFg"
                            },
                        ),
                    );
                    if response.clicked() {
                        picked = Some(day);
                    }
                }
            }
            if pending {
                egui::Spinner::new().size(16.).paint_at(
                    ui,
                    Rect::from_center_size(rect.left_bottom() + vec2(30., -27.), Vec2::splat(16.)),
                );
            } else if let Some(error) = error {
                ui.painter_at(rect.shrink(12.)).text(
                    rect.left_bottom() + vec2(20., -27.),
                    Align2::LEFT_CENTER,
                    error,
                    FontId::proportional(12.),
                    color("attentionButtonFg"),
                );
            }
            closed = ui
                .put(
                    Rect::from_center_size(rect.right_bottom() - vec2(55., 27.), vec2(88., 36.)),
                    egui::Button::new(
                        egui::RichText::new("Закрыть")
                            .size(14.)
                            .color(color("lightButtonFg")),
                    )
                    .frame(false),
                )
                .clicked();
        });
    (closed || modal.should_close(), picked)
}
