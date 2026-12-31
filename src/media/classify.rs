use std::time::Duration;

use grammers_client::media::{Document, Media, Photo, Sticker};
use grammers_tl_types as tl;

use crate::media::{
    model::{
        AnimationFormat, AnimationMetadata, AudioKind, AudioMetadata, CommonMetadata, Dimensions,
        DocumentMetadata, MediaMetadata, PhotoMetadata, PollMetadata, StickerFormat,
        StickerMetadata, StickerSetType, VideoMetadata,
    },
    ttl::Ttl,
    waveform::Waveform,
};

const MAX_STICKER_BYTES: i64 = 2 * 1024 * 1024;
const MAX_STICKER_SIDE: u64 = 2560;
const MAX_VIDEO_PRELOAD_PREFIX: i32 = 6 * 1024 * 1024;

pub fn classify(media: &Media) -> Option<MediaMetadata> {
    match media {
        Media::Photo(photo) => classify_photo(photo),
        Media::Document(document) => classify_document(document),
        Media::Sticker(sticker) => classify_sticker(sticker),
        Media::Poll(poll) => Some(MediaMetadata::Poll(PollMetadata { id: poll.raw.id })),
        _ => None,
    }
}

pub fn classify_photo(photo: &Photo) -> Option<MediaMetadata> {
    let raw = photo.raw.photo.as_ref()?;
    let (id, dimensions, size_bytes, has_video_sizes) = match raw {
        tl::enums::Photo::Empty(photo) => (photo.id, None, None, false),
        tl::enums::Photo::Photo(photo) => (
            photo.id,
            photo_dimensions(photo),
            photo_size_bytes(photo),
            photo
                .video_sizes
                .as_ref()
                .is_some_and(|sizes| !sizes.is_empty()),
        ),
    };
    let video = photo
        .raw
        .video
        .as_ref()
        .and_then(|document| match document {
            tl::enums::Document::Document(document) => Some(document),
            tl::enums::Document::Empty(_) => None,
        });
    let duration = video.and_then(|document| {
        document
            .attributes
            .iter()
            .find_map(|attribute| match attribute {
                tl::enums::DocumentAttribute::Video(video) => duration_seconds(video.duration),
                _ => None,
            })
    });
    Some(MediaMetadata::Photo(PhotoMetadata {
        common: CommonMetadata {
            id,
            size_bytes,
            spoiler: photo.raw.spoiler,
            ttl: Ttl::from_seconds(photo.raw.ttl_seconds),
            round: false,
            duration,
            waveform: None,
            dimensions,
        },
        live_photo: photo.raw.live_photo,
        has_video: has_video_sizes || video.is_some(),
    }))
}

pub fn classify_sticker(sticker: &Sticker) -> Option<MediaMetadata> {
    classify_document(&sticker.document)
}

pub fn classify_document(document: &Document) -> Option<MediaMetadata> {
    let media = &document.raw;
    let raw = match media.document.as_ref()? {
        tl::enums::Document::Document(document) => document,
        tl::enums::Document::Empty(_) => return None,
    };
    let mime = raw.mime_type.to_ascii_lowercase();
    let file_name = raw.attributes.iter().find_map(|attribute| match attribute {
        tl::enums::DocumentAttribute::Filename(filename) => Some(filename.file_name.clone()),
        _ => None,
    });
    let mut common = CommonMetadata {
        id: raw.id,
        size_bytes: u64::try_from(raw.size).ok(),
        spoiler: media.spoiler,
        ttl: Ttl::from_seconds(media.ttl_seconds),
        round: media.round,
        duration: None,
        waveform: None,
        dimensions: None,
    };
    let mut animated = false;
    let mut video = None;
    let mut audio = None;
    let mut sticker = None;
    let mut custom_emoji = None;
    for attribute in &raw.attributes {
        match attribute {
            tl::enums::DocumentAttribute::Animated => animated = true,
            tl::enums::DocumentAttribute::ImageSize(size) => {
                common.dimensions = Dimensions::new(size.w, size.h);
            }
            tl::enums::DocumentAttribute::Video(value) => {
                common.dimensions = Dimensions::new(value.w, value.h);
                common.duration = duration_seconds(value.duration);
                common.round |= value.round_message;
                video = Some(value);
            }
            tl::enums::DocumentAttribute::Audio(value) => {
                common.duration = u64::try_from(value.duration).ok().map(Duration::from_secs);
                common.waveform = value
                    .waveform
                    .as_deref()
                    .map(Waveform::decode)
                    .filter(|waveform| !waveform.is_empty());
                audio = Some(value);
            }
            tl::enums::DocumentAttribute::Sticker(value) => sticker = Some(value),
            tl::enums::DocumentAttribute::CustomEmoji(value) => custom_emoji = Some(value),
            _ => {}
        }
    }

    if sticker.is_some()
        || custom_emoji.is_some()
        || mime == "video/webm"
        || mime == "application/x-tgsticker"
    {
        let format = if mime == "application/x-tgsticker" {
            StickerFormat::Tgs
        } else if mime == "video/webm" || video.is_some() {
            StickerFormat::Webm
        } else {
            StickerFormat::Webp
        };
        if format == StickerFormat::Tgs && common.dimensions.is_none() {
            common.dimensions = Dimensions::from_u32(512, 512);
        } else if format == StickerFormat::Webm && common.dimensions.is_none() {
            common.dimensions = if custom_emoji.is_some() {
                Dimensions::from_u32(100, 100)
            } else {
                document
                    .thumbs()
                    .into_iter()
                    .filter_map(|thumb| thumbnail_dimensions(&thumb))
                    .max_by_key(|size| size.area())
            };
        }
        let valid_dimensions = format == StickerFormat::Tgs
            || common
                .dimensions
                .is_some_and(|size| size.area() <= MAX_STICKER_SIDE.pow(2));
        if raw.size <= MAX_STICKER_BYTES && valid_dimensions {
            let set_type = if custom_emoji.is_some() {
                StickerSetType::CustomEmoji
            } else if sticker.is_some_and(|value| value.mask) {
                StickerSetType::Mask
            } else {
                StickerSetType::Regular
            };
            return Some(MediaMetadata::Sticker(StickerMetadata {
                common,
                format,
                set_type,
                alt: custom_emoji
                    .map(|value| value.alt.clone())
                    .or_else(|| sticker.map(|value| value.alt.clone()))
                    .unwrap_or_default(),
                free: custom_emoji.is_some_and(|value| value.free),
                text_color: custom_emoji.is_some_and(|value| value.text_color),
            }));
        }
    }

    if animated || (mime == "image/gif" && animation_filename_allowed(file_name.as_deref())) {
        return Some(MediaMetadata::Animation(AnimationMetadata {
            common,
            format: match mime.as_str() {
                "image/gif" => AnimationFormat::Gif,
                "video/mp4" => AnimationFormat::Mp4,
                _ => AnimationFormat::Other,
            },
            supports_streaming: video.is_none_or(|video| video.supports_streaming),
        }));
    }

    if let Some(video) = video {
        return Some(MediaMetadata::Video(VideoMetadata {
            common,
            supports_streaming: video.supports_streaming,
            no_sound: video.nosound,
            start_position: video.video_start_ts.and_then(duration_seconds),
            codec: video.video_codec.clone(),
            preload_prefix_bytes: video
                .preload_prefix_size
                .filter(|size| *size > 0 && *size < MAX_VIDEO_PRELOAD_PREFIX)
                .and_then(|size| u32::try_from(size).ok()),
        }));
    }

    if let Some(audio) = audio {
        return Some(MediaMetadata::Audio(AudioMetadata {
            common,
            kind: if audio.voice {
                AudioKind::Voice
            } else {
                AudioKind::Music
            },
            title: audio.title.clone(),
            performer: audio.performer.clone(),
        }));
    }

    if audio_file_without_attribute(&mime, file_name.as_deref()) {
        return Some(MediaMetadata::Audio(AudioMetadata {
            common,
            kind: AudioKind::File,
            title: None,
            performer: None,
        }));
    }

    Some(MediaMetadata::Document(DocumentMetadata {
        common,
        is_image: mime.starts_with("image/"),
        is_svg: mime == "image/svg+xml"
            || file_name
                .as_deref()
                .is_some_and(|name| name.to_ascii_lowercase().ends_with(".svg")),
        mime_type: mime,
        file_name,
    }))
}

