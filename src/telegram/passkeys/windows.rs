//! Native, interactive WebAuthn. System32 only, with no load-time dependency
//! on webauthn.dll for older Windows installations.
use super::{
    Assertion, Attestation, Challenge, FAILURE, REGISTRATION_ERROR, Registration, UNAVAILABLE,
    Verification,
};
use std::{
    ptr::{NonNull, null_mut},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, NTE_DEVICE_NOT_FOUND, NTE_NOT_FOUND, NTE_USER_CANCELLED},
        Networking::WindowsWebServices::*,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow},
    },
    core::{GUID, HRESULT, PCWSTR, w},
};

type Get = unsafe extern "system" fn(
    HWND,
    PCWSTR,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS,
    *mut *mut WEBAUTHN_ASSERTION,
) -> HRESULT;
type Make = unsafe extern "system" fn(
    HWND,
    *const WEBAUTHN_RP_ENTITY_INFORMATION,
    *const WEBAUTHN_USER_ENTITY_INFORMATION,
    *const WEBAUTHN_COSE_CREDENTIAL_PARAMETERS,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS,
    *mut *mut WEBAUTHN_CREDENTIAL_ATTESTATION,
) -> HRESULT;
type FreeAssertion = unsafe extern "system" fn(*const WEBAUTHN_ASSERTION);
type FreeAttestation = unsafe extern "system" fn(*const WEBAUTHN_CREDENTIAL_ATTESTATION);
type NewId = unsafe extern "system" fn(*mut GUID) -> HRESULT;
type Cancel = unsafe extern "system" fn(*const GUID) -> HRESULT;
type Version = unsafe extern "system" fn() -> u32;

struct Api {
    get: Get,
    make: Make,
    free_assertion: FreeAssertion,
    free_attestation: FreeAttestation,
    new_id: NewId,
    cancel: Cancel,
    version: u32,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: load once for this process and keep the module alive as long
        // as its entry points. Signatures correspond to the Windows SDK.
        let dll =
            unsafe { LoadLibraryExW(w!("webauthn.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if dll.is_null() {
            return None;
        }
        macro_rules! resolve {
            ($name:literal,$ty:ty) => {{
                let symbol = unsafe { GetProcAddress(dll, concat!($name, "\0").as_ptr()) }?;
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(symbol) }
            }};
        }
        let version = resolve!("WebAuthNGetApiVersionNumber", Version);
        let version = unsafe { version() };
        if version == 0 {
            return None;
        }
        Some(Api {
            get: resolve!("WebAuthNAuthenticatorGetAssertion", Get),
            make: resolve!("WebAuthNAuthenticatorMakeCredential", Make),
            free_assertion: resolve!("WebAuthNFreeAssertion", FreeAssertion),
            free_attestation: resolve!("WebAuthNFreeCredentialAttestation", FreeAttestation),
            new_id: resolve!("WebAuthNGetCancellationId", NewId),
            cancel: resolve!("WebAuthNCancelCurrentOperation", Cancel),
            version,
        })
    })
    .as_ref()
}

pub(super) fn supported() -> bool {
    api().is_some()
}

struct Cancellation {
    id: GUID,
    api: &'static Api,
    active: Arc<AtomicBool>,
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        if self.active.swap(false, Ordering::AcqRel) {
            // A cancelled JoinSet future does not interrupt spawn_blocking.
            unsafe {
                (self.api.cancel)(&self.id);
            }
        }
    }
}

