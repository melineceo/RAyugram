//! The small row in GroupCallUserpics is a presence indicator. Only
//! Telegram's speaking update enables the contours. There is no audio
//! capture or level request while looking at a chat.
use super::{App, Duration, Instant, color, egui, power, widgets};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

const SLIDE: f32 = 0.160;
const LEVEL_STEP: f32 = 0.100;
const LEVEL_RAMP: f32 = 0.215;

struct Tween {
    start: f32,
    end: f32,
    at: Instant,
}
impl Tween {
    fn new(value: f32, now: Instant) -> Self {
        Self {
            start: value,
            end: value,
            at: now,
        }
    }
    fn value(&self, now: Instant) -> f32 {
        let dt = now.saturating_duration_since(self.at).as_secs_f32();
        egui::lerp(self.start..=self.end, (dt / SLIDE).min(1.))
    }
    fn aim(&mut self, to: f32, now: Instant, animate: bool) {
        if !animate {
            *self = Self::new(to, now);
        } else if self.end != to {
            self.start = self.value(now);
            self.end = to;
            self.at = now;
        }
    }
}

struct Face {
    id: i64,
    name: String,
    x: Tween,
    shown: Tween,
    pulse: Option<Box<Pulse>>,
}

#[derive(Default)]
pub(super) struct Row {
    mounted: bool,
    faces: Vec<Face>,
}

#[derive(Clone, Copy)]
pub(super) struct User<'a> {
    pub id: i64,
    pub name: &'a str,
    pub speaking: bool,
}

