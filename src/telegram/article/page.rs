//! Local, editable representation shared by the window and the MTProto
//! worker. File handles stay tied to the items selected with the picker.
use super::{Button, Field, Format, Limits};
use crate::telegram::attachments::{self, Item, Way};
use crate::text::{
    entities::{Entity, EntityKind as K, TextWithEntities},
    offsets::Utf16Range,
};
use grammers_tl_types::{
    enums::{self as e, PageBlock as B, RichText as T},
    types as t,
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    Ordered,
    Bullets,
    Check,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Cell {
    pub header: bool,
    pub horizontal: u8,
    pub vertical: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    pub cols: usize,
    pub cells: Vec<Cell>,
    pub bordered: bool,
    pub striped: bool,
    pub compact: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct File {
    pub item: Arc<Item>,
    pub as_file: bool,
    pub spoiler: bool,
}
impl PartialEq for File {
    fn eq(&self, b: &Self) -> bool {
        Arc::ptr_eq(&self.item, &b.item) && self.as_file == b.as_file && self.spoiler == b.spoiler
    }
}
impl Eq for File {}
impl File {
    pub fn way(&self) -> Way {
        Way {
            group: false,
            photos: !self.as_file,
            large: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum BlockKind {
    #[default]
    Text,
    Heading(u8),
    Quote {
        pull: bool,
        collapsed: bool,
    },
    Code(String),
    Footer,
    Divider,
    List(List, Vec<bool>),
    Details {
        open: bool,
    },
    Table(Table),
    Math,
    Buttons(Vec<Button>),
    Attachment(File),
    Map(crate::media::presentation::geo::GeoPoint),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    pub kind: BlockKind,
    pub fields: Vec<Field>,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Page {
    pub blocks: Vec<Block>,
}
impl Default for Page {
    fn default() -> Self {
        Self {
            blocks: vec![Block::default()],
        }
    }
}
impl Default for Block {
    fn default() -> Self {
        Self::text(Field::default())
    }
}
use BlockKind as D;

impl Block {
    pub fn text(field: Field) -> Self {
        Self {
            kind: D::Text,
            fields: vec![field],
        }
    }
    pub fn table() -> Self {
        let mut cells = vec![Cell::default(); 9];
        for c in &mut cells[..3] {
            c.header = true;
        }
        Self {
            kind: D::Table(Table {
                cols: 3,
                cells,
                bordered: true,
                striped: false,
                compact: false,
            }),
            fields: vec![Field::default(); 10],
        }
    }
    pub fn empty(&self) -> bool {
        matches!(self.kind, D::Text) && self.fields.iter().all(|f| f.text.is_empty())
    }
    /// Column or row operations update the corresponding text and style
    /// together. Field zero is the table title, never a table cell.
    pub fn table_change(
        &mut self,
        index: usize,
        column: bool,
        after: bool,
        remove: bool,
        max_cols: usize,
    ) -> Option<usize> {
        let D::Table(table) = &mut self.kind else {
            return None;
        };
        let cell = index.checked_sub(1)?;
        if cell >= table.cells.len() {
            return None;
        }
        let wide = table.cols;
        let high = table.cells.len() / wide;
        let axis = if column { wide } else { high };
        if remove && axis == 1 || !remove && column && wide >= max_cols {
            return None;
        }
        let (x, y) = (cell % wide, cell / wide);
        let shift = usize::from(!remove && after);
        let n = if column { x } else { y } + shift;
        let start = if column { n } else { n * wide };
        let step = if column { wide } else { 1 };
        for i in (0..if column { high } else { wide }).rev() {
            let pos = start + step * i;
            if remove {
                table.cells.remove(pos);
                self.fields.remove(pos + 1);
            } else {
                let header = column && table.cells[i * wide + x].header;
                let pos = if column { pos } else { start };
                table.cells.insert(
                    pos,
                    Cell {
                        header,
                        ..Default::default()
                    },
                );
                self.fields.insert(pos + 1, Field::default());
            }
        }
        if column {
            table.cols = if remove { wide - 1 } else { wide + 1 };
        }
        let (nx, ny) = if column {
            (n.min(table.cols - 1), y)
        } else {
            (x, n.min(table.cells.len() / wide - 1))
        };
        Some(1 + ny * table.cols + nx)
    }
    fn simple(&self) -> Option<TextWithEntities> {
        let mut body = self.fields.first()?.simple()?;
        let wrap = match &self.kind {
            D::Text => return Some(body),
            D::Quote {
                pull: false,
                collapsed,
            } if self.fields.get(1).is_none_or(|f| f.text.is_empty()) => K::Blockquote {
                collapsed: *collapsed,
            },
            D::Code(language) if body.entities.is_empty() => K::Pre {
                language: language.clone(),
            },
            _ => return None,
        };
        if !body.text.is_empty() {
            body.entities.insert(
                0,
                Entity::new(wrap, Utf16Range::new(0, body.text.encode_utf16().count())),
            );
        }
        Some(body)
    }

    fn encode(&self, users: &mut Vec<i64>, stage: Option<&e::InputMedia>) -> Result<B, String> {
        let get = |i: usize, users: &mut Vec<i64>| {
            self.fields.get(i).map_or(T::TextEmpty, |f| f.rich(users))
        };
        let text = get(0, users);
        Ok(match &self.kind {
            D::Text => t::PageBlockParagraph { text }.into(),
            D::Heading(n) => match n {
                1 => t::PageBlockHeading1 { text }.into(),
                2 => t::PageBlockHeading2 { text }.into(),
                3 => t::PageBlockHeading3 { text }.into(),
                4 => t::PageBlockHeading4 { text }.into(),
                5 => t::PageBlockHeading5 { text }.into(),
                _ => t::PageBlockHeading6 { text }.into(),
            },
            D::Footer => t::PageBlockFooter { text }.into(),
            D::Divider => B::Divider,
            D::Math => t::PageBlockMath {
                source: self.fields[0].text.clone(),
            }
            .into(),
            D::Quote { pull, collapsed } => {
                let caption = get(1, users);
                if *pull {
                    t::PageBlockPullquote { text, caption }.into()
                } else {
                    t::PageBlockBlockquote {
                        text,
                        caption,
                        collapsed: *collapsed,
                    }
                    .into()
                }
            }
            D::Code(language) => t::PageBlockPreformatted {
                text,
                language: language.clone(),
            }
            .into(),
            D::Details { open } => t::PageBlockDetails {
                title: text,
                open: *open,
                blocks: self
                    .fields
                    .iter()
                    .skip(1)
                    .map(|f| {
                        t::PageBlockParagraph {
                            text: f.rich(users),
                        }
                        .into()
                    })
                    .collect(),
            }
            .into(),
            D::Table(table) => {
                let mut rows = Vec::new();
                for (row, styles) in table.cells.chunks(table.cols).enumerate() {
                    let cells = styles
                        .iter()
                        .enumerate()
                        .map(|(col, s)| {
                            t::PageTableCell {
                                header: s.header,
                                align_center: s.horizontal == 1,
                                align_right: s.horizontal == 2,
                                valign_middle: s.vertical == 1,
                                valign_bottom: s.vertical == 2,
                                text: Some(get(1 + row * table.cols + col, users)),
                                colspan: None,
                                rowspan: None,
                            }
                            .into()
                        })
                        .collect();
                    rows.push(t::PageTableRow { cells }.into());
                }
                t::PageBlockTable {
                    title: text,
                    rows,
                    bordered: table.bordered,
                    striped: table.striped,
                    compact: table.compact,
                }
                .into()
            }
            D::List(kind, checked) => {
                if *kind == List::Ordered {
                    let items = self
                        .fields
                        .iter()
                        .map(|f| {
                            t::PageListOrderedItemText {
                                text: f.rich(users),
                                num: None,
                                value: None,
                                r#type: None,
                                checked: false,
                                checkbox: false,
                            }
                            .into()
                        })
                        .collect();
                    t::PageBlockOrderedList {
                        items,
                        start: None,
                        r#type: None,
                        reversed: false,
                    }
                    .into()
                } else {
                    let items = self
                        .fields
                        .iter()
                        .enumerate()
                        .map(|(i, f)| {
                            t::PageListItemText {
                                text: f.rich(users),
                                checkbox: *kind == List::Check,
                                checked: *kind == List::Check && checked.get(i) == Some(&true),
                            }
                            .into()
                        })
                        .collect();
                    t::PageBlockList { items }.into()
                }
            }
            D::Buttons(btns) => {
                let mut buttons = Vec::new();
                for (i, b) in btns.iter().enumerate() {
                    let (r#type, style) = b.parts(users);
                    buttons.push(
                        t::PageButton {
                            text: get(i, users),
                            r#type,
                            style,
                        }
                        .into(),
                    );
                }
                t::PageBlockButtonRow {
                    buttons,
                    align_left: false,
                    align_right: false,
                    align_center: false,
                }
                .into()
            }
            D::Map(point) => t::InputPageBlockMap {
                geo: t::InputGeoPoint {
                    lat: point.latitude(),
                    long: point.longitude(),
                    accuracy_radius: None,
                }
                .into(),
                zoom: crate::media::presentation::geo::MAP_ZOOM,
                w: 400,
                h: 200,
                caption: t::PageCaption {
                    text,
                    credit: T::TextEmpty,
                }
                .into(),
            }
            .into(),
            D::Attachment(file) => {
                let caption = t::PageCaption {
                    text,
                    credit: T::TextEmpty,
                }
                .into();
                let spoiler = file.spoiler;
                match stage {
                    Some(e::InputMedia::Photo(t::InputMediaPhoto {
                        id: e::InputPhoto::Photo(x),
                        ..
                    })) => t::PageBlockPhoto {
                        photo_id: x.id,
                        caption,
                        spoiler,
                        url: None,
                        webpage_id: None,
                    }
                    .into(),
                    Some(e::InputMedia::Document(t::InputMediaDocument {
                        id: e::InputDocument::Document(x),
                        ..
                    })) => match file.item.kind {
                        attachments::Kind::Video | attachments::Kind::Animated if !file.as_file => {
                            t::PageBlockVideo {
                                video_id: x.id,
                                caption,
                                spoiler,
                                autoplay: false,
                                r#loop: false,
                            }
                            .into()
                        }
                        attachments::Kind::Music if !file.as_file => t::PageBlockAudio {
                            audio_id: x.id,
                            caption,
                        }
                        .into(),
                        _ => t::PageBlockDocument {
                            document_id: x.id,
                            caption,
                        }
                        .into(),
                    },
                    _ => return Err("Не удалось прикрепить файл.".into()),
                }
            }
        })
    }
}

impl Page {
    pub fn from_message(text: &TextWithEntities) -> Self {
        let mut blocks = Vec::new();
        let mut offset = 0;
        for line in text.text.split('\n') {
            let n = line.encode_utf16().count();
            let range = Utf16Range::new(offset, n);
            let mut block = Block::text(Field::from_message(
                &text
                    .slice(range)
                    .unwrap_or_else(|_| TextWithEntities::plain(line)),
            ));
            if let Some(kind) = text.entities.iter().find_map(|x| {
                if !x.range.contains_range(range) {
                    return None;
                }
                match &x.kind {
                    K::Heading(n) => Some(D::Heading(*n)),
                    K::Blockquote { collapsed } => Some(D::Quote {
                        pull: false,
                        collapsed: *collapsed,
                    }),
                    K::Pre { language } => Some(D::Code(language.clone())),
                    _ => None,
                }
            }) {
                block.kind = kind;
            }
            blocks.push(block);
            offset += n + 1;
        }
        Self { blocks }
    }
    pub fn empty(&self) -> bool {
        self.blocks.iter().all(|b| {
            !matches!(
                b.kind,
                D::Attachment(_) | D::Map(_) | D::Divider | D::Table(_)
            ) && b.fields.iter().all(|f| f.text.trim().is_empty())
        })
    }
    pub fn simple(&self, max: usize) -> Option<TextWithEntities> {
        let mut body = TextWithEntities::default();
        for (i, block) in self.blocks.iter().enumerate() {
            if i > 0 {
                body.text.push('\n');
            }
            body.append(&block.simple()?).ok()?;
        }
        (!body.text.trim().is_empty() && body.text.encode_utf16().count() <= max).then_some(body)
    }
    pub fn flatten(&self, max: usize) -> Option<TextWithEntities> {
        let mut lines = vec![];
        for b in &self.blocks {
            if matches!(
                b.kind,
                D::Attachment(_) | D::Map(_) | D::Buttons(_) | D::Table(_) | D::Math
            ) || b
                .fields
                .iter()
                .flat_map(|f| &f.spans)
                .any(|s| matches!(s.format, Format::Button(_) | Format::Math))
            {
                return None;
            }
            for (i, f) in b.fields.iter().enumerate() {
                let prefix = match &b.kind {
                    D::List(List::Ordered, _) => format!("{}. ", i + 1),
                    D::List(List::Check, c) => {
                        if c.get(i) == Some(&true) {
                            "☑ ".into()
                        } else {
                            "☐ ".into()
                        }
                    }
                    D::List(List::Bullets, _) => "• ".into(),
                    _ => String::new(),
                };
                lines.push(prefix + &f.text);
            }
        }
        let text = lines.join("\n");
        (!text.trim().is_empty() && text.encode_utf16().count() <= max)
            .then_some(TextWithEntities::plain(text))
    }
    pub fn validate(&self, limits: &Limits) -> Result<(), String> {
        if self.empty() {
            return Err("Введите текст сообщения.".into());
        }
        let len = self
            .blocks
            .iter()
            .flat_map(|b| &b.fields)
            .map(|f| f.text.encode_utf16().count())
            .sum::<usize>();
        if len > limits.length {
            return Err(format!(
                "Слишком длинное сообщение. Максимум — {} символов.",
                limits.length
            ));
        }
        if self.blocks.len() > limits.blocks {
            return Err(format!(
                "Слишком много блоков. Максимум — {}.",
                limits.blocks
            ));
        }
        if self.files().count() > limits.media {
            return Err(format!(
                "Слишком много вложений. Максимум — {}.",
                limits.media
            ));
        }
        for b in &self.blocks {
            if let D::Table(t) = &b.kind
                && (t.cols == 0
                    || t.cols > limits.cols
                    || t.cells.len() % t.cols != 0
                    || t.cells.len() + 1 != b.fields.len())
            {
                return Err(format!(
                    "В таблице может быть не более {} столбцов.",
                    limits.cols
                ));
            }
            if limits.depth < 2 && matches!(b.kind, D::Details { .. } | D::List(..)) {
                return Err("Превышена глубина вложенности блоков.".into());
            }
        }
        Ok(())
    }
    pub fn files(&self) -> impl Iterator<Item = &File> {
        self.blocks.iter().filter_map(|b| {
            if let D::Attachment(f) = &b.kind {
                Some(f)
            } else {
                None
            }
        })
    }
    pub(super) fn encode(
        &self,
        uploaded: &[e::InputMedia],
    ) -> Result<(t::InputRichMessage, Vec<i64>), String> {
        let (mut blocks, mut users, mut photos, mut documents) = (vec![], vec![], vec![], vec![]);
        let mut uploads = uploaded.iter();
        for b in &self.blocks {
            let file = if matches!(b.kind, D::Attachment(_)) {
                uploads.next()
            } else {
                None
            };
            blocks.push(b.encode(&mut users, file)?);
            match file {
                Some(e::InputMedia::Photo(p)) if !photos.contains(&p.id) => {
                    photos.push(p.id.clone())
                }
                Some(e::InputMedia::Document(d)) if !documents.contains(&d.id) => {
                    documents.push(d.id.clone())
                }
                _ => (),
            }
        }
        if uploads.next().is_some() {
            return Err("Изменился список вложений.".into());
        }
        Ok((
            t::InputRichMessage {
                blocks,
                rtl: false,
                noautolink: false,
                photos: (!photos.is_empty()).then_some(photos),
                documents: (!documents.is_empty()).then_some(documents),
                users: None,
            },
            users,
        ))
    }
}
