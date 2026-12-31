//! Decorative layer shared by the Premium and business video previews.
//! Geometry, alpha and timing come from premium.style, premium_promo_particles
//! and drifting_particles. Use local coordinates so moving a window doesn't
//! respawn its particles. No timers or repaint requests while animation is off.
use crate::ui::{assets, power, theme::semibold};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Vec2, emath::Rot2, pos2, vec2};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Stars,
    Matrix,
    Speed,
    Greetings,
    Management,
    Emoji,
    Ads,
    Avatars,
    Tags,
    Formatting,
    Badge,
}

impl Effect {
    fn of(key: &str) -> Self {
        match key {
            "more_upload" => Self::Matrix,
            "faster_download" => Self::Speed,
            "translations" => Self::Greetings,
            "advanced_chat_management" => Self::Management,
            "animated_emoji" | "infinite_reactions" => Self::Emoji,
            "no_ads" => Self::Ads,
            "animated_userpics" => Self::Avatars,
            "saved_tags" => Self::Tags,
            "rich_formatting" => Self::Formatting,
            "profile_badge" => Self::Badge,
            _ => Self::Stars,
        }
    }

    fn count(self) -> usize {
        match self {
            Self::Stars => 400,
            Self::Speed => 200,
            Self::Greetings => 25,
            Self::Matrix => 0,
            _ => 40,
        }
    }
}

// Stable per item, per generation. The rest of the UI's random stream and
// the rates of other effects are independent of the number of paint passes.
fn sample(mut seed: u32) -> f32 {
    seed = (seed ^ (seed >> 16)).wrapping_mul(0x7feb352d);
    seed = (seed ^ (seed >> 15)).wrapping_mul(0x846ca68b);
    ((seed ^ (seed >> 16)) >> 8) as f32 / 16777216.
}

fn motion(now: f64, last: Option<f64>, running: bool) -> f32 {
    match last {
        Some(t) if running && now > t => ((now - t) * 1000.).clamp(4., 50.) as f32,
        _ => 0.,
    }
}

fn speed(progress: f32) -> f32 {
    let plateau = (9. * progress.min(1. - progress)).clamp(0., 1.);
    600. * (0.02 + 0.98 * plateau)
}

fn matrix(painter: &egui::Painter, bounds: Rect, phone: Rect, time: f32) {
    const DIGITS: [&str; 16] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
    ];
    let skip = phone.shrink(16.);
    let rows = (bounds.height() / 16.) as i32;
    for column in 0..=(bounds.width() / 16.) as u32 {
        let start = (sample(column + 102) * rows as f32) as i32 + (time / 50.) as i32;
        let interval = 6 + (sample(column + 521) * 7.) as i32;
        let mut head = start % interval;
        while head <= rows + 9 {
            let seed = column.wrapping_mul(5791) ^ (start - head) as u32;
            let len = 4 + (sample(seed) * 6.) as i32;
            for y in 0.max(head - len)..head.min(rows + 1) {
                let at = bounds.min + vec2(16. * column as f32, 16. * y as f32);
                if skip.contains(at) {
                    continue;
                }
                let alpha = 30. * (1. - 0.8 * (head - y) as f32 / (len - 1) as f32).max(0.);
                let id = column * 1000 + y as u32;
                let period = 150. + 300. * sample(id + 444);
                let local = time + sample(id + 111) * period;
                let blend = (1. - (period - local % period) / 150.).max(0.);
                let offset = id.wrapping_mul(6571).wrapping_add((local / period) as u32);
                for (i, mix) in [(offset, 1. - blend), (offset.wrapping_add(1), blend)] {
                    if alpha * mix < 0.5 {
                        continue;
                    }
                    painter.text(
                        at + vec2(8., 10.),
                        Align2::CENTER_CENTER,
                        DIGITS[(sample(i) * 16.) as usize],
                        semibold(16.),
                        Color32::from_white_alpha((alpha * mix).round() as u8),
                    );
                }
            }
            head += interval;
        }
    }
}

