#![allow(dead_code)]

use eframe::egui::{self, Painter, Pos2, Rect, Vec2};

use crate::ui::{Assets, style::SemanticPalette};

pub const MSG_MAX_WIDTH: f32 = 430.0;
pub const MSG_MIN_WIDTH: f32 = 160.0;
pub const MSG_PADDING_X: f32 = 11.0;
pub const MSG_PADDING_Y: f32 = 8.0;
pub const MSG_MARGIN_TOP: f32 = 6.0;
pub const MSG_MARGIN_TOP_ATTACHED: f32 = 0.0;
pub const MSG_MARGIN_BOTTOM: f32 = 2.0;
pub const MSG_MARGIN_INNER: f32 = 16.0;
pub const MSG_MARGIN_OUTER: f32 = 56.0;
pub const BUBBLE_RADIUS_SMALL_MAX: u8 = 6;
pub const BUBBLE_RADIUS_LARGE_MAX: u8 = 16;
pub const BUBBLE_RADIUS_SLIDER_MAX: u8 = 16;
pub const BUBBLE_TAIL_WIDTH: f32 = 6.0;
pub const BUBBLE_TAIL_HEIGHT: f32 = 10.0;
pub const MSG_FILE_MIN_WIDTH: f32 = 268.0;
pub const MSG_FILE_TOP_MINUS: f32 = 6.0;
pub const MSG_FILE_PADDING_LEFT: f32 = 12.0;
pub const MSG_FILE_PADDING_TOP: f32 = 8.0;
pub const MSG_FILE_PADDING_RIGHT: f32 = 10.0;
pub const MSG_FILE_PADDING_BOTTOM: f32 = 8.0;
pub const MSG_FILE_NAME_TOP: f32 = 12.0;
pub const MSG_FILE_STATUS_TOP: f32 = 34.0;
pub const MSG_FILE_THUMB_SIZE: f32 = 44.0;
pub const MSG_FILE_THUMB_SKIP: f32 = 11.0;
pub const MSG_FILE_THUMBED_PADDING_LEFT: f32 = 6.0;
pub const MSG_FILE_THUMBED_PADDING_TOP: f32 = 6.0;
pub const MSG_FILE_THUMBED_PADDING_RIGHT: f32 = 10.0;
pub const MSG_FILE_THUMBED_PADDING_BOTTOM: f32 = 6.0;
pub const MSG_FILE_THUMBED_NAME_TOP: f32 = 11.0;
pub const MSG_FILE_THUMBED_STATUS_TOP: f32 = 31.0;
pub const MSG_FILE_THUMBED_LINK_TOP: f32 = 55.0;
pub const MSG_FILE_THUMBED_SIZE: f32 = 72.0;
pub const MSG_FILE_THUMBED_SKIP: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AyuBubbleSettings {
    pub radius: u8,
    pub wide_multiplier: f32,
    pub remove_tail: bool,
}

impl AyuBubbleSettings {
    pub const MAX_RADIUS: u8 = BUBBLE_RADIUS_SLIDER_MAX;

    pub fn new(radius: u8, wide_multiplier: f32, remove_tail: bool) -> Self {
        Self {
            radius: radius.min(Self::MAX_RADIUS),
            wide_multiplier: if wide_multiplier.is_finite() {
                wide_multiplier.clamp(0.5, 4.0)
            } else {
                1.0
            },
            remove_tail,
        }
    }

    pub fn radius_small(self) -> u8 {
        map_radius(self.radius, BUBBLE_RADIUS_SMALL_MAX)
    }

    pub fn radius_large(self) -> u8 {
        map_radius(self.radius, BUBBLE_RADIUS_LARGE_MAX)
    }

    pub fn file_thumb_radius_small(self) -> u8 {
        map_radius(self.radius, 4)
    }

    pub fn file_thumb_radius_large(self) -> u8 {
        map_radius(self.radius, 12)
    }

    pub fn max_bubble_width(self) -> f32 {
        wide_width(MSG_MAX_WIDTH, 1.0, self.wide_multiplier)
    }
}

