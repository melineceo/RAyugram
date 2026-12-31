use std::collections::{HashMap, VecDeque};

use eframe::egui;

use crate::{
    ayu::userpic::{AvatarCorners, DEFAULT_AVATAR_CORNERS},
    ui::{
        style::{metrics, semibold_font},
        theme::peer_avatar_gradient,
    },
};

/// Same full-size mask as dialogsInaccessibleUserpic in EmptyUserpic.
pub(crate) fn paint_inaccessible(painter: &egui::Painter, rect: egui::Rect) {
    let texture = super::assets::load_adaptive_mask(
        painter.ctx(),
        "dialog-inaccessible-userpic",
        [
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/inaccessible_userpic.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/inaccessible_userpic@2x.png"),
            include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/icons/dialogs/inaccessible_userpic@3x.png"),
        ],
    );
    crate::ui::paint_icon(painter, &texture, rect, super::theme::color("historyPeerUserpicFg"));
}

const FALLBACK_SIZE: u32 = 184;
const MAX_CACHED_FALLBACKS: usize = 256;
type FallbackKey = (egui::Color32, egui::Color32, i32);

/// `ui/empty_userpic.cpp: fontsize = (size * 13) / 33`, semibold
/// (`historyPeerUserpicFont: semiboldFont`).
pub fn letter_font_size(size: f32) -> f32 {
    (size * metrics::AVATAR_LETTER_NUMERATOR) / metrics::AVATAR_LETTER_DENOMINATOR
}

pub fn letter_font(size: f32) -> egui::FontId {
    semibold_font(letter_font_size(size))
}

pub use crate::model::initials as avatar_initials;

/// Paints the initials of an empty userpic exactly like
/// `EmptyUserpic::paint`: `historyPeerUserpicFg` colour (white) centred in the
/// userpic rect.
pub fn paint_letter(painter: &egui::Painter, rect: egui::Rect, name: &str, color: egui::Color32) {
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        avatar_initials(name),
        letter_font(rect.width()),
        color,
    );
}

/// Online badge from `dialogs/dialogs_row.cpp: Row::paintBadge`.
///
/// Upstream carves a transparent ring of `dialogsOnlineBadgeStroke` around the
/// badge with `CompositionMode_Source`; since we paint on top of the avatar we
/// draw the ring in the row background colour instead, which is what becomes
/// visible through the carved hole.
#[allow(dead_code)] // wired by the dialogs row once the badge is drawn
pub fn paint_online_badge(
    painter: &egui::Painter,
    photo_rect: egui::Rect,
    corners: AvatarCorners,
    badge_fg: egui::Color32,
    ring: egui::Color32,
) {
    let size = metrics::DIALOG_ONLINE_BADGE_SIZE.round() as i32;
    let stroke = metrics::DIALOG_ONLINE_BADGE_STROKE.round() as i32;
    let badge = corners.online_badge_rect(photo_rect.width().round() as i32, size, stroke);
    let rect = egui::Rect::from_min_size(
        photo_rect.min + egui::Vec2::new(badge.x as f32, badge.y as f32),
        egui::Vec2::splat(size as f32),
    );
    painter.circle_filled(
        rect.center(),
        size as f32 / 2.0 + metrics::DIALOG_ONLINE_BADGE_STROKE / 2.0,
        ring,
    );
    painter.circle_filled(rect.center(), size as f32 / 2.0, badge_fg);
}

#[derive(Clone, Default)]
struct FallbackCache {
    textures: HashMap<FallbackKey, egui::TextureHandle>,
    order: VecDeque<FallbackKey>,
}

impl FallbackCache {
    fn touch(&mut self, key: FallbackKey) -> Option<egui::TextureHandle> {
        let texture = self.textures.get(&key)?.clone();
        self.order.retain(|cached| *cached != key);
        self.order.push_back(key);
        while self.order.len() > MAX_CACHED_FALLBACKS {
            if let Some(expired) = self.order.pop_front() {
                self.textures.remove(&expired);
            }
        }
        Some(texture)
    }
}

fn fallback_cache_id() -> egui::Id {
    egui::Id::unique("fallback-avatar-cache")
}

pub(super) fn clear_fallback_cache(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<FallbackCache>(fallback_cache_id()));
}

