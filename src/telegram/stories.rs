use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use anyhow::{Context, Result, bail, ensure};
use eframe::egui;
use grammers_client::{
    Client,
    media::{Media, Photo},
    peer::Peer,
};
use grammers_session::types::PeerKind;
mod download;
pub(crate) mod frame;
use download::download_allowed;
pub(super) use download::for_save;
mod interaction;
pub(crate) mod views;
pub(crate) mod stealth;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
pub use interaction::{Attachment, SendOptions, like, reply, reply_media};
use tokio::io::AsyncWriteExt;

/// A sequence number alone can repeat when a different account becomes active.
/// Route both the request and its result to the exact login and story.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub account: i64,
    pub generation: u64,
    pub peer: i64,
    pub id: i32,
    pub token: u64,
}

impl Target {
    pub(crate) fn matches(self, account: i64, generation: u64) -> bool {
        account > 0 && self.account == account && self.generation == generation
    }
}

#[derive(Clone, Debug)]
pub struct Content {
    pub views: Option<i32>,
    pub has_viewers: bool,
    pub forwards: i32,
    pub recent: Vec<i64>,
    pub channel: bool,
    pub can_view_reactions: bool,
    pub reactions: Option<i32>,
    pub can_download: bool,
    pub can_delete: bool,
    pub media_id: i64,
    pub share: Option<tl::types::InputMediaStory>,
    pub expire_date: i32,
    pub has_sound: bool,
    pub duration: Option<f64>,
    pub liked: bool,
    pub can_reply: bool,
    pub in_profile: bool,
    pub caption: crate::text::entities::TextWithEntities,
    pub edited: bool,
    pub date: i32,
    pub media: StoryMedia,
}

impl Content {
    pub fn shareable(&self) -> Option<&tl::types::InputMediaStory> {
        self.share.as_ref().filter(|_| {
            self.in_profile || i64::from(self.expire_date) > super::clock::server_time()
        })
    }
}

fn may_share(public: bool, protected: bool, profile: bool, expires: i32, now: i64) -> bool {
    public && !protected && (profile || i64::from(expires) > now)
}

pub(crate) async fn check_share(client: &Client, input: &tl::types::InputMediaStory) -> Result<()> {
    let tl::enums::stories::Stories::Stories(result) = client
        .invoke(&tl::functions::stories::GetStoriesById {
            peer: input.peer.clone(),
            id: vec![input.id],
        })
        .await?;
    let now = super::clock::server_time();
    ensure!(
        result
            .stories
            .iter()
            .any(|s| matches!(s,tl::enums::StoryItem::Item(v)
        if v.id==input.id && may_share(v.public,v.noforwards,v.pinned,v.expire_date,now))),
        "Эту историю больше нельзя переслать."
    );
    Ok(())
}

#[test]
fn forwarding_rejects_private_protected_and_expired_unpinned_stories() {
    for (public, protected) in [(false, false), (true, true), (false, true)] {
        assert!(!may_share(public, protected, true, 20, 10));
    }
    assert!(may_share(true, false, true, 10, 10));
    assert!(may_share(true, false, false, 11, 10));
    assert!(!may_share(true, false, false, 10, 10));
}

#[derive(Clone, Debug)]
pub enum StoryMedia {
    Photo(Arc<egui::ColorImage>),
    Video(super::media_view::PlaybackSource),
}

#[derive(Debug)]
pub struct VideoFile(pub PathBuf);

impl Drop for VideoFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) async fn temporary_video(kind: &str) -> Result<(VideoFile, tokio::fs::File)> {
    temporary_media(kind, "mp4").await
}

