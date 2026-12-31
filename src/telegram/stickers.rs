pub(crate) mod packs;
mod sections;
pub(crate) mod suggestions;
use super::startup_cache::{Cache, STICKER_LIMIT};
use crate::{media::DecodedMedia, model::MediaKind};
use grammers_client::{
    Client,
    media::{Document, Media},
};
use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shelf {
    #[default]
    Recent,
    Favorites,
    Gifs,
    Installed,
    GroupPhoto,
    ProfilePhoto,
    Background,
    PhotoGroups,
    StickerGroups,
    GifSections,
    FeaturedEmoji,
    Set(i64, i64),
}
#[derive(Clone, Debug)]
pub struct Set {
    pub info: super::forum::IconPack,
    pub key: Shelf,
    pub creator:bool,
    pub installed:i32,
    pub hash:i32,
    pub title: String,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub doc: Document,
    pub emoji: String,
}
impl Item {
    pub(crate) fn video_size(&self)->(u32,u32,f64){
        if let Some(tl::enums::Document::Document(d))=&self.doc.raw.document{
            use tl::enums::DocumentAttribute as A;
            for a in &d.attributes{
                match a{
                    A::Video(v) if v.w>0&&v.h>0 =>return(v.w as u32,v.h as u32,v.duration),
                    A::ImageSize(v) if v.w>0&&v.h>0=>return(v.w as u32,v.h as u32,0.),
                    _=>{}
                }
            }
        }
        (0,0,0.)
    }
    pub(crate) fn free_custom_emoji(&self) -> bool {
        matches!(&self.doc.raw.document, Some(tl::enums::Document::Document(raw))
            if raw.attributes.iter().any(|attr|
                matches!(attr, tl::enums::DocumentAttribute::CustomEmoji(emoji) if emoji.free)))
    }
    pub(crate) fn uses_text_color(&self) -> bool {
        matches!(&self.doc.raw.document, Some(tl::enums::Document::Document(raw))
            if raw.attributes.iter().any(|attr|
                matches!(attr, tl::enums::DocumentAttribute::CustomEmoji(icon) if icon.text_color)))
    }

    pub(crate) fn from_raw(raw: tl::enums::Document) -> Option<Self> {
        let tl::enums::Document::Document(data) = &raw else {
            return None;
        };
        let emoji = data
            .attributes
            .iter()
            .find_map(|a| match a {
                tl::enums::DocumentAttribute::Sticker(s) => Some(s.alt.clone()),
                tl::enums::DocumentAttribute::CustomEmoji(s) => Some(s.alt.clone()),
                _ => None,
            })
            .unwrap_or_default();
        Some(Self {
            doc: super::media::from_raw_document(raw),
            emoji,
        })
    }
}

#[derive(Clone, Debug)]
pub enum Page {
    Sets(Vec<Set>),
    Indexed(Vec<Item>,suggestions::Index),
    Items(Vec<Item>),
    GroupPhoto { items: Vec<Item>, upload_markup_video: bool },
    PhotoGroups(Vec<super::forum::IconGroup>),
    StickerGroups(Vec<super::forum::IconGroup>),
    FeaturedEmoji(Vec<Shelf>),
}

async fn upload_markup_video(client: &Client) -> bool {
    use tl::enums::{JsonobjectValue::JsonObjectValue, Jsonvalue::*};
    let Ok(tl::enums::help::AppConfig::Config(config)) =
        client.invoke(&tl::functions::help::GetAppConfig { hash: 0 }).await
    else { return false };
    let JsonObject(root) = config.config else { return false };
    root.value.iter().any(|JsonObjectValue(entry)| entry.key == "upload_markup_video"
        && matches!(&entry.value, JsonBool(value) if value.value))
}

