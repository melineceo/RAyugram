use anyhow::{Result, ensure};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

#[derive(Clone, Copy, Debug, Default)]
pub struct SendOptions {
    pub silent: bool,
    pub scheduled: bool,
}

impl SendOptions {
    fn date(self, delay: i64) -> Option<i32> {
        self.scheduled
            .then(|| (chrono::Utc::now().timestamp() + delay).min(i64::from(i32::MAX)) as i32)
    }
}

fn reply_request(
    peer: PeerRef,
    id: i32,
    text: &str,
    random_id: i64,
) -> Result<tl::functions::messages::SendMessage> {
    let formatted = crate::text::composer::parse_outgoing(text.trim());
    let text = formatted.text.as_str();
    ensure!(
        id > 0 && !text.is_empty() && text.encode_utf16().count() <= 4096,
        "Некорректный текст ответа на историю"
    );
    Ok(tl::functions::messages::SendMessage {
        peer: peer.into(),
        reply_to: Some(
            tl::types::InputReplyToStory {
                peer: peer.into(),
                story_id: id,
            }
            .into(),
        ),
        random_id,
        message: text.into(),
        silent: false,
        no_webpage: false,
        background: false,
        clear_draft: false,
        entities: crate::telegram::entities::to_tl(&formatted),
        reply_markup: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_floodskip: false,
        allow_paid_stars: None,
        suggested_post: None,
        rich_message: None,
    })
}
pub async fn reply(
    client: &Client,
    peer: PeerRef,
    id: i32,
    text: &str,
    options: SendOptions,
) -> Result<()> {
    let random_id = uuid::Uuid::new_v4().as_u64_pair().1 as i64;
    let mut request = reply_request(peer, id, text, random_id)?;
    check_reply(client, peer, id).await?;
    request.silent = options.silent;
    request.schedule_date = options.date(12);
    client.invoke(&request).await?;
    Ok(())
}
fn reaction(liked: bool) -> tl::enums::Reaction {
    if liked {
        tl::types::ReactionEmoji {
            emoticon: "❤".into(),
        }
        .into()
    } else {
        tl::enums::Reaction::Empty
    }
}
pub async fn like(client: &Client, peer: PeerRef, id: i32, liked: bool) -> Result<()> {
    ensure!(id > 0, "Некорректная история");
    client
        .invoke(&tl::functions::stories::SendReaction {
            peer: peer.into(),
            story_id: id,
            reaction: reaction(liked),
            add_to_recent: false,
        })
        .await?;
    Ok(())
}
#[test]
fn story_replies_and_likes_use_story_specific_telegram_requests() {
    use grammers_session::types::{PeerAuth, PeerId};
    let peer = PeerRef {
        id: PeerId::user(243).unwrap(),
        auth: PeerAuth::default(),
    };
    let request = reply_request(peer, 44, " Ответ ", 123).unwrap();
    assert_eq!(request.message, "Ответ");
    assert_eq!(request.random_id, 123);
    assert!(!request.clear_draft);
    assert!(
        matches!(request.reply_to,Some(tl::enums::InputReplyTo::Story(s)) if s.story_id==44 && s.peer==request.peer)
    );
    assert!(matches!(reaction(true),tl::enums::Reaction::Emoji(e) if e.emoticon=="❤"));
    assert!(matches!(reaction(false), tl::enums::Reaction::Empty));
    assert!(reply_request(peer, 44, " ", 1).is_err());
}

#[derive(Debug, Clone)]
pub enum Attachment {
    Photo(std::path::PathBuf),
    File(std::path::PathBuf),
    Voice(crate::media::voice::Recording),
}
async fn check_reply(client: &Client, peer: PeerRef, id: i32) -> Result<()> {
    let (_, users, chats) = super::fetch(client, peer, id).await?;
    ensure!(
        super::reply_allowed(client, peer, &users, &chats).await,
        "Ответы на эту историю недоступны"
    );
    Ok(())
}
fn media_request(
    target: PeerRef,
    reply_to: Option<tl::enums::InputReplyTo>,
    media: tl::enums::InputMedia,
    text: &str,
) -> tl::functions::messages::SendMedia {
    tl::functions::messages::SendMedia {
        peer: target.into(),
        reply_to,
        media,
        message: text.into(),
        random_id: uuid::Uuid::new_v4().as_u64_pair().1 as i64,
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        reply_markup: None,
        entities: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
    }
}
pub async fn reply_media(
    client: &Client,
    peer: PeerRef,
    id: i32,
    text: &str,
    attachment: Attachment,
    options: SendOptions,
) -> Result<()> {
    let caption = crate::text::composer::parse_outgoing(text);
    ensure!(
        caption.text.encode_utf16().count() <= 1024,
        "Слишком длинная подпись"
    );
    check_reply(client, peer, id).await?;
    let delay = match &attachment {
        Attachment::Photo(path) | Attachment::File(path) => {
            let metadata = tokio::fs::metadata(path).await?;
            ensure!(
                metadata.is_file()
                    && (1..=crate::telegram::MAX_ATTACHMENT_BYTES).contains(&metadata.len()),
                "Неверный размер вложения"
            );
            // AyuGram getScheduleTime(sumSize).
            13 + ((metadata.len() * 7).div_ceil(10 * 1024 * 1024) as i64).max(6)
        }
        Attachment::Voice(_) => 17,
    };
    let media: tl::enums::InputMedia = match attachment {
        Attachment::Photo(path) => tl::types::InputMediaUploadedPhoto {
            file: client.upload_file(path).await?.raw,
            spoiler: false,
            stickers: None,
            ttl_seconds: None,
            live_photo: false,
            video: None,
        }
        .into(),
        Attachment::File(path) => {
            let name = path
                .file_name()
                .ok_or_else(|| anyhow::anyhow!("Некорректное имя файла"))?
                .to_string_lossy()
                .into_owned();
            tl::types::InputMediaUploadedDocument {
                file: client.upload_file(path).await?.raw,
                mime_type: "application/octet-stream".into(),
                attributes: vec![tl::types::DocumentAttributeFilename { file_name: name }.into()],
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
        }
        Attachment::Voice(recording) => {
            let packet =
                tokio::task::spawn_blocking(move || crate::media::voice::encode(recording))
                    .await??;
            let size = packet.ogg.len();
            let file = client
                .upload_stream(
                    &mut std::io::Cursor::new(packet.ogg),
                    size,
                    "voice.ogg".into(),
                )
                .await?;
            grammers_client::media::InputAudio::new(file)
                .mime_type("audio/ogg")
                .voice(true)
                .duration(std::time::Duration::from_secs(packet.duration.max(0) as u64))
                .waveform(Some(packet.waveform))
                .into()
        }
    };
    let reply = tl::types::InputReplyToStory {
        peer: peer.into(),
        story_id: id,
    }
    .into();
    let mut request = media_request(peer, Some(reply), media, &caption.text);
    request.entities = crate::telegram::entities::to_tl(&caption);
    request.silent = options.silent;
    request.schedule_date = options.date(delay);
    client.invoke(&request).await?;
    Ok(())
}
