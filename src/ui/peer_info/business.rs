//! Profile business details. The clock switch is local to this card and
//! changes only the displayed schedule. Open/closed uses the actual clock.
use super::*;
use crate::telegram::{
    peer_info::business::{Details, Hours, all_day},
    settings_security::labels::{counted, tr},
};
use chrono::{Datelike, Timelike};
mod maps;
#[derive(Default)]
pub(super) struct State {
    expanded: bool,
    mine: bool,
}

fn time(m: i32) -> String {
    let t = format!("{:02}:{:02}", m / 60 % 24, m % 60);
    if m > 1440 {
        tr("lng_info_hours_next_day", "{time} (след. день)").replace("{time}", &t)
    } else {
        t
    }
}
fn day(row: &[(i32, i32)]) -> String {
    if all_day(row) {
        return tr("lng_info_hours_open_full", "круглосуточно").into();
    }
    if row.is_empty() {
        return tr("lng_info_hours_closed", "закрыто").into();
    }
    row.iter()
        .map(|&(a, b)| format!("{} - {}", time(a), time(b)))
        .collect::<Vec<_>>()
        .join("\n")
}
fn until(minutes: i32) -> String {
    if minutes >= 1440 {
        counted(
            "lng_info_hours_opens_in_days",
            (minutes / 1440) as usize,
            [
                "откроется через {count} день",
                "откроется через {count} дня",
                "откроется через {count} дней",
            ],
        )
    } else if minutes >= 60 {
        counted(
            "lng_info_hours_opens_in_hours",
            (minutes / 60) as usize,
            [
                "откроется через {count} час",
                "откроется через {count} часа",
                "откроется через {count} часов",
            ],
        )
    } else {
        counted(
            "lng_info_hours_opens_in_minutes",
            minutes.max(1) as usize,
            [
                "откроется через {count} минуту",
                "откроется через {count} минуты",
                "откроется через {count} минут",
            ],
        )
    }
}
fn weekday(i: usize) -> &'static str {
    let (id, fallback) = [
        ("lng_hours_monday", "Понедельник"),
        ("lng_hours_tuesday", "Вторник"),
        ("lng_hours_wednesday", "Среда"),
        ("lng_hours_thursday", "Четверг"),
        ("lng_hours_friday", "Пятница"),
        ("lng_hours_saturday", "Суббота"),
        ("lng_hours_sunday", "Воскресенье"),
    ][i];
    tr(id, fallback)
}
const LINE: f32 = 19.;
const DAY_SKIP: f32 = 6.;

fn height(s: &str) -> f32 {
    LINE * s.lines().count().max(1) as f32
}

fn dimensions(timings: &[String; 7], today: usize, right: &str) -> (f32, f32) {
    // CreateWorkingHours stacks status and caption directly. Only weekday
    // rows use infoHoursDaySkip. The 9px + 7px field padding is shared.
    let base = 16. + height(right) + LINE;
    let rest = (1..7)
        .map(|i| DAY_SKIP + height(&timings[(today + i) % 7]))
        .sum();
    (base, rest)
}