impl Row {
    fn layout(&mut self, users: &[User<'_>], now: Instant, animate: bool) {
        let animate = self.mounted && animate;
        self.mounted = true;
        // Visible entries are in paint order, followed by fading ones.
        // A quick reorder must continue from the actual on-screen position.
        for (index, user) in users.iter().enumerate() {
            let x = (2. * index as f32 + 1. - users.len() as f32) * 10.;
            match self.faces.iter().position(|f| f.id == user.id) {
                Some(old) if old != index => self.faces[index..=old].rotate_right(1),
                Some(_) => (),
                None => self.faces.insert(
                    index,
                    Face {
                        id: user.id,
                        name: user.name.to_owned(),
                        x: Tween::new(x, now),
                        shown: Tween::new(0., now),
                        pulse: None,
                    },
                ),
            }
            let face = &mut self.faces[index];
            face.x.aim(x, now, animate);
            face.shown.aim(1., now, animate);
            if face.name != user.name {
                user.name.clone_into(&mut face.name);
            }
        }
        for old in &mut self.faces[users.len()..] {
            old.shown.aim(0., now, animate);
        }
        self.faces
            .retain(|f| f.shown.end != 0. || f.shown.value(now) > 0.);
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        app: &App,
        area: Rect,
        users: &[User<'_>],
        now: Instant,
    ) {
        let effects = power::effective(ui.ctx());
        let active = ui.input(|i| i.focused);
        self.layout(users, now, effects.interface && active);
        let base = pos2(area.left() + (area.width() / 2.).floor(), area.top() + 25.);
        let saved = ui.opacity();
        for (i, face) in self.faces.iter_mut().enumerate().rev() {
            let shown = face.shown.value(now);
            let x = face.x.value(now);
            if shown != face.shown.end || x != face.x.end {
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
            let center = base + vec2(x, 0.);
            let mut scale = 0.5 + 0.5 * shown;
            ui.set_opacity(saved * shown);
            if i + 1 < users.len() {
                ui.painter()
                    .circle_filled(center, 18. * scale, color("historyComposeAreaBg"));
            }
            let speaking = users.get(i).is_some_and(|u| u.speaking);
            if speaking && effects.calls && active {
                let pulse = face
                    .pulse
                    .get_or_insert_with(|| Box::new(Pulse::new(face.id, now)));
                pulse.tick(now);
                pulse.paint(ui, center);
                scale *= 0.8 + 0.2 * pulse.level;
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            } else {
                face.pulse = None;
            }
            let rect = Rect::from_center_size(center, Vec2::splat(32. * scale));
            if app.ayu.streamer_mode {
                ui.painter()
                    .circle_filled(center, 16. * scale, color("windowSubTextFg"));
            } else {
                if i < users.len() {
                    app.request_avatar(face.id);
                }
                widgets::avatar(ui, rect, app.avatar_for(face.id), &face.name, face.id);
            }
        }
        ui.set_opacity(saved);
    }
}

// Independent samples per face keep simultaneous participants out of sync.
// The random values describe motion only and never determine who is talking.
struct Samples(u64);
impl Samples {
    fn next(&mut self, range: i32) -> i32 {
        self.0 = self.0.wrapping_add(1);
        egui::util::hash(self.0) as i32 % range
    }
}

#[derive(Clone, Copy)]
struct Point {
    radius: f32,
    offset: f32,
}

impl Point {
    fn sample(samples: &mut Samples) -> Self {
        Self {
            radius: 23. + samples.next(100).abs() as f32 * 0.02,
            offset: samples.next(100) as f32 * 0.0005,
        }
    }
}

struct Arc {
    a: Point,
    b: Point,
    phase: f32,
    rate: f32,
}

impl Arc {
    fn new(samples: &mut Samples) -> Self {
        let mut arc = Self {
            a: Point::sample(samples),
            b: Point::sample(samples),
            phase: 0.,
            rate: 0.,
        };
        arc.reset_rate(samples);
        arc
    }
    fn reset_rate(&mut self, samples: &mut Samples) {
        self.phase = 0.;
        self.rate = 0.017 + samples.next(100).abs() as f32 * 0.00003;
    }
    fn point(&self, i: usize, angle: f32) -> (Vec2, Vec2, f32) {
        let radius = egui::lerp(self.a.radius..=self.b.radius, self.phase);
        let offset = egui::lerp(self.a.offset..=self.b.offset, self.phase);
        let (s, c) = ((i as f32 + offset) * angle).sin_cos();
        (vec2(s, -c) * radius, vec2(c, s), radius)
    }
}

struct Pulse {
    arcs: [Arc; 14],
    samples: Samples,
    frame: Instant,
    sample: Instant,
    level: f32,
    delta: f32,
}

impl Pulse {
    fn new(peer: i64, now: Instant) -> Self {
        let mut samples = Samples(egui::util::hash((peer, now)));
        Self {
            arcs: std::array::from_fn(|_| Arc::new(&mut samples)),
            samples,
            frame: now,
            sample: now,
            level: 0.,
            delta: 0.,
        }
    }

    fn tick(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.frame).as_secs_f32();
        self.frame = now;
        // Blobs::updateLevel limits long frames to one 60 Hz step.
        let dt = if dt > 0.020 { 0.017 } else { dt };
        self.level = (self.level + self.delta * dt).clamp(0., 1.);
        if now.saturating_duration_since(self.sample).as_secs_f32() >= LEVEL_STEP {
            self.sample = now;
            let to = (30 + self.samples.next(70).abs()) as f32 / 100.;
            self.delta = (to - self.level) / LEVEL_RAMP;
        }
        for arc in &mut self.arcs {
            arc.phase += (0.8 + 8.2 * self.level) * arc.rate * dt * 60.;
            if arc.phase >= 1. {
                arc.a = arc.b;
                arc.b = Point::sample(&mut self.samples);
                arc.reset_rate(&mut self.samples);
            }
        }
    }

    fn paint(&self, ui: &egui::Ui, center: Pos2) {
        for (arcs, size, alpha) in [(&self.arcs[..6], 0.9, 0.5), (&self.arcs[6..], 1., 0.2)] {
            let scale = size * egui::lerp((0.605 * size)..=1., self.level);
            let angle = std::f32::consts::TAU / arcs.len() as f32;
            let control = (angle * 0.25).tan() * 4. / 3.;
            let mut points = Vec::with_capacity(arcs.len() * 5);
            let mut prev = arcs[0].point(0, angle);
            for i in 1..=arcs.len() {
                let index = i % arcs.len();
                let next = arcs[index].point(index, angle);
                let len = (prev.2 + next.2) * 0.5 * control;
                let p1 = prev.0 + prev.1 * len;
                let p2 = next.0 - next.1 * len;
                for j in 0..5 {
                    let t = j as f32 / 5.;
                    let u = 1. - t;
                    let p = (prev.0 * u + p1 * (3. * t)) * (u * u)
                        + (next.0 * t + p2 * (3. * u)) * (t * t);
                    points.push(center + p * scale);
                }
                prev = next;
            }
            ui.painter().add(egui::Shape::convex_polygon(
                points,
                color("windowActiveTextFg").gamma_multiply(alpha),
                egui::Stroke::NONE,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: i64) -> User<'static> {
        User {
            id,
            name: "Имя",
            speaking: false,
        }
    }

    #[test]
    fn first_frame_is_centered_then_positions_and_visibility_change_over_160ms() {
        let now = Instant::now();
        let t = |ms| now + Duration::from_millis(ms);
        let mut row = Row::default();
        row.layout(&[user(1), user(2), user(3)], now, true);
        assert!(row.faces.iter().all(|p| p.shown.value(now) == 1.));
        assert_eq!(
            row.faces.iter().map(|p| p.x.value(now)).collect::<Vec<_>>(),
            [-20., 0., 20.]
        );
        row.layout(&[user(2), user(4)], t(5), true);
        assert_eq!(row.faces[0].x.value(t(85)), -5.);
        assert_eq!(row.faces[1].shown.value(t(85)), 0.5);
        assert_eq!(row.faces[2].shown.value(t(85)), 0.5);
        row.layout(&[user(2), user(4)], t(166), true);
        assert_eq!(row.faces.len(), 2);
        assert_eq!(row.faces[0].x.value(t(166)), -10.);
        assert_eq!(row.faces[1].x.value(t(166)), 10.);
        row.layout(&[user(1)], t(170), false);
        assert_eq!(row.faces.len(), 1);
        assert_eq!(row.faces[0].x.value(t(170)), 0.);
        assert_eq!(row.faces[0].shown.value(t(170)), 1.);
    }

    #[test]
    fn pulse_only_animates_while_speaking_and_keeps_both_paths_in_range() {
        let now = Instant::now();
        let mut pulse = Pulse::new(3, now);
        for i in 1..360 {
            pulse.tick(now + Duration::from_millis(i * 16));
            if i < 7 {
                assert_eq!(pulse.level, 0.);
            }
            if i > 20 {
                assert!(pulse.level > 0.);
            }
            assert!((0. ..=1.).contains(&pulse.level));
            for arc in &pulse.arcs {
                assert!((0. ..1.).contains(&arc.phase));
                assert!((23. ..=25.).contains(&arc.a.radius));
                assert!((23. ..=25.).contains(&arc.b.radius));
                assert!((0.017..=0.020).contains(&arc.rate));
            }
        }
    }
}
