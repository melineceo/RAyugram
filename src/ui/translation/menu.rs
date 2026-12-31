//! history_view_translate_bar.cpp and historyTranslate* from ui/chat/chat.style.
use super::{RAyugramApp as App, TranslationProvider, languages};
use crate::ui::{
    appearance,
    assets::{MenuIcon, paint_icon},
    chats::menu_row,
    dialog_quick::animation,
    history_menu,
    language::Picker,
    theme::{color, semibold},
};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Ui, Vec2, vec2};

#[derive(Clone, Copy)]
enum Action {
    Choose,
    Ignore,
    Hide,
    Info,
}

fn divider(ui: &mut Ui) {
    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
    ui.painter()
        .rect_filled(slot.shrink2(vec2(0., 4.)), 0., color("windowBgOver"));
}
fn choose(ui: &mut Ui, app: &App) -> bool {
    let (rect, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(
            rect,
            0.,
            color(if hit.is_pointer_button_down_on() {
                "windowBgRipple"
            } else {
                "windowBgOver"
            }),
        );
    }
    paint_icon(
        ui.painter(),
        &app.assets.menu[&MenuIcon::Translate],
        Rect::from_center_size(rect.left_center() + vec2(27., 0.), Vec2::splat(24.)),
        color("windowBoldFg"),
    );
    let at = rect.left_center() + vec2(54., 0.);
    ui.painter().text(
        at - vec2(0., 8.5),
        Align2::LEFT_CENTER,
        "Перевод:",
        FontId::proportional(13.),
        color("windowFg"),
    );
    ui.painter().text(
        at + vec2(0., 8.5),
        Align2::LEFT_CENTER,
        languages::name(&app.translation.language),
        FontId::proportional(12.),
        color("windowSubTextFg"),
    );
    hit.clicked()
}
fn cocoon_row(ui: &mut Ui) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::click());
    let start = r.min + vec2(17., 16.);
    let font = FontId::proportional(12.);
    let ink = color("windowFg");
    ui.painter().text(
        start,
        Align2::LEFT_CENTER,
        "Перевод выполняется с помощью",
        font.clone(),
        ink,
    );
    let second = start + vec2(0., 18.);
    animation::draw_asset(
        ui.painter(),
        include_bytes!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/cocoon.tgs"
        ),
        Rect::from_center_size(second + vec2(10., 0.), Vec2::splat(20.)),
        ui.input(|i| i.time.rem_euclid(3.)),
        Some(3.),
        ink,
    );
    let title = ui.painter().text(
        second + vec2(23., 0.),
        Align2::LEFT_CENTER,
        "Cocoon.",
        semibold(12.),
        ink,
    );
    let fg = color("windowActiveTextFg");
    let link = ui.painter().text(
        title.right_center() + vec2(3., 0.),
        Align2::LEFT_CENTER,
        "Как это работает?",
        font,
        fg,
    );
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if ui.rect_contains_pointer(link) {
            ui.painter()
                .hline(link.x_range(), link.bottom() - 1., (1., fg));
        }
    }
    hit.clicked()
}

