#![allow(dead_code)]

use grammers_client::{Client, client::PasswordToken};
use grammers_mtsender::{InvocationError, SenderPoolHandle};
use grammers_session::{Session, storages::SqliteSession};
use grammers_tl_types as tl;

pub type AuthResult<T> = std::result::Result<T, InvocationError>;

pub struct SendCodeParams {
    pub phone: String,
    pub api_id: i32,
    pub api_hash: String,
}

#[derive(Clone)]
pub struct SentCodeState {
    pub phone: String,
    pub phone_code_hash: String,
    pub code_type: tl::enums::auth::SentCodeType,
    pub length: Option<i32>,
    pub next_type: Option<tl::enums::auth::CodeType>,
    pub timeout: Option<i32>,
}

impl SentCodeState {
    pub fn from_raw(phone: String, raw: tl::types::auth::SentCode) -> Self {
        let length = match &raw.r#type {
            tl::enums::auth::SentCodeType::App(data) => Some(data.length),
            tl::enums::auth::SentCodeType::Sms(data) => Some(data.length),
            tl::enums::auth::SentCodeType::Call(data) => Some(data.length),
            tl::enums::auth::SentCodeType::MissedCall(data) => Some(data.length),
            tl::enums::auth::SentCodeType::EmailCode(data) => Some(data.length),
            tl::enums::auth::SentCodeType::FragmentSms(data) => Some(data.length),
            tl::enums::auth::SentCodeType::FirebaseSms(data) => Some(data.length),
            tl::enums::auth::SentCodeType::FlashCall(_)
            | tl::enums::auth::SentCodeType::SetUpEmailRequired(_)
            | tl::enums::auth::SentCodeType::SmsWord(_)
            | tl::enums::auth::SentCodeType::SmsPhrase(_) => None,
        };
        Self {
            phone,
            phone_code_hash: raw.phone_code_hash,
            code_type: raw.r#type,
            length,
            next_type: raw.next_type,
            timeout: raw.timeout,
        }
    }

    pub fn is_email_code(&self) -> bool {
        matches!(&self.code_type, tl::enums::auth::SentCodeType::EmailCode(_))
    }

    pub fn requires_email_setup(&self) -> bool {
        matches!(
            &self.code_type,
            tl::enums::auth::SentCodeType::SetUpEmailRequired(_)
        )
    }
}

#[derive(Clone)]
pub enum SentCodeResult {
    Code(SentCodeState),
    Success(Box<tl::enums::auth::Authorization>),
    PaymentRequired(tl::types::auth::SentCodePaymentRequired),
}

impl SentCodeResult {
    fn from_raw(phone: String, raw: tl::enums::auth::SentCode) -> Self {
        match raw {
            tl::enums::auth::SentCode::Code(code) => {
                Self::Code(SentCodeState::from_raw(phone, code))
            }
            tl::enums::auth::SentCode::Success(success) => {
                Self::Success(Box::new(success.authorization))
            }
            tl::enums::auth::SentCode::PaymentRequired(payment) => Self::PaymentRequired(payment),
        }
    }
}

#[derive(Clone)]
pub enum SignInVerification {
    PhoneCode(String),
    EmailCode(String),
    Email(tl::enums::EmailVerification),
}

#[derive(Clone)]
pub struct EmailCodeState {
    pub email_pattern: String,
    pub length: i32,
}

#[derive(Clone)]
pub enum VerifyEmailResult {
    Verified {
        email: String,
    },
    Login {
        email: String,
        sent_code: Box<SentCodeResult>,
    },
}

#[derive(Clone)]
pub struct PasswordState {
    password: tl::types::account::Password,
    pub has_recovery: bool,
    pub has_secure_values: bool,
    pub hint: Option<String>,
    pub email_unconfirmed_pattern: Option<String>,
    pub pending_reset_date: Option<i32>,
    pub login_email_pattern: Option<String>,
}

impl PasswordState {
    pub fn from_raw(password: tl::types::account::Password) -> AuthResult<Self> {
        validate_password(&password)?;
        Ok(Self {
            has_recovery: password.has_recovery,
            has_secure_values: password.has_secure_values,
            hint: password.hint.clone(),
            email_unconfirmed_pattern: password.email_unconfirmed_pattern.clone(),
            pending_reset_date: password.pending_reset_date,
            login_email_pattern: password.login_email_pattern.clone(),
            password,
        })
    }