// Batch by SVG mask instead of submitting a draw call for every sprite.
type Sprite = (&'static [u8], u32);
macro_rules! icon {
    ($name:literal, $size:literal) => {
        (
            include_bytes!(concat!(
                "../../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/premium/",
                $name,
                ".svg"
            )),
            $size,
        )
    };
}

fn sprites(effect: Effect) -> &'static [Sprite] {
    const STAR: &[u8] = super::super::artwork::STAR_SVG.as_bytes();
    match effect {
        Effect::Management => &[
            icon!("folder", 14),
            icon!("bubble", 16),
            icon!("settings", 15),
        ],
        Effect::Emoji => &[icon!("smile1", 14), icon!("smile2", 16), icon!("like", 15)],
        Effect::Ads => &[
            icon!("adsbubble", 14),
            icon!("like", 18),
            icon!("noads", 18),
        ],
        Effect::Avatars => &[icon!("video2", 14), icon!("video", 16), icon!("user", 15)],
        Effect::Tags => &[icon!("tag", 14), icon!("check", 18), icon!("star", 18)],
        Effect::Formatting => &[
            icon!("list", 14),
            icon!("math", 18),
            icon!("table", 18),
            icon!("superscript", 18),
            icon!("bold", 18),
            icon!("code", 18),
        ],
        Effect::Badge => &[(b"", 14), (STAR, 16), (STAR, 15)],
        Effect::Stars => &[(b"", 4), (b"", 12), (b"", 10)],
        _ => &[],
    }
}

fn four_point(side: u32, blur: bool) -> image::RgbaImage {
    let half = side as f32 * 0.5;
    let notch = (half * 0.98).floor();
    // Fourfold symmetry. Average subpixels at the boundary of each arm.
    let mut coverage = image::GrayImage::from_fn(side, side, |x, y| {
        let mut hits = 0;
        for i in 0..16 {
            let dx = (x as f32 + ((i % 4) as f32 + 0.5) / 4. - half).abs();
            let dy = (y as f32 + ((i / 4) as f32 + 0.5) / 4. - half).abs();
            if dx.min(dy) * notch <= (half - dx.max(dy)) * (half - notch) {
                hits += 1
            }
        }
        image::Luma([(hits * 255 / 16) as u8])
    });
    if blur {
        for vertical in [false, true] {
            coverage = image::GrayImage::from_fn(side, side, |x, y| {
                let sample = |pos: u32, delta: i32| pos.saturating_add_signed(delta).min(side - 1);
                let sum: u16 = (-2..=2)
                    .map(|d| {
                        let p = if vertical {
                            (x, sample(y, d))
                        } else {
                            (sample(x, d), y)
                        };
                        u16::from(coverage[p][0])
                    })
                    .sum();
                image::Luma([(sum / 5) as u8])
            });
        }
    }
    image::RgbaImage::from_fn(side, side, |x, y| {
        image::Rgba([255, 255, 255, coverage[(x, y)][0]])
    })
}

#[derive(Default)]
struct Particle {
    pos: Pos2,
    velocity: Vec2,
    age: f32,
    duration: f32,
    rotation: f32,
    alpha: f32,
    index: usize,
    scale: f32,
}

pub(super) struct Field {
    kind: Effect,
    size: Vec2,
    device: Rect,
    textures: Vec<egui::TextureHandle>,
    items: Vec<Particle>,
    time: f32,
    last: Option<f64>,
    seed: u32,
    words: Vec<&'static str>,
}

// The labels in HelloWords() are localized artwork, not UI translations.
const GREETINGS: &[&str] = &[
    "Hello",
    "Привіт",
    "Привет",
    "Bonjour",
    "Hola",
    "Ciao",
    "Olá",
    "여보세요",
    "你好",
    "Salve",
    "Sveiki",
    "Halo",
    "გამარჯობა",
    "Hallå",
    "Salam",
    "Tere",
    "Dia dhuit",
    "こんにちは",
    "Сайн уу",
    "Bongu",
    "Ahoj",
    "γεια",
    "Zdravo",
    "नमस्ते",
    "Habari",
    "Hallo",
    "ជំរាបសួរ",
    "مرحبًا",
    "ನಮಸ್ಕಾರ",
    "Салам",
    "Silav li wir",
    "سڵاو",
    "Kif inti",
    "Talofa",
    "Thobela",
    "हॅलो",
    "ሰላም",
    "Здраво",
    "ഹലോ",
    "ہیلو",
    "ꯍꯦꯜꯂꯣ",
    "Alô",
    "வணக்கம்",
    "Mhoro",
    "Moni",
    "Alo",
    "สวัสดี",
    "Salom",
    "Բարեւ",
];

impl Field {
    fn new(ui: &egui::Ui, kind: Effect, size: Vec2, device: Rect) -> Self {
        let textures = sprites(kind)
            .iter()
            .map(|&(bytes, side)| {
                if bytes.is_empty() {
                    assets::load_image(
                        ui.ctx(),
                        "promo-spark",
                        four_point(side, kind == Effect::Stars),
                    )
                } else {
                    assets::load_svg_mask(ui.ctx(), "promo-symbol", bytes, 2 * side)
                }
            })
            .collect();
        let mut words = Vec::new();
        if kind == Effect::Greetings {
            // Do not draw missing-glyph rectangles on a system lacking a script.
            ui.fonts_mut(|fonts| {
                let font = semibold(24.);
                words.extend(
                    GREETINGS
                        .iter()
                        .copied()
                        .filter(|word| fonts.has_glyphs(&font, word)),
                );
            });
        }
        let mut field = Self {
            kind,
            size,
            device,
            textures,
            time: 0.,
            last: None,
            items: Vec::with_capacity(kind.count()),
            words,
            seed: ui.input(|i| (i.time * 1000.) as u32),
        };
        for slot in 0..kind.count() {
            let value = field.make_particle(slot, true);
            field.items.push(value);
        }
        field
    }

