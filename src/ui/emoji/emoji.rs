use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// `kImagesPerRow` (`emoji_config.cpp:33`).
pub const IMAGES_PER_ROW: u32 = 32;
/// `kImageRowsPerSprite` (`emoji_config.cpp:34`).
pub const IMAGE_ROWS_PER_SPRITE: u32 = 16;
/// `kUniversalSize` (`emoji_config.cpp:32`) - sprite cell size in pixels.
pub const UNIVERSAL_SIZE: u32 = 72;
/// `st::emojiSize` (`lib_ui/ui/basic.style:59`).
pub const EMOJI_SIZE: f32 = 18.0;
/// `st::emojiPadding` (`lib_ui/ui/basic.style:60`).
pub const EMOJI_PADDING: f32 = 1.0;
/// `Ui::Emoji::GetSizeLarge()` = `18 * 4 / 3` (`emoji_config.cpp:498`).
pub const EMOJI_SIZE_LARGE: f32 = 24.0;

const LIST: &str = include_str!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/emoji.txt");

/// A match of `find`: upstream returns an `EmojiPtr` plus `outLength`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmojiIndex {
    /// Index in the generated table, usable with [`entry`] / [`sprite_cell`].
    pub index: u32,
    /// Length of the matched sequence in bytes (upstream reports UTF-16 units).
    pub byte_len: u16,
}

/// Sprite order and picker membership follow codegen/emoji/data_read.cpp
/// (ReadData) and data.cpp (appendCategory). The final block adds legacy
/// entries to the atlas without showing them in a category.
struct Table {
    entries: Vec<&'static str>,
    by_text: HashMap<&'static str, u32>,
    prefixes: Vec<Prefix>,
    sections: [Vec<u32>; 7],
    variants: HashMap<u32, [u32; 6]>,
}

#[derive(Default)]
struct Prefix {
    next: HashMap<char, usize>,
    index: Option<u32>,
}

fn groups(block: &'static str) -> Vec<Vec<&'static str>> {
    let mut groups = Vec::new();
    let mut group = Vec::new();
    for line in block.lines() {
        if line.trim().is_empty() {
            if !group.is_empty() {
                groups.push(std::mem::take(&mut group));
            }
        } else {
            group.extend(line.split(',').filter_map(quoted));
        }
    }
    if !group.is_empty() {
        groups.push(group);
    }
    groups
}

impl Table {
    fn build() -> Self {
        let blocks: Vec<_> = LIST
            .split("=========================================")
            .collect();
        let full = groups(blocks[0]);
        let replacements = groups(blocks[1]);
        let mut variants = HashMap::new();
        let colored: HashSet<_> = groups(blocks[2]).into_iter().flatten().collect();
        for line in blocks[0].lines() {
            let items: Vec<_> = line.split(',').filter_map(quoted).collect();
            if items.first().is_some_and(|first| colored.contains(first)) {
                variants.insert(items[0], items);
            }
        }
        let mut table = Self {
            entries: Vec::new(),
            by_text: HashMap::new(),
            prefixes: vec![Prefix::default()],
            sections: Default::default(),
            variants: HashMap::new(),
        };
        for (category, originals) in full.iter().enumerate() {
            let section = category.min(6);
            let list = replacements
                .iter()
                .find(|group| group.first() == originals.first())
                .unwrap_or(originals);
            for &item in list {
                let index = table.add(item);
                table.sections[section].push(index);
                if let Some(choices) = variants.get(item) {
                    let ids = choices.iter().map(|s| table.add(s)).collect::<Vec<_>>();
                    if let Ok(group) = <[u32;6]>::try_from(ids) {
                        for id in group { table.variants.insert(id,group); }
                    }
                }
            }
        }
        for item in groups(blocks[3]).into_iter().flatten() {
            table.add(item);
        }
        if let Some(&france) = table.by_text.get("🇫🇷") {
            table.add_spelling("🇨🇵", france);
        }
        table
    }

    fn add(&mut self, text: &'static str) -> u32 {
        if let Some(&index) = self.by_text.get(text) {
            return index;
        }
        let index = self.entries.len() as u32;
        self.entries.push(text);
        self.add_spelling(text, index);
        index
    }

    fn add_spelling(&mut self, text: &'static str, index: u32) {
        self.by_text.insert(text, index);
        let mut node = 0;
        for ch in text.chars().filter(|&ch| ch != '️') {
            let next = self.prefixes.len();
            node = *self.prefixes[node].next.entry(ch).or_insert(next);
            if node == next {
                self.prefixes.push(Prefix::default());
            }
        }
        self.prefixes[node].index = Some(index);
    }
}
/// Splits `"😀"` (with surrounding whitespace) into `😀`.
fn quoted(raw: &'static str) -> Option<&'static str> {
    let raw = raw.trim();
    let rest = raw.strip_prefix('"')?;
    let end = rest.find('"')?;
    let text = &rest[..end];
    (!text.is_empty()).then_some(text)
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::build)
}

pub(super) fn count()->usize{ table().entries.len() }

pub(crate) fn variants(index:u32) -> Option<&'static [u32;6]> {
    table().variants.get(&index)
}

