use chrono::{Datelike, Days, Local, Months, NaiveDate};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::{Action, Category, Chat, MediaItem, RAyugramApp, assets, color, semibold};

const WIDTH: f32 = 364.;
const HEIGHT: f32 = 390.;
const ROWS: u64 = 6;
const WEEK_HEIGHT: f32 = 40.;
const FIRST_DAY: NaiveDate = NaiveDate::from_ymd_opt(2013, 8, 1).unwrap();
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

fn end_of_weeks(today: NaiveDate) -> Option<NaiveDate> {
    let end = today.with_day(1)?.checked_add_months(Months::new(1))?;
    end.checked_add_days(Days::new(
        (7 - end.weekday().num_days_from_monday() as u64) % 7,
    ))
}

fn monday(date: NaiveDate) -> Option<NaiveDate> {
    date.checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
}

fn first_day(month: NaiveDate, today: NaiveDate) -> Option<NaiveDate> {
    let end = end_of_weeks(today)?;
    let last_start = end.checked_sub_days(Days::new(ROWS * 7))?;
    Some(monday(month)?.min(last_start))
}

pub(super) fn show(
    root: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    month: NaiveDate,
    actions: &mut Vec<Action>,
) {
    let body = crate::ui::window::body_rect(root);
    let today = Local::now().date_naive();
    if let Some(date) = app.peer_info.gallery.calendar_picker {
        month_picker(root, body, date, today, actions);
        return;
    }
    let id = egui::Id::unique(("profile-media-calendar", chat.id));
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            let viewport_action = actions.len();
            let width = (body.width() - 16.).clamp(190., WIDTH);
            let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
            let cell = (rect.width() - 28.) / 7.;
            let center_x = |column: u64| rect.left() + 14. + cell * (column as f32 + 0.5);
            let title = format!("{} {} г.", MONTHS[month.month0() as usize], month.year());
            let origin = rect.left_top();
            let title_hit = ui
                .interact(
                    Rect::from_min_max(
                        origin + vec2(20., 8.),
                        pos2(center_x(5) - 25., rect.top() + 52.),
                    ),
                    response.id.with("month-picker"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let triangle = origin + vec2(29., 32.);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    triangle + vec2(0., -3.),
                    triangle + vec2(5., 0.),
                    triangle + vec2(0., 3.),
                ],
                color("windowSubTextFg"),
                Stroke::NONE,
            ));
            ui.painter().text(
                origin + vec2(41., 32.),
                Align2::LEFT_CENTER,
                title,
                semibold(16.),
                color("boxTitleFg"),
            );
            if title_hit.clicked() {
                actions.push(Action::CalendarPicker(Some(month)));
            }
            let previous = month
                .checked_sub_months(Months::new(1))
                .filter(|date| *date >= FIRST_DAY);
            let next = month
                .checked_add_months(Months::new(1))
                .filter(|date| *date <= today);
            let arrow = assets::load_adaptive_mask(
                ui.ctx(),
                "calendar-down",
                super::super::resource!("calendar_down"),
            );
            for (index, date) in [previous, next].into_iter().enumerate() {
                let center = pos2(center_x(index as u64 + 5), rect.top() + 32.);
                let hit = ui.interact(
                    Rect::from_center_size(center, Vec2::splat(44.)),
                    response.id.with(("month-nav", index)),
                    if date.is_some() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if date.is_some() && hit.hovered() {
                    ui.painter()
                        .circle_filled(center, 22., color("windowBgOver"));
                }
                let uv = if index == 0 {
                    Rect {
                        min: pos2(0., 1.),
                        max: pos2(1., 0.),
                    }
                } else {
                    Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.))
                };
                ui.painter().image(
                    arrow.id(),
                    Rect::from_center_size(center, Vec2::splat(16.)),
                    uv,
                    color(if date.is_some() {
                        "boxTitleFg"
                    } else {
                        "menuIconFg"
                    }),
                );
                if hit.clicked() {
                    actions.push(Action::Calendar(date));
                }
            }
            {
                let direction = ui.input(|input| {
                    use egui::Key;
                    if [Key::ArrowLeft, Key::ArrowUp, Key::PageUp]
                        .into_iter()
                        .any(|key| input.key_pressed(key))
                    {
                        -1
                    } else if [Key::ArrowRight, Key::ArrowDown, Key::PageDown]
                        .into_iter()
                        .any(|key| input.key_pressed(key))
                    {
                        1
                    } else {
                        0
                    }
                });
                if let Some(date) = match direction {
                    -1 => previous,
                    1 => next,
                    _ => None,
                } {
                    actions.push(Action::Calendar(Some(date)));
                }
            }
            for (column, label) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
                .into_iter()
                .enumerate()
            {
                ui.painter().text(
                    pos2(center_x(column as u64), rect.top() + 65.),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(13.),
                    color("boxTitleAdditionalFg"),
                );
            }
            let viewport = Rect::from_min_size(
                rect.left_top() + vec2(0., 96.),
                vec2(rect.width(), ROWS as f32 * WEEK_HEIGHT),
            );
            let offset = calendar_weeks(ui, viewport, app, chat, kind, month, actions);
            if app.peer_info.gallery.calendar_pending.is_some() {
                egui::Spinner::new().size(16.).paint_at(
                    ui,
                    Rect::from_center_size(rect.left_bottom() + vec2(32., -27.), Vec2::splat(16.)),
                );
            }
            if let Some(offset) = offset {
                actions.insert(viewport_action, offset);
            }
            if footer(ui, rect.right_bottom() - vec2(55., 27.), "Закрыть").clicked() {
                actions.push(Action::Calendar(None));
            }
        });
    if modal.should_close() {
        actions.push(Action::Calendar(None));
    }
}

