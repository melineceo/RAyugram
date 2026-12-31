use super::{
    Access, Client, Limits, PeerRef, Reply, Result, SCALE, Status, Unit, access, config, e, ensure,
    f, status,
};
use crate::telegram::{settings_security, store_settings::checkout_url};
use grammers_mtsender::InvocationError;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payout {
    Stars(i64),
    Ton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    NoPassword,
    Later,
}

// Not Clone or Debug: neither the password nor the proof belongs in an event.
pub enum Withdrawal {
    Check(Payout),
    Confirm(Payout, Zeroizing<String>),
}

impl Payout {
    pub fn unit(self) -> Unit {
        match self {
            Self::Ton => Unit::Ton,
            Self::Stars(_) => Unit::Stars,
        }
    }
    fn args(
        self,
        peer: e::InputPeer,
        password: e::InputCheckPasswordSrp,
    ) -> f::payments::GetStarsRevenueWithdrawalUrl {
        f::payments::GetStarsRevenueWithdrawalUrl {
            peer,
            password,
            ton: self == Self::Ton,
            amount: match self {
                Self::Stars(n) => Some(n),
                Self::Ton => None,
            },
        }
    }
    fn validate(self, rights: Access, balance: Status, limits: Limits, now: i64) -> Result<()> {
        let unit = self.unit();
        ensure!(
            rights.owner && rights.permits(unit),
            "Нет прав на вывод средств"
        );
        ensure!(
            balance.unit == unit && balance.available > 0,
            "Баланс изменился"
        );
        match self {
            Self::Ton => ensure!(limits.ton, "Вывод временно недоступен"),
            Self::Stars(n) => {
                ensure!(
                    balance.enabled && balance.next.is_none_or(|time| i64::from(time) <= now),
                    "Вывод временно недоступен"
                );
                ensure!(
                    n > 0
                        && n >= limits.minimum
                        && n <= limits.maximum
                        && i128::from(n) * SCALE <= balance.available,
                    "Проверьте количество звёзд и доступный баланс"
                );
            }
        }
        Ok(())
    }
}

fn blocked(code: &str) -> Option<Unavailable> {
    if code == "PASSWORD_MISSING" {
        Some(Unavailable::NoPassword)
    } else if code.starts_with("PASSWORD_TOO_FRESH") || code.starts_with("SESSION_TOO_FRESH") {
        Some(Unavailable::Later)
    } else {
        None
    }
}

