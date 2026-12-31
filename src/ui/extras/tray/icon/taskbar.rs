//! MainWindow::updateTaskbarAndIconCounters. WM_SETICON borrows the
//! handle, so keep it alive until replaced. Never destroy winit's icon.
use super::{Native, from_pixels};
use crate::ui::app_icons::TaskbarImage;
use windows::Win32::{
    Foundation::HWND as Window,
    Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchIconResource},
    System::Com::{StructuredStorage::PROPVARIANT, *},
    UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

#[derive(Default)]
pub(crate) struct TaskbarIcon {
    picture: Option<TaskbarImage>,
    big: Option<Native>,
    overlay: Option<Native>,
    side: u32,
    relaunch: Option<usize>,
}

impl TaskbarIcon {
    pub(super) fn install(&mut self, hwnd: HWND, icon: Native) {
        // SAFETY: called on the owning window thread with a live HICON.
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon.0 as isize);
        }
        self.big = Some(icon);
    }

    pub(crate) fn update(
        &mut self,
        hwnd: HWND,
        name: &str,
        count: usize,
        muted: bool,
        refresh: bool,
    ) {
        if refresh || self.side == 0 {
            self.side = unsafe { GetSystemMetrics(SM_CXICON) }.clamp(16, 128) as u32;
        }
        let picture = TaskbarImage::new(name, self.side, count, muted);
        if self.picture == Some(picture) && !refresh {
            return;
        }
        let index = picture.shell_index();
        if (refresh || self.relaunch != Some(index)) && set_relaunch(hwnd, Some(index)) {
            self.relaunch = Some(index);
        }
        let layer = picture.overlay().and_then(from_pixels);
        let use_overlay = if count == 0 && self.overlay.is_none() {
            false
        } else if (count == 0 || layer.is_some()) && set_overlay(hwnd, layer.as_ref(), count) {
            self.overlay = layer;
            true
        } else {
            false
        };
        if let Some(icon) = from_pixels(picture.logo(!use_overlay)) {
            self.install(hwnd, icon);
            self.picture = Some(picture);
        }
    }

    pub(crate) fn clear(&mut self, hwnd: HWND) {
        if self.overlay.is_some() {
            let _ = set_overlay(hwnd, None, 0);
        }
        if self.relaunch.take().is_some() {
            let _ = set_relaunch(hwnd, None);
        }
        if let Some(big) = self.big.take() {
            // Another owner may already have replaced it.
            unsafe {
                if SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) == big.0 as isize {
                    SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, 0);
                }
            }
        }
        self.overlay = None;
        self.picture = None;
    }
}

fn shell_action(f: impl FnOnce() -> windows::core::Result<()>) -> bool {
    // SAFETY: COM objects stay inside the closure. A different, already
    // initialized apartment must remain alive after we return.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = f();
        if initialized {
            CoUninitialize();
        }
        result.is_ok()
    }
}

// MainWindow::UpdateTaskbarRelaunchIcon. Use our own PE resources, so the
// shell can reuse the selection without rewriting any user shortcuts.
fn set_relaunch(hwnd: HWND, index: Option<usize>) -> bool {
    let (id, path) = if let Some(index) = index {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Some(path) = exe.to_str() else {
            return false;
        };
        (
            PROPVARIANT::from(crate::desktop::links::APP_ID),
            PROPVARIANT::from(format!("{path},{index}").as_str()),
        )
    } else {
        (PROPVARIANT::default(), PROPVARIANT::default())
    };
    // SAFETY: the tray host runs on the owning thread of this HWND.
    shell_action(|| unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(Window(hwnd))?;
        store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &path)?;
        store.SetValue(&PKEY_AppUserModel_ID, &id)?;
        store.Commit()
    })
}

fn set_overlay(hwnd: HWND, icon: Option<&Native>, count: usize) -> bool {
    use windows::Win32::UI::{
        Shell::{ITaskbarList3, TaskbarList},
        WindowsAndMessaging::HICON,
    };
    use windows::core::HSTRING;
    let description = if count == 0 {
        HSTRING::new()
    } else {
        HSTRING::from(format!("Непрочитано {count}"))
    };
    let layer = HICON(icon.map_or(std::ptr::null_mut(), |i| i.0));
    // SAFETY: both the owned window and the HICON are live for the call.
    shell_action(|| unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        list.SetOverlayIcon(Window(hwnd), layer, &description)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    #[test]
    fn large_window_icon_can_be_changed_and_detached_without_touching_small_icon() {
        struct Hidden(HWND);
        impl Drop for Hidden {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        // No taskbar button or visible window is created by this test.
        let window = Hidden(unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        });
        assert!(!window.0.is_null());
        let get = |kind| unsafe { SendMessageW(window.0, WM_GETICON, kind as usize, 0) };
        let small = get(ICON_SMALL);
        let mut cache = TaskbarIcon::default();
        let mut previous = 0;
        for name in ["default", "ayugram", "alt", "default"] {
            cache.update(window.0, name, 0, false, false);
            let current = get(ICON_BIG);
            let expected = TaskbarImage::new(name, 32, 0, false).shell_index();
            assert_eq!(cache.relaunch, Some(expected));
            assert!(shell_action(|| unsafe {
                let props: IPropertyStore = SHGetPropertyStoreForWindow(Window(window.0))?;
                let value = props.GetValue(&PKEY_AppUserModel_RelaunchIconResource)?;
                let path = windows::core::BSTR::try_from(&value)?.to_string();
                assert_eq!(
                    path,
                    format!(
                        "{},{}",
                        std::env::current_exe().unwrap().display(),
                        expected
                    )
                );
                Ok(())
            }));
            assert_ne!(current, 0);
            assert_ne!(current, previous);
            assert_eq!(current, cache.big.as_ref().unwrap().0 as isize);
            cache.update(window.0, name, 0, false, false);
            assert_eq!(get(ICON_BIG), current);
            assert_eq!(get(ICON_SMALL), small);
            previous = current;
        }
        cache.clear(window.0);
        assert_eq!(get(ICON_BIG), 0);
    }

    #[test]
    fn taskbar_count_is_independent_from_the_icon_with_a_composited_fallback() {
        for side in [32, 40, 48, 64] {
            let base = TaskbarImage::new("default", side, 0, false);
            let unread = TaskbarImage::new("default", side, 321, false);
            assert!(base.overlay().is_none());
            let layer = unread.overlay().unwrap();
            assert_eq!((layer.width(), layer.height()), (side / 2, side / 2));
            assert!(layer.pixels().iter().any(|p| p.alpha() > 0));
            assert!(base.logo(false).data() == unread.logo(false).data());
            assert!(base.logo(true).data() != unread.logo(true).data());
        }
    }
}
