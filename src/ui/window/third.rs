//! HistoryWidget::toggleTabbedSelectorMode and SessionController::resizeForThirdSection.
//! Work in physical client pixels, keeping the same horizontal split and frame height.
use super::{COLUMN_MIN_WIDTH_LEFT, COLUMN_MIN_WIDTH_MAIN, COLUMN_MIN_WIDTH_THIRD};
use eframe::egui;

pub(crate) const MIN_BODY: f32 =
    COLUMN_MIN_WIDTH_LEFT + COLUMN_MIN_WIDTH_MAIN + COLUMN_MIN_WIDTH_THIRD;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Bounds {
    left: i32,
    width: i32,
    work_left: i32,
    work_right: i32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Change {
    dx: i32,
    dw: i32,
}

impl Bounds {
    // MainWindow::tryToExtendWidthBy also fits a window snapped to the right.
    // Its vertical geometry is independent of the editor.
    fn palette(self, opening: bool, scale: f32) -> Change {
        let width = (super::WINDOW_MIN_WIDTH * scale).round() as i32;
        let dw = if opening {
            width.min((self.work_right - self.work_left - self.width).max(0))
        } else {
            -width.min((self.width - width).max(0))
        };
        Change {
            dx: (self.work_right - self.width - self.left - dw).min(0),
            dw,
        }
    }

    fn expand(self, body: f32, scale: f32) -> Option<Change> {
        if super::one_column(body) {
            return None;
        }
        let preferred = (COLUMN_MIN_WIDTH_THIRD * scale).round() as i32;
        let available = (self.work_right - self.work_left - self.width).max(0);
        let dw = preferred.min(available);
        let dx = (self.work_right - self.width - self.left - dw).min(0);
        if dw == preferred && dx == 0 {
            Some(Change { dx, dw })
        } else if body >= MIN_BODY {
            Some(Change::default())
        } else if (body * scale).round() as i32 + dw >= (MIN_BODY * scale).ceil() as i32 {
            Some(Change { dx, dw })
        } else {
            None
        }
    }
}

pub(crate) fn open(ctx: &egui::Context, body: f32) -> Option<f32> {
    if super::one_column(body) {
        return None;
    }
    let contained = (body >= MIN_BODY).then_some(0.);
    if fixed(ctx) {
        return contained;
    }
    resize(ctx, |bounds, scale| bounds.expand(body, scale)).or(contained)
}

pub(crate) fn close(ctx: &egui::Context, extended: f32) {
    if extended > 0. && !fixed(ctx) {
        resize(ctx, |_, scale| {
            Some(Change {
                dx: 0,
                dw: -(extended * scale).round() as i32,
            })
        });
    }
}

pub(crate) fn palette_column(ctx: &egui::Context, opening: bool) {
    let width = super::WINDOW_MIN_WIDTH * if opening { 2. } else { 1. };
    let min = egui::ViewportCommand::MinInnerSize(egui::vec2(
        width,
        super::WINDOW_MIN_HEIGHT + super::CAPTION_HEIGHT,
    ));
    if !fixed(ctx) {
        resize(ctx, |bounds, scale| Some(bounds.palette(opening, scale)));
    }
    ctx.send_viewport_cmd(min);
}

fn fixed(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        let view = i.viewport();
        view.maximized == Some(true) || view.fullscreen == Some(true)
    })
}

#[cfg(windows)]
fn resize(ctx: &egui::Context, plan: impl FnOnce(Bounds, f32) -> Option<Change>) -> Option<f32> {
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow,
        },
        UI::WindowsAndMessaging::{
            GetClientRect, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsZoomed,
            SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    };
    let owner_key = if ctx.viewport_id() == egui::ViewportId::ROOT {
        egui::Id::unique("main-caption-window")
    } else {
        super::caption_key(ctx).with("third-column-owner")
    };
    let (handle, owner) = ctx.data(|d| d.get_temp::<(usize, std::thread::ThreadId)>(owner_key))?;
    if owner != std::thread::current().id() {
        return None;
    }
    let hwnd = handle as HWND;
    let scale = ctx.pixels_per_point();
    let mut outer = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut pid = 0;
    // SAFETY: the caption code refreshed this viewport handle on the same UI thread and
    // we verify ownership. No egui locks live across the synchronous WM_SIZE.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != std::process::id()
            || IsZoomed(hwnd) != 0
            || IsIconic(hwnd) != 0
            || GetWindowRect(hwnd, &mut outer) == 0
            || GetClientRect(hwnd, &mut client) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
            || GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0
        {
            return None;
        }
        let bounds = Bounds {
            left: origin.x,
            width: client.right - client.left,
            work_left: info.rcWork.left,
            work_right: info.rcWork.right,
        };
        let change = plan(bounds, scale)?;
        if change == Change::default() {
            return Some(0.);
        }
        // WM_NCCALCSIZE reclaims the OS title bar. Asking winit to convert an
        // InnerSize back to the frame size would add that height on every click.
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            outer.left + change.dx,
            outer.top,
            outer.right - outer.left + change.dw,
            outer.bottom - outer.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
            || GetClientRect(hwnd, &mut client) == 0
        {
            return None;
        }
        Some((client.right - client.left - bounds.width) as f32 / scale)
    }
}

