//! Shared by the profile, chat list and Dialogs::Suggestions (FillChooseFilterMenu).
use super::*;
use crate::model::Chat;
use crate::telegram::{filters::ChatFilter, history_menu::Request};
use crate::ui::{chats, dialog_quick, history_menu, scroll};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Membership(i32, bool),
    Create,
}

pub(crate) fn available(app: &RAyugramApp, id: i64) -> bool {
    app.filter_dialogs.contains_key(&id) && app.filters.iter().any(|f| f.id != 0)
}

pub(crate) fn apply(app: &mut RAyugramApp, id: i64, choice: Choice) {
    let Some(dialog) = app.filter_dialogs.get(&id) else {
        return;
    };
    match choice {
        Choice::Create => {
            if !app.folder_editor.pending && can_create(app) {
                let mut draft = FolderEdit::new(None);
                draft.members.insert(id, Membership::Include);
                app.folder_editor = Editor {
                    draft: Some(draft),
                    ..Editor::default()
                };
            }
        }
        Choice::Membership(folder, add) => {
            if let Some(filter) = app.filters.iter().find(|f| f.id == folder && f.id != 0)
                && filter.contains(dialog) != add
                && (add || filter.can_remove(dialog))
            {
                let dialog = Box::new(dialog.clone());
                history_menu::send(
                    app,
                    id,
                    Request::FolderMembership {
                        folder,
                        add,
                        dialog,
                    },
                );
            }
        }
    }
}

pub(super) fn can_create(app: &RAyugramApp) -> bool {
    app.filters.iter().filter(|f| f.id != 0).count() < dialog_quick::folder_limit(app)
}

pub(crate) fn show(ui: &mut egui::Ui, app: &RAyugramApp, chat: &Chat) -> Option<Choice> {
    let dialog = app.filter_dialogs.get(&chat.id)?;
    let button = chats::menu_row(
        ui,
        app.assets.menu.get(&MenuIcon::AddToFolder),
        "Добавить в папку",
        color("windowFg"),
    );
    history_menu::arrow(ui, button.rect);
    let mut choice = None;
    // FillChooseFilterMenu closes on ordinary activation. Holding Ctrl
    // or Shift allows several memberships to be updated in one pass.
    let keep_open = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
    history_menu::submenu_with_behavior(
        ui,
        &button,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(232_f32.min(ui.ctx().content_rect().width()));
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let output = egui::ScrollArea::vertical()
                .id_salt(("chat-folders", chat.id))
                .max_height(310_f32.min((ui.ctx().content_rect().height() - 10.).max(1.)))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for folder in app.filters.iter().filter(|f| f.id != 0) {
                        let contains = folder.contains(dialog);
                        let enabled = if contains {
                            folder.can_remove(dialog)
                        } else {
                            !chat.community
                        } && !history_menu::busy(app);
                        if folder_row(ui, app, folder, contains, enabled) {
                            choice = Some(Choice::Membership(folder.id, !contains));
                            if !keep_open {
                                ui.close();
                            }
                        }
                    }
                    if can_create(app) && !app.ayu.streamer_mode && {
                        let create = chats::menu_row(
                            ui,
                            app.assets.menu.get(&MenuIcon::Folder),
                            "Создать новую папку",
                            color("windowFg"),
                        );
                        create.clicked() || create.secondary_clicked()
                    } {
                        choice = Some(Choice::Create);
                        ui.close();
                    }
                });
            scroll::overlay(ui, &output, scroll::Kind::Dialogs);
        },
    );
    choice
}

fn folder_row(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    folder: &ChatFilter,
    checked: bool,
    enabled: bool,
) -> bool {
    let grammers_tl_types::enums::TextWithEntities::Entities(title) = &folder.title;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (row, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.), sense);
    chats::reveal_menu_focus(ui, &r);
    if !ui.is_rect_visible(row) {
        return false;
    }
    let hover = enabled && (r.hovered() || r.has_focus());
    let bg = color(if hover { "windowBgOver" } else { "windowBg" });
    if hover {
        ui.painter().rect_filled(row, 0., bg);
    }
    let alpha = if enabled {
        1.
    } else {
        ui.visuals().disabled_alpha
    };
    let center = row.left_center();
    if checked && let Some(icon) = app.assets.menu.get(&MenuIcon::FolderCheck) {
        paint_icon(
            ui.painter(),
            icon,
            Rect::from_center_size(center + egui::vec2(27., 0.), Vec2::splat(24.)),
            color("mediaPlayerActiveFg").gamma_multiply(alpha),
        );
    }
    paint_left_elided(
        ui,
        row,
        app.display_text(&title.text),
        FontId::proportional(13.),
        color(if hover { "windowFgOver" } else { "windowFg" }).gamma_multiply(alpha),
        row.left() + 54.,
        row.right() - 44.,
    );
    if let Some(icon) = crate::ui::sidebar::filter_mask(ui.ctx(), folder) {
        let badge = Rect::from_min_size(
            egui::pos2(row.right() - 17. - 27., row.top() + 3.),
            Vec2::splat(27.),
        );
        paint_icon(
            ui.painter(),
            &icon,
            badge,
            color("dialogsUnreadBgMuted").gamma_multiply(alpha),
        );
        if app.filter_tags_enabled
            && let Some(c) = folder.color
        {
            let fg = crate::ui::theme::folder_tag_color(c).gamma_multiply(alpha);
            let at = badge.max - egui::vec2(4.5, 7.5);
            ui.painter().circle_filled(at, 6., bg);
            ui.painter().circle_filled(at, 4.5, fg);
        }
    }
    if enabled {
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        r.clicked() || r.secondary_clicked()
    } else {
        false
    }
}
