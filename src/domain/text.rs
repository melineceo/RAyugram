use super::ids::PeerId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Utf16Range {
    pub offset: u32,
    pub length: u32,
}

impl Utf16Range {
    pub const fn new(offset: u32, length: u32) -> Self {
        Self { offset, length }
    }

    pub fn end(self) -> Option<u32> {
        self.offset.checked_add(self.length)
    }

    pub const fn is_empty(self) -> bool {
        self.length == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextEntityKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Code,
    Pre { language: Option<String> },
    TextUrl { url: String },
    Url,
    Mention,
    MentionName { peer: PeerId },
    Hashtag,
    Cashtag,
    BotCommand,
    Email,
    Phone,
    BankCard,
    CustomEmoji { id: i64 },
    Blockquote { collapsed: bool },
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextEntity {
    pub range: Utf16Range,
    pub kind: TextEntityKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FormattedText {
    pub text: String,
    pub entities: Vec<TextEntity>,
}

impl FormattedText {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            entities: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn is_valid(&self) -> bool {
        let len = self.text.encode_utf16().count() as u32;
        self.entities
            .iter()
            .all(|entity| entity.range.end().is_some_and(|end| end <= len))
    }
}
