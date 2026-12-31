#![allow(dead_code)]

use std::{collections::BTreeMap, error::Error, fmt};

use serde::{Deserialize, Serialize};

pub const MAX_DRAFTS_PER_PEER: usize = 1000;
pub const MAX_DRAFT_TEXT_UTF16: usize = 1_000_000;
pub const MAX_TEXT_TAGS: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftKind {
    #[default]
    Local,
    LocalEdit,
    Cloud,
    Scheduled,
    ScheduledEdit,
    WelcomeMessages,
    WelcomeMessagesEdit,
    Shortcut,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DraftKey {
    pub kind: DraftKind,
    pub topic_root_id: i32,
    pub monoforum_peer_id: i64,
    pub shortcut_id: i64,
}

impl DraftKey {
    pub fn local(topic_root_id: i32, monoforum_peer_id: i64) -> Self {
        Self {
            kind: DraftKind::Local,
            topic_root_id,
            monoforum_peer_id,
            shortcut_id: 0,
        }
    }

    pub fn cloud(topic_root_id: i32, monoforum_peer_id: i64) -> Self {
        Self {
            kind: DraftKind::Cloud,
            topic_root_id,
            monoforum_peer_id,
            shortcut_id: 0,
        }
    }

    pub fn is_cloud(&self) -> bool {
        self.kind == DraftKind::Cloud
    }

    pub fn cloud_counterpart(&self) -> Option<Self> {
        (self.kind == DraftKind::Local).then_some(Self {
            kind: DraftKind::Cloud,
            ..*self
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextTagKind {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Spoiler,
    Code,
    Pre,
    CustomEmoji { document_id: i64 },
    Link { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextTag {
    pub offset_utf16: u32,
    pub length_utf16: u32,
    pub kind: TextTagKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextWithTags {
    pub text: String,
    pub tags: Vec<TextTag>,
}

impl TextWithTags {
    pub fn validate(&self) -> Result<(), DraftValidationError> {
        let text_length = self.text.encode_utf16().count();
        if text_length > MAX_DRAFT_TEXT_UTF16 {
            return Err(DraftValidationError::TextTooLong {
                limit: MAX_DRAFT_TEXT_UTF16,
            });
        }
        if self.tags.len() > MAX_TEXT_TAGS {
            return Err(DraftValidationError::TooManyTags {
                limit: MAX_TEXT_TAGS,
            });
        }
        for tag in &self.tags {
            let valid_end = tag
                .offset_utf16
                .checked_add(tag.length_utf16)
                .is_some_and(|end| end as usize <= text_length);
            if !valid_end {
                return Err(DraftValidationError::InvalidTagRange);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyTo {
    pub peer_id: i64,
    pub message_id: i32,
    pub topic_root_id: i32,
    pub monoforum_peer_id: i64,
}

impl ReplyTo {
    pub fn is_empty(&self) -> bool {
        self.peer_id == 0 && self.message_id == 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestOptions {
    pub exists: bool,
    pub date: i32,
    pub price_whole: u32,
    pub price_nano: u32,
    pub ton: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCursor {
    pub position: i32,
    pub anchor: i32,
    pub scroll: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPageDraft {
    pub url: String,
    pub force_large_media: bool,
    pub force_small_media: bool,
    pub invert: bool,
    pub manual: bool,
    pub removed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub text: TextWithTags,
    pub reply: ReplyTo,
    pub suggest: SuggestOptions,
    pub cursor: MessageCursor,
    pub webpage: WebPageDraft,
    pub date: i32,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.text.chars().all(char::is_whitespace)
            && self.reply.is_empty()
            && !self.suggest.exists
    }

    pub fn same_content(&self, other: &Self) -> bool {
        self.text == other.text
            && self.reply == other.reply
            && self.suggest == other.suggest
            && self.webpage == other.webpage
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DraftSet {
    drafts: BTreeMap<DraftKey, Draft>,
}

impl DraftSet {
    pub fn get(&self, key: &DraftKey) -> Option<&Draft> {
        self.drafts.get(key)
    }

    pub fn insert(
        &mut self,
        key: DraftKey,
        draft: Draft,
    ) -> Result<Option<Draft>, DraftValidationError> {
        if !self.drafts.contains_key(&key) && self.drafts.len() >= MAX_DRAFTS_PER_PEER {
            return Err(DraftValidationError::TooManyDrafts {
                limit: MAX_DRAFTS_PER_PEER,
            });
        }
        draft.text.validate()?;
        Ok(self.drafts.insert(key, draft))
    }

    pub fn remove(&mut self, key: &DraftKey) -> Option<Draft> {
        self.drafts.remove(key)
    }

    pub fn prune_empty_local(&mut self) {
        self.drafts
            .retain(|key, draft| key.is_cloud() || !draft.is_empty());
    }

    pub fn local_to_persist(&self) -> Vec<(&DraftKey, &Draft)> {
        self.drafts
            .iter()
            .filter(|(key, draft)| {
                if key.is_cloud() || draft.is_empty() {
                    return false;
                }
                let matches_cloud = key
                    .cloud_counterpart()
                    .and_then(|cloud| self.drafts.get(&cloud))
                    .is_some_and(|cloud| draft.same_content(cloud));
                !matches_cloud
            })
            .collect()
    }

    pub fn validate(&self) -> Result<(), DraftValidationError> {
        if self.drafts.len() > MAX_DRAFTS_PER_PEER {
            return Err(DraftValidationError::TooManyDrafts {
                limit: MAX_DRAFTS_PER_PEER,
            });
        }
        for draft in self.drafts.values() {
            draft.text.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftValidationError {
    TooManyDrafts { limit: usize },
    TextTooLong { limit: usize },
    TooManyTags { limit: usize },
    InvalidTagRange,
}

impl fmt::Display for DraftValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyDrafts { limit } => write!(formatter, "draft count exceeds {limit}"),
            Self::TextTooLong { limit } => {
                write!(formatter, "draft text exceeds {limit} UTF-16 code units")
            }
            Self::TooManyTags { limit } => write!(formatter, "text tag count exceeds {limit}"),
            Self::InvalidTagRange => formatter.write_str("text tag exceeds the UTF-16 text range"),
        }
    }
}

impl Error for DraftValidationError {}
