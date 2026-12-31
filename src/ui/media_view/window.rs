use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::{GWLP_HWNDPARENT, GetWindowRect, SetWindowLongPtrW},
};

use super::{icon_button, resource};

const TITLE: &str = "Просмотр медиа";
const DEFAULT_SIZE: Vec2 = vec2(800., 600.);
const MIN_SIZE: Vec2 = vec2(480., 360.);

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preferences {
    fullscreen: bool,
    normal: Option<[f32; 4]>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            fullscreen: true,
            normal: None,
        }
    }
}

impl Preferences {
    fn normal_rect(self) -> Option<Rect> {
        let [x, y, width, height] = self.normal?;
        let rect = Rect::from_min_size(pos2(x, y), vec2(width, height));
        (rect.is_finite() && width >= MIN_SIZE.x && height >= MIN_SIZE.y).then_some(rect)
    }
}

pub(in crate::ui) struct State {
    pub preferences: Preferences,
    initial: Option<Rect>,
    parent: isize,
    hwnd: isize,
    restore_geometry: bool,
}

impl State {
    pub fn new(preferences: Preferences) -> Self {
        Self {
            preferences,
            initial: None,
            parent: 0,
            hwnd: 0,
            restore_geometry: false,
        }
    }

    pub fn builder(&mut self, ctx: &egui::Context, parent: isize) -> egui::ViewportBuilder {
        self.parent = parent;
        let scale = ctx.pixels_per_point();
        let work = work_area(parent, scale);
        let default = Rect::from_min_size(
            work.map_or(Pos2::ZERO, |work| work.min) + vec2(160., 120.),
            DEFAULT_SIZE,
        );
        let initial = *self.initial.get_or_insert_with(|| {
            let saved = self.preferences.normal_rect();
            let candidate = saved.unwrap_or(default);
            if let Some(work) = work.filter(|work| saved.is_none() || !work.intersects(candidate)) {
                let size = candidate.size().min(work.size());
                Rect::from_min_size(candidate.min.clamp(work.min, work.max - size), size)
            } else {
                candidate
            }
        });
        let mut builder = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_min_inner_size(MIN_SIZE)
            .with_fullscreen(self.preferences.fullscreen)
            .with_taskbar(false)
            .with_active(true);
        if self.preferences.fullscreen {
            if let Some(monitor) = crate::ui::window::monitor_index(parent) {
                builder = builder.with_monitor(monitor);
            }
        } else {
            builder = builder
                .with_inner_size(initial.size())
                .with_position(initial.min);
        }
        builder
    }

    pub fn handle(&mut self, ui: &egui::Ui) -> isize {
        let hwnd = crate::ui::window::thread_window(self.parent, self.hwnd, TITLE);
        if hwnd != 0 && hwnd != self.hwnd {
            // Win32 ownership keeps the viewer associated with its chat client, while
            // its client area, activation and fullscreen belong to its own viewport.
            unsafe {
                SetWindowLongPtrW(hwnd as HWND, GWLP_HWNDPARENT, self.parent);
            }
        }
        self.hwnd = hwnd;
        let native = ui.input(|input| {
            input
                .viewport()
                .fullscreen
                .unwrap_or(self.preferences.fullscreen)
        });
        if !native && !self.preferences.fullscreen {
            if self.restore_geometry {
                self.restore_geometry = false;
                if let Some(normal) = self.preferences.normal_rect().or(self.initial) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::OuterPosition(normal.min));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(normal.size()));
                }
            } else if let Some(normal) = ui
                .input(|input| {
                    let viewport = input.viewport();
                    if viewport.minimized == Some(true) {
                        return None;
                    }
                    Some(Rect::from_min_size(
                        viewport.outer_rect?.min,
                        viewport.inner_rect?.size(),
                    ))
                })
                .filter(|rect| {
                    rect.is_finite() && rect.width() >= MIN_SIZE.x && rect.height() >= MIN_SIZE.y
                })
            {
                self.preferences.normal =
                    Some([normal.min.x, normal.min.y, normal.width(), normal.height()]);
            }
        }
        if hwnd == 0 {
            ui.ctx().request_repaint();
        }
        hwnd
    }

    pub fn chrome(&mut self, ui: &egui::Ui, rect: Rect) -> bool {
        let full = self.preferences.fullscreen;
        let toggle = icon_button(
            ui,
            if full {
                "media-window-restore"
            } else {
                "media-window-maximize"
            },
            rect.right_top() + vec2(-66., 16.),
            if full {
                resource!("mediaview/title_viewer_button_restore")
            } else {
                resource!("mediaview/title_viewer_button_maximize")
            },
            if full {
                "Восстановить"
            } else {
                "Развернуть"
            },
        )
        .clicked();
        let mut title_double = false;
        if !full {
            if icon_button(
                ui,
                "media-window-min",
                rect.right_top() + vec2(-110., 16.),
                resource!("mediaview/title_viewer_button_minimize"),
                "Свернуть",
            )
            .clicked()
            {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            let strip =
                Rect::from_min_max(rect.min + vec2(6., 5.), rect.right_top() + vec2(-132., 30.));
            let title = ui.interact(
                strip,
                ui.scope_id().with("media-window-title"),
                egui::Sense::click_and_drag(),
            );
            title_double = title.double_clicked();
            if title.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            resize_edges(ui, rect);
        }
        if toggle || title_double {
            self.preferences.fullscreen = !full;
            self.restore_geometry = full;
        }
        icon_button(
            ui,
            "media-window-close",
            rect.right_top() + vec2(-22., 16.),
            resource!("mediaview/title_viewer_button_close"),
            "Закрыть",
        )
        .clicked()
    }
}

pub(in crate::ui) fn resize_edges(ui: &egui::Ui, rect: Rect) {
    use egui::{CursorIcon as Cursor, ResizeDirection::*};
    let strip = 5.;
    let p = |x, y| rect.min + vec2(x, y);
    let (w, h) = (rect.width(), rect.height());
    for (direction, cursor, min, max) in [
        (NorthWest, Cursor::ResizeNwSe, p(0., 0.), p(strip, strip)),
        (NorthEast, Cursor::ResizeNeSw, p(w - strip, 0.), p(w, strip)),
        (SouthWest, Cursor::ResizeNeSw, p(0., h - strip), p(strip, h)),
        (
            SouthEast,
            Cursor::ResizeNwSe,
            p(w - strip, h - strip),
            p(w, h),
        ),
        (
            North,
            Cursor::ResizeVertical,
            p(strip, 0.),
            p(w - strip, strip),
        ),
        (
            South,
            Cursor::ResizeVertical,
            p(strip, h - strip),
            p(w - strip, h),
        ),
        (
            West,
            Cursor::ResizeHorizontal,
            p(0., strip),
            p(strip, h - strip),
        ),
        (
            East,
            Cursor::ResizeHorizontal,
            p(w - strip, strip),
            p(w, h - strip),
        ),
    ] {
        let response = ui
            .interact(
                Rect::from_min_max(min, max),
                ui.scope_id().with(direction as u8),
                egui::Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if response.drag_started() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

pub(in crate::ui) fn work_area(window: isize, scale: f32) -> Option<Rect> {
    let mut native = RECT::default();
    let hwnd = window as HWND;
    if unsafe { GetWindowRect(hwnd, &mut native) } == 0 {
        return None;
    }
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    let logical = |point: POINT| pos2(point.x as f32 / scale, point.y as f32 / scale);
    Some(Rect::from_min_max(
        logical(POINT { x: left, y: top }),
        logical(POINT {
            x: right,
            y: bottom,
        }),
    ))
}