fn label(p: &egui::Painter, pos: Pos2, s: &str, right: bool, fg: Color32) {
    let align = if right {
        Align2::RIGHT_TOP
    } else {
        Align2::LEFT_TOP
    };
    for (line, text) in s.lines().enumerate() {
        p.text(
            pos + vec2(0., LINE * line as f32),
            align,
            text,
            FontId::proportional(13.),
            fg,
        );
    }
}
fn schedule(ui: &mut egui::Ui, state: &mut State, h: &Hours) {
    let now = Local::now();
    let offset = now.offset().local_minus_utc() / 60;
    let today = now.weekday().num_days_from_monday() as usize;
    let clock = today as i32 * 1440 + (now.num_seconds_from_midnight() / 60) as i32;
    let opens = h.opens_in(offset, clock);
    let days = h.days(offset, state.mine);
    let timings = days.map(|ranges| day(&ranges));
    let right = if let Some(n) = opens.filter(|n| *n > 0 && !state.expanded) {
        until(n)
    } else {
        timings[today].clone()
    };
    let (base, rest) = dimensions(&timings, today, &right);
    let t = ui.ctx().animate_bool_with_time(
        ui.scope_id().with("profile-days"),
        state.expanded,
        crate::ui::power::interface_duration(ui.ctx(), 0.18),
    );
    let (r, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), base + (rest * t).round()),
        Sense::click(),
    );
    if !ui.is_rect_visible(r) {
        return;
    }
    ui.ctx()
        .request_repaint_after(Duration::from_secs(61 - u64::from(now.second())));
    let p = ui.painter_at(r);
    let left = r.left_top() + vec2(23., 16.);
    let edge = pos2(r.right() - 20., left.y);
    let muted = color("windowSubTextFg");
    let ink = color("windowFg");
    let (status, fg) = if opens == Some(0) {
        (tr("lng_info_work_open", "Открыто"), color("boxTextFgGood"))
    } else {
        (
            tr("lng_info_work_closed", "Закрыто"),
            color("boxTextFgError"),
        )
    };
    label(&p, left, status, false, fg);
    label(&p, edge - vec2(16., 0.), &right, true, muted);
    let arrow = edge + vec2(-7., 9.);
    let dy = 1.75 * (1. - 2. * t);
    p.add(egui::Shape::line(
        vec![
            arrow + vec2(-4., -dy),
            arrow + vec2(0., dy),
            arrow + vec2(4., -dy),
        ],
        Stroke::new(1.45, muted),
    ));
    let desc = left + vec2(0., height(&right));
    label(
        &p,
        desc,
        tr("lng_info_hours_label", "Часы работы"),
        false,
        muted,
    );
    let mut switched = false;
    if h.different(offset) {
        let title = if state.mine {
            tr("lng_info_hours_my_time", "моё время")
        } else {
            tr("lng_info_hours_local_time", "местное время")
        };
        let g = p.layout_no_wrap(
            title.into(),
            FontId::proportional(12.),
            color("windowActiveTextFg"),
        );
        let rect = Rect::from_min_size(
            pos2(edge.x - g.size().x - 12., desc.y),
            vec2(g.size().x + 12., 18.),
        );
        let button = ui
            .interact(rect, hit.id.with("timezone"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        p.rect_filled(
            rect,
            9.,
            color(if button.is_pointer_button_down_on() {
                "lightButtonBgRipple"
            } else {
                "lightButtonBgOver"
            }),
        );
        p.galley(
            rect.center() - g.size() * 0.5,
            g,
            color("windowActiveTextFg"),
        );
        if button.clicked() {
            state.mine = !state.mine;
            state.expanded = true;
            switched = true;
        }
    }
    if hit
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && !switched
    {
        state.expanded = !state.expanded;
    }
    let mut y = desc.y + LINE + DAY_SKIP;
    if t > 0. {
        for i in 1..7 {
            let index = (today + i) % 7;
            let times = &timings[index];
            label(&p, pos2(left.x, y), weekday(index), false, ink);
            label(&p, pos2(edge.x, y), times, true, muted);
            y += height(times) + DAY_SKIP;
        }
    }
}

pub(super) fn show(ui: &mut egui::Ui, state: &mut State, b: &Details) {
    if let Some(h) = &b.hours {
        schedule(ui, state, h);
    }
    if !b.address.is_empty()
        && fields::address(ui, &b.address, b.point.map(|p| p.map_url()).as_deref())
        && let Some(point) = b.point
    {
        maps::open(ui.ctx(), point);
    }
}

#[test]
fn working_hours_use_two_adjacent_labels_and_six_day_skips() {
    let mut rows = std::array::from_fn(|_| "always".to_owned());
    assert_eq!(dimensions(&rows, 3, "open"), (54., 150.));
    rows[6] = "a\nb\nc".into();
    assert_eq!(dimensions(&rows, 6, &rows[6]), (92., 150.));
    assert_eq!(dimensions(&rows, 0, &rows[0]), (54., 188.));
}
