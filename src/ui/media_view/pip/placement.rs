use std::{mem::size_of, ptr::null_mut};

use eframe::egui::{self, Pos2, Rect};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        MonitorFromRect, MonitorFromWindow,
    },
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WMSZ_BOTTOM,
            WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT,
            WMSZ_TOPRIGHT,
        },
    },
};

const BORDER_SKIP: i32 = 20;
const SNAP_AREA: i32 = 16;
const MIN_SIDE: i32 = 120;

#[derive(Default)]
pub(in crate::ui::media_view) struct Drag {
    press: Option<Press>,
}

struct Press {
    point: POINT,
    bounds: RECT,
    edge: u32,
    work: RECT,
    moved: bool,
}

impl Drag {
    pub(in crate::ui::media_view) fn update(
        &mut self,
        ui: &egui::Ui,
        window: isize,
        area: Rect,
        aspect: f32,
        is_control: impl Fn(Pos2) -> bool,
    ) -> bool {
        let hwnd = window as HWND;
        let Some(bounds) = window_rect(hwnd) else {
            return false;
        };
        let dpi = window_dpi(hwnd);
        let scale = ui.ctx().pixels_per_point();
        let point_on_screen = |pos: Pos2| POINT {
            x: bounds.left + ((pos.x - area.left()) * scale).round() as i32,
            y: bounds.top + ((pos.y - area.top()) * scale).round() as i32,
        };
        let mut next = None;
        let mut dragged = false;
        // Process a complete gesture even when press, movement, and release reach one frame.
        // All events in the batch use the window origin before that frame moves it.
        for event in ui.input(|input| input.events.clone()) {
            let (point, released) = match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    self.press = None;
                    if area.contains(pos)
                        && !is_control(pos)
                        && let Some(work) =
                            work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
                    {
                        self.press = Some(Press {
                            point: point_on_screen(pos),
                            bounds,
                            edge: edge_at(area, pos),
                            work,
                            moved: false,
                        });
                    }
                    continue;
                }
                egui::Event::PointerMoved(pos) => (point_on_screen(pos), false),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => (point_on_screen(pos), true),
                egui::Event::WindowFocused(false) => {
                    self.press = None;
                    continue;
                }
                _ => continue,
            };
            let Some(press) = self.press.as_mut() else {
                continue;
            };
            let dx = point.x - press.point.x;
            let dy = point.y - press.point.y;
            if press.moved || dx.abs() + dy.abs() >= scaled(4, dpi) {
                press.moved = true;
                dragged = true;
                next = Some(if press.edge == 0 {
                    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
                    let work = work_area(monitor).unwrap_or(press.work);
                    let proposed = from_size(
                        press.bounds.left + dx,
                        press.bounds.top + dy,
                        width(press.bounds),
                        height(press.bounds),
                    );
                    let snapped = snap(proposed, work, dpi);
                    if released {
                        clamp_inside(snapped, work)
                    } else {
                        snapped
                    }
                } else {
                    resize(
                        dragged_edge(press.bounds, dx, dy, press.edge),
                        press.work,
                        dpi,
                        aspect,
                        press.edge,
                    )
                });
            }
            if released {
                self.press = None;
            }
        }
        if let Some(next) = next.filter(|next| edges(bounds) != edges(*next)) {
            place(hwnd, next);
            ui.ctx().request_repaint();
        }
        dragged
    }
}

fn edge_at(area: Rect, pos: Pos2) -> u32 {
    let axis = |start, value, end| {
        if value - start < 10. {
            -1
        } else if end - value < 10. {
            1
        } else {
            0
        }
    };
    match (
        axis(area.left(), pos.x, area.right()),
        axis(area.top(), pos.y, area.bottom()),
    ) {
        (-1, -1) => WMSZ_TOPLEFT,
        (1, -1) => WMSZ_TOPRIGHT,
        (-1, 1) => WMSZ_BOTTOMLEFT,
        (1, 1) => WMSZ_BOTTOMRIGHT,
        (-1, _) => WMSZ_LEFT,
        (1, _) => WMSZ_RIGHT,
        (_, -1) => WMSZ_TOP,
        (_, 1) => WMSZ_BOTTOM,
        _ => 0,
    }
}

