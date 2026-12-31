//! Text blocks from iv_rich_page.cpp. Maintain UTF-16 ranges while joining runs
//! so links, custom emoji and spoilers use the regular message hit testing.
use crate::text::{
    entities::{Entity, EntityKind as K, MentionData, TextWithEntities},
    offsets::Utf16Range,
};
use grammers_tl_types::{
    enums::{self as e, PageBlock as B, RichText as T},
    types as t,
};

#[derive(Default)]
pub(super) struct Page {
    pub body: TextWithEntities,
    pub buttons: Vec<e::KeyboardInlineButtonRow>,
    pub tables: Vec<crate::text::tables::Table>,
    offset: usize,
}
pub(super) fn parse(e::RichMessage::Message(m): &e::RichMessage) -> Page {
    let mut p = Page::default();
    p.blocks(&m.blocks, 0);
    p
}
impl Page {
    fn push(&mut self, s: &str) {
        self.offset += s.encode_utf16().count();
        self.body.text.push_str(s);
    }
    fn line(&mut self) {
        if self.offset != 0 && !self.body.text.ends_with('\n') {
            self.push("\n");
        }
    }
    fn mark(&mut self, start: usize, k: K) {
        if self.offset > start {
            self.body
                .entities
                .push(Entity::new(k, Utf16Range::new(start, self.offset - start)));
        }
    }
    fn span(&mut self, t: &T, k: K, depth: usize) {
        let start = self.offset;
        self.text(t, depth + 1);
        self.mark(start, k);
    }
    pub(super) fn text(&mut self, t: &T, d: usize) {
        if d >= 64 {
            return;
        }
        match t {
            T::TextEmpty => {}
            T::TextPlain(x) => self.push(&x.text),
            T::TextConcat(x) => {
                for s in &x.texts {
                    self.text(s, d + 1)
                }
            }
            T::TextBold(x) => self.span(&x.text, K::Bold, d),
            T::TextItalic(x) => self.span(&x.text, K::Italic, d),
            T::TextUnderline(x) => self.span(&x.text, K::Underline, d),
            T::TextStrike(x) => self.span(&x.text, K::Strike, d),
            T::TextFixed(x) => self.span(&x.text, K::Code, d),
            T::TextUrl(x) => self.span(&x.text, K::TextUrl { url: x.url.clone() }, d),
            T::TextEmail(x) => self.span(
                &x.text,
                K::TextUrl {
                    url: format!("mailto:{}", x.email),
                },
                d,
            ),
            T::TextPhone(x) => self.span(
                &x.text,
                K::TextUrl {
                    url: format!("tel:{}", x.phone),
                },
                d,
            ),
            T::TextSpoiler(x) => self.span(&x.text, K::Spoiler, d),
            T::TextAutoUrl(x) => self.span(&x.text, K::Url, d),
            T::TextAutoEmail(x) => self.span(&x.text, K::Email, d),
            T::TextAutoPhone(x) => self.span(&x.text, K::Phone, d),
            T::TextMention(x) => self.span(&x.text, K::Mention, d),
            T::TextHashtag(x) => self.span(&x.text, K::Hashtag, d),
            T::TextCashtag(x) => self.span(&x.text, K::Cashtag, d),
            T::TextBotCommand(x) => self.span(&x.text, K::BotCommand, d),
            T::TextMentionName(x) => self.span(
                &x.text,
                K::MentionName(MentionData {
                    user_id: x.user_id,
                    self_id: 0,
                    access_hash: 0,
                }),
                d,
            ),
            T::TextTonAddress(x) => self.span(&x.text, K::TonAddress, d),
            T::TextBankCard(x) => self.span(&x.text, K::BankCard, d),
            T::TextCustomEmoji(x) => {
                let start = self.offset;
                self.push(&x.alt);
                self.mark(
                    start,
                    K::CustomEmoji {
                        document_id: x.document_id,
                    },
                );
            }
            T::TextImage(x) => {
                let start = self.offset;
                self.push("\u{fffc}");
                self.mark(
                    start,
                    K::CustomEmoji {
                        document_id: x.document_id,
                    },
                );
            }
            T::TextMath(x) => self.push(&x.source),
            T::TextSubscript(x) => self.text(&x.text, d + 1),
            T::TextSuperscript(x) => self.text(&x.text, d + 1),
            T::TextMarked(x) => self.text(&x.text, d + 1),
            T::TextAnchor(x) => self.text(&x.text, d + 1),
            T::TextDate(x) => self.text(&x.text, d + 1),
            T::TextDiff(x) => self.text(&x.text, d + 1),
            T::TextButton(x) => {
                if let e::InlineButtonType::Url(u) = &x.r#type {
                    self.span(&x.text, K::TextUrl { url: u.url.clone() }, d);
                } else {
                    self.text(&x.text, d + 1)
                }
            }
        }
    }
    fn caption(&mut self, e::PageCaption::Caption(c): &e::PageCaption, d: usize) {
        self.text(&c.text, d + 1);
        if !matches!(c.credit, T::TextEmpty) {
            self.line();
            self.text(&c.credit, d + 1);
        }
    }
    pub(super) fn blocks(&mut self, blocks: &[B], d: usize) {
        if d >= 48 {
            return;
        }
        for (i, b) in blocks.iter().enumerate() {
            if i != 0 && !matches!(b, B::ButtonRow(_) | B::Anchor(_) | B::Unsupported) {
                self.line();
            }
            match b {
                B::Paragraph(x) => self.text(&x.text, d + 1),
                B::Title(x) => self.span(&x.text, K::Heading(1), d),
                B::Subtitle(x) => self.span(&x.text, K::Heading(2), d),
                B::Header(x) => self.span(&x.text, K::Heading(3), d),
                B::Subheader(x) => self.span(&x.text, K::Heading(4), d),
                B::Heading1(x) => self.span(&x.text, K::Heading(1), d),
                B::Heading2(x) => self.span(&x.text, K::Heading(2), d),
                B::Heading3(x) => self.span(&x.text, K::Heading(3), d),
                B::Heading4(x) => self.span(&x.text, K::Heading(4), d),
                B::Heading5(x) => self.span(&x.text, K::Heading(5), d),
                B::Heading6(x) => self.span(&x.text, K::Heading(6), d),
                B::AuthorDate(x) => self.text(&x.author, d + 1),
                B::Footer(x) => self.text(&x.text, d + 1),
                B::Kicker(x) => self.text(&x.text, d + 1),
                B::Preformatted(x) => self.span(
                    &x.text,
                    K::Pre {
                        language: x.language.clone(),
                    },
                    d,
                ),
                B::Blockquote(x) => self.span(
                    &x.text,
                    K::Blockquote {
                        collapsed: x.collapsed,
                    },
                    d,
                ),
                B::Pullquote(x) => self.span(&x.text, K::Blockquote { collapsed: false }, d),
                B::BlockquoteBlocks(x) => {
                    let start = self.offset;
                    self.blocks(&x.blocks, d + 1);
                    self.mark(start, K::Blockquote { collapsed: false });
                }
                B::List(x) => {
                    for item in &x.items {
                        self.line();
                        self.push(if !item.checkbox() {
                            "    •   "
                        } else if item.checked() {
                            "☑ "
                        } else {
                            "☐ "
                        });
                        match item {
                            e::PageListItem::Text(t) => self.text(&t.text, d + 1),
                            e::PageListItem::Blocks(v) => self.blocks(&v.blocks, d + 1),
                        }
                    }
                }
                B::OrderedList(x) => {
                    let mut n =
                        x.start
                            .unwrap_or(if x.reversed { x.items.len() as i32 } else { 1 });
                    for item in &x.items {
                        self.line();
                        let (num, value) = match item {
                            e::PageListOrderedItem::Text(t) => (&t.num, t.value),
                            e::PageListOrderedItem::Blocks(t) => (&t.num, t.value),
                        };
                        n = value.unwrap_or(n);
                        self.push(&format!(
                            "{}. ",
                            num.clone().unwrap_or_else(|| n.to_string())
                        ));
                        n = n.saturating_add(if x.reversed { -1 } else { 1 });
                        match item {
                            e::PageListOrderedItem::Text(t) => self.text(&t.text, d + 1),
                            e::PageListOrderedItem::Blocks(v) => self.blocks(&v.blocks, d + 1),
                        }
                    }
                }
                B::Table(x) => {
                    use crate::text::tables::{Align, Cell, Table};
                    let title = self.offset;
                    self.text(&x.title, d + 1);
                    let caption = Utf16Range::new(title, self.offset - title);
                    if x.rows.is_empty() {
                        continue;
                    }
                    self.line();
                    let start = self.offset;
                    let mut rows = Vec::with_capacity(x.rows.len());
                    for (row, e::PageTableRow::Row(r)) in x.rows.iter().enumerate() {
                        if row != 0 {
                            self.push("\n");
                        }
                        let mut cells = Vec::with_capacity(r.cells.len());
                        for (i, e::PageTableCell::Cell(c)) in r.cells.iter().enumerate() {
                            if i != 0 {
                                self.push("\t");
                            }
                            let offset = self.offset;
                            if let Some(t) = &c.text {
                                if c.header {
                                    self.span(t, K::Bold, d);
                                } else {
                                    self.text(t, d + 1);
                                }
                            }
                            let span = |v: Option<i32>| {
                                v.unwrap_or(1).clamp(1, i32::from(u16::MAX)) as u16
                            };
                            cells.push(Cell {
                                range: Utf16Range::new(offset, self.offset - offset),
                                header: c.header,
                                horizontal: if c.align_center {
                                    Align::Center
                                } else if c.align_right {
                                    Align::End
                                } else {
                                    Align::Start
                                },
                                vertical: if c.valign_middle {
                                    Align::Center
                                } else if c.valign_bottom {
                                    Align::End
                                } else {
                                    Align::Start
                                },
                                colspan: span(c.colspan),
                                rowspan: span(c.rowspan),
                            });
                        }
                        rows.push(cells);
                    }
                    self.tables.push(Table {
                        range: Utf16Range::new(start, self.offset - start),
                        caption,
                        rows,
                        bordered: x.bordered,
                        striped: x.striped,
                        compact: x.compact,
                    });
                }
                B::ButtonRow(x) => {
                    let buttons = x
                        .buttons
                        .iter()
                        .map(|e::PageButton::Button(b)| {
                            let mut label = Page::default();
                            label.text(&b.text, d + 1);
                            let style = b.style.as_ref().map(|e::RichButtonStyle::Style(s)| {
                                t::KeyboardButtonStyle {
                                    bg_danger: s.bg_danger,
                                    bg_success: s.bg_success,
                                    bg_primary: s.bg_primary,
                                    icon: None,
                                }
                                .into()
                            });
                            t::KeyboardInlineButton {
                                text: label.body.text,
                                style,
                                r#type: b.r#type.clone(),
                            }
                            .into()
                        })
                        .collect::<Vec<_>>();
                    if !buttons.is_empty() {
                        self.buttons
                            .push(t::KeyboardInlineButtonRow { buttons }.into());
                    }
                }
                B::Math(x) => self.push(&x.source),
                B::Details(x) => {
                    self.span(&x.title, K::Bold, d);
                    self.line();
                    self.blocks(&x.blocks, d + 1);
                }
                B::Thinking(x) => self.text(&x.text, d + 1),
                B::Photo(x) => self.caption(&x.caption, d),
                B::Audio(x) => self.caption(&x.caption, d),
                B::Video(x) => self.caption(&x.caption, d),
                B::Document(x) => self.caption(&x.caption, d),
                B::Embed(x) => self.caption(&x.caption, d),
                B::Map(x) => self.caption(&x.caption, d),
                B::Cover(x) => self.blocks(std::slice::from_ref(&x.cover), d + 1),
                B::EmbedPost(x) => {
                    self.blocks(&x.blocks, d + 1);
                    self.caption(&x.caption, d);
                }
                B::Collage(x) => self.caption(&x.caption, d),
                B::Slideshow(x) => self.caption(&x.caption, d),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_bot_post_retains_heading_and_utf16_ranges_across_blocks() {
        let plain = |s: &str| T::TextPlain(t::TextPlain { text: s.into() });
        let page = parse(&e::RichMessage::Message(t::RichMessage {
            rtl: false,
            part: false,
            blocks: vec![
                B::Heading2(t::PageBlockHeading2 {
                    text: plain("🐱 Мася"),
                }),
                B::Paragraph(t::PageBlockParagraph {
                    text: T::TextBold(Box::new(t::TextBold {
                        text: plain("Привет"),
                    })),
                }),
            ],
            photos: vec![],
            documents: vec![],
        }));
        assert_eq!(page.body.text, "🐱 Мася\nПривет");
        assert_eq!(page.body.entities.len(), 2);
        assert_eq!(
            page.body.entities[0],
            Entity::new(K::Heading(2), Utf16Range::new(0, 7))
        );
        assert_eq!(
            page.body.entities[1],
            Entity::new(K::Bold, Utf16Range::new(8, 6))
        );
    }
}

#[test]
fn real_table_keeps_offsets_empty_cells_and_spans_without_polluting_copied_text() {
    use crate::text::{offsets::Utf16Map, tables::Align};
    let plain = |s: &str| T::TextPlain(t::TextPlain { text: s.into() });
    let cell = |text: Option<T>, header: bool, span: Option<i32>| {
        t::PageTableCell {
            text,
            header,
            align_center: header,
            align_right: false,
            valign_bottom: true,
            valign_middle: false,
            colspan: span,
            rowspan: None,
        }
        .into()
    };
    let page = parse(
        &t::RichMessage {
            rtl: false,
            part: false,
            blocks: vec![
                B::Heading2(t::PageBlockHeading2 {
                    text: plain("🌲 Таблица"),
                }),
                B::Table(t::PageBlockTable {
                    bordered: true,
                    striped: false,
                    compact: true,
                    title: plain("Пример"),
                    rows: vec![
                        t::PageTableRow {
                            cells: vec![cell(Some(plain("Группа")), true, Some(3))],
                        }
                        .into(),
                        t::PageTableRow {
                            cells: vec![
                                cell(Some(plain("💡")), false, None),
                                cell(None, false, None),
                                cell(Some(plain("Москва")), false, None),
                            ],
                        }
                        .into(),
                    ],
                }),
                B::Paragraph(t::PageBlockParagraph {
                    text: plain("Итого"),
                }),
            ],
            photos: vec![],
            documents: vec![],
        }
        .into(),
    );
    let grid = &page.tables[0];
    assert_eq!(
        page.body.text,
        "🌲 Таблица\nПример\nГруппа\n💡\t\tМосква\nИтого"
    );
    let map = Utf16Map::new(&page.body.text);
    assert_eq!(map.slice(grid.caption).unwrap(), "Пример");
    assert_eq!(map.slice(grid.range).unwrap(), "Группа\n💡\t\tМосква");
    assert!(grid.compact && grid.bordered && !grid.striped);
    assert_eq!(grid.rows[0][0].colspan, 3);
    assert_eq!(grid.rows[0][0].horizontal, Align::Center);
    assert_eq!(grid.rows[1][0].range.length, 2);
    assert!(grid.rows[1][1].range.is_empty());
    assert_eq!(grid.rows[1][2].vertical, Align::End);
    assert_eq!(map.slice(grid.rows[1][2].range).unwrap(), "Москва");
    assert!(page.body.validate().is_ok());
}