    pub fn password_token(&self) -> PasswordToken {
        PasswordToken::new(self.password.clone())
    }

    pub fn new_algo(&self) -> &tl::enums::PasswordKdfAlgo {
        &self.password.new_algo
    }

    pub fn new_secure_algo(&self) -> &tl::enums::SecurePasswordKdfAlgo {
        &self.password.new_secure_algo
    }
}

pub async fn send_code(
    client: &Client,
    pool: &SenderPoolHandle,
    session: &SqliteSession,
    params: SendCodeParams,
) -> AuthResult<SentCodeResult> {
    let request = tl::functions::auth::SendCode {
        phone_number: params.phone.clone(),
        api_id: params.api_id,
        api_hash: params.api_hash,
        settings: tl::types::CodeSettings {
            allow_flashcall: false,
            current_number: false,
            allow_app_hash: false,
            allow_missed_call: false,
            allow_firebase: false,
            unknown_number: false,
            logout_tokens: None,
            token: None,
            app_sandbox: None,
        }
        .into(),
    };
    let response = match client.invoke(&request).await {
        Ok(response) => response,
        Err(error) => {
            let Some(new_dc) = migration_dc(&error) else {
                return Err(error);
            };
            let old_dc = session.home_dc_id().map_err(session_error)?;
            if old_dc == new_dc {
                return Err(error);
            }
            pool.disconnect_from_dc(old_dc);
            pool.disconnect_from_dc(new_dc);
            session
                .set_home_dc_id(new_dc)
                .await
                .map_err(session_error)?;
            client.invoke(&request).await?
        }
    };
    Ok(SentCodeResult::from_raw(params.phone, response))
}

pub async fn resend_code(
    client: &Client,
    state: &SentCodeState,
    reason: Option<String>,
) -> AuthResult<SentCodeResult> {
    let response = client
        .invoke(&tl::functions::auth::ResendCode {
            phone_number: state.phone.clone(),
            phone_code_hash: state.phone_code_hash.clone(),
            reason,
        })
        .await?;
    Ok(SentCodeResult::from_raw(state.phone.clone(), response))
}

pub async fn cancel_code(client: &Client, state: &SentCodeState) -> AuthResult<bool> {
    client
        .invoke(&tl::functions::auth::CancelCode {
            phone_number: state.phone.clone(),
            phone_code_hash: state.phone_code_hash.clone(),
        })
        .await
}

pub async fn sign_in(
    client: &Client,
    state: &SentCodeState,
    verification: SignInVerification,
) -> AuthResult<tl::enums::auth::Authorization> {
    let (phone_code, email_verification) = match verification {
        SignInVerification::PhoneCode(code) => (Some(code), None),
        SignInVerification::EmailCode(code) => (
            None,
            Some(tl::enums::EmailVerification::Code(
                tl::types::EmailVerificationCode { code },
            )),
        ),
        SignInVerification::Email(verification) => (None, Some(verification)),
    };
    client
        .invoke(&tl::functions::auth::SignIn {
            phone_number: state.phone.clone(),
            phone_code_hash: state.phone_code_hash.clone(),
            phone_code,
            email_verification,
        })
        .await
}

pub async fn sign_up(
    client: &Client,
    state: &SentCodeState,
    first_name: String,
    last_name: String,
    terms: Option<tl::enums::help::TermsOfService>,
) -> AuthResult<tl::enums::auth::Authorization> {
    if let Some(terms) = terms {
        let tl::enums::help::TermsOfService::Service(terms) = terms;
        client
            .invoke(&tl::functions::help::AcceptTermsOfService { id: terms.id })
            .await?;
    }
    client
        .invoke(&tl::functions::auth::SignUp {
            no_joined_notifications: false,
            phone_number: state.phone.clone(),
            phone_code_hash: state.phone_code_hash.clone(),
            first_name,
            last_name,
        })
        .await
}

