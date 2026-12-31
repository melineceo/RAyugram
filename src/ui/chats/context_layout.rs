//! lib_ui MenuAction::refreshText, chat_helpers.style reactStripExtend
//! and HistoryView::Reactions::Selector::countWidth.
use super::*;
use crate::ui::emoji_panel::{REACTION_CELL, REACTION_PICKER_WIDTH};

pub(super) struct Layout {
    pub menu: f32,
    pub width: f32,
    pub left: f32,
    pub strip: f32,
    about: f32,
}
impl Layout {
    pub fn new(natural: f32, reactions: Option<(usize, bool)>) -> Self {
        let natural = natural.ceil().clamp(156., 300.);
        let Some((n, custom)) = reactions else {
            return Self {
                menu: natural,
                width: natural,
                left: 0.,
                strip: 0.,
                about: 0.,
            };
        };
        let desired = natural + 21. + 39.;
        let max = n + usize::from(custom);
        let padding = (60. - max as f32 * REACTION_CELL).max(14.);
        let columns = (((desired - padding) / REACTION_CELL).ceil().max(7.) as usize).min(max);
        let strip = (columns as f32 * REACTION_CELL + padding).min(REACTION_PICKER_WIDTH);
        let width = strip.max(desired);
        Self {
            menu: width - 60.,
            width,
            left: 21.,
            strip,
            about: 0.,
        }
    }
    pub fn with_about(mut self, height: f32) -> Self {
        self.about = height;
        self
    }
    pub fn place<'a>(
        &self,
        response: &Response,
        popup: egui::Popup<'a>,
        opening: bool,
    ) -> egui::Popup<'a> {
        let key = response.id.with("history-popup-anchor");
        if opening && let Some(p) = response.ctx.input(|i| i.pointer.interact_pos()) {
            response.ctx.data_mut(|d| d.insert_temp(key, p));
        }
        let p = response
            .ctx
            .data(|d| d.get_temp::<Pos2>(key))
            .unwrap_or(response.rect.center());
        let height = popup.get_expected_size().map_or(0., |s| s.y);
        let origin = self.origin(p, response.ctx.content_rect(), height);
        popup
            .anchor(origin)
            .align(egui::RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .gap(0.)
            .width(self.width)
    }

    // PopupMenu::prepareGeometryFor compares the content without its
    // external drop shadow to the available area. At the taskbar a 4px
    // inset is enough to flip the entire panel to the other side.
    fn origin(&self, p: Pos2, available: Rect, height: f32) -> Pos2 {
        let extra = if self.strip == 0. {
            0.
        } else {
            49. + self.about
        };
        let left = if p.x - self.left + 5. + self.width > available.right() {
            p.x - self.menu - self.left - 5.
        } else {
            p.x - self.left + 5.
        };
        let top = if p.y - extra + height > available.bottom() && p.y - height >= available.top() {
            p.y - height
        } else {
            p.y - extra
        };
        egui::pos2(
            left.clamp(
                available.left(),
                (available.right() - self.width).max(available.left()),
            ),
            top.clamp(
                available.top(),
                (available.bottom() - height).max(available.top()),
            ),
        )
    }

    // Selector::initGeometry pins the inner strip to the right, even when
    // the menu is wider than the last whole column.
    pub fn strip_left(&self) -> f32 {
        (self.width - self.strip).max(0.)
    }
}

pub(in crate::ui) fn natural<'a>(response: &Response, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    let painter = response.ctx.layer_painter(response.layer_id);
    labels
        .into_iter()
        .map(|label| {
            let text =
                painter.layout_no_wrap(label.to_owned(), FontId::proportional(13.), Color32::WHITE);
            71. + super::pixel_text_width(&text, response.ctx.pixels_per_point())
        })
        .fold(156., f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_at_bottom_and_strip_share_the_reference_edges() {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 1048.));
        let layout = Layout::new(286., Some((50, true)));
        let size = 49. + 282.;
        let p = layout.origin(Pos2::new(486., 764.), area, size);
        assert_eq!(p + Vec2::new(layout.left, 49.), Pos2::new(491., 764.));
        assert_eq!(p.x + layout.strip_left(), 482.);
        let above = layout.origin(Pos2::new(947., 771.), area, size);
        assert_eq!(above.y + size, 771.);
        // The right overhang of the selector itself would cross the edge.
        assert_eq!(above.x + layout.width, area.right());
        let flipped = layout.origin(Pos2::new(880., 771.), area, size);
        assert_eq!(flipped.x + layout.left + layout.menu, 875.);
        assert_eq!(Layout::new(185., Some((1, false))).strip, 60.);
    }

    #[test]
    fn reaction_strip_grows_by_whole_columns() {
        for (text, menu, strip) in [
            (125., 178., 238.),
            (196., 210., 270.),
            (267., 274., 334.),
            (280., 280., 334.),
        ] {
            let layout = Layout::new(text, Some((50, true)));
            assert_eq!((layout.left, layout.menu, layout.strip), (21., menu, strip));
        }
        let small = Layout::new(180., Some((2, false)));
        assert_eq!((small.menu, small.strip), (180., 78.));
        assert_eq!(Layout::new(69., None).menu, 156.);
    }
}

/// HistoryView::AddWhenEditedForwardedAuthorActionHelper and Ui::WhenAction.
/// Like the original, the informational item does not consume a menu click.
pub(super) fn when_original_or_edited(ui: &mut egui::Ui, message: &Message) {
    use crate::ui::{assets, channel_tools::resource};
    let (stamp, icons, key) = if let Some(fwd) = &message.forwarded_from {
        let Some(date) = fwd.original_date else {
            return;
        };
        (date, resource!("menu/forwarded_status"), "when-original")
    } else if let Some(date) = message
        .edit_date
        .filter(|_| !message.edit_hide && !message.is_service)
    {
        (date, resource!("menu/edited_status"), "when-edited")
    } else {
        return;
    };
    let value = crate::model::format_saved_from(stamp, chrono::Local::now());
    if value.is_empty() {
        return;
    }
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), Sense::hover());
    let bar = Rect::from_min_size(area.min + Vec2::new(0., 4.), Vec2::new(area.width(), 6.));
    ui.painter()
        .rect_filled(bar, 0., palette_color("windowBgOver"));
    let mask = assets::load_adaptive_mask(ui.ctx(), key, icons);
    let size = mask.size_vec2() / ui.ctx().pixels_per_point().ceil().clamp(1., 3.);
    let origin = bar.left_bottom() + Vec2::new(0., 4.);
    paint_icon(
        ui.painter(),
        &mask,
        Rect::from_min_size(origin + Vec2::new(8., 0.), size),
        palette_color("windowBoldFg"),
    );
    ui.painter_at(area).text(
        origin + Vec2::new(34., 3.),
        Align2::LEFT_TOP,
        value,
        FontId::proportional(12.),
        palette_color("windowFg"),
    );
}
