use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use eframe::egui::{Color32, ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};

use crate::media::DecodedMedia;

#[derive(Clone)]
pub struct MediaContent {
    pub(crate) backdrop: Option<std::sync::Arc<image::RgbaImage>>,
    pub frames: Vec<TextureHandle>,
    pub deadlines: Vec<Duration>,
    pub duration: Duration,
    pub width: u32,
    pub height: u32,
    pub started: Instant,
    pub bytes: usize,
}

impl MediaContent {
    pub fn current_frame(&self) -> (&TextureHandle, Option<Duration>) {
        self.frame(true)
    }

    pub fn frame(&self, animate: bool) -> (&TextureHandle, Option<Duration>) {
        self.frame_with_loop(animate, true)
    }

    pub fn frame_with_loop(&self, animate: bool, loop_animation: bool) -> (&TextureHandle, Option<Duration>) {
        self.frame_at(self.started.elapsed(), animate, loop_animation)
    }

    pub(crate) fn frame_at(&self, elapsed: Duration, animate: bool, loop_animation: bool) -> (&TextureHandle, Option<Duration>) {
        if !animate || self.frames.len() == 1 || self.duration.is_zero() {
            return (&self.frames[0], None);
        }
        if !loop_animation && elapsed >= self.duration {
            return (&self.frames[0], None);
        }
        let elapsed = elapsed.as_millis() as u64 % self.duration.as_millis().max(1) as u64;
        let index = self
            .deadlines
            .partition_point(|deadline| deadline.as_millis() as u64 <= elapsed)
            .min(self.frames.len() - 1);
        let next = self.deadlines[index].as_millis() as u64;
        let remaining = next.saturating_sub(elapsed).max(1);
        (&self.frames[index], Some(Duration::from_millis(remaining)))
    }

    pub fn byte_size(&self) -> usize {
        self.bytes
    }

