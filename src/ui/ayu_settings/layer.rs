//! Info::LayerWidget::countGeometry and ContentWidget::scrollTillBottom.
use eframe::egui::{
    self,
    scroll_area::{ScrollAreaOutput, ScrollSource},
};

const RADIUS: f32 = 6.;

// A new section starts at the top. Going back restores only the sections
// still on this path (Info::Settings::Widget::saveState / restoreState).
pub(super) fn enter(
    ctx: &egui::Context,
    path: &mut Vec<egui::Id>,
    id: egui::Id,
) -> (bool, ScrollSource) {
    let changed = path.last() != Some(&id);
    let fresh = if let Some(index) = path.iter().rposition(|&entry| entry == id) {
        path.truncate(index + 1);
        false
    } else {
        path.push(id);
        ctx.data_mut(|data| data.remove::<(f32, f32)>(id));
        true
    };
    // egui smooths wheel input over subsequent frames, including after the
    // user has switched pages. Accept only gestures started on this page.
    let (now, elapsed) = ctx.input(|i| (i.time, i.time_since_last_scroll()));
    let started = ctx.data_mut(|data| {
        let key = id.with("entered");
        if changed {
            data.insert_temp(key, now);
        }
        data.get_temp::<f64>(key).unwrap_or(now)
    });
    let source = ScrollSource {
        mouse_wheel: elapsed <= (now - started) as f32,
        ..Default::default()
    };
    (fresh, source)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layer {
    pub height: f32,
    pub bottom: f32,
    padding: i8,
    margin: f32,
    available: f32,
}

impl Layer {
    pub fn load(ctx: &egui::Context, id: egui::Id, available: f32, margin: f32) -> Self {
        let measured = ctx.data(|data| data.get_temp::<(f32, f32)>(id));
        Self::calculate(available, margin, measured)
    }

    fn calculate(available: f32, margin: f32, measured: Option<(f32, f32)>) -> Self {
        let mut result = Self {
            height: available,
            bottom: 0.,
            padding: 0,
            margin,
            available,
        };
        if margin == 0. || available <= margin + RADIUS {
            return result;
        }

        // The visible part of the lower margin shrinks as we approach the end.
        // Extend the scroll range by precisely the same amount as its viewport,
        // so reaching the last row never moves the scroll target.
        let (content, offset) = measured.unwrap_or((available, 0.));
        let base = (content + RADIUS).min(available - margin);
        let extra = (content - offset - (base - RADIUS))
            .round()
            .clamp(0., margin);
        result.height = base + extra;
        if result.height >= available {
            result.padding = (extra + RADIUS) as i8;
        } else {
            result.padding = extra as i8;
            result.bottom = RADIUS;
        }
        result
    }

    pub fn corners(self) -> egui::CornerRadius {
        let top = if self.margin == 0. { 0 } else { RADIUS as u8 };
        egui::CornerRadius {
            nw: top,
            ne: top,
            sw: self.bottom as u8,
            se: self.bottom as u8,
        }
    }

    pub fn scroll_margin(self) -> egui::Margin {
        egui::Margin {
            bottom: self.padding,
            ..egui::Margin::ZERO
        }
    }

    pub fn record(
        self,
        ctx: &egui::Context,
        id: egui::Id,
        fixed_height: f32,
        scroll: &ScrollAreaOutput<()>,
    ) {
        let natural = fixed_height + scroll.content_size.y - self.padding as f32;
        let measured = (natural, scroll.state.clamped_offset().y);
        ctx.data_mut(|data| data.insert_temp(id, measured));
        if Self::calculate(self.available, self.margin, Some(measured)) != self {
            ctx.request_repaint();
        }
    }
}

#[test]
fn layer_recovers_the_bottom_margin_without_changing_the_scroll_range() {
    let layout = |height, offset| Layer::calculate(984., 40., Some((height, offset)));
    assert_eq!(layout(898., 0.).height, 904.);
    assert_eq!(layout(898., 0.).padding, 0);
    let page = 1570.;
    let end = page - (944. - RADIUS);
    for (offset, height) in [(0., 984.), (end - 40., 984.), (end - 7., 951.), (end, 944.)] {
        let layer = layout(page, offset);
        assert_eq!(layer.height, height);
        assert_eq!(layer.bottom, if height == 984. { 0. } else { RADIUS });
        assert_eq!(page + layer.padding as f32 - (height - layer.bottom), end);
    }
    let narrow = Layer::calculate(1024., 0., Some((page, end)));
    assert_eq!(narrow.height, 1024.);
    assert_eq!(narrow.corners(), egui::CornerRadius::ZERO);
    assert_eq!(narrow.padding, 0);
}
