use crate::ui::theme::color as palette_color;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Vec2};

use crate::ui::{Assets, assets::MenuIcon, paint_icon, style::metrics, theme::semibold};

// Ui::Tooltip::Show in HistoryInner and the admin log. A single timer per
// viewport also resets when a recycled row moves underneath a stationary cursor.
pub(super) fn delayed_cursor_tooltip(
    ui: &egui::Ui, rect: Rect, key: egui::Id, label: impl FnOnce() -> Option<String>,
) {
    #[derive(Clone, Copy)]
    struct Hover {
        key: egui::Id,
        point: Pos2,
        since: f64,
        frame: u64,
    }
    if !ui.is_enabled() || !ui.rect_contains_pointer(rect) {
        return;
    }
    let ctx = ui.ctx();
    let slot = egui::Id::unique(("history-time-hover", ctx.viewport_id()));
    let (point, now, ready) = ui.input(|i| (
        i.pointer.hover_pos(), i.time, i.focused && !i.pointer.any_down() && !i.pointer.any_click(),
    ));
    let Some(point) = point.filter(|_| ready && !egui::Popup::is_any_open(ctx)) else {
        ctx.data_mut(|d| d.remove::<Hover>(slot));
        return;
    };
    let frame = ctx.cumulative_frame_nr();
    let tip = ctx.data_mut(|d| {
        let mut tip = d.get_temp::<Hover>(slot).filter(|tip| {
            let delta = (point - tip.point).abs();
            tip.key == key && frame <= tip.frame + 1 && delta.x + delta.y <= 10.
                && (tip.point == point || now - tip.since >= 0.35)
        }).unwrap_or(Hover { key, point, since: now, frame });
        tip.frame = frame;
        d.insert_temp(slot, tip);
        tip
    });
    let delay = tip.since + 0.35 - now;
    if delay > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
    } else if let Some(text) = label() {
        cursor_tooltip(ctx, key, tip.point, text);
    }
}

/// Lay out a label with Windows' integer glyph advances. The measured width
/// is also used by the parent to position the button counter or tooltip.
pub(super) fn pixel_line(
    paint: &egui::Painter, label: &str, font_id: FontId, limit: f32, rows: usize,
) -> (std::sync::Arc<egui::Galley>, f32) {
    let mut job = egui::text::LayoutJob::default();
    job.round_output_to_gui = false;
    job.append(label, 0., egui::TextFormat {
        font_id: font_id.clone(),
        color: Color32::PLACEHOLDER,
        line_height: Some(18.),
        ..Default::default()
    });
    let full = paint.layout_job(job);
    // Windows measures the unkerned advances for these Open Sans labels.
    // Leave joined scripts and multi-codepoint emoji shaped as a unit.
    let scale = full.pixels_per_point;
    let width = if label.chars().all(|c| matches!(c, ' '..='~' | '\u{a0}'..='\u{24f}' | '\u{400}'..='\u{45f}')) {
        paint.fonts_mut(|fonts| {
            label.chars().map(|ch| (fonts.glyph_width(&font_id, ch) * scale).round()).sum::<f32>() / scale
        })
    } else {
        super::chats::pixel_text_width(&full, scale)
    };
    let gaps = full.rows.first().map_or(0, |row| row.glyphs.len().saturating_sub(1));
    let delta = width - full.size().x;
    if width <= limit && (gaps == 0 || delta.abs() < 0.01) {
        return (full, width);
    }
    let mut adjusted = (*full.job).clone();
    if gaps != 0 {
        adjusted.sections[0].format.extra_letter_spacing = (delta / gaps as f32).clamp(-0.5, 0.5);
    }
    if width > limit {
        adjusted.wrap.max_width = limit;
        adjusted.wrap.max_rows = rows;
        adjusted.wrap.break_anywhere = rows == 1;
    }
    (paint.layout_job(adjusted), width.min(limit))
}

pub(super) fn cursor_tooltip(ctx: &egui::Context, key: egui::Id, point: Pos2, label: String) {
    use egui::vec2;
    // lib_ui defaultTooltip has 5/2 px text padding plus a one-pixel border.
    let paint = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, key));
    let bounds = ctx.content_rect().shrink(10.);
    let limit = (bounds.width().min(800.) - 12.).max(1.);
    let mut lines = Vec::new();
    let mut count = 0;
    let mut width = 0_f32;
    for line in label.split('\n') {
        let (galley, advance) = pixel_line(&paint, line, FontId::proportional(13.), limit, 12 - count);
        width = width.max(advance);
        let height = galley.rows.len().max(1);
        lines.push((count, galley));
        count += height;
        if count >= 12 {
            break;
        }
    }
    let size = vec2(width.ceil() + 12., 18. * count as f32 + 6.);
    let mut pos = point + vec2(-20., 20.);
    pos.x = pos.x.min(bounds.right() - size.x).max(bounds.left());
    if pos.y + size.y > bounds.bottom() {
        pos.y = (point.y - size.y - 10.).max(bounds.top());
    }
    let tip = Rect::from_min_size(pos, size);
    paint.rect(
        tip,
        3.,
        palette_color("tooltipBg"),
        (1., palette_color("tooltipBorderFg")),
        egui::StrokeKind::Inside,
    );
    let paint = paint.with_clip_rect(tip.shrink(1.));
    let fg = palette_color("tooltipFg");
    for (index, galley) in lines {
        paint.galley(tip.min + vec2(6., 3. + 18. * index as f32), galley, fg);
    }
}