    // Grid players share a fixed budget. Prefer a lower frame rate for the
    // heaviest visible clip over evicting and downloading it every frame.
    // Each surviving frame covers its successor's interval as well.
    pub(super) fn reduce_preview_frames(&mut self) -> usize {
        let count = self.frames.len();
        if count <= 1 { return 0; }
        debug_assert_eq!(count, self.deadlines.len());
        let mut i = 0;
        self.frames.retain(|_| { i += 1; i % 2 == 1 });
        i = 0;
        self.deadlines.retain(|_| { i += 1; i % 2 == 0 || i == count });
        let remaining = self.frames.iter().map(TextureHandle::byte_size).sum::<usize>().min(self.bytes);
        let released = self.bytes - remaining;
        self.bytes = remaining;
        released
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum MenuIcon {
    NewWindow,
    Community,
    FolderCheck,
    Profile,
    Groups,
    Channel,
    Contacts,
    Calls,
    AudioVideo,
    Saved,
    LocalRead,
    ServerRead,
    Settings,
    Night,
    Ghost,
    Streamer,
    Notifications,
    Lock,
    Chat,
    Folder,
    Manage,
    Devices,
    Power,
    Translate,
    Premium,
    Shop,
    Gift,
    Faq,
    Features,
    Reply,
    Edit,
    Pin,
    Unpin,
    Forward,
    Copy,
    Delete,
    File,
    Download,
    Close,
    Search,
    Scale,
    Mute,
    Unmute,
    SoundSelect,
    SoundOn,
    SoundOff,
    MuteFor,
    MuteForAny,
    Discussion,
    DirectMessages,
    Stats,
    Boosts,
    Poll,
    Checklist,
    ChatWallpaper,
    StoriesArchive,
    AyuActions,
    Info,
    FirstMessage,
    Archive,
    Clear,
    Export,
    Report,
    TimedDelete,
    Leave,
    Invite,
    BlockBot,
    RestartBot,
    Earn,
    AddToFolder,
    AddAccount,
}

pub struct Assets {
    pub sidebar: crate::ui::sidebar::SidebarAssets,
    pub menu: HashMap<MenuIcon, TextureHandle>,
    pub background: TextureHandle,
    pub bubble_tail: TextureHandle,
    pub attach: TextureHandle,
    pub smile: TextureHandle,
    pub record: TextureHandle,
    pub send: TextureHandle,
    pub qr_plane: TextureHandle,
    pub country_dropdown: TextureHandle,
    pub back: TextureHandle,
    pub search: TextureHandle,
    pub search_clear: TextureHandle,
    pub profile: TextureHandle,
    pub menu_settings: TextureHandle,
    pub folders_all: TextureHandle,
    pub dialogs_menu: TextureHandle,
    /// `chats.rs` must select this only for `ChatKind::Saved` (the self chat).
    pub saved: TextureHandle,
    pub archive: TextureHandle,
    pub pinned: TextureHandle,
    pub history_sent: TextureHandle,
    pub history_received: TextureHandle,
    pub history_file_download: TextureHandle,
    pub video_play_bg: TextureHandle,
    pub video_play: TextureHandle,
}

impl Assets {
    pub fn new(context: &Context) -> Self {
        Self {
            sidebar: crate::ui::sidebar::SidebarAssets::new(context),
            menu: menu_icons(context),
            background: embedded_background(context, super::theme::Embedded::current()),
            bubble_tail: load_mask_for_dpr(
                context,
                "bubble-tail",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/bubble_tail.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/bubble_tail@2x.png"
                ),
            ),
            attach: load_mask_for_dpr(
                context,
                "attach",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_attach.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_attach@2x.png"
                ),
            ),
            smile: load_mask_for_dpr(
                context,
                "smile",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_smile_face.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_smile_face@2x.png"
                ),
            ),
            record: load_mask_for_dpr(
                context,
                "record",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_record.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_record@2x.png"
                ),
            ),
            send: load_mask_for_dpr(
                context,
                "send",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_send.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_send@2x.png"
                ),
            ),
            // The exact upstream 1x + 2x resources (see `NativeIcon::metrics`).
            qr_plane: load_mask_for_dpr(
                context,
                "qr-plane",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/intro_qr_plane.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/intro_qr_plane@2x.png"
                ),
            ),
            country_dropdown: load_mask_for_dpr(
                context,
                "country-dropdown",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/intro_country_dropdown.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/intro_country_dropdown@2x.png"
                ),
            ),
            back: load_mask_for_dpr(
                context,
                "back",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/title_back.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/title_back@2x.png"
                ),
            ),
            search: load_mask_for_dpr(
                context,
                "search",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_search.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_search@2x.png"
                ),
            ),
            search_clear: load_mask_for_dpr(
                context,
                "search-clear",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_cancel_search.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_cancel_search@2x.png"
                ),
            ),
            profile: load_mask_for_dpr(
                context,
                "profile",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_profile.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/top_bar_profile@2x.png"
                ),
            ),
            menu_settings: load_mask_for_dpr(
                context,
                "menu-settings",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu_settings.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu_settings@2x.png"
                ),
            ),
            folders_all: load_mask_for_dpr(
                context,
                "folders-all",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/folders_all.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/folders/folders_all@2x.png"
                ),
            ),
            dialogs_menu: load_mask_for_dpr(
                context,
                "dialogs-menu",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_menu.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_menu@2x.png"
                ),
            ),
            saved: load_saved(context),
            archive: load_mask_for_dpr(
                context,
                "archive",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/archive_userpic.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/archive_userpic@2x.png"
                ),
            ),
            pinned: load_mask_for_dpr(
                context,
                "pinned",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_pinned.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/dialogs_pinned@2x.png"
                ),
            ),
            history_sent: load_mask_for_dpr(
                context,
                "history-sent",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_sent.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_sent@2x.png"
                ),
            ),
            history_received: load_mask_for_dpr(
                context,
                "history-received",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_received.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_received@2x.png"
                ),
            ),
            history_file_download: load_mask_for_dpr(
                context,
                "history-file-download",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_file_download.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/history_file_download@2x.png"
                ),
            ),
            video_play_bg: load_mask_for_dpr(
                context,
                "video-play-background",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/media_video_play_bg.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/media_video_play_bg@2x.png"
                ),
            ),
            video_play: load_mask_for_dpr(
                context,
                "video-play-icon",
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/media_video_play.png"
                ),
                include_bytes!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/media_video_play@2x.png"
                ),
            ),
        }
    }
}

fn decode(bytes: &[u8]) -> image::RgbaImage {
    image::load_from_memory(bytes)
        .expect("embedded AyuGram resource must decode")
        .into_rgba8()
}