pub async fn load(client: &Client, shelf: Shelf) -> anyhow::Result<Page> {
    let mut index=None;
    let docs = match shelf {
        Shelf::FeaturedEmoji => {
            use tl::enums::{StickerSet, StickerSetCovered as Cover, messages::FeaturedStickers};
            let result = client.invoke(&tl::functions::messages::GetFeaturedEmojiStickers { hash: 0 }).await?;
            let FeaturedStickers::Stickers(page) = result else {
                return Ok(Page::FeaturedEmoji(Vec::new()));
            };
            let order = page.sets.into_iter().filter_map(|cover| {
                let StickerSet::Set(set) = match cover {
                    Cover::Covered(c) => c.set,
                    Cover::StickerSetMultiCovered(c) => c.set,
                    Cover::StickerSetFullCovered(c) => c.set,
                    Cover::StickerSetNoCovered(c) => c.set,
                };
                (set.emojis && !set.archived).then_some(Shelf::Set(set.id, set.access_hash))
            }).collect();
            return Ok(Page::FeaturedEmoji(order));
        }
        Shelf::StickerGroups => return Ok(Page::StickerGroups(super::forum::sticker_icon_groups(client).await)),
        Shelf::GifSections => return sections::gifs(client).await.map(Page::Items),
        Shelf::PhotoGroups => return Ok(Page::PhotoGroups(super::forum::photo_icon_groups(client).await)),
        Shelf::Background => {
            let tl::enums::EmojiList::List(list)=client.invoke(
                &tl::functions::account::GetDefaultBackgroundEmojis{hash:0}
            ).await? else{return Ok(Page::Items(vec![]))};
            let mut items=Vec::new();
            for ids in list.document_id.chunks(100){
                let mut docs=client.invoke(&tl::functions::messages::GetCustomEmojiDocuments{
                    document_id:ids.to_vec()
                }).await?.into_iter().filter_map(Item::from_raw)
                    .map(|i|(i.doc.id(),i)).collect::<std::collections::HashMap<_,_>>();
                items.extend(ids.iter().filter_map(|id|docs.remove(id)));
            }
            return Ok(Page::Items(items));
        }
        Shelf::GroupPhoto | Shelf::ProfilePhoto => {
            let (result, config) = tokio::join!(
                async {
                    if shelf==Shelf::ProfilePhoto {
                        client.invoke(&tl::functions::account::GetDefaultProfilePhotoEmojis { hash: 0 }).await
                    }else{
                        client.invoke(&tl::functions::account::GetDefaultGroupPhotoEmojis { hash: 0 }).await
                    }
                },
                tokio::time::timeout(Duration::from_secs(2), upload_markup_video(client)),
            );
            let tl::enums::EmojiList::List(list) = result? else {
                return Ok(Page::Items(Vec::new()));
            };
            let mut docs = Vec::new();
            for ids in list.document_id.chunks(100) {
                docs.extend(client.invoke(&tl::functions::messages::GetCustomEmojiDocuments {
                    document_id: ids.to_vec(),
                }).await?);
            }
            // The menu randomizes its own copy. The builder keeps Telegram's order.
            let mut by_id: std::collections::HashMap<_, _> = docs.into_iter()
                .filter_map(Item::from_raw).map(|item| (item.doc.id(), item)).collect();
            return Ok(Page::GroupPhoto {
                items: list.document_id.iter().filter_map(|id| by_id.remove(id)).collect(),
                upload_markup_video: config.unwrap_or(false),
            });
        }
        Shelf::Installed => {
            let result = client
                .invoke(&tl::functions::messages::GetAllStickers { hash: 0 })
                .await?;
            let tl::enums::messages::AllStickers::Stickers(all) = result else {
                return Ok(Page::Sets(vec![]));
            };
            return Ok(Page::Sets(
                all.sets
                    .into_iter()
                    .filter_map(|tl::enums::StickerSet::Set(s)| {
                        (!s.archived && !s.masks && !s.emojis).then_some(Set {
                            key: Shelf::Set(s.id, s.access_hash),
                            creator:s.creator,hash:s.hash,installed:s.installed_date.unwrap_or(0),
                            title: s.title.clone(),
                            info:super::forum::IconPack{set:s,cover:None},
                        })
                    })
                    .collect(),
            ));
        }
        Shelf::Recent => match client
            .invoke(&tl::functions::messages::GetRecentStickers {
                attached: false,
                hash: 0,
            })
            .await?
        {
            tl::enums::messages::RecentStickers::Stickers(s) => {
                index=Some(suggestions::Index::new(s.packs,&s.stickers,s.dates));
                s.stickers
            },
            _ => vec![],
        },
        Shelf::Favorites => match client
            .invoke(&tl::functions::messages::GetFavedStickers { hash: 0 })
            .await?
        {
            tl::enums::messages::FavedStickers::Stickers(s) => s.stickers,
            _ => vec![],
        },
        Shelf::Gifs => match client
            .invoke(&tl::functions::messages::GetSavedGifs { hash: 0 })
            .await?
        {
            tl::enums::messages::SavedGifs::Gifs(s) => s.gifs,
            _ => vec![],
        },
        Shelf::Set(id, access_hash) => match client
            .invoke(&tl::functions::messages::GetStickerSet {
                stickerset: tl::types::InputStickerSetId { id, access_hash }.into(),
                hash: 0,
            })
            .await?
        {
            tl::enums::messages::StickerSet::Set(s) => {
                index=Some(suggestions::Index::new(s.packs,&s.documents,vec![]));
                s.documents
            },
            _ => vec![],
        },
    };
    let items=docs.into_iter().filter_map(Item::from_raw).collect();
    Ok(match index{Some(index)=>Page::Indexed(items,index),None=>Page::Items(items)})
}

