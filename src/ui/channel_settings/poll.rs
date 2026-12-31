use crate::telegram::channel_settings::PollAttachment;

use super::fields::{self, Fields, Style};
use crate::telegram::channel_settings::{FormField as Key, PollDraft};
use chrono::{Local, TimeZone};
mod controls;
mod media;
use media::attach;
pub(super) use media::overlay;
pub(in crate::ui) mod countries;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Vec2};

use super::{Action, Panel};
use crate::{
    app::RAyugramApp,
    telegram::channel_settings::Request,
    ui::{
        appearance, assets,
        theme::{color, semibold},
    },
};

// layers/layers.style: boxTitleHeight and defaultBox margins/button dimensions.
const TITLE_HEIGHT: f32 = 48.;
const BUTTON_HEIGHT: f32 = 34.;
const BUTTON_PADDING: f32 = 10.;
const FOOTER_HEIGHT: f32 = BUTTON_HEIGHT + 2. * BUTTON_PADDING;
const OUTER_VERTICAL_MARGIN: f32 = 20.;

#[derive(Default)]
pub(super) struct Form {
    pub(super) quiz: bool,
    pub(super) fixed_quiz: bool,
    pub(super) fields: Fields,
    deadline: bool,
    duration: controls::Duration,
    country: bool,
    selected: Vec<String>,
    catalog: countries::Catalog,
    countries: Option<countries::Picker>,
    pub(super) attachments: media::State,
    drag: Option<usize>,
    toast: Option<(String, std::time::Instant)>,
}

impl Form {
    pub(super) fn names(&mut self, names: &[(String, String)]) {
        if !names.is_empty() {
            self.catalog = countries::Catalog::from(names.iter().cloned());
        }
    }
}
pub(super) fn nested(root: &egui::Ui, app: &mut RAyugramApp, panel: &mut Panel) -> bool {
    if panel.poll_form.fields.formatting_dialog(root) || media::nested(root, app, panel) {
        return true;
    }
    let form = &mut panel.poll_form;
    if let Some(countries) = &mut form.countries {
        if countries.show(
            root,
            app,
            &form.catalog,
            &mut form.selected,
            panel.poll.country_limit,
        ) {
            form.countries = None;
            form.fields.focus(Key::Title);
        }
        return true;
    }
    form.duration.nested(root)
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    media::poll(app, panel);
    let ready = panel.pending.is_none();
    ui.spacing_mut().item_spacing.y = 0.;
    // The area's previous frame size is an estimate. Use the window's current
    // height each frame so the scroll viewport can grow again after a resize.
    let scroll_height = (height - OUTER_VERTICAL_MARGIN - TITLE_HEIGHT - FOOTER_HEIGHT).max(0.);
    ui.set_max_height(TITLE_HEIGHT + scroll_height + FOOTER_HEIGHT);
    let (title, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), TITLE_HEIGHT),
        Sense::hover(),
    );
    ui.painter_at(title).text(
        title.left_center() + Vec2::new(24., 0.),
        Align2::LEFT_CENTER,
        "Новый опрос",
        semibold(16.),
        color("boxTitleFg"),
    );
    let area = crate::ui::scroll::vertical(ui, "poll-scroll", false)
        .max_height(scroll_height)
        .min_scrolled_height(0.)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_enabled_ui(ready, |ui| {
                let draft = &mut panel.poll;
                let fields = &mut panel.poll_form.fields;
                fields.navigate(
                    ui,
                    &draft.question,
                    &draft.answers,
                    true,
                    panel.poll_form.quiz,
                );
                fields::heading(ui, "Вопрос", 30., 18.);
                fields.input(
                    ui,
                    app,
                    Key::Title,
                    Style::Title,
                    &mut draft.marks,
                    &mut draft.question,
                    "Текст вопроса",
                    255,
                );
                fields.input(
                    ui,
                    app,
                    Key::Description,
                    Style::Description,
                    &mut draft.marks,
                    &mut draft.description,
                    "Описание (необязательно)",
                    1024,
                );
                attach(ui, app, panel, Key::Description);
                let stripe = ui
                    .allocate_exact_size(Vec2::new(ui.available_width(), 8.), Sense::hover())
                    .0;
                ui.painter().rect_filled(stripe, 0., color("windowBgOver"));
                fields::heading(ui, "Варианты ответа", 37., 23.);
                answers(ui, app, panel);
                counter(ui, panel);
                fields::heading(ui, "Настройки", 42., 23.);
                options(ui, app, panel);
                panel.poll_form.fields.after(ui);
            });
            if !ready {
                ui.horizontal(|ui| {
                    ui.add_space(22.);
                    ui.spinner();
                });
            } else if let Some(error) = panel.error.as_deref() {
                text_row(
                    ui,
                    error,
                    color("attentionButtonFg"),
                    FontId::proportional(13.),
                    30.,
                );
            }
        });
    crate::ui::scroll::overlay(ui, &area, crate::ui::scroll::Kind::Dialogs);
    let (footer, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), FOOTER_HEIGHT),
        Sense::hover(),
    );
    let valid = ready
        && panel.poll.valid()
        && (!panel.poll_form.quiz || !panel.poll.correct.is_empty())
        && (!panel.poll_form.deadline
            || panel
                .poll
                .close_date
                .is_some_and(|t| i64::from(t) > Local::now().timestamp()))
        && (!panel.poll_form.country || !panel.poll.countries.is_empty())
        && !panel.poll_form.attachments.loading();
    let (create, left) = footer_button(
        ui,
        footer,
        footer.right() - BUTTON_PADDING,
        if panel.compose_target.is_some_and(|t| t.3) {
            "Запланировать"
        } else {
            "Создать"
        },
        ready,
    );
    let (cancel, _) = footer_button(ui, footer, left - 6., "Отмена", ready);
    if create && !valid {
        let form = &mut panel.poll_form;
        let draft = &panel.poll;
        let (which, message) = if draft.question.trim().is_empty()
            || draft.question.trim().encode_utf16().count() > 255
        {
            (Some(Key::Title), "Введите вопрос.")
        } else if (0..draft.answers.len())
            .filter(|&i| draft.answer_used(i))
            .count()
            < 2
        {
            (Some(Key::Item(0)), "Добавьте хотя бы два варианта ответа.")
        } else if let Some(i) = draft
            .answers
            .iter()
            .position(|s| s.encode_utf16().count() > 100)
        {
            (Some(Key::Item(i)), "")
        } else if form.quiz && draft.correct.is_empty() {
            (Some(Key::Item(0)), "Выберите правильный ответ.")
        } else if form.quiz && draft.solution.trim().encode_utf16().count() > 200 {
            (Some(Key::Solution), "")
        } else if form.country && draft.countries.is_empty() {
            (None, "Выберите хотя бы одну страну.")
        } else if form.attachments.loading() {
            (None, "Дождитесь загрузки медиа.")
        } else {
            (None, "Выберите время в будущем.")
        };
        if let Some(key) = which {
            form.fields.invalid(key);
        }
        if !message.is_empty() {
            form.toast = Some((message.into(), std::time::Instant::now()));
        }
        ui.ctx().request_repaint();
    }
    if let Some((message, at)) = &panel.poll_form.toast
        && at.elapsed().as_secs_f32() < 2.5
    {
        controls::toast(ui, message);
    }
    if create && valid {
        Some(Action::Request(Request::Poll(panel.poll.clone())))
    } else if cancel {
        Some(Action::Close)
    } else {
        None
    }
}

