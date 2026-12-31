use std::{f32::consts::TAU, sync::Arc};

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Vec2, pos2, vec2};
use image::{RgbaImage, imageops};
use resvg::tiny_skia as sk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Pen,
    Arrow,
    Marker,
    Blur,
    Eraser,
    Circle,
    Rectangle,
    Star,
    Bubble,
}

#[derive(Clone)]
pub(super) enum Mark {
    Stroke {
        tool: Tool,
        points: Arc<[Pos2]>,
        width: f32,
        color: Color32,
        filled: bool,
    },
    Object(Object),
}

#[derive(Clone)]
pub(super) struct Object {
    pub point: Pos2,
    pub angle: f32,
    pub scale: f32,
    pub flipped: bool,
    content: Content,
}

#[derive(Clone)]
enum Content {
    Shape {
        tool: Tool,
        size: Vec2,
        width: f32,
        color: Color32,
        filled: bool,
    },
    Text {
        path: Arc<sk::Path>,
        color: Color32,
    },
    Sticker(Arc<sk::Pixmap>),
}

impl Object {
    pub fn shape(
        point: Pos2,
        angle: f32,
        tool: Tool,
        size: Vec2,
        width: f32,
        color: Color32,
        filled: bool,
    ) -> Self {
        Self::new(
            point,
            angle,
            false,
            Content::Shape {
                tool,
                size,
                width,
                color,
                filled,
            },
        )
    }

    pub fn text(
        point: Pos2,
        angle: f32,
        flipped: bool,
        text: &str,
        color: Color32,
    ) -> Option<Self> {
        // Extract glyphs before converting to scene units to preserve the font engine's
        // fractional outline coordinates.
        const OUTLINE_SIZE: f32 = 64.;
        let path = crate::ui::text_outline::text_path(text, OUTLINE_SIZE, include_bytes!("../../../../assets/fonts/OpenSans-SemiBold.ttf"))?;
        let bounds = path.bounds();
        let scale = 0.055 / OUTLINE_SIZE;
        let path = path.transform(sk::Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            -(bounds.left() + bounds.right()) * scale / 2.,
            -(bounds.top() + bounds.bottom()) * scale / 2.,
        ))?;
        Some(Self::new(
            point,
            angle,
            flipped,
            Content::Text {
                path: Arc::new(path),
                color,
            },
        ))
    }

    pub fn sticker(point: Pos2, angle: f32, flipped: bool, image: &RgbaImage) -> Option<Self> {
        Some(Self::new(
            point,
            angle,
            flipped,
            Content::Sticker(Arc::new(pixmap(image)?)),
        ))
    }

    fn new(point: Pos2, angle: f32, flipped: bool, content: Content) -> Self {
        Self {
            point,
            angle,
            scale: 1.,
            flipped,
            content,
        }
    }

    pub fn size(&self) -> Vec2 {
        match &self.content {
            Content::Shape {
                size, width, tool, ..
            } => {
                if *tool == Tool::Arrow {
                    vec2(size.x, ((width / self.scale) * 5.).max(0.04))
                } else {
                    *size
                }
            }
            Content::Text { path, .. } => vec2(path.bounds().width(), path.bounds().height()),
            Content::Sticker(sprite) => {
                let pixels = vec2(sprite.width() as f32, sprite.height() as f32);
                pixels * (0.28 / pixels.max_elem())
            }
        }
    }

    pub fn is_text(&self) -> bool {
        matches!(self.content, Content::Text { .. })
    }

    fn paint(&self, layer: &mut sk::Pixmap, image: Vec2) {
        let unit = image.min_elem() * self.scale;
        let center = self.point.to_vec2() * image;
        let (sin, cos) = self.angle.sin_cos();
        let mirror = if self.flipped { -1. } else { 1. };
        let transform = sk::Transform::from_row(
            cos * unit * mirror,
            sin * unit * mirror,
            -sin * unit,
            cos * unit,
            center.x,
            center.y,
        );
        match &self.content {
            Content::Shape {
                tool,
                size,
                width,
                color,
                filled,
            } => {
                let width = *width / self.scale;
                let half = if *tool == Tool::Arrow {
                    vec2((size.x - width).max(0.001) / 2., 0.)
                } else {
                    (*size - Vec2::splat(width)).max(Vec2::splat(0.001)) / 2.
                };
                let Some(path) = stroke_path(*tool, &[(-half).to_pos2(), half.to_pos2()], width)
                else {
                    return;
                };
                let ink = solid(*color);
                if *filled && *tool != Tool::Arrow {
                    layer.fill_path(&path, &ink, sk::FillRule::Winding, transform, None);
                }
                let stroke = sk::Stroke {
                    width,
                    line_cap: sk::LineCap::Round,
                    line_join: sk::LineJoin::Round,
                    ..Default::default()
                };
                layer.stroke_path(&path, &ink, &stroke, transform, None);
            }
            Content::Text { path, color } => {
                layer.fill_path(path, &solid(*color), sk::FillRule::Winding, transform, None);
            }
            Content::Sticker(sprite) => {
                let size = vec2(sprite.width() as f32, sprite.height() as f32);
                let scale = 0.28 / size.max_elem();
                let local = sk::Transform::from_row(
                    scale,
                    0.,
                    0.,
                    scale,
                    -size.x * scale / 2.,
                    -size.y * scale / 2.,
                );
                layer.draw_pixmap(
                    0,
                    0,
                    sprite.as_ref().as_ref(),
                    &sk::PixmapPaint {
                        quality: sk::FilterQuality::Bilinear,
                        ..Default::default()
                    },
                    transform.pre_concat(local),
                    None,
                );
            }
        }
    }
}

