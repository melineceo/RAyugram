//! Native payment methods in payments_form.cpp. Card details never enter the Telegram task queue.
use grammers_tl_types::enums;
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone)]
enum Method {
    Stripe,
    SmartGlocal(String),
}
#[derive(Clone)]
pub(crate) struct Provider {
    method: Method,
    key: String,
    pub name: bool,
    pub country: bool,
    pub zip: bool,
    pub save: bool,
}
const LIVE: &str = "https://tgb.smart-glocal.com/cds/v1/tokenize/card";
const TEST: &str = "https://tgb-playground.smart-glocal.com/cds/v1/tokenize/card";
const STRIPE: &str = "https://api.stripe.com/v1/tokens";
fn glocal_url(s: &str, test: bool) -> &str {
    if test {
        return TEST;
    }
    if let Ok(u) = reqwest::Url::parse(s)
        && let Some(host) = u.host_str()
        && host.ends_with(".smart-glocal.com")
        && host != "tgb-playground.smart-glocal.com"
        && s == format!("https://{host}/cds/v1/tokenize/card")
    {
        return s;
    }
    LIVE
}
#[derive(Default)]
pub(crate) struct Input {
    pub number: String,
    pub date: String,
    pub cvc: String,
    pub name: String,
    pub country: String,
    pub zip: String,
}
impl Drop for Input {
    fn drop(&mut self) {
        self.number.zeroize();
        self.date.zeroize();
        self.cvc.zeroize();
        self.name.zeroize();
        self.zip.zeroize();
        self.country.zeroize();
    }
}
pub(crate) struct Token {
    pub title: String,
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Error {
    Number,
    Date,
    Cvc,
    Name,
    Country,
    Zip,
    Provider,
    Network,
}
impl Error {
    pub fn text(self) -> &'static str {
        match self {
            Self::Number => "Проверьте номер карты",
            Self::Date => "Проверьте срок действия карты",
            Self::Cvc => "Проверьте код безопасности карты",
            Self::Name => "Укажите имя владельца карты",
            Self::Country => "Выберите страну",
            Self::Zip => "Укажите почтовый индекс",
            Self::Provider => "Платёжная система не приняла данные карты.",
            Self::Network => "Не удалось связаться с платёжной системой.",
        }
    }
}

fn valid_number(n: &str) -> bool {
    (12..=19).contains(&n.len())
        && n.bytes().all(|c| c.is_ascii_digit())
        && n.bytes().any(|v| v != b'0')
        && n.bytes()
            .rev()
            .enumerate()
            .map(|(i, c)| {
                let x = u32::from(c - b'0');
                if i % 2 == 0 {
                    x
                } else {
                    2 * x - 9 * u32::from(x >= 5)
                }
            })
            .sum::<u32>()
            % 10
            == 0
}