/// Regular info and history headers share the 32px info_back mask and 42px ripple.
pub(super) fn info_back(ui: &egui::Ui, rect: Rect, id: egui::Id) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    let texture = super::assets::load_adaptive_mask(
        ui.ctx(),
        "info-back",
        [
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back@2x.png"
            ),
            include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back@3x.png"
            ),
        ],
    );
    let center = egui::pos2(rect.left() + 27., rect.center().y);
    if response.is_pointer_button_down_on() || response.has_focus() {
        ui.painter()
            .circle_filled(center, 21., palette_color("windowBgOver"));
    }
    let tint = palette_color(if response.hovered() || response.has_focus() {
        "boxTitleCloseFgOver"
    } else {
        "boxTitleCloseFg"
    });
    paint_icon(
        ui.painter(),
        &texture,
        Rect::from_center_size(center, Vec2::splat(32.)),
        tint,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Назад"));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Назад")
}

// Shared row helper; the drawer currently paints its own rows with the same
// upstream metrics, the helper stays for other menu surfaces.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuRowResponse {
    pub activated: bool,
    pub toggled: Option<bool>,
}

/// Main menu (drawer) row, `window/window_main_menu.style: mainMenu`.
///
/// `itemPadding: margins(76px, 13px, 28px, 13px)`,
/// `itemIconPosition: point(26px, 8px)`, `itemStyle: semiboldTextStyle`,
/// `itemFg: windowBoldFg`, `itemFgOver: windowBoldFgOver`. The row height is
/// `13 + font->height + 13` = 44px.
#[allow(dead_code)]
pub fn menu_row(
    ui: &mut egui::Ui,
    assets: &Assets,
    icon: MenuIcon,
    title: &str,
    enabled: bool,
    toggle: Option<bool>,
) -> MenuRowResponse {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), metrics::MAIN_MENU_ITEM_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    if hovered {
        // `defaultMenu.itemBgOver: windowBgOver` (the main menu inherits it).
        ui.painter()
            .rect_filled(rect, 0.0, palette_color("windowBgOver"));
    }
    let color = if enabled {
        if hovered {
            palette_color("windowBoldFgOver")
        } else {
            palette_color("windowBoldFg")
        }
    } else {
        palette_color("windowSubTextFg")
    };
    let icon_left = rect.left() + metrics::MAIN_MENU_ITEM_ICON_LEFT;
    paint_icon(
        ui.painter(),
        &assets.menu[&icon],
        Rect::from_min_size(
            Pos2::new(
                icon_left,
                rect.top() + metrics::MAIN_MENU_ITEM_PADDING_VERTICAL - 5.0,
            ),
            Vec2::splat(24.0),
        ),
        if hovered {
            palette_color("menuIconFgOver")
        } else {
            palette_color("menuIconFg")
        },
    );
    ui.painter().text(
        Pos2::new(
            rect.left() + metrics::MAIN_MENU_ITEM_TEXT_LEFT,
            rect.center().y,
        ),
        Align2::LEFT_CENTER,
        title,
        semibold(metrics::FONT_SIZE),
        color,
    );
    let mut toggled = None;
    if let Some(current) = toggle {
        // `mainMenu.itemToggle.toggledFg: mainMenuCoverBg`, and the toggle sits
        // at `width - itemPadding.right - toggleWidth + itemToggleShift`.
        let toggle_right =
            rect.right() - metrics::MAIN_MENU_ITEM_RIGHT + metrics::MAIN_MENU_ITEM_TOGGLE_SHIFT;
        let toggle_rect = Rect::from_min_size(
            Pos2::new(
                toggle_right - metrics::TOGGLE_WIDTH,
                rect.center().y - metrics::TOGGLE_HEIGHT / 2.0,
            ),
            Vec2::new(metrics::TOGGLE_WIDTH, metrics::TOGGLE_HEIGHT),
        );
        let mut current = current;
        let changed = ui
            .scope_builder(egui::UiBuilder::new().max_rect(toggle_rect), |ui| {
                crate::ui::controls::toggle_colored(
                    ui,
                    ui.scope_id().with(("toggle", title)),
                    &mut current,
                    enabled,
                    palette_color("mainMenuCoverBg"),
                    palette_color("menuIconFg"),
                    palette_color("menuIconFgOver"),
                )
            })
            .inner
            .changed();
        if changed {
            toggled = Some(current);
        }
    }
    MenuRowResponse {
        activated: enabled && response.clicked() && toggled.is_none(),
        toggled,
    }
}