fn solid(color: Color32) -> sk::Paint<'static> {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let mut paint = sk::Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color_rgba8(r, g, b, a);
    paint
}

pub(super) fn decode(source: &ColorImage) -> RgbaImage {
    let [width, height] = source.size;
    let pixels = source
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    RgbaImage::from_raw(width as u32, height as u32, pixels).unwrap()
}

pub(super) fn preview(image: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

pub(super) fn render(source: &RgbaImage, marks: &[Mark], rotation: u8, flip: bool) -> RgbaImage {
    render_with_draft(source, marks, None, rotation, flip)
}

pub(super) fn render_with_draft(
    source: &RgbaImage,
    marks: &[Mark],
    draft: Option<&Object>,
    rotation: u8,
    flip: bool,
) -> RgbaImage {
    let (width, height) = source.dimensions();
    let Some(mut layer) = sk::Pixmap::new(width, height) else {
        return source.clone();
    };
    let scale = vec2(width as f32, height as f32);
    let pixel = |p: Pos2| (p.to_vec2() * scale).to_pos2();
    let unit = scale.x.min(scale.y);
    let mut filtered = None;
    for mark in marks {
        match mark {
            Mark::Stroke {
                tool,
                points,
                width,
                color,
                filled,
            } => {
                let points: Vec<_> = points.iter().copied().map(pixel).collect();
                let strength = if *tool == Tool::Marker {
                    2.5
                } else if *tool == Tool::Blur {
                    3.
                } else {
                    1.
                };
                let stroke = sk::Stroke {
                    width: (width * unit * strength).max(1.),
                    line_cap: sk::LineCap::Round,
                    line_join: sk::LineJoin::Round,
                    ..Default::default()
                };
                let Some(path) = stroke_path(*tool, &points, stroke.width) else {
                    continue;
                };
                let mut paint = sk::Paint {
                    anti_alias: true,
                    ..Default::default()
                };
                let ink = color.to_srgba_unmultiplied();
                paint.set_color_rgba8(
                    ink[0],
                    ink[1],
                    ink[2],
                    if *tool == Tool::Marker { 89 } else { 255 },
                );
                if *tool == Tool::Eraser {
                    paint.blend_mode = sk::BlendMode::Clear;
                }
                if *tool == Tool::Blur {
                    let Some(mut mask) = sk::Pixmap::new(source.width(), source.height()) else {
                        continue;
                    };
                    mask.stroke_path(&path, &paint, &stroke, sk::Transform::identity(), None);
                    let mask = sk::Mask::from_pixmap(mask.as_ref(), sk::MaskType::Alpha);
                    let blurred =
                        filtered.get_or_insert_with(|| pixmap(&imageops::blur(source, 20.)));
                    if let Some(blurred) = blurred {
                        layer.draw_pixmap(
                            0,
                            0,
                            blurred.as_ref(),
                            &sk::PixmapPaint::default(),
                            sk::Transform::identity(),
                            Some(&mask),
                        );
                    }
                } else if *filled
                    && matches!(
                        tool,
                        Tool::Circle | Tool::Rectangle | Tool::Star | Tool::Bubble
                    )
                {
                    layer.fill_path(
                        &path,
                        &paint,
                        sk::FillRule::Winding,
                        sk::Transform::identity(),
                        None,
                    );
                } else {
                    layer.stroke_path(&path, &paint, &stroke, sk::Transform::identity(), None);
                }
            }
            Mark::Object(_) => {}
        }
    }
    for mark in marks {
        if let Mark::Object(object) = mark {
            object.paint(&mut layer, scale);
        }
    }
    if let Some(object) = draft {
        object.paint(&mut layer, scale);
    }
    let pixels = layer
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        })
        .collect();
    let mut image = source.clone();
    if let Some(layer) = RgbaImage::from_raw(width, height, pixels) {
        imageops::overlay(&mut image, &layer, 0, 0);
    }
    if flip {
        imageops::flip_horizontal_in_place(&mut image);
    }
    match rotation % 4 {
        1 => imageops::rotate90(&image),
        2 => imageops::rotate180(&image),
        3 => imageops::rotate270(&image),
        _ => image,
    }
}