pub(crate) fn load_mask(context: &Context, name: &str, bytes: &[u8]) -> TextureHandle {
    load_image(context, name, decode_mask(bytes))
}

pub(crate) fn load_svg_mask(
    context: &Context,
    name: &str,
    bytes: &[u8],
    size: u32,
) -> TextureHandle {
    load_svg_mask_with_options(context, name, bytes, size, TextureOptions::LINEAR)
}

pub(super) fn load_topic_art(context: &Context, name: &str, bytes: &[u8], points: u32) -> TextureHandle {
    load_svg_art(context, name, bytes, [points, points])
}

pub(super) fn load_svg_art(context: &Context, name: &str, bytes: &[u8], points: [u32; 2]) -> TextureHandle {
    let [width, height] = points.map(|v| (v as f32 * context.pixels_per_point()).ceil() as u32);
    let id = eframe::egui::Id::unique(("svg-art", name, width, height));
    if let Some(texture) = context.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let tree = resvg::usvg::Tree::from_data(bytes, &Default::default()).expect("bundled topic art");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            width as f32 / tree.size().width(),
            height as f32 / tree.size().height(),
        ),
        &mut pixmap.as_mut(),
    );
    let texture = context.load_texture(
        format!("svg-art-{name}-{width}-{height}"),
        ColorImage::from_rgba_premultiplied([width as usize, height as usize], pixmap.data()),
        TextureOptions::LINEAR,
    );
    context.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub(crate) fn load_svg_mask_with_options(
    context: &Context,
    name: &str,
    bytes: &[u8],
    size: u32,
    options: TextureOptions,
) -> TextureHandle {
    // A nested native viewport shares the texture manager with the profile.
    // Hold the handle beyond a single paint pass, including while that viewport draws.
    let id = eframe::egui::Id::unique(("ayu-svg-mask", bytes, size, options));
    if let Some(texture) = context.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let tree =
        resvg::usvg::Tree::from_data(bytes, &Default::default()).expect("bundled AyuGram icon");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("positive icon size");
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            size as f32 / tree.size().width(),
            size as f32 / tree.size().height(),
        ),
        &mut pixmap.as_mut(),
    );
    let mask = image::RgbaImage::from_fn(size, size, |x, y| {
        image::Rgba([255, 255, 255, pixmap.pixel(x, y).unwrap().alpha()])
    });
    let texture = load_image_with_options(context, name, mask, options);
    context.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

#[cfg(test)]
#[test]
fn profile_masks_survive_independent_paint_passes_and_use_the_correct_art() {
    let context = Context::default();
    let audio = include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/mute.svg");
    let video = include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/profile/live_stream.svg");
    let first = load_svg_mask(&context, "mute", audio, 23).id();
    let mut output = context.run_ui(Default::default(), |_| {
        let second = load_svg_mask(&context, "mute", audio, 23);
        assert_eq!(first, second.id());
        assert_ne!(first, load_svg_mask(&context, "mute", video, 23).id());
        assert_ne!(first, load_svg_mask(&context, "mute", audio, 46).id());
        assert_ne!(first, load_svg_mask_with_options(&context, "mute", audio, 23, TextureOptions::NEAREST).id());
    });
    assert!(!output.textures_delta.free.contains(&first));
    output.textures_delta.clear();
}

pub(crate) fn load_mask_for_dpr(
    context: &Context,
    name: &str,
    base: &[u8],
    retina: &[u8],
) -> TextureHandle {
    let bytes = if context.pixels_per_point() > 1.0 {
        retina
    } else {
        base
    };
    let options = TextureOptions {
        magnification: TextureFilter::Nearest,
        ..TextureOptions::LINEAR
    };
    load_image_with_options(context, name, decode_mask(bytes), options)
}

