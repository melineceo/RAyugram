use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    time::Duration,
};

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Vec2, pos2, vec2};

use super::{STAR_SVG, assets};

// MiniStars::BiStars and ColoredMiniStars::setCenter in AyuGram Desktop.
const ANGLES: [(u8, f32); 4] = [(40, -10.), (40, 150.), (50, 195.), (50, -65.)];
const MIN_LIFETIME: f32 = 1500.;
const MAX_LIFETIME: f32 = MIN_LIFETIME + u8::MAX as f32;
const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy)]
struct Star {
    born: f32,
    duration: f32,
    heading: Vec2,
    side: f32,
    sway: f32,
    opacity: f32,
}

impl Star {
    fn shape(self, time: f32, travel: Vec2) -> Option<(Vec2, Vec2, f32)> {
        let progress = (time - self.born) / self.duration;
        if !(0.0..1.0).contains(&progress) {
            return None;
        }
        let appear = (progress / 0.2).min(1.);
        let fade = 1. - ((progress - 0.8) / 0.2).clamp(0., 1.);
        let stretch = 1. + 0.1 * (self.sway * progress * std::f32::consts::TAU).sin();
        let horizontal = self.heading.x.abs() >= self.heading.y.abs();
        let width = (if horizontal { fade } else { 1. }) / stretch;
        let height = (if horizontal { 1. } else { fade }) * stretch;
        let offset = self.heading * travel * (0.5 + progress);
        let opacity = (self.opacity * appear * fade).min(1.);
        Some((offset, vec2(width, height) * (self.side * appear), opacity))
    }
}

#[derive(Clone)]
struct Motion {
    stars: Vec<Star>,
    rng: u64,
    last_tick: Option<f64>,
    time: f32,
    next_birth: f32,
}

impl Motion {
    fn new(seed: u64, reduced_motion: bool) -> Self {
        let mut state = Self {
            stars: Vec::with_capacity(60),
            rng: seed,
            last_tick: None,
            time: 0.,
            next_birth: 0.,
        };
        if reduced_motion {
            state.next_birth = -MAX_LIFETIME;
            state.spawn_due();
        }
        state
    }

    fn random_byte(&mut self) -> u8 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.rng >> 56) as u8
    }

    fn spawn_due(&mut self) {
        self.stars
            .retain(|star| self.time - star.born < star.duration);
        while self.next_birth <= self.time {
            let born = self.next_birth;
            self.next_birth += f32::from(30 + self.random_byte() % 40);
            let (count, start) = ANGLES[usize::from(self.random_byte() % 4)];
            let angle = (start + f32::from(self.random_byte() % count)).to_radians();
            // MiniStars draws the duration from one byte even though the range is wider.
            let duration = MIN_LIFETIME + f32::from(self.random_byte());
            let side = f32::from(5 + self.random_byte() % 10);
            let opacity = 1. + f32::from(self.random_byte() % 100) / 100.;
            let sway = f32::from(10 + self.random_byte() % 190) / 100.;
            let sway = if self.random_byte() % 2 == 0 {
                -sway
            } else {
                sway
            };
            if self.time - born < duration {
                self.stars.push(Star {
                    born,
                    duration,
                    heading: vec2(angle.cos(), angle.sin()),
                    side,
                    sway,
                    opacity,
                });
            }
        }
    }

    fn update(&mut self, now: f64, running: bool) {
        if !running {
            self.last_tick = None;
            return;
        }
        if let Some(previous) = self.last_tick.replace(now) {
            // A gap in painting can mean the cover was hidden. Resume at the
            // current frame without replaying every missed emission.
            self.time += ((now - previous) * 1000.).clamp(0., 50.) as f32;
        }
        self.spawn_due();
    }
}

pub(super) fn paint(
    ui: &egui::Ui,
    cover: Rect,
    logo: Rect,
    id: &'static str,
    inks: [Color32; 2],
    obscured: bool,
) {
    let painter = ui.painter().with_clip_rect(cover);
    let field = Rect::from_center_size(logo.center(), logo.size() * vec2(3., 2.) + Vec2::splat(1.));
    if !painter.clip_rect().intersects(field) {
        return;
    }
    let (now, focused) = ui.input(|input| (input.time, input.focused));
    let enabled = crate::ui::power::effective(ui.ctx()).interface;
    let running = enabled
        && focused
        && !obscured
        && ui.ctx().memory(|memory| memory.top_modal_layer().is_none());
    let state_id = ui.make_persistent_id(("cover-mini-stars", id));
    let texture = star_mask(ui);
    let mut mesh = Mesh::with_texture(texture.id());
    ui.data_mut(|data| {
        let state = data.get_temp_mut_or_insert_with(state_id, || {
            let seed = RandomState::new().build_hasher().finish();
            Motion::new(seed, !enabled)
        });
        state.update(now, running);
        mesh.vertices.reserve(4 * state.stars.len());
        mesh.indices.reserve(6 * state.stars.len());
        for star in &state.stars {
            let Some((offset, size, opacity)) = star.shape(state.time, field.size() / 4.5) else {
                continue;
            };
            let mark = Rect::from_center_size(field.center() + offset, size);
            if !painter.clip_rect().intersects(mark) || opacity <= 0. {
                continue;
            }
            add_star(&mut mesh, mark, |position| {
                let gradient = ((position - field.left()) / field.width()).clamp(0., 1.);
                inks[0]
                    .lerp_to_gamma(inks[1], gradient)
                    .gamma_multiply(opacity)
            });
        }
    });
    if !mesh.is_empty() {
        painter.add(mesh);
    }
    if running {
        ui.ctx().request_repaint_after(FRAME);
    }
}

fn star_mask(ui: &egui::Ui) -> egui::TextureHandle {
    let pixels = (15. * ui.ctx().pixels_per_point()).ceil().max(30.) as u32;
    let id = egui::Id::unique("settings-mini-star-mask");
    if let Some((size, texture)) = ui.data(|data| data.get_temp::<(u32, egui::TextureHandle)>(id))
        && size == pixels
    {
        return texture;
    }
    let texture = assets::load_svg_mask_with_options(
        ui.ctx(),
        "settings-mini-star-mask",
        STAR_SVG.as_bytes(),
        pixels,
        egui::TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..egui::TextureOptions::LINEAR
        },
    );
    ui.data_mut(|data| data.insert_temp(id, (pixels, texture.clone())));
    texture
}

fn add_star(mesh: &mut Mesh, rect: Rect, tint: impl Fn(f32) -> Color32) {
    let first = mesh.vertices.len() as u32;
    for (pos, uv) in [
        (rect.left_top(), Pos2::ZERO),
        (rect.right_top(), pos2(1., 0.)),
        (rect.right_bottom(), pos2(1., 1.)),
        (rect.left_bottom(), pos2(0., 1.)),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: tint(pos.x),
        });
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
}

#[test]
fn stars_appear_move_outward_and_thin_out_at_the_end() {
    let star = Star {
        born: 0.,
        duration: 1600.,
        heading: Vec2::X,
        side: 12.,
        sway: 0.,
        opacity: 1.,
    };
    let travel = vec2(56., 36.);
    let (_, start_size, start_alpha) = star.shape(160., travel).unwrap();
    let (middle, full_size, full_alpha) = star.shape(800., travel).unwrap();
    let (end, end_size, end_alpha) = star.shape(1440., travel).unwrap();
    assert!(start_size.x < full_size.x && start_alpha < full_alpha);
    assert!(end.x > middle.x && end_size.x < full_size.x && end_size.y == full_size.y);
    assert!(end_alpha < full_alpha && star.shape(1600., travel).is_none());
}