pub async fn send_verify_email_code(
    client: &Client,
    state: &SentCodeState,
    email: String,
) -> AuthResult<EmailCodeState> {
    let response = client
        .invoke(&tl::functions::account::SendVerifyEmailCode {
            purpose: login_email_purpose(state),
            email,
        })
        .await?;
    let tl::enums::account::SentEmailCode::Code(code) = response;
    Ok(EmailCodeState {
        email_pattern: code.email_pattern,
        length: code.length,
    })
}

pub async fn verify_email(
    client: &Client,
    state: &SentCodeState,
    verification: tl::enums::EmailVerification,
) -> AuthResult<VerifyEmailResult> {
    let response = client
        .invoke(&tl::functions::account::VerifyEmail {
            purpose: login_email_purpose(state),
            verification,
        })
        .await?;
    Ok(match response {
        tl::enums::account::EmailVerified::Verified(data) => {
            VerifyEmailResult::Verified { email: data.email }
        }
        tl::enums::account::EmailVerified::Login(data) => VerifyEmailResult::Login {
            email: data.email,
            sent_code: Box::new(SentCodeResult::from_raw(
                state.phone.clone(),
                data.sent_code,
            )),
        },
    })
}

pub async fn get_password_state(client: &Client) -> AuthResult<PasswordState> {
    let password: tl::types::account::Password = client
        .invoke(&tl::functions::account::GetPassword {})
        .await?
        .into();
    PasswordState::from_raw(password)
}

pub async fn request_password_recovery(
    client: &Client,
) -> AuthResult<tl::types::auth::PasswordRecovery> {
    let recovery = client
        .invoke(&tl::functions::auth::RequestPasswordRecovery {})
        .await?;
    Ok(recovery.into())
}

pub async fn check_recovery_password(client: &Client, code: String) -> AuthResult<bool> {
    client
        .invoke(&tl::functions::auth::CheckRecoveryPassword { code })
        .await
}

pub async fn recover_password(
    client: &Client,
    code: String,
    new_settings: Option<tl::enums::account::PasswordInputSettings>,
) -> AuthResult<tl::enums::auth::Authorization> {
    client
        .invoke(&tl::functions::auth::RecoverPassword { code, new_settings })
        .await
}

fn login_email_purpose(state: &SentCodeState) -> tl::enums::EmailVerifyPurpose {
    tl::enums::EmailVerifyPurpose::LoginSetup(tl::types::EmailVerifyPurposeLoginSetup {
        phone_number: state.phone.clone(),
        phone_code_hash: state.phone_code_hash.clone(),
    })
}

fn migration_dc(error: &InvocationError) -> Option<i32> {
    match error {
        InvocationError::Rpc(error) if error.code == 303 => {
            error.value.and_then(|dc| i32::try_from(dc).ok())
        }
        _ => None,
    }
}

fn session_error(error: impl std::error::Error + Send + Sync + 'static) -> InvocationError {
    InvocationError::Session(Box::new(error))
}

fn invalid_password(reason: &'static str) -> InvocationError {
    InvocationError::Dropped(reason)
}

fn validate_password(password: &tl::types::account::Password) -> AuthResult<()> {
    if !password.has_password {
        return Err(invalid_password(
            "Telegram returned no active cloud password",
        ));
    }
    let Some(tl::enums::PasswordKdfAlgo::Sha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow(algo)) =
        password.current_algo.as_ref()
    else {
        return Err(invalid_password(
            "Telegram returned an unsupported cloud password algorithm",
        ));
    };
    if algo.salt1.is_empty() || algo.salt2.is_empty() {
        return Err(invalid_password("Telegram returned empty SRP salts"));
    }
    if algo.p.as_slice() != SRP_PRIME_2048.as_slice() || !matches!(algo.g, 3 | 4 | 5 | 7) {
        return Err(invalid_password(
            "Telegram returned unsupported SRP prime or generator",
        ));
    }
    let Some(srp_b) = password.srp_b.as_deref() else {
        return Err(invalid_password("Telegram returned no SRP B value"));
    };
    if !valid_srp_b(srp_b) {
        return Err(invalid_password("Telegram returned an invalid SRP B value"));
    }
    if password.srp_id.is_none() {
        return Err(invalid_password("Telegram returned no SRP id"));
    }
    if password.secure_random.is_empty() || password.secure_random.len() > SRP_PRIME_2048.len() {
        return Err(invalid_password(
            "Telegram returned an invalid SRP random seed",
        ));
    }
    Ok(())
}