    fn make_particle(&mut self, index: usize, initial: bool) -> Particle {
        let mut random = || {
            self.seed = self.seed.wrapping_add(1);
            sample(self.seed)
        };
        let bounds = Rect::from_min_size(Pos2::ZERO, self.size);
        let mut r = bounds.shrink(30.);
        let mut duration = 2000. + 1000. * random();
        let mut rotation = 0.;
        let mut scale = 1.;
        let mut age = 0.;
        let mut which = (self.textures.len() as f32 * random()) as usize;
        let mut jump = false;
        match self.kind {
            Effect::Stars => {
                let d = self.device.width() * 0.8;
                let center = self.device.center();
                let ray = Vec2::angled(random() * TAU);
                let pos = center + ray * (d * random());
                return Particle {
                    pos,
                    velocity: ray,
                    age,
                    duration,
                    rotation,
                    alpha: 0.5 + 0.5 * random(),
                    index: which,
                    scale,
                };
            }
            Effect::Speed => {
                r = bounds.shrink(100.).translate(vec2(0., self.size.y * 0.1));
                jump = initial;
            }
            Effect::Greetings => {
                which = (self.words.len() as f32 * random()) as usize;
                let count = self.words.get(which).map_or(0, |word| word.chars().count());
                duration = 2250. * (1. + random());
                if initial {
                    age = duration * 0.9 * random()
                }
                scale = (0.6 + 0.45 * random())
                    * match count {
                        8.. => 0.6,
                        6.. => 0.75,
                        _ => 1.,
                    };
                r = bounds.shrink2(vec2(0., self.size.y * 0.1));
                let w = (count as f32 * 13.).min(self.size.x * 0.55);
                if index.is_multiple_of(2) {
                    r.min.x += w / 4.;
                    r.max.x = bounds.center().x - w / 2.;
                } else {
                    r.min.x = bounds.center().x + w / 2.;
                    r.max.x -= w / 4.;
                }
            }
            Effect::Formatting => (),
            Effect::Badge if which == 0 => (),
            _ => rotation = (random() - 0.5) * FRAC_PI_2,
        }
        let area = if jump { bounds } else { r };
        let mut candidate = || area.lerp_inside(vec2(random(), random()));
        let pos = if self.kind == Effect::Speed {
            candidate()
        } else {
            let separation = |point: Pos2| {
                self.items
                    .iter()
                    .map(|p| p.pos.distance_sq(point))
                    .fold(f32::INFINITY, f32::min)
            };
            let mut best = candidate();
            let mut distance = separation(best);
            for _ in 1..10 {
                let v = candidate();
                let score = separation(v);
                if score > distance {
                    best = v;
                    distance = score
                }
            }
            best
        };
        Particle {
            pos,
            velocity: (pos - r.center()).normalized(),
            age,
            duration,
            rotation,
            alpha: 0.5 + 0.5 * random(),
            index: which,
            scale,
        }
    }

