//! AyuGram's Windows tray uses a PopupMenu even if its parent is minimized.
//! Use an unowned tool window in the existing event loop. There must be no
//! second application, render loop or callback into a borrowed egui state.
use super::*;
use crate::ui::{style::metrics, theme::color};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::*,
    },
};

const SUBCLASS_ID: usize = 0x524d;
const FONT_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/fonts/OpenSans-Regular.ttf"
));

struct Font {
    font: HFONT,
    resource: HANDLE,
}
impl Font {
    fn new(family: &str, scale: f32) -> Option<Self> {
        let face = if family.is_empty() {
            "Open Sans"
        } else {
            family
        };
        let name = face.encode_utf16().chain([0]).collect::<Vec<_>>();
        unsafe {
            let mut count = 0;
            let resource = AddFontMemResourceEx(
                FONT_BYTES.as_ptr().cast(),
                FONT_BYTES.len() as u32,
                null(),
                &raw mut count,
            );
            let font = CreateFontW(
                -(13. * scale).round() as i32,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                OUT_TT_PRECIS.into(),
                CLIP_DEFAULT_PRECIS.into(),
                CLEARTYPE_QUALITY.into(),
                DEFAULT_PITCH.into(),
                name.as_ptr(),
            );
            (!font.is_null()).then_some(Self { font, resource })
        }
    }
    fn measure(&self, rows: &[Row]) -> Option<i32> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let old = SelectObject(dc, self.font);
            let width = rows
                .iter()
                .map(|r| {
                    let mut size = SIZE::default();
                    GetTextExtentPoint32W(dc, r.text.as_ptr(), r.text.len() as i32, &mut size);
                    size.cx
                })
                .max()
                .unwrap_or_default();
            SelectObject(dc, old);
            DeleteDC(dc);
            (width > 0).then_some(width)
        }
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.resource.is_null() {
                RemoveFontMemResourceEx(self.resource);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    w: i32,
    h: i32,
    pad: i32,
    margin: i32,
    step: i32,
    radius: i32,
}
impl Layout {
    fn new(scale: f32, width: i32, rows: usize) -> Self {
        let px = |n: f32| (n * scale).round() as i32;
        let pad = px(metrics::MENU_ITEM_RIGHT);
        let margin = px(8.);
        // defaultTextStyle 13px, 18px line box with top/bottom 8 and 7.
        let step = px(33.).max(1);
        Self {
            w: (width + 2 * pad).clamp(px(metrics::MENU_WIDTH_MIN), px(metrics::MENU_WIDTH_MAX)),
            h: margin * 2 + step * rows as i32,
            pad,
            margin,
            step,
            radius: px(metrics::MENU_RADIUS),
        }
    }
    fn origin(self, p: POINT, work: RECT) -> (i32, i32) {
        let mut x = p.x;
        let mut y = p.y;
        if x + self.w > work.right {
            x -= self.w;
        }
        if y + self.h > work.bottom {
            y -= self.h;
        }
        (
            x.clamp(work.left, (work.right - self.w).max(work.left)),
            y.clamp(work.top, (work.bottom - self.h).max(work.top)),
        )
    }
    fn hit(self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && x < self.w && y >= self.margin && y < self.h - self.margin)
            .then(|| ((y - self.margin) / self.step) as usize)
    }
}

struct Row {
    command: Command,
    text: Vec<u16>,
}
struct State {
    owner: HWND,
    window: HWND,
    active: bool,
    snapshot: Menu,
    rows: Vec<Row>,
    font: Font,
    layout: Layout,
    hover: Cell<Option<usize>>,
    pressed: Cell<bool>,
}

fn rgb(name: &'static str) -> u32 {
    let c = color(name);
    u32::from_le_bytes([c.r(), c.g(), c.b(), 0])
}

