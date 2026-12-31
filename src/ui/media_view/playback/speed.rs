use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Vec2, vec2};

use super::{button, color, paint_mask, resource};

const WIDTH: f32 = 202.;
const SLIDER_HEIGHT: f32 = 46.;
const SEPARATOR: f32 = 6.;
const ROW_HEIGHT: f32 = 34.;
const ROW_PADDING: f32 = 6.;
const MENU_BG: Color32 = Color32::from_rgb(41, 45, 51);
const MENU_HOVER: Color32 = Color32::from_rgb(52, 57, 64);

const PRESETS: [(f32, &str, [&[u8]; 3]); 6] = [
    (
        0.5,
        "Медленно",
        resource!("player/speed/audiospeed_menu_0.5"),
    ),
    (
        1.0,
        "По умолчанию",
        resource!("player/speed/audiospeed_menu_1.0"),
    ),
    (
        1.2,
        "Ускоренно",
        resource!("player/speed/audiospeed_menu_1.2"),
    ),
    (1.5, "Быстро", resource!("player/speed/audiospeed_menu_1.5")),
    (
        1.7,
        "Очень быстро",
        resource!("player/speed/audiospeed_menu_1.7"),
    ),
    (
        2.0,
        "Сверхбыстро",
        resource!("player/speed/audiospeed_menu_2.0"),
    ),
];
const HEIGHT: f32 =
    SLIDER_HEIGHT + SEPARATOR + ROW_PADDING * 2. + ROW_HEIGHT * PRESETS.len() as f32;