pub(crate) fn load_adaptive_mask(
    context: &Context,
    name: &'static str,
    masks: [&[u8]; 3],
) -> TextureHandle {
    let variant = context.pixels_per_point().ceil().clamp(1.0, 3.0) as usize - 1;
    let id = eframe::egui::Id::unique(("adaptive-icon-mask", name, variant));
    if let Some(texture) = context.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let texture = load_mask(context, name, masks[variant]);
    context.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

#[cfg(test)]
#[test]
fn adaptive_mask_retains_fractional_scale_detail() {
    let context = Context::default();
    let masks = [
        include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back.png"
        )
        .as_slice(),
        include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back@2x.png"
        )
        .as_slice(),
        include_bytes!(
            "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_back@3x.png"
        )
        .as_slice(),
    ];
    for (scale, pixels) in [(1.0, 32), (1.25, 64), (2.5, 96)] {
        context.set_pixels_per_point(scale);
        let mut output = context.run_ui(eframe::egui::RawInput::default(), |_| {
            let first = load_adaptive_mask(&context, "test-settings-back", masks);
            let second = load_adaptive_mask(&context, "test-settings-back", masks);
            assert_eq!(first.size(), [pixels; 2]);
            assert_eq!(first.id(), second.id());
        });
        output.textures_delta.clear();
    }
}

fn decode_mask(bytes: &[u8]) -> image::RgbaImage {
    let mut image = decode(bytes);
    for pixel in image.pixels_mut() {
        let opacity = (u16::from(pixel[0]) * u16::from(pixel[3]) / 255) as u8;
        *pixel = image::Rgba([255, 255, 255, opacity]);
    }
    image
}

/// `ui/empty_userpic.cpp: EmptyUserpic::GenerateSavedMessages`.
///
/// Upstream paints the Saved Messages userpic procedurally: a vertical
/// `historyPeerSavedMessagesBg` → `Bg2` gradient plus a bookmark outline drawn
/// with `PaintSavedMessagesInner` (no icon file is used for the art).
pub(super) fn load_saved(context: &Context) -> TextureHandle {
    const SIZE: u32 = 184;
    let (top, bottom) = crate::ui::theme::saved_messages_gradient();
    let top = top.to_array();
    let bottom = bottom.to_array();
    let mut image = image::RgbaImage::new(SIZE, SIZE);
    for (y, row) in image.enumerate_rows_mut() {
        let blend = y as f32 / (SIZE - 1) as f32;
        let color: [u8; 3] = std::array::from_fn(|channel| {
            (top[channel] as f32 + (bottom[channel] as f32 - top[channel] as f32) * blend).round()
                as u8
        });
        for (_, _, pixel) in row {
            *pixel = image::Rgba([color[0], color[1], color[2], 255]);
        }
    }
    paint_saved_messages_bookmark(&mut image);

    crate::ui::avatar::avatar_texture(
        context,
        image,
        i64::MIN,
        crate::ayu::userpic::DEFAULT_AVATAR_CORNERS,
    )
    .expect("saved messages userpic has valid dimensions and corners")
}

/// Geometry from `ui/empty_userpic.cpp: PaintSavedMessagesInner`:
///
/// ```text
/// XXXXXXXXXXXXXXXXXX  ---
/// X                X   |
/// X                X   | height
/// X       XX       X   |
/// X     XX  XX     X   |  ---
/// X   XX      XX   X   |   | add
/// X XX          XX X   |  ---
/// XX              XX  ---
/// |<----width----->|
/// ```
fn paint_saved_messages_bookmark(image: &mut image::RgbaImage) {
    let size = image.width() as f32;
    let thickness = (size * 0.055).round();
    let increment = (thickness as i32 % 2 + image.width() as i32 % 2) as f32;
    let width = (size * 0.15).round() * 2.0 + increment;
    let height = (size * 0.19).round() * 2.0 + increment;
    let add = (size * 0.064).round();

    let left = (size - width) / 2.0;
    let top = (size - height) / 2.0;
    let right = left + width;
    let bottom = top + height;
    let middle = (left + right) / 2.0;
    let half = (top + bottom) / 2.0;

    // Top bracket: round joins upstream.
    stroke_polyline(
        image,
        &[(left, half), (left, top), (right, top), (right, half)],
        thickness,
    );
    // Bottom bracket with the middle notch: miter join upstream.
    stroke_polyline(
        image,
        &[
            (left, half),
            (left, bottom),
            (middle, bottom - add),
            (right, bottom),
            (right, half),
        ],
        thickness,
    );
}

