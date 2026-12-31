//! AyuGram's compact Windows caption, with hit testing delegated to Win32.

use crate::ui::theme::color as palette_color;
use std::ptr::{null, null_mut};

use eframe::egui::{self, Id, Pos2, Rect, TextureHandle, Vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{InvalidateRect, ScreenToClient},
    UI::{
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
        Input::KeyboardAndMouse::{
            GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
            TrackMouseEvent,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_STYLE, GetClientRect, GetCursorPos, GetWindowLongW, HTCAPTION, HTCLIENT, HTCLOSE,
            HTMAXBUTTON, HTMINBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, SC_CLOSE,
            SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_CANCELMODE, WM_CAPTURECHANGED,
            WM_LBUTTONUP, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
            WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SYSCOMMAND,
            WS_CAPTION, WS_OVERLAPPEDWINDOW,
        },
    },
};

use crate::ui::{assets::load_mask_for_dpr, paint_icon};

use super::CAPTION_HEIGHT as HEIGHT;
const BUTTON_WIDTH: f32 = 36.0;
const SUBCLASS: usize = 1;

pub(crate) fn monitor_index(parent: isize) -> Option<usize> {
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow,
    };
    unsafe extern "system" fn enumerate(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        unsafe { (*(data as *mut Vec<HMONITOR>)).push(monitor) };
        1
    }
    // winit's available_monitors enumerates Win32 monitors in this same order.
    unsafe {
        let target = MonitorFromWindow(parent as HWND, MONITOR_DEFAULTTONEAREST);
        let mut monitors = Vec::<HMONITOR>::new();
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(enumerate),
            &mut monitors as *mut _ as LPARAM,
        );
        monitors.iter().position(|monitor| *monitor == target)
    }
}

pub(crate) fn thread_window(parent: isize, previous: isize, title: &str) -> isize {
    thread_window_except(parent, previous, title, &[])
}

pub(crate) fn thread_window_except(parent: isize, previous: isize, title: &str, taken: &[isize]) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetWindowTextW, GetWindowThreadProcessId,
    };
    struct Search<'a> {
        title: &'a str,
        taken: &'a [isize],
        found: HWND,
    }
    unsafe fn has_title(window: HWND, title: &str) -> bool {
        // A chat title and the suffix can exceed 255 UTF-16 units.
        let mut name = [0u16; 1024];
        let length = unsafe { GetWindowTextW(window, name.as_mut_ptr(), name.len() as i32) };
        name[..length as usize]
            .iter()
            .copied()
            .eq(title.encode_utf16())
    }
    unsafe extern "system" fn find(window: HWND, data: LPARAM) -> i32 {
        let search = unsafe { &mut *(data as *mut Search<'_>) };
        if !search.taken.contains(&(window as isize)) && unsafe { has_title(window, search.title) } {
            search.found = window;
            return 0;
        }
        1
    }
    // Restrict the search to our window thread; focus can move to the file picker.
    unsafe {
        let thread = GetWindowThreadProcessId(parent as HWND, null_mut());
        if previous != 0
            && thread != 0
            && !taken.contains(&previous)
            && GetWindowThreadProcessId(previous as HWND, null_mut()) == thread
            && has_title(previous as HWND, title)
        {
            return previous;
        }
        let mut search = Search {
            title,
            taken,
            found: null_mut(),
        };
        EnumThreadWindows(thread, Some(find), &mut search as *mut _ as LPARAM);
        search.found as isize
    }
}

#[derive(Clone)]
struct Icons {
    minimize: TextureHandle,
    maximize: TextureHandle,
    restore: TextureHandle,
    close: TextureHandle,
}

fn icons(ctx: &egui::Context) -> Icons {
    let id = Id::unique(("windows-caption-icons", ctx.pixels_per_point() > 1.0));
    if let Some(icons) = ctx.data(|data| data.get_temp::<Icons>(id)) {
        return icons;
    }
    macro_rules! icon {
        ($name:literal) => {
            load_mask_for_dpr(
                ctx,
                $name,
                include_bytes!(concat!(
                    "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",
                    $name,
                    ".png"
                )),
                include_bytes!(concat!(
                    "../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/",
                    $name,
                    "@2x.png"
                )),
            )
        };
    }
    let icons = Icons {
        minimize: icon!("title_button_minimize"),
        maximize: icon!("title_button_maximize"),
        restore: icon!("title_button_restore"),
        close: icon!("title_button_close"),
    };
    ctx.data_mut(|data| data.insert_temp(id, icons.clone()));
    icons
}

pub(crate) fn show_caption(root: &mut egui::Ui, frame: &eframe::Frame, native: bool) {
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: eframe provides its live window handle here on its UI thread.
    let window = handle.hwnd.get() as HWND;
    if root.ctx().viewport_id() == egui::ViewportId::ROOT {
        root.ctx().data_mut(|d| d.insert_temp(
            Id::unique("main-caption-window"), (window as usize, std::thread::current().id())
        ));
    }
    paint_caption(root, window, native);
}

/// winit computes the outer size from a *native* client area. Our
/// WM_NCCALCSIZE handler returns the top frame, including the resize border,
/// to the client. Reserve just the difference for a custom caption.
pub(crate) fn child_height_adjustment(parent: isize, native: bool) -> f32 {
    if parent == 0 || native {
        return 0.;
    }
    let mut frame = RECT::default();
    // SAFETY: parent is the main window on this UI thread, and frame is writable.
    let dpi = unsafe { GetDpiForWindow(parent as HWND) };
    if dpi == 0 || unsafe {
        AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, 0, 0, dpi)
    } == 0 {
        return 0.;
    }
    let scale = dpi as f32 / 96.;
    // The visible top outline occupies one physical pixel outside the caption.
    ((HEIGHT * scale).round() + frame.top as f32 + 1.) / scale
}

