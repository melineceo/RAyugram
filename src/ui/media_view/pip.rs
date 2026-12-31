use eframe::egui::{self, Pos2, Sense, vec2};

use crate::ui::{assets::MediaContent, theme::color};

use super::{Group, Viewer};

pub(super) mod controls;
pub(super) mod placement;
pub(crate) use placement::Placement;

const TITLE: &str = "RAyugram — Картинка в картинке";

pub(super) struct Pip {
    window: isize,
    aspect: f32,
    drag: placement::Drag,
    controls: controls::State,
    shape: Option<(i32, i32, crate::ui::stories::video::Corners)>,
}

impl Pip {
    pub(super) fn new(aspect: f32) -> Self {
        Self {
            window: 0,
            aspect: if aspect.is_finite() && aspect > 0. {
                aspect
            } else {
                1.
            },
            drag: placement::Drag::default(),
            controls: Default::default(),
            shape: None,
        }
    }
}

pub(super) enum Outcome {
    Keep,
    Restore,
    Close,
}

pub(super) fn show(
    ctx: &egui::Context,
    viewer: &mut Viewer,
    parent: isize,
    preview: Option<&MediaContent>,
    placement: &mut Option<Placement>,
) -> Outcome {
    let pip = viewer.pip.as_mut().unwrap();
    let viewport = egui::ViewportId::from_hash_of("media-picture-in-picture");
    let builder = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_always_on_top()
        .with_decorations(false)
        .with_taskbar(false)
        .with_inner_size(vec2(320. * pip.aspect.min(1.), 320. / pip.aspect.max(1.)));
    let outcome = ctx.show_viewport_immediate(viewport, builder, |ui, class| {
        if class == egui::ViewportClass::EmbeddedWindow {
            return Outcome::Restore;
        }
        let previous_window = pip.window;
        pip.window = super::super::window::thread_window(parent, pip.window, TITLE);
        if pip.window == 0 {
            ui.ctx().request_repaint();
            return Outcome::Keep;
        }
        if pip.window != previous_window {
            placement::initialize(pip.window, parent, pip.aspect, *placement);
            pip.shape = None;
        }
        if let Some(current) = placement::capture(pip.window) {
            let shape = current.shape();
            if pip.shape != Some(shape) {
                shape.2.apply(pip.window, shape.0, shape.1);
                pip.shape = Some(shape);
            }
            if previous_window == pip.window {
                *placement = Some(current);
            }
        }
        if ui.input(|input| input.viewport().close_requested()) {
            return Outcome::Close;
        }
        let rect = ui.max_rect();
        let surface = ui.interact(
            rect,
            ui.scope_id().with("floating-video"),
            Sense::click_and_drag(),
        );
        ui.painter().rect_filled(rect, 0., color("mediaviewBg"));
        if let Some(preview) = preview {
            ui.painter().image(
                preview.frame(false).0.id(),
                rect,
                egui::Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        }
        viewer
            .playback
            .floating(
                ui,
                pip.window,
                rect,
                &surface,
                viewer.group == Group::Gif,
                &mut pip.drag,
                pip.aspect,
                viewer.rotate,
                &mut pip.controls,
                pip.shape.map(|s| s.2).unwrap_or_default(),
            )
            .unwrap_or(Outcome::Restore)
    });
    if matches!(outcome, Outcome::Restore) {
        if viewer.playback.reparent(parent).is_err() {
            return Outcome::Close;
        }
        viewer.pip = None;
        viewer.controls = Default::default();
        ctx.request_repaint();
    }
    outcome
}