fn footer(ui: &mut egui::Ui, center: egui::Pos2, label: &str) -> egui::Response {
    let rect = Rect::from_center_size(center, vec2(88., 36.));
    ui.put(
        rect,
        egui::Button::new(
            egui::RichText::new(label)
                .size(14.)
                .color(color("lightButtonFg")),
        )
        .frame(false),
    )
}

fn calendar_weeks(
    ui: &mut egui::Ui,
    viewport: Rect,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    month: NaiveDate,
    actions: &mut Vec<Action>,
) -> Option<Action> {
    let today = Local::now().date_naive();
    let start = monday(FIRST_DAY)?;
    let end = end_of_weeks(today)?;
    let total_rows = ((end - start).num_days() / 7) as usize;
    let gallery = &app.peer_info.gallery;
    let last_message_day = (chat.top_message > 0)
        .then(|| super::local_day(chat.timestamp))
        .flatten()
        .unwrap_or(today);
    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("calendar-weeks")
            .max_rect(viewport),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(viewport));
    pane.spacing_mut().item_spacing.y = 0.;
    let scroll = &mut pane.spacing_mut().scroll;
    scroll.bar_width = 8.;
    scroll.floating_width = 2.;
    scroll.bar_outer_margin = 3.;
    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt(chat.id)
        .auto_shrink([false; 2])
        .min_scrolled_height(viewport.height())
        .max_height(viewport.height());
    if let Some(target) = gallery
        .calendar_scroll_to
        .and_then(|date| first_day(date, today))
    {
        let row = (target - start).num_days() / 7;
        scroll_area = scroll_area.vertical_scroll_offset(row.max(0) as f32 * WEEK_HEIGHT);
    }
    let result = scroll_area.show_rows(&mut pane, WEEK_HEIGHT, total_rows, |ui, rows| {
        let cell_width = (viewport.width() - 28.) / 7.;
        for row in rows {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), WEEK_HEIGHT), Sense::hover());
            for column in 0..7 {
                let offset = row as u64 * 7 + column as u64;
                let Some(date) = start.checked_add_days(Days::new(offset)) else {
                    continue;
                };
                let center = pos2(
                    viewport.left() + 14. + (column as f32 + 0.5) * cell_width,
                    rect.center().y,
                );
                let hit = Rect::from_center_size(center, vec2(cell_width, WEEK_HEIGHT));
                if ui.is_rect_visible(hit) {
                    calendar_day(
                        ui,
                        response.id.with(column),
                        hit,
                        app,
                        chat,
                        kind,
                        date,
                        month,
                        today,
                        last_message_day,
                        actions,
                    );
                }
            }
        }
    });
    let offset = result.state.clamped_offset().y;
    let first_row = (offset / WEEK_HEIGHT).floor() as u64;
    let last_row = ((offset + viewport.height()) / WEEK_HEIGHT).ceil() as u64;
    let first_visible = start.checked_add_days(Days::new(first_row * 7))?;
    let last_visible = start.checked_add_days(Days::new(last_row * 7 - 1))?;
    let center = start
        .checked_add_days(Days::new((first_row + ROWS / 2) * 7 + 3))?
        .with_day(1)?;
    let months = [
        Some(center),
        last_visible.with_day(1),
        first_visible.with_day(1),
    ];
    let needed = months
        .into_iter()
        .flatten()
        .filter(|month| *month <= today && *month >= FIRST_DAY);
    let mut failed = None;
    if gallery.calendar_pending.is_none() {
        for month in needed {
            if gallery.calendar_loaded.contains(&month) {
                continue;
            }
            if let Some(error) = gallery.calendar_errors.get(&month) {
                failed.get_or_insert((month, error));
            } else {
                actions.push(Action::CalendarLoad(month));
                break;
            }
        }
    }
    if let Some((month, error)) = failed
        && footer(ui, viewport.left_bottom() + vec2(65., 31.), "Повторить")
            .on_hover_text(error)
            .clicked()
    {
        actions.push(Action::CalendarLoad(month));
    }
    let moved = (offset - gallery.calendar_offset).abs() >= 0.01;
    (moved || gallery.calendar_scroll_to.is_some()).then_some(Action::CalendarViewport {
        month: gallery.calendar_scroll_to.unwrap_or(center),
        offset,
    })
}