impl State {
    fn change(&self, index: Option<usize>, pressed: bool) {
        let old = self.hover.replace(index);
        let prev = self.pressed.replace(pressed);
        if !self.window.is_null() && (old != index || prev != pressed) {
            unsafe {
                InvalidateRect(self.window, null(), 0);
            }
        }
    }
    fn key(&self, key: u16) -> Option<Command> {
        let n = self.rows.len();
        match key {
            VK_UP => self.change(
                Some(self.hover.get().map_or(n - 1, |v| (v + n - 1) % n)),
                false,
            ),
            VK_DOWN => self.change(Some(self.hover.get().map_or(0, |v| (v + 1) % n)), false),
            VK_SPACE | VK_RETURN => return self.hover.get().map(|v| self.rows[v].command),
            _ => (),
        }
        None
    }
    unsafe fn draw(&self, dc: HDC) {
        let l = self.layout;
        unsafe {
            let previous = SelectObject(dc, self.font.font);
            let bg = CreateSolidBrush(rgb("windowBg"));
            let all = RECT {
                left: 0,
                top: 0,
                right: l.w,
                bottom: l.h,
            };
            FillRect(dc, &all, bg);
            DeleteObject(bg);
            SetBkMode(dc, TRANSPARENT as i32);
            for (i, row) in self.rows.iter().enumerate() {
                let selected = self.hover.get() == Some(i);
                let top = l.margin + l.step * i as i32;
                let mut rect = RECT {
                    left: 0,
                    top,
                    right: l.w,
                    bottom: top + l.step,
                };
                if selected {
                    let brush = CreateSolidBrush(if self.pressed.get() {
                        rgb("windowBgRipple")
                    } else {
                        rgb("windowBgOver")
                    });
                    FillRect(dc, &rect, brush);
                    DeleteObject(brush);
                }
                rect.left += l.pad;
                rect.right -= l.pad;
                SetTextColor(
                    dc,
                    if selected {
                        rgb("windowFgOver")
                    } else {
                        rgb("windowFg")
                    },
                );
                DrawTextW(
                    dc,
                    row.text.as_ptr(),
                    row.text.len() as i32,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            }
            SelectObject(dc, previous);
        }
    }
}

// Never hold a RefCell borrow around a Win32 call: capture/focus and destruction
// can synchronously deliver more messages, even for a hidden owner.
thread_local! {static SHOWN:RefCell<Option<Rc<State>>>=const{RefCell::new(None)};}
pub(super) fn dismiss() {
    let state = SHOWN.with(|s| s.borrow_mut().take());
    if let Some(p) = state {
        unsafe {
            if GetCapture() == p.window {
                ReleaseCapture();
            }
            DestroyWindow(p.window);
        }
    }
}

pub(super) fn open(owner: HWND, active: bool, snapshot: Menu) -> bool {
    dismiss();
    let (family, zoom) = CURRENT.with(|d| {
        let d = d.borrow();
        (d.family.clone(), d.zoom)
    });
    let mut cursor = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut dx = 96;
    let mut dy = 96;
    unsafe {
        if GetCursorPos(&mut cursor) == 0 {
            return false;
        }
        let screen = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(screen, &mut monitor) == 0 {
            return false;
        }
        if GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
            dx = 96;
        }
    }
    let scale = (zoom * dx as f32 / 96.).clamp(0.5, 8.);
    let rows: Vec<_> = snapshot
        .rows(active)
        .into_iter()
        .map(|(command, s)| Row {
            command,
            text: s.encode_utf16().collect(),
        })
        .collect();
    let Some(font) = Font::new(&family, scale) else {
        return false;
    };
    let Some(width) = font.measure(&rows) else {
        return false;
    };
    let layout = Layout::new(scale, width, rows.len());
    let (x, y) = layout.origin(cursor, monitor.rcWork);
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            windows_sys::w!("STATIC"),
            windows_sys::w!("RAyugram"),
            WS_POPUP,
            x,
            y,
            layout.w,
            layout.h,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return false;
        }
        if SetWindowSubclass(window, Some(procedure), SUBCLASS_ID, 0) == 0 {
            DestroyWindow(window);
            return false;
        }
        let r = 2 * layout.radius;
        let region = CreateRoundRectRgn(0, 0, layout.w + 1, layout.h + 1, r, r);
        if !region.is_null() && SetWindowRgn(window, region, 0) == 0 {
            DeleteObject(region);
        }
        SHOWN.with(|s| {
            *s.borrow_mut() = Some(Rc::new(State {
                owner,
                window,
                snapshot,
                active,
                rows,
                font,
                layout,
                hover: Cell::new(None),
                pressed: Cell::new(false),
            }))
        });
        // UiIntegration::preparePopupMenu. Unlike egui viewports this HWND
        // is created and shown by the tray callback between application frames.
        if !crate::ui::window::capture::protect_surface(window) {
            tracing::warn!("Windows could not apply capture protection to the tray menu");
        }
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(window);
        if IsWindow(window) != 0 && GetForegroundWindow() == window {
            SetCapture(window);
            UpdateWindow(window);
        } else {
            dismiss();
            return false;
        }
    }
    true
}

