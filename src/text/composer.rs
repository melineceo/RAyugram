use crate::text::{
    entities::{Entity, EntityError, EntityKind, TextWithEntities},
    offsets::{OffsetError, Utf16Map, Utf16Range, utf16_len},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkdownTokenKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Pre,
    Spoiler,
    Blockquote,
    CollapsedBlockquote,
}

impl MarkdownTokenKind {
    pub fn delimiter(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "__",
            Self::Underline => "^^",
            Self::Strike => "~~",
            Self::Code => "`",
            Self::Pre => "```",
            Self::Spoiler => "||",
            Self::Blockquote => ">",
            Self::CollapsedBlockquote => ">^",
        }
    }

    fn is_monospace(self) -> bool {
        matches!(self, Self::Code | Self::Pre)
    }

    fn into_entity(self, language: String) -> EntityKind {
        match self {
            Self::Bold => EntityKind::Bold,
            Self::Italic => EntityKind::Italic,
            Self::Underline => EntityKind::Underline,
            Self::Strike => EntityKind::Strike,
            Self::Code => EntityKind::Code,
            Self::Pre => EntityKind::Pre { language },
            Self::Spoiler => EntityKind::Spoiler,
            Self::Blockquote => EntityKind::Blockquote { collapsed: false },
            Self::CollapsedBlockquote => EntityKind::Blockquote { collapsed: true },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownToken {
    pub kind: MarkdownTokenKind,
    pub range: Utf16Range,
    pub content: Utf16Range,
    pub closed: bool,
    pub language: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposerDocument {
    pub source: String,
    pub entities: Vec<Entity>,
    pub markdown: Vec<MarkdownToken>,
}

#[derive(Clone, Debug)]
struct OpenMarkdown {
    kind: MarkdownTokenKind,
    start: usize,
    content_start: usize,
}

impl OpenMarkdown {
    fn finish(
        self,
        content_end: usize,
        range_end: usize,
        closed: bool,
        source: &str,
    ) -> MarkdownToken {
        let content = Utf16Range::new(
            self.content_start,
            content_end.saturating_sub(self.content_start),
        );
        let (content, language) = if self.kind == MarkdownTokenKind::Pre && closed {
            split_pre_language(source, content)
        } else {
            (content, String::new())
        };
        MarkdownToken {
            kind: self.kind,
            range: Utf16Range::new(self.start, range_end.saturating_sub(self.start)),
            content,
            closed,
            language,
        }
    }
}

impl ComposerDocument {
    pub fn parse(source: impl Into<String>) -> Self {
        let mut result = Self {
            source: source.into(),
            entities: Vec::new(),
            markdown: Vec::new(),
        };
        result.markdown = scan_markdown(&result.source);
        result
    }

    pub fn from_rich(text: TextWithEntities) -> Result<Self, EntityError> {
        text.validate()?;
        let markdown = scan_markdown(&text.text);
        Ok(Self {
            source: text.text,
            entities: text.entities,
            markdown,
        })
    }

    pub fn apply_markdown(&self) -> Result<TextWithEntities, EntityError> {
        let map = Utf16Map::new(&self.source);
        let mut removed = vec![false; utf16_len(&self.source)];
        for token in self.markdown.iter().filter(|token| token.closed) {
            mark_removed(&mut removed, token.range.offset, token.content.offset)?;
            let content_end = token.content.end().ok_or(OffsetError::RangeOverflow)?;
            let range_end = token.range.end().ok_or(OffsetError::RangeOverflow)?;
            mark_removed(&mut removed, content_end, range_end)?;
        }

        let mut output_offsets = vec![0; removed.len() + 1];
        let mut output_len = 0;
        for (index, remove) in removed.iter().copied().enumerate() {
            output_offsets[index] = output_len;
            output_len += usize::from(!remove);
        }
        output_offsets[removed.len()] = output_len;

        let mut text = String::new();
        for (byte, ch) in self.source.char_indices() {
            let offset = map.utf8_to_utf16(byte)?;
            if (0..ch.len_utf16()).all(|part| !removed[offset + part]) {
                text.push(ch);
            }
        }

        let map_range = |range: Utf16Range| -> Result<Utf16Range, EntityError> {
            let end = range.end().ok_or(OffsetError::RangeOverflow)?;
            let (Some(&start), Some(&mapped_end)) =
                (output_offsets.get(range.offset), output_offsets.get(end))
            else {
                return Err(OffsetError::RangeOverflow.into());
            };
            Ok(Utf16Range::new(start, mapped_end.saturating_sub(start)))
        };

        let mut entities = Vec::new();
        for entity in &self.entities {
            let range = map_range(entity.range)?;
            if !range.is_empty() {
                entities.push(Entity {
                    kind: entity.kind.clone(),
                    range,
                    local: entity.local,
                });
            }
        }
        for token in self.markdown.iter().filter(|token| token.closed) {
            let range = map_range(token.content)?;
            if !range.is_empty() {
                entities.push(Entity::new(
                    token.kind.into_entity(token.language.clone()),
                    range,
                ));
            }
        }
        entities.sort_by_key(|entity| entity.range.offset);
        let result = TextWithEntities { text, entities };
        result.validate()?;
        Ok(result)
    }
}

fn mark_removed(removed: &mut [bool], from: usize, till: usize) -> Result<(), OffsetError> {
    if from > till || till > removed.len() {
        return Err(OffsetError::RangeOverflow);
    }
    removed[from..till].fill(true);
    Ok(())
}

fn split_pre_language(source: &str, content: Utf16Range) -> (Utf16Range, String) {
    let Ok(text) = Utf16Map::new(source).slice(content) else {
        return (content, String::new());
    };
    let Some(newline) = text.find(['\n', '\r']) else {
        return (content, String::new());
    };
    let candidate = text[..newline].trim();
    let valid = !candidate.is_empty()
        && candidate
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '+');
    if !valid {
        return (content, String::new());
    }
    let skip = newline + text[newline..].chars().next().map_or(0, char::len_utf8);
    let Ok(prefix) = Utf16Map::new(source).range_from_utf8(content.offset..content.offset) else {
        return (content, String::new());
    };
    let _ = prefix;
    let removed_utf16 = utf16_len(&text[..skip]);
    (
        Utf16Range::new(
            content.offset + removed_utf16,
            content.length.saturating_sub(removed_utf16),
        ),
        candidate.to_owned(),
    )
}

fn scan_markdown(source: &str) -> Vec<MarkdownToken> {
    let map = Utf16Map::new(source);
    let mut result = Vec::new();
    let mut open = Vec::<OpenMarkdown>::new();
    let mut byte = 0;
    let mut line_start = true;

    while byte < source.len() {
        let ch = source[byte..].chars().next().expect("valid char boundary");
        let offset = map.utf8_to_utf16(byte).expect("char boundary");

        if ch == '\n' || ch == '\r' {
            let mut index = 0;
            while index < open.len() {
                if open[index].kind == MarkdownTokenKind::Code {
                    let marker = open.remove(index);
                    result.push(marker.finish(offset, offset, false, source));
                } else {
                    index += 1;
                }
            }
            byte += ch.len_utf8();
            line_start = true;
            continue;
        }

        let monospace = open
            .iter()
            .find(|marker| marker.kind.is_monospace())
            .map(|marker| marker.kind);
        let candidate = markdown_at(source, byte, line_start);
        let Some((kind, delimiter)) = candidate else {
            byte += ch.len_utf8();
            line_start = false;
            continue;
        };
        if monospace.is_some_and(|current| current != kind) {
            byte += ch.len_utf8();
            line_start = false;
            continue;
        }

        let after = byte + delimiter.len();
        let after_offset = map.utf8_to_utf16(after).expect("delimiter boundary");
        if matches!(
            kind,
            MarkdownTokenKind::Blockquote | MarkdownTokenKind::CollapsedBlockquote
        ) {
            let content_byte = after + usize::from(source[after..].starts_with(' '));
            let content_start = map.utf8_to_utf16(content_byte).expect("space boundary");
            let line_end_byte = source[content_byte..]
                .find(['\n', '\r'])
                .map_or(source.len(), |index| content_byte + index);
            let content_end = map.utf8_to_utf16(line_end_byte).expect("line boundary");
            result.push(MarkdownToken {
                kind,
                range: Utf16Range::new(offset, content_end - offset),
                content: Utf16Range::new(content_start, content_end - content_start),
                closed: true,
                language: String::new(),
            });
            byte = after;
            line_start = false;
            continue;
        }

        let matching = open.iter().rposition(|marker| marker.kind == kind);
        if let Some(index) = matching {
            if can_close(source, byte, delimiter) && open[index].content_start < offset {
                let marker = open.remove(index);
                result.push(marker.finish(offset, after_offset, true, source));
                byte = after;
                line_start = false;
                continue;
            }
        } else if can_open(source, byte, delimiter) {
            open.push(OpenMarkdown {
                kind,
                start: offset,
                content_start: after_offset,
            });
            byte = after;
            line_start = false;
            continue;
        }

        byte = after;
        line_start = false;
    }

    let end = utf16_len(source);
    for marker in open {
        result.push(marker.finish(end, end, false, source));
    }
    result.sort_by_key(|token| (token.range.offset, token.range.length));
    result
}

fn markdown_at(source: &str, byte: usize, line_start: bool) -> Option<(MarkdownTokenKind, &str)> {
    const TOKENS: &[(MarkdownTokenKind, &str)] = &[
        (MarkdownTokenKind::Pre, "```"),
        (MarkdownTokenKind::Bold, "**"),
        (MarkdownTokenKind::Italic, "__"),
        (MarkdownTokenKind::Underline, "^^"),
        (MarkdownTokenKind::Strike, "~~"),
        (MarkdownTokenKind::Spoiler, "||"),
        (MarkdownTokenKind::Code, "`"),
    ];
    for (kind, delimiter) in TOKENS {
        if source[byte..].starts_with(delimiter) {
            return Some((*kind, delimiter));
        }
    }
    if line_start {
        if source[byte..].starts_with(">^") {
            return Some((MarkdownTokenKind::CollapsedBlockquote, ">^"));
        }
        if source[byte..].starts_with('>') {
            return Some((MarkdownTokenKind::Blockquote, ">"));
        }
    }
    None
}

fn can_open(source: &str, byte: usize, delimiter: &str) -> bool {
    let before = source[..byte].chars().next_back();
    let after = source[byte + delimiter.len()..].chars().next();
    before.is_none_or(is_separator)
        && after.is_some_and(|ch| {
            ch != delimiter.chars().next().expect("nonempty delimiter") && ch != '\n' && ch != '\r'
        })
}

fn can_close(source: &str, byte: usize, delimiter: &str) -> bool {
    let before = source[..byte].chars().next_back();
    let after = source[byte + delimiter.len()..].chars().next();
    before.is_some_and(|ch| {
        ch != delimiter.chars().next().expect("nonempty delimiter") && ch != '\n' && ch != '\r'
    }) && after.is_none_or(is_separator)
}

fn is_separator(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '.' | ','
                | ':'
                | ';'
                | '<'
                | '>'
                | '|'
                | '\''
                | '"'
                | '['
                | ']'
                | '{'
                | '}'
                | '~'
                | '!'
                | '?'
                | '%'
                | '^'
                | '('
                | ')'
                | '-'
                | '+'
                | '='
                | '`'
                | '*'
                | '/'
                | '«'
                | '»'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '…'
        )
}

pub fn parse_outgoing(source: &str) -> TextWithEntities {
    ComposerDocument::parse(source)
        .apply_markdown()
        .unwrap_or_else(|_| TextWithEntities::plain(source))
}

pub(crate) mod formatting;

/// Rich draft. Preserve custom emoji as atomic entities alongside editable text styles.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct DraftEmoji {
    source: String,
    spans: Vec<Entity>,
}