/// Use the actual secondary HWND. The eframe Frame always points to the main
/// native window, even inside an immediate viewport callback.
pub(crate) fn show_chat_caption(
    root: &mut egui::Ui,
    parent: isize,
    previous: isize,
    title: &str,
    taken: &[isize],
    native: bool,
) -> isize {
    // Native titles are applied after the viewport callback. On the first
    // frame with a new unread count the HWND may still have the old title.
    let id = super::caption_key(root.ctx()).with("last-title");
    let last = root.ctx().data(|d| d.get_temp::<String>(id));
    let mut hwnd = thread_window_except(parent, previous, title, taken);
    if hwnd == 0
        && previous != 0
        && let Some(old) = last.as_deref().filter(|s| *s != title)
    {
        let candidate = thread_window_except(parent, previous, old, taken);
        if candidate == previous {
            hwnd = candidate;
        }
    }
    if last.as_deref() != Some(title) {
        root.ctx().data_mut(|d| d.insert_temp(id, title.to_owned()));
    }
    // Use the current viewport only. A detached chat must never resize
    // the parent, including when its caption is still being attached.
    let resize_id = super::caption_key(root.ctx()).with("third-column-owner");
    root.ctx().data_mut(|d| {
        if hwnd != 0 {
            d.insert_temp(resize_id, (hwnd as usize, std::thread::current().id()));
        } else {
            d.remove::<(usize, std::thread::ThreadId)>(resize_id);
        }
    });
    if hwnd != 0 {
        paint_caption(root, hwnd as HWND, native);
    }
    hwnd
}

// ui_window_title_win.cpp: refreshAdditionalPaddings. On Windows 11
// a restored rounded window has a visible top edge. A snapped window
// still reports SW_SHOWNORMAL, so checking IsZoomed alone is insufficient.
fn top_inset(outer: RECT, normal: RECT, scale: f32) -> i32 {
    if (outer.left, outer.top, outer.right, outer.bottom)
        == (normal.left, normal.top, normal.right, normal.bottom)
    {
        scale.round() as i32
    } else {
        0
    }
}