pub(super) async fn run(client: &Client, peer: PeerRef, request: Withdrawal) -> Result<Reply> {
    let (payout, secret) = match request {
        Withdrawal::Check(payout) => (payout, None),
        Withdrawal::Confirm(payout, secret) => (payout, Some(secret)),
    };
    let (rights, limits, balance) = tokio::join!(
        access(client, peer),
        config(client),
        status(client, peer, payout.unit(), false)
    );
    ensure!(
        !limits.is_empty(),
        "Не удалось получить ограничения на вывод"
    );
    payout.validate(
        rights?,
        balance?,
        Limits::read(&limits),
        crate::telegram::clock::server_time(),
    )?;
    let check = secret.is_none();
    let password = if let Some(secret) = secret {
        settings_security::cloud::withdrawal_proof(client, secret)
            .await
            .map_err(anyhow::Error::msg)?
    } else {
        e::InputCheckPasswordSrp::InputCheckPasswordEmpty
    };
    let result = client.invoke(&payout.args(peer.into(), password)).await;
    match result {
        Ok(e::payments::StarsRevenueWithdrawalUrl::Url(result)) => {
            ensure!(!check, "Не удалось подтвердить запрос");
            let url = checkout_url(&result.url)
                .ok_or_else(|| anyhow::anyhow!("Некорректная ссылка для вывода"))?;
            Ok(Reply::Redirect(url))
        }
        Err(InvocationError::Rpc(err)) => {
            if let Some(reason) = blocked(&err.name) {
                return Ok(Reply::Unavailable(reason));
            }
            match err.name.as_str() {
                "PASSWORD_HASH_INVALID"
                | "SRP_ID_INVALID"
                | "SRP_PASSWORD_CHANGED"
                | "PASSWORD_REQUIRED"
                | "SESSION_PASSWORD_NEEDED"
                    if check =>
                {
                    let e::account::Password::Password(data) =
                        client.invoke(&f::account::GetPassword {}).await?;
                    if !data.has_password {
                        return Ok(Reply::Unavailable(Unavailable::NoPassword));
                    }
                    Ok(Reply::Password(data.hint))
                }
                "PASSWORD_HASH_INVALID" => anyhow::bail!("Неверный пароль"),
                "SRP_ID_INVALID" | "SRP_PASSWORD_CHANGED" => anyhow::bail!("Повторите ввод пароля"),
                "STARS_BALANCE_TOO_LOW" => anyhow::bail!("Недостаточно звёзд"),
                "FLOOD_WAIT" => anyhow::bail!("Слишком много попыток. Повторите позже."),
                _ => anyhow::bail!("{}", err.name),
            }
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn payout_uses_exact_units_and_fresh_limits() {
        let owner = Access {
            owner: true,
            stars: true,
            ton: true,
            ..Default::default()
        };
        let available = Status {
            unit: Unit::Stars,
            available: 1001 * SCALE - 1,
            current: 2000 * SCALE,
            overall: 3000 * SCALE,
            enabled: true,
            next: Some(10),
        };
        let limits = Limits {
            minimum: 1000,
            maximum: 5000,
            ton: true,
        };
        let all = Payout::Stars(1000);
        assert!(all.validate(owner, available, limits, 10).is_ok());
        for n in [-1, 0, 999, 1001, i64::MAX] {
            assert!(
                Payout::Stars(n)
                    .validate(owner, available, limits, 10)
                    .is_err()
            )
        }
        assert!(
            all.validate(
                Access {
                    owner: false,
                    ..owner
                },
                available,
                limits,
                10
            )
            .is_err()
        );
        assert!(all.validate(owner, available, limits, 9).is_err());
        assert!(
            all.validate(
                owner,
                Status {
                    enabled: false,
                    ..available
                },
                limits,
                10
            )
            .is_err()
        );
        assert!(
            all.validate(
                owner,
                available,
                Limits {
                    maximum: 500,
                    ..limits
                },
                10
            )
            .is_err()
        );
        assert!(Payout::Ton.validate(owner, available, limits, 10).is_err());
        let ton = Status {
            unit: Unit::Ton,
            ..available
        };
        assert!(
            Payout::Ton
                .validate(
                    owner,
                    ton,
                    Limits {
                        ton: false,
                        ..limits
                    },
                    10
                )
                .is_err()
        );
        assert!(Payout::Ton.validate(owner, ton, limits, 10).is_ok());
    }

    #[test]
    fn preflight_does_not_contain_a_password_or_a_ton_amount() {
        let request = |p: Payout| {
            p.args(
                e::InputPeer::PeerSelf,
                e::InputCheckPasswordSrp::InputCheckPasswordEmpty,
            )
        };
        let ton = request(Payout::Ton);
        assert!(ton.ton && ton.amount.is_none());
        let stars = request(Payout::Stars(1200));
        assert!(!stars.ton && stars.amount == Some(1200));
        assert!(matches!(
            stars.password,
            e::InputCheckPasswordSrp::InputCheckPasswordEmpty
        ));
        assert_eq!(blocked("PASSWORD_MISSING"), Some(Unavailable::NoPassword));
        for code in ["PASSWORD_TOO_FRESH", "SESSION_TOO_FRESH_550"] {
            assert_eq!(blocked(code), Some(Unavailable::Later))
        }
        assert_eq!(blocked("PASSWORD_HASH_INVALID"), None);
    }
}
