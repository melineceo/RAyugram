//! Keyboard scrubbing and the transient speed control share the same
//! playback state as the buttons. A hold never changes saved preferences.
use super::*;
use egui::Key;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Seek {
    Time(f32),
    Fraction(u8),
    Step(i32),
}
impl Seek {
    pub(super) fn target(self, at: f32, duration: f32, fps: Option<f32>) -> (f32, bool) {
        let seconds = match self {
            Self::Time(s) => at + s,
            Self::Fraction(tenth) => duration * f32::from(tenth) / 10.,
            Self::Step(steps) => {
                at + (1000. * steps as f32
                    / fps.filter(|f| f.is_finite() && *f > 0.).unwrap_or(30.))
                .round()
                    / 1000.
            }
        };
        (seconds.clamp(0., duration), matches!(self, Self::Step(_)))
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Toggle,
    Full,
    Seek(Seek),
}
fn command(key: Key, modifiers: egui::Modifiers, full: bool, paused: bool) -> Option<Action> {
    use Key::*;
    let ctrl = modifiers.command || modifiers.ctrl;
    Some(match key {
        Enter if ctrl || modifiers.alt => Action::Full,
        F if ctrl => Action::Full,
        K => Action::Toggle,
        Enter if !full => Action::Toggle,
        J => Action::Seek(Seek::Time(-10.)),
        L => Action::Seek(Seek::Time(10.)),
        Comma | Period if paused => Action::Seek(Seek::Step(if key == Comma { -1 } else { 1 })),
        ArrowLeft | ArrowRight if full && !ctrl => {
            Action::Seek(Seek::Time(if key == ArrowLeft { -5. } else { 5. }))
        }
        k if full && !ctrl => {
            let digit = [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
                .iter()
                .position(|v| *v == k)?;
            Action::Seek(Seek::Fraction(digit as u8))
        }
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Hold {
    when: f64,
    x: Option<f32>,
    saved: f32,
    active: bool,
}
impl Hold {
    fn speed(&mut self, now: f64, x: Option<f32>) -> Option<f32> {
        if now - self.when < 0.2 {
            return None;
        }
        self.active = true;
        Some((2. + self.x.zip(x).map_or(0., |(a, b)| (b - a) / 300.)).clamp(0.5, 2.5))
    }
}

#[derive(Default)]
pub(super) struct Input {
    hold: Option<Hold>,
    pending: i32,
    next: f64,
    pub(super) seek: Option<Seek>,
    badge: Option<(f32, f64, f64)>,
}
impl Input {
    pub(super) fn saved(&self, rate: f32) -> f32 {
        self.hold.filter(|h| h.active).map_or(rate, |h| h.saved)
    }
    fn request(&mut self, seek: Seek) {
        if let Seek::Step(amount) = seek {
            self.pending = self.pending.saturating_add(amount);
        } else {
            self.pending = 0;
            self.seek = Some(seek);
        }
    }
    fn advance(&mut self, now: f64) -> Option<Duration> {
        if self.pending != 0 {
            if self.next > now {
                return Some(Duration::from_secs_f64((self.next - now).min(0.15)));
            }
            self.seek = Some(Seek::Step(std::mem::take(&mut self.pending)));
            self.next = now + 0.15;
        }
        None
    }
    pub(super) fn paint(&mut self, ui: &egui::Ui, rect: Rect) -> Option<Rect> {
        let (rate, start, last) = self.badge?;
        let now = ui.input(|i| i.time);
        let alpha =
            (((now - start) / 0.15).min(1.) * (1. - (now - last) / 0.2)).clamp(0., 1.) as f32;
        if now - last >= 0.2 {
            self.badge = None;
            return None;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        let p = ui.painter();
        let font = crate::ui::theme::semibold(16.);
        let label = p.layout_no_wrap(
            format!("{rate:.1}×"),
            font.clone(),
            Color32::WHITE.gamma_multiply(alpha),
        );
        let size = p.layout_no_wrap("2.5×".into(), font, Color32::WHITE).size() + vec2(46., 12.);
        let area = Rect::from_center_size(rect.center_top() + vec2(0., 12. + size.y / 2.), size);
        p.rect_filled(area, 8., color("mediaviewSaveMsgBg").gamma_multiply(alpha));
        let origin = area.center() - vec2(label.size().x + 22., label.size().y) * 0.5;
        let x = origin.x + label.size().x + 8.;
        p.galley(origin, label, Color32::WHITE);
        for i in 0..2 {
            let phase = (now - start) as f32 * 1.5 * rate + i as f32 * 0.17;
            let pulse = (phase * std::f32::consts::PI).sin() / 2. + 0.5;
            let ink = Color32::WHITE.gamma_multiply(alpha * (0.2 + 0.75 * pulse));
            let c = pos2(x + i as f32 * 7., area.center().y);
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(1., -3.5), c + vec2(6., 0.), c + vec2(1., 3.5)],
                ink,
                egui::Stroke::new(1.5, ink),
            ));
        }
        Some(area)
    }
}
impl State {
    pub(in crate::ui::media_view) fn gestures(
        &mut self,
        ui: &egui::Ui,
        picture: &egui::Response,
        can_full: bool,
        blocked: bool,
        full: &mut bool,
    ) {
        let (now, focused, space, mouse, x) = ui.input(|i| {
            (
                i.time,
                i.focused,
                i.key_down(Key::Space),
                i.pointer.primary_down(),
                i.pointer.interact_pos().map(|p| p.x),
            )
        });
        let blocked = blocked
            || !focused
            || ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))));
        if !blocked {
            ui.input(|input| {
                for event in &input.events {
                    if let egui::Event::Key {
                        pressed: true,
                        key,
                        modifiers,
                        repeat,
                        ..
                    } = event
                    {
                        if *key == Key::Space && !repeat && self.input.hold.is_none() {
                            self.input.hold = Some(Hold {
                                when: now,
                                x: None,
                                saved: self.rate,
                                active: false,
                            });
                        }
                        match command(*key, *modifiers, *full, self.paused) {
                            Some(Action::Toggle) if !repeat => self.toggle(),
                            Some(Action::Full) if !repeat && can_full => *full = !*full,
                            Some(Action::Seek(seek)) => self.input.request(seek),
                            _ => {}
                        }
                    }
                }
            });
            if self.input.hold.is_none() && can_full && mouse && picture.is_pointer_button_down_on()
            {
                self.input.hold = Some(Hold {
                    when: now,
                    x,
                    saved: self.rate,
                    active: false,
                });
            }
        }
        if blocked || !self.paused {
            self.input.pending = 0;
        }
        if let Some(delay) = self.input.advance(now) {
            ui.ctx().request_repaint_after(delay);
        }
        let mut held = false;
        if let Some(mut h) = self.input.hold {
            let down = if h.x.is_some() { mouse } else { space };
            if blocked || !down {
                self.input.hold = None;
                if h.active {
                    held = true;
                    self.set_rate(h.saved);
                } else if !blocked && h.x.is_none() {
                    self.toggle();
                }
            } else {
                if let Some(rate) = h.speed(now, x) {
                    self.set_rate(rate);
                    self.input.badge = Some((self.rate, h.when + 0.2, now));
                } else {
                    ui.ctx().request_repaint_after(Duration::from_secs_f64(
                        (0.2 - (now - h.when)).clamp(0.001, 0.2),
                    ));
                }
                self.input.hold = Some(h);
            }
        }
        if !blocked && !held && picture.clicked() {
            if can_full && picture.double_clicked() {
                *full = !*full;
            }
            self.toggle();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movie_keys_do_not_steal_windowed_file_navigation() {
        let none = egui::Modifiers::NONE;
        assert_eq!(command(Key::ArrowRight, none, false, false), None);
        assert_eq!(
            command(Key::ArrowLeft, none, true, false),
            Some(Action::Seek(Seek::Time(-5.)))
        );
        assert_eq!(
            command(Key::L, none, false, true),
            Some(Action::Seek(Seek::Time(10.)))
        );
        assert_eq!(command(Key::Period, none, false, false), None);
        assert_eq!(
            command(Key::Num7, none, true, false),
            Some(Action::Seek(Seek::Fraction(7)))
        );
        assert_eq!(
            command(Key::Enter, egui::Modifiers::ALT, false, false),
            Some(Action::Full)
        );
        assert_eq!(Seek::Time(-10.).target(6., 10., None), (0., false));
        assert_eq!(Seek::Fraction(7).target(5., 10., None), (7., false));
        assert_eq!(Seek::Step(-3).target(1., 10., Some(25.)), (0.88, true));
    }
    #[test]
    fn frame_keys_coalesce_for_150_ms_and_a_seek_discards_unflushed_steps() {
        let mut input = Input::default();
        input.request(Seek::Step(1));
        assert_eq!(input.advance(1.), None);
        assert_eq!(input.seek.take(), Some(Seek::Step(1)));
        for _ in 0..3 {
            input.request(Seek::Step(-1));
        }
        assert!(input.advance(1.14).is_some());
        assert_eq!(input.seek, None);
        input.advance(1.15);
        assert_eq!(input.seek.take(), Some(Seek::Step(-3)));
        input.request(Seek::Step(1));
        input.request(Seek::Time(10.));
        input.advance(1.6);
        assert_eq!(input.seek.take(), Some(Seek::Time(10.)));
    }
    #[test]
    fn long_press_does_not_change_saved_speed() {
        let mut input = Input::default();
        let mut h = Hold {
            when: 0.,
            x: Some(100.),
            active: false,
            saved: 1.5,
        };
        assert_eq!(h.speed(0.19, Some(100.)), None);
        assert_eq!(h.speed(0.21, Some(100.)), Some(2.));
        assert_eq!(h.speed(0.22, Some(250.)), Some(2.5));
        assert_eq!(h.speed(0.23, Some(-500.)), Some(0.5));
        input.hold = Some(h);
        assert_eq!(input.saved(2.), 1.5);
    }
}
