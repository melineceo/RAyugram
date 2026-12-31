use super::*;
use tl::{enums, functions, types};

pub(super) async fn intro_sticker(
    client: &Client,
    document: Option<enums::Document>,
) -> Result<Reply> {
    use super::super::{media, stickers};
    let document = match document {
        Some(document) => document,
        None => {
            let enums::messages::Stickers::Stickers(data) = client
                .invoke(&functions::messages::GetStickers {
                    emoticon: "👋⭐️".into(),
                    hash: 0,
                })
                .await?
            else {
                bail!("Telegram не прислал стикеры для приветствия");
            };
            let mut pool = data.stickers;
            ensure!(
                !pool.is_empty(),
                "Telegram не прислал стикеры для приветствия"
            );
            let index = (uuid::Uuid::new_v4().as_u64_pair().1 % pool.len() as u64) as usize;
            pool.swap_remove(index)
        }
    };
    let document = media::from_raw_document(document);
    let decoded = match stickers::original(client, &document, 112).await {
        Some((_, decoded)) => decoded,
        None => stickers::thumbnail(client, &document, 112)
            .await
            .context("Не удалось загрузить стикер")?,
    };
    Ok(Reply::BusinessIntroSticker(decoded.into()))
}

pub(super) async fn intro_sets(client: &Client) -> Result<Reply> {
    let enums::messages::AllStickers::Stickers(data) = client
        .invoke(&functions::messages::GetAllStickers { hash: 0 })
        .await?
    else {
        bail!("Telegram не вернул наборы стикеров")
    };
    Ok(Reply::BusinessIntroSets(
        data.sets
            .into_iter()
            .filter_map(|enums::StickerSet::Set(set)| {
                (!set.archived && !set.masks && !set.emojis).then_some(set)
            })
            .collect(),
    ))
}

pub(super) async fn intro_set(client: &Client, id: i64, access_hash: i64) -> Result<Reply> {
    let enums::messages::StickerSet::Set(data) = client
        .invoke(&functions::messages::GetStickerSet {
            stickerset: types::InputStickerSetId { id, access_hash }.into(),
            hash: 0,
        })
        .await?
    else {
        bail!("Telegram не вернул стикеры набора")
    };
    Ok(Reply::BusinessIntroSet(id, data.documents))
}

pub(super) async fn timezones(client: &Client) -> Result<Reply> {
    Ok(Reply::BusinessTimezones(timezone_list(client).await?))
}

pub(in crate::telegram) async fn timezone_list(client: &Client) -> Result<Vec<types::Timezone>> {
    let enums::help::TimezonesList::List(result) = client
        .invoke(&functions::help::GetTimezonesList { hash: 0 })
        .await?
    else {
        bail!("Telegram не вернул часовые пояса");
    };
    let mut zones: Vec<_> = result
        .timezones
        .into_iter()
        .map(|enums::Timezone::Timezone(zone)| zone)
        .collect();
    zones.sort_by(|a, b| (a.utc_offset, &a.name).cmp(&(b.utc_offset, &b.name)));
    Ok(zones)
}

pub(super) async fn save_hours(
    client: &Client,
    hours: Option<types::BusinessWorkHours>,
) -> Result<Reply> {
    ensure!(
        client
            .invoke(&functions::account::UpdateBusinessWorkHours {
                business_work_hours: hours.clone().map(Into::into),
            })
            .await?,
        "Telegram не сохранил часы работы"
    );
    Ok(Reply::WorkHours(hours))
}

pub(super) async fn quick_replies(client: &Client) -> Result<Reply> {
    let enums::messages::QuickReplies::Replies(result) = client
        .invoke(&functions::messages::GetQuickReplies { hash: 0 })
        .await?
    else {
        bail!("Telegram не вернул список быстрых ответов");
    };
    Ok(Reply::QuickReplies(
        result
            .quick_replies
            .into_iter()
            .map(|enums::QuickReply::Reply(row)| QuickReply {
                id: row.shortcut_id,
                name: row.shortcut,
                count: row.count,
            })
            .collect(),
    ))
}

