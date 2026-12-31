//! AyuGram embedded themes, their role-based palettes and global egui styling.

use eframe::egui::{self, Color32, FontId, Margin, Stroke, Vec2};

use crate::ui::style::{SemanticPalette, colors, metrics};

include!(concat!(env!("OUT_DIR"), "/ayu_palette.rs"));
pub mod accent;
pub(crate) mod picker;
mod pixel_text;
pub(crate) use pixel_text::{label_width, pixel_text};
pub(super) fn accent_colors(theme:Embedded,accent:u32)->Vec<Color32>{
    let colorizer = accent::Colorizer::new(theme, accent);
    ACCENT_BASE[theme as usize].iter().map(|&(rgba,key)|colorizer.role(key,rgba)).collect()
}
pub(super) fn palette_role(name:&str)->usize{role_index(name)}
pub(crate) mod package;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize,
)]
#[repr(usize)]
pub enum Embedded {
    Classic,
    DayBlue,
    #[default]
    Night,
    NightGreen,
}

// Immediate-mode painters run on their window's UI thread. Keep headless
// contexts on different threads independent, including concurrent tests.
thread_local! { static CURRENT: std::cell::Cell<Embedded> = const { std::cell::Cell::new(Embedded::Night) }; }
thread_local! {
    static CUSTOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ACTIVE_ACCENT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    static ACCENT_PALETTE: std::cell::RefCell<Vec<Color32>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Embedded {
    pub(crate) fn dark(self)->bool {matches!(self,Self::Night|Self::NightGreen)}
    pub fn current() -> Self {
        CURRENT.get()
    }

    pub fn color(self, key: &'static str) -> Color32 {
        let index = role_index(key);
        if self == Self::current() && (ACTIVE_ACCENT.get().is_some() || CUSTOM.get()) {
            return ACCENT_PALETTE.with_borrow(|v| v[index]);
        }
        let [r, g, b, a] = RGBA[self as usize][index].to_be_bytes();
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    pub fn select(self, ctx: &egui::Context) {
        self.select_with_accent(ctx, None);
    }

    pub(crate) fn active_accent() -> Option<u32> {
        ACTIVE_ACCENT.get()
    }

    pub fn preview_color(self, rgb: u32, accent: Option<u32>) -> Color32 {
        accent::preview(self, rgb, accent)
    }

    pub fn select_with_accent(self, ctx: &egui::Context, accent: Option<u32>) {
        let accent = accent.filter(|&a| a <= 0xffffff && a != accent::base(self));
        if CUSTOM.replace(false) || CURRENT.get() != self || ACTIVE_ACCENT.get() != accent {
            ACCENT_PALETTE.with_borrow_mut(|palette| {
                palette.clear();
                if let Some(rgb) = accent {
                    let colorizer = accent::Colorizer::new(self, rgb);
                    palette.extend(
                        ACCENT_BASE[self as usize]
                            .iter()
                            .map(|&(rgba, key)| colorizer.role(key, rgba)),
                    );
                }
            });
        }
        ACTIVE_ACCENT.set(accent);
        self.refresh(ctx);
    }

    pub(crate) fn custom() -> bool { CUSTOM.get() }
    pub(crate) fn select_custom(self, ctx: &egui::Context, colors: &[Color32]) {
        assert_eq!(colors.len(), ROLES.len());
        ACCENT_PALETTE.with_borrow_mut(|p| { p.clear(); p.extend_from_slice(colors); });
        CUSTOM.set(true);
        ACTIVE_ACCENT.set(None);
        self.refresh(ctx);
    }

    fn refresh(self, ctx:&egui::Context) {
        let mut style = (*ctx.global_style()).clone();
        CURRENT.set(self);
        let dark = matches!(self, Self::Night | Self::NightGreen);
        let scheme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        apply_visuals(&mut style, dark);
        ctx.set_style_of(scheme, style);
        ctx.set_theme(scheme);
        ctx.request_repaint();
    }
}

pub fn color(key: &'static str) -> Color32 {
    Embedded::current().color(key)
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    // A missing role otherwise only panics when its dialog becomes visible.
    #[test]
    fn literal_ui_palette_lookups_exist_in_the_embedded_theme() {
        let pattern = regex::Regex::new(
            r#"(?x)\b(?:palette_|theme_)?color\s*\(\s*(?:
                "([A-Za-z0-9_]+)"
                |if\b[^{};]+\{\s*"([A-Za-z0-9_]+)"\s*\}\s*else\s*\{\s*"([A-Za-z0-9_]+)"\s*\}
            )\s*,?\s*\)"#,
        ).unwrap();
        let mut pending = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ui")];
        let mut checked = std::collections::HashSet::new();
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for item in pattern.captures_iter(&text) {
                        for capture in item.iter().skip(1).flatten() {
                            if checked.insert(capture.as_str().to_owned()) {
                                let _ = role_index(capture.as_str());
                            }
                        }
                    }
                }
            }
        }
        assert!(checked.contains("windowActiveTextFg"));
    }

    #[test]
    fn embedded_colors_keep_alpha_aliases_and_distinct_roles() {
        use Embedded::*;
        let role = |theme: Embedded, name| theme.color(name);
        assert_eq!(
            role(Classic, "msgOutBg"),
            Color32::from_rgb(0xef, 0xfd, 0xde)
        );
        assert_eq!(
            role(DayBlue, "msgOutBg"),
            Color32::from_rgb(0xde, 0xf1, 0xfd)
        );
        assert_eq!(
            role(NightGreen, "msgOutBg"),
            Color32::from_rgb(0x2a, 0x2f, 0x33)
        );
        assert_eq!(
            role(DayBlue, "msgServiceBg"),
            Color32::from_rgba_unmultiplied(0, 0x51, 0x80, 0x59)
        );
        assert_eq!(role(Night, "msgServiceBg"), colors::MSG_SERVICE_BG);
        assert_eq!(
            role(Night, "contactsStatusFg"),
            role(Night, "profileStatusFgOver")
        );
        assert_ne!(
            role(DayBlue, "contactsStatusFg"),
            role(DayBlue, "profileStatusFgOver")
        );
        assert_eq!(
            role(Classic, "dialogsMentionIconFg"),
            Color32::from_rgb(0x40, 0xa7, 0xe3)
        );
        assert_eq!(
            role(Night, "dialogsMentionIconFg"),
            role(Night, "dialogsVerifiedIconBg")
        );
    }

    #[test]
    fn embedded_selection_updates_widgets_and_retains_typography() {
        let ctx = egui::Context::default();
        install_theme(&ctx);
        let font = FontId::monospace(23.0);
        ctx.global_style_mut(|style| {
            style
                .text_styles
                .insert(egui::TextStyle::Body, font.clone());
        });
        for theme in [
            Embedded::Classic,
            Embedded::NightGreen,
            Embedded::DayBlue,
            Embedded::Night,
        ] {
            theme.select(&ctx);
            assert_eq!(Embedded::current(), theme);
            let dark = matches!(theme, Embedded::Night | Embedded::NightGreen);
            let style = ctx.style_of(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            assert_eq!(style.visuals.dark_mode, dark);
            assert_eq!(style.visuals.panel_fill, color("windowBg"));
            assert_eq!(
                style.visuals.text_options.color_transfer_function,
                if dark {
                    egui::epaint::FontColorTransferFunction::Gamma(0.85)
                } else {
                    egui::epaint::FontColorTransferFunction::Off
                }
            );
            assert_eq!(style.text_styles[&egui::TextStyle::Body], font);
            assert_eq!(
                SemanticPalette::current().history_compose_bg,
                color("historyComposeAreaBg")
            );
        }
    }
}