pub(super) fn crop(image: &RgbaImage, normalized: Rect) -> RgbaImage {
    let axis = |min: f32, max: f32, side: u32| {
        let start = ((min * side as f32).round() as u32).min(side - 1);
        let end = ((max * side as f32).round() as u32).clamp(start + 1, side);
        (start, end - start)
    };
    let (x, width) = axis(normalized.left(), normalized.right(), image.width());
    let (y, height) = axis(normalized.top(), normalized.bottom(), image.height());
    imageops::crop_imm(image, x, y, width, height).to_image()
}

fn pixmap(image: &RgbaImage) -> Option<sk::Pixmap> {
    let pixels = image
        .pixels()
        .flat_map(|pixel| {
            let p = sk::ColorU8::from_rgba(pixel[0], pixel[1], pixel[2], pixel[3]).premultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect();
    sk::Pixmap::from_vec(pixels, sk::IntSize::from_wh(image.width(), image.height())?)
}

fn stroke_path(tool: Tool, points: &[Pos2], width: f32) -> Option<sk::Path> {
    let [first, ..] = points else {
        return None;
    };
    let last = *points.last()?;
    let mut path = sk::PathBuilder::new();
    if matches!(
        tool,
        Tool::Circle | Tool::Rectangle | Tool::Star | Tool::Bubble
    ) {
        let bounds = Rect::from_two_pos(*first, last);
        let rect =
            sk::Rect::from_ltrb(bounds.left(), bounds.top(), bounds.right(), bounds.bottom())?;
        match tool {
            Tool::Circle => path.push_oval(rect),
            Tool::Rectangle => {
                let (left, top, right, bottom) =
                    (rect.left(), rect.top(), rect.right(), rect.bottom());
                let r = rect.width().min(rect.height()) * 0.234 / 2.;
                let handle = r * (1. - 0.552_284_8);
                path.move_to(left + r, top);
                path.line_to(right - r, top);
                path.cubic_to(right - handle, top, right, top + handle, right, top + r);
                path.line_to(right, bottom - r);
                path.cubic_to(
                    right,
                    bottom - handle,
                    right - handle,
                    bottom,
                    right - r,
                    bottom,
                );
                path.line_to(left + r, bottom);
                path.cubic_to(
                    left + handle,
                    bottom,
                    left,
                    bottom - handle,
                    left,
                    bottom - r,
                );
                path.line_to(left, top + r);
                path.cubic_to(left, top + handle, left + handle, top, left + r, top);
                path.close();
            }
            Tool::Star => {
                for index in 0..10 {
                    let angle = TAU * (index as f32 / 10. - 0.25);
                    let scale = if index % 2 == 0 { 0.5 } else { 0.23 };
                    let p =
                        bounds.center() + bounds.size() * vec2(angle.cos(), angle.sin()) * scale;
                    if index == 0 {
                        path.move_to(p.x, p.y);
                    } else {
                        path.line_to(p.x, p.y);
                    }
                }
                path.close();
            }
            Tool::Bubble => {
                path.move_to(bounds.left(), bounds.top());
                path.line_to(bounds.right(), bounds.top());
                path.line_to(bounds.right(), bounds.bottom() - bounds.height() * 0.2);
                path.line_to(bounds.center().x, bounds.bottom() - bounds.height() * 0.2);
                path.line_to(bounds.left() + bounds.width() * 0.25, bounds.bottom());
                path.line_to(
                    bounds.left() + bounds.width() * 0.25,
                    bounds.bottom() - bounds.height() * 0.2,
                );
                path.line_to(bounds.left(), bounds.bottom() - bounds.height() * 0.2);
                path.close();
            }
            _ => unreachable!(),
        }
    } else if tool == Tool::Arrow {
        let vector = last - *first;
        if vector.length() <= f32::EPSILON {
            return None;
        }
        let back = -vector.normalized() * (width * 2.5).min(vector.length() / 2.);
        let turn = egui::emath::Rot2::from_angle(26_f32.to_radians());
        let a = last + turn * back;
        let b = last + turn.inverse() * back;
        path.move_to(first.x, first.y);
        path.line_to(last.x, last.y);
        path.move_to(a.x, a.y);
        path.line_to(last.x, last.y);
        path.line_to(b.x, b.y);
    } else {
        path.move_to(first.x, first.y);
        if points.len() == 1 {
            path.line_to(first.x + 0.01, first.y);
        }
        for point in &points[1..] {
            path.line_to(point.x, point.y);
        }
    }
    path.finish()
}

pub(super) fn normalized_in(rect: Rect, point: Pos2) -> Pos2 {
    let p = (point - rect.min) / rect.size();
    pos2(p.x.clamp(0., 1.), p.y.clamp(0., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_edit_keeps_original_and_crops_after_rotation() {
        let input = RgbaImage::from_pixel(160, 80, image::Rgba([255, 255, 255, 255]));
        let mark = Mark::Stroke {
            tool: Tool::Pen,
            points: Arc::from([pos2(0.20, 0.5), pos2(0.80, 0.5)]),
            width: 0.07,
            color: Color32::RED,
            filled: false,
        };
        let edited = render(&input, &[mark], 1, false);
        assert_eq!(edited.dimensions(), (80, 160));
        assert_eq!(input.get_pixel(80, 40).0, [255, 255, 255, 255]);
        assert_eq!(edited.get_pixel(40, 80).0, [255, 0, 0, 255]);
        let exported = crop(
            &edited,
            Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75)),
        );
        assert_eq!(exported.dimensions(), (40, 80));
        assert_eq!(exported.get_pixel(20, 40).0, [255, 0, 0, 255]);
    }

    #[test]
    fn object_transform_affects_export_and_leaves_its_old_position_clear() {
        let input = RgbaImage::from_pixel(200, 100, image::Rgba([255, 255, 255, 255]));
        let mut object = Object::shape(
            pos2(0.2, 0.5),
            0.,
            Tool::Rectangle,
            vec2(0.36, 0.14),
            0.02,
            Color32::RED,
            true,
        );
        object.point = pos2(0.7, 0.5);
        object.angle = std::f32::consts::FRAC_PI_2;
        object.scale = 2.;
        let exported = render(&input, &[Mark::Object(object)], 0, false);
        assert_eq!(exported.get_pixel(40, 50).0, [255, 255, 255, 255]);
        assert_eq!(exported.get_pixel(140, 80).0, [255, 0, 0, 255]);
        assert_eq!(exported.get_pixel(160, 50).0, [255, 255, 255, 255]);
    }

    #[test]
    fn sticker_uses_the_same_center_in_the_preview_and_export() {
        let source = RgbaImage::new(200, 100);
        let sticker = RgbaImage::from_pixel(20, 10, image::Rgba([0, 255, 0, 255]));
        let mut object = Object::sticker(pos2(0.7, 0.5), 0., false, &sticker).unwrap();
        object.scale = 1.5;
        let draft = render_with_draft(&source, &[], Some(&object), 0, false);
        let exported = render(&source, &[Mark::Object(object)], 0, false);
        assert_eq!(exported, draft);
        assert_eq!(exported.get_pixel(140, 50).0, [0, 255, 0, 255]);
        assert_eq!(exported.get_pixel(40, 50).0, [0, 0, 0, 0]);
    }

    #[test]
    fn cyrillic_text_renders_after_moving_and_scaling() {
        let source = RgbaImage::new(240, 120);
        let mut object = Object::text(pos2(0.33, 0.5), 0., false, "Тест", Color32::WHITE).unwrap();
        object.point = pos2(0.7, 0.5);
        object.scale = 2.;
        let exported = render(&source, &[Mark::Object(object)], 0, false);
        let painted: Vec<_> = exported
            .enumerate_pixels()
            .filter(|(_, _, p)| p[3] > 0)
            .collect();
        assert!(!painted.is_empty());
        assert!(
            painted
                .iter()
                .all(|(x, y, _)| *x > 140 && *x < 196 && *y > 45 && *y < 75)
        );
    }

    #[test]
    fn normalized_text_preserves_glyph_curves_and_holes() {
        let object = Object::text(pos2(0.5, 0.5), 0., false, "О", Color32::WHITE).unwrap();
        let Content::Text { path, .. } = &object.content else {
            unreachable!();
        };
        let curves = path
            .segments()
            .filter(|segment| {
                matches!(
                    segment,
                    sk::PathSegment::QuadTo(..) | sk::PathSegment::CubicTo(..)
                )
            })
            .count();
        assert!(curves >= 8);
        let image = RgbaImage::new(400, 400);
        let exported = render(&image, &[Mark::Object(object)], 0, false);
        assert_eq!(exported.get_pixel(200, 200)[3], 0);
        assert!(exported.pixels().any(|pixel| pixel[3] == 255));
    }
}
