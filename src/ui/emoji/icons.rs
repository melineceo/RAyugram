//! Category icons of the emoji tab footer.
//!
//! Upstream: `chat_helpers.style:715-730` (`recent`, `people`, `nature`, `food`,
//! `activity`, `travel`, `objects`, `symbols` -> `emoji/emoji_*.png`), tinted
//! with `emojiIconFg` / `emojiSubIconFgActive`
//! (`.upstream/themes/night/colors.tdesktop-theme`: `#6c7883` / `#51a0e5`).

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const ICON_BYTES: [&[u8]; 8] = [
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_recent@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_smile@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_nature@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_food@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_activities@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_travel@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_objects@2x.png"
    ),
    include_bytes!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/emoji/emoji_love@2x.png"
    ),
];

/// Icon names in picker order (`Section::Recent` .. `Section::Symbols`).
pub(crate) const NAMES: [&str; 8] = [
    "recent", "people", "nature", "food", "activity", "travel", "objects", "symbols",
];

#[derive(Clone, Default)]
struct Cache {
    icons: [Option<TextureHandle>; 8],
}

fn cache_id() -> egui::Id {
    egui::Id::unique("rayugram-emoji-category-icons")
}

/// Texture of category `index` (0 = Recent), loaded on first use.
pub(crate) fn texture(ctx: &egui::Context, index: usize) -> Option<TextureHandle> {
    let mut cache = ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(cache_id(), Cache::default)
            .clone()
    });
    let slot = index.min(7);
    if cache.icons[slot].is_none() {
        let mut image = image::load_from_memory(ICON_BYTES[slot]).ok()?.to_rgba8();
        // Upstream recolours these PNGs with `style::colorizeImage`, which uses
        // the *first byte of the pixel* (luminance, the icons are white shape on
        // black background) as opacity and ignores the PNG alpha channel
        // (`lib_ui/ui/style/style_core.cpp`, `MonoIcon::createCachedPixmap`).
        // Reproduce that: white colour, alpha = luminance, then tint.
        for pixel in image.pixels_mut() {
            let lightness = pixel[0].max(pixel[1]).max(pixel[2]);
            pixel[0] = 255;
            pixel[1] = 255;
            pixel[2] = 255;
            pixel[3] = lightness;
        }
        let color = ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        cache.icons[slot] = Some(ctx.load_texture(
            format!("emoji-category-{}", NAMES[slot]),
            color,
            TextureOptions::LINEAR,
        ));
        ctx.data_mut(|data| data.insert_temp(cache_id(), cache.clone()));
    }
    cache.icons[slot].clone()
}

/// Natural size of the `@2x` icon in points, i.e. half of the PNG size
/// (`emojiCategoryIconTop: 6px` and `footer: 36px` assume a 24 px icon).
pub(crate) fn icon_size(ctx: &egui::Context, index: usize) -> egui::Vec2 {
    texture(ctx, index)
        .map(|texture| {
            let size = texture.size_vec2();
            size / 2.0
        })
        .unwrap_or(egui::Vec2::splat(24.0))
}