/// Anti-aliased thick polyline in `historyPeerUserpicFg` (white).
fn stroke_polyline(image: &mut image::RgbaImage, points: &[(f32, f32)], thickness: f32) {
    const SUBSAMPLES: u32 = 4;
    let radius = thickness / 2.0;
    let (width, height) = image.dimensions();
    let min_x = points
        .iter()
        .map(|point| point.0)
        .fold(f32::INFINITY, f32::min)
        - radius
        - 1.0;
    let max_x = points
        .iter()
        .map(|point| point.0)
        .fold(f32::NEG_INFINITY, f32::max)
        + radius
        + 1.0;
    let min_y = points
        .iter()
        .map(|point| point.1)
        .fold(f32::INFINITY, f32::min)
        - radius
        - 1.0;
    let max_y = points
        .iter()
        .map(|point| point.1)
        .fold(f32::NEG_INFINITY, f32::max)
        + radius
        + 1.0;
    let from_x = (min_x.floor().max(0.0) as u32).min(width);
    let till_x = (max_x.ceil().max(0.0) as u32).min(width);
    let from_y = (min_y.floor().max(0.0) as u32).min(height);
    let till_y = (max_y.ceil().max(0.0) as u32).min(height);

    for y in from_y..till_y {
        for x in from_x..till_x {
            let mut covered = 0_u32;
            for sy in 0..SUBSAMPLES {
                for sx in 0..SUBSAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / SUBSAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SUBSAMPLES as f32;
                    if distance_to_polyline(px, py, points) <= radius {
                        covered += 1;
                    }
                }
            }
            if covered == 0 {
                continue;
            }
            let coverage = covered as f32 / (SUBSAMPLES * SUBSAMPLES) as f32;
            let pixel = image.get_pixel_mut(x, y);
            for channel in 0..3 {
                pixel[channel] = (255.0 * coverage + f32::from(pixel[channel]) * (1.0 - coverage))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn distance_to_polyline(x: f32, y: f32, points: &[(f32, f32)]) -> f32 {
    let mut best = f32::INFINITY;
    for pair in points.windows(2) {
        best = best.min(distance_to_segment(x, y, pair[0], pair[1]));
    }
    best
}

fn distance_to_segment(x: f32, y: f32, from: (f32, f32), till: (f32, f32)) -> f32 {
    let dx = till.0 - from.0;
    let dy = till.1 - from.1;
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared <= f32::EPSILON {
        0.0
    } else {
        (((x - from.0) * dx + (y - from.1) * dy) / length_squared).clamp(0.0, 1.0)
    };
    let closest_x = from.0 + t * dx;
    let closest_y = from.1 + t * dy;
    ((x - closest_x).powi(2) + (y - closest_y).powi(2)).sqrt()
}

// Telegram/Resources/night.tdesktop-theme → background.png, loaded untiled by
// Window::Theme::loadBackground. The single opaque pixel is the whole image.
const NIGHT_BACKGROUND: &[u8] = include_bytes!("../../assets/night-background.png");

fn background_bytes(theme: super::theme::Embedded) -> &'static [u8] {
    use super::theme::Embedded::*;
    match theme {
        // Rendered from Resources/art/background.tgv with Data::WallPaper::ConstructDefault.
        Classic => include_bytes!("../../assets/theme/classic.png"),
        DayBlue => include_bytes!("../../assets/theme/day-blue.png"),
        Night => NIGHT_BACKGROUND,
        NightGreen => include_bytes!("../../assets/theme/night-green.png"),
    }
}

fn colorize_background(
    image: &mut image::RgbaImage,
    theme: super::theme::Embedded,
    accent: Option<u32>,
) {
    // LoadTheme colorizes archive images; ReadDefaultImage loads the Classic pattern separately.
    if let Some(accent) = accent
        && theme != super::theme::Embedded::Classic
    {
        for pixel in image.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let rgb = u32::from_be_bytes([0, r, g, b]);
            let colored = theme.preview_color(rgb, Some(accent));
            pixel.0 = [colored.r(), colored.g(), colored.b(), a];
        }
    }
}

pub(super) fn wallpaper_texture(
    context: &Context,
    name: &str,
    image: &image::RgbaImage,
    options: TextureOptions,
) -> TextureHandle {
    let limit = context.input(|input| input.max_texture_side).max(1) as u32;
    let scaled;
    let (w, h) = image.dimensions();
    let biggest = w.max(h);
    let image = if biggest > limit {
        let scale = |side: u32| {
            ((u64::from(side) * u64::from(limit) + u64::from(biggest) / 2) / u64::from(biggest))
                .max(1) as u32
        };
        scaled = image::imageops::resize(
            image,
            scale(w),
            scale(h),
            image::imageops::FilterType::Triangle,
        );
        &scaled
    } else {
        image
    };
    context.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        options,
    )
}
#[test]
fn wallpaper_gpu_copy_respects_limit_preserving_original() {
    let context = Context::default();
    let limit = context.input(|input| input.max_texture_side) as u32;
    let original = image::RgbaImage::new(limit * 2, 8);
    let texture = wallpaper_texture(
        &context,
        "wide-wallpaper",
        &original,
        TextureOptions::LINEAR_REPEAT,
    );
    assert_eq!(texture.size(), [limit as usize, 4]);
    assert_eq!(original.dimensions(), (2 * limit, 8));
}

