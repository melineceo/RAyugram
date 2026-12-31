use eframe::egui::{self, Align2, FontId, Rect, Sense, vec2};
use grammers_tl_types::{enums, types};

use crate::ui::{
    appearance::{divider_bar, divider_text, no_icon_settings_row, toggle_at, toggle_row},
    theme::{color, semibold},
};

use super::{Query, RAyugramApp, Request, header, load_or_retry, request, show_error};

const DAY: i32 = 24 * 60;
const WEEK: i32 = DAY * 7;
const NIGHT: i32 = 6 * 60;
const DAYS: [&str; 7] = [
    "Понедельник",
    "Вторник",
    "Среда",
    "Четверг",
    "Пятница",
    "Суббота",
    "Воскресенье",
];
type Interval = (i32, i32);

#[derive(Clone)]
pub struct Draft {
    enabled: bool,
    timezone: String,
    days: [Vec<Interval>; 7],
    original: Option<types::BusinessWorkHours>,
    changed: bool,
    modal: Option<Modal>,
}

#[derive(Clone)]
enum Modal {
    Zone {
        initial: bool,
    },
    Day {
        index: usize,
        periods: Vec<Interval>,
        time: Option<TimePick>,
    },
}

#[derive(Clone)]
struct TimePick {
    index: usize,
    opening: bool,
    value: i32,
    low: i32,
    high: i32,
}

impl Draft {
    pub fn new(hours: Option<types::BusinessWorkHours>) -> Self {
        let mut days: [Vec<_>; 7] = Default::default();
        if let Some(hours) = &hours {
            for enums::BusinessWeeklyOpen::Open(period) in &hours.weekly_open {
                let mut start = period.start_minute.clamp(0, WEEK);
                let end = period.end_minute.clamp(0, WEEK + DAY);
                while start < end {
                    let day = start / DAY;
                    let base = day * DAY;
                    let boundary = base + DAY;
                    let stop = if start > base && end <= boundary + NIGHT {
                        end
                    } else {
                        end.min(boundary)
                    };
                    days[(day % 7) as usize].push((start - base, stop - base));
                    start = stop;
                }
            }
            for periods in &mut days {
                *periods = merged(std::mem::take(periods));
            }
        }
        Self {
            enabled: hours.is_some(),
            timezone: hours
                .as_ref()
                .map_or_else(String::new, |hours| hours.timezone_id.clone()),
            days,
            original: hours,
            changed: false,
            modal: None,
        }
    }

    fn intervals(&self) -> Vec<Interval> {
        merged(
            self.days
                .iter()
                .enumerate()
                .flat_map(|(day, periods)| {
                    let start = day as i32 * DAY;
                    periods
                        .iter()
                        .map(move |(from, to)| (start + from, start + to))
                })
                .collect(),
        )
    }

    pub fn save(mut self, app: &mut RAyugramApp) {
        if !self.changed || app.store_settings.pending.contains_key(&Query::WorkHours) {
            return;
        }
        let intervals = self.intervals();
        let hours = (self.enabled && !intervals.is_empty()).then(|| types::BusinessWorkHours {
            open_now: false,
            timezone_id: self.timezone.clone(),
            weekly_open: intervals
                .into_iter()
                .map(|(start_minute, end_minute)| {
                    types::BusinessWeeklyOpen {
                        start_minute,
                        end_minute,
                    }
                    .into()
                })
                .collect(),
        });
        self.modal = None;
        if hours
            .as_ref()
            .is_some_and(|hours| hours.timezone_id.is_empty() || hours.weekly_open.len() > 28)
        {
            app.store_settings.unsaved_hours = Some(self);
            app.store_settings.error.insert(
                Query::WorkHours,
                "Выберите часовой пояс и укажите до 28 интервалов.".into(),
            );
            return;
        }
        if !same_hours(hours.as_ref(), self.original.as_ref()) {
            app.store_settings.unsaved_hours = Some(self);
            request(app, Query::WorkHours, Request::SaveWorkHours(hours));
        } else {
            app.store_settings.unsaved_hours = None;
            app.store_settings.error.remove(&Query::WorkHours);
        }
    }
}