fn dragged_edge(mut bounds: RECT, dx: i32, dy: i32, edge: u32) -> RECT {
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        bounds.left += dx;
    }
    if matches!(edge, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT) {
        bounds.right += dx;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        bounds.top += dy;
    }
    if matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT) {
        bounds.bottom += dy;
    }
    bounds
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Placement {
    window: [i32; 4],
    work: [i32; 4],
    dpi: u32,
}

impl Placement {
    pub(super) fn shape(self) -> (i32, i32, crate::ui::stories::video::Corners) {
        let [x, y, r, b] = self.window;
        let [l, t, right, bottom] = self.work;
        (
            r - x,
            b - y,
            crate::ui::stories::video::Corners {
                radius: scaled(6, self.dpi),
                attached: [x == l, y == t, r == right, b == bottom],
            },
        )
    }
}

pub(super) fn initialize(window: isize, parent: isize, aspect: f32, saved: Option<Placement>) {
    let hwnd = window as HWND;
    let parent = parent as HWND;
    let monitor = unsafe { MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST) };
    let Some(parent_work) = work_area(monitor) else {
        return;
    };
    let dpi = window_dpi(hwnd);
    let (work, bounds) = saved
        .and_then(|saved| {
            let rect = make_rect(saved.window);
            let target = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
            let work = work_area(target)?;
            // A removed monitor can resolve to another display without intersecting it.
            if rect.right <= work.left
                || rect.left >= work.right
                || rect.bottom <= work.top
                || rect.top >= work.bottom
            {
                return None;
            }
            let dpi = if target == monitor {
                window_dpi(parent)
            } else {
                saved.dpi.max(96)
            };
            Some((work, restore(saved, work, dpi, aspect)))
        })
        .unwrap_or_else(|| {
            let gap = scaled(BORDER_SKIP, dpi);
            let long = scaled(320, dpi) as f32;
            let (w, h) = fit_size(
                long * aspect.min(1.),
                long / aspect.max(1.),
                aspect,
                parent_work,
                dpi,
            );
            (
                parent_work,
                from_size(parent_work.left + gap, parent_work.top + gap, w, h),
            )
        });
    place(hwnd, clamp_inside(bounds, work));
}

pub(super) fn capture(window: isize) -> Option<Placement> {
    let hwnd = window as HWND;
    let bounds = window_rect(hwnd)?;
    let work = work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })?;
    Some(Placement {
        window: edges(bounds),
        work: edges(work),
        dpi: window_dpi(hwnd),
    })
}

fn place(hwnd: HWND, rect: RECT) {
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            rect.left,
            rect.top,
            width(rect),
            height(rect),
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut bounds = RECT::default();
    (unsafe { GetWindowRect(hwnd, &mut bounds) } != 0).then_some(bounds)
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcWork)
}

fn window_dpi(hwnd: HWND) -> u32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}

fn scaled(value: i32, dpi: u32) -> i32 {
    (value as f32 * dpi as f32 / 96.).round() as i32
}

fn edges(rect: RECT) -> [i32; 4] {
    [rect.left, rect.top, rect.right, rect.bottom]
}

fn make_rect([left, top, right, bottom]: [i32; 4]) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn from_size(left: i32, top: i32, width: i32, height: i32) -> RECT {
    make_rect([left, top, left + width, top + height])
}

fn width(rect: RECT) -> i32 {
    rect.right.saturating_sub(rect.left)
}

fn height(rect: RECT) -> i32 {
    rect.bottom.saturating_sub(rect.top)
}

fn snap(rect: RECT, work: RECT, dpi: u32) -> RECT {
    let gap = scaled(BORDER_SKIP, dpi);
    let area = scaled(SNAP_AREA, dpi);
    let offset = |start, end, first, last| {
        let near = |delta| (-area..area).contains(&delta);
        let from_end = end - (last - gap);
        let shift = if near(from_end) { -from_end } else { 0 };
        let from_start = start + shift - (first + gap);
        if near(from_start) {
            shift - from_start
        } else {
            shift
        }
    };
    from_size(
        rect.left + offset(rect.left, rect.right, work.left, work.right),
        rect.top + offset(rect.top, rect.bottom, work.top, work.bottom),
        width(rect),
        height(rect),
    )
}

fn clamp_inside(rect: RECT, work: RECT) -> RECT {
    let w = width(rect);
    let h = height(rect);
    from_size(
        rect.left.clamp(work.left, (work.right - w).max(work.left)),
        rect.top.clamp(work.top, (work.bottom - h).max(work.top)),
        w,
        h,
    )
}

