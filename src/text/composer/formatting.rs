//! The editor works in character positions. Telegram tags and draft operations
//! use UTF-16 ranges throughout, including edits around multi-codepoint emoji.
use super::*;

fn code(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Code | EntityKind::Pre { .. })
}
fn atomic(k: &EntityKind) -> bool {
    matches!(
        k,
        EntityKind::CustomEmoji { .. } | EntityKind::MentionName(_)
    )
}

pub(crate) fn editable(k: &EntityKind) -> bool {
    use EntityKind::*;
    matches!(
        k,
        Bold | Italic
            | Underline
            | Strike
            | Spoiler
            | Code
            | Pre { .. }
            | Blockquote { .. }
            | TextUrl { .. }
            | FormattedDate { .. }
            | CustomEmoji { .. }
            | MentionName(_)
    )
}

pub(crate) fn anchor(k: &EntityKind) -> bool {
    matches!(
        k,
        EntityKind::TextUrl { .. } | EntityKind::FormattedDate { .. }
    )
}

fn same(a: &EntityKind, b: &EntityKind) -> bool {
    (code(a) && code(b))
        || matches!(
            (a, b),
            (EntityKind::Blockquote { .. }, EntityKind::Blockquote { .. })
        )
        || a == b
}

impl DraftEmoji {
    pub(crate) fn from_rich(rich: &TextWithEntities) -> Self {
        let map = Utf16Map::new(&rich.text);
        let mut spans: Vec<_> = rich
            .entities
            .iter()
            .filter(|e| {
                editable(&e.kind) && !e.range.is_empty() && map.range_to_utf8(e.range).is_ok()
            })
            .cloned()
            .collect();
        spans.sort_by_key(|e| e.range.offset);
        Self {
            source: rich.text.clone(),
            spans,
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.source
    }
    pub(crate) fn spans(&self) -> &[Entity] {
        &self.spans
    }
    pub(crate) fn selection(&self, range: Utf16Range) -> Option<TextWithEntities> {
        let text = Utf16Map::new(&self.source).slice(range).ok()?.to_owned();
        let entities = self
            .spans
            .iter()
            .filter_map(|e| {
                let part = e.range.intersection(range)?;
                if atomic(&e.kind) && part != e.range {
                    return None;
                }
                Some(Entity::new(
                    e.kind.clone(),
                    Utf16Range::new(part.offset - range.offset, part.length),
                ))
            })
            .collect();
        Some(TextWithEntities { text, entities })
    }

    pub(crate) fn link_at(&self, selection: Utf16Range) -> Option<&Entity> {
        self.spans.iter().find(|e| {
            anchor(&e.kind)
                && (e.range.contains_range(selection)
                    || (selection.is_empty() && e.range.end() == Some(selection.offset)))
        })
    }

    // Match InputField::insertWithTags. Outside spans stay in their original order.
    // An atomic tag can never be stretched or cut in two by an edit.
    pub(super) fn adjust(&mut self, old: Utf16Range, inserted: usize) {
        let start = old.offset;
        let end = old.end().unwrap_or(start);
        let delta = inserted as isize - old.length as isize;
        self.spans.retain_mut(|e| {
            let left = e.range.offset;
            let Some(right) = e.range.end() else {
                return false;
            };
            if right <= start {
                return true;
            }
            if left >= end {
                let Some(range) = e.range.shifted(delta) else {
                    return false;
                };
                e.range = range;
                return true;
            }
            if atomic(&e.kind) || (left >= start && right <= end) {
                return false;
            }
            let from = if left < start { left } else { start + inserted };
            let till = if right > end {
                right.saturating_add_signed(delta)
            } else {
                start
            };
            e.range = Utf16Range::new(from, till.saturating_sub(from));
            !e.range.is_empty()
        });
    }

    pub(crate) fn splice(
        &mut self,
        range: Utf16Range,
        mut rich: TextWithEntities,
    ) -> Option<usize> {
        rich.validate().ok()?;
        let bytes = Utf16Map::new(&self.source).range_to_utf8(range).ok()?;
        let inserted = utf16_len(&rich.text);
        self.adjust(range, inserted);
        self.source.replace_range(bytes, &rich.text);
        for mut e in rich.entities.drain(..).filter(|e| editable(&e.kind)) {
            e.range.offset += range.offset;
            self.spans.push(e);
        }
        self.normalize();
        Some(range.offset + inserted)
    }

    fn normalize(&mut self) {
        // Join neighbouring runs of the same style and keep outer runs first.
        // Adjacent emoji with the same id must stay independent.
        self.spans
            .sort_by_key(|e| (e.range.offset, std::cmp::Reverse(e.range.length)));
        let mut out: Vec<Entity> = Vec::with_capacity(self.spans.len());
        for e in self.spans.drain(..) {
            if !atomic(&e.kind)
                && !matches!(
                    e.kind,
                    EntityKind::Blockquote { .. } | EntityKind::Pre { .. }
                )
                && let Some(prev) = out.iter_mut().rev().find(|p| p.kind == e.kind)
                && let Some(end) = prev.range.end()
                && end >= e.range.offset
            {
                prev.range.length = end.max(e.range.end().unwrap_or(end)) - prev.range.offset;
            } else {
                out.push(e);
            }
        }
        self.spans = out;
    }

    fn erase(&mut self, range: Utf16Range, filter: impl Fn(&EntityKind) -> bool) {
        let mut tails = Vec::new();
        self.spans.retain_mut(|e| {
            if !filter(&e.kind) || e.range.intersection(range).is_none() {
                return true;
            }
            if atomic(&e.kind) {
                return false;
            }
            let end = e.range.end().unwrap();
            let to = range.end().unwrap();
            if end > to {
                tails.push(Entity::new(e.kind.clone(), Utf16Range::new(to, end - to)));
            }
            e.range.length = range.offset.saturating_sub(e.range.offset);
            e.range.length != 0
        });
        self.spans.extend(tails);
    }

    pub(crate) fn toggle(
        &mut self,
        mut range: Utf16Range,
        mut style: Option<EntityKind>,
    ) -> Option<Utf16Range> {
        let bytes = Utf16Map::new(&self.source).range_to_utf8(range).ok()?;
        if range.is_empty() {
            return None;
        }
        let left = bytes.start == 0 || self.source[..bytes.start].ends_with('\n');
        let right = bytes.end == self.source.len() || self.source[bytes.end..].starts_with('\n');
        if let Some(ref mut tag) = style {
            if matches!(*tag, EntityKind::Code)
                && left
                && right
                && self.source[bytes].contains('\n')
            {
                *tag = EntityKind::Pre {
                    language: String::new(),
                };
            }
            let remove = !anchor(tag)
                && self
                    .spans
                    .iter()
                    .any(|e| same(&e.kind, tag) && e.range.contains_range(range));
            if remove {
                self.erase(range, |k| same(k, tag));
            } else {
                if matches!(*tag, EntityKind::Blockquote { .. }) {
                    let newline = || TextWithEntities::plain("\n");
                    if !right {
                        self.splice(Utf16Range::new(range.end()?, 0), newline())?;
                    }
                    if !left {
                        self.splice(Utf16Range::new(range.offset, 0), newline())?;
                        range.offset += 1;
                    }
                }
                self.erase(range, |k| {
                    code(tag)
                        || code(k)
                        || (anchor(tag) && (anchor(k) || matches!(k, EntityKind::MentionName(_))))
                });
                self.spans.push(Entity::new(tag.clone(), range));
            }
        } else {
            self.erase(range, |_| true);
        }
        self.normalize();
        Some(range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::entities::{from_tl, to_tl};
    use EntityKind::*;
    #[test]
    fn cyrillic_and_custom_emoji_roundtrip_with_link_date_and_partial_clear() {
        let mut draft = DraftEmoji::default();
        draft.update("🤝 Привет там");
        draft.push(Utf16Range::new(0, 2), 42);
        draft.toggle(Utf16Range::new(3, 6), Some(Bold)).unwrap();
        draft.toggle(Utf16Range::new(4, 3), None).unwrap();
        draft
            .toggle(
                Utf16Range::new(3, 6),
                Some(TextUrl {
                    url: "https://example.org".into(),
                }),
            )
            .unwrap();
        draft
            .toggle(
                Utf16Range::new(10, 3),
                Some(FormattedDate {
                    date: 1800000000,
                    flags: Default::default(),
                }),
            )
            .unwrap();
        let rich = draft.outgoing(draft.text());
        assert_eq!(rich.entities.len(), 5);
        let raw = to_tl(&rich).unwrap();
        assert_eq!((raw[0].offset(), raw[0].length()), (0, 2));
        assert_eq!(from_tl(&rich.text, &raw), rich);
        let mut edit = DraftEmoji::from_rich(&rich);
        edit.update("🤝 При-вет там");
        assert_eq!(edit.link_at(Utf16Range::new(4, 0)).unwrap().range.length, 7);
        assert_eq!(edit.spans.last().unwrap().range.offset, 11);
    }
    #[test]
    fn quote_starts_own_block_and_pre_excludes_other_styles() {
        let mut draft = DraftEmoji::default();
        draft.update("αabcω");
        let r = draft
            .toggle(Utf16Range::new(1, 3), Some(Blockquote { collapsed: false }))
            .unwrap();
        assert_eq!(draft.text(), "α\nabc\nω");
        assert_eq!(r, Utf16Range::new(2, 3));
        draft
            .toggle(r, Some(Blockquote { collapsed: false }))
            .unwrap();
        assert!(draft.spans.is_empty());
        draft.toggle(r, Some(Italic)).unwrap();
        draft.toggle(Utf16Range::new(0, 7), Some(Code)).unwrap();
        assert_eq!(draft.spans.len(), 1);
        assert!(matches!(draft.spans[0].kind, Pre { .. }));
    }
    #[test]
    fn code_keeps_markdown_literal_and_outer_spaces_do_not_drop_formatting() {
        let mut draft = DraftEmoji::default();
        draft.update(" **code** ");
        draft.toggle(Utf16Range::new(0, 10), Some(Code)).unwrap();
        let rich = draft.outgoing("**code**");
        assert_eq!(rich.text, "**code**");
        assert_eq!(rich.entities[0].range, Utf16Range::new(0, 8));
    }
}