#[cfg(not(windows))]
fn resize(ctx: &egui::Context, plan: impl FnOnce(Bounds, f32) -> Option<Change>) -> Option<f32> {
    let (inner, outer, monitor) = ctx.input(|i| {
        let v = i.viewport();
        Some((v.inner_rect?, v.outer_rect?, v.monitor_size?))
    })?;
    let bounds = Bounds {
        left: inner.left().round() as i32,
        width: inner.width().round() as i32,
        work_left: 0,
        work_right: monitor.x.round() as i32,
    };
    let change = plan(bounds, 1.)?;
    if change.dx != 0 {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
            outer.min + egui::vec2(change.dx as f32, 0.),
        ));
    }
    if change.dw != 0 {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
            inner.size() + egui::vec2(change.dw as f32, 0.),
        ));
    }
    Some(change.dw as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_expands_only_in_width_and_stays_on_the_work_area() {
        let bounds = Bounds {
            left: 0,
            width: 960,
            work_left: 0,
            work_right: 1920,
        };
        assert_eq!(bounds.palette(true, 1.), Change { dx: 0, dw: 380 });
        assert_eq!(
            Bounds {
                left: 960,
                ..bounds
            }
            .palette(true, 1.),
            Change { dx: -380, dw: 380 }
        );
        assert_eq!(
            Bounds {
                width: 1340,
                ..bounds
            }
            .palette(false, 1.),
            Change { dx: 0, dw: -380 }
        );
        assert_eq!(
            Bounds {
                left: -960,
                work_left: -1920,
                work_right: 0,
                ..bounds
            }
            .palette(true, 1.5),
            Change { dx: -570, dw: 570 }
        );
        assert_eq!(
            Bounds {
                width: 1920,
                ..bounds
            }
            .palette(true, 1.),
            Change::default()
        );
        assert_eq!(
            Bounds {
                width: 500,
                ..bounds
            }
            .palette(false, 1.),
            Change { dx: 0, dw: -120 }
        );
    }

    #[test]
    fn prioritizes_adding_a_full_selector_to_the_right_even_on_a_wide_chat() {
        let b = Bounds {
            left: 80,
            width: 1252,
            work_left: 0,
            work_right: 1920,
        };
        assert_eq!(b.expand(1180., 1.), Some(Change { dx: 0, dw: 292 }));
        assert_eq!(
            Bounds { left: 600, ..b }.expand(1180., 1.),
            Some(Change::default())
        );
        assert_eq!(
            Bounds { width: 800, ..b }.expand(728., 1.),
            Some(Change { dx: 0, dw: 292 })
        );
        assert_eq!(
            Bounds { width: 960, ..b }.expand(640., 1.5),
            Some(Change { dx: 0, dw: 438 })
        );
        assert!(Bounds { width: 710, ..b }.expand(638., 1.).is_none());
    }

    #[test]
    fn fits_left_monitor_and_never_partially_covers_a_narrow_composer() {
        let b = Bounds {
            left: -860,
            width: 800,
            work_left: -1024,
            work_right: 0,
        };
        assert_eq!(b.expand(728., 1.), Some(Change { dx: -164, dw: 224 }));
        assert_eq!(
            Bounds {
                work_left: -1004,
                ..b
            }
            .expand(728., 1.),
            Some(Change { dx: -144, dw: 204 })
        );
        assert!(
            Bounds {
                work_left: -1003,
                ..b
            }
            .expand(728., 1.)
            .is_none()
        );
        assert_eq!(
            Bounds {
                work_left: -1600,
                ..b
            }
            .expand(728., 1.),
            Some(Change { dx: -232, dw: 292 })
        );
    }
}
