use super::*;
use crate::{telegram::settings_security::labels::tr, ui::chats};

#[derive(Default)]
pub(crate) struct Peek {
    owner: i64,
    x: f32,
    show_at: Option<f64>,
    hide_at: Option<f64>,
    visible: bool,
    over: bool,
}

impl Peek {
    /// Media::Player::Panel anchors the first album cover under the pointer.
    /// Moving along the title does not move an already open panel.
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        hit: &egui::Response,
        bar: Rect,
        peer: i64,
        len: usize,
    ) -> Option<(i64, Rect, bool)> {
        let now = ui.input(|i| i.time);
        let screen = ui.ctx().content_rect();
        let width = 344_f32.min((screen.width() - 20.).max(1.));
        let height = (len as f32 * 49. + 10.).min(280.) + 10.;
        if self.owner != peer {
            *self = Self {
                owner: peer,
                ..Self::default()
            };
        }
        let on_label = hit.hovered();
        let pointer = ui.ctx().pointer_hover_pos();
        if on_label && !self.over && !self.visible {
            self.x = pointer.unwrap_or(hit.rect.center()).x - 35.;
            self.show_at = Some(now + 0.300);
        }
        self.over = on_label;
        let left = self
            .x
            .min(screen.right() - width - 10.)
            .max(screen.left() + 10.);
        let rect = Rect::from_min_size(
            pos2(left, bar.bottom()),
            vec2(width, height.min((screen.bottom() - bar.bottom()).max(1.))),
        );
        let over_panel = self.visible && pointer.is_some_and(|pos| rect.expand(5.).contains(pos));
        let child = self.visible && egui::Popup::is_any_open(ui.ctx());
        if self.visible
            && !child
            && (ui.input(|i| i.pointer.any_pressed() && !over_panel && !on_label)
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.visible = false;
            self.show_at = None;
            self.hide_at = None;
            return None;
        }
        let was = self.visible;
        if on_label || over_panel || child {
            self.hide_at = None;
            if let Some(at) = self.show_at {
                if now >= at {
                    self.visible = true;
                    self.show_at = None;
                } else {
                    ui.ctx()
                        .request_repaint_after(Duration::from_secs_f64(at - now));
                }
            }
        } else {
            self.show_at = None;
            if self.visible {
                let until = *self.hide_at.get_or_insert(now + 0.300);
                if now >= until {
                    self.visible = false;
                    self.hide_at = None;
                } else {
                    ui.ctx()
                        .request_repaint_after(Duration::from_secs_f64(until - now));
                }
            }
        }
        self.visible.then_some((peer, rect, !was))
    }
}

#[derive(Default)]
pub(crate) struct OrderMenu {
    shown: bool,
    over: bool,
    close_at: Option<f64>,
}

impl OrderMenu {
    pub(in crate::ui::extras::music) fn open(&self) -> bool {
        self.shown
    }
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        hit: &egui::Response,
        current: Order,
    ) -> Option<Order> {
        let hover = hit.hovered();
        if hover && !self.over || hit.clicked() {
            self.shown = true;
            self.close_at = None;
        }
        self.over = hover;
        if !self.shown {
            return None;
        }
        let modes = [
            (
                Order::Reverse,
                tr("lng_audio_player_reverse", "В обратном порядке"),
                icon!(ui, "player/player_order"),
            ),
            (
                Order::Shuffle,
                tr("lng_audio_player_shuffle", "В случайном порядке"),
                icon!(ui, "player/player_shuffle"),
            ),
        ];
        let font = FontId::proportional(14.);
        let width = modes
            .iter()
            .map(|(_, s, _)| {
                ui.painter()
                    .layout_no_wrap((*s).into(), font.clone(), Color32::WHITE)
                    .size()
                    .x
            })
            .fold(90_f32, f32::max)
            .ceil()
            + 66.;
        let screen = ui.ctx().content_rect();
        let left = (hit.rect.right() - width - 2.).max(screen.left());
        let bounds = Rect::from_min_size(pos2(left, hit.rect.bottom() - 1.), vec2(width, 92.));
        let over = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|at| bounds.expand(4.).contains(at));
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            || ui.input(|i| i.pointer.any_pressed() && !over && !hover)
        {
            self.shown = false;
            return None;
        }
        if over || hover {
            self.close_at = None;
        } else {
            let now = ui.input(|i| i.time);
            let stop = *self.close_at.get_or_insert(now + 0.300);
            if now >= stop {
                self.shown = false;
                return None;
            }
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(stop - now));
        }
        let mut choice = None;
        egui::Area::new(hit.id.with("orders"))
            .fixed_pos(bounds.min)
            .movable(false)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                chats::popup_frame().inner_margin(0).show(ui, |ui| {
                    ui.set_min_size(bounds.size());
                    for (i, (mode, label, icon)) in modes.into_iter().enumerate() {
                        let r = Rect::from_min_size(
                            ui.min_rect().min + vec2(0., 6. + 40. * i as f32),
                            vec2(width, 40.),
                        );
                        let hit = ui
                            .interact(r, ui.scope_id().with(i), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let ink = color(if mode == current {
                            "windowActiveTextFg"
                        } else {
                            "windowFg"
                        });
                        if hit.hovered() {
                            ui.painter().rect_filled(r, 0., color("windowBgOver"));
                        }
                        paint_icon(
                            ui.painter(),
                            &icon,
                            Rect::from_min_size(r.min + vec2(13., 8.), Vec2::splat(24.)),
                            ink,
                        );
                        ui.painter().text(
                            r.left_center() + vec2(49., -1.),
                            Align2::LEFT_CENTER,
                            label,
                            font.clone(),
                            ink,
                        );
                        if hit.clicked() || hit.secondary_clicked() {
                            choice = Some(if mode == current { Order::Normal } else { mode });
                            self.shown = false;
                        }
                    }
                });
            });
        choice
    }
}