async fn run<T: Send + 'static>(
    parent: isize,
    operation: impl FnOnce(&Api, HWND, &mut GUID) -> Result<Option<T>, String> + Send + 'static,
) -> Result<Option<T>, String> {
    let api = api().ok_or(UNAVAILABLE)?;
    let mut id = GUID::default();
    if unsafe { (api.new_id)(&mut id) } < 0 {
        return Err(UNAVAILABLE.into());
    }
    let active = Arc::new(AtomicBool::new(true));
    let _guard = Cancellation {
        id,
        api,
        active: active.clone(),
    };
    tokio::task::spawn_blocking(move || {
        let hwnd = parent as HWND;
        let mut owner = 0;
        // Reject a closed or recycled window. Only our own login / settings
        // window may own the OS prompt.
        if hwnd.is_null()
            || unsafe { IsWindow(hwnd) } == 0
            || unsafe { GetWindowThreadProcessId(hwnd, &mut owner) } == 0
            || owner != std::process::id()
        {
            return Err(UNAVAILABLE.into());
        }
        if !active.load(Ordering::Acquire) {
            return Ok(None);
        }
        let result = operation(api, hwnd, &mut id);
        active.store(false, Ordering::Release);
        result
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn verification(v: Verification) -> u32 {
    match v {
        Verification::Required => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
        Verification::Preferred => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
        Verification::Discouraged => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
    }
}

fn outcome(status: HRESULT, message: &str) -> Result<bool, String> {
    match status {
        NTE_USER_CANCELLED | -2147023673 => Ok(false), // HRESULT_FROM_WIN32(ERROR_CANCELLED)
        NTE_NOT_FOUND => Err("На этом устройстве нет подходящего ключа доступа.".into()),
        NTE_DEVICE_NOT_FOUND => {
            Err("Ключ безопасности не найден. Подключите его и попробуйте ещё раз.".into())
        }
        hr if hr < 0 => Err(message.into()),
        _ => Ok(true),
    }
}

struct Inputs {
    rp: Vec<u16>,
    json: Vec<u8>,
    ids: Vec<Vec<u8>>,
    descriptors: Vec<WEBAUTHN_CREDENTIAL>,
}

impl Inputs {
    fn new(challenge: &Challenge) -> Self {
        let mut ids = challenge.credentials.clone();
        let descriptors = ids
            .iter_mut()
            .map(|id| WEBAUTHN_CREDENTIAL {
                dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
                cbId: id.len() as u32,
                pbId: id.as_mut_ptr(),
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            })
            .collect();
        Self {
            rp: wide(&challenge.rp),
            json: challenge.client_data.as_bytes().to_vec(),
            ids,
            descriptors,
        }
    }
    fn list(&mut self) -> WEBAUTHN_CREDENTIALS {
        debug_assert_eq!(self.descriptors.len(), self.ids.len());
        if self.descriptors.is_empty() {
            return Default::default();
        }
        WEBAUTHN_CREDENTIALS {
            cCredentials: self.descriptors.len() as u32,
            pCredentials: self.descriptors.as_mut_ptr(),
        }
    }
    fn client_data(&mut self) -> WEBAUTHN_CLIENT_DATA {
        WEBAUTHN_CLIENT_DATA {
            dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
            cbClientDataJSON: self.json.len() as u32,
            pbClientDataJSON: self.json.as_mut_ptr(),
            pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
        }
    }
}

// Returned allocations belong to the Windows WebAuthn implementation.
struct Owned<T> {
    ptr: NonNull<T>,
    free: unsafe extern "system" fn(*const T),
}
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        unsafe {
            (self.free)(self.ptr.as_ptr());
        }
    }
}

unsafe fn copy(ptr: *const u8, size: u32) -> Result<Vec<u8>, String> {
    if ptr.is_null() || size == 0 || size > 1024 * 1024 {
        return Err(super::BAD_OPTIONS.into());
    }
    // SAFETY: Windows supplies each byte count with its buffer, which is
    // owned by the live assertion / attestation until this copy completes.
    Ok(unsafe { std::slice::from_raw_parts(ptr, size as usize) }.to_vec())
}

pub(super) async fn get(parent: isize, challenge: Challenge) -> Result<Option<Assertion>, String> {
    run(parent, move |api, hwnd, cancel| {
        let mut inputs = Inputs::new(&challenge);
        let data = inputs.client_data();
        let options = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
            dwVersion: WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_3,
            pCancellationId: cancel,
            dwTimeoutMilliseconds: challenge.timeout,
            dwUserVerificationRequirement: verification(challenge.verification),
            CredentialList: inputs.list(),
            ..Default::default()
        };
        let mut ptr = null_mut();
        // SAFETY: all input buffers, strings, descriptors and the cancellation
        // ID remain alive until this synchronous system prompt returns.
        let hr = unsafe { (api.get)(hwnd, inputs.rp.as_ptr(), &data, &options, &mut ptr) };
        if !outcome(hr, FAILURE)? {
            return Ok(None);
        }
        let result = Owned {
            ptr: NonNull::new(ptr).ok_or(FAILURE)?,
            free: api.free_assertion,
        };
        unsafe {
            let a = result.ptr.as_ref();
            Ok(Some(Assertion {
                id: copy(a.Credential.pbId, a.Credential.cbId)?,
                signature: copy(a.pbSignature, a.cbSignature)?,
                authenticator_data: copy(a.pbAuthenticatorData, a.cbAuthenticatorData)?,
                user_handle: copy(a.pbUserId, a.cbUserId)?,
            }))
        }
    })
    .await
}