/// Original animated media is used in both messages and the tabbed selector.
pub(super) async fn original(
    client: &Client,
    doc: &Document,
    side: u32,
) -> Option<(Vec<u8>, DecodedMedia)> {
    original_cached(client, None, doc, side, None, false).await
}

// The userpic painter requests a high-quality player at the preview's native
// resolution. Do not replace the shared grid thumbnail with these frames.
pub(super) async fn avatar_preview(
    client: &Client, cache: &Cache, item: Item, side: u32,
) -> Result<DecodedMedia, String> {
    let doc = &item.doc;
    let mut media = match original_cached(client, Some(cache), doc, side, None, true).await {
        Some((_, media)) => media,
        None => thumbnail(client, doc, side).await
            .ok_or_else(|| "Не удалось открыть стикер".to_owned())?,
    };
    if item.uses_text_color() {
        for frame in &mut media.frames {
            for pixel in frame.pixels_mut() {
                pixel.0[..3].fill(255);
            }
        }
    }
    Ok(media)
}


async fn original_cached(
    client: &Client,
    cache: Option<&Cache>,
    doc: &Document,
    side: u32,
    preview: Option<mpsc::UnboundedSender<DecodedMedia>>,
    avatar: bool,
) -> Option<(Vec<u8>, DecodedMedia)> {
    let mime = doc.mime_type()?;
    let (limit, kind) = match mime {
        "application/x-tgsticker" => (512 * 1024, MediaKind::Sticker),
        "video/webm" => (2 * 1024 * 1024, MediaKind::Sticker),
        "image/webp" => (4 * 1024 * 1024, MediaKind::Sticker),
        "image/gif" | "video/mp4" => (12 * 1024 * 1024, MediaKind::Gif),
        _ => return None,
    };
    if doc.size().is_some_and(|s| s > limit) {
        return None;
    }
    let cache = cache.filter(|_| {
        kind == MediaKind::Sticker && doc.size().is_none_or(|size| size <= STICKER_LIMIT)
    });
    let id = doc.id();
    if let Some(cache) = cache {
        let (cache, mime) = (cache.clone(), mime.to_owned());
        let preview = preview.clone();
        if let Ok(Some(loaded)) = tokio::task::spawn_blocking(move || {
            let bytes = cache.read_sticker(id)?;
            let media = decode_original(&bytes, &mime, kind, side, preview.as_ref(), avatar)?;
            Some((bytes, media))
        })
        .await
        {
            return Some(loaded);
        }
    }
    let download = |document| super::download_with_limit(client, document, limit);
    let data = tokio::time::timeout(Duration::from_secs(40), async {
        match download(doc).await {
            Err(error) if super::media::expired_file_reference(&error) => {
                let fresh = refresh_document(client, doc).await?.ok_or(error)?;
                super::download_with_limit(client, &fresh, limit).await
            }
            result => result,
        }
    })
    .await
    .ok()?
    .ok()?;
    let mime = mime.to_owned();
    let cache = cache.cloned();
    tokio::task::spawn_blocking(move || {
        let media = decode_original(&data, &mime, kind, side, preview.as_ref(), avatar)?;
        if let Some(cache) = cache {
            cache.write_sticker(id, &data);
        }
        Some((data, media))
    })
    .await
    .ok()?
}