#[allow(clippy::too_many_arguments)]
fn calendar_day(
    ui: &egui::Ui,
    id: egui::Id,
    cell: Rect,
    app: &RAyugramApp,
    chat: &Chat,
    kind: Category,
    date: NaiveDate,
    month: NaiveDate,
    today: NaiveDate,
    last_message_day: NaiveDate,
    actions: &mut Vec<Action>,
) {
    let gallery = &app.peer_info.gallery;
    let entry = gallery
        .days
        .iter()
        .find(|item| super::local_day(i64::from(item.date)) == Some(date));
    let loaded = app.peer_info.media.iter().find(|item| {
        super::local_day(item.message.timestamp) == Some(date)
            && item.message.media.as_ref().is_some_and(|media| {
                use crate::model::MediaKind;
                matches!(
                    (kind, media.kind),
                    (Category::Photos, MediaKind::Photo) | (Category::Videos, MediaKind::Video)
                )
            })
    });
    let preview = entry
        .and_then(|day| day.preview.as_ref())
        .or(loaded)
        .filter(|item| item.thumbnail.is_some() && super::can_show_preview(app, item));
    let message = entry
        .map(|day| day.newest_message)
        .or_else(|| preview.map(|item| item.message.id));
    let hit = ui.interact(
        cell,
        id,
        if message.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let center = cell.center();
    let highlighted = date == today;
    if highlighted || (hit.hovered() && message.is_some()) || preview.is_some() {
        ui.painter().circle_filled(
            center,
            17.,
            color(if highlighted && date.month() == month.month() {
                "dialogsBgActive"
            } else {
                "windowBgOver"
            }),
        );
    }
    if let Some(item) = preview {
        thumbnail(ui, app, chat, item, center, actions);
    }
    if hit.hovered() && message.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .circle_stroke(center, 17., Stroke::new(1., color("windowActiveTextFg")));
    }
    let ink = if highlighted || preview.is_some() {
        "activeButtonFg"
    } else if entry.is_some()
        || date.month() == month.month() && (FIRST_DAY..=last_message_day).contains(&date)
    {
        "windowFg"
    } else {
        "windowSubTextFg"
    };
    let font = if preview.is_some() {
        semibold(13.)
    } else {
        FontId::proportional(13.)
    };
    ui.painter()
        .text(center, Align2::CENTER_CENTER, date.day(), font, color(ink));
    if hit.clicked()
        && let Some(message) = message
    {
        actions.push(Action::CalendarJump(message));
    }
}

