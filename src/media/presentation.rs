use grammers_client::media::{Document, Geo, Media, Photo, PhotoSize, Sticker};
use grammers_tl_types as tl;

#[path = "geo.rs"]
pub mod geo;

use geo::{GeoPoint, GeoPreview};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPresentationKind {
    Photo,
    Video,
    Animation,
    Sticker,
    Audio,
    Document,
    Geo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaPresentation {
    pub kind: MediaPresentationKind,
    pub id: i64,
    pub width: u32,
    pub height: u32,
    pub round: bool,
    pub spoiler: bool,
    pub ttl_seconds: Option<i32>,
    pub thumbnail_only: bool,
    pub duration: Option<f64>,
    pub file_name: Option<String>,
    pub file_size: Option<u64>,
    pub mime_type: Option<String>,
    pub geo: Option<GeoPreview>,
}

pub fn present(media: &Media) -> Option<MediaPresentation> {
    match media {
        Media::Photo(photo) => present_photo(photo),
        Media::Document(document) => present_document(document),
        Media::Sticker(sticker) => present_sticker(sticker),
        Media::Geo(geo) => present_geo(geo, None, None),
        Media::Venue(venue) => present_geo(
            venue.geo.as_ref()?,
            Some(venue.raw_venue.title.clone()),
            Some(venue.raw_venue.address.clone()),
        ),
        _ => None,
    }
}

pub fn format_file_size(bytes: u64) -> String {
    const KILOBYTE: u64 = 1024;
    const MEGABYTE: u64 = 1024 * KILOBYTE;

    let (divisor, suffix) = if bytes >= MEGABYTE {
        (MEGABYTE, "MB")
    } else if bytes >= KILOBYTE {
        (KILOBYTE, "KB")
    } else {
        return format!("{bytes} B");
    };
    let whole = bytes / divisor;
    let tenths = (bytes % divisor) * 10 / divisor;
    format!("{whole}.{tenths} {suffix}")
}

fn present_geo(
    geo: &Geo,
    title: Option<String>,
    address: Option<String>,
) -> Option<MediaPresentation> {
    let point = GeoPoint::from_raw(&geo.raw)?;
    Some(MediaPresentation {
        kind: MediaPresentationKind::Geo,
        id: point.preview_id(),
        width: geo::MAP_WIDTH as u32,
        height: geo::MAP_HEIGHT as u32,
        round: false,
        spoiler: false,
        ttl_seconds: None,
        thumbnail_only: true,
        duration: None,
        file_name: None,
        file_size: None,
        mime_type: None,
        geo: Some(GeoPreview::new(point, title, address)),
    })
}

fn present_photo(photo: &Photo) -> Option<MediaPresentation> {
    let raw = photo.raw.photo.as_ref()?;
    let (id, file_size) = match raw {
        tl::enums::Photo::Empty(photo) => (photo.id, None),
        tl::enums::Photo::Photo(photo) => (photo.id, photo_file_size(photo)),
    };
    let (width, height) = preferred_dimensions(photo.thumbs()).unwrap_or_default();
    let duration = photo.raw.video.as_ref().and_then(|document| {
        let tl::enums::Document::Document(document) = document else {
            return None;
        };
        document
            .attributes
            .iter()
            .find_map(|attribute| match attribute {
                tl::enums::DocumentAttribute::Video(video) => Some(video.duration),
                _ => None,
            })
    });
    Some(MediaPresentation {
        kind: MediaPresentationKind::Photo,
        id,
        width,
        height,
        round: false,
        spoiler: photo.raw.spoiler,
        ttl_seconds: photo.raw.ttl_seconds,
        thumbnail_only: false,
        duration,
        file_name: None,
        file_size,
        mime_type: None,
        geo: None,
    })
}

fn present_sticker(sticker: &Sticker) -> Option<MediaPresentation> {
    let mut presentation = present_document(&sticker.document)?;
    presentation.kind = MediaPresentationKind::Sticker;
    presentation.thumbnail_only = presentation
        .mime_type
        .as_deref()
        .is_none_or(|mime| !mime.eq_ignore_ascii_case("image/webp"));
    Some(presentation)
}

fn present_document(document: &Document) -> Option<MediaPresentation> {
    let tl::enums::Document::Document(raw) = document.raw.document.as_ref()? else {
        return None;
    };
    let mime_type = raw.mime_type.clone();
    let mime = mime_type.to_ascii_lowercase();
    let file_name = raw.attributes.iter().find_map(|attribute| match attribute {
        tl::enums::DocumentAttribute::Filename(filename) => Some(filename.file_name.clone()),
        _ => None,
    });
    let mut animated = false;
    let mut has_video = false;
    let mut has_audio = false;
    let mut round = document.raw.round;
    let mut duration = None;
    let mut dimensions = None;
    for attribute in &raw.attributes {
        match attribute {
            tl::enums::DocumentAttribute::Animated => animated = true,
            tl::enums::DocumentAttribute::Video(video) => {
                has_video = true;
                round |= video.round_message;
                duration = Some(video.duration);
                dimensions = valid_dimensions(video.w, video.h).or(dimensions);
            }
            tl::enums::DocumentAttribute::Audio(audio) => {
                has_audio = true;
                duration = Some(f64::from(audio.duration));
            }
            tl::enums::DocumentAttribute::ImageSize(image) => {
                dimensions = valid_dimensions(image.w, image.h).or(dimensions);
            }
            _ => {}
        }
    }
    let (kind, thumbnail_only) = if mime == "image/gif" {
        (MediaPresentationKind::Animation, false)
    } else if animated && mime.starts_with("video/") {
        (MediaPresentationKind::Animation, true)
    } else if has_video || mime.starts_with("video/") {
        (MediaPresentationKind::Video, true)
    } else if has_audio || mime.starts_with("audio/") {
        (MediaPresentationKind::Audio, true)
    } else {
        (MediaPresentationKind::Document, true)
    };
    let (width, height) = dimensions
        .or_else(|| preferred_dimensions(document.thumbs()))
        .unwrap_or_default();
    Some(MediaPresentation {
        kind,
        id: raw.id,
        width,
        height,
        round,
        spoiler: document.raw.spoiler,
        ttl_seconds: document.raw.ttl_seconds,
        thumbnail_only,
        duration,
        file_name,
        file_size: u64::try_from(raw.size).ok(),
        mime_type: Some(mime_type),
        geo: None,
    })
}

fn preferred_dimensions(sizes: Vec<PhotoSize>) -> Option<(u32, u32)> {
    sizes
        .iter()
        .filter_map(|size| match size {
            PhotoSize::Size(size) => valid_dimensions(size.width, size.height),
            PhotoSize::Cached(size) => valid_dimensions(size.width, size.height),
            PhotoSize::Progressive(size) => valid_dimensions(size.width, size.height),
            _ => None,
        })
        .max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
}

fn valid_dimensions(width: i32, height: i32) -> Option<(u32, u32)> {
    let width = u32::try_from(width).ok()?;
    let height = u32::try_from(height).ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

fn photo_file_size(photo: &tl::types::Photo) -> Option<u64> {
    photo
        .sizes
        .iter()
        .filter_map(|size| match size {
            tl::enums::PhotoSize::Size(size) => u64::try_from(size.size).ok(),
            tl::enums::PhotoSize::PhotoCachedSize(size) => u64::try_from(size.bytes.len()).ok(),
            tl::enums::PhotoSize::PhotoStrippedSize(size) => u64::try_from(size.bytes.len())
                .ok()
                .map(|size| size.saturating_add(622)),
            tl::enums::PhotoSize::Progressive(size) => size
                .sizes
                .iter()
                .filter_map(|size| u64::try_from(*size).ok())
                .max(),
            tl::enums::PhotoSize::PhotoPathSize(size) => u64::try_from(size.bytes.len()).ok(),
            tl::enums::PhotoSize::Empty(_) => None,
        })
        .max()
}