unsafe extern "system" fn procedure(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let state = SHOWN.with(|s| s.borrow().as_ref().filter(|s| s.window == window).cloned());
    let Some(p) = state else {
        return unsafe { DefSubclassProc(window, msg, w, l) };
    };
    let hit = || p.layout.hit(l as i16 as i32, (l >> 16) as i16 as i32);
    let select = |cmd| {
        dismiss();
        dispatch(p.owner, p.active, cmd, p.snapshot);
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut ps);
            if !dc.is_null() {
                p.draw(dc);
            }
            EndPaint(window, &ps);
        },
        WM_NCDESTROY => unsafe {
            SHOWN.with(|s| {
                s.borrow_mut().take();
            });
            RemoveWindowSubclass(window, Some(procedure), SUBCLASS_ID);
            return DefSubclassProc(window, msg, w, l);
        },
        WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CANCELMODE | WM_CLOSE => dismiss(),
        WM_MOUSEMOVE => p.change(hit(), p.pressed.get()),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            if let Some(i) = hit() {
                p.change(Some(i), msg == WM_LBUTTONDOWN);
            } else {
                dismiss();
            }
        }
        WM_LBUTTONUP if p.pressed.get() => {
            if let Some(i) = hit() {
                select(p.rows[i].command);
            } else {
                dismiss();
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if w == VK_ESCAPE as usize || msg == WM_SYSKEYDOWN {
                dismiss();
            } else if let Some(command) = p.key(w as u16) {
                select(command);
            }
        }
        WM_SETCURSOR => unsafe {
            SetCursor(LoadCursorW(
                null_mut(),
                if p.hover.get().is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                },
            ));
            return 1;
        },
        _ => return unsafe { DefSubclassProc(window, msg, w, l) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_popup_padding_keyboard_and_monitor_edges() {
        let menu = Menu {
            notify: Some(false),
            ghost: Some(true),
            ..Default::default()
        };
        let rows: Vec<_> = menu
            .rows(false)
            .into_iter()
            .map(|(command, s)| Row {
                command,
                text: s.encode_utf16().collect(),
            })
            .collect();
        assert_eq!(rows.len(), 4);
        let font = Font::new("", 1.).unwrap();
        let layout = Layout::new(1., font.measure(&rows).unwrap(), rows.len());
        assert_eq!(layout.h, 148);
        assert_eq!(layout.hit(1, 7), None);
        assert_eq!(layout.hit(1, 8), Some(0));
        assert_eq!(layout.hit(100, 41), Some(1));
        assert_eq!(layout.hit(100, 139), Some(3));
        assert_eq!(layout.hit(100, 140), None);
        let work = RECT {
            left: -1920,
            top: -100,
            right: 0,
            bottom: 948,
        };
        assert_eq!(
            layout.origin(POINT { x: -2, y: 956 }, work),
            (-layout.w - 2, 800)
        );
        assert_eq!(
            layout.origin(POINT { x: -1888, y: -30 }, work),
            (-1888, -30)
        );
        assert_eq!(Layout::new(1.5, 2000, 4).w, 450);
        let state = State {
            window: null_mut(),
            owner: null_mut(),
            active: false,
            snapshot: menu,
            rows,
            font,
            layout,
            hover: Cell::new(None),
            pressed: Cell::new(false),
        };
        assert_eq!(state.key(VK_RETURN), None);
        state.key(VK_UP);
        assert_eq!(state.key(VK_SPACE), Some(Command::Quit));
        state.key(VK_DOWN);
        assert_eq!(state.key(VK_RETURN), Some(Command::Toggle));
        state.key(VK_DOWN);
        assert_eq!(state.key(VK_RETURN), Some(Command::Notify));
        state.key(VK_DOWN);
        assert_eq!(state.key(VK_SPACE), Some(Command::Ghost));
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = layout.w;
            info.bmiHeader.biHeight = -layout.h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut pixels = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            assert!(!dib.is_null());
            let old = SelectObject(dc, dib);
            state.draw(dc);
            assert_eq!(GetPixel(dc, 3, 3), rgb("windowBg"));
            assert_eq!(GetPixel(dc, 3, 85), rgb("windowBgOver"));
            GdiFlush();
            let bytes =
                std::slice::from_raw_parts(pixels as *const u8, (4 * layout.w * layout.h) as usize);
            for n in 0..4 {
                let y = (layout.margin + n * layout.step) as usize;
                let row = &bytes
                    [y * layout.w as usize * 4..(y + layout.step as usize) * layout.w as usize * 4];
                assert!(row.chunks_exact(4).filter(|p| p[..3] != row[..3]).count() > 80);
            }
            SelectObject(dc, old);
            DeleteObject(dib);
            DeleteDC(dc);
        }
    }
}