fn thumbnail(
    ui: &egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    item: &MediaItem,
    center: egui::Pos2,
    actions: &mut Vec<Action>,
) -> bool {
    let Some(id) = item
        .thumbnail
        .filter(|_| super::can_show_preview(app, item))
    else {
        return false;
    };
    let key = (chat.id, item.message.id);
    let Some(content) = app.media_content.get(&key) else {
        if !app.failed_media.contains(&key) {
            actions.push(Action::Thumbnail(item.message.id, id));
        }
        return false;
    };
    let (texture, _) = content.frame(false);
    let aspect = content.width.max(1) as f32 / content.height.max(1) as f32;
    let uv_scale = vec2((1. / aspect).min(1.), aspect.min(1.)) * 0.5;
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: pos2(0.5, 0.5),
        color: Color32::WHITE,
    });
    const SIDES: u32 = 40;
    for i in 0..SIDES {
        let unit = Vec2::angled(i as f32 * std::f32::consts::TAU / SIDES as f32);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + unit * 17.,
            uv: pos2(0.5 + unit.x * uv_scale.x, 0.5 + unit.y * uv_scale.y),
            color: Color32::WHITE,
        });
        mesh.add_triangle(0, i + 1, (i + 1) % SIDES + 1);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter()
        .circle_filled(center, 17., Color32::from_black_alpha(105));
    actions.push(Action::SeenThumbnail(item.message.id));
    true
}

fn month_picker(
    root: &egui::Ui,
    body: Rect,
    date: NaiveDate,
    today: NaiveDate,
    actions: &mut Vec<Action>,
) {
    let id = egui::Id::unique("profile-calendar-month-picker");
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(body))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(root.ctx(), |ui| {
            let width = (body.width() - 16.).clamp(190., WIDTH);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 262.), Sense::hover());
            let column_width = (width - 48.) / 2.;
            let band = Rect::from_min_max(
                rect.left_top() + vec2(24., 89.),
                rect.right_top() + vec2(-24., 129.),
            );
            for y in [band.top(), band.bottom()] {
                ui.painter()
                    .hline(band.x_range(), y, Stroke::new(2., color("windowBgActive")));
            }
            let max_month = if date.year() == today.year() {
                today.month()
            } else {
                12
            };
            let min_month = if date.year() == FIRST_DAY.year() {
                FIRST_DAY.month()
            } else {
                1
            };
            let month = picker_column(
                ui,
                band.left_center() + vec2(column_width / 2., 0.),
                column_width,
                date.month() as i32,
                min_month as i32..=max_month as i32,
                "months",
                |value| MONTHS[(value - 1) as usize].to_owned(),
            );
            let year = picker_column(
                ui,
                band.right_center() - vec2(column_width / 2., 0.),
                column_width,
                date.year(),
                FIRST_DAY.year()..=today.year(),
                "years",
                |value| value.to_string(),
            );
            if month != date.month() as i32 || year != date.year() {
                let month = if year == FIRST_DAY.year() {
                    (month as u32).max(FIRST_DAY.month())
                } else if year == today.year() {
                    (month as u32).min(today.month())
                } else {
                    month as u32
                };
                actions.push(Action::CalendarPicker(NaiveDate::from_ymd_opt(
                    year, month, 1,
                )));
            }
            if footer(ui, rect.right_bottom() - vec2(152., 27.), "Отмена").clicked() {
                actions.push(Action::CalendarPicker(None));
            }
            if footer(ui, rect.right_bottom() - vec2(56., 27.), "Показать").clicked() {
                actions.push(Action::Calendar(Some(date)));
            }
        });
    if modal.should_close() {
        actions.push(Action::CalendarPicker(None));
    }
}

