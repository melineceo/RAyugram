//! Mirror Platform::LaunchMaps: a registered geo handler wins. The
//! transferable link is always the HTTPS form from LocationClickHandler.
use crate::media::presentation::geo::GeoPoint;
use eframe::egui;

pub(super) fn open(ctx: &egui::Context, point: GeoPoint) {
    if !launch(point) {
        ctx.open_url(egui::OpenUrl::new_tab(point.map_url()));
    }
}

#[cfg(any(windows, test))]
fn uri(point: GeoPoint) -> String {
    format!("geo:{:.6},{:.6}", point.latitude(), point.longitude())
}

#[cfg(not(windows))]
fn launch(_: GeoPoint) -> bool {
    false
}

#[cfg(windows)]
fn launch(point: GeoPoint) -> bool {
    use windows::{
        Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            UI::{
                Shell::{
                    AL_EFFECTIVE, AT_URLPROTOCOL, ApplicationAssociationRegistration,
                    IApplicationAssociationRegistration, ShellExecuteW,
                },
                WindowsAndMessaging::SW_SHOWNORMAL,
            },
        },
        core::{HSTRING, PCWSTR, w},
    };
    // On a UI thread without a usable COM apartment the regular web URL is
    // still available. Do not change the caller's COM initialization.
    unsafe {
        let Ok(registry): windows::core::Result<IApplicationAssociationRegistration> =
            CoCreateInstance(
                &ApplicationAssociationRegistration,
                None,
                CLSCTX_INPROC_SERVER,
            )
        else {
            return false;
        };
        let Ok(handler) = registry.QueryCurrentDefault(w!("geo"), AT_URLPROTOCOL, AL_EFFECTIVE)
        else {
            return false;
        };
        if handler.is_null() {
            return false;
        }
        let name = handler.to_string().unwrap_or_default();
        CoTaskMemFree(Some(handler.0.cast()));
        if name.is_empty() || name.eq_ignore_ascii_case("geo") {
            return false;
        }
        // Only the validated numeric coordinates can reach the OS.
        let target = HSTRING::from(uri(point));
        (ShellExecuteW(
            None,
            w!("open"),
            &target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize)
            > 32
    }
}

#[test]
fn handler_and_copy_url_use_the_same_coordinates_and_no_access_hash() {
    let p = GeoPoint::new(12.1234567, -1., 123456789).unwrap();
    assert_eq!(uri(p), "geo:12.123457,-1.000000");
    assert_eq!(
        p.map_url(),
        "https://maps.google.com/maps?q=12.123457,-1.000000&ll=12.123457,-1.000000&z=16"
    );
}