pub(crate) async fn temporary_media(
    kind: &str,
    extension: &str,
) -> Result<(VideoFile, tokio::fs::File)> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    loop {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rayugram-{kind}-{}-{serial}.{extension}",
            std::process::id()
        ));
        match tokio::fs::File::create_new(&path).await {
            Ok(file) => return Ok((VideoFile(path), file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

async fn fetch(
    client: &Client,
    peer: PeerRef,
    id: i32,
) -> Result<(
    tl::types::StoryItem,
    Vec<tl::enums::User>,
    Vec<tl::enums::Chat>,
)> {
    fetch_with_archive(client, peer, id, false).await
}

async fn fetch_with_archive(
    client: &Client,
    peer: PeerRef,
    id: i32,
    archive: bool,
) -> Result<(
    tl::types::StoryItem,
    Vec<tl::enums::User>,
    Vec<tl::enums::Chat>,
)> {
    let tl::enums::stories::Stories::Stories(response) = client
        .invoke(&tl::functions::stories::GetStoriesById {
            peer: peer.into(),
            id: vec![id],
        })
        .await?;
    let story = response
        .stories
        .into_iter()
        .find_map(|item| match item {
            tl::enums::StoryItem::Item(s) if s.id == id => Some(s),
            _ => None,
        })
        .context("История удалена или больше недоступна")?;
    ensure!(
        archive || i64::from(story.expire_date) > chrono::Utc::now().timestamp(),
        "Срок истории истёк"
    );
    Ok((*story, response.users, response.chats))
}

fn sound_expected(media: &Media) -> bool {
    let Media::Document(doc) = media else {
        return false;
    };
    let Some(tl::enums::Document::Document(raw)) = &doc.raw.document else {
        return false;
    };
    raw.mime_type.starts_with("video/")
        && !raw.attributes.iter().any(|a| {
            matches!(
                a,
                tl::enums::DocumentAttribute::Animated
                    | tl::enums::DocumentAttribute::Video(tl::types::DocumentAttributeVideo {
                        nosound: true,
                        ..
                    })
            )
        })
}

async fn reply_allowed(
    client: &Client,
    peer: PeerRef,
    users: &[tl::enums::User],
    chats: &[tl::enums::Chat],
) -> bool {
    let Some(id) = peer.id.bare_id() else {
        return false;
    };
    match peer.id.kind() {
        PeerKind::User => {
            if id == 777000 {
                return false;
            }
            let resolved;
            let user = if let Some(u) = users
                .iter()
                .find(|u| matches!(u, tl::enums::User::User(raw) if raw.id == id))
            {
                u
            } else {
                let Ok(Peer::User(user)) = client.resolve_peer(peer).await else {
                    return false;
                };
                resolved = user.raw;
                &resolved
            };
            let tl::enums::User::User(user) = user else {
                return false;
            };
            if user.is_self || user.deleted || user.send_paid_messages_stars.unwrap_or(0) > 0 {
                return false;
            }
            if !user.contact_require_premium || user.mutual_contact {
                return true;
            }
            if let Some(me) = users.iter().find_map(|u| match u {
                tl::enums::User::User(u) if u.is_self => Some(u),
                _ => None,
            }) {
                return me.premium;
            }
            client
                .get_me()
                .await
                .is_ok_and(|u| matches!(u.raw, tl::enums::User::User(raw) if raw.premium))
        }
        PeerKind::Channel => chats.iter().any(|chat| {
            let tl::enums::Chat::Channel(c) = chat else {
                return false;
            };
            let forbids_text = |rights: &tl::enums::ChatBannedRights| {
                let tl::enums::ChatBannedRights::Rights(r) = rights;
                r.send_messages || r.send_plain
            };
            c.id == id
                && c.megagroup
                && !c.broadcast
                && !c.left
                && c.send_paid_messages_stars.unwrap_or(0) == 0
                && !c.banned_rights.as_ref().is_some_and(forbids_text)
                && (c.creator
                    || c.admin_rights.is_some()
                    || !c.default_banned_rights.as_ref().is_some_and(forbids_text))
        }),
        PeerKind::Chat => false,
    }
}

pub(super) fn decoded_photo(bytes: &[u8], side: u32) -> Result<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode()?;
    let img = if img.width() > side || img.height() > side {
        img.thumbnail(side, side)
    } else {
        img
    }
    .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as _, img.height() as _],
        img.as_raw(),
    ))
}

