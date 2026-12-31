use super::*;
use crate::ui::{
    appearance::elided_text,
    controls::{check_with_id, paint_radio, settings_slider},
};
use chrono::Datelike;

fn at(ui: &Ui, point: Pos2, label: &str, link: bool, side: Align2) -> Rect {
    super::label(
        ui,
        point,
        side,
        label,
        FontId::proportional(14.),
        color(if link {
            "windowActiveTextFg"
        } else {
            "windowFg"
        }),
    )
}

fn segment(ui: &Ui, p: &mut Pos2, text: &str, id: &str) -> bool {
    let area = at(ui, *p, text, !id.is_empty(), Align2::LEFT_CENTER);
    p.x = area.max.x;
    if id.is_empty() {
        return false;
    }
    let r = ui
        .interact(area, ui.scope_id().with((id, text)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.hovered() {
        ui.painter().line_segment(
            [area.left_bottom(), area.right_bottom()],
            (1., color("windowActiveTextFg")),
        );
    }
    r.clicked()
}

fn location(path: &Path) -> String {
    if let Some(user) = directories::UserDirs::new()
        && let Ok(end) = path.strip_prefix(user.home_dir())
    {
        return end.display().to_string();
    }
    path.display().to_string()
}

// boxLabel uses a 22 px line. Keep the punctuation with the preceding
// word and let each piece of a wrapped link use its actual painted bounds.
fn wrapped(ui: &Ui, p: &mut Pos2, left: f32, text: &str, suffix: &str, id: &'static str) -> bool {
    let width = |s: &str| {
        let run =
            ui.painter()
                .layout_no_wrap(s.to_owned(), FontId::proportional(14.), color("windowFg"));
        crate::ui::chats::pixel_text_width(&run, ui.ctx().pixels_per_point())
    };
    let mut rest = text;
    let mut clicked = false;
    while p.x + width(rest) + width(suffix) > left + 320. {
        let split = rest
            .match_indices(' ')
            .map(|(i, _)| i)
            .take_while(|&i| p.x + width(&rest[..i]) <= left + 320.)
            .last();
        if let Some(i) = split {
            clicked |= segment(ui, p, &rest[..i], id);
            rest = &rest[i + 1..];
        } else if p.x <= left {
            break;
        }
        *p = egui::pos2(left, p.y + 22.);
    }
    clicked | segment(ui, p, rest, id)
}

fn limit(ui: &Ui, p: &mut Pos2, left: f32, options: &Options, end: End, popup: &mut Option<Popup>) {
    let from = end == End::From;
    let date = end.local(options);
    let label = if let Some(date) = date {
        crate::model::full_day(date, Local::now().year())
    } else if from {
        "первого сообщения".to_owned()
    } else {
        "текущей даты".to_owned()
    };
    if wrapped(
        ui,
        p,
        left,
        &label,
        if date.is_some() {
            ","
        } else if from {
            ""
        } else {
            "."
        },
        if from { "from" } else { "till" },
    ) {
        *popup = Some(Popup::Date(calendar::Calendar::new(end, options)));
    }
    if let Some(date) = date {
        segment(ui, p, ", ", "");
        if wrapped(
            ui,
            p,
            left,
            &date.format("%-H:%M").to_string(),
            if from { "" } else { "." },
            if from { "first-time" } else { "second-time" },
        ) {
            *popup = Some(Popup::Time {
                end,
                day: date.date_naive(),
                parts: [date.hour().to_string(), date.minute().to_string()],
            });
        }
    }
}

pub(super) fn settings(
    ui: &mut Ui,
    rect: Rect,
    opt: &mut Options,
    popup: &mut Option<Popup>,
    dirty: &mut bool,
) -> Action {
    // Export::View::SettingsWidget keeps the footer fixed. A second
    // limits line makes the scrollable content 14 px taller than its viewport.
    let body = Rect::from_min_max(rect.min + vec2(0., 62.), rect.max - vec2(0., 54.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.set_clip_rect(ui.clip_rect().intersect(body));
    let action = egui::ScrollArea::vertical()
        .id_salt("export-settings-scroll")
        .scroll_source(if ui.is_enabled() {
            egui::scroll_area::ScrollSource::ALL
        } else {
            egui::scroll_area::ScrollSource::NONE
        })
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let rect = Rect::from_min_size(ui.max_rect().min - vec2(0., 62.), SIZE);
            settings_body(ui, rect, opt, popup, dirty)
        })
        .inner;
    if action != Action::Wait {
        return action;
    }
    let bottom = Rect::from_min_size(rect.left_bottom() - vec2(0., 55.), vec2(rect.width(), 54.));
    let (start, x) = footer(
        ui,
        bottom,
        rect.right() - 10.,
        "Экспортировать",
        opt.folder.is_absolute(),
    );
    if start {
        Action::Start
    } else if footer(ui, bottom, x - 6., "Отмена", true).0 {
        Action::Close
    } else {
        Action::Wait
    }
}
fn settings_body(
    ui: &mut Ui,
    rect: Rect,
    opt: &mut Options,
    popup: &mut Option<Popup>,
    dirty: &mut bool,
) -> Action {
    let left = rect.left() + 22.;
    let right = rect.right() - 22.;
    for kind in Kind::ALL {
        let i = kind as usize;
        let point = egui::pos2(left, rect.top() + 80. + i as f32 * 38.);
        let area = Rect::from_min_size(point - vec2(0., 11.), vec2(320., 22.));
        let hit = ui
            .interact(area, ui.scope_id().with(i), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let value = &mut opt.media[i];
        if hit.clicked() {
            *value = !*value;
            *dirty = true;
        }
        hit.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, kind.label())
        });
        check_with_id(
            ui,
            hit.id,
            Rect::from_min_size(area.min, Vec2::splat(22.)),
            *value,
            hit.hovered(),
        );
        at(
            ui,
            point + vec2(34., 0.),
            kind.label(),
            false,
            Align2::LEFT_CENTER,
        );
    }
    let mut slider = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
        rect.min + vec2(22., 354.),
        vec2(320., 15.),
    )));
    let mut value = u16::from(opt.size);
    let id = ui.scope_id().with("file-limit");
    settings_slider(&mut slider, id, &mut value, 0..=99, true);
    if u16::from(opt.size) != value {
        opt.size = value as u8;
        *dirty = true;
    }
    at(
        ui,
        egui::pos2(right, rect.top() + 337.),
        &format!("Ограничение по размеру: {} MB", size_mb(opt.size)),
        false,
        Align2::RIGHT_CENTER,
    );

    let mut p = rect.min + vec2(22., 396.);
    segment(ui, &mut p, "Формат: ", "");
    if segment(ui, &mut p, opt.format.label(), "format") {
        *popup = Some(Popup::Format(opt.format));
    }
    segment(ui, &mut p, ", путь: ", "");
    let path = location(&opt.folder);
    let (path, _) = elided_text(
        ui,
        &path,
        FontId::proportional(14.),
        color("windowActiveTextFg"),
        right - p.x,
    );
    if segment(
        ui,
        &mut p,
        if path.is_empty() {
            "Выбрать"
        } else {
            &path
        },
        "path",
    ) {
        return Action::Choose;
    }
    let mut p = rect.min + vec2(22., 425.);
    segment(ui, &mut p, "С ", "");
    limit(ui, &mut p, left, opt, End::From, popup);
    segment(ui, &mut p, " до ", "");
    limit(ui, &mut p, left, opt, End::Till, popup);
    segment(ui, &mut p, ".", "");
    ui.set_min_height(p.y + 12. - ui.max_rect().top());
    Action::Wait
}

