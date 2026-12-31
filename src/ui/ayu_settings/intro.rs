//! settings_intro.cpp: signed-out settings share the real desktop preferences,
//! but don't offer account-dependent actions.
use super::*;
use crate::ui::{language, power, scale, scroll, settings_connection, theme, theme_selector};
use egui::{Id, vec2};

pub(crate) fn show(root: &egui::Ui, app: &mut RAyugramApp, viewport: Rect) {
    let (width, margin) = layer_size(viewport, 392.);
    let size_id = Id::unique("intro-settings-content");
    let (fresh, source) = layer::enter(root.ctx(), &mut app.settings_scroll_path, size_id);
    let layer = layer::Layer::load(
        root.ctx(),
        size_id,
        (viewport.height() - margin).max(1.),
        margin,
    );
    let id = Id::unique("intro-settings");
    let child = app.connection_ui.is_some()
        || app.peer_qr.is_some()
        || app.language.visible()
        || app.power.is_open();
    let area = egui::Modal::default_area(id)
        .anchor(
            Align2::CENTER_TOP,
            vec2(
                0.,
                viewport.top() - root.ctx().content_rect().top() + margin,
            ),
        )
        .fade_in(power::effective(root.ctx()).interface);
    let modal = egui::Modal::new(id)
        .area(area)
        .frame(
            egui::Frame::new()
                .fill(palette_color("boxBg"))
                .corner_radius(layer.corners()),
        )
        .backdrop_color(palette_color("layerBg"))
        .show(root.ctx(), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (bar, _) = ui.allocate_exact_size(vec2(width, 56.), Sense::hover());
            let header = draw_header(ui, bar, "Настройки", HeaderKind::Standalone);
            if fresh {
                scroll::reset(ui, "intro-preferences");
            }
            let scroll = scroll::vertical(ui, "intro-preferences", false)
                .scroll_source(source)
                .max_height((layer.height - 56. - layer.bottom).max(1.))
                .content_margin(layer.scroll_margin())
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    contents(ui, app);
                });
            layer.record(ui.ctx(), size_id, 56., &scroll);
            if scroll.state.clamped_offset().y > 0. {
                ui.painter().rect_filled(
                    Rect::from_min_size(bar.left_bottom(), vec2(width, 1.)),
                    0.,
                    palette_color("shadowFg"),
                );
            }
            scroll::overlay(ui, &scroll, scroll::Kind::History);
            ui.add_space(layer.bottom);
            header.close
        });
    // egui still reports a just-closed child as topmost for one frame.
    // Route a fresh Escape to the visible layer without dismissing both.
    if !child
        && (modal.inner
            || modal.should_close()
            || (!modal.any_popup_open
                && !egui::Popup::is_any_open(root.ctx())
                && root.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))))
    {
        app.login.intro_settings = false;
        app.power.close();
        #[cfg(windows)]
        {
            app.shell_links.checked = false;
        }
    }
    power::show(root.ctx(), app);
}

fn contents(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    divider_bar(ui);
    ui.add_space(6.);
    if settings_row(
        ui,
        &app.assets,
        MenuIcon::Translate,
        "Язык",
        Some(&app.settings.language.name),
        true,
    )
    .clicked()
    {
        language::open(app);
    }
    settings_connection::row(ui, app);
    #[cfg(windows)]
    {
        section_divider(ui);
        advanced::intro_window(ui, app);
    }
    section_divider(ui);
    let mut automatic = app.settings.interface_scale_percent == 0;
    if toggle_row(ui, "Масштаб по умолчанию", &mut automatic, true) {
        app.set_interface_scale(if automatic { 0 } else { app.interface_scale });
    }
    scale::intro_slider(ui, app);
    let current = theme::Embedded::current();
    if let Some(t) = theme_selector::show(ui, &app.settings.theme_accents) {
        app.set_embedded_theme(t);
    }
    if let Some(c) = theme::accent::show(ui, current, app.settings.theme_accents[current as usize])
    {
        app.set_theme_accent(c);
    }
    if !power::effective(ui.ctx()).interface {
        section_divider(ui);
        if no_icon_settings_row(ui, power::MENU_TITLE, None, true).clicked() {
            app.power.open(app.settings.power);
        }
    }
    section_divider(ui);
    if no_icon_settings_row(ui, "Вопросы о Telegram", None, true).clicked() {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab("https://telegram.org/faq"));
    }
    // Developer builds without embedded API credentials retain their local
    // connection form. It is never shown in a configured distribution.
    if !app.credentials_embedded()
        && matches!(
            app.login.step,
            crate::app::LoginStep::Phone | crate::app::LoginStep::Qr
        )
        && no_icon_settings_row(ui, "Настройки Telegram API", None, true).clicked()
    {
        app.stop_qr();
        app.login.step = crate::app::LoginStep::Phone;
        app.login.show_api = true;
        app.login.intro_settings = false;
    }
}