fn valid_srp_b(value: &[u8]) -> bool {
    let first_nonzero = value
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(value.len());
    let value = &value[first_nonzero..];
    !value.is_empty()
        && value.len() <= SRP_PRIME_2048.len()
        && (value.len() < SRP_PRIME_2048.len() || value < SRP_PRIME_2048.as_slice())
}

const SRP_PRIME_2048: [u8; 256] = [
    0xc7, 0x1c, 0xae, 0xb9, 0xc6, 0xb1, 0xc9, 0x04, 0x8e, 0x6c, 0x52, 0x2f, 0x70, 0xf1, 0x3f, 0x73,
    0x98, 0x0d, 0x40, 0x23, 0x8e, 0x3e, 0x21, 0xc1, 0x49, 0x34, 0xd0, 0x37, 0x56, 0x3d, 0x93, 0x0f,
    0x48, 0x19, 0x8a, 0x0a, 0xa7, 0xc1, 0x40, 0x58, 0x22, 0x94, 0x93, 0xd2, 0x25, 0x30, 0xf4, 0xdb,
    0xfa, 0x33, 0x6f, 0x6e, 0x0a, 0xc9, 0x25, 0x13, 0x95, 0x43, 0xae, 0xd4, 0x4c, 0xce, 0x7c, 0x37,
    0x20, 0xfd, 0x51, 0xf6, 0x94, 0x58, 0x70, 0x5a, 0xc6, 0x8c, 0xd4, 0xfe, 0x6b, 0x6b, 0x13, 0xab,
    0xdc, 0x97, 0x46, 0x51, 0x29, 0x69, 0x32, 0x84, 0x54, 0xf1, 0x8f, 0xaf, 0x8c, 0x59, 0x5f, 0x64,
    0x24, 0x77, 0xfe, 0x96, 0xbb, 0x2a, 0x94, 0x1d, 0x5b, 0xcd, 0x1d, 0x4a, 0xc8, 0xcc, 0x49, 0x88,
    0x07, 0x08, 0xfa, 0x9b, 0x37, 0x8e, 0x3c, 0x4f, 0x3a, 0x90, 0x60, 0xbe, 0xe6, 0x7c, 0xf9, 0xa4,
    0xa4, 0xa6, 0x95, 0x81, 0x10, 0x51, 0x90, 0x7e, 0x16, 0x27, 0x53, 0xb5, 0x6b, 0x0f, 0x6b, 0x41,
    0x0d, 0xba, 0x74, 0xd8, 0xa8, 0x4b, 0x2a, 0x14, 0xb3, 0x14, 0x4e, 0x0e, 0xf1, 0x28, 0x47, 0x54,
    0xfd, 0x17, 0xed, 0x95, 0x0d, 0x59, 0x65, 0xb4, 0xb9, 0xdd, 0x46, 0x58, 0x2d, 0xb1, 0x17, 0x8d,
    0x16, 0x9c, 0x6b, 0xc4, 0x65, 0xb0, 0xd6, 0xff, 0x9c, 0xa3, 0x92, 0x8f, 0xef, 0x5b, 0x9a, 0xe4,
    0xe4, 0x18, 0xfc, 0x15, 0xe8, 0x3e, 0xbe, 0xa0, 0xf8, 0x7f, 0xa9, 0xff, 0x5e, 0xed, 0x70, 0x05,
    0x0d, 0xed, 0x28, 0x49, 0xf4, 0x7b, 0xf9, 0x59, 0xd9, 0x56, 0x85, 0x0c, 0xe9, 0x29, 0x85, 0x1f,
    0x0d, 0x81, 0x15, 0xf6, 0x35, 0xb1, 0x05, 0xee, 0x2e, 0x4e, 0x15, 0xd0, 0x4b, 0x24, 0x54, 0xbf,
    0x6f, 0x4f, 0xad, 0xf0, 0x34, 0xb1, 0x04, 0x03, 0x11, 0x9c, 0xd8, 0xe3, 0xb9, 0x2f, 0xcc, 0x5b,
];
