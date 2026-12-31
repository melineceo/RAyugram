//! Query availability on a worker. A successful Hello challenge only applies
//! to the current in-memory lock and never derives or stores a passcode.
use eframe::egui;
use std::time::{Duration,Instant};
use tokio::sync::oneshot;

#[cfg(windows)]
pub(super) fn last_input(now: Instant) -> Option<Instant> {
    use windows_sys::Win32::{System::SystemInformation::GetTickCount64,
        UI::Input::KeyboardAndMouse::{LASTINPUTINFO, GetLastInputInfo}};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: initialized structure of the Windows ABI size. No input content
    // is captured. The timestamp is in the low 32 bits of the boot clock.
    unsafe {
        if GetLastInputInfo(&mut info)==0{return None;}
        let idle=(GetTickCount64() as u32).wrapping_sub(info.dwTime);
        now.checked_sub(Duration::from_millis(idle as u64))
    }
}

#[cfg(windows)]
fn check(hwnd: Option<usize>) -> windows::core::Result<bool> {
    use windows::{
        Win32::{Foundation::HWND,System::WinRT::{IUserConsentVerifierInterop,RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED}},
        Security::Credentials::UI::{UserConsentVerifier,UserConsentVerificationResult as Answer,UserConsentVerifierAvailability as Status},
        core::{factory,HSTRING},
    };
    // SAFETY: the dedicated worker has no pre-existing COM apartment.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)?; }
    struct Apartment;
    impl Drop for Apartment {fn drop(&mut self){unsafe{RoUninitialize();}}}
    let _apartment=Apartment;
    if UserConsentVerifier::CheckAvailabilityAsync()?.join()?!=Status::Available{return Ok(false)}
    let Some(handle)=hwnd.filter(|v| *v!=0) else {return Ok(hwnd.is_none())};
    let verifier=factory::<UserConsentVerifier,IUserConsentVerifierInterop>()?;
    let message=HSTRING::from(crate::telegram::settings_security::labels::tr("lng_passcode_winhello_unlock","Разблокируйте Telegram с помощью Windows Hello."));
    // SAFETY: this is the HWND provided by eframe for the root viewport.
    let result:windows_future::IAsyncOperation<Answer>=unsafe{
        verifier.RequestVerificationForWindowAsync(HWND(handle as *mut _),&message)?
    };
    Ok(result.join()?==Answer::Verified)
}

pub(super) fn request(ctx:&egui::Context,window:Option<usize>)->oneshot::Receiver<bool>{
    let (tx,rx)=oneshot::channel();
    #[cfg(windows)] {
        let ctx=ctx.clone();
        let _=std::thread::Builder::new().name("rayugram-verifier".into()).spawn(move ||{
            let _=tx.send(check(window).unwrap_or(false));
            ctx.request_repaint();
        });
    }
    #[cfg(not(windows))] {let _=(ctx,window,tx.send(false));}
    rx
}
