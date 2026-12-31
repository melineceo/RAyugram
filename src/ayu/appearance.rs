#![allow(dead_code)]

use crate::ayu::settings::AyuSettings;

pub const DEFAULT_MESSAGE_BUBBLE_RADIUS: i32 = 16;
pub const MIN_MESSAGE_BUBBLE_RADIUS: i32 = 0;
pub const MAX_MESSAGE_BUBBLE_RADIUS: i32 = 16;
pub const DEFAULT_WIDE_MULTIPLIER: f64 = 1.0;
pub const MIN_WIDE_MULTIPLIER: f64 = 0.5;
pub const MAX_WIDE_MULTIPLIER: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleAppearance {
    pub radius: i32,
    pub show_tail: bool,
    pub wide_multiplier: f64,
}

impl BubbleAppearance {
    pub fn from_settings(settings: &AyuSettings) -> Self {
        Self {
            radius: settings.message_bubble_radius,
            show_tail: !settings.remove_message_tail,
            wide_multiplier: settings.wide_multiplier,
        }
    }

    pub fn scaled_radius(self, interface_scale: f64) -> f64 {
        f64::from(self.radius) * interface_scale
    }
}

pub fn normalized_bubble_radius(value: i32) -> i32 {
    if (MIN_MESSAGE_BUBBLE_RADIUS..=MAX_MESSAGE_BUBBLE_RADIUS).contains(&value) {
        value
    } else {
        DEFAULT_MESSAGE_BUBBLE_RADIUS
    }
}

pub fn normalized_wide_multiplier(value: f64) -> f64 {
    if value.is_finite() && (MIN_WIDE_MULTIPLIER..=MAX_WIDE_MULTIPLIER).contains(&value) {
        value
    } else {
        DEFAULT_WIDE_MULTIPLIER
    }
}

pub const fn message_tail_visible(remove_message_tail: bool) -> bool {
    !remove_message_tail
}
