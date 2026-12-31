//! Convert a Telegram AI response back to editable blocks. No code from
//! the article is ever rendered in a browser or executed.
use super::{Block, BlockKind as D, Cell, Field, Format, List, Page, Span, Table};
use crate::telegram::rich_message::Page as Flat;
use grammers_tl_types::enums::{self as e, PageBlock as B, RichText as T};

fn field(text: &T) -> Field {
    let mut f = Field::default();
    append(&mut f, text, 0);
    f
}
fn append(f: &mut Field, t: &T, depth: u8) {
    if depth >= 48 {
        return;
    }
    let from = f.len();
    let (body, style) = match t {
        T::TextConcat(xs) => {
            for item in &xs.texts {
                append(f, item, depth + 1);
            }
            return;
        }
        T::TextMarked(v) => (&v.text, Format::Mark),
        T::TextSubscript(v) => (&v.text, Format::Sub),
        T::TextSuperscript(v) => (&v.text, Format::Super),
        T::TextBold(v) => (&v.text, Format::Bold),
        T::TextItalic(v) => (&v.text, Format::Italic),
        T::TextUnderline(v) => (&v.text, Format::Underline),
        T::TextStrike(v) => (&v.text, Format::Strike),
        T::TextSpoiler(v) => (&v.text, Format::Spoiler),
        T::TextFixed(v) => (&v.text, Format::Code),
        T::TextUrl(v) => (&v.text, Format::Link(v.url.clone())),
        T::TextMath(x) => {
            f.text.push_str(&x.source);
            f.spans.push(Span {
                range: from..f.len(),
                format: Format::Math,
            });
            return;
        }
        _ => {
            let mut plain = Flat::default();
            plain.text(t, 0);
            let mut part = Field::from_message(&plain.body);
            f.text += &part.text;
            for mut x in part.spans.drain(..) {
                x.range = x.range.start + from..x.range.end + from;
                f.spans.push(x);
            }
            return;
        }
    };
    append(f, body, depth + 1);
    if f.len() > from {
        f.spans.push(Span {
            range: from..f.len(),
            format: style,
        });
    }
}

fn flat(blocks: &[B]) -> Field {
    let mut p = Flat::default();
    p.blocks(blocks, 0);
    Field::from_message(&p.body)
}
fn block(b: &B) -> Block {
    let (kind, text) = match b {
        B::Heading1(x) => (D::Heading(1), &x.text),
        B::Heading2(x) => (D::Heading(2), &x.text),
        B::Heading3(x) => (D::Heading(3), &x.text),
        B::Heading4(x) => (D::Heading(4), &x.text),
        B::Heading5(x) => (D::Heading(5), &x.text),
        B::Heading6(x) => (D::Heading(6), &x.text),
        B::Title(x) => (D::Heading(1), &x.text),
        B::Subtitle(x) => (D::Heading(2), &x.text),
        B::Paragraph(x) => (D::Text, &x.text),
        B::Preformatted(x) => (D::Code(x.language.clone()), &x.text),
        B::Footer(x) => (D::Footer, &x.text),
        B::Pullquote(x) => {
            return Block {
                kind: D::Quote {
                    pull: true,
                    collapsed: false,
                },
                fields: vec![field(&x.text), field(&x.caption)],
            };
        }
        B::Blockquote(x) => {
            return Block {
                kind: D::Quote {
                    pull: false,
                    collapsed: x.collapsed,
                },
                fields: vec![field(&x.text), field(&x.caption)],
            };
        }
        B::Math(x) => {
            return Block {
                kind: D::Math,
                fields: vec![Field::plain(&x.source)],
            };
        }
        B::Details(x) => {
            return Block {
                kind: D::Details { open: x.open },
                fields: vec![field(&x.title), flat(&x.blocks)],
            };
        }
        B::Divider => {
            return Block {
                kind: D::Divider,
                ..Block::default()
            };
        }
        B::List(x) if !x.items.is_empty() => {
            let kind = if x.items.iter().any(|i| i.checkbox()) {
                List::Check
            } else {
                List::Bullets
            };
            let checks = x.items.iter().map(|i| i.checked()).collect();
            let fields = x
                .items
                .iter()
                .map(|i| match i {
                    e::PageListItem::Text(t) => field(&t.text),
                    e::PageListItem::Blocks(b) => flat(&b.blocks),
                })
                .collect();
            return Block {
                kind: D::List(kind, checks),
                fields,
            };
        }
        B::OrderedList(x) if !x.items.is_empty() => {
            let fields = x
                .items
                .iter()
                .map(|i| match i {
                    e::PageListOrderedItem::Text(t) => field(&t.text),
                    e::PageListOrderedItem::Blocks(b) => flat(&b.blocks),
                })
                .collect();
            return Block {
                kind: D::List(List::Ordered, vec![false; x.items.len()]),
                fields,
            };
        }
        B::Table(x) if !x.rows.is_empty() => {
            let cols = x
                .rows
                .iter()
                .map(|e::PageTableRow::Row(r)| r.cells.len())
                .max()
                .unwrap_or(0);
            if !(1..=128).contains(&cols) || cols.saturating_mul(x.rows.len()) > 32768 {
                return Block::text(flat(std::slice::from_ref(b)));
            }
            let mut cells = vec![];
            let mut fields = vec![field(&x.title)];
            for e::PageTableRow::Row(r) in &x.rows {
                for col in 0..cols {
                    if let Some(e::PageTableCell::Cell(c)) = r.cells.get(col) {
                        cells.push(Cell {
                            header: c.header,
                            horizontal: if c.align_right {
                                2
                            } else {
                                c.align_center as u8
                            },
                            vertical: if c.valign_bottom {
                                2
                            } else {
                                c.valign_middle as u8
                            },
                        });
                        fields.push(c.text.as_ref().map_or_else(Field::default, field));
                    } else {
                        cells.push(Cell::default());
                        fields.push(Field::default());
                    }
                }
            }
            return Block {
                kind: D::Table(Table {
                    cols,
                    cells,
                    compact: x.compact,
                    striped: x.striped,
                    bordered: x.bordered,
                }),
                fields,
            };
        }
        _ => return Block::text(flat(std::slice::from_ref(b))),
    };
    Block {
        kind,
        fields: vec![field(text)],
    }
}
impl Page {
    pub(super) fn from_result(
        e::RichMessage::Message(raw): &e::RichMessage,
    ) -> Result<Self, String> {
        let page = Page {
            blocks: raw.blocks.iter().map(block).collect(),
        };
        if page.empty() {
            return Err("Telegram вернул пустой текст.".into());
        }
        Ok(page)
    }
}