pub fn text(index: u32) -> Option<&'static str> {
    table().entries.get(index as usize).copied()
}
/// `One::sprite()/row()/column()` - sheet, row and column of the artwork cell.
pub fn sprite_cell(index: u32) -> Option<(u32, u32, u32)> {
    text(index)?;
    let cell = index;
    Some((
        cell / (IMAGES_PER_ROW * IMAGE_ROWS_PER_SPRITE),
        (cell % (IMAGES_PER_ROW * IMAGE_ROWS_PER_SPRITE)) / IMAGES_PER_ROW,
        cell % IMAGES_PER_ROW,
    ))
}

/// Index of an exact sequence, like `Ui::Emoji::Find` on a complete string.
pub fn index_of(text: &str) -> Option<u32> {
    table().by_text.get(text).copied()
}

/// `Ui::Emoji::Find(start, end, outLength)`: the longest known emoji sequence
/// starting at `at` (byte offset), with its length in bytes.
pub fn find_at(text: &str, at: usize) -> Option<EmojiIndex> {
    let rest = text.get(at..)?;
    let table = table();
    let mut node = 0;
    let mut best = None;
    let mut chars = rest.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        let Some(&next) = table.prefixes[node].next.get(&ch) else {
            break;
        };
        node = next;
        let mut end = at + ch.len_utf8();
        if let Some(&(at, '️')) = chars.peek() {
            chars.next();
            end = at + '️'.len_utf8();
        }
        if let Some(index) = table.prefixes[node].index {
            best = Some(EmojiIndex {
                index,
                byte_len: end as u16,
            });
        }
    }
    best
}
/// Same as [`find_at`] for the beginning of `text`.
pub fn find(text: &str) -> Option<EmojiIndex> {
    find_at(text, 0)
}

pub(crate) fn section_indices(section: usize) -> &'static [u32] {
    &table().sections[section]
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sprite_has_one_native_grapheme_and_round_trips() {
        use unicode_segmentation::UnicodeSegmentation;
        for (index, &sequence) in table().entries.iter().enumerate() {
            assert_eq!(sequence.graphemes(true).count(), 1, "{sequence}");
            let found = find(sequence).unwrap();
            assert_eq!(found.index, index as u32, "{sequence}");
            assert_eq!(usize::from(found.byte_len), sequence.len());
        }
    }
    #[test]
    fn picker_uses_base_categories_and_preserves_variant_artwork() {
        let first: Vec<_> = (0..7)
            .map(|section| text(section_indices(section)[0]).unwrap())
            .collect();
        assert_eq!(first, ["😀", "🐶", "🍏", "⚽️", "🚗", "⌚️", "🩷"]);
        assert!(section_indices(6).contains(&index_of("🇯🇵").unwrap()));
        assert!(!section_indices(0).contains(&index_of("👍🏿").unwrap()));
        assert!(sprite_cell(index_of("👍🏿").unwrap()).is_some());
        assert!(index_of("🎻").unwrap() > index_of("🇯🇵").unwrap());
    }

    #[test]
    fn presentation_selectors_preserve_source_offsets() {
        for spelling in ["❤", "❤️"] {
            let hit = find(spelling).unwrap();
            assert_eq!(text(hit.index), Some("❤️"));
            assert_eq!(usize::from(hit.byte_len), spelling.len());
        }
    }
}
