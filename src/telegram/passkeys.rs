//! Telegram-issued WebAuthn requests only. Neither message URLs, Mini Apps nor
//! a local configuration file can supply a challenge, origin or relying party.
use super::{AuthFlow, Event, EventSender, Mutex, Session, SqliteSession, TaskOutput};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions as f, types as t};
use serde::Deserialize;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

pub(crate) fn supported() -> bool {
    #[cfg(windows)]
    {
        windows::supported()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub(super) async fn enabled(client: &Client) -> bool {
    if !supported() {
        return false;
    }
    let Ok(e::help::AppConfig::Config(config)) =
        client.invoke(&f::help::GetAppConfig { hash: 0 }).await
    else {
        return false;
    };
    let e::Jsonvalue::JsonObject(config) = config.config else {
        return false;
    };
    config
        .value
        .into_iter()
        .any(|e::JsonobjectValue::JsonObjectValue(pair)| {
            pair.key == "settings_display_passkeys"
                && matches!(pair.value,e::Jsonvalue::JsonBool(v) if v.value)
        })
}

const FAILURE: &str = "Не удалось войти с помощью ключа доступа.";
const BAD_OPTIONS: &str = "Telegram вернул неверные параметры ключа доступа.";
const BAD_HANDLE: &str = "PASSKEY_HANDLE_INVALID";
const UNAVAILABLE: &str = "Вход с ключом доступа недоступен.";
const REGISTRATION_ERROR: &str = "Не удалось добавить ключ доступа.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options<T> {
    public_key: T,
}

#[derive(Deserialize)]
struct Descriptor {
    #[serde(rename = "type")]
    kind: String,
    id: String,
}

#[derive(Deserialize, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Verification {
    Required,
    #[default]
    Preferred,
    Discouraged,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Get {
    rp_id: String,
    challenge: String,
    timeout: Option<u32>,
    #[serde(default)]
    user_verification: Verification,
    #[serde(default)]
    allow_credentials: Vec<Descriptor>,
}

#[derive(Deserialize)]
struct RelyingParty {
    id: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    id: String,
    name: String,
    display_name: String,
}
#[derive(Deserialize)]
struct Algorithm {
    #[serde(rename = "type")]
    kind: String,
    alg: i32,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Selection {
    #[serde(default)]
    user_verification: Verification,
    #[serde(default)]
    require_resident_key: bool,
    resident_key: Option<String>,
    authenticator_attachment: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create {
    rp: RelyingParty,
    user: User,
    challenge: String,
    timeout: Option<u32>,
    pub_key_cred_params: Vec<Algorithm>,
    #[serde(default)]
    exclude_credentials: Vec<Descriptor>,
    #[serde(default)]
    authenticator_selection: Selection,
}

#[derive(Clone)]
struct Challenge {
    rp: String,
    timeout: u32,
    verification: Verification,
    credentials: Vec<Vec<u8>>,
    client_data: String,
}

struct Registration {
    challenge: Challenge,
    user_id: Vec<u8>,
    name: String,
    display: String,
    rp_name: String,
    algorithms: Vec<i32>,
    resident: bool,
    attachment: Option<String>,
}

fn decode(value: &str) -> Option<Vec<u8>> {
    if value.is_empty() || value.len() > 2048 {
        return None;
    }
    [URL_SAFE_NO_PAD, URL_SAFE, STANDARD, STANDARD_NO_PAD]
        .iter()
        .find_map(|engine| engine.decode(value).ok())
        .filter(|v| !v.is_empty())
}

impl Challenge {
    fn from_request(
        rp: String,
        challenge: &str,
        timeout: Option<u32>,
        verification: Verification,
        ids: Vec<Descriptor>,
        create: bool,
    ) -> Option<Self> {
        // This integration speaks only to Telegram's RP through native Windows
        // WebAuthn. Never accept alternate domains or sign arbitrary client JSON.
        if rp != "telegram.org" || ids.len() > 128 {
            return None;
        }
        let bytes = decode(challenge)?;
        if bytes.len() < 16 {
            return None;
        }
        let timeout = timeout.unwrap_or(60_000).min(300_000);
        if timeout == 0 {
            return None;
        }
        let credentials = ids
            .iter()
            .map(|id| {
                if id.kind != "public-key" {
                    return None;
                }
                decode(&id.id)
            })
            .collect::<Option<Vec<_>>>()?;
        let client_data = serde_json::json!({
            "type": if create {"webauthn.create"} else {"webauthn.get"},
            "challenge": URL_SAFE_NO_PAD.encode(bytes),
            "origin": format!("https://{rp}"),
            "crossOrigin": false,
        })
        .to_string();
        Some(Self {
            rp,
            timeout,
            verification,
            credentials,
            client_data,
        })
    }

    fn login(json: &str) -> Option<Self> {
        let data = serde_json::from_str::<Options<Get>>(json).ok()?.public_key;
        Self::from_request(
            data.rp_id,
            &data.challenge,
            data.timeout,
            data.user_verification,
            data.allow_credentials,
            false,
        )
    }
}

impl Registration {
    fn parse(json: &str) -> Option<Self> {
        let data = serde_json::from_str::<Options<Create>>(json)
            .ok()?
            .public_key;
        let user_id = decode(&data.user.id)?;
        if user_id.len() > 64
            || [&data.user.name, &data.user.display_name, &data.rp.name]
                .iter()
                .any(|v| v.is_empty() || v.contains('\0'))
        {
            return None;
        }
        let algorithms: Vec<_> = data
            .pub_key_cred_params
            .into_iter()
            .filter(|p| p.kind == "public-key")
            .map(|p| p.alg)
            .collect();
        if algorithms.is_empty() || algorithms.len() > 64 {
            return None;
        }
        let selection = data.authenticator_selection;
        let challenge = Challenge::from_request(
            data.rp.id,
            &data.challenge,
            data.timeout,
            selection.user_verification,
            data.exclude_credentials,
            true,
        )?;
        Some(Self {
            challenge,
            user_id,
            name: data.user.name,
            display: data.user.display_name,
            rp_name: data.rp.name,
            algorithms,
            resident: selection.require_resident_key
                || selection.resident_key.as_deref() == Some("required"),
            attachment: selection.authenticator_attachment,
        })
    }
}

struct Assertion {
    id: Vec<u8>,
    signature: Vec<u8>,
    authenticator_data: Vec<u8>,
    user_handle: Vec<u8>,
}
struct Attestation {
    id: Vec<u8>,
    data: Vec<u8>,
}

fn credential(id: String, response: e::InputPasskeyResponse) -> e::InputPasskeyCredential {
    t::InputPasskeyCredentialPublicKey {
        id: id.clone(),
        raw_id: id,
        response,
    }
    .into()
}

fn finish_request(
    challenge: Challenge,
    assertion: Assertion,
    init_dc: i32,
    key_id: i64,
) -> Result<(i32, f::auth::FinishPasskeyLogin), String> {
    let user_handle = String::from_utf8(assertion.user_handle).map_err(|_| BAD_HANDLE)?;
    let (dc, user) = user_handle.split_once(':').ok_or(BAD_HANDLE)?;
    if user.parse::<i64>().ok().is_none_or(|v| v <= 0) {
        return Err(BAD_HANDLE.into());
    }
    let target = dc
        .parse::<i32>()
        .ok()
        .filter(|v| (1..10000).contains(v))
        .ok_or(BAD_HANDLE)?;
    if assertion.id.is_empty()
        || assertion.signature.is_empty()
        || assertion.authenticator_data.is_empty()
        || (!challenge.credentials.is_empty() && !challenge.credentials.contains(&assertion.id))
    {
        return Err(FAILURE.into());
    }
    let response = t::InputPasskeyResponseLogin {
        client_data: t::DataJson {
            data: challenge.client_data,
        }
        .into(),
        authenticator_data: assertion.authenticator_data,
        signature: assertion.signature,
        user_handle,
    };
    Ok((
        target,
        f::auth::FinishPasskeyLogin {
            credential: credential(URL_SAFE_NO_PAD.encode(assertion.id), response.into()),
            from_dc_id: Some(init_dc),
            from_auth_key_id: Some(key_id),
        },
    ))
}

pub(super) struct Pending {
    issued: Instant,
    dc: i32,
    challenge: Challenge,
}

impl Pending {
    fn valid(&self, dc: i32, now: Instant) -> bool {
        dc == self.dc
            && now.duration_since(self.issued)
                < Duration::from_millis(self.challenge.timeout.into())
    }
}

async fn options(client: &Client, flow: &Mutex<AuthFlow>, dc: i32) -> Result<Challenge, String> {
    let init = {
        let flow = flow.lock().await;
        if let Some(cached) = flow
            .passkey
            .as_ref()
            .filter(|p| p.valid(dc, Instant::now()))
        {
            return Ok(cached.challenge.clone());
        }
        f::auth::InitPasskeyLogin {
            api_id: flow.api_id,
            api_hash: flow.api_hash.clone(),
        }
    };
    let issued = Instant::now();
    let e::auth::PasskeyLoginOptions::Options(data) = client
        .invoke_in_dc(dc, &init)
        .await
        .map_err(|err| super::rpc_error(&err))?;
    let e::DataJson::Json(json) = data.options;
    let challenge = Challenge::login(&json.data).ok_or(BAD_OPTIONS)?;
    flow.lock().await.passkey = Some(Pending {
        dc,
        issued,
        challenge: challenge.clone(),
    });
    Ok(challenge)
}

pub(super) struct Login {
    pub client: Client,
    pub session: Arc<SqliteSession>,
    pub flow: Arc<Mutex<AuthFlow>>,
    pub active: Arc<AtomicU64>,
    pub generation: u64,
    pub parent: isize,
    pub events: EventSender,
}

impl Login {
    pub async fn run(self) -> TaskOutput {
        match self.attempt().await {
            Ok(Some(output)) => output,
            result => {
                if self.active.load(Ordering::SeqCst) == self.generation {
                    self.events.send(Event::PasskeyDismissed {
                        generation: self.generation,
                        error: result.err(),
                    });
                }
                TaskOutput::None
            }
        }
    }

    async fn attempt(&self) -> Result<Option<TaskOutput>, String> {
        let current = || self.active.load(Ordering::SeqCst) == self.generation;
        if !current() || !supported() || self.parent == 0 {
            return Err(UNAVAILABLE.into());
        }
        let dc = self.session.home_dc_id().map_err(|_| FAILURE)?;
        let challenge = options(&self.client, &self.flow, dc).await?;
        if !current() {
            return Ok(None);
        }
        #[cfg(windows)]
        let assertion = windows::get(self.parent, challenge.clone()).await?;
        #[cfg(not(windows))]
        let assertion: Option<Assertion> = None;
        let Some(assertion) = assertion.filter(|_| current()) else {
            return Ok(None);
        };
        if !self
            .flow
            .lock()
            .await
            .passkey
            .take()
            .is_some_and(|p| p.valid(dc, Instant::now()))
        {
            return Err("Время ожидания входа истекло.".into());
        }
        let key = self
            .session
            .dc_option(dc)
            .ok()
            .flatten()
            .and_then(|opt| opt.auth_key)
            .ok_or(FAILURE)?;
        let key_id = i64::from_le_bytes(grammers_crypto::AuthKey::from_bytes(key).key_id());
        let (target, request) = finish_request(challenge, assertion, dc, key_id)?;
        if self.session.dc_option(target).ok().flatten().is_none() {
            return Err(BAD_HANDLE.into());
        }
        if !current() {
            return Ok(None);
        }
        let result = self.client.invoke_in_dc(target, &request).await;
        if !current() {
            return Ok(None);
        }
        // Only commit the new home DC on success or when 2FA has to continue there.
        if target != dc
            && (result.is_ok() || matches!(&result,Err(err) if err.is("SESSION_PASSWORD_NEEDED")))
        {
            self.session
                .set_home_dc_id(target)
                .await
                .map_err(|_| FAILURE)?;
        }
        match result {
            Ok(auth) => {
                let account = super::complete_qr_login(&self.client, &self.session, auth)
                    .await
                    .map_err(|e| super::rpc_error(&e))?;
                Ok(Some(TaskOutput::Authenticated {
                    account,
                    generation: self.generation,
                }))
            }
            Err(error) if error.is("SESSION_PASSWORD_NEEDED") => Ok(Some(
                super::qr_login_error(
                    self.client.clone(),
                    self.active.clone(),
                    self.generation,
                    error,
                )
                .await,
            )),
            Err(err) => Err(super::rpc_error(&err)),
        }
    }
}

fn register_request(
    challenge: Challenge,
    attestation: Attestation,
) -> Result<f::account::RegisterPasskey, String> {
    if attestation.id.is_empty()
        || attestation.data.is_empty()
        || challenge.credentials.contains(&attestation.id)
    {
        return Err(REGISTRATION_ERROR.into());
    }
    let response = t::InputPasskeyResponseRegister {
        client_data: t::DataJson {
            data: challenge.client_data,
        }
        .into(),
        attestation_data: attestation.data,
    };
    Ok(f::account::RegisterPasskey {
        credential: credential(URL_SAFE.encode(attestation.id), response.into()),
    })
}

pub(super) async fn register(client: &Client, parent: isize) -> Result<Option<t::Passkey>, String> {
    if parent == 0 || !supported() {
        return Err(UNAVAILABLE.into());
    }
    let e::account::PasskeyRegistrationOptions::Options(data) = client
        .invoke(&f::account::InitPasskeyRegistration {})
        .await
        .map_err(|e| super::rpc_error(&e))?;
    let e::DataJson::Json(json) = data.options;
    let options = Registration::parse(&json.data).ok_or(BAD_OPTIONS)?;
    let challenge = options.challenge.clone();
    #[cfg(windows)]
    let result = windows::create(parent, options).await?;
    #[cfg(not(windows))]
    let result: Option<Attestation> = None;
    let Some(attestation) = result else {
        return Ok(None);
    };
    let request = register_request(challenge, attestation)?;
    let e::Passkey::Passkey(passkey) = client
        .invoke(&request)
        .await
        .map_err(|e| super::rpc_error(&e))?;
    Ok(Some(passkey))
}
