use std::fmt;

use grammers_tl_types as tl;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextContent {
    pub text: String,
    pub entities: Vec<tl::enums::MessageEntity>,
}

impl TextContent {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            entities: Vec::new(),
        }
    }

    pub fn utf16_len(&self) -> usize {
        utf16_len(&self.text)
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_entities(&self.text, &self.entities)
    }

    pub fn is_blank(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebPageDraft {
    pub url: String,
    pub force_large_media: bool,
    pub force_small_media: bool,
    pub invert: bool,
    pub manual: bool,
    pub removed: bool,
    pub preview_changed: bool,
}

impl WebPageDraft {
    pub fn has_explicit_media(&self) -> bool {
        !self.removed && !self.url.is_empty()
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.force_large_media && self.force_small_media {
            return Err(ValidationError::ConflictingWebPageSize);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageContent {
    pub text: TextContent,
    pub media: Option<tl::enums::InputMedia>,
    pub webpage: WebPageDraft,
    pub rich_message: Option<tl::enums::InputRichMessage>,
    pub reply_markup: Option<tl::enums::ReplyMarkup>,
}

impl MessageContent {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.text.validate()?;
        self.webpage.validate()?;
        if self.media.is_some() && self.webpage.has_explicit_media() {
            return Err(ValidationError::MediaAndWebPage);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quote {
    pub text: TextContent,
    pub offset: i32,
    pub rich: Option<Vec<tl::enums::RichText>>,
}

impl Quote {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.text.validate()?;
        if self.offset < 0 || !is_utf16_boundary(&self.text.text, self.offset as usize) {
            return Err(ValidationError::InvalidQuoteOffset);
        }
        if self.text.text.is_empty() && self.offset != 0 {
            return Err(ValidationError::InvalidQuoteOffset);
        }
        if self.text.text.is_empty() && !self.text.entities.is_empty() {
            return Err(ValidationError::QuoteEntitiesWithoutText);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageReply {
    pub message_id: Option<i32>,
    pub topic_root_id: Option<i32>,
    pub reply_to_peer: Option<tl::enums::InputPeer>,
    pub quote: Option<Quote>,
    pub monoforum_peer: Option<tl::enums::InputPeer>,
    pub todo_item_id: Option<i32>,
    pub poll_option: Option<Vec<u8>>,
}

impl MessageReply {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.message_id.is_none() && self.topic_root_id.is_none() {
            return Err(ValidationError::EmptyReplyTarget);
        }
        if self.message_id.is_some_and(|id| id <= 0)
            || self.topic_root_id.is_some_and(|id| id <= 0)
            || self.todo_item_id.is_some_and(|id| id <= 0)
        {
            return Err(ValidationError::InvalidReplyId);
        }
        if let Some(quote) = &self.quote {
            quote.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReplyTarget {
    Message(MessageReply),
    Story {
        peer: tl::enums::InputPeer,
        story_id: i32,
    },
    MonoForum {
        peer: tl::enums::InputPeer,
    },
    EphemeralMessage {
        message_id: i32,
    },
}

impl ReplyTarget {
    pub fn message(message_id: i32) -> Self {
        Self::Message(MessageReply {
            message_id: Some(message_id),
            ..Default::default()
        })
    }

    pub fn topic(topic_root_id: i32) -> Self {
        Self::Message(MessageReply {
            topic_root_id: Some(topic_root_id),
            ..Default::default()
        })
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        match self {
            Self::Message(reply) => reply.validate(),
            Self::Story { story_id, .. } if *story_id <= 0 => Err(ValidationError::InvalidReplyId),
            Self::EphemeralMessage { message_id } if *message_id <= 0 => {
                Err(ValidationError::InvalidReplyId)
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendOptions {
    pub price: u64,
    pub send_as: Option<tl::enums::InputPeer>,
    pub scheduled: Option<i32>,
    pub schedule_repeat_period: Option<i32>,
    pub quick_reply_shortcut: Option<tl::enums::InputQuickReplyShortcut>,
    pub effect_id: Option<i64>,
    pub stake_seed_hash: Option<Vec<u8>>,
    pub stake_nanoton: i64,
    pub allow_paid_stars: Option<i64>,
    pub silent: bool,
    pub handle_support_switch: bool,
    pub invert_caption: bool,
    pub hide_via_bot: bool,
    pub media_spoiler: bool,
    pub welcome_template: bool,
    pub ttl_seconds: Option<i32>,
    pub suggested_post: Option<tl::enums::SuggestedPost>,
    pub background: bool,
    pub clear_draft: bool,
    pub noforwards: bool,
    pub update_stickersets_order: bool,
    pub allow_paid_floodskip: bool,
}

impl SendOptions {
    pub fn is_scheduled(&self) -> bool {
        self.scheduled.is_some()
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schedule_repeat_period.is_some() && self.scheduled.is_none() {
            return Err(ValidationError::ScheduleRepeatWithoutDate);
        }
        if self
            .schedule_repeat_period
            .is_some_and(|period| period <= 0)
        {
            return Err(ValidationError::InvalidScheduleRepeatPeriod);
        }
        if self.ttl_seconds.is_some_and(|seconds| seconds <= 0) {
            return Err(ValidationError::InvalidTtl);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComposerMode {
    #[default]
    Normal,
    Scheduled,
    Edit {
        message_id: i32,
    },
    ScheduledEdit {
        message_id: i32,
    },
}

impl ComposerMode {
    pub fn is_editing(self) -> bool {
        matches!(self, Self::Edit { .. } | Self::ScheduledEdit { .. })
    }

    pub fn is_scheduled(self) -> bool {
        matches!(self, Self::Scheduled | Self::ScheduledEdit { .. })
    }

    pub fn edit_message_id(self) -> Option<i32> {
        match self {
            Self::Edit { message_id } | Self::ScheduledEdit { message_id } => Some(message_id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageCursor {
    pub position: usize,
    pub anchor: usize,
    pub scroll: Option<i32>,
}

impl MessageCursor {
    pub fn validate(self, text: &str) -> Result<(), ValidationError> {
        if !is_utf16_boundary(text, self.position) || !is_utf16_boundary(text, self.anchor) {
            return Err(ValidationError::InvalidCursor);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub date: i64,
    pub mode: ComposerMode,
    pub text: TextContent,
    pub reply: Option<ReplyTarget>,
    pub suggested_post: Option<tl::enums::SuggestedPost>,
    pub cursor: MessageCursor,
    pub webpage: WebPageDraft,
    pub rich_message: Option<tl::enums::InputRichMessage>,
    pub rich_message_summary: TextContent,
    pub effect_id: Option<i64>,
    pub save_request_id: Option<i64>,
}

impl Draft {
    pub fn is_null(&self) -> bool {
        self.rich_message.is_none()
            && self.reply.is_none()
            && self.suggested_post.is_none()
            && self.text.is_blank()
    }

    pub fn cloud_equivalent(&self, other: &Self) -> bool {
        self.text == other.text
            && self.reply == other.reply
            && self.suggested_post == other.suggested_post
            && self.webpage == other.webpage
            && self.rich_message == other.rich_message
            && self.effect_id == other.effect_id
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        self.text.validate()?;
        self.rich_message_summary.validate()?;
        self.webpage.validate()?;
        self.cursor.validate(&self.text.text)?;
        if let Some(reply) = &self.reply {
            reply.validate()?;
        }
        if self.mode.edit_message_id().is_some_and(|id| id <= 0) {
            return Err(ValidationError::InvalidEditId);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    NegativeEntityOffset { index: usize },
    NonPositiveEntityLength { index: usize },
    EntityOutOfBounds { index: usize },
    EntitySplitsSurrogatePair { index: usize },
    ConflictingWebPageSize,
    MediaAndWebPage,
    InvalidQuoteOffset,
    QuoteEntitiesWithoutText,
    EmptyReplyTarget,
    InvalidReplyId,
    ScheduleRepeatWithoutDate,
    InvalidScheduleTime,
    InvalidScheduleRepeatPeriod,
    InvalidTtl,
    InvalidCursor,
    InvalidEditId,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeEntityOffset { index } => {
                write!(f, "Entity {index} has a negative UTF-16 offset")
            }
            Self::NonPositiveEntityLength { index } => {
                write!(f, "Entity {index} has a non-positive UTF-16 length")
            }
            Self::EntityOutOfBounds { index } => {
                write!(f, "Entity {index} exceeds the UTF-16 text length")
            }
            Self::EntitySplitsSurrogatePair { index } => {
                write!(f, "Entity {index} splits a UTF-16 surrogate pair")
            }
            Self::ConflictingWebPageSize => write!(f, "Web page size flags conflict"),
            Self::MediaAndWebPage => {
                write!(f, "Media and explicit web page are mutually exclusive")
            }
            Self::InvalidQuoteOffset => write!(f, "Quote offset is not a UTF-16 boundary"),
            Self::QuoteEntitiesWithoutText => write!(f, "Quote entities require quote text"),
            Self::EmptyReplyTarget => write!(f, "Reply needs a message or topic ID"),
            Self::InvalidReplyId => write!(f, "Reply contains an invalid ID"),
            Self::ScheduleRepeatWithoutDate => write!(f, "Schedule repeat needs a date"),
            Self::InvalidScheduleTime => write!(f, "Schedule time must be in the future"),
            Self::InvalidScheduleRepeatPeriod => {
                write!(f, "Schedule repeat period must be positive")
            }
            Self::InvalidTtl => write!(f, "Media TTL must be positive"),
            Self::InvalidCursor => write!(f, "Cursor is not on a UTF-16 text boundary"),
            Self::InvalidEditId => write!(f, "Edit message ID must be positive"),
        }
    }
}

impl std::error::Error for ValidationError {}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn is_utf16_boundary(text: &str, offset: usize) -> bool {
    let mut current = 0usize;
    if offset == current {
        return true;
    }
    for character in text.chars() {
        current += character.len_utf16();
        if current == offset {
            return true;
        }
        if current > offset {
            return false;
        }
    }
    false
}

pub fn validate_entities(
    text: &str,
    entities: &[tl::enums::MessageEntity],
) -> Result<(), ValidationError> {
    let text_len = utf16_len(text);
    for (index, entity) in entities.iter().enumerate() {
        let offset = entity.offset();
        let length = entity.length();
        if offset < 0 {
            return Err(ValidationError::NegativeEntityOffset { index });
        }
        if length <= 0 {
            return Err(ValidationError::NonPositiveEntityLength { index });
        }
        let Ok(end) = usize::try_from(offset as i64 + i64::from(length)) else {
            return Err(ValidationError::EntityOutOfBounds { index });
        };
        let start = offset as usize;
        if start > text_len || end > text_len {
            return Err(ValidationError::EntityOutOfBounds { index });
        }
        if !is_utf16_boundary(text, start) || !is_utf16_boundary(text, end) {
            return Err(ValidationError::EntitySplitsSurrogatePair { index });
        }
    }
    Ok(())
}
