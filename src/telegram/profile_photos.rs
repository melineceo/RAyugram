//! Profile photo histories. The account and a visited profile use different
//! list and mutation requests, but share the Telegram photo downloader.
pub(crate) mod peer;
use super::{media, media_view::PlaybackSource, rpc_error, stories};
use eframe::egui;
use grammers_client::{
    Client,
    media::{Downloadable, Photo},
};
use grammers_tl_types::{enums as e, functions as f, types as t};
use std::{io::Cursor, sync::Arc};

pub(crate) type Item = Arc<t::Photo>;
pub(crate) const PAGE: i32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Thumbnail,
    Image,
    Video,
}

pub(crate) enum Request {
    List { after: i64 },
    PeerList { target: peer::Target, after: i64 },
    PeerChange(Box<peer::Change>),
    Load { photo: Item, kind: Kind },
}

pub(crate) enum Data {
    PeerChanged,
    List {
        photos: Vec<Item>,
        count: i32,
        after: Option<i64>,
    },
    Picture {
        image: egui::ColorImage,
        bytes: Option<Arc<[u8]>>,
    },
    Video {
        file: PlaybackSource,
        duration: f32,
    },
}

pub(crate) type Reply = Result<Data, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Remove,
    SetCurrent,
}

pub(crate) struct Change {
    pub photo: Item,
    pub action: Action,
    pub expected: Option<i64>,
}

#[derive(Clone, Debug)]
pub(crate) struct Updated {
    pub current: Option<Item>,
    pub avatar: Option<Arc<image::RgbaImage>>,
}

fn list(after: i64) -> f::photos::GetUserPhotos {
    f::photos::GetUserPhotos {
        user_id: e::InputUser::UserSelf,
        offset: 0,
        max_id: after,
        limit: PAGE,
    }
}

fn parse_list(page: e::photos::Photos, after: i64) -> Data {
    let (count, photos, more) = match page {
        e::photos::Photos::Photos(p) => (p.photos.len() as i32, p.photos, false),
        e::photos::Photos::Slice(p) => (p.count.max(0), p.photos, true),
    };
    let next = photos.last().map(e::Photo::id).filter(|id| {
        more && *id != 0 && *id != after && (after != 0 || count > photos.len() as i32)
    });
    let photos = photos
        .into_iter()
        .filter_map(|p| match p {
            e::Photo::Photo(p) if p.id != 0 => Some(Arc::new(p)),
            _ => None,
        })
        .collect();
    Data::List {
        photos,
        count,
        after: next,
    }
}

pub(crate) fn video(photo: &t::Photo) -> Option<&t::VideoSize> {
    photo
        .video_sizes
        .as_ref()?
        .iter()
        .filter_map(|s| match s {
            e::VideoSize::Size(v)
                if (1..=16 * 1024 * 1024).contains(&v.size)
                    && v.w > 0
                    && v.h > 0
                    && !v.r#type.is_empty() =>
            {
                Some(v)
            }
            _ => None,
        })
        .max_by_key(|v| i64::from(v.w) * i64::from(v.h))
}

struct Source {
    location: e::InputFileLocation,
    dc: i32,
    size: usize,
}

impl Downloadable for Source {
    fn dc_id(&self) -> Option<i32> {
        (self.dc > 0).then_some(self.dc)
    }
    fn size(&self) -> Option<usize> {
        Some(self.size)
    }
    fn to_raw_input_location(&self) -> Option<e::InputFileLocation> {
        Some(self.location.clone())
    }
}

