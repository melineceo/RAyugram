//! HistoryView::FindSearchQueryHighlight and Dialogs::MessageView::prepare.
use super::MessageHit;
use crate::text::offsets::Utf16Range;
use std::ops::Range;

const CONTEXT: usize = 15;

// Ui::Text::Words uses Unicode word characters (including underscores).
// FindSearchQueryHighlight tests only the first occurrence of each prefix:
// a hit inside a word suppresses later occurrences of that same prefix.
const ELLIPSIS: &str = "...";

fn first_word(text: &str, term: &str) -> Option<Range<usize>> {
    let boundary = |at| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    };
    let exact = text.find(term).filter(|&at| boundary(at));
    if let Some(start) = exact {
        let end = start + term.len();
        if text[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric())
        {
            return Some(start..end);
        }
    }
    let min = term.encode_utf16().count().div_ceil(2);
    let mut units = 0;
    let prefix = term
        .chars()
        .take_while(|c| {
            if units >= min {
                return false;
            }
            units += c.len_utf16();
            true
        })
        .map(char::len_utf8)
        .sum::<usize>();
    let part = &term[..prefix];
    let first = text.find(part)?;
    if !boundary(first) {
        return None;
    }
    let mut start = first;
    if let Some(at) = exact {
        start = at;
    } else if prefix < term.len() {
        // A previously encountered longer match also owns all its shorter
        // prefixes, even when its first letter was not a word boundary.
        let mut seen = 0;
        for (at, _) in text.char_indices().filter(|(at, _)| *at >= first) {
            let tail = &text[at..];
            if !tail.starts_with(part) {
                continue;
            }
            let common = tail
                .chars()
                .zip(term.chars())
                .take_while(|(a, b)| a == b)
                .count();
            if common > seen {
                seen = common;
                if boundary(at) {
                    start = at;
                }
            }
        }
    }
    let count = text[start..]
        .chars()
        .skip(1)
        .take_while(|c| c.is_alphanumeric())
        .count()
        + 1;
    let size: usize = text[start..].chars().take(count).map(char::len_utf8).sum();
    Some(start..start + size)
}

fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    use std::sync::LazyLock;
    static WORDS: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\w+").unwrap());
    let mut terms = WORDS
        .find_iter(query)
        .map(|m| m.as_str().to_lowercase())
        .collect::<Vec<_>>();
    terms.sort_unstable();
    terms.dedup();
    if terms.is_empty() || text.is_empty() {
        return Vec::new();
    }

    // Case folding can change byte lengths. Keep offsets into the original
    // string, including when a single capital expands to multiple letters.
    let mut lower = String::with_capacity(text.len());
    let mut offsets = Vec::with_capacity(text.len() + 1);
    for (at, ch) in text.char_indices() {
        offsets.push((lower.len(), at));
        lower.extend(ch.to_lowercase());
    }
    offsets.push((lower.len(), text.len()));
    let mut found = Vec::new();
    for term in terms {
        let Some(range) = first_word(&lower, &term) else {
            continue;
        };
        let begin = offsets.partition_point(|(at, _)| *at <= range.start) - 1;
        let end = offsets.partition_point(|(at, _)| *at < range.end);
        found.push(offsets[begin].1..offsets[end].1);
    }
    found.sort_unstable_by_key(|r| r.start);
    found.dedup();
    found
}