    fn draw(&mut self, ui: &egui::Ui, stage: Rect, progress: f32) {
        let painter = ui.painter().with_clip_rect(stage);
        let animate = power::effective(ui.ctx()).interface;
        let now = ui.input(|i| i.time);
        let dt = motion(now, self.last, animate);
        self.time += dt;
        self.last = animate.then_some(now);
        if animate {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if self.kind == Effect::Matrix {
            matrix(
                &painter,
                stage,
                self.device.translate(stage.min.to_vec2()),
                self.time,
            );
            return;
        }
        let icon_specs = sprites(self.kind);
        let mut meshes = self
            .textures
            .iter()
            .map(|t| egui::Mesh::with_texture(t.id()))
            .collect::<Vec<_>>();
        let local = Rect::from_min_size(Pos2::ZERO, self.size);
        let exclude = self.device.shrink(10.);
        let origin = if self.kind == Effect::Stars {
            self.device.center()
        } else {
            local.center()
        };
        let orbit = matches!(self.kind, Effect::Stars | Effect::Formatting);
        let bright = matches!(self.kind, Effect::Stars | Effect::Badge);
        let speed = if self.kind == Effect::Speed {
            speed(progress)
        } else {
            16.
        };
        for i in 0..self.items.len() {
            let p = &mut self.items[i];
            p.age += dt;
            let mut pos = p.pos;
            if orbit {
                let angle = TAU * self.time / (40000. + 10000. * p.index as f32);
                pos = origin + Rot2::from_angle(angle) * (pos - origin);
            }
            let center = stage.min + pos.to_vec2();
            if self.kind == Effect::Greetings {
                if let Some(word) = self.words.get(p.index) {
                    let t = (p.age / p.duration).clamp(0., 1.);
                    let wave = 4. * t * (1. - t);
                    let size = (p.scale * (0.7 + 0.4 * wave) * 24.).round();
                    painter.text(
                        center,
                        Align2::CENTER_CENTER,
                        *word,
                        semibold(size),
                        Color32::from_white_alpha((p.alpha * wave * 255.) as u8),
                    );
                }
            } else if self.kind == Effect::Speed {
                painter.line_segment(
                    [center, center + p.velocity * 30.],
                    (1., Color32::from_white_alpha(80)),
                );
            } else if !exclude.contains(pos) {
                let t = if animate {
                    (p.age / 200.).min(1.) - 1.
                } else {
                    0.
                };
                let side = icon_specs[p.index].1 as f32 * (1. + t * t * (3. * t + 2.));
                let fade = ((p.duration - p.age) / 150.).clamp(0., 1.);
                let alpha = if bright { 90. } else { 30. * 120. / 255. };
                let color = Color32::from_white_alpha((p.alpha * fade * alpha).round() as u8);
                let mesh = &mut meshes[p.index];
                let n = mesh.vertices.len();
                mesh.add_rect_with_uv(
                    Rect::from_center_size(center, Vec2::splat(side)),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    color,
                );
                if p.rotation != 0. {
                    let rotation = Rot2::from_angle(p.rotation);
                    for v in &mut mesh.vertices[n..] {
                        v.pos = center + rotation * (v.pos - center);
                    }
                }
            }
            if self.kind != Effect::Greetings {
                p.pos += p.velocity * (speed * dt / 660.);
            }
            if animate
                && (p.age >= p.duration
                    || matches!(self.kind, Effect::Speed | Effect::Stars) && !local.contains(pos))
            {
                self.items[i] = self.make_particle(i, false);
            }
        }
        for mesh in meshes {
            if !mesh.vertices.is_empty() {
                painter.add(mesh);
            }
        }
    }
}

pub(super) fn paint(
    field: &mut Option<Field>,
    ui: &egui::Ui,
    stage: Rect,
    picture: Rect,
    key: &str,
    progress: f32,
) {
    if !ui.is_rect_visible(stage) || stage.width() < 60. || stage.height() < 60. {
        return;
    }
    let device = picture.translate(-stage.min.to_vec2());
    let kind = Effect::of(key);
    if kind == Effect::Speed && stage.height().min(stage.width()) <= 200. {
        return;
    }
    if field
        .as_ref()
        .is_some_and(|f| f.kind != kind || f.size != stage.size() || f.device != device)
    {
        *field = None;
    }
    let f = field.get_or_insert_with(|| Field::new(ui, kind, stage.size(), device));
    f.draw(ui, stage, progress);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_uses_video_sections_and_the_original_sprite_sets() {
        assert_eq!(Effect::of("more_upload"), Effect::Matrix);
        assert_eq!(Effect::of("faster_download").count(), 200);
        assert_eq!(Effect::of("translations").count(), 25);
        assert_eq!(
            Effect::of("animated_emoji"),
            Effect::of("infinite_reactions")
        );
        assert_eq!(Effect::of("saved_tags"), Effect::Tags);
        assert_eq!(Effect::of("folder_tags").count(), 400);
        assert_eq!(sprites(Effect::Formatting).len(), 6);
        for key in [
            "advanced_chat_management",
            "no_ads",
            "animated_userpics",
            "profile_badge",
            "infinite_reactions",
            "saved_tags",
        ] {
            assert_eq!(sprites(Effect::of(key)).len(), 3);
        }
    }
    #[test]
    fn video_progress_controls_speed_and_paused_clocks_do_not_catch_up() {
        assert_eq!(speed(0.), 12.);
        assert_eq!(speed(1.), 12.);
        assert_eq!(speed(0.5), 600.);
        assert!(speed(0.05) > 12. && speed(0.05) < 600.);
        assert_eq!(motion(21., Some(20.), false), 0.);
        assert_eq!(motion(23., None, true), 0.);
        assert_eq!(motion(23., Some(20.), true), 50.);
        assert_eq!(motion(23., Some(23.), true), 0.);
    }
}