impl DraftEmoji {
    pub(crate) fn replace(&mut self, text: &str, replaced: Utf16Range, inserted: usize) {
        self.adjust(replaced, inserted);
        self.source.clear();
        self.source.push_str(text);
    }

    pub(crate) fn update(&mut self, text: &str) {
        if self.source == text { return; }
        let prefix: usize = self.source.chars().zip(text.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf16()).sum();
        let old_len = utf16_len(&self.source);
        let new_len = utf16_len(text);
        let mut suffix = 0;
        for (old, new) in self.source.chars().rev().zip(text.chars().rev()) {
            if old != new || prefix + suffix + old.len_utf16() > old_len.min(new_len) { break; }
            suffix += old.len_utf16();
        }
        self.replace(text, Utf16Range::new(prefix, old_len - prefix - suffix), new_len - prefix - suffix);
    }

    /// Byte boundary after the last custom icon before the caret. Consecutive
    /// matching Unicode icons may be replaced together, existing entities must stay.
    pub(crate) fn last_custom_end_before(&self, text:&str, caret:usize)->usize{
        if self.spans.is_empty() || self.source!=text { return 0; }
        let prefix=utf16_len(&text[..caret]);
        let Some(span)=self.spans.iter().rev().find(|s|s.range.offset<prefix && matches!(s.kind,EntityKind::CustomEmoji{..}))else{return 0;};
        crate::text::offsets::Utf16Map::new(text).utf16_to_utf8(span.range.end().unwrap_or(prefix).min(prefix)).unwrap_or(caret)
    }