/// `intro_qr.cpp: QrActiveColor()` (fallback `#40A7E3`).
pub const QR_BLUE: Color32 = colors::QR_ACTIVE;

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("OpenSansSemibold".into()))
}

/// Installs the night theme: fonts, text styles and widget visuals.
pub fn install_theme(context: &egui::Context) {
    install_fonts(context);

    let mut style = (*context.global_style()).clone();

    // --- typography (`lib_ui/ui/basic.style`, `layers.style`) -------------
    style.text_styles = [
        // Secondary labels (12px in most upstream `.style` files).
        (egui::TextStyle::Small, FontId::proportional(12.0)),
        // `fsize`
        (
            egui::TextStyle::Body,
            FontId::proportional(metrics::FONT_SIZE),
        ),
        // `defaultActiveButton.style: semiboldTextStyle` (fsize semibold)
        (egui::TextStyle::Button, semibold(metrics::FONT_SIZE)),
        // `boxTitleFont: font(16px semibold)`
        (
            egui::TextStyle::Heading,
            semibold(crate::ui::style::fonts::BOX_TITLE_FONT_SIZE),
        ),
        (
            egui::TextStyle::Monospace,
            FontId::monospace(metrics::FONT_SIZE),
        ),
    ]
    .into();

    // --- spacing ----------------------------------------------------------
    // `ui/basic.style: defaultVerticalListSkip`
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    style.spacing.button_padding = Vec2::new(15.0, 10.0);
    // `defaultIconButton` is a 40x40 tap target.
    style.spacing.interact_size.y = 40.0;
    // `defaultCheck: diameter` / `defaultCheckboxIcon` mark size.
    style.spacing.icon_width = metrics::CHECK_DIAMETER;
    style.spacing.icon_width_inner = 14.0;
    style.spacing.icon_spacing = 8.0;
    // `defaultTooltip: widthMax: 800px`
    style.spacing.tooltip_width = 800.0;
    style.spacing.menu_margin = Margin::same(5);
    // `defaultTooltip: textPadding: margins(5px, 2px, 5px, 2px)`.
    style.spacing.window_margin = Margin::symmetric(5, 2);
    // `defaultPopupMenu: duration` / `showDuration`.
    style.animation_time = 0.15;

    // --- scroll bars (`defaultScrollArea`) --------------------------------
    style.spacing.scroll = crate::ui::style::scroll::default_area();

    context.set_global_style(style);
    Embedded::Night.select(context);
}

