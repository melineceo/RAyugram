//! PinnedWidget is a history section with its own header, search and footer.
//! Reuse the regular history bubbles, including media and inline actions.
use super::{
    COMPOSE_BUTTON_HEIGHT, Chat, MainAction, RAyugramApp as App, TOP_BAR_BUTTON_SIZE,
    TOP_BAR_HEIGHT, TOP_BAR_ICON_POS, admin_shortcuts, embedded_search, history_toolbar_button,
    messages, peer_search, selection,
};
use crate::ui::{
    channel_tools::{self, pins, resource},
    theme::{color, semibold},
    widgets,
};
use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};

fn forms(n: usize) -> (&'static str, &'static str) {
    match (n % 100, n % 10) {
        (11..=14, _) => ("закреплённых", "сообщений"),
        (_, 1) => ("закреплённое", "сообщение"),
        (_, 2..=4) => ("закреплённых", "сообщения"),
        _ => ("закреплённых", "сообщений"),
    }
}

fn title(n: usize) -> String {
    if n == 0 {
        return "Загрузка...".into();
    }
    let (adjective, noun) = forms(n);
    format!("{n} {adjective} {noun}")
}

fn clear_label(count: usize, can: bool) -> String {
    if can {
        format!("Открепить {count} {}", forms(count).1).to_uppercase()
    } else {
        "Не показывать закреплённые сообщения".to_uppercase()
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut App,
    chat: &Chat,
    actions: &mut Vec<MainAction>,
) -> bool {
    if !pins::active(app, chat.id) {
        return false;
    }
    pins::refresh(app, chat);
    let selected = !selection::ids(ui.ctx(), chat.id).is_empty();
    if !selected && app.chat_search_active {
        embedded_search::show(ui, app, chat, actions);
        return true;
    }
    let escape = !selected
        && !channel_tools::is_open(app)
        && app.peer_info.chat.is_none()
        && !app.show_settings
        && !app.show_menu
        && !app.forwarding.selecting()
        && !app.emoji_panel.reaction_picker_open()
        && !app.channel_tools.pins.confirming()
        && ui.is_enabled()
        && ui.memory(|m| m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let count = app.channel_tools.pins.count();
    if escape || (!selection::header(ui, app, chat, true) && header(ui, app, chat, count)) {
        pins::close(app);
        return true;
    }
    let enabled = count > 0 && !app.channel_tools.pins.clearing();
    let can = pins::can_manage(app, chat.id);
    egui::Panel::bottom(("pinned-footer", chat.id))
        .exact_size(COMPOSE_BUTTON_HEIGHT)
        .frame(egui::Frame::NONE.fill(color("windowBg")))
        .show(ui, |ui| {
            if count == 0 {
                return;
            }
            let r = ui.available_rect_before_wrap();
            let hit = ui.interact(
                r,
                ui.scope_id().with("unpin"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if enabled {
                let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.is_pointer_button_down_on() {
                    ui.painter()
                        .rect_filled(r, 0., color("historyComposeButtonBgRipple"));
                } else if hit.hovered() {
                    ui.painter()
                        .rect_filled(r, 0., color("historyComposeButtonBgOver"));
                }
                if hit.clicked() {
                    pins::ask_all(app, chat.id);
                }
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                clear_label(count, can),
                semibold(13.),
                color(if enabled {
                    "windowActiveTextFg"
                } else {
                    "windowSubTextFg"
                }),
            );
        });
    messages(ui, app, chat, actions);
    true
}

fn header(ui: &mut egui::Ui, app: &mut App, chat: &Chat, count: usize) -> bool {
    egui::Panel::top(("pinned-header", chat.id))
        .exact_size(TOP_BAR_HEIGHT)
        .frame(egui::Frame::NONE.fill(color("windowBg")))
        .show(ui, |ui| {
            let r = ui.available_rect_before_wrap();
            let back = widgets::info_back(
                ui,
                Rect::from_min_size(r.min, vec2(52., TOP_BAR_HEIGHT)),
                ui.scope_id().with("back"),
            )
            .clicked();
            let mut right = r.right() - 4.;
            let mut slot = || {
                right -= TOP_BAR_BUTTON_SIZE;
                Rect::from_min_size(
                    pos2(right, r.top()),
                    vec2(TOP_BAR_BUTTON_SIZE, TOP_BAR_HEIGHT),
                )
            };
            admin_shortcuts(ui, app, chat, &mut slot);
            let search = slot();
            if history_toolbar_button(
                ui,
                search,
                "Поиск сообщений",
                "chat-top-bar-search",
                resource!("top_bar_search"),
                TOP_BAR_ICON_POS,
            )
            .clicked()
            {
                app.chat_search.clear();
                app.chat_search_active = true;
                app.channel_tools.search = Default::default();
                app.channel_tools.search.focus = true;
                peer_search::reset_scope(ui.ctx(), app, chat.id);
                let input = peer_search::input_id(ui.ctx(), app, chat.id);
                ui.memory_mut(|m| m.request_focus(input));
            }
            let text = super::ellipsize(
                ui,
                &title(count),
                semibold(14.),
                (search.left() - r.left() - 62.).max(1.),
            );
            ui.painter().text(
                pos2(r.left() + 52., r.center().y),
                Align2::LEFT_CENTER,
                text,
                semibold(14.),
                color("windowFg"),
            );
            back
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_and_clear_depend_on_count_and_permission() {
        assert_eq!(title(15), "15 закреплённых сообщений");
        assert_eq!(title(21), "21 закреплённое сообщение");
        assert_eq!(title(23), "23 закреплённых сообщения");
        assert_eq!(clear_label(15, true), "ОТКРЕПИТЬ 15 СООБЩЕНИЙ");
        assert_ne!(clear_label(15, false), clear_label(15, true));
    }
}
