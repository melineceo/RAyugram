use grammers_client::Client;
use grammers_tl_types as tl;

pub mod websites;

pub const DEFAULT_MODEL: &str = "RAyugram Desktop";
pub const MAX_MODEL: usize = 32;

pub fn clean_model(input: &str) -> String {
    // InputField::setMaxLength counts UTF-16 code units. Don't split surrogate pairs.
    let mut used = 0;
    input
        .chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= MAX_MODEL
        })
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn device_model(custom: &str) -> String {
    let name = clean_model(custom);
    if name.is_empty() {
        DEFAULT_MODEL.into()
    } else {
        name
    }
}

pub const TTL_DAYS: [i32; 5] = [7, 30, 90, 180, 365];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Load,
    Terminate(i64),
    TerminateOthers,
    SetTtl(i32),
    SetCallsDisabled(bool),
}

#[derive(Clone, Debug)]
pub struct Devices {
    pub ttl: i32,
    pub sessions: Vec<tl::types::Authorization>,
}

impl Devices {
    pub fn count(&self) -> usize {
        self.sessions.iter().filter(|s| !s.password_pending).count()
    }

    pub fn terminable(&self, hash: i64) -> bool {
        hash != 0 && self.sessions.iter().any(|s| !s.current && s.hash == hash)
    }
}

async fn load(client: &Client) -> Result<Devices, String> {
    let tl::enums::account::Authorizations::Authorizations(a) = client
        .invoke(&tl::functions::account::GetAuthorizations {})
        .await
        .map_err(|e| super::rpc_error(&e))?;
    let mut sessions = a
        .authorizations
        .into_iter()
        .map(|a| {
            let tl::enums::Authorization::Authorization(a) = a;
            a
        })
        .collect::<Vec<_>>();
    sessions.sort_by_key(|s| {
        (
            !s.current,
            !s.password_pending,
            std::cmp::Reverse(if s.date_active == 0 {
                s.date_created
            } else {
                s.date_active
            }),
        )
    });
    Ok(Devices {
        ttl: a.authorization_ttl_days,
        sessions,
    })
}

pub async fn run(client: &Client, action: Action) -> Result<Devices, String> {
    let result = match action {
        Action::Load => return load(client).await,
        Action::Terminate(hash) => {
            if hash == 0 || !load(client).await?.terminable(hash) {
                return Err("Сеанс больше не доступен для завершения.".into());
            }
            client
                .invoke(&tl::functions::account::ResetAuthorization { hash })
                .await
        }
        Action::TerminateOthers => {
            client
                .invoke(&tl::functions::auth::ResetAuthorizations {})
                .await
        }
        Action::SetTtl(days) => {
            if !TTL_DAYS.contains(&days) {
                return Err("Недопустимый срок хранения сеанса.".into());
            }
            client
                .invoke(&tl::functions::account::SetAuthorizationTtl {
                    authorization_ttl_days: days,
                })
                .await
        }
        Action::SetCallsDisabled(disabled) => {
            return set_calls_disabled(client, disabled).await;
        }
    }
    .map_err(|e| super::rpc_error(&e))?;
    if !result {
        return Err("Telegram не подтвердил изменение.".into());
    }
    load(client).await.map_err(|error| {
        format!("Изменение выполнено. Не удалось обновить список устройств: {error}")
    })
}

async fn set_calls_disabled(client: &Client, disabled: bool) -> Result<Devices, String> {
    let mut devices = load(client).await?;
    let current = devices
        .sessions
        .iter_mut()
        .find(|session| session.current)
        .ok_or_else(|| "Telegram не вернул текущий сеанс.".to_owned())?;
    if current.call_requests_disabled != disabled {
        let changed = client
            .invoke(&tl::functions::account::ChangeAuthorizationSettings {
                confirmed: false,
                hash: 0,
                encrypted_requests_disabled: None,
                call_requests_disabled: Some(disabled),
            })
            .await
            .map_err(|error| super::rpc_error(&error))?;
        if !changed {
            return Err("Telegram не подтвердил изменение.".into());
        }
        current.call_requests_disabled = disabled;
    }
    Ok(devices)
}