pub(crate) fn footer_button(
    ui: &mut egui::Ui,
    footer: Rect,
    right: f32,
    label: &str,
    enabled: bool,
) -> (bool, f32) {
    footer_button_style(ui, footer, right, label, enabled, false)
}

pub(crate) fn footer_button_style(
    ui: &mut egui::Ui,
    footer: Rect,
    right: f32,
    label: &str,
    enabled: bool,
    attention: bool,
) -> (bool, f32) {
    let (hit, left) = footer_response(ui, footer, right, label, enabled, attention);
    (enabled && hit.clicked(), left)
}

pub(crate) fn footer_response(
    ui: &mut egui::Ui,
    footer: Rect,
    right: f32,
    label: &str,
    enabled: bool,
    attention: bool,
) -> (egui::Response, f32) {
    let localized = crate::ui::language::text(label);
    let label = localized.as_ref();
    let font = semibold(14.);
    // layers.style defaultBoxButton uses 15 px on each side of the
    // unwrapped text. Keep hover, click and text bounds on the same advances.
    let label = super::super::theme::pixel_text(ui.painter().layout_no_wrap(
        label.to_owned(), font, egui::Color32::PLACEHOLDER,
    ));
    let width = label.size().x + 30.;
    let rect = Rect::from_min_size(
        egui::pos2(right - width, footer.top() + BUTTON_PADDING),
        Vec2::new(width, BUTTON_HEIGHT),
    );
    let mut response = ui.interact(
        rect,
        ui.scope_id().with(("poll-button", label.text())),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let over = response.hovered() || response.has_focus();
    ui.painter_at(footer).rect_filled(
        rect,
        4.,
        color(if enabled && response.is_pointer_button_down_on() {
            "lightButtonBgRipple"
        } else if enabled && over {
            "lightButtonBgOver"
        } else {
            "lightButtonBg"
        }),
    );
    ui.painter_at(footer).galley(
        rect.min + Vec2::new(15., 7.),
        label,
        color(if !enabled {
            "windowSubTextFg"
        } else if attention {
            "attentionButtonFg"
        } else if over {
            "lightButtonFgOver"
        } else {
            "lightButtonFg"
        }),
    );
    (response, rect.left())
}

fn text_row(ui: &mut egui::Ui, text: &str, fg: Color32, font: FontId, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let (text, _) =
        appearance::elided_text(ui, text, font.clone(), fg, (rect.width() - 44.).max(8.));
    ui.painter_at(rect).text(
        rect.left_center() + Vec2::new(22., 0.),
        Align2::LEFT_CENTER,
        text,
        font,
        fg,
    );
}

fn remap_rows(form: &mut Form, draft: &mut PollDraft, map: impl Fn(usize) -> Option<usize>) {
    draft.correct = draft.correct.iter().filter_map(|i| map(*i)).collect();
    draft.answer_media = std::mem::take(&mut draft.answer_media)
        .into_iter()
        .filter_map(|(i, file)| map(i).map(|next| (next, file)))
        .collect();
    form.attachments.remap(&map);
    form.fields.remap(&mut draft.marks, map);
}
fn reorder(form: &mut Form, draft: &mut PollDraft, from: usize, to: usize) {
    let value = draft.answers.remove(from);
    draft.answers.insert(to, value);
    remap_rows(form, draft, |i| {
        Some(if i == from {
            to
        } else if from < i && i <= to {
            i - 1
        } else if to <= i && i < from {
            i + 1
        } else {
            i
        })
    });
}
fn answers(ui: &mut egui::Ui, app: &mut RAyugramApp, panel: &mut Panel) {
    let len = panel.poll.answers.len();
    let mut rows = Vec::with_capacity(len);
    let mut paste = None;
    for index in 0..len {
        let key = Key::Item(index);
        let draft = &mut panel.poll;
        let form = &mut panel.poll_form;
        let row = form.fields.input(
            ui,
            app,
            key,
            Style::Answer,
            &mut draft.marks,
            &mut draft.answers[index],
            "Добавить ответ...",
            100,
        );
        rows.push(row);
        let lines = fields::split_lines(&mut draft.answers[index]);
        if !lines.is_empty() {
            paste = Some((index + 1, lines));
        }
        if index + 1 < len {
            ui.painter().line_segment(
                [
                    row.left_bottom() + Vec2::new(55., -1.),
                    row.right_bottom() - Vec2::new(8., 1.),
                ],
                egui::Stroke::new(1., color("shadowFg")),
            );
        }
        let center = row.min + Vec2::new(34., 21.);
        let glyph = Rect::from_center_size(center, Vec2::splat(22.));
        let id = ui.scope_id().with(("answer-option", index));
        if !draft.answer_used(index) {
            ui.painter()
                .circle_filled(center, 10., color("windowBgActive"));
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                "+",
                semibold(16.),
                Color32::WHITE,
            );
            if ui.interact(glyph.expand(6.), id, Sense::click()).clicked() {
                form.fields.focus(key);
            }
        } else if form.quiz {
            let checked = draft.correct.contains(&index);
            if draft.multiple {
                crate::ui::controls::check_with_id(ui, id, glyph, checked, false);
            } else {
                crate::ui::controls::paint_radio(ui, id, center, checked);
            }
            if ui
                .interact(glyph.expand(6.), id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                if checked {
                    draft.correct.retain(|i| *i != index);
                } else {
                    if !draft.multiple {
                        draft.correct.clear();
                    }
                    draft.correct.push(index);
                }
            }
        } else {
            let hit = ui
                .interact(glyph.expand(6.), id, Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            let cache = egui::Id::unique("poll-order-icon");
            let texture=ui.ctx().data(|d|d.get_temp::<egui::TextureHandle>(cache)).unwrap_or_else(||{
                let icon=assets::load_svg_mask(ui.ctx(),"poll-order",include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/poll/general/menu_poll_order.svg"),48);
                ui.ctx().data_mut(|d|d.insert_temp(cache,icon.clone()));
                icon
            });
            assets::paint_icon(
                ui.painter(),
                &texture,
                Rect::from_center_size(center, Vec2::splat(24.)),
                color("historyComposeIconFg"),
            );
            if hit.drag_started_by(egui::PointerButton::Primary) {
                form.drag = Some(index);
            }
        }
        attach(ui, app, panel, key);
    }
    let draft = &mut panel.poll;
    let form = &mut panel.poll_form;
    if let Some(from) = form.drag {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            form.drag = None;
        } else if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let to = rows
                .iter()
                .enumerate()
                .filter(|(i, _)| draft.answer_used(*i))
                .min_by(|(_, a), (_, b)| {
                    (a.center().y - pos.y)
                        .abs()
                        .total_cmp(&(b.center().y - pos.y).abs())
                })
                .map(|(i, _)| i)
                .unwrap_or(from);
            if to != from && from < len && to < len {
                let r = rows[to];
                let y = if to > from { r.bottom() } else { r.top() };
                ui.painter().hline(
                    r.x_range(),
                    y,
                    egui::Stroke::new(2., color("lightButtonFg")),
                );
                if ui.input(|i| i.pointer.primary_released()) {
                    reorder(form, draft, from, to);
                }
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            form.drag = None;
        }
    }
    if let Some(index) = form
        .fields
        .take_remove()
        .filter(|i| *i < len && !draft.answer_used(*i))
    {
        draft.answers.remove(index);
        remap_rows(form, draft, |i| {
            (i != index).then_some(i - usize::from(i > index))
        });
    } else if let Some((start, lines)) = paste {
        let count = lines.len();
        draft.answers.splice(start..start, lines);
        remap_rows(form, draft, |i| Some(if i < start { i } else { i + count }));
        form.fields.focus(Key::Item(start + count - 1));
    }
    while draft.answers.len() >= 2
        && (draft.answers.len() - 2..draft.answers.len()).all(|i| !draft.answer_used(i))
    {
        let end = draft.answers.len() - 1;
        draft.answers.pop();
        remap_rows(form, draft, |i| (i != end).then_some(i));
        form.fields.focus(Key::Item(end - 1));
    }
    let len = draft.answers.len();
    if len < draft.answer_limit && (len == 0 || draft.answer_used(len - 1)) {
        draft.answers.push(String::new());
    }
    draft.correct = draft
        .correct
        .iter()
        .copied()
        .filter(|i| draft.answer_used(*i))
        .collect();
}

fn counter(ui: &mut egui::Ui, panel: &Panel) {
    let count = (0..panel.poll.answers.len())
        .filter(|index| panel.poll.answer_used(*index))
        .count();
    let free = panel.poll.answer_limit.saturating_sub(count) as i32;
    let text = if free == 0 {
        "Достигнут предел вариантов ответа".into()
    } else {
        format!(
            "Можно добавить ещё {free} {} ответа.",
            crate::ui::chats::plural_ru(free, "вариант", "варианта", "вариантов")
        )
    };
    fields::info(ui, &text, 44.);
}

macro_rules! poll_icon {
    ($kind:literal) => {
        include_bytes!(concat!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/poll/filled/filled_poll_",
            $kind,
            ".svg"
        ))
    };
}

