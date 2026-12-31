//! Windows counterpart of AyuFeatures::StreamerMode. Keep normal rendering
//! on the physical monitor. The display affinity belongs to a top-level HWND,
//! not an account or an egui layer.
use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{
        EnumThreadWindows, GetClassNameW, GetWindowDisplayAffinity, GetWindowThreadProcessId,
        IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
    },
};

#[derive(Default)]
pub(crate) struct Capture {
    enabled: Arc<AtomicUsize>,
    retry: Option<Instant>,
    failed: bool,
}

impl Capture {
    pub(crate) fn install(ctx: &egui::Context) -> Self {
        let state = Self::default();
        let enabled = state.enabled.clone();
        // egui creates the OS window before running its first child pass.
        // Cover media, PiP, stories, chat and call windows before painting.
        ctx.on_begin_pass(
            "ayu streamer mode",
            Arc::new(move |ui| {
                let parent = enabled.load(Ordering::Acquire);
                if parent == 0 || ui.ctx().viewport_id() == egui::ViewportId::ROOT {
                    return;
                }
                if ui.ctx().cumulative_frame_nr() == 0 {
                    apply(parent as HWND, true);
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::ContentProtected(true));
                }
            }),
        );
        state
    }

    pub(crate) fn sync(
        &mut self,
        frame: &eframe::Frame,
        settings: &mut crate::ayu::settings::AyuSettings,
        ctx: &egui::Context,
    ) {
        let enabled = settings.exclude_from_capture;
        PROTECTED.set(enabled);
        let handle = frame
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(raw) => Some(raw.hwnd.get() as usize),
                _ => None,
            });
        let Some(root) = handle else {
            settings.streamer_mode = enabled;
            return;
        };
        let wanted = if enabled { root } else { 0 };
        let before = self.enabled.swap(wanted, Ordering::AcqRel);
        let now = Instant::now();
        if before != wanted || self.retry.is_some_and(|time| time <= now) {
            let success = apply(root as HWND, enabled);
            if !success && !self.failed {
                tracing::warn!(
                    "Windows could not update capture protection for all RAyugram windows"
                );
            }
            self.failed = !success;
            self.retry = (enabled || !success).then_some(now + Duration::from_secs(2));
            if before != wanted {
                ctx.request_repaint();
            }
        }
        // Fail closed on an unavailable compositor. Text masking is never
        // used as a substitute for a successful Windows exclusion.
        settings.streamer_mode = enabled && self.failed;
        if let Some(time) = self.retry {
            ctx.request_repaint_after(time.saturating_duration_since(now));
        }
    }
}

thread_local! {
    static PROTECTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Native MFPlay surfaces and the tray popup bypass egui. Apply affinity
// before showing the new HWND, including between main window frames.
pub(crate) fn protect_surface(hwnd: HWND) -> bool {
    !PROTECTED.get() || protect(hwnd, true)
}

fn protect(hwnd: HWND, enabled: bool) -> bool {
    // SAFETY: all handles come from the current app's GUI thread.
    unsafe {
        let wanted = if enabled {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let mut current = 0;
        if GetWindowDisplayAffinity(hwnd, &mut current) != 0 && current == wanted {
            return true;
        }
        if SetWindowDisplayAffinity(hwnd, wanted) != 0 {
            return true;
        }
        enabled && SetWindowDisplayAffinity(hwnd, WDA_MONITOR) != 0
    }
}
fn apply(root: HWND, enabled: bool) -> bool {
    if root.is_null() {
        return false;
    }
    struct Windows {
        main: HWND,
        enabled: bool,
        success: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumThreadWindows calls synchronously, once per top-level window.
        let windows = unsafe { &mut *(data as *mut Windows) };
        if hwnd == windows.main {
            return 1;
        }
        let mut class = [0u16; 64];
        let length = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        let viewport = class[..length.max(0) as usize]
            .iter()
            .copied()
            .eq("Window Class".encode_utf16());
        let surface = class[..length.max(0) as usize]
            .iter()
            .copied()
            .eq("Static".encode_utf16());
        // Both winit and the video surface can be hidden before first paint.
        if viewport || surface || unsafe { IsWindowVisible(hwnd) } != 0 {
            let ok = protect(hwnd, windows.enabled);
            if viewport || surface {
                windows.success &= ok;
            }
        }
        1
    }
    // SAFETY: root is eframe's own HWND. Validate process ownership before
    // walking only its GUI thread, never other programs' windows.
    unsafe {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(root, &mut pid);
        if thread == 0 || pid != std::process::id() {
            return false;
        }
        let mut state = Windows {
            main: root,
            enabled,
            success: protect(root, enabled),
        };
        EnumThreadWindows(thread, Some(visit), &mut state as *mut _ as LPARAM);
        state.success
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
    };
    struct Hidden(HWND);
    impl Hidden {
        fn new() -> Self {
            Self::with_style(WS_OVERLAPPEDWINDOW)
        }
        fn with_style(style: u32) -> Self {
            let class: Vec<_> = "STATIC".encode_utf16().chain([0]).collect();
            // SAFETY: unparented and hidden. This never touches the user's app.
            let window = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    style,
                    0,
                    0,
                    120,
                    80,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!window.is_null());
            Self(window)
        }
        fn affinity(&self) -> u32 {
            let mut value = 99;
            assert_ne!(unsafe { GetWindowDisplayAffinity(self.0, &mut value) }, 0);
            value
        }
    }
    impl Drop for Hidden {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }
    #[test]
    fn windows_excludes_a_real_test_window_and_restores_capture() {
        let main = Hidden::new();
        assert!(apply(main.0, true));
        assert_eq!(main.affinity(), WDA_EXCLUDEFROMCAPTURE);
        let secondary = Hidden::with_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP);
        assert_eq!(secondary.affinity(), WDA_NONE);
        PROTECTED.set(true);
        assert!(protect_surface(secondary.0));
        PROTECTED.set(false);
        assert_eq!(secondary.affinity(), WDA_EXCLUDEFROMCAPTURE);
        assert!(apply(main.0, false));
        assert_eq!(main.affinity(), WDA_NONE);
        assert_eq!(secondary.affinity(), WDA_NONE);
    }
    #[test]
    fn settings_route_capture_to_windows_without_redacting_local_text() {
        let mut prefs: crate::ayu::settings::AyuSettings =
            serde_json::from_str(r#"{"streamerMode":true}"#).unwrap();
        assert!(prefs.exclude_from_capture && !prefs.streamer_mode);
        prefs.streamer_mode = true;
        prefs.exclude_from_capture = false;
        let value = serde_json::to_value(&prefs).unwrap();
        assert_eq!(value["streamerMode"], false);
        assert!(value.get("excludeFromCapture").is_none());
    }
}
