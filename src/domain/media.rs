use std::time::Duration;

use super::ids::{MediaKey, MediaVariant, MessageKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Photo,
    Document,
    Gif,
    Video,
    Sticker,
    Audio,
    Voice,
    VideoNote,
    Contact,
    Poll,
    Geo,
    Venue,
    Dice,
    WebPage,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaRecord {
    pub message: MessageKey,
    pub media_id: i64,
    pub kind: MediaKind,
    pub file_unique_id: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub size: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<Duration>,
    pub round: bool,
    pub supports_streaming: bool,
}

impl MediaRecord {
    pub fn new(message: MessageKey, media_id: i64, kind: MediaKind) -> Self {
        Self {
            message,
            media_id,
            kind,
            file_unique_id: None,
            file_name: None,
            mime_type: None,
            size: None,
            width: None,
            height: None,
            duration: None,
            round: false,
            supports_streaming: false,
        }
    }

    pub fn key(&self, variant: MediaVariant) -> MediaKey {
        MediaKey::new(self.message, self.media_id, variant)
    }
}
