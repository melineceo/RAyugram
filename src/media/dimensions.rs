#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

impl Dimensions {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        Self::from_u32(u32::try_from(width).ok()?, u32::try_from(height).ok()?)
    }

    pub fn from_u32(width: u32, height: u32) -> Option<Self> {
        (width > 0 && height > 0).then_some(Self { width, height })
    }

    pub fn area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    pub fn max_side(self) -> u32 {
        self.width.max(self.height)
    }
}
