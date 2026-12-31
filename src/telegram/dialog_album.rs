//! Dialogs normally contain just the last item of a group. As in
//! Histories::requestGroupAround, resolve only groups on visible rows.
use super::{Client, Media, PeerRef, dialog_thumbnail, peer_id, preview, tl};
use crate::model::{Chat, ChatPreviewText, ChatPreviewThumbnail};
use tl::{enums as e, types as t};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub chat: i64,
    pub top: i32,
    pub group: i64,
}

impl Key {
    pub fn for_chat(chat: &Chat) -> Option<Self> {
        let group = chat.preview_style.album_id?;
        (chat.top_message > 0 && group != 0).then_some(Self {
            chat: chat.id,
            top: chat.top_message,
            group,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub text: String,
    pub style: ChatPreviewText,
    pub images: Vec<ChatPreviewThumbnail>,
    pub members: Vec<i32>,
}

pub(super) fn group(m: &t::Message) -> Option<i64> {
    m.grouped_id.filter(|id| {
        *id != 0
            && match &m.media {
                Some(e::MessageMedia::Photo(p)) => p.ttl_seconds.is_none(),
                Some(e::MessageMedia::Document(d)) => d.ttl_seconds.is_none(),
                _ => false,
            }
    })
}

pub(super) async fn load(
    client: &Client,
    peer: PeerRef,
    key: Key,
) -> anyhow::Result<Option<Preview>> {
    let response = client
        .invoke(&tl::functions::messages::GetHistory {
            peer: peer.into(),
            offset_id: key.top,
            offset_date: 0,
            add_offset: -10,
            limit: 19,
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let (messages, _, _) = super::channel_tools::unpack(response);
    Ok(prepare(key, &messages))
}

#[derive(Default)]
struct Counts {
    photos: i64,
    videos: i64,
    audio: i64,
    files: i64,
}

impl Counts {
    fn add(&mut self, media: &Media) {
        use e::DocumentAttribute as Attr;
        let attrs = match media {
            Media::Photo(_) => {
                self.photos += 1;
                return;
            }
            Media::Document(d) => match &d.raw.document {
                Some(e::Document::Document(doc)) => doc.attributes.as_slice(),
                _ => &[],
            },
            _ => return,
        };
        if attrs
            .iter()
            .any(|a| matches!(a, Attr::Video(v) if !v.round_message))
            && !attrs.iter().any(|a| matches!(a, Attr::Animated))
        {
            self.videos += 1;
        } else if attrs
            .iter()
            .any(|a| matches!(a, Attr::Audio(v) if !v.voice))
        {
            self.audio += 1;
        } else {
            self.files += 1;
        }
    }

    fn label(&self) -> String {
        use super::store_settings::bot_payments::label;
        let (key, n, fallback) = match (self.photos, self.videos, self.audio, self.files) {
            (p, v, _, _) if p > 0 && v > 0 => ("lng_in_dlg_media_count", p + v, "{count} медиа"),
            (p, _, _, _) if p > 1 => ("lng_in_dlg_photo_count", p, "{count} фото"),
            (1, _, _, _) => ("lng_in_dlg_photo", 1, "Фотография"),
            (_, v, _, _) if v > 1 => ("lng_in_dlg_video_count", v, "{count} видео"),
            (_, 1, _, _) => ("lng_in_dlg_video", 1, "Видео"),
            (_, _, a, _) if a > 1 => ("lng_in_dlg_audio_count", a, "{count} аудио"),
            (_, _, 1, _) => ("lng_in_dlg_audio", 1, "Голосовое сообщение"),
            (_, _, _, f) if f > 1 => (
                "lng_in_dlg_file_count",
                f,
                super::profile::russian_plural(
                    f,
                    "{count} файл",
                    "{count} файла",
                    "{count} файлов",
                ),
            ),
            _ => ("lng_in_dlg_file", 1, "Файл"),
        };
        label(key, n, fallback, &[])
    }
}

pub(super) fn prepare(key: Key, messages: &[e::Message]) -> Option<Preview> {
    let mut items: Vec<_> = messages
        .iter()
        .filter_map(|item| {
            let e::Message::Message(m) = item else {
                return None;
            };
            (m.id > 0 && peer_id(&m.peer_id) == key.chat && group(m) == Some(key.group))
                .then_some(m)
        })
        .collect();
    items.sort_unstable_by_key(|m| m.id);
    items.dedup_by_key(|m| m.id);
    if items.len() < 2 || !items.iter().any(|m| m.id == key.top) {
        return None;
    }
    let mut result = Preview::default();
    let mut counts = Counts::default();
    let mut captions = 0;
    for m in items {
        let media = Media::from_raw(m.media.clone()?)?;
        counts.add(&media);
        result.members.push(m.id);
        // Only use inline thumbnails, never fetch the original file.
        if result.images.len() < 3
            && let Some(thumb) = dialog_thumbnail(m.id, Some(&media))
        {
            result.images.push(thumb);
        }
        let (text, style) = preview::line(m);
        if !text.is_empty() {
            captions += 1;
            result.text = text;
            result.style = style;
        }
    }
    if captions != 1 {
        result.style = Default::default();
        result.text = counts.label();
        result.style.service = true;
    }
    Some(result)
}