// SeparatePanel centers all child boxes within the same body, excluding
// both the 61 px header and the last logical pixel below the footer.
pub(super) fn panel_body(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + vec2(0., 61.), rect.max - vec2(0., 1.))
}
pub(super) fn centered_panel(rect: Rect, size: Vec2) -> Rect {
    let body = panel_body(rect);
    Rect::from_min_size(body.min + ((body.size() - size) * 0.5).floor(), size)
}

pub(super) fn panel_box(ui: &Ui, rect: Rect, height: f32, title: &str) -> Rect {
    let r = centered_panel(rect, vec2(320., height));
    ui.painter().rect_filled(r, 6., color("boxBg"));
    if !title.is_empty() {
        super::label(
            ui,
            r.min + vec2(24., 24.),
            Align2::LEFT_CENTER,
            title,
            semibold(16.),
            color("boxTitleFg"),
        );
    }
    r
}
pub(super) fn outside(ui: &Ui, r: Rect) -> bool {
    ui.input(|i| {
        i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.contains(p))
    })
}

pub(super) fn buttons(ui: &mut Ui, r: Rect, save: &str) -> Option<bool> {
    let row = Rect::from_min_size(r.left_bottom() - vec2(0., 54.), vec2(r.width(), 54.));
    let (done, x) = footer(ui, row, r.right() - 10., save, true);
    if done {
        Some(true)
    } else if footer(ui, row, x - 6., "Отмена", true).0 || outside(ui, r) {
        Some(false)
    } else {
        None
    }
}

