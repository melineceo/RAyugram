use eframe::egui::{self, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub card: Rect,
    pub header: Rect,
    pub slider: Rect,
    pub field: Rect,
    pub siblings: Option<[Rect; 2]>,
}
impl Layout {
    pub fn new(rect: Rect) -> Self {
        // media_stories_controller.cpp, Controller::initLayout.
        let size = rect.size();
        let outside = size.y >= 1103.;
        let top = 12. + if outside { 59. } else { 0. };
        let available = (size.y - top - 72.).max(1.);
        // The desktop minimum is 480x360. Preserve a compact fallback
        // for embedded or unusually small work areas.
        let wide = size.x >= 480.;
        let max_width = (size.x - if wide { 290. } else { 8. }).max(1.);
        let h = available.min(960.).floor().max(1.);
        let natural = (h * 9. / 16.).floor().max(1.);
        let w = natural.min(max_width);
        let h = if w < natural {
            (w * 16. / 9.).floor().max(1.)
        } else {
            h
        };
        let card = Rect::from_min_size(
            rect.min
                + egui::vec2(
                    ((size.x - w) / 2.).floor(),
                    top + ((available - h) / 2.).floor(),
                ),
            egui::vec2(w, h),
        );
        let header = Rect::from_min_size(
            card.min + egui::vec2(0., if outside { -59. } else { 15. }),
            egui::vec2(w, 40.),
        );
        let slider = Rect::from_min_size(
            card.min + egui::vec2(0., if outside { -19. } else { 0. }),
            egui::vec2(w, 15.),
        );
        let field_width = (w + 8.).max(280.).min(size.x);
        let field = Rect::from_center_size(
            Pos2::new(card.center().x, card.bottom() + 18. + 21.),
            egui::vec2(field_width, 42.),
        );
        let siblings = wide.then(|| {
            let maximum = (size.x - w - 24.) / (2. * 0.76);
            let m = 0.448_f32.max(200. / w).min(0.72).min(maximum / w);
            let s = egui::vec2((w * m).round(), (h * m).round());
            let free = (card.left() - rect.left()) - s.x;
            let x = (free / 3.)
                .floor()
                .min(free - 64.)
                .max(-(s.x * 0.24).round());
            [x, size.x - s.x - x].map(|left| {
                Rect::from_min_size(
                    rect.min + egui::vec2(left, ((size.y - s.y) / 2.).floor()),
                    s,
                )
            })
        });
        Self {
            card,
            header,
            slider,
            field,
            siblings,
        }
    }
}

pub(super) fn cover_uv(image: Vec2, frame: Vec2) -> Rect {
    let scale = (frame.x / image.x).max(frame.y / image.y);
    Rect::from_center_size(egui::pos2(0.5, 0.5), frame / (image * scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn story_geometry_matches_desktop_and_compact_window() {
        let screen = |w, h| Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h));
        let l = Layout::new(screen(1920., 1080.));
        assert_eq!(
            l.card,
            Rect::from_min_size(egui::pos2(690., 30.), egui::vec2(540., 960.))
        );
        let sides = l.siblings.unwrap();
        assert_eq!(sides[0].size(), egui::vec2(242., 430.));
        assert_eq!(sides[0].min, egui::pos2(149., 325.));
        assert_eq!(sides[1].right(), 1771.);
        let l = Layout::new(screen(800., 600.));
        assert_eq!(
            l.card,
            Rect::from_min_size(egui::pos2(255., 12.), egui::vec2(290., 516.))
        );
        let [left, right] = l.siblings.unwrap();
        assert_eq!(
            right,
            Rect::from_min_size(egui::pos2(609., 122.), egui::vec2(200., 356.))
        );
        assert_eq!(left.right(), 191.);
        let l = Layout::new(screen(480., 750.));
        assert_eq!(l.card.size(), egui::vec2(190., 337.));
        assert!(l.siblings.is_some());
        let l = Layout::new(screen(380., 480.));
        assert!(l.siblings.is_none());
        assert!(l.card.width() > 200.);
        assert!(l.field.bottom() <= 480.);
        let l = Layout::new(screen(1920., 1200.));
        assert!(l.header.bottom() <= l.card.top());
    }
}