pub(super) async fn quick_messages(client: &Client, id: i32) -> Result<Reply> {
    let messages = match client
        .invoke(&functions::messages::GetQuickReplyMessages {
            shortcut_id: id,
            id: None,
            hash: 0,
        })
        .await?
    {
        enums::messages::Messages::Messages(x) => x.messages,
        enums::messages::Messages::Slice(x) => x.messages,
        enums::messages::Messages::ChannelMessages(x) => x.messages,
        enums::messages::Messages::NotModified(_) => bail!("Telegram не вернул сообщения"),
    };
    let mut messages: Vec<_> = messages
        .into_iter()
        .filter_map(|message| {
            let enums::Message::Message(message) = message else {
                return None;
            };
            let attachment = match message.media {
                Some(enums::MessageMedia::Photo(_)) => Some("Фотография".into()),
                Some(enums::MessageMedia::Document(doc)) => doc
                    .document
                    .map(super::super::media::from_raw_document)
                    .and_then(|document| document.name().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .or_else(|| Some("Файл".into())),
                _ => None,
            };
            Some(QuickMessage {
                id: message.id,
                text: message.message,
                entities: message.entities.unwrap_or_default(),
                attachment,
            })
        })
        .collect();
    messages.sort_by_key(|message| message.id);
    Ok(Reply::QuickReplyMessages(id, messages))
}

pub(crate) fn valid_shortcut(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= 32
        && name.chars().all(|ch| {
            ch.is_alphanumeric()
                || matches!(ch, '_' | '\u{200c}' | '\u{00b7}' | '\u{0d80}'..='\u{0dff}')
        })
}

pub(super) async fn change_quick_reply(client: &Client, change: QuickChange) -> Result<Reply> {
    let peer = enums::InputPeer::PeerSelf;
    match change {
        QuickChange::Add {
            name,
            text,
            entities,
            file,
            random_id,
        } => {
            ensure!(valid_shortcut(&name), "Недопустимое имя быстрого ответа");
            ensure!(
                file.is_some() || !text.trim().is_empty(),
                "Введите сообщение"
            );
            let shortcut = Some(types::InputQuickReplyShortcut { shortcut: name }.into());
            let entities = (!entities.is_empty()).then_some(entities);
            if let Some((path, photo)) = file {
                let metadata = tokio::fs::metadata(&path).await?;
                ensure!(
                    metadata.is_file()
                        && (1..=super::super::MAX_ATTACHMENT_BYTES).contains(&metadata.len()),
                    "Неверный размер файла"
                );
                let name = path
                    .file_name()
                    .context("Неверное имя файла")?
                    .to_string_lossy()
                    .into_owned();
                let file = client.upload_file(&path).await?.raw;
                let media = if photo {
                    types::InputMediaUploadedPhoto {
                        file,
                        spoiler: false,
                        stickers: None,
                        ttl_seconds: None,
                        live_photo: false,
                        video: None,
                    }
                    .into()
                } else {
                    types::InputMediaUploadedDocument {
                        file,
                        mime_type: "application/octet-stream".into(),
                        attributes: vec![
                            types::DocumentAttributeFilename { file_name: name }.into(),
                        ],
                        force_file: true,
                        nosound_video: false,
                        spoiler: false,
                        thumb: None,
                        stickers: None,
                        video_cover: None,
                        video_timestamp: None,
                        ttl_seconds: None,
                    }
                    .into()
                };
                client
                    .invoke(&functions::messages::SendMedia {
                        peer,
                        media,
                        message: text,
                        random_id,
                        entities,
                        quick_reply_shortcut: shortcut,
                        reply_to: None,
                        reply_markup: None,
                        schedule_date: None,
                        schedule_repeat_period: None,
                        send_as: None,
                        effect: None,
                        allow_paid_stars: None,
                        suggested_post: None,
                        silent: false,
                        background: false,
                        clear_draft: false,
                        noforwards: false,
                        update_stickersets_order: false,
                        invert_media: false,
                        allow_paid_floodskip: false,
                    })
                    .await?;
            } else {
                client
                    .invoke(&functions::messages::SendMessage {
                        peer,
                        message: text,
                        random_id,
                        entities,
                        quick_reply_shortcut: shortcut,
                        reply_to: None,
                        reply_markup: None,
                        schedule_date: None,
                        schedule_repeat_period: None,
                        send_as: None,
                        effect: None,
                        allow_paid_stars: None,
                        suggested_post: None,
                        rich_message: None,
                        no_webpage: false,
                        silent: false,
                        background: false,
                        clear_draft: false,
                        noforwards: false,
                        update_stickersets_order: false,
                        invert_media: false,
                        allow_paid_floodskip: false,
                    })
                    .await?;
            }
        }
        QuickChange::Edit {
            shortcut,
            message,
            text,
            entities,
        } => {
            client
                .invoke(&functions::messages::EditMessage {
                    peer,
                    id: message,
                    message: Some(text),
                    entities: Some(entities),
                    quick_reply_shortcut_id: Some(shortcut),
                    no_webpage: false,
                    invert_media: false,
                    media: None,
                    reply_markup: None,
                    schedule_date: None,
                    schedule_repeat_period: None,
                    rich_message: None,
                })
                .await?;
        }
        QuickChange::Rename(id, name) => {
            ensure!(valid_shortcut(&name), "Недопустимое имя быстрого ответа");
            ensure!(
                client
                    .invoke(&functions::messages::EditQuickReplyShortcut {
                        shortcut_id: id,
                        shortcut: name,
                    })
                    .await?,
                "Telegram не переименовал быстрый ответ"
            );
        }
        QuickChange::Delete(id) => {
            ensure!(
                client
                    .invoke(&functions::messages::DeleteQuickReplyShortcut { shortcut_id: id })
                    .await?,
                "Telegram не удалил быстрый ответ"
            );
        }
        QuickChange::DeleteMessage(shortcut, message) => {
            client
                .invoke(&functions::messages::DeleteQuickReplyMessages {
                    shortcut_id: shortcut,
                    id: vec![message],
                })
                .await?;
        }
    }
    Ok(Reply::QuickReplyChanged)
}
