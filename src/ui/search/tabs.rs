//! Dialogs::Suggestions::setupTabs and SettingsSlider. The scroll wheel
//! over this strip uses raw angle units, independent of chat line settings.
use super::*;
use crate::ui::{power, theme::pixel_text};
use egui::{MouseWheelUnit, pos2, vec2};

#[derive(Clone, Copy, Default)]
pub(super) struct Strip {
    pub(super) offset: f32,
    anim: Option<Slide>,
}

#[derive(Clone, Copy)]
struct Slide {
    start: f64,
    offset: f32,
    end: f32,
    underline: Vec2,
}

fn wheel(input: &egui::InputState, width: f32) -> f32 {
    input
        .events
        .iter()
        .map(|event| match event {
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.ctrl => {
                let step = match unit {
                    MouseWheelUnit::Point => 1.,
                    MouseWheelUnit::Line => 120.,
                    MouseWheelUnit::Page => width,
                };
                if delta.x != 0. {
                    delta.x * step
                } else {
                    delta.y * step
                }
            }
            _ => 0.,
        })
        .sum()
}

pub(super) fn search_tabs(ui: &mut egui::Ui, state: &mut SearchState, has_downloads: bool) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let (view, hover) = ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
    let active = state.downloads.is_none().then_some(state.tab);
    let mut left = 9.;
    let mut underline = Vec2::ZERO;
    let labels = SearchTab::ALL
        .into_iter()
        .flat_map(|tab| {
            (has_downloads && tab == SearchTab::Links)
                .then_some(None)
                .into_iter()
                .chain(std::iter::once(Some(tab)))
        })
        .map(|tab| {
            let label = tab.map(SearchTab::label).unwrap_or_else(downloads::label);
            let text = pixel_text(ui.painter().layout_no_wrap(
                label.into(),
                semibold(13.),
                Color32::PLACEHOLDER,
            ));
            let width = crate::ui::chats::pixel_text_width(&text, ui.ctx().pixels_per_point());
            let pos = left;
            left += width + 18.;
            if active == tab {
                underline = vec2(pos + 9., width);
            }
            (tab, pos, width, text)
        })
        .collect::<Vec<_>>();
    let max = (left + 9. - view.width()).max(0.);
    let now = ui.input(|i| i.time);
    let animate = power::effective(ui.ctx()).interface;
    let strip = &mut state.tabs;
    let delta = if hover.contains_pointer() {
        ui.input(|i| wheel(i, view.width()))
    } else {
        0.
    };
    if delta != 0. {
        strip.anim = None;
        strip.offset -= delta;
    } else if let Some(slide) = strip.anim {
        let f = if animate {
            ((now - slide.start) / 0.150).clamp(0., 1.) as f32
        } else {
            1.
        };
        strip.offset = egui::lerp(slide.offset..=slide.end, f);
        underline = egui::lerp(slide.underline..=underline, f);
        if f >= 1. {
            strip.anim = None;
        } else {
            ui.ctx().request_repaint();
        }
    }
    strip.offset = strip.offset.clamp(0., max);
    let origin = view.left() - strip.offset.round();
    let p = ui.painter_at(view);
    let mut choose = None;
    for (tab, x, width, text) in labels {
        let rect = Rect::from_min_size(pos2(origin + x, view.top()), vec2(width + 18., 33.));
        if !view.intersects(rect) {
            continue;
        }
        let hit = ui
            .interact(
                rect.intersect(view),
                ui.scope_id()
                    .with(("search-tab", tab.map(SearchTab::label))),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ratio =
            (1.0_f32 - (underline.x - (x + 9.)).abs() / width.min(underline.y).max(1.)).clamp(0., 1.);
        let ink =
            palette_color("windowSubTextFg").lerp_to_gamma(palette_color("lightButtonFg"), ratio);
        if hit.is_pointer_button_down_on() {
            p.rect_filled(
                rect,
                0.,
                palette_color(if active == tab {
                    "lightButtonBgOver"
                } else {
                    "windowBgOver"
                }),
            );
        }
        p.galley(rect.min + vec2(9., 7.), text, ink);
        if hit.dragged_by(egui::PointerButton::Primary) {
            strip.anim = None;
            strip.offset = (strip.offset - hit.drag_delta().x).clamp(0., max);
            ui.ctx().request_repaint();
        }
        if hit.clicked() || hit.secondary_clicked() {
            // centerOfSection counts sections from zero, while the painted
            // strip has 9px outer padding on either end.
            let end = (x + (width * 0.5).floor() - (view.width() * 0.5).floor()).clamp(0., max);
            choose = Some((tab, end));
        }
    }
    // The 6px stroke is clipped by the slider at y=33, leaving the
    // upper three pixels and two rounded top corners.
    p.rect_filled(
        Rect::from_min_size(
            pos2(origin + underline.x.round() - 3., view.top() + 30.),
            vec2(underline.y.round() + 6., 6.),
        ),
        2.,
        palette_color("sliderBgActive"),
    );
    if let Some((tab, end)) = choose {
        if tab != active {
            strip.anim = Some(Slide {
                start: now,
                offset: strip.offset,
                end,
                underline,
            });
            ui.ctx().request_repaint();
            if let Some(tab) = tab {
                state.downloads = None;
                state.tab = tab;
            } else {
                state.downloads = Some(String::new());
            }
            state.apps.reset_cursor();
        }
        ui.memory_mut(|mem| mem.request_focus(state.field_id()));
    }
}
