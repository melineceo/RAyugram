use std::{fmt, ops::Range};

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Utf16Range {
    pub offset: usize,
    pub length: usize,
}

impl Utf16Range {
    pub const fn new(offset: usize, length: usize) -> Self {
        Self { offset, length }
    }

    pub const fn empty() -> Self {
        Self::new(0, 0)
    }

    pub fn end(self) -> Option<usize> {
        self.offset.checked_add(self.length)
    }

    pub fn is_empty(self) -> bool {
        self.length == 0
    }

    pub fn contains(self, offset: usize) -> bool {
        self.end()
            .is_some_and(|end| offset >= self.offset && offset < end)
    }

    pub fn contains_range(self, other: Self) -> bool {
        match (self.end(), other.end()) {
            (Some(end), Some(other_end)) => other.offset >= self.offset && other_end <= end,
            _ => false,
        }
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let offset = self.offset.max(other.offset);
        let end = self.end()?.min(other.end()?);
        (end > offset).then(|| Self::new(offset, end - offset))
    }

    pub fn shifted(self, by: isize) -> Option<Self> {
        let offset = if by < 0 {
            self.offset.checked_sub(by.unsigned_abs())?
        } else {
            self.offset.checked_add(by as usize)?
        };
        Some(Self::new(offset, self.length))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OffsetError {
    NegativeOffset,
    NegativeLength,
    RangeOverflow,
    Utf16OutOfBounds { offset: usize, length: usize },
    Utf8OutOfBounds { offset: usize, length: usize },
    Utf16SplitsSurrogatePair { offset: usize },
    Utf8NotCharBoundary { offset: usize },
}

impl fmt::Display for OffsetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeOffset => write!(f, "negative UTF-16 offset"),
            Self::NegativeLength => write!(f, "negative UTF-16 length"),
            Self::RangeOverflow => write!(f, "text range overflows usize"),
            Self::Utf16OutOfBounds { offset, length } => write!(
                f,
                "UTF-16 range {offset}..{} exceeds text length {length}",
                offset.saturating_add(*length)
            ),
            Self::Utf8OutOfBounds { offset, length } => {
                write!(f, "UTF-8 byte offset {offset} exceeds text length {length}")
            }
            Self::Utf16SplitsSurrogatePair { offset } => {
                write!(f, "UTF-16 offset {offset} splits a surrogate pair")
            }
            Self::Utf8NotCharBoundary { offset } => {
                write!(f, "UTF-8 byte offset {offset} is not a char boundary")
            }
        }
    }
}

impl std::error::Error for OffsetError {}

#[derive(Clone, Debug)]
pub struct Utf16Map<'a> {
    text: &'a str,
    utf16_to_utf8: Vec<usize>,
    utf8_to_utf16: Vec<usize>,
}

impl<'a> Utf16Map<'a> {
    pub fn new(text: &'a str) -> Self {
        const INVALID: usize = usize::MAX;

        let utf16_len = utf16_len(text);
        let mut utf16_to_utf8 = vec![INVALID; utf16_len + 1];
        let mut utf8_to_utf16 = vec![INVALID; text.len() + 1];
        utf16_to_utf8[0] = 0;
        utf8_to_utf16[0] = 0;

        let mut utf16_offset = 0;
        for (utf8_offset, ch) in text.char_indices() {
            utf16_to_utf8[utf16_offset] = utf8_offset;
            utf8_to_utf16[utf8_offset] = utf16_offset;

            let next_utf16 = utf16_offset + ch.len_utf16();
            let next_utf8 = utf8_offset + ch.len_utf8();
            utf16_to_utf8[next_utf16] = next_utf8;
            utf8_to_utf16[next_utf8] = next_utf16;
            utf16_offset = next_utf16;
        }

        Self {
            text,
            utf16_to_utf8,
            utf8_to_utf16,
        }
    }

    pub fn text(&self) -> &'a str {
        self.text
    }

    pub fn utf16_len(&self) -> usize {
        self.utf16_to_utf8.len() - 1
    }

    pub fn utf8_len(&self) -> usize {
        self.utf8_to_utf16.len() - 1
    }

    pub fn utf16_to_utf8(&self, offset: usize) -> Result<usize, OffsetError> {
        let Some(&mapped) = self.utf16_to_utf8.get(offset) else {
            return Err(OffsetError::Utf16OutOfBounds {
                offset,
                length: self.utf16_len(),
            });
        };
        if mapped == usize::MAX {
            return Err(OffsetError::Utf16SplitsSurrogatePair { offset });
        }
        Ok(mapped)
    }

    pub fn utf8_to_utf16(&self, offset: usize) -> Result<usize, OffsetError> {
        let Some(&mapped) = self.utf8_to_utf16.get(offset) else {
            return Err(OffsetError::Utf8OutOfBounds {
                offset,
                length: self.utf8_len(),
            });
        };
        if mapped == usize::MAX || !self.text.is_char_boundary(offset) {
            return Err(OffsetError::Utf8NotCharBoundary { offset });
        }
        Ok(mapped)
    }

    pub fn range_to_utf8(&self, range: Utf16Range) -> Result<Range<usize>, OffsetError> {
        let end = range.end().ok_or(OffsetError::RangeOverflow)?;
        if end > self.utf16_len() {
            return Err(OffsetError::Utf16OutOfBounds {
                offset: range.offset,
                length: self.utf16_len(),
            });
        }
        Ok(self.utf16_to_utf8(range.offset)?..self.utf16_to_utf8(end)?)
    }

    pub fn range_from_utf8(&self, range: Range<usize>) -> Result<Utf16Range, OffsetError> {
        if range.start > range.end {
            return Err(OffsetError::RangeOverflow);
        }
        let offset = self.utf8_to_utf16(range.start)?;
        let end = self.utf8_to_utf16(range.end)?;
        Ok(Utf16Range::new(offset, end - offset))
    }

    pub fn slice(&self, range: Utf16Range) -> Result<&'a str, OffsetError> {
        let range = self.range_to_utf8(range)?;
        self.text
            .get(range)
            .ok_or(OffsetError::Utf8NotCharBoundary { offset: 0 })
    }

    pub fn range_from_tl(&self, offset: i32, length: i32) -> Result<Utf16Range, OffsetError> {
        let offset = usize::try_from(offset).map_err(|_| OffsetError::NegativeOffset)?;
        let length = usize::try_from(length).map_err(|_| OffsetError::NegativeLength)?;
        let range = Utf16Range::new(offset, length);
        self.range_to_utf8(range)?;
        Ok(range)
    }
}

pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}