pub(super) fn decode_original(
    data: &[u8],
    mime: &str,
    kind: MediaKind,
    side: u32,
    preview: Option<&mpsc::UnboundedSender<DecodedMedia>>,
    avatar: bool,
) -> Option<DecodedMedia> {
    match mime {
        "application/x-tgsticker" => {
            let early = |media| { if let Some(tx) = preview { let _ = tx.send(media); } };
            render_tgs(data, side.min(256), |_| Ok(None), preview.map(|_| &early as _), avatar).ok()
        },
        "video/mp4" if !avatar&&side>320 => video::preview(data,side.min(640),64*1024*1024,25.).ok(),
        "video/mp4" => video::decode(data, side.min(320)).ok(),
        "video/webm" => crate::media::sticker_video::decode(data, side.min(256)).ok(),
        _ => {
            crate::media::decode_with_image_side(data, kind, side).map(|media| compact(media, side))
        }
    }
}

async fn refresh_document(
    client: &Client,
    document: &Document,
) -> Result<Option<Document>, InvocationError> {
    let Some(tl::enums::Document::Document(raw)) = document.raw.document.as_ref() else {
        return Ok(None);
    };
    let documents = match raw.attributes.iter().find_map(|attribute| match attribute {
        tl::enums::DocumentAttribute::Sticker(sticker) => Some(Ok(&sticker.stickerset)),
        tl::enums::DocumentAttribute::CustomEmoji(_) => Some(Err(())),
        _ => None,
    }) {
        Some(Ok(set)) if !matches!(set, tl::enums::InputStickerSet::Empty) => {
            match client
                .invoke(&tl::functions::messages::GetStickerSet {
                    stickerset: set.clone(),
                    hash: 0,
                })
                .await?
            {
                tl::enums::messages::StickerSet::Set(set) => set.documents,
                _ => return Ok(None),
            }
        }
        Some(Err(())) => {
            client
                .invoke(&tl::functions::messages::GetCustomEmojiDocuments {
                    document_id: vec![raw.id],
                })
                .await?
        }
        _ if matches!(raw.mime_type.as_str(), "video/mp4" | "image/gif") => {
            match client
                .invoke(&tl::functions::messages::GetSavedGifs { hash: 0 })
                .await?
            {
                tl::enums::messages::SavedGifs::Gifs(gifs) => gifs.gifs,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    Ok(documents
        .into_iter()
        .find(|document| {
            matches!(
                document, tl::enums::Document::Document(document) if document.id == raw.id
            )
        })
        .map(super::media::from_raw_document))
}

pub(super) async fn thumbnail(client: &Client, doc: &Document, side: u32) -> Option<DecodedMedia> {
    use super::media::{
        InlineThumbnailFormat, ThumbnailLadder, ThumbnailSource, download_thumbnail,
    };

    let ladder = ThumbnailLadder::from_document(doc, side);
    for thumb in ladder.inline.iter().filter(|thumb| matches!(
        &thumb.source, ThumbnailSource::Inline(data) if data.format == InlineThumbnailFormat::Jpeg
    )).chain(ladder.images.iter().take(2)) {
        let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(4), download_thumbnail(client, thumb, 512 * 1024)).await else { continue; };
        if let Ok(Some(decoded)) = tokio::task::spawn_blocking(move || {
            crate::media::decode(&bytes, MediaKind::Photo).map(|media| compact(media, side))
        }).await {
            return Some(decoded);
        }
    }
    None
}

pub(super) async fn load_visual(
    client: &Client,
    cache: Option<&Cache>,
    doc: &Document,
    side: u32,
    mut show_preview: impl FnMut(DecodedMedia),
) -> Option<(Vec<u8>, DecodedMedia)> {
    let (preview_sender, mut decoded_frames) = mpsc::unbounded_channel();
    let original_load = original_cached(client, cache, doc, side, Some(preview_sender), false);
    tokio::pin!(original_load);
    // A group TGS is frequently smaller than its thumbnail. Give the local
    // disk cache and the first decoded frame a head start. A failed original
    // still starts the thumbnail immediately, without a second request.
    let head_start = match doc.mime_type() {
        Some("image/webp") => 250,
        Some("application/x-tgsticker") if doc.size().is_some_and(|size| size <= 32 * 1024) => 60,
        _ => 0,
    };
    let preview_load = thumbnail(client, doc, side.min(160));
    tokio::pin!(preview_load);
    if head_start > 0 {
        tokio::select! {
            result = &mut original_load => {
                return match result {
                    Some(result) => Some(result),
                    None => preview_load.await.map(|image| (vec![], image)),
                };
            }
            Some(frame) = decoded_frames.recv() => {
                show_preview(frame.clone());
                return original_load.await.or_else(|| Some((vec![], frame)));
            }
            _ = tokio::time::sleep(Duration::from_millis(head_start)) => {}
        }
    }
    tokio::select! {
        result = &mut original_load => {
            if result.is_some() {
                return result;
            }
            preview_load.await.map(|image| (vec![], image))
        }
        Some(frame) = decoded_frames.recv() => {
            show_preview(frame.clone());
            original_load.await.or_else(|| Some((vec![], frame)))
        }
        preview = &mut preview_load => {
            if let Some(preview) = preview.as_ref() {
                show_preview(preview.clone());
            }
            original_load.await.or_else(|| preview.map(|image| (vec![], image)))
        }
    }
}
pub async fn preview(
    client: &Client,
    item: Item,
    show_preview: impl FnMut(Arc<DecodedMedia>),
) -> anyhow::Result<Arc<DecodedMedia>> {
    preview_cached(client, None, item, show_preview).await
}

pub(super) async fn preview_cached(
    client: &Client,
    cache: Option<&Cache>,
    item: Item,
    show_preview: impl FnMut(Arc<DecodedMedia>),
) -> anyhow::Result<Arc<DecodedMedia>> {
    let doc = &item.doc;
    let side = if matches!(&doc.raw.document, Some(tl::enums::Document::Document(raw))
        if raw.attributes.iter().any(|attribute| matches!(attribute, tl::enums::DocumentAttribute::CustomEmoji(_))))
    {
        48
    } else if doc
        .mime_type()
        .is_some_and(|mime| matches!(mime, "video/mp4" | "image/gif"))
    {
        144
    } else {
        // The sticker panel uses 64 logical pixels per cell in AyuGram Desktop.
        80
    };
    preview_at_size(client,cache,&item,side,show_preview).await
}

pub(super) async fn preview_at_size(
    client:&Client, cache:Option<&Cache>, item:&Item, side:u32,
    mut show_preview:impl FnMut(Arc<DecodedMedia>),
)->anyhow::Result<Arc<DecodedMedia>>{
    let doc=&item.doc;
    let text_color = item.uses_text_color();
    let frames = |mut media: DecodedMedia| {
        if text_color {
            for frame in &mut media.frames {
                for pixel in frame.pixels_mut() {
                    pixel.0[..3].fill(255);
                }
            }
        }
        Arc::new(media)
    };
    if let Some((_, media)) = load_visual(client, cache, doc, side, |image| {
        show_preview(frames(image))
    })
    .await
    {
        return Ok(frames(media));
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(4),
        super::download_preview(client, &Media::Document(doc.clone()), side.min(128)),
    )
    .await??;
    let frame =
        tokio::task::spawn_blocking(move || crate::media::decode(&bytes, MediaKind::Sticker))
            .await?
            .ok_or_else(|| anyhow::anyhow!("У документа нет доступной миниатюры"))?;
    Ok(frames(compact(frame, side)))
}
pub(super) fn compact(mut media: DecodedMedia, side: u32) -> DecodedMedia {
    for frame in &mut media.frames {
        if frame.width() > side || frame.height() > side {
            *frame = image::DynamicImage::ImageRgba8(std::mem::take(frame))
                .thumbnail(side, side)
                .into_rgba8();
        }
    }
    media
}

pub(crate) mod tgs_compat;

#[path = "stickers_video.rs"]
pub(crate) mod video;


pub(crate) fn render_tgs(
    bytes: &[u8],
    side: u32,
    adjust: impl FnOnce(&str) -> anyhow::Result<Option<String>>,
    mut preview: Option<&dyn Fn(DecodedMedia)>,
    full_rate: bool,
) -> anyhow::Result<DecodedMedia> {
    use anyhow::{Context, ensure};
    use std::{io::Read, time::Duration};
    let mut data = String::new();
    flate2::read::GzDecoder::new(bytes)
        .take(2 * 1024 * 1024 + 1)
        .read_to_string(&mut data)?;
    ensure!(data.len() <= 2 * 1024 * 1024, "Слишком большой TGS");
    let adjusted = adjust(&data)?;
    let source = adjusted.as_deref().unwrap_or(&data);
    let anim = tgs_compat::parse(source)?;
    let span = anim.out_point - anim.in_point;
    let duration = span / anim.frame_rate;
    ensure!(
        anim.width > 0
            && anim.width <= 1024
            && anim.height > 0
            && anim.height <= 1024
            && duration.is_finite()
            && duration > 0.
            && duration <= 6.
            && span <= 360.,
        "Некорректные параметры TGS"
    );
    let (fps, budget) = if full_rate { (60., 16) } else { (24., 5) };
    let frame_count = ((duration * anim.frame_rate.min(fps)).ceil().max(1.) as usize)
        .min((budget * 1024 * 1024 / (4 * (side as usize).max(1).pow(2))).max(1));
    let renderer = rasterlottie::Renderer::default();
    let prepared = match renderer.prepare(&anim) {
        Ok(animation) => animation,
        Err(error) => {
            let Some(reduced) = tgs_compat::reduce(source) else {
                return Err(error.into());
            };
            renderer.prepare(&tgs_compat::parse(&reduced)?)?
        }
    };
    let mut config = rasterlottie::RenderConfig::default();
    config.scale = (side as f32 / anim.width.max(anim.height) as f32).min(1.);
    let mut frames = Vec::with_capacity(frame_count);
    let mut deadlines = Vec::with_capacity(frame_count);
    let mut visible = false;
    for n in 0..frame_count {
        let mut frame =
            prepared.render_frame(anim.in_point + span * n as f32 / frame_count as f32, config)?;
        for pixel in frame.pixels.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            if alpha != 0 && alpha != 255 {
                for c in &mut pixel[..3] {
                    *c = ((u16::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        let frame = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
            .context("Неверные размеры кадра TGS")?;
        visible = visible || frame.pixels().any(|pixel| pixel[3] != 0);
        if visible && let Some(report) = preview.take() {
            report(DecodedMedia {
                frames: vec![frame.clone()],
                deadlines: vec![Duration::ZERO],
                duration: Duration::ZERO,
                width: anim.width,
                height: anim.height,
            });
        }
        frames.push(frame);
        deadlines.push(Duration::from_secs_f32(
            duration * (n + 1) as f32 / frame_count as f32,
        ));
    }
    // A renderer can accept a TGS while drawing none of its layers. Let
    // load_visual keep the Telegram thumbnail instead of caching a blank.
    ensure!(visible, "В TGS нет видимых кадров");
    Ok(DecodedMedia {
        frames,
        deadlines,
        duration: Duration::from_secs_f32(duration),
        width: anim.width,
        height: anim.height,
    })
}

#[cfg(test)]
pub(crate) fn test_item(id: i64) -> Item {
    Item::from_raw(tl::types::Document {
        id, access_hash: 123, file_reference: vec![], date: 0,
        mime_type: "application/x-tgsticker".into(), size: 42, thumbs: None,
        video_thumbs: None, dc_id: 2, attributes: vec![],
    }.into()).unwrap()
}

#[test]
fn empty_animation_falls_back_to_the_telegram_thumbnail() {
    use std::io::Write;
    let json = r#"{"v":"5.7.4","w":24,"h":24,"ip":0,"op":8,"fr":8,"layers":[]}"#;
    let mut zip = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    zip.write_all(json.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap();
    assert!(decode_original(&bytes, "application/x-tgsticker", MediaKind::Sticker, 48, None, false).is_none());
}

#[test]
fn telegram_gzip_lottie_preserves_transparency_and_real_frame_windows() {
    use std::io::Write;
    let json = r#"{"v":"5.7.4","w":24,"h":24,"ip":0,"op":10,"fr":10,"layers":[{"ty":4,"ind":1,"ip":5,"op":10,"shapes":[{"ty":"gr","it":[{"ty":"rc","p":{"a":0,"k":[6,6]},"s":{"a":0,"k":[12,12]},"r":{"a":0,"k":0}},{"ty":"fl","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}}]}]}]}"#;
    let mut zip = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    zip.write_all(json.as_bytes()).unwrap();
    let (sender, mut previews) = mpsc::unbounded_channel();
    let media = render_tgs(&zip.finish().unwrap(), 24, |_| Ok(None), Some(&|m|sender.send(m).unwrap()), false).unwrap();
    let early = previews.try_recv().unwrap();
    assert_eq!(early.frames[0].get_pixel(2, 2).0, [255, 0, 0, 255]);
    assert!(previews.try_recv().is_err());
    assert_eq!(media.duration, std::time::Duration::from_secs(1));
    assert_eq!(media.frames[0].get_pixel(2, 2)[3], 0);
    assert_eq!(media.frames[7].get_pixel(2, 2).0, [255, 0, 0, 255]);
    assert_eq!(media.frames[7].get_pixel(22, 22)[3], 0);
    let fast = json.replace("\"op\":10", "\"op\":60").replace("\"fr\":10", "\"fr\":60");
    let mut zip = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    zip.write_all(fast.as_bytes()).unwrap();
    let compressed = zip.finish().unwrap();
    let avatar = render_tgs(&compressed, 100, |_| Ok(None), None, true).unwrap();
    assert_eq!(avatar.frames.len(), 60);
    assert_eq!(avatar.duration, media.duration);
    assert_eq!(render_tgs(&compressed, 48, |_| Ok(None), None, false).unwrap().frames.len(), 24);
}

#[cfg(test)]
pub(crate) fn test_set(id:i64,count:i32,emojis:bool)->tl::types::StickerSet{
    tl::types::StickerSet{
        archived:false,official:false,masks:false,emojis,text_color:false,channel_emoji_status:false,
        creator:false,installed_date:Some(42),id,access_hash:123,title:"Набор".into(),short_name:"set".into(),
        thumbs:None,thumb_dc_id:None,thumb_version:None,thumb_document_id:None,count,hash:0,
    }
}