pub(super) fn embedded_bitmap(theme: super::theme::Embedded) -> image::RgbaImage {
    let mut image = decode(background_bytes(theme));
    colorize_background(&mut image, theme, super::theme::Embedded::active_accent());
    image
}

pub(super) fn embedded_background(
    context: &Context,
    theme: super::theme::Embedded,
) -> TextureHandle {
    let image = embedded_bitmap(theme);
    wallpaper_texture(
        context,
        "ayugram-embedded-background",
        &image,
        TextureOptions::LINEAR,
    )
}

#[test]
fn embedded_background_accent_preserves_alpha_and_only_tints_theme_archives() {
    use super::theme::Embedded::*;
    let accent = Some(0xd46c99);
    let mut sample = image::RgbaImage::from_pixel(1, 1, image::Rgba([0x74, 0xb4, 0xe0, 75]));
    colorize_background(&mut sample, Classic, accent);
    assert_eq!(sample.get_pixel(0, 0).0, [0x74, 0xb4, 0xe0, 75]);
    colorize_background(&mut sample, DayBlue, accent);
    let expect = DayBlue.preview_color(0x74b4e0, accent);
    assert_ne!(expect, Color32::from_rgb(0x74, 0xb4, 0xe0));
    assert_eq!(
        sample.get_pixel(0, 0).0,
        [expect.r(), expect.g(), expect.b(), 75]
    );
}
#[cfg(test)]
#[test]
fn embedded_backgrounds_match_their_theme_assets() {
    use super::theme::Embedded::*;
    for (theme, rgb) in [
        (Night, [0x0e, 0x16, 0x21, 0xff]),
        (NightGreen, [0x18, 0x19, 0x1d, 0xff]),
        (DayBlue, [0x74, 0xb4, 0xe0, 0xff]),
    ] {
        let image = decode(background_bytes(theme));
        assert_eq!(image.dimensions(), (1, 1));
        assert_eq!(image.get_pixel(0, 0).0, rgb);
    }
    let classic = decode(background_bytes(Classic));
    assert_eq!(classic.dimensions(), (1440, 2960));
    assert_ne!(classic.get_pixel(0, 0), classic.get_pixel(720, 1480));
}
pub(crate) fn load_image(context: &Context, name: &str, image: image::RgbaImage) -> TextureHandle {
    load_image_with_options(context, name, image, TextureOptions::LINEAR)
}

fn load_image_with_options(
    context: &Context,
    name: &str,
    image: image::RgbaImage,
    options: TextureOptions,
) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    context.load_texture(name, image, options)
}

pub fn media_content(
    context: &Context,
    decoded: DecodedMedia,
    chat_id: i64,
    message_id: i32,
) -> Option<MediaContent> {
    if decoded.frames.is_empty()
        || decoded.frames.len() != decoded.deadlines.len()
        || decoded.width == 0
        || decoded.height == 0
    {
        return None;
    }
    let bytes = decoded
        .frames
        .iter()
        .map(|frame| frame.as_raw().len())
        .sum();
    let frames = decoded
        .frames
        .into_iter()
        .enumerate()
        .map(|(index, frame)| {
            load_image(
                context,
                &format!("media-{chat_id}-{message_id}-{index}"),
                frame,
            )
        })
        .collect();
    Some(MediaContent {
        backdrop: None,
        frames,
        deadlines: decoded.deadlines,
        duration: decoded.duration,
        width: decoded.width,
        height: decoded.height,
        started: Instant::now(),
        bytes,
    })
}

