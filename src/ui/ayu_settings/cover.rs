//! Settings::Cover uses two selectable FlatLabels. Only the unselected
//! numeric ID has an icon in its context menu.
use super::{MenuIcon, RAyugramApp, elided_text, palette_color, semibold};
use crate::ui::{appearance, chats, fragment, history_menu};
use eframe::egui::{self, FontId, Pos2, Rect, Vec2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Hash)]
pub(super) enum Field {
    Name,
    Id,
}

pub(super) fn field(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    kind: Field,
    at: Pos2,
    max_width: f32,
) -> f32 {
    let (value, font, color, height, label) = match kind {
        Field::Name => (
            app.account.name.clone(),
            semibold(16.),
            palette_color("windowBoldFg"),
            22.,
            "Копировать имя",
        ),
        Field::Id => (
            app.account.id.to_string(),
            FontId::proportional(13.),
            palette_color("windowFg"),
            18.,
            "Скопировать ID",
        ),
    };
    let (display, width) =
        elided_text(ui, app.display_text(&value), font.clone(), color, max_width);
    let galley = ui.painter().layout_no_wrap(display, font, color);
    if app.ayu.streamer_mode || width <= 0. {
        ui.painter().galley(at, galley, color);
        return width;
    }
    let id = ui
        .scope_id()
        .with(("profile-header", kind, app.account.id, &value));
    let rect = Rect::from_min_size(at, vec2(width, height));
    if let Some(response) = fragment::cover_label(
        ui,
        id,
        rect,
        &value,
        galley,
        color,
        label,
        kind == Field::Id,
    ) {
        if let Some(popup) = appearance::context_at_pointer(&response) {
            let label = crate::ui::language::text(label);
            let text_width = ui
                .painter()
                .layout_no_wrap(
                    label.to_string(),
                    FontId::proportional(13.),
                    palette_color("windowFg"),
                )
                .size()
                .x;
            let width = 170f32.max(text_width.ceil() + 71.);
            popup
                .frame(history_menu::history_popup_frame())
                .width(width)
                .show(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_width(width);
                    let hit = chats::menu_row(
                        ui,
                        app.assets.menu.get(&MenuIcon::Copy),
                        &label,
                        palette_color("windowFg"),
                    );
                    if hit.clicked() || hit.secondary_clicked() {
                        ui.ctx().copy_text(value);
                        ui.close();
                    }
                });
        }
    }
    width
}
