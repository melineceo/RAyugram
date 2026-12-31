//! Text in an article is indexed by Unicode scalars in the editor. Convert
//! to UTF-16 only at the MessageEntity boundary. A marked run is emitted as
//! a nested RichText, not Markdown escaped a second time.
use crate::text::{
    entities::{Entity, EntityKind as K, TextWithEntities},
    offsets::Utf16Range,
};
use grammers_tl_types::{
    enums::{self as e, RichText as T},
    types as t,
};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Url(String),
    Copy(String),
    User(i64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Button {
    pub dest: Destination,
    pub color: usize,
}
impl Button {
    pub(super) fn parts(
        &self,
        users: &mut Vec<i64>,
    ) -> (e::InlineButtonType, Option<e::RichButtonStyle>) {
        let action = match &self.dest {
            Destination::Url(url) => t::InlineButtonTypeUrl { url: url.clone() }.into(),
            Destination::Copy(value) => t::InlineButtonTypeCopy {
                copy_text: value.clone(),
            }
            .into(),
            Destination::User(id) => {
                if !users.contains(id) {
                    users.push(*id);
                }
                t::InlineButtonTypeUserProfile { user_id: *id }.into()
            }
        };
        let style = (self.color != 0).then(|| {
            t::RichButtonStyle {
                bg_primary: self.color == 1,
                bg_success: self.color == 2,
                bg_danger: self.color == 3,
                link: false,
            }
            .into()
        });
        (action, style)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Sub,
    Super,
    Mark,
    Code,
    Link(String),
    Emoji(i64),
    Math,
    Button(Button),
    Mention(crate::text::entities::MentionData),
    Date(i32, crate::text::entities::FormattedDateFlags),
}
impl Format {
    fn atomic(&self) -> bool {
        matches!(
            self,
            Self::Emoji(_) | Self::Math | Self::Date(..) | Self::Mention(_)
        )
    }
    fn exclusive(&self, other: &Self) -> bool {
        use Format::*;
        matches!(
            (self, other),
            (Sub | Super, Sub | Super)
                | (
                    Button(_) | Link(_) | Mention(_),
                    Button(_) | Link(_) | Mention(_)
                )
        ) || self == other
    }
    fn simple(&self) -> Option<K> {
        Some(match self {
            Self::Bold => K::Bold,
            Self::Italic => K::Italic,
            Self::Underline => K::Underline,
            Self::Strike => K::Strike,
            Self::Spoiler => K::Spoiler,
            Self::Code => K::Code,
            Self::Link(url) => K::TextUrl { url: url.clone() },
            Self::Emoji(document_id) => K::CustomEmoji {
                document_id: *document_id,
            },
            Self::Mention(data) => K::MentionName(data.clone()),
            Self::Date(date, flags) => K::FormattedDate {
                date: *date,
                flags: *flags,
            },
            _ => return None,
        })
    }
    fn wrap(&self, text: T, plain: &str, users: &mut Vec<i64>) -> T {
        match self {
            Self::Bold => t::TextBold { text }.into(),
            Self::Italic => t::TextItalic { text }.into(),
            Self::Underline => t::TextUnderline { text }.into(),
            Self::Strike => t::TextStrike { text }.into(),
            Self::Spoiler => t::TextSpoiler { text }.into(),
            Self::Sub => t::TextSubscript { text }.into(),
            Self::Super => t::TextSuperscript { text }.into(),
            Self::Mark => t::TextMarked { text }.into(),
            Self::Code => t::TextFixed { text }.into(),
            Self::Math => t::TextMath {
                source: plain.into(),
            }
            .into(),
            Self::Link(url) => t::TextUrl {
                text,
                url: url.clone(),
                webpage_id: 0,
            }
            .into(),
            Self::Emoji(document_id) => t::TextCustomEmoji {
                document_id: *document_id,
                alt: plain.into(),
            }
            .into(),
            Self::Mention(data) => {
                if !users.contains(&data.user_id) {
                    users.push(data.user_id);
                }
                t::TextMentionName {
                    text,
                    user_id: data.user_id,
                }
                .into()
            }
            Self::Date(date, flags) => {
                let has = |bit| flags.bits() & (1u8 << bit) != 0;
                t::TextDate {
                    text,
                    date: *date,
                    relative: has(0u8),
                    short_time: has(1),
                    long_time: has(2),
                    short_date: has(3),
                    long_date: has(4),
                    day_of_week: has(5),
                }
                .into()
            }
            Self::Button(b) => {
                let (r#type, style) = b.parts(users);
                t::TextButton {
                    text,
                    r#type,
                    style,
                }
                .into()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub range: Range<usize>,
    pub format: Format,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Field {
    pub text: String,
    pub spans: Vec<Span>,
}

pub(crate) fn byte(s: &str, at: usize) -> usize {
    s.char_indices().nth(at).map_or(s.len(), |x| x.0)
}
impl Field {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spans: Vec::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn selected(&self, r: Range<usize>) -> &str {
        &self.text[byte(&self.text, r.start)..byte(&self.text, r.end)]
    }
    pub fn slice(&self, r: Range<usize>) -> Self {
        let mut copy = Self::plain(self.selected(r.clone()));
        for s in &self.spans {
            let a = s.range.start.max(r.start);
            let b = s.range.end.min(r.end);
            if a < b && (!s.format.atomic() || s.range == (a..b)) {
                copy.spans.push(Span {
                    range: a - r.start..b - r.start,
                    format: s.format.clone(),
                });
            }
        }
        copy
    }
    pub fn from_message(value: &TextWithEntities) -> Self {
        let mut field = Self::plain(&value.text);
        let offsets = utf16_offsets(&field.text);
        for item in &value.entities {
            let f = match &item.kind {
                K::Bold => Format::Bold,
                K::Italic => Format::Italic,
                K::Underline => Format::Underline,
                K::Strike => Format::Strike,
                K::Spoiler => Format::Spoiler,
                K::Code => Format::Code,
                K::TextUrl { url } => Format::Link(url.clone()),
                K::CustomEmoji { document_id } => Format::Emoji(*document_id),
                K::MentionName(data) => Format::Mention(data.clone()),
                K::FormattedDate { date, flags } => Format::Date(*date, *flags),
                _ => continue,
            };
            if let Some(end) = item.range.end()
                && let (Ok(a), Ok(b)) = (
                    offsets.binary_search(&item.range.offset),
                    offsets.binary_search(&end),
                )
                && a < b
            {
                field.spans.push(Span {
                    range: a..b,
                    format: f,
                });
            }
        }
        field
    }
    pub fn covers(&self, r: Range<usize>, f: &Format) -> bool {
        self.spans
            .iter()
            .any(|s| f == &s.format && s.range.start <= r.start && r.end <= s.range.end)
    }
    pub fn format(&mut self, r: Range<usize>, f: Format, add: bool) {
        if r.is_empty() || r.end > self.len() {
            return;
        }
        let mut spans = Vec::new();
        let mut merge = r.clone();
        for s in self.spans.drain(..) {
            if f == s.format
                && add
                && !f.atomic()
                && s.range.start <= r.end
                && s.range.end >= r.start
            {
                merge.start = merge.start.min(s.range.start);
                merge.end = merge.end.max(s.range.end);
            } else if s.range.start >= r.end
                || s.range.end <= r.start
                || !(s.format == f || add && s.format.exclusive(&f))
            {
                spans.push(s);
            } else if !s.format.atomic() {
                if s.range.start < r.start {
                    spans.push(Span {
                        range: s.range.start..r.start,
                        format: s.format.clone(),
                    });
                }
                if s.range.end > r.end {
                    spans.push(Span {
                        range: r.end..s.range.end,
                        format: s.format,
                    });
                }
            }
        }
        if add {
            spans.push(Span {
                range: merge,
                format: f,
            });
        }
        self.spans = spans;
    }
    pub fn replace(&mut self, r: Range<usize>, s: &str, marks: &[(Format, bool)]) -> usize {
        let n = s.chars().count();
        let end = r.start + n;
        let old = byte(&self.text, r.start)..byte(&self.text, r.end);
        self.text.replace_range(old, s);
        self.spans.retain_mut(|span| {
            let p = &mut span.range;
            if p.end <= r.start {
                return true;
            }
            if p.start >= r.end {
                *p = p.start - r.end + end..p.end - r.end + end;
                return true;
            }
            if span.format.atomic() {
                return false;
            }
            if p.start >= r.start && p.end <= r.end {
                return false;
            }
            p.start = p.start.min(r.start);
            p.end = if p.end > r.end {
                p.end - r.end + end
            } else {
                r.start
            };
            p.end > p.start
        });
        for (f, add) in marks {
            self.format(r.start..end, f.clone(), *add);
        }
        end
    }
    /// egui gives us the full value after a text/IME operation.
    pub fn reconcile(&mut self, after: String, marks: &[(Format, bool)], cursor: usize) -> usize {
        if self.text == after {
            return cursor;
        }
        let common = self
            .text
            .chars()
            .zip(after.chars())
            .take(cursor)
            .take_while(|(l, r)| l == r)
            .count();
        let old_len = self.len();
        let new_len = after.chars().count();
        let suffix = self
            .text
            .chars()
            .rev()
            .zip(after.chars().rev())
            .take(old_len.min(new_len) - common)
            .take_while(|(l, r)| l == r)
            .count();
        self.replace(
            common..old_len - suffix,
            &after[byte(&after, common)..byte(&after, new_len - suffix)],
            marks,
        )
    }
    pub fn simple(&self) -> Option<TextWithEntities> {
        let mut message = TextWithEntities::plain(self.text.clone());
        let offsets = utf16_offsets(&self.text);
        for span in &self.spans {
            let a = *offsets.get(span.range.start)?;
            let b = *offsets.get(span.range.end)?;
            message.entities.push(Entity::new(
                span.format.simple()?,
                Utf16Range::new(a, b - a),
            ));
        }
        message
            .entities
            .sort_by_key(|x| (x.range.offset, std::cmp::Reverse(x.range.length)));
        Some(message)
    }
    pub fn runs(&self) -> Vec<(Range<usize>, Vec<&Format>)> {
        let mut points = vec![0, self.len()];
        for s in &self.spans {
            points.extend([s.range.start, s.range.end]);
        }
        points.sort_unstable();
        points.dedup();
        // An inline object always uses its complete alt text, even if the
        // user bolded just one scalar of a compound emoji.
        points.retain(|p| {
            !self
                .spans
                .iter()
                .any(|s| s.format.atomic() && s.range.start < *p && *p < s.range.end)
        });
        points
            .windows(2)
            .map(|ab| {
                let mut f = self
                    .spans
                    .iter()
                    .filter(|s| s.range.contains(&ab[0]))
                    .map(|s| &s.format)
                    .collect::<Vec<_>>();
                f.sort_by_key(|f| !f.atomic());
                (ab[0]..ab[1], f)
            })
            .collect()
    }
    pub(super) fn rich(&self, users: &mut Vec<i64>) -> T {
        let mut texts = Vec::new();
        let mut start = 0;
        for (r, fs) in self.runs() {
            let end = start + byte(&self.text[start..], r.len());
            let plain = &self.text[start..end];
            let mut value = t::TextPlain { text: plain.into() }.into();
            for f in fs {
                value = f.wrap(value, plain, users);
            }
            texts.push(value);
            start = end;
        }
        match texts.len() {
            0 => T::TextEmpty,
            1 => texts.pop().unwrap(),
            _ => t::TextConcat { texts }.into(),
        }
    }
}

fn utf16_offsets(s: &str) -> Vec<usize> {
    let mut result = Vec::with_capacity(s.len() + 1);
    let mut offset = 0;
    result.push(0);
    for c in s.chars() {
        offset += c.len_utf16();
        result.push(offset);
    }
    result
}
