#![allow(dead_code)]

use std::{collections::BTreeSet, time::Duration};

use grammers_client::{
    Client,
    media::{Document, Downloadable, Photo, PhotoSize},
};
use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use crate::media::{
    dimensions::Dimensions,
    presentation::geo::{self, GeoPoint},
};

pub const MAX_THUMBNAIL_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_THUMBNAIL_SIDE: u32 = 4096;
pub const MAX_THUMBNAIL_PIXELS: u64 = 16_000_000;
pub const DEFAULT_DOWNLOAD_PART_SIZE: u32 = 128 * 1024;
pub const MAX_DOWNLOAD_PART_SIZE: u32 = 512 * 1024;
pub const MAX_RANGE_READ_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_FILE_SIZE_BYTES: u64 = 8000 * 512 * 1024;
pub const MAX_POLL_VOTE_OPTIONS: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct InlineThumbnail {
    pub bytes: Vec<u8>,
    pub format: InlineThumbnailFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineThumbnailFormat {
    Jpeg,
    Svg,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoThumbnail {
    location: tl::enums::InputFileLocation,
    dc_id: i32,
    size_bytes: u64,
    pub start_position: Option<Duration>,
}

impl VideoThumbnail {
    fn new(document: &tl::types::Document, size: &tl::types::VideoSize) -> Option<Self> {
        let size_bytes = u64::try_from(size.size).ok()?;
        (size_bytes > 0).then_some(Self {
            location: tl::types::InputDocumentFileLocation {
                id: document.id,
                access_hash: document.access_hash,
                file_reference: document.file_reference.clone(),
                thumb_size: size.r#type.clone(),
            }
            .into(),
            dc_id: document.dc_id,
            size_bytes,
            start_position: size
                .video_start_ts
                .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()),
        })
    }
}

impl Downloadable for VideoThumbnail {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(self.location.clone())
    }

    fn size(&self) -> Option<usize> {
        usize::try_from(self.size_bytes).ok()
    }

    fn dc_id(&self) -> Option<i32> {
        Some(self.dc_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThumbnailSource {
    Inline(InlineThumbnail),
    Image {
        source: PhotoSize,
        dc_id: Option<i32>,
    },
    Video(VideoThumbnail),
}

impl Downloadable for ThumbnailSource {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        match self {
            Self::Inline(_) => None,
            Self::Image { source, .. } => source.to_raw_input_location(),
            Self::Video(source) => source.to_raw_input_location(),
        }
    }

    fn to_data(&self) -> Option<Vec<u8>> {
        match self {
            Self::Inline(source) => Some(source.bytes.clone()),
            Self::Image { .. } | Self::Video(_) => None,
        }
    }

    fn size(&self) -> Option<usize> {
        match self {
            Self::Inline(source) => Some(source.bytes.len()),
            Self::Image { source, .. } => Some(source.size()),
            Self::Video(source) => Downloadable::size(source),
        }
    }

    fn dc_id(&self) -> Option<i32> {
        match self {
            Self::Inline(_) => None,
            Self::Image { dc_id, .. } => *dc_id,
            Self::Video(source) => source.dc_id(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thumbnail {
    pub source: ThumbnailSource,
    pub dimensions: Option<Dimensions>,
    pub size_bytes: u64,
}

impl Thumbnail {
    fn from_photo_size(source: PhotoSize, dc_id: Option<i32>) -> Option<Self> {
        let dimensions = dimensions(&source);
        let size_bytes = encoded_size(&source)?;
        if !valid_thumbnail(size_bytes, dimensions) {
            return None;
        }
        let source = match source {
            PhotoSize::Empty(_) => return None,
            PhotoSize::Cached(_) | PhotoSize::Stripped(_) | PhotoSize::Path(_) => {
                let format = if matches!(source, PhotoSize::Path(_)) {
                    InlineThumbnailFormat::Svg
                } else {
                    InlineThumbnailFormat::Jpeg
                };
                let bytes = source.to_data()?;
                if bytes.is_empty() || bytes.len() as u64 > MAX_THUMBNAIL_BYTES {
                    return None;
                }
                ThumbnailSource::Inline(InlineThumbnail { bytes, format })
            }
            PhotoSize::Size(_) | PhotoSize::Progressive(_) => {
                ThumbnailSource::Image { source, dc_id }
            }
        };
        Some(Self {
            source,
            dimensions,
            size_bytes,
        })
    }

    pub(super) fn from_video(document: &tl::types::Document, size: &tl::types::VideoSize) -> Option<Self> {
        let dimensions = Dimensions::new(size.w, size.h)?;
        let source = VideoThumbnail::new(document, size)?;
        let size_bytes = source.size_bytes;
        if !valid_thumbnail(size_bytes, Some(dimensions)) {
            return None;
        }
        Some(Self {
            source: ThumbnailSource::Video(source),
            dimensions: Some(dimensions),
            size_bytes,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThumbnailLadder {
    pub inline: Vec<Thumbnail>,
    pub images: Vec<Thumbnail>,
    pub videos: Vec<Thumbnail>,
}

impl ThumbnailLadder {
    pub fn from_photo(photo: &Photo, target_side: u32) -> Self {
        let mut result = Self::default();
        for source in photo.thumbs() {
            let Some(thumbnail) = Thumbnail::from_photo_size(source, photo.dc_id()) else {
                continue;
            };
            if matches!(thumbnail.source, ThumbnailSource::Inline(_)) {
                result.inline.push(thumbnail);
            } else {
                result.images.push(thumbnail);
            }
        }
        result.images = prioritize(result.images, target_side);
        result
    }

    /// Match Data::FindDocumentThumbnail for a profile soundtrack. Only normal
    /// stills have dimensions, including cached JPEGs but not stripped previews.
    pub fn document_cover(document: &Document) -> Option<Thumbnail> {
        document
            .thumbs()
            .into_iter()
            .filter_map(|src| Thumbnail::from_photo_size(src, document.dc_id()))
            .filter(|thumb| thumb.dimensions.is_some())
            .min_by_key(|thumb| std::cmp::Reverse(thumb.dimensions.map(Dimensions::area)))
    }

    pub fn from_document(document: &Document, target_side: u32) -> Self {
        let mut result = Self::default();
        for source in document.thumbs() {
            let Some(thumbnail) = Thumbnail::from_photo_size(source, document.dc_id()) else {
                continue;
            };
            if matches!(thumbnail.source, ThumbnailSource::Inline(_)) {
                result.inline.push(thumbnail);
            } else {
                result.images.push(thumbnail);
            }
        }
        result.images = prioritize(result.images, target_side);
        if let Some(tl::enums::Document::Document(document)) = document.raw.document.as_ref()
            && let Some(sizes) = &document.video_thumbs
        {
            for size in sizes {
                if let tl::enums::VideoSize::Size(size) = size
                    && let Some(thumbnail) = Thumbnail::from_video(document, size)
                {
                    result.videos.push(thumbnail);
                }
            }
        }
        result.videos = prioritize(result.videos, target_side);
        result
    }

    pub fn preferred_image(&self) -> Option<&Thumbnail> {
        self.images.first()
    }

    pub fn preferred_video(&self) -> Option<&Thumbnail> {
        self.videos.first()
    }
}

pub async fn download_thumbnail(
    client: &Client,
    thumbnail: &Thumbnail,
    max_bytes: u64,
) -> Result<Vec<u8>, InvocationError> {
    download_with_limit(client, &thumbnail.source, max_bytes).await
}

pub async fn download_geo_preview(
    client: &Client,
    point: &GeoPoint,
    max_bytes: u64,
) -> Result<Vec<u8>, InvocationError> {
    download_geo_map(client, point, geo::MAP_ZOOM, max_bytes).await
}

pub async fn download_geo_map(
    client: &Client,
    point: &GeoPoint,
    zoom: i32,
    max_bytes: u64,
) -> Result<Vec<u8>, InvocationError> {
    let capacity = usize::try_from(max_bytes).map_err(|_| {
        InvocationError::Dropped("geo preview size limit is not representable on this platform")
    })?;
    if capacity == 0 {
        return Err(InvocationError::Dropped("geo preview size limit reached"));
    }
    let location = tl::types::InputWebFileGeoPointLocation {
        geo_point: tl::types::InputGeoPoint {
            lat: point.latitude(),
            long: point.longitude(),
            accuracy_radius: None,
        }
        .into(),
        access_hash: point.access_hash(),
        w: geo::MAP_WIDTH,
        h: geo::MAP_HEIGHT,
        zoom,
        scale: geo::MAP_SCALE,
    }
    .into();
    let mut dc_id = None;
    let mut expected_size = None;
    let mut bytes = Vec::new();
    for _ in 0..32 {
        let limit = expected_size.map_or(MAX_DOWNLOAD_PART_SIZE as usize, |size: usize| {
            size.saturating_sub(bytes.len())
                .min(MAX_DOWNLOAD_PART_SIZE as usize)
        });
        if limit == 0 {
            break;
        }
        let response = get_web_file(
            client,
            &location,
            i32::try_from(bytes.len())
                .map_err(|_| InvocationError::Dropped("geo preview offset is out of range"))?,
            i32::try_from(limit)
                .map_err(|_| InvocationError::Dropped("geo preview limit is out of range"))?,
            &mut dc_id,
        )
        .await?;
        let size = usize::try_from(response.size)
            .map_err(|_| InvocationError::Dropped("invalid geo preview size"))?;
        if size == 0 || size > capacity || expected_size.is_some_and(|expected| expected != size) {
            return Err(InvocationError::Dropped("invalid geo preview size"));
        }
        expected_size = Some(size);
        if response.bytes.is_empty() || response.bytes.len() > limit {
            return Err(InvocationError::Dropped("invalid geo preview chunk"));
        }
        if bytes.len().saturating_add(response.bytes.len()) > size {
            return Err(InvocationError::Dropped(
                "geo preview exceeds its declared size",
            ));
        }
        let complete = bytes.len() + response.bytes.len() == size;
        let short_chunk = response.bytes.len() < limit;
        bytes.extend_from_slice(&response.bytes);
        if complete {
            return Ok(bytes);
        }
        if short_chunk {
            return Err(InvocationError::Dropped("truncated geo preview"));
        }
    }
    Err(InvocationError::Dropped("geo preview size limit reached"))
}

async fn get_web_file(
    client: &Client,
    location: &tl::enums::InputWebFileLocation,
    offset: i32,
    limit: i32,
    dc_id: &mut Option<i32>,
) -> Result<tl::types::upload::WebFile, InvocationError> {
    let mut copied_auth = false;
    for _ in 0..8 {
        let request = tl::functions::upload::GetWebFile {
            location: location.clone(),
            offset,
            limit,
        };
        let result = match *dc_id {
            Some(dc_id) => client.invoke_in_dc(dc_id, &request).await,
            None => client.invoke(&request).await,
        };
        match result {
            Ok(response) => return Ok(response.into()),
            Err(InvocationError::Rpc(error))
                if matches!(
                    error.name.as_str(),
                    "AUTH_KEY_UNREGISTERED" | "SESSION_REVOKED"
                ) && !copied_auth =>
            {
                let target_dc = dc_id.ok_or_else(|| InvocationError::Rpc(error))?;
                copy_auth_to_dc(client, target_dc).await?;
                copied_auth = true;
            }
            Err(InvocationError::Rpc(error))
                if matches!(error.name.as_str(), "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT") =>
            {
                let Some(seconds) = error.value.map(u64::from).filter(|seconds| *seconds <= 30)
                else {
                    return Err(InvocationError::Rpc(error));
                };
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                continue;
            }
            Err(InvocationError::Rpc(error))
                if error.code == 303 || error.name == "FILE_MIGRATE" =>
            {
                let next_dc = error
                    .value
                    .and_then(|value| i32::try_from(value).ok())
                    .filter(|value| *value > 0);
                let Some(next_dc) = next_dc else {
                    return Err(InvocationError::Rpc(error));
                };
                if *dc_id == Some(next_dc) {
                    return Err(InvocationError::Rpc(error));
                }
                *dc_id = Some(next_dc);
            }
            Err(error) => {
                tracing::warn!("Geo preview request failed: {error:?}");
                return Err(error);
            }
        }
    }
    Err(InvocationError::Dropped("too many geo preview redirects"))
}

async fn copy_auth_to_dc(client: &Client, target_dc_id: i32) -> Result<(), InvocationError> {
    let tl::enums::auth::ExportedAuthorization::Authorization(exported) = client
        .invoke(&tl::functions::auth::ExportAuthorization {
            dc_id: target_dc_id,
        })
        .await?;
    client
        .invoke_in_dc(
            target_dc_id,
            &tl::functions::auth::ImportAuthorization {
                id: exported.id,
                bytes: exported.bytes,
            },
        )
        .await?;
    Ok(())
}

pub async fn download_with_limit<D: Downloadable + Sync>(
    client: &Client,
    media: &D,
    max_bytes: u64,
) -> Result<Vec<u8>, InvocationError> {
    let mut download = FileDownload::new(media, max_bytes)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = download.next(client).await? {
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

enum FileSource {
    Inline(Option<Vec<u8>>),
    Remote {
        location: tl::enums::InputFileLocation,
        dc_id: Option<i32>,
        copied_auth: bool,
    },
}

pub(super) struct FileDownload {
    source: FileSource,
    expected: Option<u64>,
    max_bytes: u64,
    received: u64,
    finished: bool,
}

impl FileDownload {
    pub(super) fn new(media: &impl Downloadable, max_bytes: u64) -> Result<Self, InvocationError> {
        let expected = media.size().map(|size| size as u64);
        if max_bytes == 0 || expected.is_some_and(|size| size == 0 || size > max_bytes) {
            return Err(InvocationError::Dropped("media size limit reached"));
        }
        let source = if let Some(bytes) = media.to_data() {
            FileSource::Inline(Some(bytes))
        } else {
            FileSource::Remote {
                location: media
                    .to_raw_input_location()
                    .ok_or(InvocationError::Dropped("media has no download location"))?,
                dc_id: media.dc_id(),
                copied_auth: false,
            }
        };
        Ok(Self {
            source,
            expected,
            max_bytes,
            received: 0,
            finished: false,
        })
    }

    pub(super) async fn next(
        &mut self,
        client: &Client,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        self.next_inner(client, None).await
    }

    pub(super) async fn next_for_export(
        &mut self,
        client: &Client,
        takeout_id: i64,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        self.next_inner(client, Some(takeout_id)).await
    }

    async fn next_inner(
        &mut self,
        client: &Client,
        takeout: Option<i64>,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        if self.finished {
            return Ok(None);
        }
        let (chunk, reached_eof) = match &mut self.source {
            FileSource::Inline(bytes) => (bytes.take().unwrap_or_default(), true),
            FileSource::Remote {
                location,
                dc_id,
                copied_auth,
            } => {
                // Telegram requires an aligned request, including for the last part.
                let range = Self::next_range(self.received)?;
                let bytes =
                    get_file(client, location.clone(), dc_id, range, copied_auth, takeout).await?;
                let reached_eof = bytes.len() < range.length as usize;
                (bytes, reached_eof)
            }
        };
        self.accept_chunk(chunk.len(), reached_eof)?;
        Ok((!chunk.is_empty()).then_some(chunk))
    }

    fn next_range(offset: u64) -> Result<DownloadRange, InvocationError> {
        DownloadRange::new(offset, DEFAULT_DOWNLOAD_PART_SIZE)
            .ok_or(InvocationError::Dropped("invalid media range"))
    }

    fn accept_chunk(&mut self, len: usize, reached_eof: bool) -> Result<(), InvocationError> {
        self.received += len as u64;
        if self.received > self.max_bytes {
            return Err(InvocationError::Dropped("media size limit reached"));
        }
        if self
            .expected
            .is_some_and(|size| self.received > size || (reached_eof && self.received < size))
        {
            return Err(InvocationError::Dropped(
                "media size changed during download",
            ));
        }
        if self.received == 0 {
            return Err(InvocationError::Dropped("empty media download"));
        }
        self.finished = reached_eof || self.expected == Some(self.received);
        Ok(())
    }

    // export_data_types.cpp RefreshFileReference. A post may have been
    // edited while the archive was downloading. Do not splice its replacement
    // into the partial file, even when both files have exactly the same size.
    pub(super) fn refresh_export(&mut self, media: &impl Downloadable) -> bool {
        use tl::enums::InputFileLocation as Location;
        let FileSource::Remote {
            location, dc_id, ..
        } = &self.source
        else {
            return false;
        };
        if *dc_id != media.dc_id() {
            return false;
        }
        let Some(next) = media.to_raw_input_location() else {
            return false;
        };
        let same = match (location, &next) {
            (Location::InputPhotoFileLocation(old), Location::InputPhotoFileLocation(new)) => {
                old.id == new.id && old.thumb_size == new.thumb_size
            }
            (
                Location::InputDocumentFileLocation(old),
                Location::InputDocumentFileLocation(new),
            ) => old.id == new.id && old.thumb_size == new.thumb_size,
            _ => false,
        };
        same && self.refresh(media).is_ok()
    }

    pub(super) fn refresh(&mut self, media: &impl Downloadable) -> Result<(), InvocationError> {
        if self.expected != media.size().map(|size| size as u64) {
            return Err(InvocationError::Dropped(
                "media size changed during download",
            ));
        }
        let location = media
            .to_raw_input_location()
            .ok_or(InvocationError::Dropped("media has no download location"))?;
        self.source = FileSource::Remote {
            location,
            dc_id: media.dc_id(),
            copied_auth: false,
        };
        Ok(())
    }
}

#[test]
fn downloads_request_full_aligned_parts_and_accept_a_short_final_part() {
    let part = DEFAULT_DOWNLOAD_PART_SIZE as usize;
    let total = (2 * part + 53) as u64;
    let mut download = FileDownload {
        source: FileSource::Inline(None),
        expected: Some(total),
        max_bytes: total,
        received: 0,
        finished: false,
    };
    for len in [part, part, 53] {
        assert!(!download.finished);
        let range = FileDownload::next_range(download.received).unwrap();
        assert_eq!(range.offset, download.received);
        assert_eq!(range.offset % 1024, 0);
        assert_eq!(range.length as usize, part);
        download.accept_chunk(len, len < part).unwrap();
    }
    assert!(download.finished);
    assert_eq!(download.received, total);
}

#[test]
fn profile_cover_prefers_area_and_excludes_placeholders() {
    let sizes = [(96, 96), (320, 320), (640, 120), (16000, 16000)];
    let mut data = tl::types::Document {
        id: 1,
        access_hash: 2,
        file_reference: vec![3],
        date: 0,
        mime_type: "audio/ogg".into(),
        size: 21_079,
        thumbs: Some(
            sizes
                .into_iter()
                .map(|(w, h)| {
                    tl::types::PhotoSize {
                        r#type: "m".to_owned(),
                        w,
                        h,
                        size: w,
                    }
                    .into()
                })
                .collect(),
        ),
        video_thumbs: None,
        dc_id: 5,
        attributes: Vec::new(),
    };
    let doc = from_raw_document(data.clone().into());
    let thumb = ThumbnailLadder::document_cover(&doc).unwrap();
    assert_eq!(thumb.dimensions, Dimensions::new(320, 320));
    assert_eq!(thumb.source.dc_id(), Some(5));
    data.thumbs = Some(vec![
        tl::types::PhotoStrippedSize {
            r#type: "i".into(),
            bytes: vec![1, 2, 3, 4],
        }
        .into(),
    ]);
    assert!(ThumbnailLadder::document_cover(&from_raw_document(data.into())).is_none());
}

#[test]
fn document_thumbnail_keeps_data_center_and_size() {
    let document = from_raw_document(
        tl::types::Document {
            id: 1,
            access_hash: 2,
            file_reference: vec![3],
            date: 0,
            mime_type: "application/x-tgsticker".into(),
            size: 21_079,
            thumbs: Some(vec![
                tl::types::PhotoSize {
                    r#type: "m".into(),
                    w: 128,
                    h: 128,
                    size: 10_083,
                }
                .into(),
            ]),
            video_thumbs: None,
            dc_id: 5,
            attributes: Vec::new(),
        }
        .into(),
    );
    let ladder = ThumbnailLadder::from_document(&document, 128);
    let thumbnail = ladder.preferred_image().unwrap();
    assert_eq!(thumbnail.source.dc_id(), Some(5));
    assert_eq!(thumbnail.source.size(), Some(10_083));
}

pub(super) fn expired_file_reference(error: &InvocationError) -> bool {
    matches!(error, InvocationError::Rpc(error) if error.name.starts_with("FILE_REFERENCE_"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadRange {
    pub offset: u64,
    pub length: u32,
}

impl DownloadRange {
    pub fn new(offset: u64, length: u32) -> Option<Self> {
        if length == 0
            || length > MAX_DOWNLOAD_PART_SIZE
            || offset.checked_add(u64::from(length)).is_none()
            || offset > i64::MAX as u64
        {
            return None;
        }
        Some(Self { offset, length })
    }

    pub fn end(self) -> u64 {
        self.offset + u64::from(self.length)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeDownloadPlan {
    total_size: u64,
    next_offset: u64,
    end_offset: u64,
    part_size: u32,
}

impl RangeDownloadPlan {
    pub fn new(total_size: u64) -> Option<Self> {
        Self::between(total_size, 0, total_size)
    }

    pub fn prefix(total_size: u64, max_bytes: u64) -> Option<Self> {
        let end = max_bytes.min(MAX_RANGE_READ_BYTES).min(total_size);
        Self::between(total_size, 0, end)
    }

    pub fn range(total_size: u64, offset: u64, length: u64) -> Option<Self> {
        if offset >= total_size || length == 0 {
            return None;
        }
        let length = length.min(MAX_RANGE_READ_BYTES);
        let end = offset.checked_add(length)?.min(total_size);
        Self::between(total_size, offset, end)
    }

    pub fn between(total_size: u64, start: u64, end: u64) -> Option<Self> {
        if total_size == 0 || total_size > MAX_FILE_SIZE_BYTES || start >= end || end > total_size {
            return None;
        }
        Some(Self {
            total_size,
            next_offset: start,
            end_offset: end,
            part_size: DEFAULT_DOWNLOAD_PART_SIZE,
        })
    }

    pub fn total_size(&self) -> u64 {
        self.total_size
    }

    pub fn remaining(&self) -> u64 {
        self.end_offset.saturating_sub(self.next_offset)
    }
}

impl Iterator for RangeDownloadPlan {
    type Item = DownloadRange;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next_offset >= self.end_offset {
            return None;
        }
        let length = self.remaining().min(u64::from(self.part_size)) as u32;
        let range = DownloadRange::new(self.next_offset, length)?;
        self.next_offset = range.end();
        Some(range)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let parts = self.remaining().div_ceil(u64::from(self.part_size));
        let parts = usize::try_from(parts).unwrap_or(usize::MAX);
        (parts, Some(parts))
    }
}

pub async fn fetch_file_range(
    client: &Client,
    location: tl::enums::InputFileLocation,
    dc_id: Option<i32>,
    range: DownloadRange,
) -> Result<Vec<u8>, InvocationError> {
    if range.length == 0 || range.length > MAX_DOWNLOAD_PART_SIZE {
        return Err(InvocationError::Dropped("invalid download range"));
    }
    let mut dc_id = dc_id;
    let mut copied_auth = false;
    get_file(client, location, &mut dc_id, range, &mut copied_auth, None).await
}

async fn get_file(
    client: &Client,
    location: tl::enums::InputFileLocation,
    dc_id: &mut Option<i32>,
    range: DownloadRange,
    copied_auth: &mut bool,
    takeout: Option<i64>,
) -> Result<Vec<u8>, InvocationError> {
    for _ in 0..8 {
        let request = tl::functions::upload::GetFile {
            precise: true,
            cdn_supported: false,
            location: location.clone(),
            offset: i64::try_from(range.offset)
                .map_err(|_| InvocationError::Dropped("download offset is out of range"))?,
            limit: i32::try_from(range.length)
                .map_err(|_| InvocationError::Dropped("download length is out of range"))?,
        };
        let result = if let Some(takeout_id) = takeout {
            let request = tl::functions::InvokeWithTakeout {
                takeout_id,
                query: request,
            };
            match *dc_id {
                Some(dc) => client.invoke_in_dc(dc, &request).await,
                None => client.invoke(&request).await,
            }
        } else {
            match *dc_id {
                Some(dc) => client.invoke_in_dc(dc, &request).await,
                None => client.invoke(&request).await,
            }
        };
        let response = match result {
            Ok(response) => response,
            Err(InvocationError::Rpc(error))
                if matches!(
                    error.name.as_str(),
                    "AUTH_KEY_UNREGISTERED" | "SESSION_REVOKED"
                ) && !*copied_auth =>
            {
                let target_dc = dc_id.ok_or_else(|| InvocationError::Rpc(error))?;
                copy_auth_to_dc(client, target_dc).await?;
                *copied_auth = true;
                continue;
            }
            Err(InvocationError::Rpc(error))
                if matches!(error.name.as_str(), "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT") =>
            {
                let Some(seconds) = error.value.map(u64::from).filter(|seconds| *seconds <= 30)
                else {
                    return Err(InvocationError::Rpc(error));
                };
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                continue;
            }
            Err(InvocationError::Rpc(error))
                if error.code == 303 || error.name == "FILE_MIGRATE" =>
            {
                let next_dc = error
                    .value
                    .and_then(|value| i32::try_from(value).ok())
                    .filter(|value| *value > 0);
                let Some(next_dc) = next_dc else {
                    return Err(InvocationError::Rpc(error));
                };
                if *dc_id == Some(next_dc) {
                    return Err(InvocationError::Rpc(error));
                }
                *dc_id = Some(next_dc);
                continue;
            }
            Err(error) => return Err(error),
        };
        match response {
            tl::enums::upload::File::File(file) => {
                if file.bytes.len() > range.length as usize {
                    return Err(InvocationError::Dropped(
                        "media range exceeds requested length",
                    ));
                }
                return Ok(file.bytes);
            }
            tl::enums::upload::File::CdnRedirect(_) => {
                return Err(InvocationError::Dropped("unexpected CDN redirect"));
            }
        }
    }
    Err(InvocationError::Dropped("too many media redirects"))
}

pub async fn send_poll_vote(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    options: Vec<Vec<u8>>,
) -> Result<tl::enums::Updates, InvocationError> {
    if options.is_empty() || options.len() > MAX_POLL_VOTE_OPTIONS {
        return Err(InvocationError::Dropped("invalid poll option count"));
    }
    let mut unique = BTreeSet::new();
    for option in &options {
        if option.is_empty() || !unique.insert(option.clone()) {
            return Err(InvocationError::Dropped("invalid or duplicate poll option"));
        }
    }
    client
        .invoke(&tl::functions::messages::SendVote {
            peer: peer.into(),
            msg_id: message_id,
            options,
        })
        .await
}

pub async fn get_poll_results(
    client: &Client,
    peer: PeerRef,
    message_id: i32,
    poll_hash: i64,
) -> Result<tl::enums::Updates, InvocationError> {
    client
        .invoke(&tl::functions::messages::GetPollResults {
            peer: peer.into(),
            msg_id: message_id,
            poll_hash,
        })
        .await
}

fn dimensions(source: &PhotoSize) -> Option<Dimensions> {
    match source {
        PhotoSize::Size(size) => Dimensions::new(size.width, size.height),
        PhotoSize::Cached(size) => Dimensions::new(size.width, size.height),
        PhotoSize::Progressive(size) => Dimensions::new(size.width, size.height),
        _ => None,
    }
}

fn encoded_size(source: &PhotoSize) -> Option<u64> {
    let size = match source {
        PhotoSize::Empty(_) => return None,
        PhotoSize::Size(size) => u64::try_from(size.size).ok()?,
        PhotoSize::Cached(size) => size.bytes.len() as u64,
        PhotoSize::Stripped(size) => size.bytes.len() as u64 + 622,
        PhotoSize::Progressive(size) => size
            .sizes
            .iter()
            .filter_map(|size| u64::try_from(*size).ok())
            .max()?,
        PhotoSize::Path(size) => size.bytes.len() as u64,
    };
    (size > 0).then_some(size)
}

fn valid_thumbnail(size_bytes: u64, dimensions: Option<Dimensions>) -> bool {
    if size_bytes == 0 || size_bytes > MAX_THUMBNAIL_BYTES {
        return false;
    }
    dimensions.is_none_or(|size| {
        size.width <= MAX_THUMBNAIL_SIDE
            && size.height <= MAX_THUMBNAIL_SIDE
            && size.area() <= MAX_THUMBNAIL_PIXELS
    })
}

fn prioritize(mut thumbnails: Vec<Thumbnail>, target_side: u32) -> Vec<Thumbnail> {
    thumbnails.sort_by(|left, right| {
        left.dimensions
            .map(Dimensions::area)
            .unwrap_or(u64::MAX)
            .cmp(&right.dimensions.map(Dimensions::area).unwrap_or(u64::MAX))
            .then_with(|| left.size_bytes.cmp(&right.size_bytes))
    });
    if thumbnails.is_empty() {
        return thumbnails;
    }
    let selected = thumbnails
        .iter()
        .position(|thumbnail| {
            thumbnail
                .dimensions
                .is_some_and(|size| size.max_side() >= target_side.max(1))
        })
        .unwrap_or(thumbnails.len() - 1);
    let mut smaller = thumbnails[..selected].to_vec();
    smaller.reverse();
    let mut result = thumbnails.split_off(selected);
    result.extend(smaller);
    result
}
pub fn from_raw_document(doc: tl::enums::Document) -> Document {
    Document::from_raw_media(tl::types::MessageMediaDocument {
        document: Some(doc),
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    })
}
