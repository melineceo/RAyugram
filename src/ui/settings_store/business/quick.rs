use std::{path::PathBuf, sync::mpsc};

use eframe::egui;

use crate::{
    telegram::{
        entities,
        store_settings::{QuickChange, valid_shortcut},
    },
    ui::{
        appearance::{divider_bar, no_icon_settings_row},
        theme::{color, semibold},
    },
};

use super::{Query, RAyugramApp, Request, field, header, load_or_retry, request, show_error};

struct Target {
    id: Option<i32>,
    name: String,
}

enum Dialog {
    Name {
        id: Option<i32>,
        name: String,
        focus: bool,
    },
    Delete {
        id: i32,
        message: Option<i32>,
    },
}

#[derive(Default)]
pub struct Draft {
    reserved: bool,
    target: Option<Target>,
    dialog: Option<Dialog>,
    text: String,
    editing: Option<crate::telegram::store_settings::QuickMessage>,
    file: Option<(PathBuf, bool)>,
    picker: Option<mpsc::Receiver<Option<(PathBuf, bool)>>>,
    revision: u64,
    random_id: Option<i64>,
}

impl Draft {
    pub fn new(app: &RAyugramApp) -> Self {
        Self {
            revision: app.store_settings.quick_revision,
            ..Default::default()
        }
    }

    pub(super) fn reserved(app: &RAyugramApp, name: String, id: Option<i32>) -> Self {
        Self {
            reserved: true,
            target: Some(Target { id, name }),
            ..Self::new(app)
        }
    }

    pub fn back(&mut self) -> bool {
        if self.dialog.take().is_some() {
            return true;
        }
        if self.target.take().is_none() {
            return false;
        }
        self.reset_composer();
        true
    }

    pub(super) fn close_dialog(&mut self) -> bool {
        self.dialog.take().is_some()
    }

    fn reset_composer(&mut self) {
        self.text.clear();
        self.editing = None;
        self.file = None;
        self.picker = None;
        self.random_id = None;
    }