pub(super) fn popup(ui: &mut Ui, rect: Rect, panel: &mut Panel) -> Action {
    let Some(mut dialog) = panel.popup.take() else {
        return Action::Wait;
    };
    let inner = panel_body(rect);
    ui.painter().rect_filled(inner, 0., color("layerBg"));
    let mut modal = ui.new_child(egui::UiBuilder::new().id_salt("popup").max_rect(inner));
    let ui = &mut modal;
    match &mut dialog {
        Popup::Date(value) => {
            if value.show(ui, rect, &mut panel.options) {
                return Action::Wait;
            }
        }
        Popup::Format(choice) => {
            let r = panel_box(ui, rect, 216., "Выберите формат для экспорта");
            for (i, (format, label)) in [
                (Format::Html, "Читаемый HTML"),
                (Format::Json, "Машиночитаемый JSON"),
                (Format::Both, "Оба"),
            ]
            .into_iter()
            .enumerate()
            {
                let at = r.min + vec2(33., 67. + 38. * i as f32);
                let hit = ui
                    .interact(
                        Rect::from_min_size(at - vec2(11., 11.), vec2(r.width() - 44., 22.)),
                        ui.scope_id().with(i),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.clicked() {
                    *choice = format;
                }
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        *choice == format,
                        label,
                    )
                });
                paint_radio(ui, hit.id, at, *choice == format);
                super::label(
                    ui,
                    at + vec2(23., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(14.),
                    color("windowFg"),
                );
            }
            if let Some(save) = buttons(ui, r, "Сохранить") {
                if save {
                    panel.options.format = *choice;
                    panel.dirty = true;
                }
                return Action::Wait;
            }
        }
        Popup::Time { end, day, parts } => {
            let r = panel_box(ui, rect, 197., "Выбрать другой срок");
            let menu = egui::Popup::is_any_open(ui.ctx());
            let seconds = crate::ui::controls::time_parts::fields(ui, r, parts) as u32;
            if let Some(save) =
                buttons(ui, r, "Сохранить").filter(|_| !menu && !egui::Popup::is_any_open(ui.ctx()))
            {
                if save && let Some(t) = calendar::unix(*day, seconds / 3600, seconds / 60 % 60) {
                    end.set(&mut panel.options, Some(t));
                }
                return Action::Wait;
            }
        }
        Popup::Stop => {
            let r = panel_box(ui, rect, 184., "");
            let text = tr(
                "lng_export_sure_stop",
                "Вы уверены, что хотите остановить экспорт данных?\n\nВ этом случае экспорт придётся начать заново.",
            );
            paragraph(
                ui,
                r.min + vec2(24., 18.),
                &text,
                r.width() - 48.,
                "windowFg",
            );
            if let Some(stop) = buttons(ui, r, "Остановить") {
                return if stop { Action::Stop } else { Action::Wait };
            }
        }
    }
    panel.popup = Some(dialog);
    Action::Wait
}

fn paragraph(ui: &Ui, p: Pos2, text: &str, width: f32, fg: &'static str) {
    let layout = ui
        .painter()
        .layout(text.to_owned(), FontId::proportional(14.), color(fg), width);
    ui.painter().galley(p, layout, color(fg));
}

