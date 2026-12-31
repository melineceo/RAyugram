use chrono::{DateTime, Duration, Local, NaiveDateTime, TimeZone};
use eframe::egui;
use grammers_tl_types::{
    enums::BusinessAwayMessageSchedule as Schedule, types::BusinessAwayMessageScheduleCustom,
};

use crate::{
    telegram::store_settings::{Audience, AutomationChange, Business},
    ui::appearance::{
        divider_bar, divider_text, no_icon_settings_row, subsection_title, toggle_row,
    },
};

use super::{
    Query, RAyugramApp, Request, audience, field, header, load_or_retry, quick, request, show_error,
};

#[derive(Clone, Copy, PartialEq)]
enum Period {
    Always,
    AfterHours,
    Custom,
}

enum Mode {
    Greeting(i32),
    Away {
        period: Period,
        start: String,
        end: String,
        offline: bool,
    },
}

pub struct Draft {
    mode: Mode,
    enabled: bool,
    shortcut: Option<i32>,
    pub(super) audience: Audience,
    pub(super) audience_ui: audience::Draft,
    quick: Option<quick::Draft>,
}

impl Draft {
    pub(super) fn greeting(data: &Business) -> Self {
        let current = data.greeting.as_ref();
        Self {
            mode: Mode::Greeting(current.map_or(7, |saved| saved.no_activity_days)),
            enabled: current.is_some(),
            shortcut: current.map(|saved| saved.shortcut_id),
            audience: current
                .map(|saved| Audience::from_messages(&saved.recipients))
                .unwrap_or_default(),
            audience_ui: Default::default(),
            quick: None,
        }
    }

    pub(super) fn away(data: &Business) -> Self {
        let current = data.away.as_ref();
        let now = Local::now();
        let format = |seconds| {
            DateTime::from_timestamp(i64::from(seconds), 0)
                .map(|date| date.with_timezone(&Local))
                .unwrap_or(now)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        };
        let (period, start, end) = match current.map(|saved| &saved.schedule) {
            Some(Schedule::Custom(value)) => (
                Period::Custom,
                format(value.start_date),
                format(value.end_date),
            ),
            value => (
                if matches!(value, Some(Schedule::OutsideWorkHours)) {
                    Period::AfterHours
                } else {
                    Period::Always
                },
                now.format("%d.%m.%Y %H:%M").to_string(),
                (now + Duration::days(1))
                    .format("%d.%m.%Y %H:%M")
                    .to_string(),
            ),
        };
        Self {
            mode: Mode::Away {
                period,
                start,
                end,
                offline: current.is_some_and(|saved| saved.offline_only),
            },
            enabled: current.is_some(),
            shortcut: current.map(|saved| saved.shortcut_id),
            audience: current
                .map(|saved| Audience::from_messages(&saved.recipients))
                .unwrap_or_default(),
            audience_ui: Default::default(),
            quick: None,
        }
    }

    pub(super) fn title(&self) -> &'static str {
        match (&self.mode, self.quick.is_some()) {
            (Mode::Greeting(_), false) => "Приветствие",
            (Mode::Away { .. }, false) => "«Нет на месте»",
            (_, true) => "Быстрые ответы",
        }
    }

    pub(super) fn back(&mut self) -> bool {
        if self.quick.as_mut().is_some_and(quick::Draft::close_dialog) {
            return true;
        }
        self.quick.take().is_some()
    }

    pub(super) fn save(self, app: &mut RAyugramApp) {
        let name = self.reserved_name();
        let current = shortcut(app, &self, name).map(|(id, _)| id);
        if let Some(change) = self.pending_change(app, current) {
            request(
                app,
                Query::BusinessAutomation,
                Request::SaveAutomation(change),
            );
        }
    }

    fn reserved_name(&self) -> &'static str {
        match self.mode {
            Mode::Greeting(_) => "hello",
            Mode::Away { .. } => "away",
        }
    }

    fn pending_change(&self, app: &RAyugramApp, shortcut: Option<i32>) -> Option<AutomationChange> {
        let data = app.store_settings.business.as_ref()?;
        let change = self.change(shortcut)?;
        (!change.is_current(data)).then_some(change)
    }

    fn change(&self, shortcut: Option<i32>) -> Option<AutomationChange> {
        if !self.enabled {
            return Some(match self.mode {
                Mode::Greeting(_) => AutomationChange::Greeting(None),
                Mode::Away { .. } => AutomationChange::Away(None),
            });
        }
        let id = shortcut?;
        if !self.audience.valid() {
            return None;
        }
        let audience = self.audience.clone();
        Some(match &self.mode {
            Mode::Greeting(days) => AutomationChange::Greeting(Some((id, audience, *days))),
            Mode::Away {
                period,
                start,
                end,
                offline,
            } => {
                let schedule = match period {
                    Period::Always => Schedule::Always,
                    Period::AfterHours => Schedule::OutsideWorkHours,
                    Period::Custom => {
                        let start_date = timestamp(start)?;
                        let end_date = timestamp(end)?;
                        if end_date <= start_date {
                            return None;
                        }
                        Schedule::Custom(BusinessAwayMessageScheduleCustom {
                            start_date,
                            end_date,
                        })
                    }
                };
                AutomationChange::Away(Some((id, audience, schedule, *offline)))
            }
        })
    }
}