    fn choose_file(&mut self, ctx: &egui::Context, photo: bool) {
        if self.picker.is_some() {
            return;
        }
        let (send, receive) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if photo {
                dialog = dialog.add_filter("Изображения", &["png", "jpg", "jpeg", "webp"]);
            }
            let _ = send.send(dialog.pick_file().map(|path| (path, photo)));
            ctx.request_repaint();
        });
        self.picker = Some(receive);
    }
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut RAyugramApp, draft: &mut Draft) {
    if draft.revision != app.store_settings.quick_revision {
        draft.revision = app.store_settings.quick_revision;
        draft.reset_composer();
    }
    if let Some(receive) = &draft.picker {
        match receive.try_recv() {
            Ok(file) => {
                draft.file = file;
                draft.random_id = None;
                draft.picker = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => draft.picker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    let mut target = draft.target.take();
    let busy = app
        .store_settings
        .pending
        .contains_key(&Query::QuickReplyChange);
    if target.is_none() {
        header::show(
            ui,
            &mut app.store_settings.business_header,
            header::Art::Replies,
            "Создайте заготовки для моментальной отправки сообщений, изображений и документов.",
        );
    }
    if app.store_settings.quick_replies.is_none() {
        load_or_retry(ui, app, Query::QuickReplies, Request::QuickReplies);
        draft.target = target;
        return;
    }
    let catalog = app.store_settings.quick_replies.as_ref().unwrap();
    if let Some(current) = &mut target {
        if current.id.is_none() {
            current.id = catalog
                .iter()
                .find(|reply| reply.name.eq_ignore_ascii_case(&current.name))
                .map(|reply| reply.id);
        }
        if let Some(id) = current.id {
            if let Some(reply) = catalog.iter().find(|reply| reply.id == id) {
                current.name.clone_from(&reply.name);
            } else if draft.reserved {
                current.id = None;
            } else {
                target = None;
            }
        }
    }
    if let Some(current) = target.as_ref() {
        messages(ui, app, draft, current, busy);
    } else {
        let limit = app
            .store_settings
            .premium
            .as_ref()
            .and_then(|promo| promo.limits.get("quick_replies_limit"))
            .copied()
            .unwrap_or(100) as usize;
        ui.add_space(6.);
        if catalog.len() < limit
            && no_icon_settings_row(ui, "Добавить быстрый ответ", None, !busy).clicked()
        {
            draft.dialog = Some(Dialog::Name {
                id: None,
                name: String::new(),
                focus: true,
            });
        }
        if !catalog.is_empty() {
            divider_bar(ui);
            for reply in catalog.iter().rev().filter(|reply| reply.count > 0) {
                let title = format!("/{}", reply.name);
                let count =
                    crate::ui::chats::plural_ru(reply.count, "сообщение", "сообщения", "сообщений");
                if no_icon_settings_row(
                    ui,
                    &title,
                    Some(&format!("{} {count}", reply.count)),
                    !busy,
                )
                .clicked()
                {
                    target = Some(Target {
                        id: Some(reply.id),
                        name: reply.name.clone(),
                    });
                }
            }
        }
        ui.add_space(6.);
    }
    draft.target = target;
    show_error(ui, app, Query::QuickReplyChange);
    if let Some(mut dialog) = draft.dialog.take()
        && modal(ui, app, draft, &mut dialog)
    {
        draft.dialog = Some(dialog);
    }
}

fn messages(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    draft: &mut Draft,
    target: &Target,
    busy: bool,
) {
    ui.label(egui::RichText::new(format!("/{}", target.name)).color(color("windowActiveTextFg")));
    let mut below_limit = true;
    if let Some(id) = target.id {
        if !draft.reserved {
            ui.horizontal(|ui| {
            ui.add_space(22.);
            if ui
                .add_enabled(!busy, egui::Button::new("Переименовать").frame(false))
                .clicked()
            {
                draft.dialog = Some(Dialog::Name {
                    id: Some(id),
                    name: target.name.clone(),
                    focus: true,
                });
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new("Удалить быстрый ответ").frame(false),
                )
                .clicked()
            {
                draft.dialog = Some(Dialog::Delete { id, message: None });
            }
            });
        }
        let Some((_, messages)) = app
            .store_settings
            .quick_messages
            .as_ref()
            .filter(|(shortcut, _)| *shortcut == id)
        else {
            load_or_retry(
                ui,
                app,
                Query::QuickReplyMessages(id),
                Request::QuickReplyMessages(id),
            );
            return;
        };
        divider_bar(ui);
        let limit = app
            .store_settings
            .premium
            .as_ref()
            .and_then(|data| data.limits.get("quick_reply_messages_limit"))
            .copied()
            .unwrap_or(20);
        below_limit = messages.len() < limit as usize;
        for message in messages {
            let text = if message.text.is_empty() {
                message.attachment.as_deref().unwrap_or_default()
            } else {
                &message.text
            };
            let rich = entities::from_tl(text, &message.entities);
            let galley = crate::ui::rich_text::galley(
                ui,
                &rich,
                color("windowFg"),
                (ui.available_width() - 44.).max(1.),
                false,
                14.,
            );
            let attachment = message
                .attachment
                .as_deref()
                .filter(|_| !message.text.is_empty());
            let text_height = galley.size().y;
            let height = text_height + 16. + if attachment.is_some() { 18. } else { 0. };
            let response = ui.allocate_response(
                egui::vec2(ui.available_width(), height),
                if busy {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click()
                },
            );
            if response.hovered() && !busy {
                ui.painter()
                    .rect_filled(response.rect, 0., color("windowBgOver"));
            }
            let start = response.rect.left_top() + egui::vec2(22., 8.);
            crate::ui::spoiler::cover(ui.painter(),start,&galley,&rich,color("windowSubTextFg"),None);
            ui.painter()
                .galley(start, galley, egui::Color32::PLACEHOLDER);
            if let Some(attachment) = attachment {
                ui.painter().text(
                    start + egui::vec2(0., text_height),
                    egui::Align2::LEFT_TOP,
                    attachment,
                    egui::FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
            }
            response.context_menu(|ui| {
                if ui.button("Изменить").clicked() {
                    draft.text.clone_from(&message.text);
                    draft.editing = Some(message.clone());
                    ui.close();
                }
                if ui.button("Удалить").clicked() {
                    draft.dialog = Some(Dialog::Delete {
                        id,
                        message: Some(message.id),
                    });
                    ui.close();
                }
            });
        }
    }
    if draft.editing.is_some()
        && no_icon_settings_row(ui, "Отменить редактирование", None, !busy).clicked()
    {
        draft.reset_composer();
    }
    ui.add_space(8.);
    if ui
        .add_enabled_ui(!busy, |ui| {
            field(ui, &mut draft.text, "Сообщение…", 4096, true)
        })
        .inner
        .changed()
    {
        draft.random_id = None;
    }
    if let Some((path, _)) = &draft.file {
        let label = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if no_icon_settings_row(ui, &label, Some("Убрать"), !busy).clicked() {
            draft.file = None;
            draft.random_id = None;
        }
    }
    if draft.editing.is_none() {
        ui.horizontal(|ui| {
            ui.add_space(22.);
            ui.add_enabled_ui(!busy && draft.picker.is_none(), |ui| {
                if ui.link("Изображение").clicked() {
                    draft.choose_file(ui.ctx(), true);
                }
                if ui.link("Документ").clicked() {
                    draft.choose_file(ui.ctx(), false);
                }
            });
        });
    }
    let editable_caption = draft
        .editing
        .as_ref()
        .is_some_and(|message| message.attachment.is_some());
    let enabled = !busy
        && (below_limit || draft.editing.is_some())
        && (!draft.text.trim().is_empty() || draft.file.is_some() || editable_caption);
    let label = if draft.editing.is_some() {
        "Сохранить изменения"
    } else {
        "Добавить сообщение"
    };
    if no_icon_settings_row(ui, label, None, enabled).clicked() {
        let formatted = crate::text::composer::parse_outgoing(&draft.text);
        let entities = entities::to_tl(&formatted).unwrap_or_default();
        let change = if let Some(message) = &draft.editing {
            if message.text == draft.text {
                draft.reset_composer();
                return;
            }
            let Some(shortcut) = target.id else { return };
            QuickChange::Edit {
                shortcut,
                message: message.id,
                text: formatted.text,
                entities,
            }
        } else {
            QuickChange::Add {
                name: target.name.clone(),
                text: formatted.text,
                entities,
                file: draft.file.clone(),
                random_id: *draft
                    .random_id
                    .get_or_insert_with(|| uuid::Uuid::new_v4().as_u64_pair().1 as i64),
            }
        };
        request(
            app,
            Query::QuickReplyChange,
            Request::QuickReplyChange(change),
        );
    }
    if busy {
        ui.spinner();
    }
}

fn modal(ui: &egui::Ui, app: &mut RAyugramApp, draft: &mut Draft, dialog: &mut Dialog) -> bool {
    let modal = egui::Modal::new(egui::Id::unique("quick-reply-dialog"))
        .frame(
            egui::Frame::new()
                .fill(color("boxBg"))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(24, 14)),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(272.);
            ui.spacing_mut().item_spacing.y = 0.;
            let change = match dialog {
                Dialog::Name { id, name, focus } => {
                    ui.label(
                        egui::RichText::new(if id.is_some() {
                            "Изменить сокращение"
                        } else {
                            "Новый быстрый ответ"
                        })
                        .font(semibold(17.))
                        .color(color("boxTitleFg")),
                    );
                    ui.add_space(12.);
                    ui.label("Укажите сокращение для этого ответа.");
                    ui.add_space(4.);
                    let response = ui.add_sized(
                        [272., 29.],
                        egui::TextEdit::singleline(name)
                            .char_limit(32)
                            .hint_text("Сокращение")
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO),
                    );
                    if std::mem::take(focus) {
                        response.request_focus();
                    }
                    ui.painter().hline(
                        response.rect.x_range(),
                        response.rect.bottom(),
                        egui::Stroke::new(2., color("activeLineFg")),
                    );
                    let name = name.trim();
                    let valid = valid_shortcut(name);
                    ui.add_space(8.);
                    if dialog_actions(ui, "Сохранить", valid, false)
                        || valid
                            && response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        ui.close();
                        if let Some(id) = id {
                            Some(QuickChange::Rename(*id, name.into()))
                        } else {
                            draft.target = Some(Target {
                                id: None,
                                name: name.into(),
                            });
                            None
                        }
                    } else {
                        None
                    }
                }
                Dialog::Delete { id, message } => {
                    ui.label(if message.is_some() {
                        "Удалить это сообщение из быстрого ответа?"
                    } else {
                        "Удалить этот быстрый ответ?"
                    });
                    ui.add_space(8.);
                    dialog_actions(ui, "Удалить", true, true).then(|| {
                        ui.close();
                        message.map_or(QuickChange::Delete(*id), |message| {
                            QuickChange::DeleteMessage(*id, message)
                        })
                    })
                }
            };
            if let Some(change) = change {
                request(
                    app,
                    Query::QuickReplyChange,
                    Request::QuickReplyChange(change),
                );
            }
        });
    !modal.should_close()
}

fn dialog_actions(ui: &mut egui::Ui, accept: &str, enabled: bool, destructive: bool) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let label = |text: &str, key: &'static str| {
            egui::RichText::new(text)
                .font(semibold(14.))
                .color(color(key))
        };
        let ink = if destructive {
            "attentionButtonFg"
        } else {
            "windowActiveTextFg"
        };
        let confirm = ui
            .add_enabled(enabled, egui::Button::new(label(accept, ink)).frame(false))
            .clicked();
        ui.add_space(14.);
        if ui
            .add(egui::Button::new(label("Отмена", "windowActiveTextFg")).frame(false))
            .clicked()
        {
            ui.close();
        }
        confirm
    })
    .inner
}
