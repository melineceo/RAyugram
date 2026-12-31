use super::theme::semibold;
use crate::app::RAyugramApp;
use crate::ui::theme::color as palette_color;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Vec2};

fn ratio(ctx: &egui::Context) -> f32 {
    ctx.native_pixels_per_point().unwrap_or(1.).clamp(1., 8.)
}

fn upper_limit(ctx: &egui::Context) -> u16 {
    (300 / (ratio(ctx).ceil() as u16).clamp(1, 3)).max(200)
}

pub fn effective(ctx: &egui::Context, config: u16) -> u16 {
    if config == 0 {
        // eframe applies the monitor DPI to its logical points.
        if cfg!(target_os = "macos") && ratio(ctx).ceil() == 2. {
            110
        } else {
            100
        }
    } else {
        config.clamp(50, upper_limit(ctx))
    }
}

pub fn label(ctx: &egui::Context, scale: u16) -> String {
    let ratio = if cfg!(target_os = "macos") {
        1.
    } else {
        ratio(ctx)
    };
    format!("{}%", (f32::from(scale) * ratio).round() as u16)
}

pub fn slider(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    slider_with_padding(ui,app,60.,22.);
}

pub(super) fn intro_slider(ui: &mut egui::Ui, app: &mut RAyugramApp) {
    slider_with_padding(ui,app,21.,21.);
}

fn slider_with_padding(ui: &mut egui::Ui, app: &mut RAyugramApp, leading:f32, trailing:f32) {
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.), Sense::hover());
    // settingsScalePadding and MakeSliderWithLabel reserve "300%" and two spaces.
    let value_space = ui
        .painter()
        .layout_no_wrap(
            "  300%".into(),
            FontId::proportional(13.),
            palette_color("windowActiveTextFg"),
        )
        .size()
        .x;
    let left = row.left() + leading;
    let right = (row.right() - trailing - value_space).max(left + 15.);
    let rect = Rect::from_min_max(
        egui::pos2(left, row.top() + 7.),
        egui::pos2(right, row.top() + 22.),
    );
    let id = egui::Id::unique("settings-interface-scale");
    let mut values: Vec<_> = (50..=upper_limit(ui.ctx())).step_by(5).collect();
    let scale = effective(ui.ctx(), app.interface_scale);
    let current = match values.binary_search(&scale) {
        Ok(i) => i,
        Err(i) => {
            values.insert(i, scale);
            i
        }
    };
    let preview = ui.data(|d| d.get_temp::<u16>(id.with("preview")));
    let mut index = preview
        .and_then(|p| values.binary_search(&p).ok())
        .unwrap_or(current) as u16;
    let response = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                super::controls::settings_slider(
                    ui,
                    id,
                    &mut index,
                    0..=values.len() as u16 - 1,
                    true,
                )
            },
        )
        .inner;
    let selected = values[usize::from(index)];
    ui.painter().text(
        egui::pos2(row.right() - 22., rect.center().y),
        Align2::RIGHT_CENTER,
        label(ui.ctx(), selected),
        FontId::proportional(13.),
        palette_color("windowActiveTextFg"),
    );
    if response.is_pointer_button_down_on() || response.dragged() {
        ui.data_mut(|d| d.insert_temp(id.with("preview"), selected));
        preview_message(
            ui,
            rect,
            selected,
            app.interface_scale,
            usize::from(index),
            values.len(),
        );
    } else {
        ui.data_mut(|d| d.remove::<u16>(id.with("preview")));
        if (response.drag_stopped() && preview.is_some() || response.changed()) && selected != scale
        {
            app.set_interface_scale(selected);
        }
    }
}

fn preview_message(
    ui: &egui::Ui,
    rect: Rect,
    selected: u16,
    current: u16,
    index: usize,
    count: usize,
) {
    let factor = f32::from(selected) / f32::from(current);
    let font = FontId::proportional(13. * factor);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("scale-message-preview"),
    ));
    let body = painter.layout_no_wrap(
        "Do you know what time it is?".into(),
        font.clone(),
        palette_color("windowFg"),
    );
    let sender = painter.layout_no_wrap(
        "Bob Harris".into(),
        semibold(13. * factor),
        palette_color("windowActiveTextFg"),
    );
    let quote = painter.layout_no_wrap("Good morning!".into(), font, palette_color("windowFg"));
    let size = Vec2::new(
        body.size().x.max(quote.size().x + 11. * factor) + 26. * factor,
        body.size().y + sender.size().y + quote.size().y + 22. * factor,
    );
    let x = rect.left() + rect.width() * (index as f32) / (count - 1) as f32;
    let screen = ui.ctx().content_rect();
    let left = (x - size.x / 2.).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
    let top = (rect.top() - size.y - 8.).max(screen.top());
    let bubble = Rect::from_min_size(egui::pos2(left, top), size);
    painter.rect_filled(bubble, 6. * factor, palette_color("msgInBg"));
    let corner = bubble.min + egui::vec2(13., 7.) * factor;
    let reply = Rect::from_min_size(
        corner,
        Vec2::new(
            size.x - 26. * factor,
            sender.size().y + quote.size().y + 4. * factor,
        ),
    );
    painter.rect_filled(
        reply,
        3. * factor,
        palette_color("windowActiveTextFg").gamma_multiply(0.13),
    );
    painter.rect_filled(
        Rect::from_min_size(reply.min, Vec2::new(3. * factor, reply.height())),
        1. * factor,
        palette_color("windowActiveTextFg"),
    );
    let name = corner + egui::vec2(11., 2.) * factor;
    let text = name + egui::vec2(0., sender.size().y);
    painter.galley(name, sender, palette_color("windowActiveTextFg"));
    painter.galley(text, quote, palette_color("windowFg"));
    painter.galley(
        egui::pos2(corner.x, reply.bottom() + 4. * factor),
        body,
        palette_color("windowFg"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_previews_scale_without_changing_layout_until_release() {
        let ctx = egui::Context::default();
        let mut app = RAyugramApp::isolated(&ctx);
        app.set_interface_scale(0);
        let frame = |app: &mut RAyugramApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480., 360.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| slider(ui, app));
            output.textures_delta.clear();
        };
        frame(&mut app, vec![]);
        let id = egui::Id::unique("settings-interface-scale");
        let rect = ctx.read_response(id).unwrap().rect;
        let start = rect.lerp_inside(egui::vec2(0.2, 0.5));
        let end = rect.lerp_inside(egui::vec2(0.7, 0.5));
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut app,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut app, vec![egui::Event::PointerMoved(end)]);
        let preview = ctx.data(|d| d.get_temp::<u16>(id.with("preview"))).unwrap();
        assert!(preview > 100);
        assert_eq!(app.settings.interface_scale_percent, 0);
        assert_eq!(app.interface_scale, 100);
        frame(&mut app, vec![button(end, false)]);
        assert_eq!(app.settings.interface_scale_percent, preview);
        assert_eq!(app.interface_scale, preview);
        frame(&mut app, vec![]);
        assert_eq!(ctx.zoom_factor(), f32::from(preview) / 100.);
    }
}
