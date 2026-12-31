use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};

use super::{
    Action, Panel,
    fields::{self, Style},
    poll,
};
use crate::{app::RAyugramApp, telegram::channel_settings::FormField as Key};
use crate::{
    telegram::channel_settings::Request,
    ui::theme::{color, semibold},
};

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    panel: &mut Panel,
    height: f32,
) -> Option<Action> {
    ui.spacing_mut().item_spacing.y = 0.;
    let max_height = (height - 20.).max(102.);
    ui.set_max_height(max_height);
    line(ui, "Новый список", 48., semibold(16.), "boxTitleFg");
    let draft = &mut panel.checklist;
    let ready = panel.pending.is_none();
    let fields = &mut panel.poll_form.fields;
    egui::ScrollArea::vertical()
        .id_salt("checklist-form")
        .max_height((max_height - 102.).max(1.))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add_enabled_ui(ready, |ui| {
                fields.navigate(ui, &draft.title, &draft.items, false, false);
                fields.input(
                    ui,
                    app,
                    Key::Title,
                    Style::ListTitle,
                    &mut draft.marks,
                    &mut draft.title,
                    "Название",
                    draft.limits.title,
                );
                divider(ui, 8.);
                fields::heading(ui, "Список задач", 36., 23.);
                let mut remove = fields.take_remove();
                let mut paste = None;
                let len = draft.items.len();
                for (index, item) in draft.items.iter_mut().enumerate() {
                    let row = fields.input(
                        ui,
                        app,
                        Key::Item(index),
                        Style::Task,
                        &mut draft.marks,
                        item,
                        "Добавить задачу...",
                        draft.limits.item,
                    );
                    let lines = fields::split_lines(item);
                    if !lines.is_empty() {
                        paste = Some((index + 1, lines));
                    }
                    if index + 1 < len {
                        ui.painter().line_segment(
                            [
                                row.left_bottom() + Vec2::new(23., -1.),
                                row.right_bottom() - Vec2::new(8., 1.),
                            ],
                            egui::Stroke::new(1., color("shadowFg")),
                        );
                    }
                    let rect = Rect::from_center_size(
                        row.right_center() - Vec2::new(22., 0.),
                        Vec2::splat(28.),
                    );
                    let response = ui
                        .interact(
                            rect,
                            ui.scope_id().with(("remove-task", index)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter_at(row).text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "×",
                        FontId::proportional(17.),
                        color(if response.hovered() {
                            "menuIconFgOver"
                        } else {
                            "menuIconFg"
                        }),
                    );
                    if response.clicked() {
                        remove = Some(index);
                    }
                }
                if let Some(index) = remove.filter(|i| *i < len) {
                    draft.items.remove(index);
                    fields.remap(&mut draft.marks, |i| {
                        (i != index).then_some(i - usize::from(i > index))
                    });
                    fields.focus(Key::Item(index.min(draft.items.len().saturating_sub(1))));
                } else if let Some((start, lines)) = paste {
                    let count = lines.len();
                    fields.remap(&mut draft.marks, |i| {
                        Some(if i < start { i } else { i + count })
                    });
                    draft.items.splice(start..start, lines);
                    fields.focus(Key::Item(start + count - 1));
                }
                while draft.items.len() >= 2
                    && draft
                        .items
                        .iter()
                        .rev()
                        .take(2)
                        .all(|s| s.trim().is_empty())
                {
                    let end = draft.items.len() - 1;
                    draft.items.pop();
                    fields.remap(&mut draft.marks, |i| (i != end).then_some(i));
                    fields.focus(Key::Item(end - 1));
                }
                if draft.items.len() < draft.limits.items
                    && draft
                        .items
                        .last()
                        .is_none_or(|item| !item.trim().is_empty())
                {
                    draft.items.push(String::new());
                }
                let used = draft
                    .items
                    .iter()
                    .filter(|item| !item.trim().is_empty())
                    .count();
                let left = draft.limits.items.saturating_sub(used) as i32;
                let label = if left == 0 {
                    "Достигнут предел задач".into()
                } else {
                    let noun = crate::ui::chats::plural_ru(left, "задачу", "задачи", "задач");
                    format!("Можно добавить ещё {left} {noun}.")
                };
                fields::info(ui, &label, 44.);
                fields::heading(ui, "Настройки", 41., 23.);
                check(
                    ui,
                    &mut draft.others_can_append,
                    "Совместное добавление задач",
                );
                check(
                    ui,
                    &mut draft.others_can_complete,
                    "Совместное выполнение задач",
                );
                fields.after(ui);
            });
            if !ready {
                ui.spinner();
            }
            if let Some(error) = &panel.error {
                ui.label(egui::RichText::new(error).color(color("attentionButtonFg")));
            }
        });
    let (footer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.), Sense::hover());
    let (create, left) = poll::footer_button(
        ui,
        footer,
        footer.right() - 10.,
        if panel.compose_target.is_some_and(|t| t.3) {
            "Запланировать"
        } else {
            "Создать"
        },
        ready,
    );
    let (cancel, _) = poll::footer_button(ui, footer, left - 6., "Отмена", ready);
    if create && !draft.valid() {
        let key = if draft.title.trim().is_empty()
            || draft.title.trim().encode_utf16().count() > draft.limits.title
        {
            Key::Title
        } else {
            Key::Item(
                draft
                    .items
                    .iter()
                    .position(|s| s.trim().encode_utf16().count() > draft.limits.item)
                    .unwrap_or(0),
            )
        };
        fields.invalid(key);
        ui.ctx().request_repaint();
        None
    } else if create {
        Some(Action::Request(Request::Checklist(draft.clone())))
    } else if cancel {
        Some(Action::Close)
    } else {
        None
    }
}

fn line(ui: &mut egui::Ui, text: &str, height: f32, font: FontId, fg: &'static str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter_at(rect).text(
        rect.left_center() + Vec2::new(24., 0.),
        Align2::LEFT_CENTER,
        text,
        font,
        color(fg),
    );
}

fn divider(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 0., color("windowBgOver"));
}

fn check(ui: &mut egui::Ui, value: &mut bool, label: &str) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.), Sense::click());
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *value = !*value;
    }
    let glyph = Rect::from_center_size(rect.left_center() + Vec2::new(33., 0.), Vec2::splat(22.));
    crate::ui::controls::check_with_id(ui, ui.scope_id().with(label), glyph, *value, false);
    ui.painter_at(rect).text(
        rect.left_center() + Vec2::new(54., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        color("windowFg"),
    );
}

#[cfg(test)]
#[test]
fn new_checklist_draws_checked_options_and_footer() {
    use crate::{app::RAyugramApp, model::ChatKind};
    let context = egui::Context::default();
    let mut app = RAyugramApp::isolated(&context);
    let mut saved = crate::ui::chats::tests::private_chat(42);
    saved.kind = ChatKind::Saved;
    app.selected_chat = Some(saved.id);
    super::open(&mut app, &saved, super::Mode::Checklist);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 656.));
    let mut output = None;
    for _ in 0..2 {
        let mut frame = context.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                super::show(ui, &mut app);
            },
        );
        frame.textures_delta.clear();
        output = Some(frame);
    }
    let output = output.unwrap();
    for title in [
        "Новый список",
        "Совместное добавление задач",
        "Совместное выполнение задач",
        "Отмена",
        "Создать",
    ] {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.job.text == title && shape.clip_rect.contains(text.galley.rect.translate(text.pos.to_vec2()).center()))),
            "Missing checklist label {title}");
    }
}
