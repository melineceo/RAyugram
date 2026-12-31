//! Profile photo selection is local. Network work starts only on explicit
//! confirmation, through the same account/generation gate as the name editor.
use super::{Client, Saved, read_oriented};
use crate::{
    media::DecodedMedia,
    telegram::stickers::{
        Item,
        video::{self, edit::Edit},
    },
};
use grammers_tl_types::{enums as e, functions as f, types as t};
use image::{RgbaImage, imageops};
use std::{io::Cursor, path::Path, sync::Arc};

pub(crate) enum Source {
    Photo(RgbaImage),
    Movie {
        bytes: Arc<[u8]>,
        proxy: DecodedMedia,
        fps: f64,
        rate: u64,
    },
}

pub(crate) fn prepare(mut image: RgbaImage) -> Result<RgbaImage, String> {
    let (w, h) = image.dimensions();
    let side = w.min(h);
    if side == 0
        || w.max(h) > side.saturating_mul(10)
        || u64::from(w) * u64::from(h) > 64 * 1024 * 1024
    {
        return Err("Некорректные размеры фотографии.".into());
    }
    // Images::Read(forceOpaque) composites alpha before the crop preview.
    for p in image.pixels_mut().filter(|p| p[3] != 255) {
        let alpha = u16::from(p[3]);
        for channel in &mut p.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    let ratio = if side < 640 {
        640. / side as f32
    } else {
        (4096. / w.max(h) as f32).min(1.)
    };
    if ratio != 1. {
        image = imageops::resize(
            &image,
            (w as f32 * ratio).round() as u32,
            (h as f32 * ratio).round() as u32,
            imageops::FilterType::Triangle,
        );
    }
    Ok(image)
}

pub(crate) fn load_picture(path:&Path)->Result<Source,String>{
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let image = read_oriented(file).map_err(|_|"Не удалось открыть изображение.")?;
    prepare(image.into_rgba8()).map(Source::Photo)
}

pub(crate) fn load(path: &Path) -> Result<Source, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if let Ok(photo) = read_oriented(file) {
        return prepare(photo.into_rgba8()).map(Source::Photo);
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| {
            f.take(video::PROFILE_SOURCE_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|e| e.to_string())?;
    let (proxy, fps, rate) =
        video::profile_preview(&bytes).map_err(|e| format!("Не удалось открыть видео. {e}"))?;
    Ok(Source::Movie {
        bytes: bytes.into(),
        proxy,
        fps,
        rate,
    })
}

#[derive(Clone)]
pub(crate) struct Upload {
    jpeg: Arc<[u8]>,
    kind: Kind,
}
impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfilePhoto")
            .field("len", &self.jpeg.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone)]
enum Kind {
    Picture,
    Movie { bytes: Arc<[u8]>, start: f64 },
    Animated(e::VideoSize),
}

pub(crate) fn markup(item: &Item, palette: &[[u8; 3]]) -> Option<e::VideoSize> {
    let e::Document::Document(doc) = item.doc.raw.document.as_ref()? else {
        return None;
    };
    if doc.id == 0
        || !(1..=4).contains(&palette.len())
        || !matches!(
            doc.mime_type.as_str(),
            "application/x-tgsticker" | "video/webm"
        )
    {
        return None;
    }
    let set = doc.attributes.iter().find_map(|attr| match attr {
        e::DocumentAttribute::CustomEmoji(_) => Some(None),
        e::DocumentAttribute::Sticker(sticker) => Some(Some(sticker.stickerset.clone())),
        _ => None,
    })?;
    Some(serialize_markup(doc.id, set, palette))
}

fn serialize_markup(id: i64, set: Option<e::InputStickerSet>, palette: &[[u8; 3]]) -> e::VideoSize {
    let background_colors = palette
        .iter()
        .map(|[r, g, b]| i32::from_be_bytes([0, *r, *g, *b]))
        .collect();
    if let Some(stickerset) = set.filter(|s| match s {
        e::InputStickerSet::Id(set) => set.id != 0 && set.access_hash != 0,
        e::InputStickerSet::ShortName(s) => !s.short_name.is_empty(),
        _ => false,
    }) {
        t::VideoSizeStickerMarkup {
            stickerset,
            sticker_id: id,
            background_colors,
        }
        .into()
    } else {
        t::VideoSizeEmojiMarkup {
            emoji_id: id,
            background_colors,
        }
        .into()
    }
}

impl Upload {
    pub fn picture(image: RgbaImage) -> Result<Self, String> {
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 {
            return Err("Не удалось подготовить фотографию.".into());
        }
        let side = w.min(h).max(640);
        let image = if (w, h) == (side, side) {
            image
        } else {
            imageops::resize(&image, side, side, imageops::FilterType::Triangle)
        };
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 87)
            .encode_image(&image::DynamicImage::ImageRgba8(image).into_rgb8())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            jpeg: bytes.into(),
            kind: Kind::Picture,
        })
    }
    pub fn composed(jpeg: Arc<[u8]>, markup: Option<e::VideoSize>) -> Self {
        Self {
            jpeg,
            kind: markup.map_or(Kind::Picture, Kind::Animated),
        }
    }
    pub fn movie(bytes: &[u8], edit: Edit) -> Result<Self, String> {
        let (video, cover, start) =
            video::edit::encode_profile(bytes, edit).map_err(|e| e.to_string())?;
        let mut this = Self::picture(cover)?;
        this.kind = Kind::Movie {
            bytes: video.into(),
            start,
        };
        Ok(this)
    }

    pub(crate) fn cover(&self) -> &[u8] {
        &self.jpeg
    }

    /// EditPeerInfoBox keeps the composed raster and a chosen video clip.
    /// Markup is specific to setting an account photo from UserpicBuilder.
    pub(crate) fn for_peer(mut self) -> Self {
        if matches!(self.kind, Kind::Animated(_)) {
            self.kind = Kind::Picture;
        }
        self
    }

    pub(crate) async fn chat_photo(&self, client: &Client) -> Result<e::InputChatPhoto, String> {
        Ok(Self::chat_request(self.prepare_request(client).await?))
    }

    fn chat_request(upload: f::photos::UploadProfilePhoto) -> e::InputChatPhoto {
        t::InputChatUploadedPhoto {
            file: upload.file,
            video: upload.video,
            video_start_ts: upload.video_start_ts,
            video_emoji_markup: upload.video_emoji_markup,
        }
        .into()
    }

    pub(crate) async fn bot_photo(
        &self,
        client: &Client,
        bot: e::InputUser,
    ) -> Result<f::photos::UploadProfilePhoto, String> {
        if !matches!(&bot, e::InputUser::User(u) if u.user_id > 0) {
            return Err("Бот недоступен".into());
        }
        Ok(Self::bot_request(self.prepare_request(client).await?, bot))
    }

    fn bot_request(
        mut upload: f::photos::UploadProfilePhoto,
        bot: e::InputUser,
    ) -> f::photos::UploadProfilePhoto {
        upload.bot = Some(bot);
        upload
    }

    pub(in crate::telegram) async fn prepare_request(
        &self,
        client: &Client,
    ) -> Result<f::photos::UploadProfilePhoto, String> {
        let (file, video) = match &self.kind {
            Kind::Picture => (Some(send(client, &self.jpeg, "profile.jpg").await?), None),
            Kind::Movie { bytes, .. } => {
                let (f, v) = tokio::try_join!(
                    send(client, &self.jpeg, "profile.jpg"),
                    send(client, bytes, "animation.mp4")
                )?;
                (Some(f), Some(v))
            }
            Kind::Animated(_) => (None, None),
        };
        self.request(file, video)
    }

    fn request(
        &self,
        file: Option<e::InputFile>,
        video: Option<e::InputFile>,
    ) -> Result<f::photos::UploadProfilePhoto, String> {
        let mut request = f::photos::UploadProfilePhoto {
            fallback: false,
            bot: None,
            file,
            video,
            video_start_ts: None,
            video_emoji_markup: None,
        };
        match &self.kind {
            Kind::Picture if request.file.is_some() && request.video.is_none() => {}
            Kind::Movie { start, .. } if request.file.is_some() && request.video.is_some() => {
                request.video_start_ts = Some(*start)
            }
            Kind::Animated(data) if request.file.is_none() && request.video.is_none() => {
                request.video_emoji_markup = Some(data.clone())
            }
            _ => return Err("Не удалось подготовить фотографию профиля.".into()),
        }
        Ok(request)
    }
}

async fn send(client: &Client, bytes: &[u8], name: &str) -> Result<e::InputFile, String> {
    client
        .upload_stream(&mut Cursor::new(bytes), bytes.len(), name.to_owned())
        .await
        .map(|f| f.raw)
        .map_err(|e| format!("Не удалось загрузить файл. {e}"))
}
pub(super) async fn save(client: &Client, upload: Upload) -> Result<Saved, String> {
    let local = upload.jpeg.clone();
    let avatar = tokio::task::spawn_blocking(move || crate::media::decode_avatar(&local))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("Не удалось подготовить фотографию профиля.")?;
    let request = upload.prepare_request(client).await?;
    let e::photos::Photo::Photo(response) = client
        .invoke(&request)
        .await
        .map_err(|e| super::super::rpc_error(&e))?;
    let current = match response.photo {
        e::Photo::Photo(p) => Some(Arc::new(p)),
        _ => None,
    };
    Ok(Saved::Photo { avatar, current })
}

#[cfg(test)]
mod tests;