fn setting(
    ui: &mut egui::Ui,
    label: &str,
    detail: &str,
    icon: &[u8],
    background: u32,
    value: &mut bool,
    enabled: bool,
) -> bool {
    let fg = color("windowSubTextFg");
    let text = ui.painter().layout(
        detail.to_owned(),
        FontId::proportional(13.),
        fg,
        (ui.available_width() - 146.).max(65.),
    );
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            (text.rows.len() as f32 * 18. + 36.).max(72.),
        ),
        Sense::hover(),
    );
    let center = row.min + Vec2::new(36., 26.);
    let toggle = Rect::from_min_size(row.right_top() + Vec2::new(-52., 13.), Vec2::new(32., 18.));
    let response = ui.interact(
        Rect::from_min_max(row.min, egui::pos2(toggle.left(), row.bottom())),
        ui.scope_id().with(("poll-setting", label)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.hovered() {
        ui.painter().rect_filled(row, 0., color("windowBgOver"));
    }
    ui.painter().rect_filled(
        Rect::from_center_size(center, Vec2::splat(26.)),
        10.,
        Color32::from_rgb(
            (background >> 16) as u8,
            (background >> 8) as u8,
            background as u8,
        ),
    );
    let size = (20. * ui.ctx().pixels_per_point().ceil().clamp(1., 2.)) as u32;
    let id = egui::Id::unique(("poll-source-icon", label, size));
    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let texture = assets::load_svg_mask(ui.ctx(), label, icon, size);
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
    assets::paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(center, Vec2::splat(20.)),
        Color32::WHITE,
    );
    ui.painter().text(
        row.min + Vec2::new(68., 8.),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(13.),
        color("windowFg"),
    );
    ui.painter().galley(row.min + Vec2::new(68., 27.), text, fg);
    let changed = appearance::toggle_at(
        ui,
        toggle,
        ui.scope_id().with(("poll-switch", label)),
        value,
        enabled,
    );
    if enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        && !changed
    {
        *value = !*value;
        true
    } else {
        changed
    }
}