fn duration_seconds(seconds: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(seconds).ok()
}

fn animation_filename_allowed(file_name: Option<&str>) -> bool {
    let Some(file_name) = file_name else {
        return true;
    };
    let Some((_, extension)) = file_name.rsplit_once('.') else {
        return false;
    };
    const MEDIA_EXTENSIONS: &[&str] = &[
        "gif", "webp", "png", "jpg", "jpeg", "bmp", "mp4", "mov", "m4v", "webm", "mkv", "avi",
    ];
    MEDIA_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
}

fn audio_file_without_attribute(mime: &str, file_name: Option<&str>) -> bool {
    if !mime.starts_with("audio/") {
        return file_name.is_some_and(|name| name.to_ascii_lowercase().ends_with(".opus"));
    }
    if file_name.is_some_and(|name| {
        let Some((_, extension)) = name.rsplit_once('.') else {
            return true;
        };
        !matches!(
            extension.to_ascii_lowercase().as_str(),
            "mp3" | "wav" | "ogg" | "opus" | "m4a" | "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi"
        )
    }) {
        return false;
    }
    matches!(mime, "audio/x-wav" | "audio/wav" | "audio/mp4")
}

fn photo_dimensions(photo: &tl::types::Photo) -> Option<Dimensions> {
    photo
        .sizes
        .iter()
        .filter_map(|size| match size {
            tl::enums::PhotoSize::Size(size) => Dimensions::new(size.w, size.h),
            tl::enums::PhotoSize::PhotoCachedSize(size) => Dimensions::new(size.w, size.h),
            tl::enums::PhotoSize::Progressive(size) => Dimensions::new(size.w, size.h),
            _ => None,
        })
        .max_by_key(|size| size.area())
}

fn photo_size_bytes(photo: &tl::types::Photo) -> Option<u64> {
    photo
        .sizes
        .iter()
        .filter_map(|size| match size {
            tl::enums::PhotoSize::Size(size) => u64::try_from(size.size).ok(),
            tl::enums::PhotoSize::PhotoCachedSize(size) => Some(size.bytes.len() as u64),
            tl::enums::PhotoSize::PhotoStrippedSize(size) => Some(size.bytes.len() as u64 + 622),
            tl::enums::PhotoSize::Progressive(size) => size
                .sizes
                .iter()
                .filter_map(|size| u64::try_from(*size).ok())
                .max(),
            tl::enums::PhotoSize::PhotoPathSize(size) => Some(size.bytes.len() as u64),
            tl::enums::PhotoSize::Empty(_) => None,
        })
        .max()
}

fn thumbnail_dimensions(thumbnail: &grammers_client::media::PhotoSize) -> Option<Dimensions> {
    match thumbnail {
        grammers_client::media::PhotoSize::Size(size) => Dimensions::new(size.width, size.height),
        grammers_client::media::PhotoSize::Cached(size) => Dimensions::new(size.width, size.height),
        grammers_client::media::PhotoSize::Progressive(size) => {
            Dimensions::new(size.width, size.height)
        }
        _ => None,
    }
}