pub(super) fn prepare(
    hit: &mut MessageHit,
    query: &str,
    quote: impl FnOnce() -> Option<(String, crate::model::ChatPreviewText)>,
) {
    if query.is_empty() || query.starts_with(['#', '$']) {
        return;
    }
    // Only miniatures / arrows put the sender in a separate text cache.
    // For a plain message the sender participates in matching and trimming.
    let separate = hit.thumbnail.is_some() || hit.style.forwarded || hit.style.reply_to_story;
    let joined = hit
        .prefix
        .as_deref()
        .filter(|_| !separate)
        .map(|name| format!("{name}: {}", hit.preview));
    let body = joined.as_deref().unwrap_or(&hit.preview);
    let lead = body.len() - hit.preview.len();
    let mut spans = matches(body, query);
    let Some(first) = spans.first() else {
        if let Some((text, mut style)) = quote() {
            let ranges = matches(&text, query);
            if !ranges.is_empty() {
                let delta = text.encode_utf16().count() + 1;
                hit.style.prepend_units(delta);
                style.spoilers.append(&mut hit.style.spoilers);
                style.formatting.append(&mut hit.style.formatting);
                hit.style.spoilers = style.spoilers;
                hit.style.formatting = style.formatting;
                hit.quote_end = Some(text.len());
                hit.preview = format!("{text}\u{fffc}{}", hit.preview);
                hit.highlights = ranges;
            }
        }
        return;
    };
    let mut left = 0;
    let mut from = first.start;
    for (byte, ch) in body[..first.start].char_indices().rev() {
        if left >= CONTEXT {
            break;
        }
        left += ch.len_utf16();
        from = byte;
    }
    // The sender is already shown in the accent color.
    spans.retain(|s| s.start >= lead);
    for s in &mut spans {
        *s = s.start - lead..s.end - lead;
    }
    hit.highlights = spans;
    if from == 0 {
        return;
    }
    if from < lead.saturating_sub(2) {
        hit.prefix = Some(format!("{ELLIPSIS}{}", &body[from..lead - 2]));
        return;
    }
    let from = from.saturating_sub(lead);
    if lead != 0 {
        hit.prefix = None;
    }
    // Ui::Text::Mid also discards the inline media icon when cutting through
    // the label. Preserve only the surviving part of its colorized text.
    if let Some(end) = hit.style.label_end {
        hit.style.icon = None;
        hit.style.label_end = (end > from).then(|| ELLIPSIS.len() + end - from);
        hit.style.service = hit.style.label_end.is_some();
    }
    let skipped = hit.preview[..from].encode_utf16().count();
    let rest = Utf16Range::new(skipped, hit.preview[from..].encode_utf16().count());
    let shift = ELLIPSIS.len() as isize - skipped as isize;
    hit.style.formatting.retain_mut(|e| {
        let Some(range) = e.range.intersection(rest) else {
            return false;
        };
        if range != e.range
            && matches!(
                e.kind,
                crate::text::entities::EntityKind::CustomEmoji { .. }
            )
        {
            return false;
        }
        let Some(moved) = range.shifted(shift) else {
            return false;
        };
        e.range = moved;
        true
    });
    hit.style.spoilers = hit
        .style
        .spoilers
        .iter()
        .filter_map(|s| s.intersection(rest)?.shifted(shift))
        .collect();
    for r in &mut hit.highlights {
        *r = (r.start - from + ELLIPSIS.len())..(r.end - from + ELLIPSIS.len());
    }
    hit.preview.replace_range(..from, ELLIPSIS);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_words_only_first_hit_per_search_term_after_trimming() {
        let mut hit = MessageHit {
            preview: "Много текста 🌙 в начале сообщения, здесь тестирование и тесты windows"
                .into(),
            ..Default::default()
        };
        prepare(&mut hit, "тест windows тест", || None);
        assert!(hit.preview.starts_with("..."));
        assert_eq!(
            hit.highlights
                .iter()
                .map(|r| &hit.preview[r.clone()])
                .collect::<Vec<_>>(),
            ["тестирование", "windows"]
        );
        assert!(matches("контекст", "текст").is_empty());
        assert_eq!(matches("книги", "книга"), [0..10]);
    }
    #[test]
    fn spoiler_remains_concealed_at_the_cut_and_in_a_quote() {
        let mut hit = MessageHit {
            preview: "abcdefghij🌍•••••••••••••••••••• тест".to_owned(),
            ..Default::default()
        };
        hit.style.spoilers = vec![Utf16Range::new(12, 20)];
        prepare(&mut hit, "тест", || None);
        assert_eq!(hit.style.spoilers, [Utf16Range::new(3, 14)]);
        assert_eq!(&hit.preview[hit.highlights[0].clone()], "тест");
        let mut hit = MessageHit {
            preview: "••".into(),
            ..Default::default()
        };
        hit.style.spoilers.push(Utf16Range::new(0, 2));
        prepare(&mut hit, "тест", || {
            Some((
                "тест •".into(),
                crate::model::ChatPreviewText {
                    spoilers: vec![Utf16Range::new(5, 1)],
                    ..Default::default()
                },
            ))
        });
        assert_eq!(
            hit.style.spoilers,
            [Utf16Range::new(5, 1), Utf16Range::new(7, 2)]
        );
        assert_eq!(hit.quote_end, Some("тест •".len()));
        assert_eq!(&hit.preview[hit.highlights[0].clone()], "тест");
    }
    #[test]
    fn first_embedded_stem_and_filename_match_like_desktop() {
        assert!(matches("отель ... тестирование", "тест").is_empty());
        assert_eq!(
            matches("отель ... тест", "тест"),
            ["отель ... ".len().."отель ... тест".len()]
        );
        assert_eq!(matches("file_name.png", "file_name"), [0..9]);
        assert_eq!(
            matches("İlçe TEST", "test"),
            ["İlçe ".len().."İlçe TEST".len()]
        );
        let mut hit = MessageHit {
            prefix: Some("Автор".into()),
            preview: "reply_with_document.md, комментарий отель тестируем".to_owned(),
            ..Default::default()
        };
        hit.style.label_end = Some(22);
        hit.style.icon = Some(crate::model::PreviewIcon::File);
        hit.style.service = true;
        prepare(&mut hit, "тест", || None);
        assert_eq!(hit.prefix.as_deref(), Some("Автор"));
        assert!(hit.highlights.is_empty());
        hit.preview = "reply_with_document.md, подпись с длинным началом тестирование".to_owned();
        prepare(&mut hit, "тест", || None);
        assert_eq!(hit.prefix, None);
        assert_eq!(hit.style.label_end, None);
        assert!(!hit.style.service && hit.style.icon.is_none());
        assert_eq!(&hit.preview[hit.highlights[0].clone()], "тестирование");
    }

    #[test]
    fn hashtags_do_not_trigger_the_word_excerpt() {
        let mut hit = MessageHit {
            preview: "слова #тест и ещё".into(),
            ..Default::default()
        };
        prepare(&mut hit, "#тест", || panic!());
        assert!(hit.highlights.is_empty());
    }
}