fn picker_column(
    ui: &egui::Ui,
    center: egui::Pos2,
    width: f32,
    value: i32,
    range: std::ops::RangeInclusive<i32>,
    salt: &'static str,
    label: impl Fn(i32) -> String,
) -> i32 {
    let mut chosen = value;
    let bounds = Rect::from_center_size(center, vec2(width, 200.));
    if ui.rect_contains_pointer(bounds) {
        let delta = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y));
        if delta.abs() >= 1. {
            chosen = (value
                - delta.signum() as i32 * (delta.abs() / 40.).round().clamp(1., 5.) as i32)
                .clamp(*range.start(), *range.end());
        }
    }
    for offset in -2_i32..=2 {
        let item = value + offset;
        if !range.contains(&item) {
            continue;
        }
        let point = center + vec2(0., 40. * offset as f32);
        let hit = ui.interact(
            Rect::from_center_size(point, vec2(width, 40.)),
            ui.scope_id().with((salt, offset)),
            Sense::click(),
        );
        let strength = match offset.abs() {
            0 => 1.,
            1 => 0.52,
            _ => 0.26,
        };
        ui.painter().text(
            point,
            Align2::CENTER_CENTER,
            label(item),
            FontId::proportional(13.),
            color("windowFg").gamma_multiply(strength),
        );
        if hit.clicked() {
            chosen = item;
        }
    }
    chosen
}

#[cfg(test)]
#[test]
fn newest_month_aligns_six_weeks_with_the_end_of_the_month() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
    let december = today.with_day(1).unwrap();
    let november = december.checked_sub_months(Months::new(1)).unwrap();
    assert_eq!(
        first_day(december, today),
        NaiveDate::from_ymd_opt(2026, 11, 23)
    );
    assert_eq!(
        first_day(november, today),
        NaiveDate::from_ymd_opt(2026, 10, 26)
    );
}

#[cfg(test)]
#[test]
fn wheel_exposes_older_weeks_and_requests_their_months() {
    use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase};

    let ctx = egui::Context::default();
    let mut app = RAyugramApp::isolated(&ctx);
    let chat = crate::app::test_dialog(1);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 400.));
    let viewport = Rect::from_min_size(pos2(10., 100.), vec2(WIDTH, WEEK_HEIGHT * ROWS as f32));
    let today = Local::now().date_naive();
    app.peer_info.gallery.set_calendar(Some(today));

    let mut frame = |time, events| {
        let month = app.peer_info.gallery.calendar.unwrap();
        let mut actions = Vec::new();
        let mut position = None;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                position = calendar_weeks(
                    ui,
                    viewport,
                    &app,
                    &chat,
                    Category::Videos,
                    month,
                    &mut actions,
                );
            },
        );
        output.textures_delta.clear();
        if let Some(Action::CalendarViewport { month, offset }) = position {
            app.peer_info.gallery.calendar = Some(month);
            app.peer_info.gallery.calendar_offset = offset;
            app.peer_info.gallery.calendar_scroll_to = None;
        }
        (
            app.peer_info.gallery.calendar_offset,
            app.peer_info.gallery.calendar.unwrap(),
            actions,
        )
    };
    let (latest, month, _) = frame(0., Vec::new());
    frame(0.1, vec![Event::PointerMoved(viewport.center())]);
    frame(
        0.2,
        vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., 480.),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }],
    );
    let (offset, visible, actions) = frame(0.5, Vec::new());
    assert!(offset < latest - WEEK_HEIGHT);
    assert!(visible < month);
    assert!(
        actions
            .into_iter()
            .any(|action| matches!(action, Action::CalendarLoad(date) if date == visible))
    );
}
