//! Idle microphone contour from CallMuteButton::MuteBlobs. The calls backend
//! does not report input levels. Use the silence radii, never simulate speech.
use super::*;
use crate::ui::power;
use std::f32::consts::TAU;

fn radial(center: Pos2, n: usize, low: f32, scale: f32, seconds: f32) -> Vec<Pos2> {
    let angle = TAU / n as f32;
    let control = 4. / 3. * (angle / 4.).tan();
    let segment = |i: usize| {
        // Separate endpoints and speeds for each arc. No random walk when
        // presentation is paused or there is a long interval between frames.
        let random = |step: u32, offset: f32| {
            let f = i as f32 * 123.78 + step as f32 * 831.23 + offset;
            (f.sin() * 13856.712).fract()
        };
        let t = seconds * 60. * 0.8 * (0.017 + random(0, 1.31) * 0.003);
        let k = t as u32;
        let sample = |offset| egui::lerp(random(k, offset)..=random(k + 1, offset), t.fract());
        let radius = (low + 10. * sample(8.71).abs()) * scale * 50. / 57. * 48. / 100.;
        let (x, y) = (angle * (i as f32 + 0.05 * sample(3.58))).sin_cos();
        (center + vec2(x, -y) * radius, vec2(y, x), radius)
    };
    let mut pts = Vec::with_capacity(n * 5);
    let mut prev = segment(0);
    for i in 1..=n {
        let next = segment(i % n);
        let length = control * (prev.2 + next.2) * 0.5;
        let a = prev.0.to_vec2();
        let b = next.0.to_vec2();
        for s in 0..5 {
            let t = s as f32 / 5.;
            let u = 1. - t;
            pts.push(
                (a * (u * u * u)
                    + (a + prev.1 * length) * (3. * u * u * t)
                    + (b - next.1 * length) * (3. * u * t * t)
                    + b * (t * t * t))
                    .to_pos2(),
            );
        }
        prev = next;
    }
    pts
}

// CallMuteButton::refreshGradients maps the two 45-degree points of
// the button onto the first and last stops. Make the edge one physical
// pixel wide so fractional display scaling does not leave a jagged outline.
pub(super) fn disc(ui: &egui::Ui, at: Pos2, radius: f32, muted: bool, locked: bool) {
    let (first, last) = if locked {
        (color("groupCallForceMuted3"), color("groupCallForceMuted1"))
    } else if muted {
        (color("groupCallMuted1"), color("groupCallMuted2"))
    } else {
        (color("groupCallLive1"), color("groupCallLive2"))
    };
    let middle = if locked {
        color("groupCallForceMuted2")
    } else {
        first.lerp_to_gamma(last, 0.5)
    };
    const SECTIONS: u32 = 48;
    let edge = 0.5 / ui.ctx().pixels_per_point();
    let mut disc = egui::Mesh::default();
    disc.colored_vertex(at, middle);
    for i in 0..SECTIONS {
        let direction = Vec2::angled(TAU * i as f32 / SECTIONS as f32);
        let d = (direction.y - direction.x) * std::f32::consts::FRAC_1_SQRT_2;
        let shade = if d < 0. {
            middle.lerp_to_gamma(first, (-d).min(1.))
        } else {
            middle.lerp_to_gamma(last, d.min(1.))
        };
        disc.colored_vertex(at + direction * (radius - edge), shade);
        disc.colored_vertex(at + direction * (radius + edge), Color32::TRANSPARENT);
    }
    for i in 0..SECTIONS {
        let a = i * 2 + 1;
        let b = (i + 1) % SECTIONS * 2 + 1;
        disc.add_triangle(0, a, b);
        disc.add_triangle(a, a + 1, b);
        disc.add_triangle(b, a + 1, b + 1);
    }
    ui.painter().add(egui::Shape::mesh(disc));
}

pub(super) fn paint(ui: &egui::Ui, center: Pos2, color: Color32) {
    let prefs = power::effective(ui.ctx());
    if !prefs.calls || !ui.is_rect_visible(Rect::from_center_size(center, Vec2::splat(80.))) {
        return;
    }
    let time = if prefs.interface {
        ui.ctx().request_repaint_after(Duration::from_millis(17));
        ui.input(|i| (i.time % 3600.) as f32)
    } else {
        0.
    };
    for i in (1..=9).rev() {
        ui.painter()
            .circle_filled(center, 24. + i as f32 * 1.4, color.gamma_multiply(0.045));
    }
    for (n, min, scale) in [(9, 64., 0.926), (12, 67., 0.878)] {
        let points = radial(center, n, min, scale, time);
        let mut mesh = egui::Mesh::default();
        let color = color.gamma_multiply(76. / 255.);
        mesh.colored_vertex(center, color);
        for p in points {
            mesh.colored_vertex(p, color);
        }
        let last = mesh.vertices.len() as u32 - 1;
        for i in 1..=last {
            mesh.add_triangle(0, i, i % last + 1);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }
}

#[test]
fn energy_switch_removes_the_mic_contour_without_hiding_the_button() {
    let ctx = egui::Context::default();
    let mut power = power::State::default();
    let mut count = |calls| {
        power.sync(
            &ctx,
            power::Preferences {
                automatic: false,
                calls,
                ..Default::default()
            },
        );
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let _ = button(
                ui,
                pos2(75., 75.),
                "Микрофон",
                Button::Mic(true),
                Style::Mic(true, false, true),
            );
        });
        let shapes = out.shapes.len();
        out.textures_delta.clear();
        shapes
    };
    let static_count = count(false);
    assert!(static_count > 0);
    assert!(count(true) > static_count);
    assert_eq!(count(false), static_count);
    assert_ne!(
        radial(Pos2::ZERO, 9, 64., 0.926, 0.),
        radial(Pos2::ZERO, 9, 64., 0.926, 1.)
    );
}