#[test]
fn preview_format_survives_excerpt_trim_and_reply_insertion() {
    use crate::text::entities::{Entity, EntityKind::*};
    let mut hit = MessageHit {
        preview: "ABCDEFGHabcdefgh 🌍0123456789abcd тест".into(),
        ..Default::default()
    };
    let offset = hit
        .preview
        .split_once("тест")
        .unwrap()
        .0
        .encode_utf16()
        .count();
    hit.style.formatting = vec![
        Entity::new(Underline, Utf16Range::new(offset, 4)),
        Entity::new(
            CustomEmoji { document_id: 101 },
            Utf16Range::new(offset - 17, 2),
        ),
        Entity::new(Strike, Utf16Range::new(0, offset + 4)),
    ];
    prepare(&mut hit, "тест", || None);
    assert_eq!(hit.preview, "...0123456789abcd тест");
    assert_eq!(
        hit.style.formatting,
        [
            Entity::new(Underline, Utf16Range::new(18, 4)),
            Entity::new(Strike, Utf16Range::new(3, 19)),
        ]
    );
    let mut hit = MessageHit {
        preview: "слово".into(),
        ..Default::default()
    };
    hit.style.formatting = vec![Entity::new(Code, Utf16Range::new(0, 5))];
    prepare(&mut hit, "тест", || {
        Some(crate::telegram::preview::quote(
            "🐌   тест",
            &[Entity::new(Italic, Utf16Range::new(5, 4))],
        ))
    });
    assert_eq!(
        hit.style.formatting,
        [
            Entity::new(Italic, Utf16Range::new(3, 4)),
            Entity::new(Code, Utf16Range::new(8, 5))
        ]
    );
}