pub fn paint_icon(
    painter: &eframe::egui::Painter,
    texture: &TextureHandle,
    rect: eframe::egui::Rect,
    color: Color32,
) {
    if crate::ui::avatar::paint_avatar(painter, texture, rect, color) {
        return;
    }
    painter.image(
        texture.id(),
        rect,
        eframe::egui::Rect::from_min_max(eframe::egui::Pos2::ZERO, eframe::egui::pos2(1.0, 1.0)),
        color,
    );
}

fn menu_icons(context: &Context) -> HashMap<MenuIcon, TextureHandle> {
    // Every menu icon ships as a 24x24 1x resource plus a 48x48 @2x one; load
    // the variant matching the current DPR instead of scaling the 1x mask.
    macro_rules! native {
        ($($name:ident => $path:literal),+ $(,)?) => {
            HashMap::from([
                (MenuIcon::Community, load_svg_mask(
                    context, "menu-icon-Community", include_bytes!(
                        "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/community.svg"
                    ), 24,
                )),
                $(
                    (
                        MenuIcon::$name,
                        load_mask_for_dpr(
                            context,
                            concat!("menu-icon-", stringify!($name)),
                            include_bytes!(concat!(
                                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                                $path,
                                ".png"
                            )),
                            include_bytes!(concat!(
                                "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                                $path,
                                "@2x.png"
                            )),
                        ),
                    ),
                )+
            ])
        };
    }
    native! {
        NewWindow => "menu/new_window",
        FolderCheck => "player/player_check",
        Profile => "menu/profile",
        Groups => "menu/groups",
        Channel => "menu/channel",
        Contacts => "menu/name_show",
        Calls => "menu/phone",
        AudioVideo => "menu/unmute",
        Saved => "menu/saved_messages",
        LocalRead => "ayu/lread",
        ServerRead => "ayu/sread",
        Settings => "menu/settings",
        Night => "menu/night_mode",
        Ghost => "ayu/ghost",
        Streamer => "ayu/streamer",
        Notifications => "menu/info_notifications",
        Lock => "menu/lock",
        Chat => "menu/chat_bubble",
        Folder => "menu/show_in_folder",
        Manage => "menu/manage",
        Devices => "menu/devices",
        Power => "menu/power_usage",
        Translate => "menu/translate",
        Premium => "menu/premium",
        Shop => "menu/shop",
        Gift => "menu/gift_premium",
        Faq => "menu/faq",
        Features => "emoji/emoji_objects",
        Mute => "menu/mute",
        Unmute => "menu/unmute",
        SoundSelect => "menu/sound_select",
        SoundOn => "menu/sound_enable",
        SoundOff => "menu/sound_disable",
        MuteFor => "menu/mute_for",
        MuteForAny => "menu/mute_for_plain",
        Discussion => "menu/discussion",
        DirectMessages => "menu/chat_discuss",
        Stats => "menu/stats",
        Boosts => "menu/boosts",
        Poll => "menu/create_poll",
        Checklist => "menu/select",
        ChatWallpaper => "menu/colors",
        StoriesArchive => "menu/stories_archive_section",
        AyuActions => "menu/group_reactions",
        Info => "menu/info",
        FirstMessage => "ayu/to_beginning",
        Archive => "menu/archive",
        Clear => "menu/clear",
        Export => "menu/export",
        Report => "menu/report",
        TimedDelete => "menu/auto_delete",
        Leave => "menu/leave",
        Invite => "menu/invite",
        BlockBot => "menu/block",
        RestartBot => "menu/restart_bot",
        Earn => "menu/earn",
        AddToFolder => "menu/add_to_folder",
        AddAccount => "menu/add_account",
        Reply => "menu/reply",
        Edit => "menu/edit",
        Pin => "menu/pin",
        Unpin => "menu/unpin",
        Forward => "menu/forward",
        Copy => "menu/copy",
        Delete => "menu/delete",
        File => "menu/file",
        Download => "menu/download",
        Close => "menu/cancel",
        Search => "menu/search",
        Scale => "settings/interface_scale",
    }
}
