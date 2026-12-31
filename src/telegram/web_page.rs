//! Telegram owns link previews. The client never probes pasted URLs to
//! reconstruct missing previews, including disabled and pending pages.
use super::{Event, media_preview, peer_info, tl};
use crate::model::{MediaKind, WebPageContent, WebPagePreview};
use tl::{enums as e, types as t};

/// None retains Telegram's normal URL selection. Disabled must reach
/// messages.sendMessage/editMessage as no_webpage, including for edited drafts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Disabled,
    Show { url: String, above: bool, small: Option<bool> },
}
impl Selection {
    pub(crate) fn automatic(url: String) -> Self {
        Self::Show { url, above: false, small: None }
    }
    pub(super) fn media(&self) -> Option<(e::InputMedia,bool)> {
        let Self::Show{url,above,small}=self else{return None;};
        let page = t::InputMediaWebPage{
            optional:true,force_large_media:*small==Some(false),
            force_small_media:*small==Some(true),url:url.clone(),
        };
        Some((page.into(),*above))
    }
}

pub(super) async fn lookup(client:&grammers_client::Client, link:String) -> Result<Option<Box<WebPagePreview>>,()> {
    let result=client.invoke(&tl::functions::messages::GetWebPagePreview{message:link,entities:None}).await.map_err(|_|())?;
    let e::messages::WebPagePreview::Preview(page)=result;
    Ok(match &page.media {
        e::MessageMedia::WebPage(raw)=>{
            let mut page=parse(raw,false);
            // Draft previews have no history id. Fetch Telegram's thumbnail
            // directly, without a fake message id or a request to the site.
            if let Some(image)=page.as_mut().and_then(|page|page.data.as_mut()).and_then(|d|d.image.as_mut())
                && let e::WebPage::Page(content)=&raw.webpage
                && let Some(media)=peer_info::page_thumbnail(content)
                && let Ok(Ok(bytes))=tokio::time::timeout(std::time::Duration::from_secs(3),super::download_preview(client,&media,320)).await
                && let Ok(Some(bitmap))=tokio::task::spawn_blocking(move || crate::media::decode_image(&bytes).map(|img|image::DynamicImage::ImageRgba8(img).thumbnail(320,320).into_rgba8())).await
            {
                image.blurred_thumbnail=Some(std::sync::Arc::new(bitmap));
            }
            page
        },
        _=>None,
    })
}

pub(super) fn from_message(message: &t::Message) -> Option<Box<WebPagePreview>> {
    let e::MessageMedia::WebPage(page) = message.media.as_ref()? else {
        return None;
    };
    parse(page, message.invert_media)
}

fn parse(page: &t::MessageMediaWebPage, above: bool) -> Option<Box<WebPagePreview>> {
    let (id, data, pending_until) = match &page.webpage {
        e::WebPage::Page(raw) => (raw.id, Some(content(raw)?), None),
        e::WebPage::Pending(raw) => (raw.id, None, Some(raw.date)),
        e::WebPage::Empty(_) | e::WebPage::NotModified(_) => return None,
    };
    Some(Box::new(WebPagePreview {
        id,
        above,
        safe: page.safe,
        force_small: if page.force_large_media {
            Some(false)
        } else {
            page.force_small_media.then_some(true)
        },
        data,
        pending_until,
    }))
}

pub(super) fn change(account: i64, update: &e::Update) -> Option<Event> {
    let page = match update {
        e::Update::WebPage(update) => &update.webpage,
        e::Update::ChannelWebPage(update) => &update.webpage,
        _ => return None,
    };
    resolved(account, page)
}

pub(super) fn resolved(account: i64, page: &e::WebPage) -> Option<Event> {
    let (id, data) = match page {
        e::WebPage::Page(raw) => (raw.id, content(raw).map(Box::new)),
        e::WebPage::Empty(raw) => (raw.id, None),
        _ => return None,
    };
    Some(Event::WebPageChanged { account, id, data })
}

fn site_for_description(url: &str) -> String {
    // Iv::SiteNameFromUrl is used only when the description has no title.
    let host = url
        .split_once("://")
        .map_or(url, |(_, tail)| tail)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    let mut parts = host.rsplit('.').filter(|s| !s.is_empty());
    let (Some(suffix), Some(name)) = (parts.next(), parts.next()) else {
        return String::new();
    };
    let mut name = name.chars();
    let initial = name.next().unwrap().to_uppercase();
    format!("{initial}{}.{suffix}", name.as_str())
}

