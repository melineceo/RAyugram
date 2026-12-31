//! Media::View::Pip control geometry, hit testing and hover crossfade.
use super::super::Frames;
use crate::{telegram::media_view::PlaybackSource, ui::theme::color};
use eframe::egui::{self, Pos2, Rect, Vec2, vec2};

#[derive(Default)]
pub(in crate::ui::media_view) struct State {
    frames: Option<Frames>,
    failed: bool,
    pub seek: Option<bool>,
    pub before_click: Option<bool>,
}

impl State {
    // Windows draws the MFPlay popup above egui. While the controls are
    // visible, composite a scaled copy at the same clock position instead.
    // An unavailable video decoder still leaves a usable native surface.
    pub fn texture(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        source: &PlaybackSource,
        at: Option<f32>,
    ) -> Option<egui::TextureId> {
        let Some(position) = at else {
            self.frames = None;
            return None;
        };
        if self.failed {
            return None;
        }
        if self.frames.is_none() {
            let limit = (rect.size().max_elem() * ui.ctx().pixels_per_point() * 2.)
                .ceil()
                .clamp(480., 1280.);
            self.frames =
                Frames::start_scaled(source.clone(), ui.ctx().clone(), limit as usize).ok();
            self.failed = self.frames.is_none();
        }
        let frames = self.frames.as_mut()?;
        if frames.update(ui.ctx(), position).is_err() {
            self.frames = None;
            self.failed = true;
            return None;
        }
        if frames.handle().is_none() {
            // A worker can finish on another viewport, even while paused.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        frames.handle().map(|texture| texture.id())
    }

    pub fn begin_seek(&mut self, paused: bool, finished: bool) -> bool {
        if self.seek.is_some() {
            return false;
        }
        self.seek = Some(!paused || finished);
        !paused && !finished
    }

    pub fn toggle(&mut self, paused: bool, double: bool) -> bool {
        if double {
            self.before_click.take().unwrap_or(paused)
        } else {
            self.before_click = Some(paused);
            !paused
        }
    }
}

pub(in crate::ui::media_view) struct Layout {
    pub close: Rect,
    pub enlarge: Rect,
    pub sound: Rect,
    pub volume: Option<Rect>,
    pub progress: Rect,
}

impl Layout {
    pub fn new(rect: Rect) -> Self {
        let button = Vec2::splat(24. + 2. * 6.);
        Self {
            close: Rect::from_min_size(rect.right_top() - vec2(button.x, 0.), button),
            enlarge: Rect::from_min_size(rect.right_top() - vec2(button.x * 2., 0.), button),
            sound: Rect::from_min_size(rect.left_top(), button),
            volume: (rect.width() > 75. + 12. + button.x * 3.).then(|| {
                Rect::from_min_size(rect.left_top() + vec2(button.x, 12.), vec2(75., 12.))
            }),
            progress: Rect::from_min_max(rect.left_bottom() - vec2(0., 12.), rect.right_bottom()),
        }
    }

    pub fn on_control(&self, pos: Pos2, audio: bool, seek: bool) -> bool {
        self.close.contains(pos)
            || self.enlarge.contains(pos)
            || (audio && (self.sound.contains(pos) || self.volume.is_some_and(|r| r.contains(pos))))
            || (seek && self.progress.contains(pos))
    }
}

pub(in crate::ui::media_view) fn fade(ui: &egui::Ui, id: &str, active: bool) -> f32 {
    ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("pip-fade", id)),
        active,
        crate::ui::power::interface_duration(ui.ctx(), 0.2),
    )
}

pub(in crate::ui::media_view) fn icon(
    ui: &egui::Ui,
    key: &'static str,
    area: Rect,
    mask: [&[u8]; 3],
    hot: bool,
) {
    let opacity = fade(ui, key, hot);
    let ink = color("mediaviewPipControlsFg");
    let over = color("mediaviewPipControlsFgOver");
    let ink = egui::Color32::from(egui::lerp(
        egui::Rgba::from(ink)..=egui::Rgba::from(over),
        opacity,
    ));
    let image = crate::ui::assets::load_adaptive_mask(ui.ctx(), key, mask);
    let size = image.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    ui.painter().image(
        image.id(),
        Rect::from_center_size(area.center(), size),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        ink,
    );
}