fn source(p: &t::Photo, kind: Kind) -> Option<Source> {
    let (thumb_size, size) = if kind == Kind::Video {
        let v = video(p)?;
        (v.r#type.clone(), v.size as usize)
    } else {
        let photo = Photo::from_raw(e::Photo::Photo(p.clone()));
        let thumbs = photo.thumbs();
        let valid = thumbs
            .iter()
            .filter(|s| s.size() > 0 && s.to_raw_input_location().is_some());
        let best = if kind == Kind::Thumbnail {
            valid.min_by_key(|s| s.size())
        } else {
            valid.max_by_key(|s| s.size())
        }?;
        (best.photo_type(), best.size())
    };
    Some(Source {
        location: t::InputPhotoFileLocation {
            id: p.id,
            access_hash: p.access_hash,
            file_reference: p.file_reference.clone(),
            thumb_size,
        }
        .into(),
        dc: p.dc_id,
        size,
    })
}

#[cfg(windows)]
fn duration(bytes: &[u8]) -> Result<f32, String> {
    let mp4 = mp4::Mp4Reader::read_header(Cursor::new(bytes), bytes.len() as u64)
        .map_err(|e| e.to_string())?;
    let seconds = mp4
        .tracks()
        .values()
        .find(|t| matches!(t.track_type(), Ok(mp4::TrackType::Video)))
        .filter(|t| t.timescale() > 0)
        .map(|t| t.duration().as_secs_f32())
        .unwrap_or(0.);
    if seconds.is_finite() && seconds > 0. {
        Ok(seconds)
    } else {
        Err("Не удалось прочитать длительность видео.".into())
    }
}

pub(super) async fn load(client: &Client, request: Request) -> Reply {
    let (photo, kind) = match request {
        Request::List { after } => {
            return client
                .invoke(&list(after))
                .await
                .map(|p| parse_list(p, after))
                .map_err(|e| rpc_error(&e));
        }
        Request::PeerList { target, after } => return peer::list(client, target, after).await,
        Request::PeerChange(change) => return peer::apply(client, *change).await,
        Request::Load { photo, kind } => (photo, kind),
    };
    let src = source(&photo, kind).ok_or_else(|| "Фотография недоступна.".to_owned())?;
    let bytes = media::download_with_limit(client, &src, 16 * 1024 * 1024)
        .await
        .map_err(|e| rpc_error(&e))?;
    #[cfg(windows)]
    if kind == Kind::Video {
        use tokio::io::AsyncWriteExt;
        let seconds = duration(&bytes)?;
        let (file, mut out) = stories::temporary_video("profile")
            .await
            .map_err(|e| e.to_string())?;
        out.write_all(&bytes).await.map_err(|e| e.to_string())?;
        out.flush().await.map_err(|e| e.to_string())?;
        drop(out);
        return Ok(Data::Video {
            file: PlaybackSource::File(Arc::new(file)),
            duration: seconds,
        });
    }
    tokio::task::spawn_blocking(move || {
        let full = kind == Kind::Image;
        let image = stories::decoded_photo(&bytes, if full { 2560 } else { 160 })
            .map_err(|e| e.to_string())?;
        Ok(Data::Picture {
            image,
            bytes: full.then(|| bytes.into()),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn update(p: &t::Photo) -> f::photos::UpdateProfilePhoto {
    f::photos::UpdateProfilePhoto {
        bot: None,
        fallback: false,
        id: input(p),
    }
}

fn input(photo: &t::Photo) -> e::InputPhoto {
    t::InputPhoto {
        id: photo.id,
        access_hash: photo.access_hash,
        file_reference: photo.file_reference.clone(),
    }
    .into()
}

async fn current(client: &Client) -> Result<Option<Item>, String> {
    let e::users::UserFull::Full(full) = client
        .invoke(&f::users::GetFullUser {
            id: e::InputUser::UserSelf,
        })
        .await
        .map_err(|e| rpc_error(&e))?;
    let e::UserFull::Full(user) = full.full_user;
    Ok(match user.profile_photo {
        Some(e::Photo::Photo(p)) => Some(Arc::new(p)),
        _ => None,
    })
}

enum Write {
    Remove(f::photos::DeletePhotos),
    Current(f::photos::UpdateProfilePhoto),
}
fn write(change: &Change, actual: Option<i64>) -> Result<Write, String> {
    if change.photo.id == 0 || change.expected != actual {
        return Err("Фотография профиля изменилась. Откройте её заново.".into());
    }
    let is_main = actual == Some(change.photo.id);
    match change.action {
        Action::SetCurrent if is_main => Err("Эта фотография уже основная.".into()),
        Action::SetCurrent => Ok(Write::Current(update(&change.photo))),
        Action::Remove if is_main => Ok(Write::Current(f::photos::UpdateProfilePhoto {
            fallback: false,
            bot: None,
            id: e::InputPhoto::Empty,
        })),
        Action::Remove => Ok(Write::Remove(f::photos::DeletePhotos {
            id: vec![input(&change.photo)],
        })),
    }
}

pub(super) async fn apply(client: &Client, change: Change) -> Result<Updated, String> {
    let before = current(client).await?;
    let now = match write(&change, before.as_ref().map(|p| p.id))? {
        Write::Remove(req) => {
            let ids = client.invoke(&req).await.map_err(|e| rpc_error(&e))?;
            if !ids.contains(&change.photo.id) {
                return Err("Не удалось удалить фотографию.".into());
            }
            before
        }
        Write::Current(req) => {
            let e::photos::Photo::Photo(result) =
                client.invoke(&req).await.map_err(|e| rpc_error(&e))?;
            match result.photo {
                e::Photo::Photo(p) => Some(Arc::new(p)),
                _ => None,
            }
        }
    };
    // A failed thumbnail fetch must never re-submit a completed mutation.
    let avatar = if let Some(p) = &now
        && let Some(src) = source(p, Kind::Thumbnail)
        && let Ok(bytes) = media::download_with_limit(client, &src, 16 * 1024 * 1024).await
    {
        tokio::task::spawn_blocking(move || crate::media::decode_avatar(&bytes).map(Arc::new))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    Ok(Updated {
        current: now,
        avatar,
    })
}

#[cfg(test)]
mod tests;