pub(super) async fn create(
    parent: isize,
    mut request: Registration,
) -> Result<Option<Attestation>, String> {
    run(parent, move |api, hwnd, cancel| {
        let challenge = &request.challenge;
        let mut inputs = Inputs::new(challenge);
        let data = inputs.client_data();
        let rp_name = wide(&request.rp_name);
        let name = wide(&request.name);
        let display = wide(&request.display);
        let rp = WEBAUTHN_RP_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION,
            pwszId: inputs.rp.as_ptr(),
            pwszName: rp_name.as_ptr(),
            ..Default::default()
        };
        let user = WEBAUTHN_USER_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
            pwszName: name.as_ptr(),
            pwszDisplayName: display.as_ptr(),
            cbId: request.user_id.len() as u32,
            pbId: request.user_id.as_mut_ptr(),
            ..Default::default()
        };
        let mut params = request
            .algorithms
            .iter()
            .map(|&alg| WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
                dwVersion: WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
                lAlg: alg,
            })
            .collect::<Vec<_>>();
        let algs = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
            cCredentialParameters: params.len() as u32,
            pCredentialParameters: params.as_mut_ptr(),
        };
        let attachment = match request.attachment.as_deref() {
            None => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
            Some("platform") => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
            Some("cross-platform") => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_CROSS_PLATFORM,
            _ => return Err(super::BAD_OPTIONS.into()),
        };
        let options = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS {
            dwVersion: if api.version >= WEBAUTHN_API_VERSION_3 {
                WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS_VERSION_4
            } else {
                WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS_VERSION_3
            },
            pCancellationId: cancel,
            dwTimeoutMilliseconds: challenge.timeout,
            dwUserVerificationRequirement: verification(challenge.verification),
            CredentialList: inputs.list(),
            dwAuthenticatorAttachment: attachment,
            bRequireResidentKey: i32::from(request.resident),
            bPreferResidentKey: 1,
            dwAttestationConveyancePreference: WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
            ..Default::default()
        };
        let mut ptr = null_mut();
        let hr = unsafe { (api.make)(hwnd, &rp, &user, &algs, &data, &options, &mut ptr) };
        if !outcome(hr, REGISTRATION_ERROR)? {
            return Ok(None);
        }
        let result = Owned {
            ptr: NonNull::new(ptr).ok_or(REGISTRATION_ERROR)?,
            free: api.free_attestation,
        };
        unsafe {
            let a = result.ptr.as_ref();
            Ok(Some(Attestation {
                id: copy(a.pbCredentialId, a.cbCredentialId)?,
                data: copy(a.pbAttestationObject, a.cbAttestationObject)?,
            }))
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_is_not_success_or_an_authentication_failure() {
        assert_eq!(outcome(NTE_USER_CANCELLED, FAILURE), Ok(false));
        assert_eq!(outcome(0x800704c7_u32 as i32, FAILURE), Ok(false));
        assert_eq!(outcome(0, FAILURE), Ok(true));
        assert!(outcome(-1, FAILURE).is_err());
    }
    #[tokio::test]
    async fn missing_owner_never_opens_prompt() {
        assert!(
            run::<()>(0, |_, _, _| panic!("no prompt expected"))
                .await
                .is_err()
        );
    }
}
