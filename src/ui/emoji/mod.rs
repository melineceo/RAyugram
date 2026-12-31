//! Unicode emoji support (`Ui::Emoji` in
//! `.upstream/AyuGramDesktop/Telegram/lib_ui/ui/emoji_config.*`).
//!
//! Declared from `src/ui/emoji_panel.rs`:
//! `#[path = "emoji/mod.rs"] mod emoji;`

mod emoji;
mod sprites;
pub(crate) mod sets;
pub(crate) mod keywords;

pub(crate) mod icons;

pub(crate) use emoji::{
    EMOJI_PADDING, EMOJI_SIZE, EMOJI_SIZE_LARGE, IMAGES_PER_ROW, UNIVERSAL_SIZE, find, index_of,
    section_indices, sprite_cell, text, variants,
};
pub(crate) use sprites::{active_cell, install_rasterizer, paint_emoji, paint_large_emoji};