fn timestamp(value: &str) -> Option<i32> {
    let naive = NaiveDateTime::parse_from_str(value.trim(), "%d.%m.%Y %H:%M").ok()?;
    i32::try_from(Local.from_local_datetime(&naive).single()?.timestamp()).ok()
}

fn shortcut(app: &RAyugramApp, draft: &Draft, reserved: &str) -> Option<(i32, String)> {
    if let Some(replies) = &app.store_settings.quick_replies {
        return replies
            .iter()
            .find(|value| value.count > 0 && Some(value.id) == draft.shortcut)
            .or_else(|| {
                replies
                    .iter()
                    .find(|value| value.count > 0 && value.name == reserved)
            })
            .map(|value| (value.id, value.name.clone()));
    }
    draft.shortcut.map(|id| (id, reserved.to_owned()))
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    if let Some(quick) = &mut draft.quick {
        quick::show(ui, app, quick);
        return;
    }
    let (art, about, enable_label, create_label) = match draft.mode {
        Mode::Greeting(_) => (
            header::Art::Greeting,
            "Здоровайтесь с клиентами, которые пишут Вам впервые или после долгого перерыва.",
            "Отправлять приветствие",
            "Создать приветствие",
        ),
        Mode::Away { .. } => (
            header::Art::Away,
            "Настройте автоматическую отправку ответов в Ваше отсутствие.",
            "Отправлять «Нет на месте»",
            "Создать «Нет на месте»",
        ),
    };
    header::show(ui, &mut app.store_settings.business_header, art, about);
    ui.add_space(6.);
    let query = Query::BusinessAutomation;
    let busy = app.store_settings.pending.contains_key(&query);
    toggle_row(ui, enable_label, &mut draft.enabled, !busy);
    let reserved = draft.reserved_name();
    let current = shortcut(app, draft, reserved);
    if draft.enabled {
        divider_bar(ui);
        if app.store_settings.quick_replies.is_none() && draft.shortcut.is_none() {
            load_or_retry(ui, app, Query::QuickReplies, Request::QuickReplies);
        }
        if no_icon_settings_row(
            ui,
            if current.is_some() {
                "Изменить сообщения"
            } else {
                create_label
            },
            None,
            !busy,
        )
        .clicked()
        {
            let (id, name) = current
                .clone()
                .map_or((None, reserved.to_owned()), |(id, name)| (Some(id), name));
            draft.quick = Some(quick::Draft::reserved(app, name, id));
        }
        if let Mode::Away {
            period,
            start,
            end,
            offline,
        } = &mut draft.mode
        {
            divider_bar(ui);
            subsection_title(ui, "Время отправки");
            for (value, label) in [
                (Period::Always, "Отправлять всегда"),
                (Period::AfterHours, "В нерабочее время"),
                (Period::Custom, "Задать период"),
            ] {
                if audience::radio(ui, label, *period == value) {
                    *period = value;
                }
            }
            if *period == Period::Custom {
                subsection_title(ui, "Начало");
                field(ui, start, "ДД.ММ.ГГГГ ЧЧ:ММ", 16, false);
                subsection_title(ui, "Конец");
                field(ui, end, "ДД.ММ.ГГГГ ЧЧ:ММ", 16, false);
            } else if *period == Period::AfterHours
                && app
                    .store_settings
                    .business
                    .as_ref()
                    .is_some_and(|business| business.hours.is_none())
            {
                divider_text(
                    ui,
                    "Укажите часы работы, чтобы отправлять ответы в нерабочее время.",
                );
            }
            divider_bar(ui);
            toggle_row(ui, "Только если не в сети", offline, !busy);
            divider_text(ui, "Отправлять ответ, только когда Вы не в сети.");
        }
        audience::show(ui, app, &mut draft.audience_ui, &mut draft.audience, false);
        if let Mode::Greeting(days) = &mut draft.mode {
            divider_bar(ui);
            ui.horizontal(|ui| {
                ui.add_space(22.);
                ui.label("Перерыв в общении");
                egui::ComboBox::from_id_salt("business-greeting-days")
                    .selected_text(format!("{days} дней"))
                    .show_ui(ui, |ui| {
                        for value in [7, 14, 21, 28] {
                            ui.selectable_value(days, value, format!("{value} дней"));
                        }
                    });
            });
            divider_text(
                ui,
                "Приветствие отправляется, если клиент пишет впервые или после указанного перерыва.",
            );
        }
    }
    let change = draft.pending_change(app, current.as_ref().map(|(id, _)| *id));
    if change.is_some() || busy {
        divider_bar(ui);
        if no_icon_settings_row(ui, "Сохранить", None, !busy).clicked()
            && let Some(change) = change
        {
            request(app, query, Request::SaveAutomation(change));
        }
    }
    show_error(ui, app, query);
    ui.add_space(6.);
}