pub fn cached_fallback_texture(
    context: &egui::Context,
    chat_id: i64,
    corners: i32,
) -> Option<egui::TextureHandle> {
    peer_fallback_texture(context, chat_id, corners, None)
}

pub(super) fn peer_fallback_texture(
    context: &egui::Context,
    chat_id: i64,
    corners: i32,
    name_color: Option<crate::model::PeerNameColor>,
) -> Option<egui::TextureHandle> {
    let (top, bottom) = peer_avatar_gradient(chat_id, name_color);
    gradient_texture(context, chat_id, corners, top, bottom)
}

pub(super) fn gradient_texture(
    context: &egui::Context, chat_id: i64, corners: i32,
    top: egui::Color32, bottom: egui::Color32,
) -> Option<egui::TextureHandle> {
    let key = (top, bottom, corners);
    let cached = context.data_mut(|data| {
        data.get_temp_mut_or_default::<FallbackCache>(fallback_cache_id())
            .touch(key)
    });
    if cached.is_some() {
        return cached;
    }
    let texture = fallback_texture(context, chat_id, corners, top, bottom)?;
    context.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<FallbackCache>(fallback_cache_id());
        cache.textures.insert(key, texture.clone());
        cache.touch(key)
    })
}

fn fallback_texture(
    context: &egui::Context,
    chat_id: i64,
    corners: i32,
    top: egui::Color32,
    bottom: egui::Color32,
) -> Option<egui::TextureHandle> {
    let top = top.to_array();
    let bottom = bottom.to_array();
    // The gradient varies only vertically. The avatar painter applies the mask.
    let mut image = image::RgbaImage::new(1, FALLBACK_SIZE);
    for (y, row) in image.enumerate_rows_mut() {
        let blend = y as f32 / (FALLBACK_SIZE - 1) as f32;
        let color: [u8; 3] = std::array::from_fn(|channel| {
            (top[channel] as f32 + (bottom[channel] as f32 - top[channel] as f32) * blend).round()
                as u8
        });
        for (_, _, pixel) in row {
            *pixel = image::Rgba([color[0], color[1], color[2], 255]);
        }
    }
    avatar_texture(context, image, chat_id ^ i64::MIN, corners)
}

pub fn avatar_texture(
    context: &egui::Context,
    image: image::RgbaImage,
    chat_id: i64,
    corners: i32,
) -> Option<egui::TextureHandle> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }

    let corners = AvatarCorners::new(corners, DEFAULT_AVATAR_CORNERS)
        .or_else(|| AvatarCorners::new(DEFAULT_AVATAR_CORNERS, DEFAULT_AVATAR_CORNERS))?;
    let name = if corners.value() == 0 {
        format!("avatar-{chat_id}")
    } else {
        format!("avatar-{chat_id}-{}", corners.value())
    };
    let color_image = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    let texture = context.load_texture(name, color_image, options);
    context.data_mut(|data| {
        data.insert_temp(avatar_corners_id(texture.id()), corners);
    });
    Some(texture)
}

// Texture handles survive a session switch, per-widget egui memory does not.
pub(crate) fn refresh_corners(app: &crate::app::RAyugramApp) {
    if let Some(corners) = AvatarCorners::new(app.ayu.avatar_corners, DEFAULT_AVATAR_CORNERS) {
        app.context.data_mut(|data| {
            for texture in app.avatars.values() {
                data.insert_temp(avatar_corners_id(texture.id()), corners);
            }
        });
    }
}

pub(crate) fn paint_avatar(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    rect: egui::Rect,
    color: egui::Color32,
) -> bool {
    let corners = painter
        .ctx()
        .data(|data| data.get_temp::<AvatarCorners>(avatar_corners_id(texture.id())));
    let Some(corners) = corners else {
        return false;
    };
    let radius = corners.rect_radius(f64::from(rect.width()), f64::from(rect.height()));
    if radius <= 0.0 {
        return false;
    }
    let radius = radius.round().clamp(0.0, f64::from(u8::MAX)) as u8;
    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.add(
        egui::epaint::RectShape::filled(rect, egui::CornerRadius::same(radius), color)
            .with_texture(texture.id(), uv),
    );
    true
}

