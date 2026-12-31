pub(super) mod time_parts;

use crate::ui::theme::color as palette_color;
use std::ops::RangeInclusive;

use eframe::egui::{
    self, Color32, CursorIcon, EventFilter, Key, Pos2, Rect, Response, Role, Sense, Stroke, Vec2,
    WidgetInfo,
};

use crate::ui::style::metrics;

use super::power::interface_duration;

/// `defaultToggle: duration` = 150ms, material switches use `easeOutCubic`.
const ANIMATION_SECONDS: f32 = metrics::TOGGLE_DURATION_MS as f32 / 1000.0;

// `settings/settings.style: settingsScale: MediaSlider(defaultContinuousSlider)`
const SLIDER_SEEK_SIZE: f32 = metrics::SLIDER_SEEK_SIZE; // 15px
const SLIDER_TRACK_WIDTH: f32 = metrics::SLIDER_TRACK_WIDTH; // 3px
const SLIDER_TRACK_RADIUS: f32 = metrics::SLIDER_TRACK_RADIUS; // 1px
const TOGGLE_WIDTH: f32 = metrics::TOGGLE_WIDTH; // 32px
const TOGGLE_HEIGHT: f32 = metrics::TOGGLE_HEIGHT; // 18px
const TOGGLE_TRAVEL: f32 = metrics::TOGGLE_TRAVEL; // 14px
const TOGGLE_BORDER: f32 = metrics::TOGGLE_BORDER; // 2px
pub fn settings_slider(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut u16,
    range: RangeInclusive<u16>,
    enabled: bool,
) -> egui::Response {
    bounded_settings_slider(ui, id, value, range, 0, enabled)
}

/// Keep the original scale when a running affiliate program can't go below
/// its published terms (ContinuousSlider::setPseudoDiscrete, indexMin).
pub(super) fn bounded_settings_slider(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut u16,
    range: RangeInclusive<u16>,
    floor: u16,
    enabled: bool,
) -> egui::Response {
    let (minimum, maximum) = ordered_bounds(range);
    let floor = floor.clamp(minimum, maximum);
    let old_value = *value;
    *value = old_value.clamp(floor, maximum);

    let interactive = enabled && ui.is_enabled();
    let desired_size = Vec2::new(ui.available_width().max(SLIDER_SEEK_SIZE), SLIDER_SEEK_SIZE);
    let mut response = allocate_widget(
        ui,
        id,
        desired_size,
        if interactive {
            Sense::drag()
        } else {
            Sense::hover()
        },
    );

    if interactive && let Some(pointer) = response.interact_pointer_pos() {
        *value = slider_index(response.rect, pointer.x, minimum, maximum);
    }

    if interactive && response.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (small_steps, large_steps, home, end) = ui.input(|input| {
            let increment = input.num_presses(Key::ArrowRight) + input.num_presses(Key::ArrowUp);
            let decrement = input.num_presses(Key::ArrowLeft) + input.num_presses(Key::ArrowDown);
            (
                increment as f64 - decrement as f64,
                input.num_presses(Key::PageUp) as f64 - input.num_presses(Key::PageDown) as f64,
                input.num_presses(Key::Home),
                input.num_presses(Key::End),
            )
        });
        if home > 0 {
            *value = minimum;
        } else if end > 0 {
            *value = maximum;
        } else {
            let step = small_steps * 0.01 + large_steps * 0.10;
            if step != 0.0 {
                *value = keyboard_value(*value, step, minimum, maximum);
            }
        }
    }

    *value = (*value).max(floor);
    if *value != old_value {
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::slider(interactive, *value as f64, ""));

    let hovered = interactive && response.hovered();
    let over = if interactive {
        ui.ctx().animate_bool_with_time(
            id.with("slider-over"),
            hovered,
            interface_duration(ui.ctx(), ANIMATION_SECONDS),
        )
    } else {
        0.0
    };
    if ui.is_rect_visible(response.rect) {
        paint_slider(
            ui,
            response.rect,
            normalized_value(*value, minimum, maximum) as f32,
            interactive,
            over,
        );
    }

    if interactive {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response
}

/// Settings toggle (`defaultSettingsToggle`).
pub fn toggle(ui: &mut egui::Ui, id: egui::Id, value: &mut bool, enabled: bool) -> egui::Response {
    toggle_colored(
        ui,
        id,
        value,
        enabled,
        palette_color("windowBgActive"),
        palette_color("menuIconFg"),
        palette_color("menuIconFgOver"),
    )
}