    pub(crate) fn push(&mut self, range: Utf16Range, document_id: i64) {
        self.spans.push(Entity::new(EntityKind::CustomEmoji { document_id }, range));
        self.spans.sort_by_key(|entity| entity.range.offset);
    }

    pub(crate) fn outgoing(&self, text: &str) -> TextWithEntities {
        if self.source.trim() != text { return parse_outgoing(text); }
        let offset = utf16_len(&self.source) - utf16_len(self.source.trim_start());
        let mut doc = ComposerDocument::parse(text);
        let range = Utf16Range::new(offset, utf16_len(text));
        if let Some(selected) = self.selection(range) {
            doc.entities = selected.entities;
        }
        doc.markdown.retain(|token|!doc.entities.iter().any(|e|
            matches!(e.kind,EntityKind::Code|EntityKind::Pre{..}) && e.range.intersection(token.range).is_some()));
        doc.apply_markdown().unwrap_or_else(|_| TextWithEntities{ text:text.to_owned(), entities:doc.entities })
    }

    pub(crate) fn preview(&self, text: &str) -> Option<TextWithEntities> {
        if self.spans.is_empty() { return None; }
        let mut draft = self.clone();
        draft.update(text);
        (!draft.spans.is_empty()).then_some(TextWithEntities { text: draft.source, entities: draft.spans })
    }
}

#[cfg(test)]
#[test]
fn custom_emoji_keeps_its_utf16_range_after_editing_and_markdown() {
    let mut draft = DraftEmoji::default();
    draft.update("  **A 😺**");
    draft.push(Utf16Range::new(6, 2), 42);
    draft.update("  **💬 A 😺**");
    let message = draft.outgoing("**💬 A 😺**");
    assert_eq!(message.text, "💬 A 😺");
    assert!(message.entities.iter().any(|entity| entity.kind == EntityKind::CustomEmoji { document_id: 42 }
        && entity.range == Utf16Range::new(5, 2)));
    draft.update("  **💬 A 🙂**");
    assert!(draft.preview("  **💬 A 🙂**").is_none());
}
