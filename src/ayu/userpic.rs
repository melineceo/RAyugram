#![allow(dead_code)]

pub const DEFAULT_AVATAR_CORNERS: i32 = 23;
pub const MIN_AVATAR_CORNERS: i32 = 0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeerUserpicShape {
    Circle,
    Auto,
    Monoforum,
    Forum,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvatarShape {
    Square,
    Rounded,
    Circle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AvatarMask {
    Square,
    Rounded { radius: f64 },
    Ellipse,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BadgeRect {
    pub x: i32,
    pub y: i32,
    pub size: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AvatarCorners {
    value: i32,
    maximum: i32,
}

impl AvatarCorners {
    pub fn new(value: i32, maximum: i32) -> Option<Self> {
        if maximum <= 0 || value < MIN_AVATAR_CORNERS || value > maximum {
            return None;
        }
        Some(Self { value, maximum })
    }

    pub const fn value(self) -> i32 {
        self.value
    }

    pub const fn maximum(self) -> i32 {
        self.maximum
    }

    pub fn shape(self) -> AvatarShape {
        if self.value >= self.maximum {
            AvatarShape::Circle
        } else if self.value <= MIN_AVATAR_CORNERS {
            AvatarShape::Square
        } else {
            AvatarShape::Rounded
        }
    }

    pub fn is_circle(self) -> bool {
        self.shape() == AvatarShape::Circle
    }

    pub fn radius(self, pixel_size: f64) -> f64 {
        if self.value >= self.maximum {
            pixel_size / 2.0
        } else if self.value <= MIN_AVATAR_CORNERS {
            0.0
        } else {
            f64::from(self.value) / f64::from(self.maximum) * pixel_size / 2.0
        }
    }

    pub fn rect_radius(self, width: f64, height: f64) -> f64 {
        self.radius(width.min(height))
    }

    pub fn mask(self, width: f64, height: f64) -> AvatarMask {
        match self.shape() {
            AvatarShape::Square => AvatarMask::Square,
            AvatarShape::Circle => AvatarMask::Ellipse,
            AvatarShape::Rounded => AvatarMask::Rounded {
                radius: self.rect_radius(width, height),
            },
        }
    }

    pub fn packed_state(self, single_corner_radius: bool) -> u8 {
        ((self.value & 0x1f) as u8) | if single_corner_radius { 0x20 } else { 0 }
    }

    pub fn online_badge_position(self, photo_size: f64, badge_size: f64, stroke: f64) -> Point {
        let radius = f64::from(self.value) / f64::from(self.maximum) * photo_size / 2.0;
        let edge = photo_size - radius * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
        let max_position = if stroke > 0.0 {
            photo_size
                - badge_size / 2.0
                - (badge_size / 2.0 + stroke / 2.0) / std::f64::consts::SQRT_2
        } else {
            photo_size - badge_size
        };
        let position = (edge - badge_size / 2.0).min(max_position);
        Point {
            x: position,
            y: position,
        }
    }

    pub fn online_badge_rect(self, photo_size: i32, badge_size: i32, stroke: i32) -> BadgeRect {
        let position = self.online_badge_position(
            f64::from(photo_size),
            f64::from(badge_size),
            f64::from(stroke),
        );
        BadgeRect {
            x: position.x.round() as i32,
            y: position.y.round() as i32,
            size: badge_size,
        }
    }
}

pub const fn should_override_shape(shape: PeerUserpicShape, single_corner_radius: bool) -> bool {
    match shape {
        PeerUserpicShape::Circle | PeerUserpicShape::Auto => true,
        PeerUserpicShape::Monoforum | PeerUserpicShape::Forum => single_corner_radius,
    }
}