/// `Toggle` from `lib_ui/ui/widgets/checkbox.cpp`.
///
/// Geometry (material switches enabled, as in the user's `ayu_settings.json`):
/// the track is `2 * border + diameter + width` = 32x18, the knob travels 14px,
/// its diameter grows from `diameter - animPadding` (12px) to `diameter`
/// (14px), the animation is `defaultToggle.duration` with `easeOutCubic`.
pub fn toggle_colored(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut bool,
    enabled: bool,
    toggled: Color32,
    untoggled: Color32,
    untoggled_over: Color32,
) -> egui::Response {
    let interactive = enabled && ui.is_enabled();
    let mut response = allocate_widget(
        ui,
        id,
        Vec2::new(TOGGLE_WIDTH, TOGGLE_HEIGHT),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    if interactive && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, interactive, *value, ""));

    paint_toggle(
        ui,
        id,
        response.rect,
        *value,
        toggled,
        if interactive && response.hovered() {
            untoggled_over
        } else {
            untoggled
        },
    );

    if interactive {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response
}

pub(crate) fn set_material_switches(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("ayu-material-switches"), enabled));
}

/// lib_ui defaultRadio and RadioView::paint. The outer 1 px of the
/// 22 px footprint is padding. The colour and inner disc animate together.
pub(super) fn paint_radio(ui: &egui::Ui, id: egui::Id, at: Pos2, checked: bool) {
    let material = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::unique("ayu-material-switches"))).unwrap_or(true);
    let t = ui.ctx().animate_bool_with_time_and_easing(
        id.with("radio-animation"),
        checked,
        interface_duration(ui.ctx(), 0.12),
        if material { egui::emath::easing::cubic_out } else { |t| t },
    );
    let ink = palette_color("checkboxFg").lerp_to_gamma(palette_color("windowBgActive"), t);
    // defaultRadio has a 22 px cell, a 1 px inset and a 2 px pen.
    // epaint places the stroke outside the supplied radius.
    ui.painter().circle_stroke(at, 8., (2., ink));
    if t > 0. {
        ui.painter().circle_filled(at, 5. * t, ink);
    }
}

pub(super) fn paint_toggle(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    value: bool,
    toggled: Color32,
    untoggled: Color32,
) {
    let material = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::unique("ayu-material-switches"))).unwrap_or(true);
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("toggle-animation"),
        value,
        interface_duration(ui.ctx(), if material { ANIMATION_SECONDS } else { 0.12 }),
        if material { egui::emath::easing::cubic_out } else { |t| t },
    );
    if ui.is_rect_visible(rect) {
        let foreground = untoggled.lerp_to_gamma(toggled, progress);
        let painter = ui.painter();
        // lib_ui/widgets/checkbox.cpp: the thumb travels 14px in both styles.
        // Only MD3 shrinks the thumb, keeping its center fixed at each end.
        let (track, radius) = if material {
            (rect, 6. + progress)
        } else {
            (Rect::from_center_size(rect.center(), Vec2::new(28., 14.)), 8.)
        };
        painter.rect_filled(track, track.height() / 2., foreground);
        painter.circle(
            Pos2::new(
                rect.center().x + (progress - 0.5) * TOGGLE_TRAVEL,
                rect.center().y,
            ),
            radius,
            palette_color("windowBg"),
            Stroke::new(TOGGLE_BORDER, foreground),
        );
    }
}

/// `defaultCheckboxIcon` — `lib_ui/icons/default_checkbox_check.png` (+ @2x),
/// tinted with `overviewCheckFgActive` (`#ffffff` in the night theme).
pub(super) fn check_icon(ui: &egui::Ui) -> egui::TextureHandle {
    let id = egui::Id::unique("default-checkbox-check-texture");
    if let Some(texture) = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return texture;
    }
    let texture = crate::ui::assets::load_mask_for_dpr(
        ui.ctx(),
        "default-checkbox-check",
        include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/default_checkbox_check.png"
        ),
        include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/default_checkbox_check@2x.png"
        ),
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

/// Paints the upstream `CheckView` into a `CHECK_DIAMETER` square.
///
/// `lib_ui/ui/widgets/checkbox.cpp: CheckView::paint`:
/// pen `anim::pen(checkboxFg, windowBgActive, toggled)` of width 2, brush from
/// transparent to the pen colour, rounded rect `roundRadiusSmall - thickness/2`
/// = 2px, and the tick icon at `point(4px, 7px)` (14x10) once `toggled > 0`.
/// Animation is `defaultCheck.duration` (universalDuration = 120 ms) with
/// `easeOutCubic` for material switches.
///
/// Interaction is left to the caller; `hovered` only selects the upstream
/// pointer cursor (`Checkbox::Checkbox` calls `setCursor(style::cur_pointer)`).
#[allow(dead_code)] // painted by screens owned by other agents
pub fn check(ui: &egui::Ui, rect: Rect, checked: bool, hovered: bool) {
    check_with_id(
        ui,
        egui::Id::unique((
            "check",
            rect.min.x.to_bits(),
            rect.min.y.to_bits(),
            rect.width().to_bits(),
        )),
        rect,
        checked,
        hovered,
    );
}

