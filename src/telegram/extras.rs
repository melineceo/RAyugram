//! Requests that depend on optional AyuGram controls. No interactive action is
//! made just because its entry point became visible.
pub mod attach;
pub(crate) mod style;
use super::{Client, Peer, PeerRef, SqliteSession, discovery_chat, stickers::Item, story_peer, tl};
use crate::model::Chat;
use anyhow::{Context, Result};
use chrono::Datelike;
use tl::{enums as e, functions as f, types as t};

#[derive(Clone, Debug)]
pub struct Bot {
    pub id: i64,
    pub title: String,
    pub input: e::InputUser,
    pub disclaimer: bool,
}
#[derive(Clone, Debug)]
pub struct Repeat {
    pub chat: i64,
    pub message: i32,
    pub topic: Option<i32>,
    pub reply: Option<i32>,
    pub no_quote: bool,
    pub schedule: Option<i32>,
    pub silent: bool,
}
#[derive(Clone, Debug)]
pub struct MusicLoad {
    pub progress: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub cancel: tokio::sync::watch::Receiver<()>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverPolicy {
    /// A chat message may have restrictions. Keep its thumbnail in memory.
    Message,
    /// A profile playlist, or a profile whose download rule allows its cover.
    Profile,
    /// A profile whose file size or preferences block a network request.
    CacheOnly,
}

#[derive(Clone, Debug)]
pub enum Request {
    Keyboard(super::bots::Request),
    Author(i64, i64, String),
    Repeat(Repeat),
    Similar(i64),
    Sponsored(i64),
    Seen(Vec<u8>),
    Click(Vec<u8>),
    Drawer,
    MenuIcon(u64, i64, e::Document),
    RemoveBot(Bot),
    Launch(Bot, bool, String),
    Greeting,
    Cover(u64,e::Document,CoverPolicy),
    Music(u64,e::Document,MusicLoad),
    ComposeInfo(i64),
    Preview(u64,u64,String),
    Tones,
    ApplyStyle(style::Apply),
    Rewrite(i64, Option<i32>, String, e::AiComposeTone),
}
impl Request {
    pub(super) fn cover_source(
        &self,
        account: i64,
        cache: &crate::storage::cache::Store,
    ) -> Option<crate::storage::cache::Source> {
        match self {
            Self::Cover(_, e::Document::Document(doc), CoverPolicy::Profile | CoverPolicy::CacheOnly) =>
                cache.cover(account, doc.id, doc.size),
            _ => None,
        }
    }
    pub fn peer(&self) -> i64 {
        match self {
            Self::Keyboard(r) => r.chat(),
            Self::Author(_, id, _)
            | Self::Similar(id)
            | Self::Sponsored(id)
            | Self::ComposeInfo(id) => *id,
            Self::Repeat(r) => r.chat,
            _ => 0,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Recommendations {
    pub peers: Vec<Chat>,
    /// messages.chatsSlice can include results unavailable to this account.
    pub more: i32,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Keyboard(super::bots::Reply),
    Unavailable(Request),
    Author(i64, super::channel_tools::DiscussionAuthor),
    Done,
    Joined(i64),
    OtherOnline(i32),
    Delays(i32, i32, i32),
    Similar(i64, Recommendations),
    Sponsored(i64, Option<t::SponsoredMessage>),
    Drawer(attach::Lists),
    RefreshDrawer,
    JoinRequests { chat:i64, count:i32 },
    MenuIcon(u64, i64, Option<eframe::egui::ColorImage>),
    BotRemoved(i64),
    Launch(super::bots::WebApp),
    Greeting(Option<Item>),
    Cover(u64,i64, Option<eframe::egui::ColorImage>),
    Music(u64,i64, std::result::Result<std::sync::Arc<super::stories::VideoFile>,String>),
    ComposeInfo(i64, i32, bool),
    Preview(u64,u64,std::result::Result<Option<Box<crate::model::WebPagePreview>>,()>),
    Tones(Vec<e::AiComposeTone>),
    Styled(u64,u64,style::Outcome),
    Rewrite(i64, Option<i32>, String, String),
}

pub(super) fn repeat_request(peer: PeerRef, r: Repeat) -> f::messages::ForwardMessages {
    f::messages::ForwardMessages {
        from_peer: peer.into(),
        to_peer: peer.into(),
        id: vec![r.message],
        random_id: vec![uuid::Uuid::new_v4().as_u128() as i64],
        drop_author: r.no_quote,
        silent: r.silent,
        schedule_date: r.schedule,
        top_msg_id: r.topic,
        reply_to: r.reply.map(|id| {
            t::InputReplyToMessage {
                reply_to_msg_id: id,
                top_msg_id: r.topic,
                reply_to_peer_id: None,
                quote_text: None,
                quote_entities: None,
                quote_offset: None,
                monoforum_peer_id: None,
                todo_item_id: None,
                poll_option: None,
                quote_rich: None,
            }
            .into()
        }),
        background: false,
        with_my_score: false,
        drop_media_captions: false,
        noforwards: false,
        allow_paid_floodskip: false,
        from_ephemeral: false,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        video_timestamp: None,
        allow_paid_stars: None,
        suggested_post: None,
    }
}
fn web_request(bot: e::InputUser, android: bool, theme: String) -> f::messages::RequestSimpleWebView {
    f::messages::RequestSimpleWebView {
        bot,
        from_switch_webview: false,
        from_side_menu: true,
        compact: false,
        fullscreen: false,
        url: None,
        start_param: None,
        theme_params: Some(t::DataJson { data: theme }.into()),
        platform: if android { "android" } else { "tdesktop" }.into(),
    }
}

pub(super) async fn run(
    client: &Client,
    session: &SqliteSession,
    cached: Option<PeerRef>,
    req: Request,
    art: Option<crate::storage::cache::Source>,
) -> Result<Reply> {
    let peer = || story_peer(session, cached, req.peer());
    Ok(match req {
        Request::Keyboard(r) => Reply::Keyboard(super::bots::run(client, session, cached, r).await),
        Request::Author(chat, id, ref title) => {
            let p = peer().await?;
            Reply::Author(
                chat,
                super::channel_tools::DiscussionAuthor {
                    display: None,
                    id,
                    title: title.clone(),
                    peer: p,
                    status: None,
                },
            )
        }
        Request::Repeat(ref r) => {
            client
                .invoke(&repeat_request(peer().await?, r.clone()))
                .await?;
            Reply::Done
        }
        Request::Similar(chat) => {
            let result = client
                .invoke(&f::channels::GetChannelRecommendations {
                    channel: Some(peer().await?.into()),
                })
                .await?;
            use grammers_session::{Session, types::PeerInfo};
            let (chats, more) = match result {
                e::messages::Chats::Chats(c) => (c.chats, 0),
                e::messages::Chats::Slice(c) => {
                    let more = c.count.saturating_sub(c.chats.len() as i32).max(0);
                    (c.chats, more)
                }
            };
            let mut peers = Vec::with_capacity(chats.len());
            let mut references = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for raw in chats {
                let peer = Peer::from_raw(client, raw);
                let Peer::Channel(channel) = &peer else { continue };
                if !seen.insert(peer.id()) {
                    continue;
                }
                // A recommendation need not be in the dialog list. Keep a
                // usable reference for its avatar and a later history request.
                if !channel.raw.min && channel.raw.access_hash.is_some() {
                    references.push(PeerInfo::from(&peer));
                }
                peers.push(discovery_chat(&peer, peer.name().unwrap_or_default().to_owned()));
            }
            if !references.is_empty() {
                let _ = session.cache_peers(references).await;
            }
            Reply::Similar(chat, Recommendations { peers, more })
        }
        Request::Sponsored(chat) => {
            let result = client
                .invoke(&f::messages::GetSponsoredMessages {
                    peer: peer().await?.into(),
                    msg_id: None,
                })
                .await?;
            Reply::Sponsored(
                chat,
                match result {
                    e::messages::SponsoredMessages::Messages(m) => m
                        .messages
                        .into_iter()
                        .map(|e::SponsoredMessage::Message(m)| m)
                        .find(|m| !m.title.is_empty()),
                    _ => None,
                },
            )
        }
        Request::Seen(random_id) => {
            client
                .invoke(&f::messages::ViewSponsoredMessage { random_id })
                .await?;
            Reply::Done
        }
        Request::Click(random_id) => {
            client
                .invoke(&f::messages::ClickSponsoredMessage {
                    media: false,
                    fullscreen: false,
                    random_id,
                })
                .await?;
            Reply::Done
        }
        Request::Drawer => Reply::Drawer(attach::parse(
            client.invoke(&f::messages::GetAttachMenuBots { hash:0 }).await?)),
        Request::MenuIcon(token,id,doc) => Reply::MenuIcon(token,id,attach::icon(client,doc).await),
        Request::RemoveBot(bot) => {
            anyhow::ensure!(client.invoke(&attach::toggle(&bot,false,false)).await?,"Не удалось убрать бота из меню.");
            Reply::BotRemoved(bot.id)
        }
        Request::Launch(bot, android, theme) => {
            let e::WebViewResult::Url(result) =
                client.invoke(&web_request(bot.input.clone(), android, theme)).await?;
            anyhow::ensure!(
                reqwest::Url::parse(&result.url)
                    .is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some()),
                "Недопустимый адрес приложения"
            );
            Reply::Launch(super::bots::describe(client, bot.input, bot.id, bot.title, true, result).await)
        }
        Request::Greeting => {
            let result = client
                .invoke(&f::messages::GetStickers {
                    emoticon: "👋".into(),
                    hash: 0,
                })
                .await?;
            Reply::Greeting(match result {
                e::messages::Stickers::Stickers(s) => {
                    s.stickers.into_iter().find_map(Item::from_raw)
                }
                _ => None,
            })
        }
        Request::Cover(token,document,policy) => {
            let id = document.id();
            let image = load_cover(art, policy, async {
                use super::media::{self, ThumbnailLadder};
                let doc = media::from_raw_document(document);
                let thumb = ThumbnailLadder::document_cover(&doc)?;
                media::download_thumbnail(client, &thumb, media::MAX_THUMBNAIL_BYTES).await.ok()
            }).await;
            Reply::Cover(token,id,image)
        }
        Request::Music(token,document,mut loading) => {
            use tokio::io::AsyncWriteExt;
            use std::sync::atomic::Ordering;
            let id = document.id();
            let result:Result<_>=async {
                let e::Document::Document(meta)=&document else{anyhow::bail!("Трек недоступен");};
                anyhow::ensure!(super::peer_info::music::metadata(&document).is_some() && meta.size>0, "Трек недоступен");
                let expected = meta.size as u64;
                let extension = match meta.mime_type.as_str() {
                    "audio/mp4" | "audio/x-m4a" => "m4a",
                    "audio/ogg" | "audio/opus" => "ogg",
                    "audio/flac" | "audio/x-flac" => "flac",
                    "audio/wav" | "audio/x-wav" => "wav",
                    "audio/aac" => "aac",
                    _ => "mp3",
                };
                // A single contiguous buffer used to duplicate the entire file in RAM.
                // Dropping the UI's sender (close, skip, account switch) drops the
                // unfinished temporary file as well, even during a stalled RPC.
                let doc=super::media::from_raw_document(document);
                let mut parts=super::media::FileDownload::new(&doc,expected)?;
                let (file, mut stream) = super::stories::temporary_media("music", extension).await?;
                let mut received=0u64;
                loop {
                    let chunk=tokio::select!{
                        biased;
                        _=loading.cancel.changed()=>anyhow::bail!("Загрузка отменена"),
                        part=tokio::time::timeout(std::time::Duration::from_secs(45),parts.next(client))=>part.context("Превышено время ожидания аудио")??,
                    };
                    let Some(bytes)=chunk else {break;};
                    stream.write_all(&bytes).await?;
                    received+=bytes.len() as u64;
                    loading.progress.store(received,Ordering::Relaxed);
                }
                anyhow::ensure!(received==expected,"Аудиофайл загружен не полностью");
                stream.flush().await?;
                Ok(std::sync::Arc::new(file))
            }.await;
            Reply::Music(token,id,result.map_err(|e|e.to_string()))
        }
        Request::ComposeInfo(chat) => {
            let p = peer().await?;
            if chat > 0 {
                let e::users::UserFull::Full(data) = client
                    .invoke(&f::users::GetFullUser { id: p.into() })
                    .await?;
                let e::UserFull::Full(u) = data.full_user;
                let date = chrono::Local::now();
                let birthday = u.birthday.is_some_and(|e::Birthday::Birthday(b)| {
                    b.day == date.day() as i32 && b.month == date.month() as i32
                });
                let all =
                    u.disallowed_gifts
                        .is_some_and(|e::DisallowedGiftsSettings::Settings(d)| {
                            d.disallow_unlimited_stargifts
                                && d.disallow_limited_stargifts
                                && d.disallow_unique_stargifts
                                && d.disallow_premium_gifts
                        });
                Reply::ComposeInfo(
                    chat,
                    u.ttl_period.unwrap_or(0),
                    (u.display_gifts_button || birthday) && !all,
                )
            } else {
                let info = super::peer_info::load(client, p).await?;
                Reply::ComposeInfo(chat, info.ttl_period.unwrap_or(0), false)
            }
        }
        Request::Preview(generation,token,url) => {
            let result = tokio::time::timeout(std::time::Duration::from_secs(12),super::web_page::lookup(client,url)).await.unwrap_or(Err(()));
            Reply::Preview(generation,token,result)
        }
        Request::ApplyStyle(input) => {
            let result=tokio::time::timeout(std::time::Duration::from_secs(45),style::apply(client,&input)).await
                .unwrap_or_else(|_|Err("TIMEOUT".to_string()));
            Reply::Styled(input.generation,input.token,result)
        }
        Request::Tones => {
            let tones = match client.invoke(&f::aicompose::GetTones { hash: 0 }).await? {
                e::aicompose::Tones::Tones(t) => t.tones,
                _ => vec![],
            };
            Reply::Tones(tones)
        }
        Request::Rewrite(chat, topic, text, tone) => {
            let tone = style::input(tone);
            let e::messages::ComposedMessageWithAi::Ai(result) = client
                .invoke(&f::messages::ComposeMessageWithAi {
                    proofread: false,
                    emojify: false,
                    translate_to_lang: None,
                    tone: Some(tone),
                    text: t::TextWithEntities {
                        text: text.clone(),
                        entities: vec![],
                    }
                    .into(),
                })
                .await
                .context("Ошибка ИИ-редактора")?;
            let e::TextWithEntities::Entities(result) = result.result_text;
            Reply::Rewrite(chat, topic, text, result.text)
        }
    })
}

// Rewrite only the optional preview. Keep text and UTF-16 ranges unchanged.
pub(crate) fn preview(message: &crate::text::entities::TextWithEntities) -> Option<String> {
    use crate::text::{entities::EntityKind, offsets::Utf16Map};
    let first = message
        .entities
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::TextUrl { url } => Some(url.as_str()),
            EntityKind::Url => Utf16Map::new(&message.text).slice(e.range).ok(),
            _ => None,
        })
        .or_else(|| {
            message
                .text
                .split_whitespace()
                .find(|w| w.starts_with("https://") || w.starts_with("http://"))
                .map(|w| w.trim_end_matches(['.', ',', '!', '?']))
        })?;
    better_url(first)
}
pub(crate) fn better_url(raw: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = match url.host_str()? {
        "twitter.com" | "x.com" => "fixupx.com".to_owned(),
        host if host == "tiktok.com" || host.ends_with(".tiktok.com") => {
            format!("{}kktiktok.com", host.strip_suffix("tiktok.com")?)
        }
        "www.reddit.com" | "reddit.com" => "vxreddit.com".into(),
        "www.instagram.com" | "instagram.com" => "kkclip.com".into(),
        "www.pixiv.net" | "pixiv.net" => "phixiv.net".into(),
        _ => return None,
    };
    url.set_host(Some(&host)).ok()?;
    Some(url.to_string())
}

async fn load_cover(
    disk: Option<crate::storage::cache::Source>,
    policy: CoverPolicy,
    fetch: impl std::future::Future<Output = Option<Vec<u8>>>,
) -> Option<eframe::egui::ColorImage> {
    use crate::storage::cache::Part;
    if let Some(source) = &disk
        && let Some(bytes) = source.read(Part::Cover).await
        && let Some((image, _)) = decode_cover(bytes).await
    {
        return Some(image);
    }
    if policy == CoverPolicy::CacheOnly {
        return None;
    }
    let (image, bytes) = decode_cover(fetch.await?).await?;
    if let Some(source) = disk {
        source.queue(Part::Cover, &bytes);
    }
    Some(image)
}

async fn decode_cover(bytes: Vec<u8>) -> Option<(eframe::egui::ColorImage, Vec<u8>)> {
    use super::media;
    if bytes.is_empty() || bytes.len() as u64 > media::MAX_THUMBNAIL_BYTES {
        return None;
    }
    tokio::task::spawn_blocking(move || {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(media::MAX_THUMBNAIL_SIDE);
        limits.max_image_height = Some(media::MAX_THUMBNAIL_SIDE);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let img = cover_bitmap(reader.decode().ok()?.into_rgb8());
        let cover = eframe::egui::ColorImage::from_rgb(
            [img.width() as usize, img.height() as usize], &img,
        );
        Some((cover, bytes))
    }).await.ok()?
}

// Palette::Builder::scaleBitmapDown applies Qt FastTransformation. On
// an exact boundary the 16.16 raster scaler uses the preceding pixel.
// A symmetric round-to-nearest moves entire columns across colour buckets.
fn cover_bitmap(img: image::RgbImage) -> image::RgbImage {
    let (width, height) = img.dimensions();
    let area = f64::from(width) * f64::from(height);
    if area <= 112. * 112. {
        return img;
    }
    let scale = (112. * 112. / area).sqrt();
    let dimension = |n| (f64::from(n) * scale).ceil() as u32;
    let (w, h) = (dimension(width), dimension(height));
    let index = |src: u32, dst: u32| {
        let size = u64::from(src) << 16;
        let step = size / u64::from(dst);
        let first = (size - 1) / (2 * u64::from(dst));
        move |x: u32| ((first + u64::from(x) * step) >> 16) as u32
    };
    let x = index(width, w);
    let y = index(height, h);
    image::RgbImage::from_fn(w, h, |i, j| *img.get_pixel(x(i), y(j)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::types::{PeerAuth, PeerId};
    #[test]
    fn cover_palette_samples_the_lower_pixel_at_boundary_coordinates() {
        let colors = |side| image::RgbImage::from_fn(side, side, |x,y|image::Rgb([x as u8, y as u8, 0]));
        let scaled = cover_bitmap(colors(320));
        assert_eq!(scaled.dimensions(), (112, 112));
        assert_eq!(scaled.get_pixel(3, 10).0, [9, 29, 0]);
        assert_eq!(cover_bitmap(colors(224)).get_pixel(3, 10).0, [6, 20, 0]);
        assert_eq!(cover_bitmap(colors(82)), colors(82));
    }

    #[test]
    fn ayu_preview_hosts_keep_paths_and_do_not_change_message() {
        for (src, dest) in [
            ("twitter.com", "fixupx.com"),
            ("x.com", "fixupx.com"),
            ("www.instagram.com", "kkclip.com"),
            ("tiktok.com", "kktiktok.com"),
            ("vm.tiktok.com", "vm.kktiktok.com"),
            ("www.reddit.com", "vxreddit.com"),
            ("pixiv.net", "phixiv.net"),
        ] {
            let raw = format!("https://{src}/a?query=1#ref");
            let expected = format!("https://{dest}/a?query=1#ref");
            assert_eq!(better_url(&raw), Some(expected.clone()));
            let text = format!("🦀 {raw}");
            let parsed = crate::text::composer::parse_outgoing(&text);
            assert_eq!(preview(&parsed), Some(expected));
            assert_eq!(text, parsed.text);
        }
        for url in [
            "https://badx.com/q",
            "https://tiktok.com.invalid",
            "https://notiktok.com",
            "https://user@reddit.com",
            "file:///x.com",
            "https://t.me/test",
            "x.com",
        ] {
            assert!(better_url(url).is_none());
        }
    }
    #[test]
    fn repeat_preserves_topic_reply_and_ghost_flags_without_sending() {
        let peer = PeerRef {
            id: PeerId::channel_unchecked(42),
            auth: PeerAuth::default(),
        };
        for shift in [false, true] {
            let request = repeat_request(
                peer,
                Repeat {
                    chat: -42,
                    message: 15,
                    topic: Some(8),
                    reply: shift.then_some(12),
                    no_quote: shift,
                    schedule: Some(12345),
                    silent: true,
                },
            );
            assert_eq!(request.id, vec![15]);
            assert_eq!(request.top_msg_id, Some(8));
            assert_eq!(request.drop_author, shift);
            assert_eq!(request.reply_to.is_some(), shift);
            assert_eq!(request.schedule_date, Some(12345));
            assert!(request.silent);
            assert_eq!(request.random_id.len(), 1);
        }
    }
    #[test]
    fn drawer_launch_uses_user_selected_platform() {
        for android in [false, true] {
            let req = web_request(
                t::InputUser {
                    user_id: 12,
                    access_hash: 0,
                }
                .into(),
                android,
                "{}".into(),
            );
            assert!(req.theme_params.is_some());
            assert!(req.from_side_menu);
            assert_eq!(req.platform, if android { "android" } else { "tdesktop" });
        }
    }
}

#[tokio::test]
async fn a_blocked_profile_does_not_request_a_missing_thumbnail() {
    let cache_miss = load_cover(None, CoverPolicy::CacheOnly, async {
        panic!("the profile exceeded the file download limit");
    }).await;
    assert!(cache_miss.is_none());
    let invalid = load_cover(None, CoverPolicy::Profile, async { Some(vec![1, 2, 3]) }).await;
    assert!(invalid.is_none());
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(16, 16, image::Rgb([120, 42, 17]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let art = load_cover(None, CoverPolicy::Profile, async { Some(png.into_inner()) })
        .await.unwrap();
    assert_eq!(art.size, [16, 16]);
    assert_eq!(art.pixels[0], eframe::egui::Color32::from_rgb(120, 42, 17));
}