pub(in crate::ui::media_view) fn button(
    ui: &egui::Ui,
    key: &'static str,
    area: Rect,
    mask: [&[u8]; 3],
) -> bool {
    let response = ui
        .interact(area, ui.scope_id().with(key), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    icon(ui, key, area, mask, response.hovered());
    response.clicked()
}

pub(in crate::ui::media_view) fn slider(
    ui: &egui::Ui,
    id: &'static str,
    area: Rect,
    value: f32,
) -> (egui::Response, Option<f32>) {
    let response = ui
        .interact(area, ui.scope_id().with(id), egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let highlight = fade(ui, id, response.hovered() || response.dragged());
    let rail = area.shrink2(vec2(4., 5. - highlight));
    let requested = response
        .interact_pointer_pos()
        .filter(|_| {
            response.clicked()
                || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()))
                || response.drag_stopped_by(egui::PointerButton::Primary)
        })
        .map(|p| ((p.x - rail.left()) / rail.width().max(1.)).clamp(0., 1.));
    let p = requested.unwrap_or(value).clamp(0., 1.);
    let x = egui::lerp(rail.x_range(), p);
    ui.painter()
        .rect_filled(rail, 2., color("mediaviewPipPlaybackInactive"));
    if p > 0. {
        ui.painter().rect_filled(
            Rect::from_min_max(rail.min, Pos2::new(x, rail.bottom())),
            2.,
            color("mediaviewPipPlaybackActive"),
        );
    }
    (response, requested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_primary_click_seeks_and_the_rail_inset_maps_to_the_whole_range() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(180., 320.));
        let rail = Layout::new(rect).progress;
        let frame = |events| {
            let mut requested = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    requested = slider(ui, "test-slider", rail, 0.5).1;
                },
            );
            output.textures_delta.clear();
            requested
        };
        frame(vec![]);
        for (x, button, result) in [
            (90., egui::PointerButton::Secondary, None),
            (4., egui::PointerButton::Primary, Some(0.)),
            (90., egui::PointerButton::Primary, Some(0.5)),
            (176., egui::PointerButton::Primary, Some(1.)),
        ] {
            let pos = Pos2::new(x, 314.);
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let events = vec![egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Default::default(),
                }];
                assert_eq!(frame(events), result);
            }
        }
    }

    #[test]
    fn portrait_controls_clear_the_edges_and_have_no_slider_until_they_fit() {
        let rect = Rect::from_min_size(Pos2::new(20., 20.), vec2(180., 320.));
        let l = Layout::new(rect);
        assert_eq!(l.close.center(), Pos2::new(182., 38.));
        assert_eq!(l.enlarge.center(), Pos2::new(146., 38.));
        assert_eq!(l.sound.center(), Pos2::new(38., 38.));
        assert!(l.volume.is_none());
        assert!(l.on_control(Pos2::new(60., 334.), true, true));
        assert!(!l.on_control(rect.center(), true, true));
        assert!(!l.on_control(l.sound.center(), false, true));
        let wide = Layout::new(Rect::from_min_size(rect.min, vec2(320., 180.)));
        assert_eq!(wide.volume.unwrap().width(), 75.);
        assert!(wide.on_control(wide.volume.unwrap().center(), true, false));
    }

    #[test]
    fn restoring_after_a_double_click_undoes_the_first_toggle() {
        for initial in [true, false] {
            let mut controls = State::default();
            let first = controls.toggle(initial, false);
            assert_ne!(first, initial);
            assert_eq!(controls.toggle(first, true), initial);
        }
    }

    #[test]
    fn scrub_pauses_running_media_once_and_seeking_back_from_eof_restarts() {
        let mut controls = State::default();
        assert!(controls.begin_seek(false, false));
        assert!(!controls.begin_seek(true, false));
        assert_eq!(controls.seek.take(), Some(true));
        assert!(!controls.begin_seek(true, false));
        assert_eq!(controls.seek.take(), Some(false));
        assert!(!controls.begin_seek(true, true));
        assert_eq!(controls.seek.take(), Some(true));
    }
}