pub async fn load(
    client: &Client,
    peer: PeerRef,
    id: i32,
    archive: bool,
    stream: bool,
) -> Result<Content> {
    let (story, users, chats) = fetch_with_archive(client, peer, id, archive).await?;
    let channel = chats.iter().find_map(|chat| match chat {
        tl::enums::Chat::Channel(c)
            if peer.id.kind() == PeerKind::Channel && peer.id.bare_id() == Some(c.id) =>
        {
            Some(c)
        }
        _ => None,
    });
    let can_view_reactions =
        channel.is_some_and(|c| !c.left && (c.creator || c.admin_rights.is_some()));
    let (views, reactions, has_viewers, recent) = match &story.views {
        Some(tl::enums::StoryViews::Views(counts)) => (
            Some(counts.views_count),
            counts.reactions_count,
            counts.has_viewers,
            counts
                .recent_viewers
                .iter()
                .flatten()
                .copied()
                .take(3)
                .collect(),
        ),
        _ => (None, None, false, Vec::new()),
    };
    let can_delete = peer.id == grammers_session::types::PeerId::self_user()
        || (peer.id.kind() == PeerKind::Channel
            && chats.iter().any(|c| {
                let tl::enums::Chat::Channel(c) = c else {
                    return false;
                };
                if peer.id.bare_id() != Some(c.id) {
                    return false;
                }
                let rights = super::channel_settings::archive::Rights::for_channel(c);
                rights.delete || (story.out && rights.post)
            }));
    let can_download = download_allowed(client, peer, story.noforwards, &users).await;
    let can_reply = !archive && reply_allowed(client, peer, &users, &chats).await;
    let liked = story
        .sent_reaction
        .is_some_and(|r| !matches!(r, tl::enums::Reaction::Empty));
    let media = Media::from_raw(story.media).context("Этот тип истории пока не поддерживается")?;
    let has_sound = sound_expected(&media);
    let duration = match &media {
        Media::Document(doc) => match &doc.raw.document {
            Some(tl::enums::Document::Document(raw)) => raw.attributes.iter().find_map(|a| {
                if let tl::enums::DocumentAttribute::Video(v) = a {Some(v.duration)} else {None}
            }),
            _ => None,
        },
        _ => None,
    };
    let media_id = match &media {
        Media::Photo(photo) => photo.id(),
        Media::Document(doc) => doc.id(),
        _ => bail!("Этот тип истории пока не поддерживается"),
    };
    let mut download = client.iter_download(&media);
    let media = match &media {
        Media::Photo(_) => {
            let mut bytes = Vec::new();
            while let Some(chunk) = download.next().await? {
                ensure!(
                    bytes.len() + chunk.len() <= 32 * 1024 * 1024,
                    "Фотография слишком велика"
                );
                bytes.extend(chunk);
            }
            let photo = tokio::task::spawn_blocking(move || decoded_photo(&bytes, 1920)).await??;
            StoryMedia::Photo(Arc::new(photo))
        }
        Media::Document(doc) if doc.mime_type().is_some_and(|t| t.starts_with("video/")) => {
            // A story has no history message id or persistent download entry.
            // Serve ranges from this fresh reference; retries can open the full file.
            let mut source = None;
            #[cfg(windows)]
            if stream
                && let Some(info) = super::media_preview(&media)
                && let Some(size) = info.file_size
            {
                source = super::media_view::inline(
                    client.clone(),
                    None,
                    Some(media.clone()),
                    0,
                    info.id,
                    size,
                    None,
                )
                .await;
            }
            if let Some(source) = source {
                StoryMedia::Video(source)
            } else {
                let (path, mut file) = temporary_video("story").await?;
                let mut size = 0u64;
                while let Some(chunk) = download.next().await? {
                    size += chunk.len() as u64;
                    ensure!(
                        size <= super::media::MAX_FILE_SIZE_BYTES,
                        "Видео слишком большое"
                    );
                    file.write_all(&chunk).await?;
                }
                file.flush().await?;
                drop(file);
                StoryMedia::Video(super::media_view::PlaybackSource::File(Arc::new(path)))
            }
        }
        _ => bail!("Этот тип истории пока не поддерживается"),
    };
    Ok(Content {
        views,
        reactions,
        has_viewers,
        recent,
        can_view_reactions,
        forwards: story
            .views
            .as_ref()
            .and_then(|tl::enums::StoryViews::Views(c)| c.forwards_count)
            .unwrap_or_default(),
        channel: channel.is_some_and(|c| c.broadcast),
        can_download,
        can_delete,
        media_id,
        media,
        share: (story.public && !story.noforwards).then(|| tl::types::InputMediaStory {
            peer: peer.into(),
            id: story.id,
        }),
        expire_date: story.expire_date,
        has_sound,
        duration,
        can_reply,
        liked,
        in_profile: story.pinned,
        caption: super::entities::from_tl(
            story.caption.as_deref().unwrap_or_default(),
            story.entities.as_deref().unwrap_or_default(),
        ),
        edited: story.edited,
        date: story.date,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Delete,
    InProfile(bool),
    HideSource(bool),
}

pub async fn manage(client: &Client, peer: PeerRef, id: i32, action: Action) -> Result<()> {
    let ids = match action {
        Action::HideSource(hidden) => {
            ensure!(
                client
                    .invoke(&tl::functions::stories::TogglePeerStoriesHidden {
                        peer: peer.into(),
                        hidden
                    })
                    .await?,
                "Сервер не подтвердил изменение видимости историй"
            );
            return Ok(());
        }
        Action::Delete => {
            client
                .invoke(&tl::functions::stories::DeleteStories {
                    peer: peer.into(),
                    id: vec![id],
                })
                .await?
        }
        Action::InProfile(pinned) => {
            client
                .invoke(&tl::functions::stories::TogglePinned {
                    peer: peer.into(),
                    id: vec![id],
                    pinned,
                })
                .await?
        }
    };
    ensure!(ids.contains(&id), "Сервер не подтвердил изменение истории");
    Ok(())
}

async fn image_thumbnail(
    client: &Client,
    thumbs: &[super::media::Thumbnail],
) -> Option<egui::ColorImage> {
    for thumb in thumbs.iter().take(3) {
        let Ok(bytes) =
            super::media::download_thumbnail(client, thumb, super::media::MAX_THUMBNAIL_BYTES)
                .await
        else {
            continue;
        };
        if let Ok(Ok(im)) = tokio::task::spawn_blocking(move || decoded_photo(&bytes, 512)).await {
            return Some(im);
        }
    }
    None
}
pub async fn cover(client: &Client, peer: PeerRef, id: i32) -> Result<Arc<egui::ColorImage>> {
    let (story, _, _) = fetch_with_archive(client, peer, id, true).await?;
    cover_media(client, story.media).await
}

/// An authorized archive page already carries the media. Do not request the
/// same story a second time through the active (non-expired) stories path.
pub(super) async fn cover_media(
    client: &Client,
    media: tl::enums::MessageMedia,
) -> Result<Arc<egui::ColorImage>> {
    use super::media::{ThumbnailLadder, download_with_limit};
    let media = Media::from_raw(media).context("Обложка истории недоступна")?;
    let cover = match &media {
        Media::Document(d) => d.raw.video_cover.clone().map(Photo::from_raw),
        _ => None,
    };
    if let Some(photo) = cover {
        let list = ThumbnailLadder::from_photo(&photo, 512);
        if let Some(img) = image_thumbnail(client, &list.images).await {
            return Ok(Arc::new(img));
        }
        if let Some(img) = image_thumbnail(client, &list.inline).await {
            return Ok(Arc::new(img));
        }
    }
    let ladder = match &media {
        Media::Photo(photo) => ThumbnailLadder::from_photo(photo, 512),
        Media::Document(doc) => ThumbnailLadder::from_document(doc, 512),
        _ => bail!("Обложка истории недоступна"),
    };
    if let Some(img) = image_thumbnail(client, &ladder.images).await {
        return Ok(Arc::new(img));
    }
    match &media {
        Media::Document(doc) if doc.mime_type().is_some_and(|m| m.starts_with("video/")) => {
            if let Some(t) = ladder.preferred_video()
                && let Ok(bytes) =
                    super::media::download_thumbnail(client, t, frame::MAX_PREFIX as u64).await
                && let Ok(Ok(image)) = tokio::task::spawn_blocking(move || {
                    frame::first(&bytes, bytes.len() as u64, 512)
                })
                .await
            {
                return Ok(Arc::new(image));
            }
            let mut download = client.iter_download(doc);
            let mut prefix = Vec::new();
            while prefix.len() < frame::MAX_PREFIX {
                let Ok(Some(chunk)) = download.next().await else {
                    break;
                };
                let n = chunk.len().min(frame::MAX_PREFIX - prefix.len());
                prefix.extend_from_slice(&chunk[..n]);
            }
            let size = doc.size().unwrap_or(prefix.len()) as u64;
            if let Ok(Ok(img)) =
                tokio::task::spawn_blocking(move || frame::first(&prefix, size, 512)).await
            {
                return Ok(Arc::new(img));
            }
        }
        Media::Photo(photo) => {
            if let Ok(bytes) = download_with_limit(client, photo, 32 * 1024 * 1024).await
                && let Ok(Ok(img)) =
                    tokio::task::spawn_blocking(move || decoded_photo(&bytes, 512)).await
            {
                return Ok(Arc::new(img));
            }
        }
        _ => {}
    }
    image_thumbnail(client, &ladder.inline)
        .await
        .map(Arc::new)
        .context("Обложка истории недоступна")
}
