use std::{
    fmt,
    ops::{BitOr, BitOrAssign},
};

use serde::{Deserialize, Serialize};

use crate::text::offsets::{OffsetError, Utf16Map, Utf16Range};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FormattedDateFlags(u8);

impl FormattedDateFlags {
    pub const RELATIVE: Self = Self(0x01);
    pub const SHORT_TIME: Self = Self(0x02);
    pub const LONG_TIME: Self = Self(0x04);
    pub const SHORT_DATE: Self = Self(0x08);
    pub const LONG_DATE: Self = Self(0x10);
    pub const DAY_OF_WEEK: Self = Self(0x20);

    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for FormattedDateFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for FormattedDateFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MentionData {
    pub self_id: i64,
    pub user_id: i64,
    pub access_hash: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityKind {
    Mention,
    Hashtag,
    BotCommand,
    Url,
    Email,
    Bold,
    Heading(u8),
    Italic,
    Code,
    Pre {
        language: String,
    },
    TextUrl {
        url: String,
    },
    MentionName(MentionData),
    Phone,
    Cashtag,
    Underline,
    Strike,
    BankCard,
    Spoiler,
    CustomEmoji {
        document_id: i64,
    },
    Blockquote {
        collapsed: bool,
    },
    FormattedDate {
        date: i32,
        flags: FormattedDateFlags,
    },
    TonAddress,
}

impl EntityKind {
    pub fn is_link(&self) -> bool {
        matches!(
            self,
            Self::Mention
                | Self::Hashtag
                | Self::BotCommand
                | Self::Url
                | Self::Email
                | Self::TextUrl { .. }
                | Self::MentionName(_)
                | Self::Phone
                | Self::Cashtag
                | Self::BankCard
                | Self::TonAddress
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Entity {
    pub kind: EntityKind,
    pub range: Utf16Range,
    pub local: bool,
}

impl Entity {
    pub fn new(kind: EntityKind, range: Utf16Range) -> Self {
        Self {
            kind,
            range,
            local: false,
        }
    }

    pub fn local(mut self) -> Self {
        self.local = true;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextWithEntities {
    pub text: String,
    pub entities: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntityError {
    Offset(OffsetError),
    EntityOutsideText { index: usize },
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offset(error) => error.fmt(f),
            Self::EntityOutsideText { index } => {
                write!(f, "entity at index {index} lies outside message text")
            }
        }
    }
}

impl std::error::Error for EntityError {}

impl From<OffsetError> for EntityError {
    fn from(value: OffsetError) -> Self {
        Self::Offset(value)
    }
}

impl TextWithEntities {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            entities: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn validate(&self) -> Result<(), EntityError> {
        let map = Utf16Map::new(&self.text);
        for (index, entity) in self.entities.iter().enumerate() {
            if entity.range.is_empty() {
                return Err(EntityError::EntityOutsideText { index });
            }
            map.range_to_utf8(entity.range)
                .map_err(|_| EntityError::EntityOutsideText { index })?;
        }
        Ok(())
    }

    pub fn slice(&self, selection: Utf16Range) -> Result<Self, EntityError> {
        self.validate()?;
        let map = Utf16Map::new(&self.text);
        let text = map.slice(selection)?.to_owned();
        let mut entities = Vec::new();
        for entity in &self.entities {
            if let Some(intersection) = entity.range.intersection(selection) {
                entities.push(Entity {
                    kind: entity.kind.clone(),
                    range: Utf16Range::new(
                        intersection.offset - selection.offset,
                        intersection.length,
                    ),
                    local: entity.local,
                });
            }
        }
        Ok(Self { text, entities })
    }

    pub fn append(&mut self, other: &Self) -> Result<(), EntityError> {
        let shift = super::offsets::utf16_len(&self.text);
        let mut entities = Vec::with_capacity(other.entities.len());
        for entity in &other.entities {
            let offset = entity
                .range
                .offset
                .checked_add(shift)
                .ok_or(OffsetError::RangeOverflow)?;
            entities.push(Entity {
                kind: entity.kind.clone(),
                range: Utf16Range::new(offset, entity.range.length),
                local: entity.local,
            });
        }
        self.text.push_str(&other.text);
        self.entities.extend(entities);
        Ok(())
    }
}