fn apply_visuals(style: &mut egui::Style, dark: bool) {
    let palette = SemanticPalette::current();
    style.visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    // The default dark transform thickens even half-covered Open Sans
    // edges to 75% opacity. Match Qt's regular and demi-bold coverage
    // without changing the typefaces, advance widths or color glyphs.
    if dark {
        style.visuals.text_options.color_transfer_function =
            egui::epaint::FontColorTransferFunction::Gamma(0.85);
    }
    style.visuals.window_fill = palette.tooltip_bg;
    style.visuals.window_stroke = Stroke::NONE; // tooltip border == tooltip bg upstream
    style.visuals.window_corner_radius = metrics::TOOLTIP_RADIUS.into();
    style.visuals.window_shadow = box_shadow();
    style.visuals.window_highlight_topmost = false;
    style.visuals.menu_corner_radius = metrics::MENU_RADIUS.into();
    style.visuals.popup_shadow = box_shadow();
    style.visuals.panel_fill = palette.window_bg;
    style.visuals.extreme_bg_color = palette.scroll_bg; // scroll bar track
    style.visuals.text_edit_bg_color = Some(palette.window_bg);
    style.visuals.faint_bg_color = palette.window_bg_over;
    style.visuals.code_bg_color = palette.window_bg_over;
    style.visuals.warn_fg_color = palette.attention_fg;
    style.visuals.error_fg_color = palette.attention_fg;
    // `defaultInputField: textMarkBg: windowBgOver`
    style.visuals.selection.bg_fill = palette.window_bg_over;
    style.visuals.selection.stroke = Stroke::new(1.0, palette.window_fg);
    // `defaultLinkButton: color: windowActiveTextFg`
    style.visuals.hyperlink_color = palette.window_active_text_fg;
    style.visuals.button_frame = true;

    for widget in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        // `ui/widgets/widgets.style: buttonRadius` (RoundButton default).
        widget.corner_radius = metrics::BUTTON_RADIUS.into();
        widget.bg_stroke = Stroke::NONE;
        widget.expansion = 0.0;
    }
    style.visuals.widgets.noninteractive.bg_fill = palette.window_bg_over;
    style.visuals.widgets.noninteractive.weak_bg_fill = palette.window_bg_over;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.window_fg);

    // Scroll handles read `bg_fill`; buttons read `weak_bg_fill`.
    style.visuals.widgets.inactive.bg_fill = palette.scroll_bar_bg;
    style.visuals.widgets.inactive.weak_bg_fill = palette.window_bg_over;
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.window_fg);

    style.visuals.widgets.hovered.bg_fill = palette.scroll_bar_bg_over;
    style.visuals.widgets.hovered.weak_bg_fill = palette.light_button_bg_over;
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.window_fg);

    style.visuals.widgets.active.bg_fill = palette.scroll_bar_bg_over;
    style.visuals.widgets.active.weak_bg_fill = palette.light_button_bg_ripple;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.window_fg);
}

/// `ui/widgets/widgets.style: defaultBoxShadow` /
/// `defaultPopupMenu.shadow`: blur 5px, offset (0, 1), opacity 0.25.
fn box_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 1],
        blur: 5,
        spread: 0,
        color: Color32::from_black_alpha(64), // 0.25 * 255
    }
}

/// Registers the exact upstream font files.
///
/// `assets/fonts/OpenSans-*.ttf` are byte-identical to
/// `.upstream/.../lib_ui/fonts/` (verified by SHA-256), so the upstream copies
/// are included directly to keep one source of truth.
fn install_fonts(context: &egui::Context) {
    context.set_fonts(base_fonts());
    crate::ui::emoji_panel::emoji::install_rasterizer(context);
}