fn same_hours(a: Option<&types::BusinessWorkHours>, b: Option<&types::BusinessWorkHours>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.timezone_id == b.timezone_id && a.weekly_open == b.weekly_open,
        _ => false,
    }
}

fn merged(mut values: Vec<Interval>) -> Vec<Interval> {
    values.sort_unstable();
    let mut result: Vec<Interval> = Vec::with_capacity(values.len());
    for (start, end) in values.into_iter().filter(|(start, end)| start < end) {
        match result.last_mut() {
            Some(last) if last.1 >= start => last.1 = last.1.max(end),
            _ => result.push((start, end)),
        }
    }
    result
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    header::show(
        ui,
        &mut app.store_settings.business_header,
        header::Art::Hours,
        "Включите, чтобы клиенты видели Ваш график работы.",
    );
    let pending = app.store_settings.pending.contains_key(&Query::WorkHours);
    ui.add_space(6.);
    if toggle_row(ui, "Показывать часы работы", &mut draft.enabled, !pending) {
        draft.changed = true;
    }
    ui.add_space(6.);
    if app.store_settings.business_zones.is_none()
        && !app
            .store_settings
            .error
            .contains_key(&Query::BusinessTimezones)
    {
        request(app, Query::BusinessTimezones, Request::BusinessTimezones);
    }
    if draft.enabled {
        divider_bar(ui);
        ui.add_space(6.);
        for (index, name) in DAYS.iter().enumerate() {
            let mut enabled = !draft.days[index].is_empty();
            let status = match draft.days[index].as_slice() {
                [] => "Закрыто".into(),
                [(0, end)] if *end >= DAY - 1 => "Круглосуточно".into(),
                periods => periods
                    .iter()
                    .map(|(start, end)| format!("{} – {}", clock(*start), clock(*end)))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            let width = ui.available_width();
            let (row, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
            let text = Rect::from_min_max(row.min, row.max - vec2(70., 0.));
            let edit = ui.interact(
                text,
                ui.scope_id().with(("weekday", index)),
                if pending {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            if edit.hovered() && !pending {
                ui.painter().rect_filled(text, 0, color("windowBgOver"));
            }
            let paint = ui.painter().with_clip_rect(text.shrink2(vec2(1., 0.)));
            for (offset, size, label, ink) in [
                (5., 14., *name, "windowFg"),
                (25., 13., status.as_str(), "windowSubTextFg"),
            ] {
                paint.text(
                    row.left_top() + vec2(22., offset),
                    Align2::LEFT_TOP,
                    label,
                    FontId::proportional(size),
                    color(ink),
                );
            }
            ui.painter().rect_filled(
                Rect::from_min_size(row.right_top() + vec2(-71., 6.), vec2(1., 36.)),
                0,
                color("windowBgOver"),
            );
            let toggle = Rect::from_center_size(row.right_center() - vec2(36., 0.), vec2(32., 18.));
            if toggle_at(
                ui,
                toggle,
                ui.scope_id().with(("workday-toggle", index)),
                &mut enabled,
                !pending,
            ) {
                draft.days[index] = if enabled { vec![(0, DAY)] } else { Vec::new() };
                draft.changed = true;
            }
            if edit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                draft.modal = Some(Modal::Day {
                    index,
                    periods: draft.days[index].clone(),
                    time: None,
                });
            }
        }
        ui.add_space(6.);
        divider_bar(ui);
        ui.add_space(6.);
        if let Some(zones) = &app.store_settings.business_zones
            && draft.timezone.is_empty()
        {
            let local = chrono::Local::now().offset().local_minus_utc();
            if let Some(zone) = zones
                .iter()
                .min_by_key(|zone| (local - zone.utc_offset).abs())
            {
                draft.timezone.clone_from(&zone.id);
            }
        }
        let timezone = app
            .store_settings
            .business_zones
            .as_ref()
            .and_then(|zones| zones.iter().find(|zone| zone.id == draft.timezone))
            .map(timezone_label)
            .unwrap_or_else(|| draft.timezone.clone());
        if no_icon_settings_row(ui, "Часовой пояс", Some(&timezone), !pending).clicked()
        {
            draft.modal = Some(Modal::Zone { initial: true });
        }
        ui.add_space(6.);
    }
    show_error(ui, app, Query::WorkHours);
    if let Some(mut modal) = draft.modal.take() {
        let stay = match &mut modal {
            Modal::Zone { initial } => zone_modal(ui, app, draft, initial),
            Modal::Day {
                index,
                periods,
                time,
            } => {
                let (close, save) = if let Some(current) = time {
                    let (close, save) = time_modal(ui, current);
                    if save {
                        let pair = &mut periods[current.index];
                        *if current.opening {
                            &mut pair.0
                        } else {
                            &mut pair.1
                        } = current.value;
                    }
                    if close {
                        *time = None;
                    }
                    (false, false)
                } else {
                    day_modal(ui, *index, periods, time)
                };
                if save && draft.days[*index] != *periods {
                    draft.days[*index] = std::mem::take(periods);
                    draft.changed = true;
                }
                !close
            }
        };
        if stay {
            draft.modal = Some(modal);
        }
    }
}

fn timezone_label(zone: &types::Timezone) -> String {
    let offset = zone.utc_offset / 60;
    let sign = if offset < 0 { '-' } else { '+' };
    format!(
        "(UTC{sign}{}:{:02}) {}",
        offset.abs() / 60,
        offset.abs() % 60,
        zone.name
    )
}

fn clock(time: i32) -> String {
    let min = time % DAY;
    format!(
        "{:02}:{:02}{}",
        min / 60,
        min % 60,
        if time >= DAY { " (+1 день)" } else { "" }
    )
}

fn zone_modal(ui: &egui::Ui, app: &mut RAyugramApp, draft: &mut Draft, initial: &mut bool) -> bool {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 16.).clamp(220., 364.);
    let height = (screen.height() - 125.).clamp(100., 364.);
    let modal = egui::Modal::new(egui::Id::unique("business-hours-timezone"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            let (header, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
            ui.painter().text(
                header.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                "Часовой пояс",
                semibold(17.),
                color("boxTitleFg"),
            );
            if let Some(zones) = &app.store_settings.business_zones {
                let mut selected = None;
                let mut scroll = egui::ScrollArea::vertical().max_height(height);
                if std::mem::take(initial)
                    && let Some(index) = zones.iter().position(|zone| zone.id == draft.timezone)
                {
                    scroll =
                        scroll.vertical_scroll_offset((index as f32 * 32. - height / 2.).max(0.));
                }
                scroll.show_rows(ui, 32., zones.len(), |ui, visible| {
                    for zone in &zones[visible] {
                        let (row, response) =
                            ui.allocate_exact_size(vec2(width, 32.), Sense::click());
                        let chosen = draft.timezone == zone.id;
                        if response.hovered() {
                            ui.painter().rect_filled(row, 0., color("windowBgOver"));
                        }
                        let center = row.left_center() + vec2(33., 0.);
                        ui.painter().circle_stroke(
                            center,
                            9.,
                            egui::Stroke::new(
                                1.5,
                                color(if chosen {
                                    "windowBgActive"
                                } else {
                                    "checkboxFg"
                                }),
                            ),
                        );
                        if chosen {
                            ui.painter()
                                .circle_filled(center, 5., color("windowBgActive"));
                        }
                        ui.painter().text(
                            row.left_center() + vec2(53., 0.),
                            Align2::LEFT_CENTER,
                            timezone_label(zone),
                            FontId::proportional(14.),
                            color("windowFg"),
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            selected = Some(zone.id.clone());
                            ui.close();
                        }
                    }
                });
                if let Some(zone) = selected
                    && draft.timezone != zone
                {
                    draft.timezone = zone;
                    draft.changed = true;
                }
            } else {
                load_or_retry(
                    ui,
                    app,
                    Query::BusinessTimezones,
                    Request::BusinessTimezones,
                );
            }
            ui.allocate_ui_with_layout(
                vec2(width, 54.),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(24.);
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Закрыть")
                                    .color(color("windowActiveTextFg"))
                                    .font(semibold(14.)),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        ui.close();
                    }
                },
            );
        });
    !modal.should_close()
}

fn day_modal(
    ui: &egui::Ui,
    index: usize,
    periods: &mut Vec<Interval>,
    time: &mut Option<TimePick>,
) -> (bool, bool) {
    let mut save = false;
    let width = (ui.ctx().content_rect().width() - 16.).clamp(220., 364.);
    let modal = egui::Modal::new(egui::Id::unique("business-hours-day"))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            let (header, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
            ui.painter().text(
                header.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                DAYS[index],
                semibold(17.),
                color("boxTitleFg"),
            );
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 162.).clamp(100., 350.))
                .show(ui, |ui| {
                    let mut remove = None;
                    let count = periods.len();
                    for i in 0..count {
                        let low = if i == 0 { 0 } else { periods[i - 1].1 + 1 };
                        let high = if i + 1 == count {
                            DAY + NIGHT
                        } else {
                            periods[i + 1].0 - 1
                        };
                        let (start, end) = periods[i];
                        divider_bar(ui);
                        ui.add_space(6.);
                        if no_icon_settings_row(ui, "Начало", Some(&clock(start)), true).clicked()
                        {
                            *time = Some(TimePick {
                                index: i,
                                opening: true,
                                value: start,
                                low: low.min(start),
                                high: (end - 1).min(DAY - 1),
                            });
                        }
                        if no_icon_settings_row(ui, "Окончание", Some(&clock(end)), true).clicked()
                        {
                            *time = Some(TimePick {
                                index: i,
                                opening: false,
                                value: end,
                                low: start + 1,
                                high: high.max(end),
                            });
                        }
                        let (item, _) = ui.allocate_exact_size(vec2(width, 38.), Sense::hover());
                        let action = ui.interact(
                            item,
                            ui.scope_id().with(("remove-period", i)),
                            Sense::click(),
                        );
                        if action.hovered() {
                            ui.painter().rect_filled(item, 0, color("windowBgOver"));
                        }
                        ui.painter().text(
                            item.left_center() + vec2(22., 0.),
                            Align2::LEFT_CENTER,
                            "Удалить",
                            FontId::proportional(14.),
                            color("attentionButtonFg"),
                        );
                        if action
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        ui.add_space(6.);
                    }
                    if let Some(i) = remove {
                        periods.remove(i);
                    }
                    let next = periods
                        .last()
                        .map_or(8 * 60, |(_, end)| (end + 30).min(DAY - 30).max(end + 1));
                    if periods.len() < 28
                        && next < DAY
                        && no_icon_settings_row(ui, "Добавить часы работы", None, true).clicked()
                    {
                        let end = if periods.is_empty() {
                            20 * 60
                        } else {
                            next + 4 * 60
                        };
                        periods.push((next, end));
                    }
                });
            divider_text(ui, "Укажите время работы в этот день.");
            save = buttons(ui);
        });
    (modal.should_close(), save)
}

