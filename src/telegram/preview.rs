//! Produce a single line for a dialog, a topic or the pinned-message bar.
//! These strings also enter the startup cache. Store no clear text from
//! spoilers, but keep their new UTF-16 positions for the animated cover.
use crate::{
    model::ChatPreviewText,
    text::{
        entities::{Entity, EntityKind},
        offsets::Utf16Range,
    },
};
use grammers_tl_types::{enums as e, types as t};

pub(super) fn blurred_thumbnail(
    media: &super::Media,
    web_page: bool,
) -> Option<std::sync::Arc<image::RgbaImage>> {
    use grammers_client::media::{Downloadable, Media, PhotoSize};
    let sizes = match media {
        Media::Photo(photo)
            if (web_page || photo.raw.spoiler) && photo.raw.ttl_seconds.is_none() =>
        {
            photo.thumbs()
        }
        Media::Document(doc) if (web_page || doc.raw.spoiler) && doc.raw.ttl_seconds.is_none() => {
            doc.thumbs()
        }
        _ => return None,
    };
    // Use only the thumbnail bytes that came with the message. This must
    // neither download the original nor create a readable image in the cache.
    sizes
        .iter()
        .filter(|size| matches!(size, PhotoSize::Stripped(_) | PhotoSize::Cached(_)))
        .filter_map(Downloadable::to_data)
        .find_map(|bytes| super::decode_inline_thumbnail(&bytes))
        .map(|image| std::sync::Arc::new(image.thumbnail(40, 40).blur(2.).into_rgba8()))
}

pub(super) fn line(m: &t::Message) -> (String, ChatPreviewText) {
    use EntityKind::*;
    let rich = m.rich_message.as_ref().map(super::rich_message::parse);
    let mut style = ChatPreviewText::default();
    let text = if let Some(body) = rich
        .as_ref()
        .map(|p| &p.body)
        .filter(|b| !b.text.is_empty())
    {
        add_entities(&mut style, &body.entities);
        &body.text
    } else {
        // DialogsPreviewText accepts a smaller set than the message itself.
        // In particular no raw URL or mention metadata should reach the cache.
        for entity in m.entities.iter().flatten() {
            let (Ok(offset), Ok(length)) = (entity.offset().try_into(), entity.length().try_into())
            else {
                continue;
            };
            let range = Utf16Range::new(offset, length);
            let kind = match entity {
                e::MessageEntity::Spoiler(_) => {
                    style.spoilers.push(range);
                    continue;
                }
                e::MessageEntity::Italic(_) => Italic,
                e::MessageEntity::Underline(_) => Underline,
                e::MessageEntity::Strike(_) => Strike,
                e::MessageEntity::Code(_) | e::MessageEntity::Pre(_) => Code,
                e::MessageEntity::CustomEmoji(d) if d.document_id != 0 => CustomEmoji {
                    document_id: d.document_id,
                },
                _ => continue,
            };
            style.formatting.push(Entity::new(kind, range));
        }
        &m.message
    };
    // HistoryItem::SpoilerLoginCode, enabled in Dialogs::MessageView.
    if !m.out
        && let e::Peer::User(user) = &m.peer_id
    {
        let min = match user.user_id {
            777000 => Some(5),
            489000 => Some(4),
            _ => None,
        };
        if let Some(code) = min.and_then(|min| login_code(text, min)) {
            style.spoilers.push(code);
        }
    }
    masked_line(text, style)
}

fn add_entities(style: &mut ChatPreviewText, entities: &[Entity]) {
    use EntityKind::*;
    for entity in entities {
        let kind = match entity.kind {
            Spoiler => {
                style.spoilers.push(entity.range);
                continue;
            }
            Pre { .. } => Code,
            Italic | Strike | Underline | Code | CustomEmoji { .. } => entity.kind.clone(),
            _ => continue,
        };
        style.formatting.push(Entity::new(kind, entity.range));
    }
}

pub(super) fn quote(text: &str, entities: &[Entity]) -> (String, ChatPreviewText) {
    let mut style = ChatPreviewText::default();
    add_entities(&mut style, entities);
    masked_line(text, style)
}

impl crate::model::Message {
    // HistoryItem::preparePinnedText and Media::*pinnedTextSubstring.
    // Preserve Telegram's short excerpt, including its five-character grace
    // interval, without cutting a UTF-16 surrogate pair or exposing spoilers.
    pub(crate) fn pinned_notice_label(&self) -> (String, bool) {
        use super::settings_security::labels::tr;
        use crate::model::MediaKind;
        if let Some(g) = &self.giveaway {
            return (format!("«{}»", g.title()), true);
        }
        if let Some(media) = &self.media {
            let label = match media.kind {
                _ if media.geo.is_some() => tr("lng_action_pinned_media_location", "геопозицию"),
                MediaKind::Photo => tr("lng_action_pinned_media_photo", "фотографию"),
                MediaKind::Gif | MediaKind::Video if media.round => {
                    tr("lng_action_pinned_media_video_message", "видеосообщение")
                }
                MediaKind::Gif => tr("lng_action_pinned_media_gif", "GIF"),
                MediaKind::Video => tr("lng_action_pinned_media_video", "видео"),
                MediaKind::Sticker => tr("lng_action_pinned_media_sticker", "стикер"),
                MediaKind::Audio if media.voice_waveform.is_some() => {
                    tr("lng_action_pinned_media_voice", "голосовое сообщение")
                }
                MediaKind::Audio => tr("lng_action_pinned_media_audio", "аудиофайл"),
                MediaKind::Document => tr("lng_action_pinned_media_file", "файл"),
            };
            return (label.to_owned(), true);
        }
        let (mut text, _) = quote(&self.formatted.text, &self.formatted.entities);
        if self.poll.is_some() || self.checklist.is_some() || self.is_dice {
            return (format!("«{text}»"), true);
        }
        if text.encode_utf16().take(22).count() > 21 {
            let mut length = 0;
            if let Some((i, _)) = text.char_indices().find(|(_, ch)| {
                length += ch.len_utf16();
                length > 16
            }) {
                text.truncate(i);
                text.push('…');
            }
        }
        (text, false)
    }
}

