//! Account security. Nothing here authorizes a new session. Login email uses
//! LoginChange explicitly, never the login setup or recovery email APIs.
use grammers_client::Client;
use grammers_mtsender::InvocationError;
use grammers_tl_types::{enums as e, functions::account as f, types as t};
use zeroize::Zeroizing;

mod crypto;
pub(crate) mod labels;
pub(crate) mod cloud;

pub(crate) struct PasswordInfo {
    pub enabled: bool,
    pub recovery: bool,
    pub secure_values: bool,
    pub hint: Option<String>,
    pub reset_at: Option<i32>,
    pub unconfirmed: Option<String>,
    pub login_email: Option<String>,
}

impl From<t::account::Password> for PasswordInfo {
    fn from(password: t::account::Password) -> Self {
        Self {
            enabled: password.has_password,
            recovery: password.has_recovery,
            secure_values: password.has_secure_values,
            hint: password.hint.filter(|s| !s.is_empty()),
            reset_at: password.pending_reset_date.filter(|v| *v > 0),
            unconfirmed: password.email_unconfirmed_pattern.filter(|s| !s.is_empty()),
            login_email: password.login_email_pattern.filter(|s| !s.is_empty()),
        }
    }
}

pub(crate) enum Request {
    Cloud(cloud::Action),
    Password,
    Passkeys,
    RegisterPasskey { parent: isize },
    DeletePasskey { id: String },
    SendLoginCode(String),
    CheckLoginCode(Zeroizing<String>),
}

pub(crate) enum Value {
    Cloud(cloud::ResultStep),
    Password(PasswordInfo),
    Keys(Vec<t::Passkey>),
    KeyRegistered(Option<t::Passkey>),
    KeyDeleted(String),
    LoginCode(usize),
    LoginChanged,
}

pub(crate) type Reply = Result<Value,String>;

fn email_request(email:String)-> f::SendVerifyEmailCode {
    f::SendVerifyEmailCode { purpose:e::EmailVerifyPurpose::LoginChange,email }
}
fn verify_request(code:&str)->f::VerifyEmail {
    f::VerifyEmail {
        purpose:e::EmailVerifyPurpose::LoginChange,
        verification:e::EmailVerification::Code(t::EmailVerificationCode{code:code.into()})
    }
}
fn rpc(error:InvocationError)->String {
    let InvocationError::Rpc(err)=error else{return "Нет соединения с Telegram.".into()};
    match err.name.as_str() {
        "EMAIL_INVALID" => "Некорректный адрес электронной почты.".into(),
        "EMAIL_NOT_SETUP" => "Ошибка сервера.".into(),
        "EMAIL_NOT_ALLOWED" => "Этот адрес нельзя использовать.".into(),
        "EMAIL_VERIFY_EXPIRED"|"EMAIL_HASH_EXPIRED"|"EMAIL_CODE_EXPIRED"|"CODE_EXPIRED" => "Срок действия кода истёк.".into(),
        "EMAIL_CODE_INVALID"|"CODE_INVALID" => "Неверный код.".into(),
        "FLOOD_WAIT"|"FLOOD_PREMIUM_WAIT" => "Слишком много попыток. Пожалуйста, попробуйте позже.".into(),
        "PASSWORD_HASH_INVALID" => "Неверный пароль.".into(),
        "PASSWORD_TOO_FRESH"|"SESSION_TOO_FRESH" => "Попробуйте позже или с устройства, на котором Вы вошли раньше.".into(),
        "PASSWORD_RECOVERY_EXPIRED" => "Срок действия кода истёк.".into(),
        "PASSKEY_NOT_FOUND" => "Ключ доступа не найден.".into(),
        _ => format!("Ошибка Telegram ({})",err.name),
    }
}
pub(crate) async fn run(client:&Client,request:Request)->Reply{
    match request {
        Request::Cloud(action)=> cloud::run(client,action).await.map(Value::Cloud),
        Request::Password=>{
            let e::account::Password::Password(data)=client.invoke(&f::GetPassword{}).await.map_err(rpc)?;
            Ok(Value::Password(data.into()))
        }
        Request::Passkeys=>{
            let e::account::Passkeys::Passkeys(data)=client.invoke(&f::GetPasskeys{}).await.map_err(rpc)?;
            Ok(Value::Keys(data.passkeys.into_iter().map(|e::Passkey::Passkey(k)|k).collect()))
        }
        Request::RegisterPasskey {parent}=>super::passkeys::register(client,parent).await.map(Value::KeyRegistered),
        Request::DeletePasskey {id}=>{
            if id.is_empty() || !client.invoke(&f::DeletePasskey{id:id.clone()}).await.map_err(rpc)? {
                return Err("Не удалось удалить ключ доступа.".into());
            }
            Ok(Value::KeyDeleted(id))
        }
        Request::SendLoginCode(email)=>{
            let e::account::SentEmailCode::Code(sent)=client.invoke(&email_request(email)).await.map_err(rpc)?;
            if !(1..=32).contains(&sent.length) {return Err("Ошибка сервера.".into())}
            Ok(Value::LoginCode(sent.length as usize))
        }
        Request::CheckLoginCode(code)=>{
            match client.invoke(&verify_request(&code)).await.map_err(rpc)?{
                e::account::EmailVerified::Verified(_)=>Ok(Value::LoginChanged),
                e::account::EmailVerified::Login(_)=>Err("Ошибка сервера.".into()),
            }
        }
    }
}

#[test]
fn account_email_never_requests_a_new_login_or_a_passport_confirmation(){
    let send=email_request("local@example.invalid".into());
    assert!(matches!(send.purpose,e::EmailVerifyPurpose::LoginChange));
    let check=verify_request("013542");
    assert!(matches!(check.purpose,e::EmailVerifyPurpose::LoginChange));
    assert!(matches!(check.verification,e::EmailVerification::Code(c) if c.code=="013542"));
}