fn time_modal(ui: &egui::Ui, time: &mut TimePick) -> (bool, bool) {
    let mut save = false;
    let modal = egui::Modal::new(egui::Id::unique("business-hours-time"))
        .frame(
            egui::Frame::new()
                .fill(color("boxBg"))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(24, 6)),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(272.);
            let (area, _) = ui.allocate_exact_size(vec2(272., 200.), Sense::hover());
            let center = area.center();
            for delta in [-20., 20.] {
                let line = area.x_range();
                ui.painter().hline(
                    line,
                    center.y + delta,
                    egui::Stroke::new(1., color("activeLineFg")),
                );
            }
            let mut adjustment = 0;
            let hovered = ui.rect_contains_pointer(area);
            if hovered {
                let scroll = ui.input_mut(|input| {
                    let y = input.smooth_scroll_delta.y;
                    input.smooth_scroll_delta.y = 0.;
                    y
                });
                let hour =
                    ui.input(|input| input.pointer.hover_pos().is_some_and(|p| p.x < center.x));
                if scroll.abs() >= 1. {
                    adjustment -= scroll.signum() as i32 * if hour { 60 } else { 1 };
                }
            }
            adjustment += ui.input_mut(|input| {
                let pressed = |input: &mut egui::InputState, key| {
                    input.consume_key(egui::Modifiers::NONE, key) as i32
                };
                (pressed(input, egui::Key::ArrowDown) - pressed(input, egui::Key::ArrowUp)) * 60
                    + pressed(input, egui::Key::ArrowRight)
                    - pressed(input, egui::Key::ArrowLeft)
            });
            for row in -2_i32..=2 {
                for (side, step) in [(-1., 60), (1., 1)] {
                    let value = time.value + row * step;
                    if !(time.low..=time.high).contains(&value) {
                        continue;
                    }
                    let position = center + vec2(side * 43., 40. * row as f32);
                    let hit = Rect::from_center_size(position, vec2(84., 40.));
                    let response =
                        ui.interact(hit, ui.scope_id().with((step, row)), Sense::click());
                    let label = if step == 60 && value >= DAY {
                        format!("След. день, {:02}", (value % DAY) / 60)
                    } else if step == 60 {
                        format!("{:02}", value / 60)
                    } else {
                        format!("{:02}", value % 60)
                    };
                    ui.painter().text(
                        center + vec2(side * 4., 40. * row as f32),
                        if step == 60 {
                            Align2::RIGHT_CENTER
                        } else {
                            Align2::LEFT_CENTER
                        },
                        label,
                        FontId::proportional(14.),
                        color("windowFg").gamma_multiply(1. - row.abs() as f32 * 0.36),
                    );
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        adjustment += row * step;
                    }
                }
            }
            time.value = (time.value + adjustment).clamp(time.low, time.high);
            save = buttons(ui);
        });
    (modal.should_close(), save)
}