#[derive(Default)]
pub(in crate::ui) struct Menu {
    open: bool,
    was_over_button: bool,
    close_at: Option<Instant>,
    slider: Option<(f32, Instant)>,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        bar: Rect,
        rate: f32,
        quality: u32,
    ) -> (Option<Rect>, Option<f32>) {
        let id = ui.scope_id().with("viewer-speed-menu");
        let button_center = bar.right_top() + vec2(-24., 22.);
        let gear = button(
            ui,
            "viewer-speed",
            button_center,
            32.,
            resource!("player/player_settings"),
            "",
        );
        if rate != 1. {
            let badge = Rect::from_min_size(button_center + vec2(-16., -14.), vec2(15., 10.));
            ui.painter()
                .rect_filled(badge, 2., color("mediaviewControlFg"));
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                if rate.fract() == 0. {
                    format!("{rate:.0}X")
                } else {
                    format!("{rate:.1}")
                },
                crate::ui::theme::semibold(8.),
                Color32::BLACK,
            );
        }
        if quality > 0 {
            let text = match quality {
                2001.. => "4K",
                1001.. => "FHD",
                701.. => "HD",
                _ => "SD",
            };
            let galley = ui.painter().layout_no_wrap(
                text.to_owned(),
                crate::ui::theme::semibold(8.),
                Color32::BLACK,
            );
            let size = galley.size() + vec2(4., 0.);
            let badge = Rect::from_min_size(button_center + vec2(16., 14.) - size, size);
            ui.painter()
                .rect_filled(badge, badge.height() / 3., color("mediaviewControlFg"));
            ui.painter()
                .galley(badge.min + vec2(2., 0.), galley, Color32::BLACK);
        }
        let min = bar.right_top() + vec2(-10. - WIDTH, 9. - HEIGHT);
        let bounds = Rect::from_min_size(min, vec2(WIDTH, HEIGHT));
        self.popup(ui, id, bounds, rate, gear, false)
    }

    pub(in crate::ui) fn for_voice(
        &mut self,
        ui: &egui::Ui,
        hit: egui::Response,
        rate: f32,
    ) -> Option<f32> {
        let bounds = Rect::from_min_size(
            hit.rect.right_bottom() + vec2(-WIDTH - 2., -1.),
            vec2(WIDTH, HEIGHT),
        );
        self.popup(ui, hit.id.with("speed"), bounds, rate, hit, true)
            .1
    }

    fn popup(
        &mut self,
        ui: &egui::Ui,
        id: egui::Id,
        bounds: Rect,
        rate: f32,
        gear: egui::Response,
        voice: bool,
    ) -> (Option<Rect>, Option<f32>) {
        let bg = if voice { color("windowBg") } else { MENU_BG };
        let hover = if voice {
            color("windowBgOver")
        } else {
            MENU_HOVER
        };
        let accent = if voice {
            color("mediaPlayerActiveFg")
        } else {
            color("mediaviewTextLinkFg")
        };
        let cursor = ui.ctx().pointer_hover_pos();
        let gear_hover =
            (!voice || gear.hovered()) && cursor.is_some_and(|cursor| gear.rect.contains(cursor));
        let menu_hover = cursor.is_some_and(|cursor| bounds.expand(4.).contains(cursor));
        let held = self.slider.is_some() && ui.input(|input| input.pointer.primary_down());
        let now = Instant::now();
        if gear.clicked() || gear.secondary_clicked() || gear_hover && !self.was_over_button {
            self.open = true;
            self.close_at = None;
        } else if self.open && (gear_hover || menu_hover || held) {
            self.close_at = None;
        } else if self.open && self.close_at.is_none() {
            let delay = Duration::from_millis(240);
            self.close_at = Some(now + delay);
            ui.ctx().request_repaint_after(delay);
        }
        self.was_over_button = gear_hover;
        let dismissed = ui.input(|input| {
            input.key_pressed(egui::Key::Escape)
                || input.pointer.any_pressed() && !gear_hover && !menu_hover && !held
        }) || self.close_at.is_some_and(|deadline| now >= deadline);
        if dismissed || !self.open {
            self.open = false;
            self.slider = None;
            self.close_at = None;
            return (None, None);
        }
        let response = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(bounds.min)
            .movable(false)
            .show(ui.ctx(), |ui| {
                let (bounds, _) = ui.allocate_exact_size(vec2(WIDTH, HEIGHT), egui::Sense::click());
                ui.painter()
                    .rect_filled(bounds, if voice { 6. } else { 8. }, bg);
                let mut requested = self.rate_slider(ui, bounds.min, rate, now, accent);
                let separator = Rect::from_min_size(
                    bounds.min + vec2(0., SLIDER_HEIGHT),
                    vec2(WIDTH, SEPARATOR),
                );
                ui.painter().rect_filled(separator, 0., hover);
                for (index, (value, label, mask)) in PRESETS.into_iter().enumerate() {
                    let y = SLIDER_HEIGHT + SEPARATOR + ROW_PADDING + index as f32 * ROW_HEIGHT;
                    let row =
                        Rect::from_min_size(bounds.min + vec2(0., y), vec2(WIDTH, ROW_HEIGHT));
                    let response = ui
                        .interact(row, id.with(index), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.hovered() {
                        ui.painter().rect_filled(row, 0., hover);
                    }
                    let active = value == rate;
                    let ink = if active { accent } else { color("windowFg") };
                    let asset = [
                        "speed-05", "speed-10", "speed-12", "speed-15", "speed-17", "speed-20",
                    ][index];
                    paint_mask(ui, asset, row.left_center() + vec2(26., 0.), mask, ink);
                    ui.painter().text(
                        row.left_center() + vec2(54., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.),
                        ink,
                    );
                    if active {
                        paint_mask(
                            ui,
                            "viewer-speed-check",
                            row.right_center() - vec2(20., 0.),
                            resource!("player/player_check"),
                            ink,
                        );
                    }
                    if response.clicked() {
                        self.open = false;
                        self.slider = None;
                        requested = Some(value);
                    }
                }
                requested
            });
        (Some(response.response.rect), response.inner)
    }

    fn rate_slider(
        &mut self,
        ui: &egui::Ui,
        top: egui::Pos2,
        rate: f32,
        now: Instant,
        active: Color32,
    ) -> Option<f32> {
        let rail = Rect::from_min_size(top + vec2(50., 22.), vec2(140., 6.));
        let response = ui
            .interact(
                rail.expand2(vec2(0., 7.)),
                ui.scope_id().with("rate"),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(pointer) = response.interact_pointer_pos().filter(|_| {
            response.is_pointer_button_down_on() || response.drag_stopped() || response.clicked()
        }) {
            let fraction = ((pointer.x - rail.left()) / rail.width()).clamp(0., 1.);
            let value = (5. + fraction * 20.).round() / 10.;
            if self.slider.is_none_or(|(before, _)| value != before) {
                self.slider = Some((value, now + Duration::from_millis(600)));
            }
        }
        let value = self.slider.map_or(rate, |(value, _)| value);
        ui.painter().text(
            top + vec2(13., 24.),
            Align2::LEFT_CENTER,
            format!("{value:.1}x"),
            crate::ui::theme::semibold(12.),
            color("windowFg"),
        );
        ui.painter().rect_filled(rail, 3., Color32::from_gray(80));
        let width = rail.width() * ((value - 0.5) / 2.);
        if width > 0. {
            ui.painter().rect_filled(
                Rect::from_min_size(rail.min, Vec2::new(width, rail.height())),
                3.,
                active,
            );
        }
        let (requested, apply_at) = self.slider?;
        if response.clicked() || response.drag_stopped() {
            self.slider = None;
            Some(requested)
        } else if now >= apply_at && requested != rate {
            Some(requested)
        } else {
            if apply_at > now {
                ui.ctx().request_repaint_after(apply_at - now);
            }
            None
        }
    }
}
