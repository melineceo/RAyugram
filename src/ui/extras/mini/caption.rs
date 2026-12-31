//! The title is a system caption only inside the draggable strip. Fullscreen,
//! menus, WebView content and the three title buttons must remain client areas.
use super::*;
use egui::{Event, PointerButton, Pos2};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{HTCAPTION, WM_NCDESTROY, WM_NCHITTEST},
    },
};

const SUBCLASS: usize = 0x52414D49;
unsafe extern "system" fn caption_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // Only integer coordinates are passed through the subclass. No Rust
    // reference can outlive the view or be invalidated on a nested dispatch.
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(caption_proc), id);
        } else if msg == WM_NCHITTEST && data != 0 {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            if ScreenToClient(hwnd, &mut pt) != 0 && contains(data as u64, pt.x, pt.y) {
                return HTCAPTION as LRESULT;
            }
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

fn pack(r: Rect, scale: f32) -> u64 {
    [r.left(), r.top(), r.right(), r.bottom()]
        .into_iter()
        .enumerate()
        .fold(0, |v, (i, coord)| {
            v | (((coord * scale).round() as u16 as u64) << (i * 16))
        })
}

fn contains(data: u64, x: i32, y: i32) -> bool {
    let [l, t, r, b] = [0, 16, 32, 48].map(|shift| (data >> shift) as u16 as i32);
    (l..r).contains(&x) && (t..b).contains(&y)
}

#[derive(Default)]
pub(in crate::ui) struct Caption {
    last: Option<(isize, u64)>,
    grab: Option<Pos2>,
}

impl Caption {
    pub fn update(&mut self, ui: &egui::Ui, hwnd: isize, drag: Option<Rect>) {
        let data = drag.map_or(0, |r| pack(r, ui.ctx().pixels_per_point()));
        if usize::BITS >= 64 && self.last != Some((hwnd, data)) {
            if unsafe {
                SetWindowSubclass(hwnd as HWND, Some(caption_proc), SUBCLASS, data as usize)
            } != 0
            {
                self.last = Some((hwnd, data));
            }
        }
        // Some input sources deliver client pointer events directly, bypassing
        // WM_NCHITTEST. Preserve the press position even on a one-frame drag.
        let Some(rect) = drag else {
            self.grab = None;
            return;
        };
        let delta = ui.input(|i| self.track(rect, &i.raw.events));
        if let Some(delta) = delta
            && let Some(outer) = ui.input(|i| i.viewport().outer_rect)
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::OuterPosition(outer.min + delta));
        }
    }

    fn track(&mut self, rect: Rect, events: &[Event]) -> Option<Vec2> {
        let mut delta = None;
        for event in events {
            match *event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    self.grab = rect.contains(pos).then_some(pos);
                }
                Event::PointerMoved(pos)
                | Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(origin) = self.grab {
                        delta = Some(pos - origin);
                    }
                    if matches!(event, Event::PointerButton { .. }) {
                        self.grab = None;
                    }
                }
                Event::WindowFocused(false) | Event::PointerGone => self.grab = None,
                _ => {}
            }
        }
        delta.filter(|d| d.length_sq() > 0.)
    }
}

#[test]
fn caption_excludes_controls_and_preserves_fast_drag() {
    let area = Rect::from_min_max(egui::pos2(9., 8.), egui::pos2(289., 70.));
    let packed = pack(area, 1.5);
    assert!(contains(packed, 110, 20));
    assert!(!contains(packed, 460, 32));
    assert!(!contains(packed, 110, 105));
    let mut cap = Caption::default();
    let press = |x, pressed| Event::PointerButton {
        pos: egui::pos2(x, 34.),
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    assert_eq!(
        cap.track(area, &[press(154., true), press(254., false)]),
        Some(egui::vec2(100., 0.))
    );
    assert_eq!(
        cap.track(area, &[press(311., true), press(250., false)]),
        None
    );
    assert_eq!(
        cap.track(
            area,
            &[
                press(154., true),
                Event::WindowFocused(false),
                press(254., false)
            ]
        ),
        None
    );
}