fn options(ui: &mut egui::Ui, app: &mut RAyugramApp, panel: &mut Panel) {
    let draft = &mut panel.poll;
    let form = &mut panel.poll_form;
    if !panel.broadcast {
        let mut names = !draft.anonymous;
        if setting(
            ui,
            "Имена участников",
            "Рядом с ответами отображаются имена всех голосовавших.",
            poll_icon!("view"),
            0x56b3f5,
            &mut names,
            true,
        ) {
            draft.anonymous = !names;
        }
    }
    if setting(
        ui,
        "Несколько ответов",
        "Участники могут выбрать более одного варианта ответа.",
        poll_icon!("multiple"),
        0xed9f20,
        &mut draft.multiple,
        true,
    ) && !draft.multiple
    {
        draft.correct.truncate(1);
    }
    if !panel.broadcast {
        setting(
            ui,
            "Добавление вариантов",
            "Участники могут предлагать новые варианты.",
            poll_icon!("add"),
            0x56b3f5,
            &mut draft.open_answers,
            !form.quiz,
        );
    }
    setting(
        ui,
        "Изменение ответа",
        "Участники могут изменить выбранный ответ.",
        poll_icon!("revote"),
        0xb580e2,
        &mut draft.revoting,
        !form.quiz,
    );
    setting(
        ui,
        "Случайный порядок",
        "Ответы отображаются у всех участников в случайном порядке.",
        poll_icon!("shuffle"),
        0xf2925b,
        &mut draft.shuffle,
        true,
    );
    if setting(
        ui,
        "Правильный ответ",
        "Отметьте один или несколько правильных вариантов.",
        poll_icon!("correct"),
        0x6dc534,
        &mut form.quiz,
        !form.fixed_quiz,
    ) {
        if !form.quiz {
            draft.correct.clear();
        } else {
            draft.open_answers = false;
            draft.revoting = false;
            form.fields.end();
        }
    }
    if panel.broadcast {
        setting(
            ui,
            "Только подписчики",
            "Голосовать могут только подписавшиеся 24+ часа назад.",
            poll_icon!("subscribers"),
            0x7595ff,
            &mut draft.subscribers,
            true,
        );
        setting(
            ui,
            "Ограничение географии",
            "Голосовать могут только пользователи из выбранных стран.",
            poll_icon!("country"),
            0x56b3f5,
            &mut form.country,
            true,
        );
        if form.country {
            if controls::row(
                ui,
                "Выбранные страны",
                &form.catalog.label(&form.selected),
                None,
            )
            .clicked()
            {
                form.countries = Some(countries::Picker::new(&form.catalog, &form.selected));
            }
            draft.countries.clone_from(&form.selected);
        } else {
            draft.countries.clear();
        }
    }
    if setting(
        ui,
        "Ограничение срока",
        "Опрос автоматически завершится в заданное время.",
        poll_icon!("deadline"),
        0xf06964,
        &mut form.deadline,
        true,
    ) && form.deadline
    {
        form.fields.end();
    }
    if form.deadline {
        form.duration.show(ui, app, draft);
    } else {
        draft.close_date = None;
        draft.close_period = None;
    }
    ui.add_space(1.);
    if form.quiz {
        fields::heading(ui, "Объяснение", 37., 23.);
        form.fields.input(
            ui,
            app,
            Key::Solution,
            Style::Solution,
            &mut draft.marks,
            &mut draft.solution,
            "Объяснение (необязательно)",
            200,
        );
        attach(ui, app, panel, Key::Solution);
        fields::info(
            ui,
            "Участники увидят этот текст, если выберут неправильный ответ (полезно для образовательных тестов).",
            78.,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, MouseWheelUnit, Pos2, RawInput, Shape};

    fn frame(
        ctx: &egui::Context,
        app: &mut RAyugramApp,
        screen: Rect,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                let body = Rect::from_min_max(
                    screen.min + Vec2::new(0., crate::ui::window::CAPTION_HEIGHT),
                    screen.max,
                );
                let mut root = ui.new_child(egui::UiBuilder::new().max_rect(body));
                super::super::show(&mut root, app);
            },
        );
        output.textures_delta.clear();
        output
    }

    fn visible_text(output: &egui::FullOutput, label: &str) -> Option<Rect> {
        output.shapes.iter().find_map(|clipped| {
            let Shape::Text(text) = &clipped.shape else {
                return None;
            };
            let bounds = text.galley.rect.translate(text.pos.to_vec2());
            (text.galley.job.text == label && clipped.clip_rect.contains(bounds.center()))
                .then_some(bounds)
        })
    }

    #[test]
    fn reorder_keeps_the_correct_answer_and_file_with_the_edited_row() {
        let mut form = Form::default();
        let mut draft = PollDraft {
            question: "Тест".into(),
            answers: vec!["A".into(), "B".into(), "C".into(), String::new()],
            correct: vec![0, 2],
            ..Default::default()
        };
        draft
            .answer_media
            .insert(0, PollAttachment::Link("https://example.com/1".into()));
        draft
            .answer_media
            .insert(1, PollAttachment::Link("https://example.com/2".into()));
        reorder(&mut form, &mut draft, 0, 2);
        assert_eq!(draft.answers, ["B", "C", "A", ""]);
        assert_eq!(draft.correct, [2, 1]);
        assert!(
            matches!(draft.answer_media.get(&0),Some(PollAttachment::Link(s)) if s.ends_with("/2"))
        );
        assert!(
            matches!(draft.answer_media.get(&2),Some(PollAttachment::Link(s)) if s.ends_with("/1"))
        );
        reorder(&mut form, &mut draft, 2, 0);
        assert_eq!(draft.correct, [0, 2]);
        assert!(draft.valid());
    }
    fn key(key: egui::Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    fn click(
        ctx: &egui::Context,
        app: &mut RAyugramApp,
        screen: Rect,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) {
        frame(ctx, app, screen, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                screen,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    }
    fn form(broadcast: bool, mode: super::super::Mode) -> (egui::Context, RAyugramApp, Rect) {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.broadcast = broadcast;
        app.selected_chat = Some(chat.id);
        super::super::open(&mut app, &chat, mode);
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(960., 1048.));
        for _ in 0..3 {
            frame(&ctx, &mut app, screen, vec![]);
        }
        (ctx, app, screen)
    }
    fn settle(ctx: &egui::Context, app: &mut RAyugramApp, screen: Rect) -> egui::FullOutput {
        for _ in 0..8 {
            frame(ctx, app, screen, vec![]);
        }
        frame(ctx, app, screen, vec![])
    }

    #[test]
    fn poll_formatting_is_scoped_to_the_caption_and_escape_returns_to_the_form() {
        use egui::PointerButton::{Primary, Secondary};
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let out = settle(&ctx, &mut app, screen);
        let at = visible_text(&out, "Описание (необязательно)").unwrap().center();
        click(&ctx, &mut app, screen, at, Secondary);
        let out = settle(&ctx, &mut app, screen);
        let format = visible_text(&out, "Форматирование").unwrap().center();
        click(&ctx, &mut app, screen, format, Primary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Цитата").is_some());
        let link = visible_text(&out, "Добавить ссылку").unwrap().center();
        click(&ctx, &mut app, screen, link, Primary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Добавить ссылку").is_some());
        assert!(visible_text(&out, "Новый опрос").is_none());
        frame(&ctx, &mut app, screen, vec![key(egui::Key::Escape, Modifiers::NONE)]);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Новый опрос").is_some());
        let question = visible_text(&out, "Текст вопроса").unwrap().center();
        click(&ctx, &mut app, screen, question, Secondary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Выбрать всё").is_some());
        assert!(visible_text(&out, "Форматирование").is_none());
    }

    #[test]
    fn poll_caption_styles_use_utf16_and_independent_undo() {
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let out = settle(&ctx, &mut app, screen);
        let at = visible_text(&out, "Описание (необязательно)").unwrap().center();
        click(&ctx, &mut app, screen, at, egui::PointerButton::Primary);
        frame(&ctx, &mut app, screen, vec![Event::Text("Тест🐈".into())]);
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        let run = |app: &mut RAyugramApp, k| {
            frame(&ctx, app, screen, vec![key(k, ctrl)]);
            settle(&ctx, app, screen);
            let draft = &mut app.channel_settings.0.as_mut().unwrap().poll;
            assert_eq!(draft.description, "Тест🐈");
            draft.marks.edit(Key::Description).spans().to_vec()
        };
        assert!(run(&mut app, egui::Key::A).is_empty());
        let all = run(&mut app, egui::Key::B);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].range, crate::text::offsets::Utf16Range::new(0,6));
        assert!(matches!(all[0].kind, crate::text::entities::EntityKind::Bold));
        assert!(run(&mut app, egui::Key::Z).is_empty());
        assert_eq!(run(&mut app, egui::Key::Y), all);
        assert!(app.composer_emoji.is_empty());
    }

    #[test]
    fn poll_clip_routes_right_click_to_input_and_only_removes_on_explicit_action() {
        use egui::PointerButton::{Primary, Secondary};
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let out = settle(&ctx, &mut app, screen);
        let center = |out: &egui::FullOutput, label: &str| {
            visible_text(out, label)
                .unwrap_or_else(|| panic!("missing {label}"))
                .center()
        };
        let at = egui::pos2(637., center(&out, "Добавить ответ...").y);
        let key0 = Key::Item(0);
        app.channel_settings.0.as_mut().unwrap().poll.set_media(
            key0,
            Some(PollAttachment::Link("https://example.invalid".into())),
        );
        click(&ctx, &mut app, screen, at, Secondary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Выбрать всё").is_some());
        assert!(
            app.channel_settings
                .0
                .as_ref()
                .unwrap()
                .poll
                .get_media(key0)
                .is_some()
        );
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Новый опрос").is_some());
        assert!(visible_text(&out, "Выбрать всё").is_none());
        click(&ctx, &mut app, screen, at, Primary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Файл").is_none());
        for (i, label) in [
            "Фото или видео",
            "Геопозиция",
            "Стикер",
            "Ссылка",
            "Удалить",
        ]
        .into_iter()
        .enumerate()
        {
            let p = center(&out, label);
            assert!(
                (p.y - at.y - 22. - 34. * i as f32).abs() < 2.,
                "{label} at {p:?}, anchor {at:?}"
            );
        }
        click(&ctx, &mut app, screen, center(&out, "Удалить"), Primary);
        settle(&ctx, &mut app, screen);
        let draft = &app.channel_settings.0.as_ref().unwrap().poll;
        assert!(draft.get_media(key0).is_none());
        assert_eq!(draft.answers.len(), 1);
    }

    #[test]
    fn poll_link_dialog_checks_blank_and_preserves_target_after_escape() {
        use egui::PointerButton::Primary;
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let out = settle(&ctx, &mut app, screen);
        let at = egui::pos2(
            637.,
            visible_text(&out, "Описание (необязательно)")
                .unwrap()
                .center()
                .y,
        );
        let go = |app: &mut RAyugramApp| {
            click(&ctx, app, screen, at, Primary);
            let out = settle(&ctx, app, screen);
            assert!(visible_text(&out, "Файл").is_some());
            assert!(visible_text(&out, "Стикер").is_none());
            let link = visible_text(&out, "Ссылка").unwrap().center();
            click(&ctx, app, screen, link, Primary);
            let out = settle(&ctx, app, screen);
            assert!(visible_text(&out, "Новый опрос").is_none());
            visible_text(&out, "Готово").unwrap().center()
        };
        let ok = go(&mut app);
        click(&ctx, &mut app, screen, ok, Primary);
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Готово").is_some());
        frame(
            &ctx,
            &mut app,
            screen,
            vec![Event::Text("  https://example.invalid/test  ".into())],
        );
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Enter, Modifiers::NONE)],
        );
        settle(&ctx, &mut app, screen);
        let url = |app: &RAyugramApp| {
            matches!(&app.channel_settings.0.as_ref().unwrap().poll.attachment,
            Some(PollAttachment::Link(value)) if value=="https://example.invalid/test")
        };
        assert!(url(&app));
        go(&mut app);
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        let out = settle(&ctx, &mut app, screen);
        assert!(visible_text(&out, "Новый опрос").is_some());
        assert!(url(&app));
    }

    #[test]
    fn poll_photo_preview_keeps_file_on_escape_then_removes_without_sending() {
        use egui::PointerButton::Primary;
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let file = crate::telegram::attachments::Item::from_image(image::RgbaImage::new(180, 100));
        app.channel_settings.0.as_mut().unwrap().poll.attachment =
            Some(PollAttachment::local(file, false).unwrap());
        let out = settle(&ctx, &mut app, screen);
        let at = egui::pos2(
            637.,
            visible_text(&out, "Описание (необязательно)")
                .unwrap()
                .center()
                .y,
        );
        click(&ctx, &mut app, screen, at, Primary);
        let out = settle(&ctx, &mut app, screen);
        assert!(
            visible_text(&out, "Заменить вложение").is_some()
                && visible_text(&out, "Рисовать").is_some()
        );
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        settle(&ctx, &mut app, screen);
        assert!(
            app.channel_settings
                .0
                .as_ref()
                .unwrap()
                .poll
                .attachment
                .is_some()
        );
        click(&ctx, &mut app, screen, at, Primary);
        let out = settle(&ctx, &mut app, screen);
        click(
            &ctx,
            &mut app,
            screen,
            visible_text(&out, "Удалить").unwrap().center(),
            Primary,
        );
        settle(&ctx, &mut app, screen);
        assert!(
            app.channel_settings
                .0
                .as_ref()
                .unwrap()
                .poll
                .attachment
                .is_none()
        );
    }

    #[test]
    fn deadline_presets_show_at_pointer_choose_and_escape_without_closing_the_poll() {
        use egui::PointerButton::{Primary, Secondary};
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let view = |app: &mut RAyugramApp| {
            // Wait for the same scroll-to-solution animation as in the window.
            for _ in 0..30 {
                frame(&ctx, app, screen, vec![]);
            }
            frame(&ctx, app, screen, vec![])
        };
        let out = view(&mut app);
        let quiz = visible_text(&out, "Правильный ответ").unwrap().center();
        click(&ctx, &mut app, screen, quiz, Primary);
        let out = view(&mut app);
        let pos = visible_text(&out, "Ограничение срока").unwrap().center();
        click(&ctx, &mut app, screen, pos, Primary);
        let out = view(&mut app);
        let at = visible_text(&out, "Завершение опроса").unwrap().center();
        click(&ctx, &mut app, screen, at, Secondary);
        assert!(visible_text(&view(&mut app), "3 часа").is_none());
        click(&ctx, &mut app, screen, at, Primary);
        let presets = view(&mut app);
        assert!(
            visible_text(&presets, "Завершение опроса")
                .unwrap()
                .center()
                .distance(at)
                < 2.
        );
        let three = visible_text(&presets, "3 часа").expect("visible poll deadline popup");
        assert!((three.left() - at.x - 59.).abs() < 2.);
        assert!(
            (three.center().y - at.y - 56.).abs() < 2.,
            "click {at:?}, row {three:?}"
        );
        click(&ctx, &mut app, screen, three.center(), Primary);
        let out = view(&mut app);
        assert!(visible_text(&out, "3 часа").is_none());
        assert_eq!(
            app.channel_settings.0.as_ref().unwrap().poll.close_period,
            Some(10800)
        );
        click(&ctx, &mut app, screen, at, Primary);
        let other = visible_text(&view(&mut app), "Другое").unwrap().center();
        click(&ctx, &mut app, screen, other, Primary);
        assert!(visible_text(&view(&mut app), "Окончание опроса").is_some());
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        let out = view(&mut app);
        assert!(visible_text(&out, "Окончание опроса").is_none());
        let at = visible_text(&out, "Завершение опроса").unwrap().center();
        click(&ctx, &mut app, screen, at, Primary);
        assert!(visible_text(&view(&mut app), "3 часа").is_some());
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        let out = view(&mut app);
        assert!(visible_text(&out, "3 часа").is_none());
        assert!(visible_text(&out, "Завершение опроса").is_some());
        assert_eq!(
            app.channel_settings.0.as_ref().unwrap().poll.close_period,
            Some(10800)
        );
    }
    #[test]
    fn geography_stages_changes_and_esc_preserves_unsent_poll() {
        let (ctx, mut app, screen) = form(true, super::super::Mode::Poll);
        let frame_ui = frame(&ctx, &mut app, screen, vec![]);
        assert!(visible_text(&frame_ui, "Имена участников").is_none());
        let pos = visible_text(&frame_ui, "Ограничение географии")
            .unwrap()
            .center();
        click(&ctx, &mut app, screen, pos, egui::PointerButton::Secondary);
        assert!(!app.channel_settings.0.as_ref().unwrap().poll_form.country);
        click(&ctx, &mut app, screen, pos, egui::PointerButton::Primary);
        frame(&ctx, &mut app, screen, vec![]);
        let out = frame(&ctx, &mut app, screen, vec![]);
        let row = visible_text(&out, "Выбранные страны").unwrap().center();
        click(&ctx, &mut app, screen, row, egui::PointerButton::Primary);
        for _ in 0..3 {
            frame(&ctx, &mut app, screen, vec![]);
        }
        let out = frame(&ctx, &mut app, screen, vec![]);
        let country = visible_text(&out, "Albania").unwrap().center();
        click(
            &ctx,
            &mut app,
            screen,
            country,
            egui::PointerButton::Primary,
        );
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Escape, Modifiers::NONE)],
        );
        let form = &app.channel_settings.0.as_ref().unwrap().poll_form;
        assert!(form.country && form.selected.is_empty() && form.countries.is_none());
    }
    #[test]
    fn title_tab_and_newline_paste_in_the_checklist_do_not_send() {
        let (ctx, mut app, screen) = form(false, super::super::Mode::Checklist);
        frame(&ctx, &mut app, screen, vec![Event::Text("Дела".into())]);
        frame(
            &ctx,
            &mut app,
            screen,
            vec![key(egui::Key::Tab, Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut app,
            screen,
            vec![Event::Paste("Да\n\nНет\nТри".into())],
        );
        let panel = app.channel_settings.0.as_ref().unwrap();
        assert!(panel.pending.is_none());
        assert_eq!(panel.checklist.title, "Дела");
        assert_eq!(panel.checklist.items, ["Да", "Нет", "Три", ""]);
    }
    #[test]
    fn form_toggle_works_at_both_label_and_switch_and_quiz_blocks_revote() {
        let (ctx, mut app, screen) = form(false, super::super::Mode::Poll);
        let out = frame(&ctx, &mut app, screen, vec![]);
        let multiple = visible_text(&out, "Несколько ответов").unwrap().center();
        let switch = egui::pos2(626., multiple.y + 5.);
        click(&ctx, &mut app, screen, switch, egui::PointerButton::Primary);
        assert!(!app.channel_settings.0.as_ref().unwrap().poll.multiple);
        click(
            &ctx,
            &mut app,
            screen,
            multiple,
            egui::PointerButton::Primary,
        );
        let quiz = visible_text(&out, "Правильный ответ").unwrap().center();
        click(&ctx, &mut app, screen, quiz, egui::PointerButton::Primary);
        let panel = app.channel_settings.0.as_ref().unwrap();
        assert!(
            panel.poll.multiple
                && panel.poll_form.quiz
                && !panel.poll.revoting
                && !panel.poll.open_answers
        );
    }
    #[test]
    fn viewport_resize_and_scroll_keep_poll_title_and_actions_visible() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        let mut chat = crate::ui::chats::tests::private_chat(42);
        chat.broadcast = true;
        app.selected_chat = Some(chat.id);
        super::super::open(&mut app, &chat, super::super::Mode::Poll);

        for size in [
            egui::vec2(800., 600.),
            egui::vec2(380., 480.),
            egui::vec2(1024., 900.),
            egui::vec2(800., 600.),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            frame(&ctx, &mut app, screen, vec![]);
            let output = frame(&ctx, &mut app, screen, vec![]);
            let modal = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("poll frame visible");
            assert!((modal.center().x - screen.center().x).abs() <= 1.);
            let body_top = crate::ui::window::CAPTION_HEIGHT;
            let body_center = (body_top + screen.bottom()) * 0.5;
            assert!((modal.center().y - body_center).abs() <= 1.);
            assert!(modal.top() >= body_top + 9. && modal.bottom() <= screen.bottom() - 9.);
            let title = visible_text(&output, "Новый опрос").expect("title is visible");
            let question = visible_text(&output, "Вопрос").expect("question is visible");
            let settings = visible_text(&output, "Настройки").expect("settings are visible");
            let cancel = visible_text(&output, "Отмена").expect("cancel is visible");
            let create = visible_text(&output, "Создать").expect("create is visible");
            assert!(
                title.center().y < question.center().y && question.center().y < settings.center().y
            );
            assert!(settings.center().y < cancel.center().y);
            assert_eq!(cancel.center().y, create.center().y);
            assert!(cancel.right() < create.left() && create.right() < modal.right());
            assert!((modal.bottom() - create.center().y - FOOTER_HEIGHT / 2.).abs() <= 1.);
        }

        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(800., 600.));
        let output = frame(&ctx, &mut app, screen, vec![]);
        let title = visible_text(&output, "Новый опрос").unwrap();
        let cancel = visible_text(&output, "Отмена").unwrap();
        let create = visible_text(&output, "Создать").unwrap();
        frame(
            &ctx,
            &mut app,
            screen,
            vec![
                Event::PointerMoved(screen.center()),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: egui::vec2(0., -1000.),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let mut output = frame(&ctx, &mut app, screen, vec![]);
        for _ in 0..5 {
            output = frame(&ctx, &mut app, screen, vec![]);
        }
        assert!(visible_text(&output, "Ограничение срока").is_some());
        assert!(visible_text(&output, "Вопрос").is_none());
        assert_eq!(visible_text(&output, "Новый опрос"), Some(title));
        assert_eq!(visible_text(&output, "Отмена"), Some(cancel));
        assert_eq!(visible_text(&output, "Создать"), Some(create));
    }
}