/// Same as [`check`] but with an explicit animation id, for reused rows.
#[allow(dead_code)]
pub fn check_with_id(ui: &egui::Ui, id: egui::Id, rect: Rect, checked: bool, hovered: bool) {
    paint_check(ui, id, rect, checked, hovered, 1.0);
}

fn paint_check(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    checked: bool,
    hovered: bool,
    opacity: f32,
) {
    paint_styled_check(ui, id, rect, checked, hovered, opacity,
        ["checkboxFg", "windowBgActive", "overviewCheckFgActive"]);
}

/// Calls use the same check geometry and animation with their own dark palette.
pub(super) fn group_call_check(
    ui: &egui::Ui, id: egui::Id, rect: Rect, checked: bool, hovered: bool,
) {
    paint_styled_check(ui, id, rect, checked, hovered, 1.,
        ["groupCallMemberNotJoinedStatus", "groupCallActiveFg", "groupCallMembersFg"]);
}

fn paint_styled_check(
    ui: &egui::Ui, id: egui::Id, rect: Rect, checked: bool, hovered: bool, opacity: f32,
    [inactive, active, tick]: [&'static str; 3],
) {
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let progress = ui.ctx().animate_bool_with_time_and_easing(
        id.with("check-animation"),
        checked,
        interface_duration(ui.ctx(), metrics::CHECK_DURATION_MS as f32 / 1000.0),
        egui::emath::easing::cubic_out,
    );
    if !ui.is_rect_visible(rect) {
        return;
    }
    let pen = palette_color(inactive)
        .lerp_to_gamma(palette_color(active), progress)
        .gamma_multiply(opacity);
    // `anim::brush(transparent, penColour, toggled)`
    let fill = Color32::from_rgba_unmultiplied(
        pen.r(),
        pen.g(),
        pen.b(),
        (255.0 * progress * opacity).round() as u8,
    );
    let inner = rect.shrink(metrics::CHECK_THICKNESS / 2.0);
    let radius = egui::CornerRadius::same(metrics::CHECK_RADIUS as u8);
    let painter = ui.painter();
    painter.rect_filled(inner, radius, fill);
    painter.rect_stroke(
        inner,
        radius,
        Stroke::new(metrics::CHECK_THICKNESS, pen),
        egui::StrokeKind::Middle,
    );
    // Upstream paints the tick at full opacity as soon as `toggled > 0`.
    if progress > 0.0 {
        let icon = check_icon(ui);
        let icon_rect = Rect::from_min_size(
            rect.min + Vec2::new(metrics::CHECK_ICON_LEFT, metrics::CHECK_ICON_TOP),
            Vec2::new(metrics::CHECK_ICON_WIDTH, metrics::CHECK_ICON_HEIGHT),
        );
        crate::ui::paint_icon(
            painter,
            &icon,
            icon_rect,
            palette_color(tick).gamma_multiply(opacity),
        );
    }
}

/// Checkbox with a text label, laid out like `defaultCheckbox`
/// (`lib_ui/ui/widgets/widgets.style:882` + `Checkbox::paintEvent`).
///
/// Row height `8 + 22 + 8 = 38`, check at `(8, 8)`, text left
/// `8 + 22 + 10 = 40`, text top `8 + 2 = 10`, text style `defaultTextStyle`
/// (13 px, `windowFg`), disabled opacity `0.5`, width `parent - 44px`.
#[allow(dead_code)] // screens still use egui's checkbox; kept as the shared port
pub fn checkbox(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut bool,
    text: &str,
    enabled: bool,
) -> egui::Response {
    let interactive = enabled && ui.is_enabled();
    let row_height = metrics::CHECKBOX_MARGIN * 2.0 + metrics::CHECK_DIAMETER;
    let width = (ui.available_width() - metrics::CHECKBOX_WIDTH_OFFSET).max(1.0);
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(width, row_height),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    crate::ui::settings_search::highlight(ui, text, rect);
    if interactive && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, interactive, *value, text));

    let check_rect = Rect::from_min_size(
        rect.min + Vec2::new(metrics::CHECKBOX_CHECK_LEFT, metrics::CHECKBOX_CHECK_TOP),
        Vec2::splat(metrics::CHECK_DIAMETER),
    );
    let opacity = if enabled {
        1.0
    } else {
        metrics::CHECKBOX_DISABLED_OPACITY
    };
    paint_check(
        ui,
        id,
        check_rect,
        *value,
        interactive && response.hovered(),
        opacity,
    );

    let text_left = check_rect.left() + metrics::CHECK_DIAMETER + metrics::CHECKBOX_TEXT_LEFT;
    let text_top = rect.top() + metrics::CHECKBOX_MARGIN + metrics::CHECKBOX_TEXT_TOP;
    let font = egui::FontId::proportional(metrics::FONT_SIZE);
    let color = palette_color("windowFg").gamma_multiply(opacity);
    let available = (rect.right() - text_left).max(1.0);
    let (text, _) = crate::ui::appearance::elided_text(ui, text, font.clone(), color, available);
    if !text.is_empty() {
        ui.painter().text(
            Pos2::new(text_left, text_top),
            egui::Align2::LEFT_TOP,
            text,
            font,
            color,
        );
    }

    if interactive {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    response
}