fn content(page: &t::WebPage) -> Option<WebPageContent> {
    let mut image = peer_info::page_thumbnail(page)
        .as_ref()
        .and_then(|media| {
            let mut preview = media_preview(media)?;
            // HistoryView::WebPage paints thumbnailInline on a cold cache
            // before the regular-size photo becomes available.
            preview.blurred_thumbnail = super::preview::blurred_thumbnail(media, true);
            Some(preview)
        })
        .filter(|image| {
            matches!(
                image.kind,
                MediaKind::Photo | MediaKind::Video | MediaKind::Gif
            )
        });
    let title = page.title.as_deref().filter(|t| !t.trim().is_empty());
    let description = page.description.as_deref().unwrap_or_default().trim();
    let heading = title
        .or(page.author.as_deref())
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut site = page
        .site_name
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_owned();
    if site.is_empty() && heading.is_empty() && !description.is_empty() {
        site = site_for_description(&page.url);
    }
    let text = !site.is_empty() || !heading.is_empty() || !description.is_empty();
    if page.url.trim().is_empty() || (!text && image.is_none()) {
        return None;
    }
    // Data::WebPageData::computeDefaultSmallMedia and applyChanges.
    let kind = page.r#type.as_deref().unwrap_or_default();
    let photo = matches!(page.photo, Some(e::Photo::Photo(_)));
    let document = matches!(page.document, Some(e::Document::Document(_)));
    let video_poster = kind == "video" && photo && !document;
    if let Some(thumb) = image.as_mut()
        && (video_poster || thumb.kind == MediaKind::Video)
        && thumb.duration.is_none()
    {
        thumb.duration = page.duration.filter(|d| *d > 0).map(f64::from);
    }
    let default_small = text
        && photo
        && !document
        && !matches!(
            kind,
            "photo" | "document" | "telegram_story" | "video" | "gif"
        )
        && page.embed_url.as_deref().is_none_or(str::is_empty)
        && (kind == "profile"
            || (!matches!(site.as_str(), "Twitter" | "Facebook")
                && (page.cached_page.is_none() || kind.starts_with("telegram_"))));
    let has_large_media = page.has_large_media
        && photo
        && (!document || page.video_cover_photo)
        && [!site.is_empty(), title.is_some(), !description.is_empty()]
            .into_iter()
            .filter(|&v| v)
            .count()
            >= 2;
    Some(WebPageContent {
        url: page.url.clone(),
        site,
        title: heading,
        description: description.to_owned(),
        image,
        video_poster,
        default_small,
        has_large_media,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_tl_types::{Deserializable, Serializable};

    fn photo_page() -> t::WebPage {
        t::WebPage {
            has_large_media: true,
            video_cover_photo: false,
            id: 14,
            url: "https://example.org/test".into(),
            display_url: "example.org/test".into(),
            hash: 31,
            r#type: Some("article".into()),
            site_name: Some("Example".into()),
            title: Some("A link\nwith a title".into()),
            description: Some("Text".into()),
            photo: Some(
                t::Photo {
                    has_stickers: false,
                    id: 90,
                    access_hash: 10,
                    file_reference: vec![1],
                    date: 11,
                    sizes: vec![
                        t::PhotoSize {
                            r#type: "y".into(),
                            w: 1200,
                            h: 600,
                            size: 1_024,
                        }
                        .into(),
                    ],
                    video_sizes: None,
                    dc_id: 2,
                }
                .into(),
            ),
            embed_url: None,
            embed_type: None,
            embed_width: None,
            embed_height: None,
            duration: None,
            author: None,
            document: None,
            cached_page: None,
            attributes: None,
        }
    }

    fn raw(webpage: e::WebPage) -> t::MessageMediaWebPage {
        t::MessageMediaWebPage {
            force_large_media: false,
            force_small_media: false,
            manual: false,
            safe: false,
            webpage,
        }
    }

    #[test]
    fn web_page_round_trip_keeps_real_photo_but_does_not_convert_a_link_to_a_photo_message() {
        let page = photo_page();
        let peer: e::Peer = t::PeerUser { user_id: 42 }.into();
        let mut bytes = Vec::new();
        let mut write = |chunk: &[u8]| bytes.extend_from_slice(chunk);
        0u32.serialize(&mut write);
        0u32.serialize(&mut write);
        2i32.serialize(&mut write);
        peer.serialize(&mut write);
        121i32.serialize(&mut write);
        page.url.serialize(&mut write);
        let mut msg = t::Message::from_bytes(&bytes).unwrap();
        msg.invert_media = true;
        msg.media = Some(
            t::MessageMediaWebPage {
                force_large_media: true,
                ..raw(page.clone().into())
            }
            .into(),
        );
        let msg = t::Message::from_bytes(&msg.to_bytes()).unwrap();
        let media = msg.media.clone().and_then(super::super::Media::from_raw);
        let converted = super::super::convert_raw_message(
            &msg.into(),
            media.as_ref(),
            None,
            Some(42),
            true,
            false,
        );
        assert_eq!(converted.text, page.url);
        assert!(converted.media.is_none());
        assert_eq!(converted.preview_media_id(), Some(90));
        assert_eq!(
            converted.preview_media().unwrap().resolution,
            Some((1200, 600))
        );
        let card = converted.web_page.unwrap();
        assert!(card.above && !card.compact());
        assert_eq!(card.data.as_ref().unwrap().title, "A link with a title");
        let stored = serde_json::to_vec(&card).unwrap();
        assert_eq!(
            serde_json::from_slice::<WebPagePreview>(&stored)
                .unwrap()
                .data
                .unwrap()
                .image
                .unwrap()
                .id,
            90
        );
    }

    #[test]
    fn web_page_embedded_video_wins_over_poster_even_without_a_document_thumb() {
        let mut page = photo_page();
        page.r#type = Some("video".into());
        page.duration = Some(11);
        let poster = content(&page).unwrap();
        assert!(poster.video_poster);
        assert_eq!(poster.image.unwrap().duration, Some(11.));
        page.document = Some(t::Document {
            id: 111, access_hash: 1, file_reference: vec![1], date: 1, dc_id: 2,
            mime_type: "video/mp4".into(), size: 471300, thumbs: None, video_thumbs: None,
            attributes: vec![t::DocumentAttributeVideo {
                round_message: false, supports_streaming: true, nosound: false, duration: 10.7,
                w: 720, h: 1280, preload_prefix_size: None, video_start_ts: None, video_codec: None,
            }.into()],
        }.into());
        let parsed = content(&page).unwrap();
        assert!(!parsed.video_poster && !parsed.default_small);
        let v = parsed.image.unwrap();
        assert_eq!((v.id, v.kind, v.width, v.height), (111, MediaKind::Video, 720, 1280));
        assert_eq!(v.duration, Some(10.7));
        let raw_media = e::MessageMedia::WebPage(raw(page.into()));
        let attachment = super::super::Media::from_raw(raw_media).unwrap();
        let mut cache = super::super::MediaCache::new();
        cache.insert((7, 9), attachment);
        assert_eq!(media_preview(cache.get(&(7, 9)).unwrap()).unwrap().id, 111);
    }

    #[test]
    fn web_page_size_follows_type_origin_and_the_per_message_override() {
        let mut page = photo_page();
        assert!(parse(&raw(page.clone().into()), false).unwrap().compact());
        page.r#type = Some("photo".into());
        assert!(!parse(&raw(page.clone().into()), false).unwrap().compact());
        let compact = |page: t::WebPage| {
            parse(
                &t::MessageMediaWebPage {
                    force_small_media: true,
                    ..raw(page.into())
                },
                false,
            )
            .unwrap()
            .compact()
        };
        assert!(compact(page.clone()));
        page.has_large_media = false;
        assert!(!compact(page.clone()));
        page.r#type = Some("article".into());
        page.site_name = Some("Twitter".into());
        assert!(!parse(&raw(page.clone().into()), false).unwrap().compact());
        page.site_name = Some("X (formerly Twitter)".into());
        assert!(parse(&raw(page.clone().into()), false).unwrap().compact());
        page.title = None;
        page.site_name = None;
        assert_eq!(content(&page).unwrap().site, "Example.org");
    }

    #[test]
    fn web_page_pending_and_empty_have_no_fake_content_and_both_live_updates_resolve() {
        let pending = t::WebPagePending {
            id: 14,
            date: 11,
            url: None,
        };
        assert!(parse(&raw(pending.into()), true).unwrap().data.is_none());
        let empty = t::WebPageEmpty { id: 14, url: None };
        assert!(parse(&raw(empty.clone().into()), false).is_none());
        assert!(matches!(
            resolved(8, &empty.into()),
            Some(Event::WebPageChanged {
                account: 8,
                id: 14,
                data: None
            })
        ));
        for update in [
            t::UpdateWebPage {
                webpage: photo_page().into(),
                pts: 1,
                pts_count: 1,
            }
            .into(),
            t::UpdateChannelWebPage {
                channel_id: 9,
                webpage: photo_page().into(),
                pts: 1,
                pts_count: 1,
            }
            .into(),
        ] {
            assert!(matches!(
                change(8, &update),
                Some(Event::WebPageChanged {
                    account: 8,
                    id: 14,
                    data: Some(_)
                })
            ));
        }
    }
}