pub(crate) fn base_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();

    macro_rules! font {
        ($name:literal, $path:literal) => {
            fonts.font_data.insert(
                $name.into(),
                egui::FontData::from_static(include_bytes!($path)).into(),
            );
        };
    }

    // `lib_ui/ui/style/style_core_font.cpp: StartFonts()` loads every font from
    // `:/gui/fonts/` (the four Open Sans faces below) and substitutes
    // "Vazirmatn UI NL" for scripts Open Sans lacks.
    font!(
        "OpenSans",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/OpenSans-Regular.ttf"
    );
    font!(
        "OpenSansSemibold",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/OpenSans-SemiBold.ttf"
    );
    font!(
        "OpenSansItalic",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/OpenSans-Italic.ttf"
    );
    font!(
        "OpenSansSemiboldItalic",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/OpenSans-SemiBoldItalic.ttf"
    );
    font!(
        "Vazirmatn",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/Vazirmatn-UI-NL-Regular.ttf"
    );
    font!(
        "VazirmatnSemibold",
        "../../.upstream/AyuGramDesktop/Telegram/lib_ui/fonts/Vazirmatn-UI-NL-SemiBold.ttf"
    );

    let proportional = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    proportional.insert(0, "OpenSans".into());
    proportional.insert(1, "Vazirmatn".into());

    // egui's built-in monospace faces have no Cyrillic; fall back to Open Sans
    // after the monospace font, matching `MonospaceFont()`'s substitution list.
    let monospace = fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default();
    monospace.insert(1, "OpenSans".into());

    fonts.families.insert(
        egui::FontFamily::Name("OpenSansSemibold".into()),
        vec![
            "OpenSansSemibold".into(),
            "OpenSans".into(),
            "VazirmatnSemibold".into(),
            "Vazirmatn".into(),
        ],
    );
    fonts.families.insert(
        egui::FontFamily::Name("OpenSansItalic".into()),
        vec!["OpenSansItalic".into(), "OpenSans".into()],
    );
    fonts.families.insert(
        egui::FontFamily::Name("OpenSansSemiboldItalic".into()),
        vec![
            "OpenSansSemiboldItalic".into(),
            "OpenSansSemibold".into(),
            "OpenSans".into(),
        ],
    );
    fonts
}

/// `ui/chat/chat_style.cpp: ColorIndexToPaletteIndex` mapping.
const COLOR_INDEX_MAP: [usize; 7] = [0, 7, 4, 1, 6, 3, 5];

/// `ui/chat/chat_style.cpp: DecideColorIndex`: `id % kSimpleColorIndexCount`
/// where `id` is the bare peer id (channel tag stripped).
pub fn avatar_color_index(id: i64) -> usize {
    const CHANNEL_TAG: u64 = 1_000_000_000_000;
    let bare = if id < 0 {
        let value = id.unsigned_abs();
        if value >= CHANNEL_TAG {
            value - CHANNEL_TAG
        } else {
            value
        }
    } else {
        id as u64
    };
    (bare % 7) as usize
}

/// `ui/empty_userpic.cpp: UserpicColor` gradient (top, bottom) for a peer.
const AVATAR_TOP: [&str; 8] = [
    "historyPeer1UserpicBg",
    "historyPeer2UserpicBg",
    "historyPeer3UserpicBg",
    "historyPeer4UserpicBg",
    "historyPeer5UserpicBg",
    "historyPeer6UserpicBg",
    "historyPeer7UserpicBg",
    "historyPeer8UserpicBg",
];
const AVATAR_BOTTOM: [&str; 8] = [
    "historyPeer1UserpicBg2",
    "historyPeer2UserpicBg2",
    "historyPeer3UserpicBg2",
    "historyPeer4UserpicBg2",
    "historyPeer5UserpicBg2",
    "historyPeer6UserpicBg2",
    "historyPeer7UserpicBg2",
    "historyPeer8UserpicBg2",
];

pub(super) fn folder_tag_color(index: i32) -> Color32 {
    color(AVATAR_BOTTOM[COLOR_INDEX_MAP[index.rem_euclid(COLOR_INDEX_MAP.len() as i32) as usize]])
}

pub fn avatar_gradient(id: i64) -> (Color32, Color32) {
    peer_avatar_gradient(id, None)
}

/// PeerData::changeColorIndex uses the cloud name palette, never the profile
/// background. Collectibles have no numeric userpic index (ColorIndexFromColor).
pub(super) fn peer_avatar_gradient(
    id: i64,
    name_color: Option<crate::model::PeerNameColor>,
) -> (Color32, Color32) {
    let index = match name_color {
        Some(crate::model::PeerNameColor::Palette(index)) => index.rem_euclid(64) as usize,
        _ => avatar_color_index(id),
    };
    let palette_index = COLOR_INDEX_MAP[index % COLOR_INDEX_MAP.len()];
    (
        color(AVATAR_TOP[palette_index]),
        color(AVATAR_BOTTOM[palette_index]),
    )
}

/// Gradient for the Saved Messages userpic (`historyPeerSavedMessagesBg*`).
pub fn saved_messages_gradient() -> (Color32, Color32) {
    (
        color("historyPeerSavedMessagesBg"),
        color("historyPeerSavedMessagesBg2"),
    )
}

pub fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(super::app_icons::app_png())
        .expect("RAyugram application icon must decode")
        .into_rgba8();
    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}