fn fit_size(
    requested_width: f32,
    requested_height: f32,
    aspect: f32,
    work: RECT,
    dpi: u32,
) -> (i32, i32) {
    let margins = scaled(3 * BORDER_SKIP, dpi);
    let limit = ((width(work) - margins).max(1) as f32)
        .min((height(work) - margins).max(1) as f32 * aspect);
    let minimum = (scaled(MIN_SIDE, dpi) as f32 * aspect.max(1.)).min(limit);
    let w = requested_width
        .min(requested_height * aspect)
        .clamp(minimum, limit);
    (
        w.round().max(1.) as i32,
        (w / aspect).round().max(1.) as i32,
    )
}

fn restore(saved: Placement, work: RECT, dpi: u32, aspect: f32) -> RECT {
    let previous = make_rect(saved.window);
    let old_work = make_rect(saved.work);
    let old_gap = scaled(BORDER_SKIP, saved.dpi);
    let gap = scaled(BORDER_SKIP, dpi);
    let scale = dpi as f32 / saved.dpi.max(1) as f32;
    let long = width(previous).max(height(previous)) as f32 * scale;
    let (w, h) = fit_size(
        long * aspect.min(1.),
        long / aspect.max(1.),
        aspect,
        work,
        dpi,
    );
    let position = |first: i32, last: i32, lower: i32, upper: i32, min, max, size| {
        let start = first.saturating_sub(lower);
        let end = upper.saturating_sub(last);
        if start == 0 {
            min
        } else if end == 0 {
            max - size
        } else if start == old_gap {
            min + gap
        } else if end == old_gap {
            max - size - gap
        } else {
            first
        }
    };
    from_size(
        position(
            previous.left,
            previous.right,
            old_work.left,
            old_work.right,
            work.left,
            work.right,
            w,
        ),
        position(
            previous.top,
            previous.bottom,
            old_work.top,
            old_work.bottom,
            work.top,
            work.bottom,
            h,
        ),
        w,
        h,
    )
}

fn resize(rect: RECT, work: RECT, dpi: u32, aspect: f32, edge: u32) -> RECT {
    let left = matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT);
    let right = matches!(edge, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT);
    let top = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT);
    let bottom = matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT);
    let old_w = width(rect);
    let old_h = height(rect);
    let (w, h) = fit_size(
        if left || right {
            old_w as f32
        } else {
            f32::INFINITY
        },
        if top || bottom {
            old_h as f32
        } else {
            f32::INFINITY
        },
        aspect,
        work,
        dpi,
    );
    let origin = |first, last, size, near: bool, far: bool, min, max| {
        if near || (!far && last == max) {
            last - size
        } else if far || first == min {
            first
        } else {
            first + (last - first - size) / 2
        }
    };
    clamp_inside(
        from_size(
            origin(rect.left, rect.right, w, left, right, work.left, work.right),
            origin(rect.top, rect.bottom, h, top, bottom, work.top, work.bottom),
            w,
            h,
        ),
        work,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_both_axes_on_secondary_monitor_and_leaves_free_positions_alone() {
        let work = make_rect([-1920, 0, 0, 1040]);
        let near_corner = from_size(-1890, 800, 320, 210);
        assert_eq!(
            edges(snap(near_corner, work, 96)),
            [-1900, 810, -1580, 1020]
        );
        let free = from_size(-1400, 410, 320, 210);
        assert_eq!(edges(snap(free, work, 96)), edges(free));
        let outside = from_size(-2000, 870, 320, 210);
        assert_eq!(
            edges(clamp_inside(outside, work)),
            [-1920, 830, -1600, 1040]
        );
    }

    #[test]
    fn aspect_changes_preserve_the_saved_edge_or_inset() {
        let work = make_rect([0, 0, 1920, 1040]);
        let saved = Placement {
            window: [1580, 800, 1900, 1040],
            work: edges(work),
            dpi: 96,
        };
        let result = restore(saved, work, 96, 0.75);
        assert_eq!(edges(result), [1660, 720, 1900, 1040]);
    }

    #[test]
    fn side_resize_retains_aspect_and_an_attached_edge() {
        let work = make_rect([0, 0, 1920, 1040]);
        let bounds = from_size(900, 800, 450, 240);
        assert_eq!(
            edges(resize(bounds, work, 96, 1.5, WMSZ_RIGHT)),
            [900, 740, 1350, 1040],
        );
    }
}
