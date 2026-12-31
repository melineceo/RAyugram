use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use grammers_client::{Client, message::Message};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::stickers;
use crate::{media::DecodedMedia, model::MediaKind};

const MAX_PREVIEW_BYTES: usize = 12 * 1024 * 1024;
const WEB_CHUNK: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub query_id: i64,
    pub result_id: String,
}

#[derive(Clone, Debug)]
pub struct Gif {
    pub key: Key,
    pub ratio: f32,
    pub(crate) document: Option<stickers::Item>,
    web: Vec<tl::types::WebDocument>,
    web_dc: i32,
}

#[cfg(test)]
pub(crate) fn test_gif(query_id: i64, result_id: &str) -> Gif {
    Gif {
        key: Key {
            query_id,
            result_id: result_id.to_owned(),
        },
        ratio: 1.5,
        document: None,
        web: Vec::new(),
        web_dc: 0,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub gifs: Vec<Gif>,
    pub next: Option<String>,
}

pub struct Bot {
    peer: PeerRef,
    web_dc: i32,
}

impl Bot {
    pub async fn resolve(client: &Client) -> Result<Self> {
        let tl::enums::Config::Config(config) =
            client.invoke(&tl::functions::help::GetConfig {}).await?;
        let username = config
            .gif_search_username
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .context("В конфигурации Telegram не указан GIF-бот")?;
        let peer = client
            .resolve_username(username)
            .await?
            .context("GIF-бот Telegram недоступен")?;
        ensure!(
            matches!(&peer, grammers_client::peer::Peer::User(user) if matches!(&user.raw, tl::enums::User::User(raw) if raw.bot)),
            "Источник поиска GIF не является ботом"
        );
        let peer = peer
            .to_ref()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .context("GIF-бот Telegram недоступен")?;
        Ok(Self {
            peer,
            web_dc: config.webfile_dc_id,
        })
    }
}

#[cfg(test)]
#[test]
fn parser_carries_result_and_query_identity_and_ignores_other_inline_types() {
    let raw = |kind: &str| {
        tl::types::BotInlineResult {
            id: "gif-result".into(),
            r#type: kind.to_owned(),
            title: None,
            description: None,
            url: None,
            thumb: None,
            content: Some(
                tl::types::WebDocument {
                    url: "https://example.invalid/gif".into(),
                    access_hash: 7,
                    size: 512,
                    mime_type: "video/mp4".into(),
                    attributes: vec![
                        tl::types::DocumentAttributeImageSize { w: 320, h: 160 }.into(),
                    ],
                }
                .into(),
            ),
            send_message: tl::types::BotInlineMessageMediaAuto {
                invert_media: false,
                message: String::new(),
                entities: None,
                reply_markup: None,
            }
            .into(),
        }
        .into()
    };
    let gif = parse(raw("gif"), 987, 4).unwrap();
    assert_eq!(
        gif.key,
        Key {
            query_id: 987,
            result_id: "gif-result".into()
        }
    );
    assert_eq!(gif.ratio, 2.0);
    assert_eq!(gif.web[0].access_hash, 7);
    assert_eq!(gif.web_dc, 4);
    assert!(parse(raw("article"), 987, 4).is_none());
}

pub async fn search(
    client: &Client,
    bot: &Bot,
    chat: PeerRef,
    query: String,
    offset: String,
) -> Result<Page> {
    let tl::enums::messages::BotResults::Results(result) = client
        .invoke(&tl::functions::messages::GetInlineBotResults {
            bot: bot.peer.into(),
            peer: chat.into(),
            geo_point: None,
            query,
            offset: offset.clone(),
        })
        .await?;
    let gifs = result
        .results
        .into_iter()
        .filter_map(|raw| parse(raw, result.query_id, bot.web_dc))
        .collect::<Vec<_>>();
    let next = result
        .next_offset
        .filter(|next| !gifs.is_empty() && !next.is_empty() && *next != offset);
    Ok(Page { gifs, next })
}

fn parse(raw: tl::enums::BotInlineResult, query_id: i64, web_dc: i32) -> Option<Gif> {
    let (id, kind, document, web, ratio) = match raw {
        tl::enums::BotInlineResult::BotInlineMediaResult(raw) => {
            let ratio = raw.document.as_ref().and_then(|doc| match doc {
                tl::enums::Document::Document(doc) => aspect(&doc.attributes),
                tl::enums::Document::Empty(_) => None,
            });
            (
                raw.id,
                raw.r#type,
                raw.document.and_then(stickers::Item::from_raw),
                Vec::new(),
                ratio,
            )
        }
        tl::enums::BotInlineResult::Result(raw) => {
            let web = [raw.content, raw.thumb]
                .into_iter()
                .flatten()
                .filter_map(|item| match item {
                    tl::enums::WebDocument::Document(doc) => Some(doc),
                    tl::enums::WebDocument::NoProxy(_) => None,
                })
                .collect::<Vec<_>>();
            let ratio = web.iter().find_map(|doc| aspect(&doc.attributes));
            (raw.id, raw.r#type, None, web, ratio)
        }
    };
    (kind == "gif" && !id.is_empty()).then_some(Gif {
        key: Key {
            query_id,
            result_id: id,
        },
        ratio: ratio.filter(|r|r.is_finite()&&*r>0.).unwrap_or(1.),
        document,
        web,
        web_dc,
    })
}

fn aspect(attributes: &[tl::enums::DocumentAttribute]) -> Option<f32> {
    attributes.iter().find_map(|attribute| {
        let (width, height) = match attribute {
            tl::enums::DocumentAttribute::Video(value) => (value.w, value.h),
            tl::enums::DocumentAttribute::ImageSize(value) => (value.w, value.h),
            _ => return None,
        };
        (width > 0 && height > 0).then(|| width as f32 / height as f32)
    })
}

pub async fn preview(client: &Client, gif: Gif) -> Result<Arc<DecodedMedia>> {
    if let Some(item) = gif.document {
        return stickers::preview(client, item, |_| {}).await;
    }
    for web in gif.web {
        let mime = web.mime_type.clone();
        if !matches!(
            mime.as_str(),
            "video/mp4" | "image/gif" | "image/jpeg" | "image/png" | "image/webp"
        ) {
            continue;
        }
        let Ok(Ok(bytes)) = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            web_preview(client, gif.web_dc, web),
        )
        .await
        else {
            continue;
        };
        let decoded = tokio::task::spawn_blocking(move || {
            if mime == "video/mp4" {
                stickers::video::decode(&bytes, 144).ok()
            } else {
                crate::media::decode(
                    &bytes,
                    if mime == "image/gif" {
                        MediaKind::Gif
                    } else {
                        MediaKind::Photo
                    },
                )
                .map(|media| stickers::compact(media, 144))
            }
        })
        .await?;
        if let Some(decoded) = decoded {
            return Ok(Arc::new(decoded));
        }
    }
    anyhow::bail!("У результата нет доступной миниатюры")
}

pub(super) async fn web_preview(client: &Client, dc: i32, web: tl::types::WebDocument) -> Result<Vec<u8>> {
    let size = usize::try_from(web.size)?;
    ensure!(
        dc > 0 && size > 0 && size <= MAX_PREVIEW_BYTES,
        "Миниатюра GIF слишком большая"
    );
    let location: tl::enums::InputWebFileLocation = tl::types::InputWebFileLocation {
        url: web.url,
        access_hash: web.access_hash,
    }
    .into();
    let mut bytes = Vec::with_capacity(size);
    while bytes.len() < size {
        let tl::enums::upload::WebFile::File(block) = client
            .invoke_in_dc(
                dc,
                &tl::functions::upload::GetWebFile {
                    location: location.clone(),
                    offset: bytes.len() as i32,
                    limit: WEB_CHUNK as i32,
                },
            )
            .await?;
        ensure!(
            usize::try_from(block.size).ok() == Some(size)
                && !block.bytes.is_empty()
                && bytes.len() + block.bytes.len() <= size,
            "Некорректный ответ на запрос миниатюры GIF"
        );
        bytes.extend(block.bytes);
    }
    Ok(bytes)
}

pub async fn send(
    client: &Client,
    peer: PeerRef,
    key: Key,
    target:super::attachments::Target,
    direct:Option<tl::enums::InputPeer>,
    details:Option<super::reply::Details>,
    schedule_date:Option<i32>,
    silent: bool,
) -> Result<Option<Message>> {
    target.check_date(schedule_date,None).map_err(anyhow::Error::msg)?;
    let random_id = uuid::Uuid::new_v4().as_u128() as i64;
    let mut reply_to=if let Some(peer)=direct{Some(super::saved::direct_reply(peer,target.reply))}
        else{super::forum::reply(target.topic.unwrap_or(super::forum::GENERAL),target.reply)};
    super::reply::Details::apply(details.as_ref(),target.chat,&mut reply_to).map_err(anyhow::Error::msg)?;
    let result = client
        .invoke(&tl::functions::messages::SendInlineBotResult {
            silent,
            background: false,
            clear_draft: !target.queue,
            hide_via: true,
            peer: peer.into(),
            reply_to,
            random_id,
            query_id: key.query_id,
            id: key.result_id,
            schedule_date,
            send_as: target.send_as().map_err(anyhow::Error::msg)?,
            quick_reply_shortcut: None,
            allow_paid_stars: None,
        })
        .await?;
    let updates = match result {
        tl::enums::Updates::Updates(result) => result.updates,
        tl::enums::Updates::Combined(result) => result.updates,
        tl::enums::Updates::UpdateShort(result) => vec![result.update],
        tl::enums::Updates::UpdateShortSentMessage(result) => {
            if schedule_date.is_some() {
                return Ok(None);
            }
            return Ok(client
                .get_messages_by_id(peer, &[result.id])
                .await
                .ok()
                .and_then(|messages| messages.into_iter().flatten().next()));
        }
        _ => return Ok(None),
    };
    let id = updates.iter().find_map(|update| match update {
        tl::enums::Update::MessageId(message) if message.random_id == random_id => Some(message.id),
        _ => None,
    });
    if let Some(id) = id
        && schedule_date.is_none()
    {
        return Ok(client
            .get_messages_by_id(peer, &[id])
            .await
            .ok()
            .and_then(|messages| messages.into_iter().flatten().next()));
    }
    Ok(None)
}