/// `settings/settings.style: settingsButton` (with icon) / `settingsButtonNoIcon`.
///
/// Row height `20 + 10 + 8 = 38`, text at `padding.left`, icon at
/// `iconLeft: 20px`, text style `boxTextStyle` (14px), colours
/// `windowBoldFg(Over)`, right label `windowActiveTextFg`.
pub fn settings_row(
    ui: &mut egui::Ui,
    assets: &Assets,
    icon: MenuIcon,
    title: &str,
    right: Option<&str>,
    enabled: bool,
) -> Response {
    let font = FontId::proportional(metrics::BOX_FONT_SIZE);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), metrics::SETTINGS_ROW_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, 0.0, palette_color("windowBgOver"));
    }
    paint_icon(
        ui.painter(),
        &assets.menu[&icon],
        Rect::from_min_size(
            Pos2::new(
                rect.left() + metrics::SETTINGS_ICON_LEFT,
                rect.top() + (metrics::SETTINGS_ROW_HEIGHT - 24.0) / 2.0,
            ),
            Vec2::splat(24.0),
        ),
        if hovered {
            palette_color("menuIconFgOver")
        } else {
            palette_color("menuIconFg")
        },
    );
    let title_color = if !enabled {
        palette_color("windowSubTextFg")
    } else if hovered {
        palette_color("windowBoldFgOver")
    } else {
        palette_color("windowBoldFg")
    };
    ui.painter().text(
        Pos2::new(
            rect.left() + metrics::SETTINGS_ICON_TEXT_LEFT,
            rect.center().y,
        ),
        Align2::LEFT_CENTER,
        title,
        font,
        title_color,
    );
    if let Some(right) = right {
        ui.painter().text(
            // `CreateRightLabel`: `moveToRight(settingsButtonRightSkip, padding.top)`
            Pos2::new(
                rect.right() - metrics::SETTINGS_RIGHT_SKIP,
                rect.top() + 10.0,
            ),
            Align2::RIGHT_TOP,
            right,
            FontId::proportional(metrics::BOX_FONT_SIZE),
            // `defaultSettingsRightLabel: textFg: windowActiveTextFg`
            palette_color("windowActiveTextFg"),
        );
    }
    response.on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    })
}

/// Empty userpic fallback: `EmptyUserpic::paint` (gradient + semibold
/// initials at `size * 13 / 33`).
/// PeerData::userpicShape applies to the actual photograph and initials.
pub(super) fn chat_avatar(
    ui: &mut egui::Ui,
    app: &crate::app::RAyugramApp,
    rect: Rect,
    chat: &crate::model::Chat,
) {
    use crate::ui::avatar::{paint_forum, paint_letter, paint_monoforum};
    if !app.ayu.streamer_mode {
        app.request_avatar(chat.id);
    }
    let name = app.display_text(app.chat_display_title(chat));
    let name_color = chat.name_color.filter(|_| !app.ayu.streamer_mode);
    let photo = (!app.ayu.streamer_mode)
        .then(|| app.avatar_for(chat.id))
        .flatten();
    let fallback = photo
        .is_none()
        .then(|| crate::ui::avatar::peer_fallback_texture(
            ui.ctx(), chat.id, app.ayu.avatar_corners, name_color,
        ))
        .flatten();
    if let Some(texture) = photo.or(fallback.as_ref()) {
        if !app.ayu.single_corner_radius && ((chat.forum && !chat.bot) || chat.community) {
            paint_forum(ui.painter(), texture, rect);
        } else if !app.ayu.single_corner_radius && chat.direct_messages {
            paint_monoforum(ui.painter(), texture, rect);
        } else {
            paint_icon(ui.painter(), texture, rect, Color32::WHITE);
        }
        if photo.is_none() {
            paint_letter(
                ui.painter(),
                rect,
                name,
                palette_color("historyPeerUserpicFg"),
            );
        }
    } else {
        peer_avatar(ui, rect, None, name, chat.id, name_color);
    }
}

pub fn avatar(
    ui: &mut egui::Ui,
    rect: Rect,
    texture: Option<&egui::TextureHandle>,
    title: &str,
    id: i64,
) {
    peer_avatar(ui, rect, texture, title, id, None);
}

pub(super) fn peer_avatar(
    ui: &mut egui::Ui,
    rect: Rect,
    texture: Option<&egui::TextureHandle>,
    title: &str,
    id: i64,
    name_color: Option<crate::model::PeerNameColor>,
) {
    if let Some(texture) = texture {
        paint_icon(ui.painter(), texture, rect, Color32::WHITE);
        return;
    }
    if let Some(fallback) = crate::ui::avatar::peer_fallback_texture(
        ui.ctx(),
        id,
        crate::ayu::userpic::DEFAULT_AVATAR_CORNERS,
        name_color,
    ) {
        paint_icon(ui.painter(), &fallback, rect, Color32::WHITE);
    } else {
        let (top, _) = crate::ui::theme::peer_avatar_gradient(id, name_color);
        ui.painter()
            .circle_filled(rect.center(), rect.width() * 0.5, top);
    }
    crate::ui::avatar::paint_letter(
        ui.painter(),
        rect,
        title,
        palette_color("historyPeerUserpicFg"),
    );
}