fn login_code(text: &str, min: usize) -> Option<Utf16Range> {
    let mut previous = ' ';
    for (start, c) in text.char_indices() {
        let eligible = !previous.is_alphanumeric() && !matches!(previous, '_' | '-' | '#');
        previous = c;
        if !eligible || !c.is_ascii_digit() {
            continue;
        }
        let candidate = text[start..]
            .as_bytes()
            .iter()
            .take(8)
            .take_while(|&&b| b.is_ascii_digit() || b == b'-')
            .copied();
        let length = candidate
            .enumerate()
            .filter(|(_, b)| b.is_ascii_digit())
            .map(|(i, _)| i + 1)
            .last()?;
        if length >= min {
            return Some(Utf16Range::new(
                text[..start].encode_utf16().count(),
                length,
            ));
        }
    }
    None
}

fn masked_line(text: &str, mut style: ChatPreviewText) -> (String, ChatPreviewText) {
    let mut ranges = std::mem::take(&mut style.spoilers);
    if ranges.is_empty() && style.formatting.is_empty() {
        return (text.split_whitespace().collect::<Vec<_>>().join(" "), style);
    }
    // Map UTF-16 boundaries through collapsed whitespace and one bullet per
    // hidden scalar (including surrogate pairs). Only build it for styled rows.
    let mut boundaries = (!style.formatting.is_empty()).then(|| vec![0usize]);
    ranges.sort_unstable_by_key(|range| range.offset);
    let mut ranges = ranges.into_iter().filter(|r| r.length > 0).peekable();
    let mut result = String::with_capacity(text.len());
    let mut hidden = Vec::<Utf16Range>::new();
    let (mut input, mut output) = (0, 0);
    let mut space = false;
    for c in text.chars() {
        let start = input;
        input += c.len_utf16();
        if c.is_whitespace() {
            space = !result.is_empty();
            if let Some(map) = &mut boundaries {
                map.push(output + usize::from(space));
            }
            continue;
        }
        while ranges
            .peek()
            .is_some_and(|r| r.offset.saturating_add(r.length) <= start)
        {
            ranges.next();
        }
        let concealed = ranges.peek().is_some_and(|r| r.offset < input);
        if space {
            result.push(' ');
            output += 1;
        }
        if concealed {
            if let Some(tail) = hidden
                .last_mut()
                .filter(|r| r.offset + r.length + usize::from(space) == output)
            {
                tail.length += 1 + usize::from(space);
            } else {
                hidden.push(Utf16Range::new(output, 1));
            }
            result.push('•');
            output += 1;
        } else {
            result.push(c);
            output += c.len_utf16();
        }
        if let Some(map) = &mut boundaries {
            if c.len_utf16() == 2 {
                map.push(usize::MAX);
            }
            map.push(output);
        }
        space = false;
    }
    if let Some(map) = boundaries {
        style.formatting.retain_mut(|e| {
            let Some(&start) = map.get(e.range.offset) else {
                return false;
            };
            let Some(&end) = e.range.end().and_then(|at| map.get(at)) else {
                return false;
            };
            if start >= output || end == usize::MAX || start >= end {
                return false;
            }
            e.range = Utf16Range::new(start, end.min(output) - start);
            // Neither request nor render documents covered by a spoiler.
            !matches!(e.kind, EntityKind::CustomEmoji { .. })
                || !hidden.iter().any(|s| s.intersection(e.range).is_some())
        });
    }
    style.spoilers = hidden;
    (result, style)
}

// HistoryItem::isPostHidingAuthor, computeDisplayFrom and toPreview.
// A broadcast with signature profiles can have an explicit sender or a
// post made under the channel's own name. A text signature isn't a peer.
pub(super) fn author<'a>(
    chat: &crate::model::Chat,
    m: &'a t::Message,
    profiles: bool,
) -> (Option<&'a e::Peer>, Option<&'a str>, bool) {
    use crate::model::ChatKind;
    let from = m.fwd_from.as_ref().map(|e::MessageFwdHeader::Header(h)| h);
    let original = chat.kind == ChatKind::Saved
        || matches!(chat.id, 1271266957 | 489000)
        || from.is_some_and(|h| h.imported);
    let nested = from.is_some_and(|h| h.saved_from_id.is_some() || h.saved_from_name.is_some());
    let arrow = from.is_some() && (!original || nested);
    if m.post && chat.broadcast && !profiles {
        return (None, None, arrow);
    }
    if chat.kind == ChatKind::Group
        && let Some(sender @ e::Peer::Channel(_)) = from.and_then(|h| h.saved_from_peer.as_ref())
    {
        return (Some(sender), None, arrow);
    }
    if original && let Some(h) = from {
        return if nested {
            (
                h.saved_from_id.as_ref(),
                h.saved_from_name.as_deref(),
                arrow,
            )
        } else {
            (h.from_id.as_ref(), h.from_name.as_deref(), arrow)
        };
    }
    match chat.kind {
        ChatKind::Group => (m.from_id.as_ref(), chat.outgoing.then_some("Вы"), arrow),
        ChatKind::Channel => (Some(m.from_id.as_ref().unwrap_or(&m.peer_id)), None, arrow),
        _ => (None, None, arrow),
    }
}