impl Default for AyuBubbleSettings {
    fn default() -> Self {
        Self::new(BUBBLE_RADIUS_SLIDER_MAX, 1.0, false)
    }
}

pub fn map_radius(value: u8, maximum: u8) -> u8 {
    let value = value.min(BUBBLE_RADIUS_SLIDER_MAX);
    if value == 0 || maximum == 0 {
        return 0;
    }
    if value >= BUBBLE_RADIUS_SLIDER_MAX {
        return maximum;
    }
    ((u16::from(value) * u16::from(maximum) + u16::from(BUBBLE_RADIUS_SLIDER_MAX / 2))
        / u16::from(BUBBLE_RADIUS_SLIDER_MAX))
    .min(u16::from(maximum)) as u8
}

pub fn wide_width(width: f32, multiplier: f32, wide_multiplier: f32) -> f32 {
    if (wide_multiplier - 1.0).abs() <= 0.01 {
        return width;
    }
    let scaled = width * (wide_multiplier * multiplier);
    width.max(scaled.round())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BubbleCorner {
    #[default]
    None,
    Tail,
    Small,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BubbleRounding {
    pub top_left: BubbleCorner,
    pub top_right: BubbleCorner,
    pub bottom_left: BubbleCorner,
    pub bottom_right: BubbleCorner,
}

impl BubbleRounding {
    pub fn for_message(
        outgoing: bool,
        attached_previous: bool,
        attached_next: bool,
        remove_tail: bool,
    ) -> Self {
        let mut result = Self {
            top_left: BubbleCorner::Large,
            top_right: BubbleCorner::Large,
            bottom_left: BubbleCorner::Large,
            bottom_right: BubbleCorner::Large,
        };
        if outgoing {
            if attached_previous {
                result.top_right = BubbleCorner::Small;
            }
            if attached_next {
                result.bottom_right = BubbleCorner::Small;
            } else {
                result.bottom_right = BubbleCorner::Tail;
            }
        } else {
            if attached_previous {
                result.top_left = BubbleCorner::Small;
            }
            if attached_next {
                result.bottom_left = BubbleCorner::Small;
            } else {
                result.bottom_left = BubbleCorner::Tail;
            }
        }
        if remove_tail {
            if result.bottom_left == BubbleCorner::Tail {
                result.bottom_left = BubbleCorner::Large;
            }
            if result.bottom_right == BubbleCorner::Tail {
                result.bottom_right = BubbleCorner::Large;
            }
        }
        result
    }

    pub fn corner_radius(self, settings: AyuBubbleSettings) -> egui::CornerRadius {
        fn radius(corner: BubbleCorner, settings: AyuBubbleSettings) -> u8 {
            match corner {
                BubbleCorner::None | BubbleCorner::Tail => 0,
                BubbleCorner::Small => settings.radius_small(),
                BubbleCorner::Large => settings.radius_large(),
            }
        }
        egui::CornerRadius {
            nw: radius(self.top_left, settings),
            ne: radius(self.top_right, settings),
            sw: radius(self.bottom_left, settings),
            se: radius(self.bottom_right, settings),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleGeometry {
    pub outer_rect: Rect,
    pub bubble_rect: Rect,
    pub content_rect: Rect,
    pub tail_rect: Option<Rect>,
    pub rounding: BubbleRounding,
}

impl BubbleGeometry {
    pub fn layout(
        content_size: Vec2,
        available_width: f32,
        outgoing: bool,
        attached_previous: bool,
        attached_next: bool,
        settings: AyuBubbleSettings,
    ) -> Self {
        let margin_left = if outgoing {
            MSG_MARGIN_OUTER
        } else {
            MSG_MARGIN_INNER
        };
        let margin_right = if outgoing {
            MSG_MARGIN_INNER
        } else {
            MSG_MARGIN_OUTER
        };
        let margin_top = if attached_previous {
            MSG_MARGIN_TOP_ATTACHED
        } else {
            MSG_MARGIN_TOP
        };
        let max_bubble = settings
            .max_bubble_width()
            .min((available_width - margin_left - margin_right).max(MSG_MIN_WIDTH));
        let bubble_width = (content_size.x + 2.0 * MSG_PADDING_X)
            .max(MSG_MIN_WIDTH)
            .min(max_bubble);
        let bubble_height = content_size.y + 2.0 * MSG_PADDING_Y;
        let outer_size = Vec2::new(
            bubble_width + margin_left + margin_right,
            bubble_height + margin_top + MSG_MARGIN_BOTTOM,
        );
        let outer_rect = Rect::from_min_size(Pos2::ZERO, outer_size);
        let bubble_rect = Rect::from_min_size(
            Pos2::new(margin_left, margin_top),
            Vec2::new(bubble_width, bubble_height),
        );
        let content_rect = Rect::from_min_size(
            bubble_rect.min + Vec2::new(MSG_PADDING_X, MSG_PADDING_Y),
            Vec2::new(bubble_width - 2.0 * MSG_PADDING_X, content_size.y),
        );
        let rounding = BubbleRounding::for_message(
            outgoing,
            attached_previous,
            attached_next,
            settings.remove_tail,
        );
        let tail_corner = if outgoing {
            rounding.bottom_right
        } else {
            rounding.bottom_left
        };
        let tail_rect = (tail_corner == BubbleCorner::Tail).then(|| {
            Rect::from_min_size(
                Pos2::new(
                    if outgoing {
                        bubble_rect.right()
                    } else {
                        bubble_rect.left() - BUBBLE_TAIL_WIDTH
                    },
                    bubble_rect.bottom() - BUBBLE_TAIL_HEIGHT,
                ),
                Vec2::new(BUBBLE_TAIL_WIDTH, BUBBLE_TAIL_HEIGHT),
            )
        });
        Self {
            outer_rect,
            bubble_rect,
            content_rect,
            tail_rect,
            rounding,
        }
    }

    pub fn translated(self, offset: Vec2) -> Self {
        Self {
            outer_rect: self.outer_rect.translate(offset),
            bubble_rect: self.bubble_rect.translate(offset),
            content_rect: self.content_rect.translate(offset),
            tail_rect: self.tail_rect.map(|rect| rect.translate(offset)),
            rounding: self.rounding,
        }
    }

    pub fn bottom_info_rect(self, time_size: Vec2, has_status: bool, on_image: bool) -> Rect {
        let right = self.bubble_rect.right() - if on_image { 12.0 } else { 9.0 };
        let bottom = self.bubble_rect.bottom() - if on_image { 6.0 } else { 3.0 };
        let time_right = right - if has_status { 24.0 } else { 0.0 };
        Rect::from_min_size(
            Pos2::new(time_right - time_size.x, bottom - time_size.y),
            time_size,
        )
    }

    pub fn status_rect(self, has_status: bool, read: bool, on_image: bool) -> Option<Rect> {
        if !has_status {
            return None;
        }
        let right = self.bubble_rect.right() - if on_image { 12.0 } else { 9.0 };
        let bottom = self.bubble_rect.bottom() - if on_image { 6.0 } else { 3.0 };
        let size = Vec2::new(if read { 18.0 } else { 13.0 }, 11.0);
        Some(Rect::from_min_size(
            Pos2::new(right - size.x, bottom - size.y),
            size,
        ))
    }
}

pub fn paint_bubble(
    painter: &Painter,
    assets: &Assets,
    geometry: BubbleGeometry,
    settings: AyuBubbleSettings,
    palette: &SemanticPalette,
    outgoing: bool,
    selected: bool,
) {
    let colors = palette.bubble_colors(outgoing, selected);
    painter.rect_filled(
        geometry.bubble_rect,
        geometry.rounding.corner_radius(settings),
        colors.background,
    );
    if let Some(tail_rect) = geometry.tail_rect {
        let uv = if outgoing {
            Rect::from_min_max(Pos2::new(1.0, 0.0), Pos2::new(0.0, 1.0))
        } else {
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
        };
        painter.image(assets.bubble_tail.id(), tail_rect, uv, colors.background);
    }
}