fn buttons(ui: &mut egui::Ui) -> bool {
    let mut save = false;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 54.),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.add_space(18.);
            for (text, commit) in [("Сохранить", true), ("Отмена", false)] {
                let label = egui::RichText::new(text)
                    .color(color("windowActiveTextFg"))
                    .font(semibold(14.));
                if ui
                    .add(
                        egui::Button::new(label)
                            .frame(false)
                            .min_size(vec2(84., 36.)),
                    )
                    .clicked()
                {
                    save = commit;
                    ui.close();
                }
            }
        },
    );
    save
}

#[test]
fn overnight_and_full_days_keep_their_weekly_minutes() {
    let input = [(0, DAY - 1), (DAY, 3 * DAY), (WEEK - 120, WEEK + 90)];
    let data = types::BusinessWorkHours {
        open_now: true,
        timezone_id: "Europe/Moscow".into(),
        weekly_open: input
            .into_iter()
            .map(|(start_minute, end_minute)| {
                types::BusinessWeeklyOpen {
                    start_minute,
                    end_minute,
                }
                .into()
            })
            .collect(),
    };
    let draft = Draft::new(Some(data));
    assert_eq!(draft.days[6], [(DAY - 120, DAY + 90)]);
    assert_eq!(draft.days[2], [(0, DAY)]);
    assert_eq!(draft.intervals(), input);
}
