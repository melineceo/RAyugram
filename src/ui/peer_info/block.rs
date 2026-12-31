use super::*;
use crate::telegram::{
    history_menu::Request as Work, peer_info::block::State as Flags, settings_security::labels::tr,
};
use crate::ui::{assets::MenuIcon, history_menu};

pub(in crate::ui) struct Confirmation {
    generation: u64,
    account: i64,
    flags: Flags,
    report: Option<bool>,
}

fn flags(app: &RAyugramApp, id: i64) -> Option<&Flags> {
    let info = app.peer_info.result.as_ref()?.as_ref().ok()?;
    info.block.as_ref().filter(|s| {
        app.peer_info.chat == Some(id) && s.id == id && id != app.account.id && info.bot.is_none()
    })
}

pub(super) fn activate(app: &mut RAyugramApp, chat: &Chat) {
    if chat.kind != ChatKind::Private || chat.bot || history_menu::busy(app) {
        return;
    }
    let Some(state) = flags(app, chat.id) else {
        return;
    };
    if state.blocked {
        history_menu::send(
            app,
            chat.id,
            Work::ProfileBlock {
                block: false,
                report: false,
            },
        );
    } else {
        let form = Confirmation {
            generation: app.auth_generation,
            account: app.account.id,
            flags: state.clone(),
            report: state.report_spam.then_some(true),
        };
        history_menu::confirm_person(app, chat.id, form);
    }
}

impl Confirmation {
    pub(in crate::ui) fn matches(&self, app: &RAyugramApp, chat: i64) -> bool {
        self.generation == app.auth_generation
            && self.account == app.account.id
            && flags(app, chat) == Some(&self.flags)
    }

    pub(in crate::ui) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &RAyugramApp,
    ) -> (bool, bool, bool) {
        let fg = color("boxTextFg");
        let name = app.display_text(&self.flags.name);
        let title =
            tr("lng_blocked_list_confirm_title", "Заблокировать {name}").replace("{name}", name);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
        crate::ui::appearance::paint_left_elided(
            ui,
            r,
            &title,
            crate::ui::theme::semibold(16.),
            color("boxTitleFg"),
            r.left() + 24.,
            r.right() - 24.,
        );
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = (ui.available_width() - 48.).max(1.);
        for (index, part) in tr(
            "lng_blocked_list_confirm_text",
            "Запретить {name} писать Вам сообщения и звонить через Telegram?",
        )
        .split("{name}")
        .enumerate()
        {
            let normal = egui::TextFormat {
                font_id: FontId::proportional(14.),
                line_height: Some(22.),
                color: fg,
                ..Default::default()
            };
            if index > 0 {
                job.append(
                    name,
                    0.,
                    egui::TextFormat {
                        font_id: crate::ui::theme::semibold(14.),
                        ..normal.clone()
                    },
                );
            }
            job.append(part, 0., normal);
        }
        let text = ui.painter().layout_job(job);
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), text.size().y + 20.),
            Sense::hover(),
        );
        ui.painter().galley(r.min + vec2(24., 0.), text, fg);
        if let Some(report) = &mut self.report {
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
            if hit.clicked() {
                *report = !*report;
            }
            let square = Rect::from_min_size(r.min + vec2(24., 0.), Vec2::splat(22.));
            crate::ui::controls::check_with_id(ui, hit.id, square, *report, hit.hovered());
            ui.painter().text(
                square.right_center() + vec2(14., 0.),
                Align2::LEFT_CENTER,
                tr("lng_report_spam", "Пожаловаться на спам"),
                FontId::proportional(14.),
                fg,
            );
            hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let (ok, cancel, _) = history_menu::footer(
            ui,
            tr("lng_blocked_list_confirm_ok", "Заблокировать"),
            true,
            true,
            false,
            !history_menu::busy(app),
        );
        (ok, cancel, self.report == Some(true))
    }
}

pub(super) fn action_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    chat: &Chat,
    actions: &mut Vec<Action>,
) {
    let state = flags(app, chat.id);
    let contact = super::contact::existing(app, chat).is_some();
    let share = super::contact::shareable(app, chat).is_some();
    if state.is_none() && !contact && !share {
        return;
    }
    divider(ui);
    ui.add_space(7.);
    if share
        && row(
            ui,
            "info/info_share",
            tr("lng_info_share_contact", "Поделиться контактом"),
            None,
        )
        .clicked()
    {
        actions.push(Action::ShareContact);
    }
    if contact {
        if row(
            ui,
            "info/info_edit",
            tr("lng_info_edit_contact", "Изменить контакт"),
            None,
        )
        .clicked()
        {
            actions.push(Action::EditContact);
        }
        if row(
            ui,
            "info/info_delete",
            tr("lng_info_delete_contact", "Удалить контакт"),
            None,
        )
        .clicked()
        {
            actions.push(Action::DeleteContact);
        }
    }
    let Some(state) = state else {
        ui.add_space(7.);
        return;
    };
    let label = if state.blocked {
        tr("lng_profile_unblock_user", "Разблокировать")
    } else {
        tr("lng_profile_block_user", "Заблокировать")
    };
    if row(ui, "info/info_block", label, None).clicked() {
        actions.push(Action::PersonBlock);
    }
    ui.add_space(7.);
}

pub(super) fn phone_menu(
    app: &RAyugramApp,
    hit: &egui::Response,
    number: &str,
    selection: Option<&str>,
) {
    let Some(menu) = crate::ui::appearance::context_at_pointer(hit) else {
        return;
    };
    menu.width(202.)
        .frame(history_menu::history_popup_frame())
        .style(history_menu::menu_style)
        .show(|ui| {
            let label = if selection.is_some_and(|s| s != number) {
                tr("lng_context_copy_selected", "Копировать выделенное")
            } else {
                tr("lng_profile_copy_phone", "Копировать телефон")
            };
            let text = ui.painter().layout_no_wrap(
                label.to_owned(),
                FontId::proportional(13.),
                color("windowFg"),
            );
            ui.set_width(
                (crate::ui::chats::pixel_text_width(&text, ui.ctx().pixels_per_point()) + 71.)
                    .max(202.),
            );
            let hit = if selection.is_some() {
                crate::ui::chats::text_menu_row(ui, label, true)
            } else {
                crate::ui::chats::menu_row(
                    ui,
                    Some(&app.assets.menu[&MenuIcon::Copy]),
                    label,
                    color("windowFg"),
                )
            };
            if hit.clicked() || hit.secondary_clicked() {
                ui.ctx().copy_text(selection.unwrap_or(number).to_owned());
                ui.close();
            }
        });
}