/// ui/userpic_view.cpp and AyuUserpic::ShouldOverrideShape.
pub(super) fn peer_radius(size: f32, forum: bool, single_radius: bool, corners: i32) -> u8 {
    let radius = if forum && !single_radius {
        size * 0.30
    } else {
        AvatarCorners::new(corners, DEFAULT_AVATAR_CORNERS)
            .map_or(size / 2., |value| value.radius(f64::from(size)) as f32)
    };
    radius.round() as u8
}

#[test]
fn forum_and_person_userpics_follow_the_selected_corner_policy() {
    assert_eq!(peer_radius(42., true, false, 23), 13);
    assert_eq!(peer_radius(72., true, false, 23), 22);
    assert_eq!(peer_radius(80., true, false, 23), 24);
    assert_eq!(peer_radius(80., true, true, 23), 40);
    assert_eq!(peer_radius(72., false, false, 23), 36);
    assert_eq!(peer_radius(72., false, false, 0), 0);
    assert_eq!(peer_radius(72., true, true, 0), 0);
}

/// Ui::ForumUserpicRadiusMultiplier, including no-photo gradients.
/// Callers that force AyuGram's shared corner radius use paint_icon instead.
pub(super) fn paint_forum(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    rect: egui::Rect,
) {
    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
    painter.add(
        egui::epaint::RectShape::filled(
            rect,
            peer_radius(rect.width(), true, false, DEFAULT_AVATAR_CORNERS),
            egui::Color32::WHITE,
        )
        .with_texture(texture.id(), uv),
    );
}

/// `PaintMonoforumShape` uses a circle and a tail formed by two elliptical arcs.
pub(super) fn paint_monoforum(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    rect: egui::Rect,
) {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.add(
        egui::epaint::RectShape::filled(
            rect,
            egui::CornerRadius::same((rect.width() / 2.0).round() as u8),
            egui::Color32::WHITE,
        )
        .with_texture(texture.id(), uv),
    );

    let mut tail = egui::Mesh::with_texture(texture.id());
    let points = std::iter::once(egui::pos2(0.5, 0.5))
        .chain((1..=8).map(|step| {
            let angle = FRAC_PI_2 * step as f32 / 8.0;
            egui::pos2(0.5 * angle.cos(), 0.5 + 0.5 * angle.sin())
        }))
        .chain((1..=8).map(|step| {
            let angle = FRAC_PI_2 - FRAC_PI_4 * step as f32 / 8.0;
            egui::pos2(0.25 * angle.cos(), -0.5 + 1.5 * angle.sin())
        }));
    for uv in points {
        tail.vertices.push(egui::epaint::Vertex {
            pos: rect.min + uv.to_vec2() * rect.size(),
            uv,
            color: egui::Color32::WHITE,
        });
    }
    for index in 1..(tail.vertices.len() as u32 - 1) {
        tail.add_triangle(0, index, index + 1);
    }
    painter.add(egui::Shape::mesh(tail));
}

fn avatar_corners_id(texture: egui::TextureId) -> egui::Id {
    egui::Id::unique(("avatar-corners", texture))
}

#[test]
fn peer_userpic_follows_cloud_color_even_when_the_default_gradient_is_cached() {
    use crate::model::PeerNameColor::{Collectible, Palette};
    let ctx = egui::Context::default();
    let texture = |id, color| {
        peer_fallback_texture(&ctx, id, DEFAULT_AVATAR_CORNERS, color)
            .unwrap()
            .id()
    };
    let default = texture(14, None);
    let green = texture(3, None);
    assert_ne!(default, green);
    assert_eq!(texture(14, Some(Palette(10))), green);
    assert_eq!(texture(14, Some(Palette(67))), green);
    assert_eq!(texture(14, Some(Collectible { light: 3, dark: None })), default);
    assert_eq!(texture(14, None), default);
}

#[test]
fn chat_placeholders_share_a_single_column_per_gradient() {
    let ctx = egui::Context::default();
    let textures = (1..=40)
        .map(|id| cached_fallback_texture(&ctx, id, DEFAULT_AVATAR_CORNERS).unwrap())
        .collect::<Vec<_>>();
    assert!(textures.iter().all(|texture| texture.size()[0] == 1));
    let ids = textures
        .iter()
        .map(egui::TextureHandle::id)
        .collect::<std::collections::HashSet<_>>();
    assert!(ids.len() <= 8);
}