#[cfg(test)]
#[test]
fn tray_window_secondary_click_is_inert_primary_click_closes_before_dispatch_escape_cancels() {
    // A private, never shown window runs our real subclass. No shell icon or live account.
    let snapshot = Menu {
        notify: Some(false),
        ghost: Some(true),
        ..Default::default()
    };
    CURRENT.with(|s| {
        *s.borrow_mut() = Dispatcher {
            ctx: Some(egui::Context::default()),
            menu: snapshot,
            ..Default::default()
        }
    });
    for action in [false, true] {
        let rows: Vec<_> = snapshot
            .rows(false)
            .into_iter()
            .map(|(command, s)| Row {
                command,
                text: s.encode_utf16().collect(),
            })
            .collect();
        let font = Font::new("", 1.).unwrap();
        let layout = Layout::new(1., font.measure(&rows).unwrap(), rows.len());
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                layout.w,
                layout.h,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!window.is_null());
            assert_ne!(
                SetWindowSubclass(window, Some(procedure), SUBCLASS_ID, 0),
                0
            );
            SHOWN.with(|s| {
                *s.borrow_mut() = Some(Rc::new(State {
                    owner: null_mut(),
                    window,
                    snapshot,
                    active: false,
                    layout,
                    font,
                    rows,
                    hover: Cell::new(None),
                    pressed: Cell::new(false),
                }))
            });
            let at = 17 + (82 << 16);
            SendMessageW(window, WM_MOUSEMOVE, 0, at);
            SendMessageW(window, WM_RBUTTONDOWN, 0, at);
            SendMessageW(window, WM_RBUTTONUP, 0, at);
            assert_ne!(IsWindow(window), 0);
            assert!(CURRENT.with(|s| s.borrow().command.is_none()));
            if action {
                SendMessageW(window, WM_LBUTTONDOWN, 0, at);
                SendMessageW(window, WM_LBUTTONUP, 0, at);
            } else {
                SendMessageW(window, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            }
            assert_eq!(IsWindow(window), 0);
            assert!(SHOWN.with(|s| s.borrow().is_none()));
            assert_eq!(
                CURRENT.with(|s| s.borrow_mut().command.take()),
                action.then_some((Command::Ghost, snapshot))
            );
        }
    }
    CURRENT.with(|s| *s.borrow_mut() = Dispatcher::default());
}
