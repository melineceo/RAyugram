use std::time::Duration;

use crate::media::{ttl::Ttl, waveform::Waveform};

pub use super::dimensions::Dimensions;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommonMetadata {
    pub id: i64,
    pub size_bytes: Option<u64>,
    pub spoiler: bool,
    pub ttl: Option<Ttl>,
    pub round: bool,
    pub duration: Option<Duration>,
    pub waveform: Option<Waveform>,
    pub dimensions: Option<Dimensions>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoMetadata {
    pub common: CommonMetadata,
    pub live_photo: bool,
    pub has_video: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoMetadata {
    pub common: CommonMetadata,
    pub supports_streaming: bool,
    pub no_sound: bool,
    pub start_position: Option<Duration>,
    pub codec: Option<String>,
    pub preload_prefix_bytes: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationFormat {
    Gif,
    Mp4,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationMetadata {
    pub common: CommonMetadata,
    pub format: AnimationFormat,
    pub supports_streaming: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerFormat {
    Webp,
    Tgs,
    Webm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerSetType {
    Regular,
    Mask,
    CustomEmoji,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickerMetadata {
    pub common: CommonMetadata,
    pub format: StickerFormat,
    pub set_type: StickerSetType,
    pub alt: String,
    pub free: bool,
    pub text_color: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    Voice,
    Music,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioMetadata {
    pub common: CommonMetadata,
    pub kind: AudioKind,
    pub title: Option<String>,
    pub performer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentMetadata {
    pub common: CommonMetadata,
    pub mime_type: String,
    pub file_name: Option<String>,
    pub is_image: bool,
    pub is_svg: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollMetadata {
    pub id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaMetadata {
    Photo(PhotoMetadata),
    Video(VideoMetadata),
    Animation(AnimationMetadata),
    Sticker(StickerMetadata),
    Audio(AudioMetadata),
    Document(DocumentMetadata),
    Poll(PollMetadata),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaType {
    Photo,
    Video,
    VideoNote,
    Animation,
    Sticker,
    Audio,
    Document,
    Poll,
}

impl MediaMetadata {
    pub fn common(&self) -> Option<&CommonMetadata> {
        match self {
            Self::Photo(media) => Some(&media.common),
            Self::Video(media) => Some(&media.common),
            Self::Animation(media) => Some(&media.common),
            Self::Sticker(media) => Some(&media.common),
            Self::Audio(media) => Some(&media.common),
            Self::Document(media) => Some(&media.common),
            Self::Poll(_) => None,
        }
    }

    pub fn id(&self) -> i64 {
        match self {
            Self::Poll(media) => media.id,
            _ => self.common().map_or(0, |common| common.id),
        }
    }

    pub fn media_type(&self) -> MediaType {
        match self {
            Self::Photo(_) => MediaType::Photo,
            Self::Video(media) if media.common.round => MediaType::VideoNote,
            Self::Video(_) => MediaType::Video,
            Self::Animation(_) => MediaType::Animation,
            Self::Sticker(_) => MediaType::Sticker,
            Self::Audio(_) => MediaType::Audio,
            Self::Document(_) => MediaType::Document,
            Self::Poll(_) => MediaType::Poll,
        }
    }
}
