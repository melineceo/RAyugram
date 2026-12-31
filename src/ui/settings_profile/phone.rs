//! Self-only local spoiler. A concealed number must not enter the widget's
//! painted text, layout cache or accessibility label.
use super::*;
#[cfg(test)]
mod tests;
use crate::ui::{appearance, chats, language, spoiler};
use egui::{Align2, vec2};

pub(in crate::ui) fn toggle(app: &mut RAyugramApp) {
    let id = app.account.id;
    if id <= 0 || app.ayu.streamer_mode {
        return;
    }
    let accounts = &mut app.settings.phone_spoiler_accounts;
    if !accounts.remove(&id) {
        accounts.insert(id);
    }
    app.settings_save_after = Some(Instant::now() + Duration::from_millis(500));
}

pub(in crate::ui) fn menu(
    ui: &egui::Ui,
    hit: &egui::Response,
    value: &str,
    hidden: bool,
    selection: Option<&str>,
) -> bool {
    let Some(menu) = appearance::context_at_pointer(hit) else {
        return false;
    };
    let copy = language::text(if selection.is_some_and(|s| s != value) {
        "Копировать выделенное"
    } else {
        "Копировать телефон"
    });
    let conceal = language::text("Скрыть под спойлер");
    let ink = color("windowFg");
    let width = |line: &str| {
        ui.painter()
            .layout_no_wrap(line.to_string(), FontId::proportional(13.), ink)
            .size()
            .x
    };
    let w = (width(&copy) + 71.).max(width(&conceal) + 96.).max(229.);
    let mut toggle = false;
    menu.frame(crate::ui::history_menu::history_popup_frame())
        .width(w)
        .show(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let icon = appearance::source_texture(
                ui,
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/copy.png"
                ),
            );
            let action = if selection.is_some() {
                chats::text_menu_row(ui, &copy, true)
            } else {
                chats::menu_row(ui, Some(&icon), &copy, ink)
            };
            if action.clicked() || action.secondary_clicked() {
                ui.ctx().copy_text(selection.unwrap_or(value).to_owned());
                ui.close();
            }
            let icon = appearance::source_texture(
                ui,
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/spoiler_on.png"
                ),
            );
            let action = chats::menu_row_with_padding(ui, Some(&icon), &conceal, ink, 42.);
            if hidden {
                let p = action.rect.right_center() - vec2(19., 0.);
                ui.painter().add(egui::Shape::line(
                    vec![p - vec2(6., 0.), p + vec2(-2., 3.), p + vec2(6., -4.)],
                    (1.6, color("windowActiveTextFg")),
                ));
            }
            if action.clicked() || action.secondary_clicked() {
                toggle = true;
                ui.close();
            }
        });
    toggle
}

pub(in crate::ui) fn mask(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect()
}

/// Returns true for a change in the per-account preference. Revealing the
/// spoiler with a left click lasts only while this field stays on screen.
pub(in crate::ui) fn show(
    ui: &egui::Ui,
    hit: &egui::Response,
    app: &RAyugramApp,
    value: &str,
    settings: bool,
) -> (bool, bool) {
    if app.ayu.streamer_mode {
        return (false, false);
    }
    let hidden = app
        .settings
        .phone_spoiler_accounts
        .contains(&app.account.id);
    let key = hit
        .id
        .with(("phone-revealed", app.account.id, app.auth_generation));
    let frame = ui.ctx().cumulative_frame_nr();
    let revealed = hidden
        && ui
            .data(|d| d.get_temp::<u64>(key))
            .is_some_and(|last| last.saturating_add(1) >= frame);
    let (at, align, size, ink) = if settings {
        (
            hit.rect.right_center() - vec2(22., 0.),
            Align2::RIGHT_CENTER,
            14.,
            color("windowActiveTextFg"),
        )
    } else {
        (
            hit.rect.min + vec2(22., 25.),
            Align2::LEFT_CENTER,
            13.,
            color("windowFg"),
        )
    };
    let mut copy = hit.clicked() && settings;
    let mut reveal = revealed;
    if hidden && !revealed {
        // Measure a digit mask rather than retaining the concealed text.
        let proxy = mask(value);
        let measure = ui
            .painter()
            .layout_no_wrap(proxy, FontId::proportional(size), ink);
        let r = align.anchor_size(at, measure.size());
        spoiler::fill(ui.painter(), r, spoiler::Kind::Text, ink);
        if hit.clicked() && hit.interact_pointer_pos().is_some_and(|p| r.contains(p)) {
            copy = false;
            reveal = true;
            ui.ctx().request_repaint();
        }
    } else {
        ui.painter()
            .text(at, align, value, FontId::proportional(size), ink);
    }
    let toggle = menu(ui, hit, value, hidden, None);
    if reveal && !toggle {
        ui.data_mut(|d| d.insert_temp(key, frame));
    } else {
        ui.data_mut(|d| d.remove::<u64>(key));
    }
    (toggle, copy)
}

pub(in crate::ui) fn row(ui: &mut egui::Ui, app: &mut RAyugramApp, phone: &str) {
    let icon =
        include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/phone.png");
    let hit =
        appearance::source_settings_row(ui, icon, "Номер телефона", None, !app.ayu.streamer_mode);
    let value = crate::telegram::profile::format_phone(phone);
    let (changed, copy) = show(ui, &hit, app, &value, true);
    if changed {
        toggle(app);
    }
    if copy {
        ui.ctx().copy_text(phone.to_owned());
        app.suggestion.result = Some(("Текст скопирован.".to_owned(), Instant::now()));
    }
}
