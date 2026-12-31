//! Telegram Qt 5.1 TextUtilities::SerializeTags. One tag per visible run,
//! with UTF-16 offsets and a backslash between simultaneous formats.
use super::*;
use crate::text::entities::{Entity, MentionData};
use crate::ui::emoji_panel::packs::clipboard as mime;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn text_available() -> bool {
    #[cfg(windows)]
    {
        use clipboard_win::formats::{Format, Unicode};
        Unicode.is_format_avail()
    }
    #[cfg(not(windows))]
    {
        arboard::Clipboard::new().and_then(|mut c| c.get_text()).is_ok()
    }
}

pub(super) fn available() -> bool {
    #[cfg(windows)]
    {
        use clipboard_win::formats::{Bitmap, FileList, Format, Unicode};
        Unicode.is_format_avail() || Bitmap.is_format_avail() || FileList.is_format_avail()
    }
    #[cfg(not(windows))]
    {
        arboard::Clipboard::new().is_ok()
    }
}

fn encode_tag(kind: &EntityKind, account: i64) -> Option<String> {
    use EntityKind::*;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    Some(match kind {
        Bold => "**".into(),
        Italic => "__".into(),
        Strike => "~~".into(),
        Underline => "^^".into(),
        Code => "`".into(),
        Pre { language } => format!("```{language}"),
        Blockquote { collapsed } => if *collapsed { ">^" } else { ">" }.into(),
        Spoiler => "||".into(),
        TextUrl { url } if !url.contains('\\') => url.clone(),
        CustomEmoji { document_id } => format!(
            "custom-emoji://{}?{}",
            *document_id as u64,
            NEXT.fetch_add(1, Ordering::Relaxed)
        ),
        FormattedDate { date, .. } => format!("custom-date://{date}"),
        MentionName(m) if account > 0 => {
            format!("mention://{}.{}:{account}", m.user_id, m.access_hash as u64)
        }
        _ => return None,
    })
}
fn encode(value: &TextWithEntities, account: i64) -> Option<Vec<u8>> {
    if value.entities.is_empty() || value.entities.len() > 4096 {
        return None;
    }
    value.validate().ok()?;
    let mut tags = Vec::new();
    let mut borders = Vec::new();
    for e in &value.entities {
        if let Some(tag) = encode_tag(&e.kind, account) {
            tags.push((e.range, tag));
            borders.extend([e.range.offset, e.range.end()?]);
        }
    }
    borders.sort_unstable();
    borders.dedup();
    let mut data = vec![0; 4];
    let mut count = 0u32;
    for pair in borders.windows(2) {
        let r = Utf16Range::new(pair[0], pair[1] - pair[0]);
        let text = tags
            .iter()
            .filter(|(range, _)| range.contains_range(r))
            .map(|(_, tag)| tag.as_str())
            .collect::<Vec<_>>()
            .join("\\");
        if text.is_empty() {
            continue;
        }
        count += 1;
        for n in [r.offset, r.length, text.encode_utf16().count() * 2] {
            data.extend_from_slice(&u32::try_from(n).ok()?.to_be_bytes());
        }
        for c in text.encode_utf16() {
            data.extend_from_slice(&c.to_be_bytes());
        }
        if data.len() > 4 * 1024 * 1024 {
            return None;
        }
    }
    data[..4].copy_from_slice(&count.to_be_bytes());
    (count > 0).then_some(data)
}

