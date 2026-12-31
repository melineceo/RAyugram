//! EditBirthdayBox and the three bounded vertical drum pickers.
use super::{Change, Dialog, RAyugramApp, UserBirthday, color, semibold, submit};
use crate::ui::{
    calls::join,
    channel_settings::modal_footer_button,
    drum::{self, STEP, drum},
    language,
};
use chrono::{Datelike, Local, NaiveDate};
use eframe::egui::{self, FontId, Rect, Sense, vec2};
#[cfg(test)]
use egui::{Key, pos2};

#[cfg(test)]
mod tests;

const FIRST_YEAR: i32 = 1875;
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

fn max_date(current: Option<&UserBirthday>, today: NaiveDate) -> NaiveDate {
    current
        .and_then(|v| NaiveDate::from_ymd_opt(v.year?, v.month as u32, v.day as u32))
        .map_or(today, |v| today.max(v))
}

fn days(year: Option<i32>, month: i32, max: NaiveDate) -> i32 {
    if year == Some(max.year()) && month == max.month() as i32 {
        return max.day() as i32;
    }
    (28..=31)
        .rev()
        .find(|&day| NaiveDate::from_ymd_opt(year.unwrap_or(2000), month as u32, day).is_some())
        .unwrap_or(28) as i32
}

fn picker(ui: &mut egui::Ui, rect: Rect, value: &mut UserBirthday, max: NaiveDate) {
    let width = rect.width() / 4.;
    let part = |left: f32, n: f32| {
        Rect::from_min_size(
            rect.min + vec2(left * width, 0.),
            vec2(width * n, rect.height()),
        )
    };
    let last = max.year() + 1;
    let key_delta = drum::key_delta(ui);
    let y = drum(
        ui,
        part(3., 1.),
        "years",
        value.year.unwrap_or(last),
        FIRST_YEAR..=last,
        key_delta,
        |v| {
            if v == last {
                "—".to_owned()
            } else {
                v.to_string()
            }
        },
    );
    value.year = (y != last).then_some(y);
    let months = if y == max.year() {
        max.month() as i32
    } else {
        12
    };
    value.month = drum(
        ui,
        part(1., 2.),
        "months",
        value.month,
        1..=months,
        0,
        |v| language::text(MONTHS[v as usize - 1]).into_owned(),
    );
    value.day = drum(
        ui,
        part(0., 1.),
        "days",
        value.day,
        1..=days(value.year, value.month, max),
        0,
        |v| v.to_string(),
    );
    drum::lines(ui, rect);
}

#[derive(PartialEq, Debug)]
pub(in crate::ui) enum Decision {
    Save,
    Clear,
    Cancel,
    Wait,
}

pub(in crate::ui) fn dialog(
    root: &egui::Ui,
    revision: u64,
    value: &mut UserBirthday,
    old: Option<&UserBirthday>,
    pending: bool,
    error: Option<&str>,
    suggest: bool,
) -> Decision {
    let max = max_date(old, Local::now().date_naive());
    let modal = join::dialog(root, "account-birthday").show(root.ctx(), |ui| {
        let width = 364f32.min(root.max_rect().width() - 20.).max(1.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let (header, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
        join::heading(ui, header, &language::text("День рождения"));
        ui.push_id(revision, |ui| {
            if pending {
                ui.disable();
            }
            let (r, _) = ui.allocate_exact_size(vec2(width, 5. * STEP), Sense::hover());
            picker(ui, r.shrink2(vec2(24., 0.)), value, max);
        });
        if let Some(message) = error {
            let fg = color("boxTextFgError");
            let galley = ui.painter().layout(
                message.to_owned(),
                FontId::proportional(13.),
                fg,
                (width - 48.).max(1.),
            );
            let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
            ui.painter().galley(r.min + vec2(24., 0.), galley, fg);
        }
        let (bar, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
        let (save, cancel) = join::footer(ui, bar, if suggest {"Предложить"} else {"Сохранить"}, !pending);
        if old.is_some() {
            let w = ui
                .painter()
                .layout_no_wrap(
                    language::text("Удалить").into_owned(),
                    semibold(14.),
                    color("lightButtonFg"),
                )
                .size()
                .x;
            if modal_footer_button(ui, bar, bar.left() + 40. + w, "Удалить", !pending).0 {
                return Decision::Clear;
            }
        }
        if save {
            Decision::Save
        } else if cancel {
            Decision::Cancel
        } else {
            Decision::Wait
        }
    });
    if !pending && modal.should_close() {
        Decision::Cancel
    } else {
        modal.inner
    }
}

pub(super) fn show(root: &egui::Ui, app: &mut RAyugramApp) {
    let old = app.profile.as_ref().and_then(|p| p.birthday.as_ref());
    let editor = &mut app.profile_editor;
    let Some(Dialog::Edit(Change::Birthday(Some(value)))) = editor.dialog.as_mut() else {
        return;
    };
    let decision = dialog(
        root,
        editor.dialog_revision,
        value,
        old,
        editor.pending,
        editor.error.as_deref(),
        false,
    );
    if editor.pending {
        return;
    }
    let change = match decision {
        Decision::Save if old != Some(value) => Some(value.clone()),
        Decision::Clear if old.is_some() => None,
        Decision::Wait => return,
        _ => {
            editor.back();
            return;
        }
    };
    submit(app, Change::Birthday(change));
}