fn allocate_widget(ui: &mut egui::Ui, id: egui::Id, desired_size: Vec2, sense: Sense) -> Response {
    let (_, rect) = ui.allocate_space(desired_size);
    let mut response = ui.interact(rect, id, sense);
    response.set_intrinsic_size(desired_size);
    response
}

fn ordered_bounds(range: RangeInclusive<u16>) -> (u16, u16) {
    let start = *range.start();
    let end = *range.end();
    if start <= end {
        (start, end)
    } else {
        (end, start)
    }
}

// Qt measures its seek rectangle in integer logical pixels. The 15 px
// marker starts 7 px into the track for hit testing, even at high DPI.
fn slider_index(rect: Rect, pointer_x: f32, min: u16, max: u16) -> u16 {
    let travel = f64::from((rect.width() - SLIDER_SEEK_SIZE).max(1.));
    let x = (pointer_x - rect.left()).round() - (SLIDER_SEEK_SIZE / 2.).floor();
    value_from_normalized(f64::from(x) / travel, min, max)
}

#[test]
fn channel_message_price_matches_the_integer_seek_rectangle() {
    let rect = Rect::from_min_size(Pos2::new(322., 591.), Vec2::new(316., 15.));
    let mut steps = crate::ui::settings_privacy::messages::prices(35000, 0);
    steps.insert(0, 0);
    for (x, expected) in [(322., 0), (329., 0), (479., 8400), (638., 35000)] {
        let index = slider_index(rect, x, 0, (steps.len()-1) as u16);
        assert_eq!(steps[index as usize], expected);
    }
}

fn normalized_value(value: u16, minimum: u16, maximum: u16) -> f64 {
    if minimum == maximum {
        0.0
    } else {
        f64::from(value - minimum) / f64::from(maximum - minimum)
    }
}

fn value_from_normalized(normalized: f64, minimum: u16, maximum: u16) -> u16 {
    if minimum == maximum {
        return minimum;
    }
    let value = f64::from(minimum) + normalized.clamp(0.0, 1.0) * f64::from(maximum - minimum);
    value.round().clamp(f64::from(minimum), f64::from(maximum)) as u16
}

fn keyboard_value(current: u16, step: f64, minimum: u16, maximum: u16) -> u16 {
    if minimum == maximum {
        return current;
    }
    let current_normalized = normalized_value(current, minimum, maximum);
    let mut steps = 1_u32;
    loop {
        let normalized = (current_normalized + f64::from(steps) * step).clamp(0.0, 1.0);
        let result = value_from_normalized(normalized, minimum, maximum);
        if result != current || normalized == 0.0 || normalized == 1.0 {
            return result;
        }
        steps += 1;
    }
}

fn paint_slider(ui: &egui::Ui, rect: Rect, value: f32, enabled: bool, over: f32) {
    let active = if enabled {
        palette_color("windowBgActive").lerp_to_gamma(palette_color("windowBgActive"), over)
    } else {
        palette_color("sliderBgInactive")
    };
    let inactive = if enabled {
        palette_color("sliderBgInactive").lerp_to_gamma(palette_color("sliderBgInactive"), over)
    } else {
        palette_color("windowBg")
    };
    let travel = (rect.width() - SLIDER_SEEK_SIZE).max(0.0);
    let mid = (rect.left() + 7.5 + value * travel)
        .round()
        .clamp(rect.left(), rect.right());
    let track = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y),
        Vec2::new(rect.width(), SLIDER_TRACK_WIDTH),
    );
    let painter = ui.painter();
    painter.rect_filled(track, SLIDER_TRACK_RADIUS, inactive);
    if mid > track.left() {
        let active_track = Rect::from_min_max(
            track.min,
            Pos2::new(
                (mid + SLIDER_TRACK_RADIUS).min(track.right()),
                track.bottom(),
            ),
        );
        let clip = Rect::from_min_max(track.min, Pos2::new(mid, track.bottom()));
        painter
            .with_clip_rect(clip)
            .rect_filled(active_track, SLIDER_TRACK_RADIUS, active);
    }
    if enabled {
        let marker_x = rect.left() + 7.5 + (value * travel).round();
        painter.circle_filled(
            Pos2::new(marker_x, rect.center().y),
            SLIDER_SEEK_SIZE / 2.0,
            active,
        );
    }
}