fn decode_tag(tag: &str, account: i64) -> Option<EntityKind> {
    use EntityKind::*;
    Some(match tag {
        "**" => Bold,
        "__" => Italic,
        "^^" => Underline,
        "~~" => Strike,
        "||" => Spoiler,
        ">" | ">^" => Blockquote {
            collapsed: tag == ">^",
        },
        "\x60" => Code,
        _ if tag.starts_with("\x60\x60\x60") => Pre {
            language: tag[3..].chars().take(32).collect(),
        },
        _ if tag.starts_with("custom-emoji://") => {
            let document_id = tag
                .strip_prefix("custom-emoji://")?
                .split('?')
                .next()?
                .parse::<u64>()
                .ok()? as i64;
            if document_id == 0 {
                return None;
            }
            CustomEmoji { document_id }
        }
        _ if tag.starts_with("custom-date://") => {
            let date = tag.strip_prefix("custom-date://")?.parse().ok()?;
            if date <= 0 {
                return None;
            }
            FormattedDate {
                date,
                flags: Default::default(),
            }
        }
        _ if tag.starts_with("mention://") => {
            let (user, me) = tag.strip_prefix("mention://")?.split_once(':')?;
            if account <= 0 || me.parse::<i64>().ok()? != account {
                return None;
            }
            let (id, hash) = user.split_once('.')?;
            let user_id = id.parse().ok()?;
            if user_id <= 0 {
                return None;
            }
            MentionName(MentionData {
                self_id: account,
                user_id,
                access_hash: hash.parse::<u64>().ok()? as i64,
            })
        }
        _ => TextUrl {
            url: dialogs::validated_link(tag)?,
        },
    })
}
fn decode(
    plain: &str,
    mut raw: &[u8],
    account: i64,
    allows: impl Fn(i64, &str) -> bool,
) -> Option<Vec<Entity>> {
    fn word(stream: &mut &[u8]) -> Option<usize> {
        let (a, b) = stream.split_at_checked(4)?;
        *stream = b;
        Some(u32::from_be_bytes(a.try_into().ok()?) as usize)
    }
    let count = word(&mut raw)?;
    if count == 0 || count > 4096 || count > utf16_len(plain) {
        return None;
    }
    let mut entities: Vec<Entity> = Vec::new();
    let mut last = 0;
    let map = Utf16Map::new(plain);
    for _ in 0..count {
        let r = Utf16Range::new(word(&mut raw)?, word(&mut raw)?);
        if r.is_empty() || r.offset < last {
            return None;
        }
        last = r.end()?;
        let shown = map.slice(r).ok()?;
        let size = word(&mut raw)?;
        if size > 65536 || size % 2 != 0 {
            return None;
        }
        let (text, tail) = raw.split_at_checked(size)?;
        raw = tail;
        let all = String::from_utf16(
            &text
                .chunks_exact(2)
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
        .ok()?;
        for tag in all.split('\\').take(16) {
            let Some(kind) = decode_tag(tag, account) else {
                continue;
            };
            if let EntityKind::CustomEmoji { document_id } = kind {
                if !allows(document_id, shown) {
                    continue;
                }
            } else if let Some(previous) = entities
                .iter_mut()
                .rev()
                .take(16)
                .find(|e| e.kind == kind && e.range.end() == Some(r.offset))
            {
                previous.range.length += r.length;
                continue;
            }
            if entities.len() >= 4096 {
                return None;
            }
            entities.push(Entity::new(kind, r));
        }
    }
    Some(entities)
}
pub(in crate::ui) fn copy(ctx: &egui::Context, value: &TextWithEntities, account: i64) {
    #[cfg(test)]
    let _ = account;
    #[cfg(all(windows, not(test)))]
    if let Some(bytes) = encode(value, account)
        && mime::write(&value.text, &bytes).is_some()
    {
        return;
    }
    ctx.copy_text(value.text.clone());
}

/// EditAllowedReactionsBox's field accepts only consecutive custom emoji
/// tags. Plain pasted text and gaps between tags must not replace a selection.
pub(in crate::ui) fn reaction_tags(account:i64, fallback:Option<&str>) -> Option<Vec<i64>> {
    #[cfg(all(windows, not(test)))]
    {
        let text = fallback.map(str::to_owned).or_else(|| arboard::Clipboard::new().ok()?.get_text().ok())?;
        let tags = mime::read(&text)?;
        let mut end = 0;
        let mut ids = Vec::new();
        for tag in decode(&text,&tags,account,|_,_|true)? {
            let EntityKind::CustomEmoji {document_id} = tag.kind else { return None; };
            if tag.range.offset != end || document_id == 0 { return None; }
            ids.push(document_id);
            end = tag.range.end()?;
        }
        return (!ids.is_empty() && end==utf16_len(&text)).then_some(ids);
    }
    #[cfg(any(not(windows),test))]
    {
        let _ = (account,fallback);
        None
    }
}

pub(super) fn paste_text(
    app: &App,
    chat: Option<i64>,
    event: Option<String>,
) -> Option<TextWithEntities> {
    if let Some(plain) = event
        .or_else(|| arboard::Clipboard::new().ok()?.get_text().ok())
        .filter(|t| !t.is_empty())
    {
        let text = plain.replace("\r\n", "\n");
        #[cfg(windows)]
        if let Some(data) = mime::read(&text)
            && let Some(entities) = decode(&text, &data, app.account.id, |doc, label| {
                chat.map_or(app.account.premium, |chat| mime::allows(app, chat, doc, label))
            })
        {
            return Some(TextWithEntities { text, entities });
        }
        return Some(TextWithEntities::plain(text));
    }
    None
}

pub(super) fn paste(
    app: &mut App,
    chat: i64,
    draft: &str,
    event: Option<String>,
) -> Option<TextWithEntities> {
    if let Some(value) = paste_text(app, Some(chat), event) {
        return Some(value);
    }
    if !send_files::allowed(app, chat)
        || app.attachments.active()
        || app
            .compose_message
            .as_ref()
            .is_some_and(|(id, _, m)| *id == chat && *m == ComposeMode::Edit)
    {
        return None;
    }
    #[cfg(windows)]
    if let Ok(mut paths) = clipboard_win::get_clipboard(clipboard_win::formats::FileList)
        && send_files::from_shell(app, chat, &mut paths)
    {
        return None;
    }
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let data = image::RgbaImage::from_raw(
        image.width.try_into().ok()?,
        image.height.try_into().ok()?,
        image.bytes.into_owned(),
    )?;
    // The composer temporarily owns the draft. Let the normal, cancellable
    // attachment form pick it up as the caption before handing it back.
    app.set_composer_draft(chat, draft.to_owned());
    send_files::from_clipboard(app, chat, data);
    app.take_composer_draft(chat);
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qt_stream_counts_utf16_and_drops_foreign_tags() {
        let range = Utf16Range::new(0, 5);
        let value = TextWithEntities {
            text: "👨‍🔧".into(),
            entities: vec![Entity::new(
                EntityKind::CustomEmoji { document_id: -5 },
                range,
            )],
        };
        let bytes = encode(&value, 1).unwrap();
        assert_eq!(&bytes[8..12], &5u32.to_be_bytes());
        assert_eq!(
            decode(&value.text, &bytes, 1, |id, s| id == -5 && s == value.text),
            Some(value.entities)
        );
        assert!(
            decode(&value.text, &bytes, 1, |_, _| false)
                .unwrap()
                .is_empty()
        );
        assert!(decode("🦊", &bytes, 1, |_, _| true).is_none());
        for end in 0..bytes.len() {
            assert!(decode(&value.text, &bytes[..end], 1, |_, _| true).is_none());
        }
    }
    #[test]
    fn qt_overlapping_styles_and_accounts() {
        use EntityKind::*;
        let value = TextWithEntities {
            text: "я 😺 нас".into(),
            entities: vec![
                Entity::new(Bold, Utf16Range::new(0, 8)),
                Entity::new(Italic, Utf16Range::new(2, 2)),
                Entity::new(
                    MentionName(MentionData {
                        self_id: 33,
                        user_id: 900,
                        access_hash: -9,
                    }),
                    Utf16Range::new(5, 3),
                ),
            ],
        };
        let data = encode(&value, 33).unwrap();
        assert_eq!(
            decode(&value.text, &data, 33, |_, _| false).unwrap(),
            value.entities
        );
        assert_eq!(
            decode(&value.text, &data, 34, |_, _| false).unwrap(),
            value.entities[..2]
        );
        assert!(decode_tag("javascript:alert(0)", 33).is_none());
    }
}