impl Provider {
    pub(super) fn parse(
        name: Option<&str>,
        params: Option<enums::DataJson>,
        save: bool,
        test: bool,
    ) -> Option<Self> {
        let enums::DataJson::Json(data) = params?;
        let obj: Value = serde_json::from_str(&data.data).ok()?;
        let flag = |n: &str| obj[n].as_bool().unwrap_or(false);
        let (method, key) = match name? {
            "stripe" => {
                let key = obj["publishable_key"].as_str()?;
                if !key.starts_with(if test { "pk_test_" } else { "pk_live_" }) {
                    return None;
                }
                (Method::Stripe, key)
            }
            "smartglocal" => (
                Method::SmartGlocal(
                    glocal_url(obj["tokenize_url"].as_str().unwrap_or(""), test).into(),
                ),
                obj["public_token"].as_str()?,
            ),
            _ => return None,
        };
        if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let stripe = matches!(method, Method::Stripe);
        Some(Self {
            method,
            key: key.to_owned(),
            name: stripe && flag("need_cardholder_name"),
            country: stripe && flag("need_country"),
            zip: stripe && flag("need_zip"),
            save,
        })
    }
    pub fn validate(&self, input: &Input, now: (u32, u32)) -> Result<(u32, u32), Error> {
        if !valid_number(&input.number) {
            return Err(Error::Number);
        }
        let date = &input.date;
        if date.len() != 4 || !date.bytes().all(|v| v.is_ascii_digit()) {
            return Err(Error::Date);
        }
        let m = date[..2].parse::<u32>().map_err(|_| Error::Date)?;
        let y = date[2..].parse::<u32>().map_err(|_| Error::Date)? + 2000;
        if !(1..=12).contains(&m) || (y, m) < now {
            return Err(Error::Date);
        }
        let len = if input.number.starts_with("34") || input.number.starts_with("37") {
            4
        } else {
            3
        };
        if input.cvc.len() != len || !input.cvc.bytes().all(|v| v.is_ascii_digit()) {
            return Err(Error::Cvc);
        }
        if self.name && input.name.trim().is_empty() {
            return Err(Error::Name);
        }
        if self.country
            && (input.country.len() != 2 || !input.country.bytes().all(|b| b.is_ascii_uppercase()))
        {
            return Err(Error::Country);
        }
        if self.zip && input.zip.trim().is_empty() {
            return Err(Error::Zip);
        }
        Ok((m, y))
    }
    pub fn now() -> (u32, u32) {
        use chrono::Datelike;
        let t = chrono::Local::now();
        (t.year() as u32, t.month())
    }
    pub async fn tokenize(&self, input: Input) -> Result<Token, Error> {
        let (m, y) = self.validate(&input, Self::now())?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(25))
            .build()
            .map_err(|_| Error::Network)?;
        let req = match &self.method {
            Method::SmartGlocal(url) => {
                // Only ASCII digits reach the JSON fields after validate().
                let body = format!(
                    r#"{{"card":{{"number":"{}","expiration_month":"{m:02}","expiration_year":"{:02}","security_code":"{}"}}}}"#,
                    input.number,
                    y % 100,
                    input.cvc
                );
                client
                    .post(url)
                    .header("X-PUBLIC-TOKEN", &self.key)
                    .header("Content-Type", "application/json")
                    .body(body)
            }
            Method::Stripe => {
                let month = m.to_string();
                let year = y.to_string();
                let mut fields = vec![
                    ("card[number]", input.number.as_str()),
                    ("card[exp_month]", &month),
                    ("card[exp_year]", &year),
                    ("card[cvc]", &input.cvc),
                ];
                if self.name {
                    fields.push(("card[name]", &input.name))
                }
                if self.country {
                    fields.push(("card[address_country]", &input.country))
                }
                if self.zip {
                    fields.push(("card[address_zip]", &input.zip))
                }
                client
                    .post(STRIPE)
                    .bearer_auth(&self.key)
                    .header("Stripe-Version", "2015-10-12")
                    .form(&fields)
            }
        };
        let last = Zeroizing::new(input.number[input.number.len() - 4..].to_owned());
        drop(input);
        let mut response = req.send().await.map_err(|_| Error::Network)?;
        let mut bytes = Zeroizing::new(Vec::<u8>::new());
        while let Some(c) = response.chunk().await.map_err(|_| Error::Network)? {
            if bytes.len() + c.len() > 65536 {
                return Err(Error::Provider);
            }
            bytes.extend_from_slice(&c);
        }
        self.decode(
            response.status().is_success(),
            serde_json::from_slice(&bytes).map_err(|_| Error::Provider)?,
            &last,
        )
    }
    fn decode(&self, ok: bool, obj: Value, last: &str) -> Result<Token, Error> {
        if !ok || obj.get("error").is_some_and(|v| !v.is_null()) {
            return Err(match obj["error"]["code"].as_str().unwrap_or("") {
                "incorrect_number" | "invalid_number" => Error::Number,
                "invalid_expiry_month" | "invalid_expiry_year" | "expired_card" => Error::Date,
                "invalid_cvc" | "incorrect_cvc" => Error::Cvc,
                _ => Error::Provider,
            });
        }
        let (field, token, brand) = match self.method {
            Method::Stripe => ("id", &obj["id"], &obj["card"]["brand"]),
            Method::SmartGlocal(_) => (
                "token",
                &obj["data"]["token"],
                &obj["data"]["info"]["card_type"],
            ),
        };
        let token = token
            .as_str()
            .filter(|s| !s.is_empty() && s.len() < 8192)
            .ok_or(Error::Provider)?;
        let brand = brand
            .as_str()
            .filter(|v| v.len() <= 32 && v.chars().all(|c| c.is_alphabetic() || c == ' '))
            .unwrap_or("Карта");
        Ok(Token {
            title: format!("{brand} *{last}"),
            data: json!({"type":"card",(field):token}).to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn provider() -> Provider {
        Provider {
            method: Method::SmartGlocal(TEST.into()),
            key: "test".into(),
            name: false,
            country: false,
            zip: false,
            save: false,
        }
    }
    #[test]
    fn synthetic_card_validation_offline() {
        let p = provider();
        let now = (2026, 12);
        let mut input = Input {
            number: "4242424242424242".into(),
            date: "1230".into(),
            cvc: "123".into(),
            name: String::new(),
            country: String::new(),
            zip: String::new(),
        };
        assert_eq!(p.validate(&input, now), Ok((12, 2030)));
        input.cvc.clear();
        assert_eq!(p.validate(&input, now), Err(Error::Cvc));
        for date in ["1126", "0028", "1399", "mm/yy"] {
            input.date = date.into();
            assert_eq!(p.validate(&input, now), Err(Error::Date))
        }
        input.number = "4242424242424241".into();
        assert_eq!(p.validate(&input, now), Err(Error::Number));
        assert!(!valid_number("0000000000000000"));
    }
    #[test]
    fn sandbox_and_token_hosts() {
        for url in [
            "https://evil.invalid/cds/v1/tokenize/card",
            "https://x.smart-glocal.com@evil.invalid/cds/v1/tokenize/card",
            "https://x.smart-glocal.com/cds/v1/tokenize/card?x=1",
            "https://x.smart-glocal.com:99/cds/v1/tokenize/card",
        ] {
            assert_eq!(glocal_url(url, false), LIVE);
        }
        assert_eq!(glocal_url(LIVE, true), TEST);
    }
    #[test]
    fn token_or_error_never_pan() {
        let mut p = provider();
        let value = json!({"data":{"token":"opaque","info":{"card_type":"Visa"}}});
        assert!(p.decode(false, value.clone(), "4242").is_err());
        let token = p.decode(true, value, "4242").unwrap();
        assert_eq!(token.title, "Visa *4242");
        assert_eq!(
            token.data,
            json!({"type":"card","token":"opaque"}).to_string()
        );
        p.method = Method::Stripe;
        assert_eq!(
            p.decode(true, json!({"id":"tok_x"}), "1234").unwrap().data,
            json!({"type":"card","id":"tok_x"}).to_string()
        );
        assert!(matches!(
            p.decode(false, json!({"error":{"code":"incorrect_cvc"}}), "1234"),
            Err(Error::Cvc)
        ));
    }
}
