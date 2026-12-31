use super::*;
use egui::{Align2, FontId};

// SetupPreviewMenu measures the menu rows before applying the padding
// around the dropdown. Its 10px shadow sits between the two visible parts.
const GAP: f32 = 8.;
const SHADOW: f32 = 10.;
const MENU_PAD: f32 = 6.;
const ITEM_HEIGHT: f32 = 34.;
const PHOTO_SKIP: f32 = 48.;

fn fit(size: Vec2, available: Vec2) -> Vec2 {
    let size = size.max(Vec2::splat(1.));
    let available = available.max(Vec2::splat(1.));
    (size * (available.x / size.x).min(available.y / size.y))
        .round()
        .max(Vec2::splat(1.))
}

fn size(data: &Media, available: Vec2) -> Vec2 {
    match data {
        Media::Sticker(item) => {
            let (w, h, _) = item.video_size();
            let max = if item.premium_sticker() {
                224. / 1.25
            } else {
                224.
            };
            fit(vec2(w as f32, h as f32), available.min(Vec2::splat(max)))
        }
        Media::Point(_) => fit(vec2(320., 180.), available.min(vec2(320., 180.))),
        Media::Local {
            item,
            as_file: false,
        } if item.kind == Kind::Photo => fit(
            vec2(item.width as f32, item.height as f32),
            available - Vec2::splat(2. * PHOTO_SKIP),
        ),
        _ => vec2(320., 80.).min(available),
    }
}

fn layout(data: &Media, bounds: Vec2, rows: usize) -> (Vec2, Vec2, f32) {
    let lines = rows as f32 * ITEM_HEIGHT;
    let menu = vec2(198., lines + MENU_PAD * 2.);
    let offset = MENU_PAD + SHADOW / 2.;
    let shift = (GAP + lines) / 2.;
    let available = bounds - vec2(0., 2. * shift);
    let space = (bounds.y - menu.y - GAP - SHADOW - 2. * offset).max(1.);
    let size = size(
        data,
        available.min(vec2(bounds.x, space)).max(Vec2::splat(1.)),
    );
    (size, menu, offset)
}

pub(super) fn paint(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    state: &mut State,
    r: Rect,
    data: &Media,
    full: bool,
) {
    if !ui.is_rect_visible(r) {
        return;
    }
    match data {
        Media::Sticker(item) => {
            let library = &mut app.emoji_panel.media;
            if full {
                let animate = crate::ui::power::effective(ui.ctx()).panel_stickers;
                library.paint_poll_preview(ui, item, r, animate);
            } else {
                library.paint_preview(ui, item, r, false, Color32::WHITE);
            }
        }
        Media::Local { item, as_file } => {
            let document = full && (*as_file || item.kind != Kind::Photo);
            let tile = if document {
                ui.painter().rect_filled(r, 6., color("windowBg"));
                let name = ui.painter().layout(
                    item.name.clone(),
                    crate::ui::theme::semibold(14.),
                    color("windowFg"),
                    f32::INFINITY,
                );
                let clip = Rect::from_min_max(r.min + vec2(78., 14.), r.max - vec2(14., 14.));
                ui.painter_at(clip)
                    .galley(clip.min + vec2(0., 4.), name, color("windowFg"));
                ui.painter().text(
                    clip.min + vec2(0., 38.),
                    Align2::LEFT_CENTER,
                    crate::media::presentation::format_file_size(item.bytes),
                    FontId::proportional(13.),
                    color("windowSubTextFg"),
                );
                Rect::from_center_size(r.left_center() + vec2(39., 0.), Vec2::splat(52.))
            } else {
                r
            };
            if let Some(image) = item.preview.as_ref() {
                if !state.images.iter().any(|(p, _)| Arc::ptr_eq(image, p)) {
                    state.images.push((
                        image.clone(),
                        ui.ctx().load_texture(
                            "poll-preview",
                            image.clone(),
                            egui::TextureOptions::LINEAR,
                        ),
                    ));
                }
                if let Some((_, t)) = state.images.iter().find(|(p, _)| Arc::ptr_eq(image, p)) {
                    chats::paint_rounded_texture(
                        ui.painter(),
                        t,
                        tile,
                        egui::CornerRadius::same(6),
                    );
                }
            } else {
                ui.painter()
                    .circle_filled(tile.center(), tile.width() / 2., color("msgFileInBg"));
                assets::paint_icon(
                    ui.painter(),
                    &Choice::File.icon(ui),
                    Rect::from_center_size(tile.center(), Vec2::splat(24.)),
                    Color32::WHITE,
                );
            }
        }
        Media::Point(point) => {
            if full {
                geo::article_map(ui, app, r, *point);
            } else {
                let mut tile = ui.new_child(egui::UiBuilder::new().max_rect(r));
                tile.shrink_clip_rect(r);
                geo::article_map(
                    &tile,
                    app,
                    Rect::from_center_size(r.center(), Vec2::splat(130.)),
                    *point,
                );
            }
        }
        Media::Link(url) => state.pages.paint(ui, app, r, url),
    }
}