fn top_padding(window: HWND, scale: f32, maximized: bool) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, GetWindowRect, WINDOWPLACEMENT,
    };
    static ROUNDED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let os = windows_version::OsVersion::current();
        os.major > 10 || (os.major == 10 && os.build >= 22000)
    });
    if maximized || !*ROUNDED {
        return 0;
    }
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let mut outer = RECT::default();
    // SAFETY: both calls write only to the stack buffers for our live HWND.
    if unsafe { GetWindowPlacement(window, &mut placement) } != 0
        && unsafe { GetWindowRect(window, &mut outer) } != 0
    {
        top_inset(outer, placement.rcNormalPosition, scale)
    } else {
        0
    }
}

fn paint_caption(root:&mut egui::Ui, window:HWND, native:bool) {
    let (scale, maximized, padding, hover) = unsafe {
        if GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION {
            return;
        }
        let installed = super::caption_key(root.ctx());
        let handle = window as usize;
        let custom = root.ctx().data(|data| data.get_temp::<usize>(installed)) == Some(handle);
        if native {
            if custom && RemoveWindowSubclass(window, Some(window_proc), SUBCLASS) != 0 {
                root.ctx().data_mut(|data| data.remove::<usize>(installed));
                SetWindowPos(
                    window,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
            return;
        }
        if !custom {
            if SetWindowSubclass(window, Some(window_proc), SUBCLASS, 0) == 0 {
                return;
            }
            root.ctx()
                .data_mut(|data| data.insert_temp(installed, handle));
            SetWindowPos(
                window,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        let scale = dpi_scale(window);
        let maximized = IsZoomed(window) != 0;
        let mut point = POINT::default();
        let hover = if GetCursorPos(&mut point) != 0 && ScreenToClient(window, &mut point) != 0 {
            hit_client(window, point, scale, maximized).unwrap_or(HTCLIENT)
        } else {
            HTCLIENT
        };
        (scale, maximized, top_padding(window, scale, maximized), hover)
    };
    let focused = root.input(|input| input.viewport().focused.unwrap_or(input.focused));
    let factor = scale / root.ctx().pixels_per_point();
    let icons = icons(root.ctx());
    let extra = padding as f32 / root.ctx().pixels_per_point();
    let height = (HEIGHT * scale).round() / root.ctx().pixels_per_point() + extra;
    let key = super::caption_key(root.ctx()).with("height");
    root.ctx().data_mut(|data| data.insert_temp(key, height));
    egui::Panel::top("windows-caption")
        .exact_size(height)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(if focused {
            palette_color("titleBgActive")
        } else {
            palette_color("titleBg")
        }))
        .show(root, |ui| {
            let mut rect = ui.available_rect_before_wrap();
            rect.min.y += extra;
            let button_width = (BUTTON_WIDTH * scale).round() / ui.ctx().pixels_per_point();
            for (index, hit, icon) in [
                (0, HTCLOSE, &icons.close),
                (
                    1,
                    HTMAXBUTTON,
                    if maximized {
                        &icons.restore
                    } else {
                        &icons.maximize
                    },
                ),
                (2, HTMINBUTTON, &icons.minimize),
            ] {
                let left = rect.right() - (index + 1) as f32 * button_width;
                let button = Rect::from_min_size(
                    Pos2::new(left, rect.top()),
                    Vec2::new(button_width, rect.height()),
                );
                let highlighted = hover == hit;
                if highlighted {
                    let bg = if hit == HTCLOSE && focused {
                        palette_color("titleButtonCloseBgActiveOver")
                    } else if hit == HTCLOSE {
                        palette_color("titleButtonCloseBgOver")
                    } else if focused {
                        palette_color("titleButtonBgActiveOver")
                    } else {
                        palette_color("titleButtonBgOver")
                    };
                    ui.painter().rect_filled(button, 0.0, bg);
                }
                let fg = if highlighted && hit == HTCLOSE {
                    palette_color(if focused {
                        "titleButtonCloseFgActiveOver"
                    } else {
                        "titleButtonCloseFgOver"
                    })
                } else if highlighted {
                    palette_color(if focused {
                        "titleButtonFgActiveOver"
                    } else {
                        "titleButtonFgOver"
                    })
                } else {
                    palette_color(if focused {
                        "titleButtonFgActive"
                    } else {
                        "titleButtonFg"
                    })
                };
                paint_icon(
                    ui.painter(),
                    icon,
                    Rect::from_center_size(
                        button.center(),
                        Vec2::new(BUTTON_WIDTH, HEIGHT) * factor,
                    ),
                    fg,
                );
            }
        });
}

unsafe fn dpi_scale(window: HWND) -> f32 {
    // SAFETY: the caller owns or is handling messages for this HWND.
    (unsafe { GetDpiForWindow(window) } as f32 / 96.0).max(1.0)
}

unsafe fn hit_client(window: HWND, point: POINT, scale: f32, maximized: bool) -> Option<u32> {
    let mut client = RECT::default();
    // SAFETY: client is writable and this HWND belongs to the current thread.
    if unsafe { GetClientRect(window, &mut client) } == 0
        || point.x < 0
        || point.x >= client.right
        || point.y < 0
        || point.y >= client.bottom
    {
        return None;
    }
    // Only the few pixels at the bottom can differ from the base height.
    let boundary = (HEIGHT * scale).round() as i32;
    let extra = if (boundary..boundary + scale.round() as i32).contains(&point.y) {
        top_padding(window, scale, maximized)
    } else {
        0
    };
    Some(hit_caption(point, client.right, scale, maximized, extra))
}

fn hit_caption(point: POINT, width: i32, scale: f32, maximized: bool, extra: i32) -> u32 {
    let height = (HEIGHT * scale).round() as i32 + extra;
    let button = (BUTTON_WIDTH * scale).round() as i32;
    if point.x < 0 || point.x >= width || point.y < 0 || point.y >= height {
        HTCLIENT
    } else if !maximized && point.y < (HEIGHT * scale / 10.0).ceil() as i32 {
        if point.x < button / 4 {
            HTTOPLEFT
        } else if point.x >= width - button / 4 {
            HTTOPRIGHT
        } else {
            HTTOP
        }
    } else if point.x >= width - button {
        HTCLOSE
    } else if point.x >= width - button * 2 {
        HTMAXBUTTON
    } else if point.x >= width - button * 3 {
        HTMINBUTTON
    } else {
        HTCAPTION
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    pressed: usize,
) -> LRESULT {
    // SAFETY: the system supplies the live HWND and valid message data on the window thread.
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(window, Some(window_proc), subclass);
        } else if GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            match message {
                WM_NCLBUTTONDOWN
                    if matches!(wparam as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) =>
                {
                    // Once captured, Windows delivers the release as a client mouse message,
                    // even if the pointer is dragged away from the original title button.
                    SetWindowSubclass(window, Some(window_proc), subclass, wparam);
                    SetCapture(window);
                    return 0;
                }
                WM_LBUTTONUP | WM_NCLBUTTONUP if pressed != 0 => {
                    let mut point = POINT {
                        x: lparam as u16 as i16 as i32,
                        y: (lparam >> 16) as u16 as i16 as i32,
                    };
                    let client = message == WM_LBUTTONUP || ScreenToClient(window, &mut point) != 0;
                    let maximized = IsZoomed(window) != 0;
                    let over = client
                        .then(|| hit_client(window, point, dpi_scale(window), maximized))
                        .flatten();
                    SetWindowSubclass(window, Some(window_proc), subclass, 0);
                    if GetCapture() == window {
                        ReleaseCapture();
                    }
                    if over == Some(pressed as u32) {
                        let command = match pressed as u32 {
                            HTMAXBUTTON if maximized => SC_RESTORE,
                            HTMAXBUTTON => SC_MAXIMIZE,
                            HTMINBUTTON => SC_MINIMIZE,
                            HTCLOSE => SC_CLOSE,
                            _ => return 0,
                        };
                        SendMessageW(window, WM_SYSCOMMAND, command as WPARAM, 0);
                    }
                    return 0;
                }
                WM_NCLBUTTONDBLCLK
                    if matches!(wparam as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) =>
                {
                    return 0;
                }
                WM_CAPTURECHANGED | WM_CANCELMODE if pressed != 0 => {
                    SetWindowSubclass(window, Some(window_proc), subclass, 0);
                    if message == WM_CANCELMODE && GetCapture() == window {
                        ReleaseCapture();
                    }
                }
                WM_NCCALCSIZE if lparam != 0 => {
                    // Both NCCALCSIZE_PARAMS and the short form begin with the proposed RECT.
                    let rect = lparam as *mut RECT;
                    let proposed = *rect;
                    DefSubclassProc(window, message, wparam, lparam);
                    let border = if IsZoomed(window) != 0 {
                        (*rect).left - proposed.left
                    } else {
                        0
                    };
                    (*rect).top = proposed.top + border;
                    return 0;
                }
                WM_NCHITTEST => {
                    let mut point = POINT {
                        x: (lparam as u16 as i16) as i32,
                        y: ((lparam >> 16) as u16 as i16) as i32,
                    };
                    if ScreenToClient(window, &mut point) != 0
                        && let Some(hit) =
                            hit_client(window, point, dpi_scale(window), IsZoomed(window) != 0)
                    {
                        return hit as LRESULT;
                    }
                }
                WM_NCMOUSEMOVE => {
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: window,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tracking);
                    InvalidateRect(window, null(), 0);
                }
                WM_NCMOUSELEAVE => {
                    InvalidateRect(window, null(), 0);
                }
                _ => {}
            }
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowRect, SendMessageW, WS_OVERLAPPEDWINDOW,
        },
    };

    #[test]
    fn caption_hit_testing_matches_scaled_buttons_and_resize_edges() {
        let hit = |x, y, maximized| hit_caption(POINT { x, y }, 1200, 1.5, maximized, 0);
        assert_eq!(hit(600, 12, false), HTCAPTION);
        assert_eq!(hit(1170, 12, false), HTCLOSE);
        assert_eq!(hit(1120, 12, false), HTMAXBUTTON);
        assert_eq!(hit(1070, 12, false), HTMINBUTTON);
        assert_eq!(hit(1120, 1, false), HTTOP);
        assert_eq!(hit(1120, 1, true), HTMAXBUTTON);
        assert_eq!(hit(1, 1, false), HTTOPLEFT);
        assert_eq!(hit(1199, 1, false), HTTOPRIGHT);
        assert_eq!(hit(600, 36, false), HTCLIENT);
    }

    #[test]
    fn restored_caption_includes_the_outline_and_snap_excludes_it() {
        let normal = RECT { left: -7, top: 0, right: 967, bottom: 1055 };
        let restored = top_inset(normal, normal, 1.);
        let snapped = top_inset(normal, RECT { left: 10, ..normal }, 1.);
        assert_eq!(restored, 1);
        assert_eq!(snapped, 0);
        let edge = |y, extra| hit_caption(POINT { x: 951, y }, 960, 1., false, extra);
        assert_eq!(edge(24, restored), HTCLOSE);
        assert_eq!(edge(25, restored), HTCLIENT);
        assert_eq!(edge(24, snapped), HTCLIENT);
    }

    #[test]
    fn native_window_client_covers_old_title_and_keeps_system_hit_targets() {
        let class = [
            b'S' as u16,
            b'T' as u16,
            b'A' as u16,
            b'T' as u16,
            b'I' as u16,
            b'C' as u16,
            0,
        ];
        // SAFETY: a hidden, unparented test window belongs to this test thread.
        unsafe {
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                100,
                100,
                800,
                600,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!window.is_null());
            struct Destroy(HWND);
            impl Drop for Destroy {
                fn drop(&mut self) {
                    // SAFETY: this owns the test HWND on the creating thread.
                    unsafe { DestroyWindow(self.0) };
                }
            }
            let _owner = Destroy(window);
            assert_ne!(SetWindowSubclass(window, Some(window_proc), SUBCLASS, 0), 0);
            assert_ne!(
                SetWindowPos(
                    window,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
                ),
                0
            );
            let mut outer = RECT::default();
            let mut client = RECT::default();
            let mut origin = POINT::default();
            assert_ne!(GetWindowRect(window, &mut outer), 0);
            assert_ne!(GetClientRect(window, &mut client), 0);
            assert_ne!(ClientToScreen(window, &mut origin), 0);
            assert_eq!(origin.y, outer.top);
            // Exercise the real custom non-client transform, not just the planner.
            let ctx = egui::Context::default();
            ctx.data_mut(|d| d.insert_temp(
                Id::unique("main-caption-window"), (window as usize, std::thread::current().id())
            ));
            let before = (client.right, client.bottom);
            let extended = super::super::third::open(&ctx, before.0 as f32);
            if let Some(extra) = extended {
                assert_ne!(GetClientRect(window, &mut client), 0);
                assert_eq!((client.right, client.bottom), (before.0 + extra as i32, before.1));
                super::super::third::close(&ctx, extra);
                assert_ne!(GetClientRect(window, &mut client), 0);
                assert_eq!((client.right, client.bottom), before);
                assert_ne!(GetWindowRect(window, &mut outer), 0);
                origin = POINT::default();
                assert_ne!(ClientToScreen(window, &mut origin), 0);
            }
            let scale = dpi_scale(window);
            let size = (BUTTON_WIDTH * scale).round() as i32;
            let mid_y = (HEIGHT * scale / 2.0).round() as i32;
            let request = |x: i32, y: i32| {
                let screen_x = origin.x + x;
                let screen_y = origin.y + y;
                let coords = (screen_x as u16 as u32) | ((screen_y as u16 as u32) << 16);
                SendMessageW(window, WM_NCHITTEST, 0, coords as LPARAM)
            };
            assert_eq!(request(200, mid_y), HTCAPTION as LRESULT);
            assert_eq!(
                request(client.right - size - size / 2, mid_y),
                HTMAXBUTTON as LRESULT
            );
            assert_eq!(request(client.right - size / 2, mid_y), HTCLOSE as LRESULT);
            assert_eq!(
                request(200, (HEIGHT * scale).round() as i32 + top_padding(window, scale, false)),
                HTCLIENT as LRESULT
            );
            let release = |x: i32| {
                let packed = (x as u16 as u32) | ((mid_y as u16 as u32) << 16);
                SendMessageW(window, WM_LBUTTONUP, 0, packed as LPARAM);
            };
            let maximize_x = |width| width - size - size / 2;
            SendMessageW(window, WM_NCLBUTTONDOWN, HTMAXBUTTON as _, 0);
            release(200);
            assert_eq!(
                IsZoomed(window),
                0,
                "dragging off a button cancels the press"
            );
            SendMessageW(window, WM_NCLBUTTONDOWN, HTMAXBUTTON as _, 0);
            SendMessageW(window, WM_CANCELMODE, 0, 0);
            release(maximize_x(client.right));
            assert_eq!(IsZoomed(window), 0);
            SendMessageW(window, WM_NCLBUTTONDOWN, HTMAXBUTTON as _, 0);
            release(maximize_x(client.right));
            assert_ne!(IsZoomed(window), 0, "the square must maximize a real HWND");
            GetClientRect(window, &mut client);
            SendMessageW(window, WM_NCLBUTTONDOWN, HTMAXBUTTON as _, 0);
            release(maximize_x(client.right));
            assert_eq!(IsZoomed(window), 0, "second click must restore the window");
        }
    }
}