pub(super) fn show(
    ui: &mut Ui,
    app: &mut App,
    chat: i64,
    response: &egui::Response,
    offered: Option<&str>,
) {
    let cocoon = app.translation.provider == TranslationProvider::Telegram;
    let ignore = offered.map(|l| format!("Не переводить: {}", languages::name(l)));
    let measure = |s: &str, size: f32| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), FontId::proportional(size), color("windowFg"))
            .size()
            .x
    };
    let width = (measure(ignore.as_deref().unwrap_or("Перевод:"), 13.) + 71.)
        .max(if cocoon {
            measure("Перевод выполняется с помощью", 12.) + 42.
        } else {
            156.
        })
        .ceil();
    let at = response.rect.right_top() + vec2(-11., 30.);
    let mut action = None;
    egui::Popup::menu(response)
        .at_position(at)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(0.)
        .width(width)
        .frame(history_menu::history_popup_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if choose(ui, app) {
                action = Some(Action::Choose);
            }
            divider(ui);
            if let Some(label) = ignore {
                let icon = appearance::source_texture(
                    ui,
                    include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/block.png"
                    ),
                );
                if menu_row(ui, Some(&icon), &label, color("windowFg")).clicked() {
                    action = Some(Action::Ignore);
                }
            }
            let icon = appearance::source_texture(
                ui,
                include_bytes!(
                    "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/cancel.png"
                ),
            );
            if menu_row(ui, Some(&icon), "Скрыть", color("windowFg")).clicked() {
                action = Some(Action::Hide);
            }
            if cocoon {
                divider(ui);
                if cocoon_row(ui) {
                    action = Some(Action::Info);
                }
            }
            if action.is_some() {
                ui.close();
            }
        });
    match action {
        Some(Action::Choose) => {
            app.translation.choosing = Some(Picker::new(app, Some(&app.translation.language)))
        }
        Some(Action::Hide | Action::Ignore) if app.translation.peer_request.is_none() => {
            app.translation.ignore = if matches!(action, Some(Action::Ignore)) {
                offered.map(str::to_owned)
            } else {
                None
            };
            super::set_hidden(app, chat, true);
        }
        Some(Action::Info) => app.translation.about = true,
        _ => {}
    }
}

pub(super) fn undo(root: &Ui, app: &mut App, chat: i64) {
    let Some(deadline) = app.translation.undo_until else {
        return;
    };
    let now = std::time::Instant::now();
    if now >= deadline {
        app.translation.undo_until = None;
        app.translation.ignore = None;
        return;
    }
    root.ctx().request_repaint_after(deadline - now);
    let (text, label) = if let Some(ignored) = app.translation.ignore.as_ref() {
        (
            format!(
                "Язык «{}» добавлен в список «Не переводить».",
                languages::name(ignored)
            ),
            "Настройки",
        )
    } else {
        let scope = match app
            .chats
            .iter()
            .chain(&app.archived_chats)
            .find(|c| c.id == chat)
        {
            Some(c) if c.broadcast => "этого канала",
            Some(c)
                if matches!(
                    c.kind,
                    crate::model::ChatKind::Group | crate::model::ChatKind::Channel
                ) =>
            {
                "этой группы"
            }
            _ => "этого чата",
        };
        (format!("Панель перевода скрыта для {scope}."), "Отменить")
    };
    let hit = egui::Area::new(egui::Id::unique("undo-hidden-translation"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0., -24.))
        .show(root.ctx(), |ui| {
            let font = semibold(13.);
            let fg = color("mediaviewTextLinkFg");
            let right = ui
                .painter()
                .layout_no_wrap(label.to_owned(), font.clone(), fg)
                .size()
                .x
                + 24.;
            let width = 380f32.min((root.max_rect().width() - 20.).max(180.));
            let text = ui.painter().layout(
                text,
                FontId::proportional(13.),
                egui::Color32::WHITE,
                (width - right - 19.).max(50.),
            );
            let (r, _) = ui.allocate_exact_size(
                vec2(
                    (text.size().x + 19. + right).min(width),
                    text.size().y + 25.,
                ),
                Sense::hover(),
            );
            ui.painter()
                .rect_filled(r, 8., egui::Color32::from_black_alpha(210));
            ui.painter()
                .galley(r.min + vec2(19., 13.), text, egui::Color32::WHITE);
            let button = Rect::from_min_max(r.right_top() - vec2(right, 0.), r.max);
            ui.painter()
                .text(button.center(), Align2::CENTER_CENTER, label, font, fg);
            ui.interact(button, ui.scope_id().with("action"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        })
        .inner;
    if hit {
        app.translation.undo_until = None;
        if let Some(ignored) = app.translation.ignore.take() {
            app.translation.skip = Some((ignored, Picker::new(app, None)));
        } else {
            super::set_hidden(app, chat, false);
        }
    }
}