pub(super) fn show(
    root: &egui::Ui,
    app: &mut RAyugramApp,
    state: &mut State,
    data: &Media,
) -> Option<Choice> {
    use Choice::*;
    let items: &[Choice] = match data {
        Media::Local {
            item,
            as_file: false,
        } if item.kind == Kind::Photo => &[Replace, Draw, Remove],
        Media::Point(_) => &[Open, Remove],
        _ => &[Replace, Remove],
    };
    let bounds = crate::ui::window::body_rect(root);
    let (size, menu, offset) = layout(data, bounds.size(), items.len());
    let id = egui::Id::unique("poll-media-preview");
    let mut dismiss = false;
    let modal = join::dialog(root, "poll-media-preview")
        .area(
            egui::Modal::default_area(id)
                .constrain_to(bounds)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0., offset)),
        )
        .backdrop_color(color("stickerPreviewBg"))
        .frame(egui::Frame::NONE)
        .show(root.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(
                vec2(size.x.max(menu.x), size.y + GAP + SHADOW + menu.y),
                Sense::hover(),
            );
            let r1 = Rect::from_center_size(r.center_top() + vec2(0., size.y / 2.), size);
            paint(ui, app, state, r1, data, true);
            let panel = Rect::from_center_size(r.center_bottom() - vec2(0., menu.y / 2.), menu);
            let above = Rect::from_min_max(r.min, egui::pos2(r.right(), panel.top()));
            dismiss = ui
                .interact(above, id.with("image"), Sense::click())
                .clicked();
            ui.painter().rect_filled(panel, 8., color("windowBg"));
            let mut child =
                ui.new_child(egui::UiBuilder::new().max_rect(panel.shrink2(vec2(0., MENU_PAD))));
            state.nav.rows(&mut child, items, true)
        });
    if dismiss || modal.should_close() {
        state.preview = None;
        root.ctx().request_repaint();
    }
    modal.inner
}

#[test]
fn sticker_preview_uses_the_body_center_and_keeps_the_dropdown_visible() {
    let item = Media::Sticker(Arc::new(crate::telegram::stickers::test_item(124)));
    let (picture, menu, y) = layout(&item, vec2(960., 1024.), 2);
    assert_eq!(picture, Vec2::splat(224.));
    assert_eq!(menu, vec2(198., 80.));
    let top = 24. + 512. + y - (picture.y + GAP + SHADOW + menu.y) / 2.;
    assert_eq!(top, 386.);
    assert_eq!(top + picture.y + GAP + SHADOW, 628.);
    let (picture, menu, y) = layout(&item, vec2(330., 240.), 2);
    assert!(picture.y + menu.y + SHADOW + GAP + 2. * y <= 240.);
    assert_eq!(fit(vec2(128., 512.), Vec2::splat(224.)), vec2(56., 224.));
}
