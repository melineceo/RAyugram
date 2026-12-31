use super::*;

pub(super) enum Selection {
    Close,
    Emoji(Option<i64>),
}

pub(super) fn show(root: &Ui, app: &mut App, anchor: Pos2) -> Option<Selection> {
    let viewport = crate::ui::window::body_rect(root);
    let size = vec2(345., 322.).min(viewport.size());
    let min = (anchor - size).max(viewport.min).min(viewport.max - size);
    let bounds = Rect::from_min_size(min, size);
    let id = egui::Id::unique(("account-patterns", app.account.id));
    let mut result = None;
    let shown = egui::Modal::new(id)
        .area(
            egui::Area::new(id)
                .order(egui::Order::Foreground)
                .fixed_pos(min)
                .default_size(size)
                .movable(false),
        )
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::new().corner_radius(6.).fill(color("windowBg")))
        .show(root.ctx(), |ui| {
            ui.set_min_size(size);
            ui.shrink_clip_rect(bounds);
            result = crate::ui::emoji_panel::status::background(ui, &mut app.emoji_panel, bounds);
        });
    if let Some(value) = result {
        return Some(Selection::Emoji(value));
    }
    shown.should_close().then_some(Selection::Close)
}
