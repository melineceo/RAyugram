use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use grammers_client::{
    Client,
    media::{Downloadable, Media},
};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use tokio::io::AsyncWriteExt;

use super::{current_message_media, media, media_preview, peer_info, stories};
use crate::model::{MediaKind, Message};
use crate::storage::cache::{Part,Store};
type Storage=Option<(Store,i64)>;

#[cfg(windows)]
pub(crate) mod stream;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    PhotoVideo,
    Gif,
    File,
}

impl Group {
    pub(crate) fn for_message(message: &Message) -> Option<Self> {
        let media = message.media.as_ref()?;
        if media.geo.is_some() {
            return None;
        }
        match media.kind {
            MediaKind::Photo | MediaKind::Video if !media.round => Some(Self::PhotoVideo),
            MediaKind::Gif => Some(Self::Gif),
            MediaKind::Document => Some(Self::File),
            MediaKind::Audio if media.voice_waveform.is_none() => Some(Self::File),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Content {
    Image(crate::media::DecodedMedia),
    Video(PlaybackSource),
    File,
}

#[derive(Clone, Debug)]
pub(crate) enum PlaybackSource {
    File(Arc<stories::VideoFile>),
    #[cfg(windows)]
    Stream(Arc<stream::Stream>),
}

impl PlaybackSource {
    pub(crate) fn is_stream(&self) -> bool {
        match self {
            Self::File(_) => false,
            #[cfg(windows)]
            Self::Stream(_) => true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Loaded {
    pub content: Content,
    pub dc: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Page {
    pub messages: Vec<Message>,
    pub count: usize,
    // Telegram orders results newest first. Ayu displays a one-based
    // index starting at the *oldest* file. Keep the raw IDs so skipped
    // service entries never shift the index of a subsequent photo.
    pub positions: Vec<(i32,usize)>,
}

const BEFORE: i32 = 16;

fn positions(count:usize, offset:Option<i32>, ids:&[i32])->Vec<(i32,usize)> {
    let rest = count.saturating_sub(ids.len());
    let skip = match offset {
        _ if rest==0 => 0,
        Some(n) if n>=0 => (n.saturating_sub(BEFORE).max(0) as usize).min(rest),
        _ => return Vec::new(),
    };
    ids.iter().enumerate().filter(|(_,id)|**id>0)
        .map(|(i,&id)|(id,count-skip-i)).collect()
}

pub(super) async fn nearby(
    client: &Client,
    peer: PeerRef,
    around: i32,
    topic: Option<i32>,
    group: Group,
) -> Result<Page> {
    use tl::enums::{MessagesFilter, messages::Messages};
    let result = client
        .invoke(&tl::functions::messages::Search {
            peer: peer.into(),
            q: String::new(),
            from_id: None,
            saved_peer_id: None,
            saved_reaction: None,
            top_msg_id: topic,
            min_date: 0,
            max_date: 0,
            filter: match group {
                Group::PhotoVideo => MessagesFilter::InputMessagesFilterPhotoVideo,
                Group::Gif => MessagesFilter::InputMessagesFilterGif,
                Group::File => MessagesFilter::InputMessagesFilterDocument,
            },
            offset_id: around,
            add_offset: -BEFORE,
            limit: 33,
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let (messages, users, chats, count, offset) = match result {
        Messages::Messages(data) => (data.messages, data.users, data.chats,0,None),
        Messages::Slice(data) => (data.messages, data.users, data.chats, data.count, data.offset_id_offset),
        Messages::ChannelMessages(data) => (data.messages, data.users, data.chats, data.count, data.offset_id_offset),
        Messages::NotModified(_) => return Ok(Page::default()),
    };
    let count=(count.max(0) as usize).max(messages.len());
    let ids=messages.iter().map(|m|match m{
        tl::enums::Message::Message(m)=>m.id,
        _=>0
    }).collect::<Vec<_>>();
    Ok(Page{
        count,
        positions:positions(count,offset,&ids),
        messages:peer_info::media_items(client, messages, users, chats)
            .into_iter().map(|item| item.message).collect(),
    })
}

// Inline playback never falls back to a full download or writes to Downloads.
#[cfg(windows)]
pub(super) async fn inline(
    client: Client, peer: Option<PeerRef>, cached: Option<Media>,
    message: i32, id: i64, expected: u64, storage:Storage,
) -> Option<PlaybackSource> {
    let file = match cached.filter(|m| media_preview(m).is_some_and(|p| p.id == id)) {
        Some(file) => file,
        None => current_message_media(&client, peer, message, id).await.ok()?,
    };
    let info = media_preview(&file)?;
    if info.id != id || info.spoiler || info.ttl_seconds.is_some()
        || !matches!(info.kind, MediaKind::Gif | MediaKind::Video)
        || info.file_size != Some(expected) || !(1..=media::MAX_FILE_SIZE_BYTES).contains(&expected) {
        return None;
    }
    let (mime, ext) = match info.mime_type.as_deref()? {
        "video/mp4" => ("video/mp4", "mp4"),
        "video/quicktime" => ("video/quicktime", "mov"),
        _ => return None,
    };
    let access=storage.as_ref().and_then(|(store,id)|store.source(*id,&info));
    let source = stream::Stream::start(client, peer, message, id, file, expected, mime, ext,access).await.ok()?;
    Some(PlaybackSource::Stream(Arc::new(source)))
}

pub(super) async fn load(
    client: &Client,
    peer: Option<PeerRef>,
    cached: Option<Media>,
    message: i32,
    id: i64,
    progressive: bool,
    storage:Storage,
) -> Result<Loaded> {
    let mut media =
        match cached.filter(|media| media_preview(media).is_some_and(|preview| preview.id == id)) {
            Some(media) => media,
            None => current_message_media(client, peer, message, id)
                .await
                .map_err(anyhow::Error::msg)?,
        };
    let content = match load_content(client, &media, peer, message, id, progressive,&storage).await {
        Err(error)
            if error
                .downcast_ref::<grammers_mtsender::InvocationError>()
                .is_some_and(media::expired_file_reference) =>
        {
            media = current_message_media(client, peer, message, id)
                .await
                .map_err(anyhow::Error::msg)?;
            load_content(client, &media, peer, message, id, progressive,&storage).await
        }
        result => result,
    }?;
    Ok(Loaded {
        content,
        dc: media.dc_id(),
    })
}

async fn load_content(
    client: &Client,
    media: &Media,
    peer: Option<PeerRef>,
    message: i32,
    id: i64,
    progressive: bool,
    storage:&Storage,
) -> Result<Content> {
    let preview = media_preview(media).context("Вложение недоступно")?;
    ensure!(
        preview.ttl_seconds.is_none(),
        "Это вложение доступно только в чате"
    );
    let access=storage.as_ref().and_then(|(store,id)|store.source(*id,&preview));
    let mime = preview.mime_type.as_deref().unwrap_or_default();
    if matches!(preview.kind, MediaKind::Gif | MediaKind::Video) && mime.starts_with("video/")
        || preview.kind == MediaKind::Audio && mime.starts_with("audio/")
    {
        #[cfg(windows)]
        {
            ensure!(
                preview
                    .file_size
                    .is_none_or(|size| size <= media::MAX_FILE_SIZE_BYTES),
                "Размер вложения превышает допустимый предел"
            );
            let extension = match mime {
                "video/webm" | "audio/webm" => "webm",
                "video/quicktime" => "mov",
                "audio/mpeg" => "mp3",
                "audio/aac" => "aac",
                "audio/wav" | "audio/x-wav" => "wav",
                "audio/flac" | "audio/x-flac" => "flac",
                "audio/ogg" => "ogg",
                "audio/mp4" | "audio/x-m4a" => "m4a",
                _ => "mp4",
            };
            let stream_mime = match mime {
                "video/mp4" => Some("video/mp4"),
                "video/quicktime" => Some("video/quicktime"),
                "audio/mp4" | "audio/x-m4a" => Some("audio/mp4"),
                "audio/mpeg" => Some("audio/mpeg"),
                _ => None,
            };
            if progressive
                && let (Some(size), Some(mime)) =
                    (preview.file_size.filter(|size| *size > 0), stream_mime)
                && let Ok(stream) = stream::Stream::start(
                    client.clone(),
                    peer,
                    message,
                    id,
                    media.clone(),
                    size,
                    mime,
                    extension,
                    access.clone(),
                )
                .await
            {
                return Ok(Content::Video(PlaybackSource::Stream(Arc::new(stream))));
            }
            let (path, mut file) = stories::temporary_media("media", extension).await?;
            let mut stream = client.iter_download(media);
            let mut total = 0u64;
            while let Some(chunk) = tokio::time::timeout(Duration::from_secs(45), stream.next())
                .await
                .context("Истекло время ожидания данных")??
            {
                total += chunk.len() as u64;
                ensure!(
                    total <= media::MAX_FILE_SIZE_BYTES,
                    "Размер вложения превышает допустимый предел"
                );
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            drop(file);
            ensure!(
                total > 0 && preview.file_size.is_none_or(|size| total == size),
                "Видео загружено не полностью"
            );
            return Ok(Content::Video(PlaybackSource::File(Arc::new(path))));
        }
        #[cfg(not(windows))]
        {
            let _ = (peer, message, id, progressive);
            anyhow::bail!("Просмотр видео в приложении доступен в Windows");
        }
    }
    if preview.kind != MediaKind::Photo && !mime.starts_with("image/") {
        return Ok(Content::File);
    }
    let kind=if mime=="image/gif" {MediaKind::Gif}else{MediaKind::Photo};
    if let Some(disk)=&access
        && let Some(bytes)=disk.read(Part::Image).await
        && let Some(decoded)=tokio::task::spawn_blocking(move || crate::media::decode_with_image_side(&bytes,kind,2560)).await? {
        return Ok(Content::Image(decoded));
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(45),
        media::download_with_limit(client, media, 32 * 1024 * 1024),
    )
    .await
    .context("Истекло время загрузки изображения")??;
    let (bytes,decoded) = tokio::task::spawn_blocking(move || {
        let image=crate::media::decode_with_image_side(&bytes,kind,2560);
        (bytes,image)
    }).await?;
    if let Some(decoded) = decoded {
        if let Some(disk)=access{disk.queue(Part::Image,&bytes);}
        Ok(Content::Image(decoded))
    } else if preview.kind == MediaKind::Document {
        Ok(Content::File)
    } else {
        anyhow::bail!("Формат или размер изображения не поддерживается")
    }
}

#[test]
fn absolute_indices_are_not_the_number_of_cached_items() {
    let mut ids=(101..=133).rev().collect::<Vec<i32>>();
    let latest=positions(720,Some(2),&ids);
    assert_eq!(latest[1],(132,719));
    ids[1]=0;
    assert_eq!(positions(720,Some(40),&ids)[1],(131,694));
    assert_eq!(positions(720,Some(719),&ids).last(),Some(&(101,1)));
    assert_eq!(positions(2,None,&[9,1]),vec![(9,2),(1,1)]);
    assert!(positions(720,None,&ids).is_empty());
}