fn bottom(ui: &Ui, r: Rect, label: &str, attention: bool) -> bool {
    let button = Rect::from_center_size(r.center_bottom() - vec2(0., 52.), vec2(200., 44.));
    let hit = ui
        .interact(button, ui.scope_id().with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = match (attention, hit.hovered()) {
        (true, true) => "attentionButtonBgOver",
        (true, false) => "lightButtonBg",
        (_, true) => "activeButtonBgOver",
        _ => "activeButtonBg",
    };
    ui.painter().rect_filled(button, 22., color(bg));
    ui.painter().text(
        button.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(15.),
        color(if attention {
            if hit.hovered() {
                "attentionButtonFgOver"
            } else {
                "attentionButtonFg"
            }
        } else {
            "activeButtonFg"
        }),
    );
    hit.clicked()
}

fn amount(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} B")
    }
}

fn row(ui: &Ui, p: Pos2, label: &str, info: &str, fraction: f32) {
    let fg = color("windowSubTextFg");
    let w = ui
        .painter()
        .text(
            p + vec2(320., 0.),
            Align2::RIGHT_CENTER,
            info,
            FontId::proportional(14.),
            fg,
        )
        .width();
    let (caption, _) = elided_text(ui, label, semibold(14.), fg, 310. - w);
    ui.painter().text(
        p,
        Align2::LEFT_CENTER,
        caption,
        semibold(14.),
        color("windowBoldFg"),
    );
    let bar = Rect::from_min_size(p + vec2(0., 17.), vec2(320., 3.));
    ui.painter()
        .rect_filled(bar, 1., color("mediaPlayerInactiveFg"));
    ui.painter().rect_filled(
        Rect::from_min_size(bar.min, vec2(320. * fraction.clamp(0., 1.), 3.)),
        1.,
        color("mediaPlayerActiveFg"),
    );
}

pub(super) fn progress(ui: &mut Ui, r: Rect, title: &str, p: &Progress) -> bool {
    let start = r.min + vec2(22., 82.);
    if p.total.is_none() && p.messages == 0 && p.file.is_none() {
        at(
            ui,
            start,
            &tr("lng_export_state_initializing", "Подготовка..."),
            false,
            Align2::LEFT_CENTER,
        );
    } else {
        let count = p.total.map_or_else(
            || p.messages.to_string(),
            |n| format!("{} / {n}", p.messages),
        );
        row(
            ui,
            start,
            title,
            &count,
            p.messages as f32 / p.total.unwrap_or(0).max(1) as f32,
        );
    }
    if let Some(file) = &p.file {
        row(
            ui,
            start + vec2(0., 60.),
            &file.name,
            &format!("{} / {}", amount(file.bytes), amount(file.total)),
            file.bytes as f32 / file.total.max(1) as f32,
        );
        let mut point = start + vec2(0., 100.);
        if segment(
            ui,
            &mut point,
            &tr("lng_export_skip_file", "Пропустить этот файл"),
            &file.id,
        ) {
            file.skip.notify_one();
        }
    }
    paragraph(
        ui,
        start + vec2(0., 140.),
        &tr(
            "lng_export_progress",
            "Вы можете закрыть это окно. Пожалуйста, не выходите из Telegram до завершения экспорта данных.",
        ),
        320.,
        "windowSubTextFg",
    );
    bottom(ui, r, "Остановить", true)
}

pub(super) fn finished(ui: &mut Ui, r: Rect, done: &Done) -> Action {
    let p = r.min + vec2(22., 82.);
    row(
        ui,
        p,
        &tr("lng_export_finished", "Экспорт данных завершён."),
        &done.messages.to_string(),
        1.,
    );
    at(
        ui,
        p + vec2(0., 58.),
        &format!("Всего файлов: {}", done.files),
        false,
        Align2::LEFT_CENTER,
    );
    at(
        ui,
        p + vec2(0., 88.),
        &format!("Общий размер: {}", amount(done.bytes)),
        false,
        Align2::LEFT_CENTER,
    );
    if bottom(ui, r, &tr("lng_export_done", "Показать мои данные"), false) {
        Action::Reveal
    } else {
        Action::Wait
    }
}
pub(super) fn error(ui: &mut Ui, r: Rect, message: &str) -> Action {
    let body = Rect::from_min_max(r.min + vec2(22., 74.), r.max - vec2(22., 96.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical()
        .max_height(body.height())
        .show(&mut child, |ui| {
            ui.label(
                egui::RichText::new(message)
                    .color(color("windowFg"))
                    .size(14.),
            );
        });
    if bottom(ui, r, "Закрыть", false) {
        Action::Close
    } else {
        Action::Wait
    }
}
