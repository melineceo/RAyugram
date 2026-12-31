use std::{fmt, sync::Arc, time::Duration};

use super::{Client, Context, PeerRef, Quote, Reply, Result, bail, checkout_url, ensure, tl};
use tl::{enums, functions, types};

#[derive(Clone)]
pub struct StarsCheckout {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub seller: String,
    pub bot: i64,
    pub provider: String,
    pub test: bool,
    pub balance: Option<(i64, String)>,
    pub photo: Option<enums::WebDocument>,
    pub prices: Vec<(String, i64)>,
    pub currency: String,
    pub total: i64,
    pub native: Option<super::card::Provider>,
    pub methods: Vec<(String, String)>,
    pub terms: Option<String>,
    pub subscription_period: Option<i32>,
    invoice: enums::InputInvoice,
}

impl fmt::Debug for StarsCheckout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StarsCheckout").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct StarsPaymentSubmission {
    id: i64,
    invoice: enums::InputInvoice,
    credentials: Option<String>,
    save: bool,
}

impl fmt::Debug for StarsPaymentSubmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StarsPaymentSubmission")
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub enum StarsPaymentResult {
    Paid,
    Verify(String),
    Unknown,
}

impl fmt::Debug for StarsPaymentResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Paid => "Paid",
            Self::Verify(_) => "Verify",
            Self::Unknown => "Unknown",
        })
    }
}

impl StarsCheckout {
    pub fn authorize(&self, credentials: Option<String>) -> Option<StarsPaymentSubmission> {
        self.authorize_card(credentials, false)
    }
    pub fn authorize_card(
        &self,
        credentials: Option<String>,
        save: bool,
    ) -> Option<StarsPaymentSubmission> {
        if save && (!self.native.as_ref().is_some_and(|p| p.save) || credentials.is_none()) {
            return None;
        }
        match (&credentials, self.balance.as_ref()) {
            (Some(token), None) if self.currency != "XTR" && !token.is_empty() => (),
            (None, Some((available, _))) if self.currency == "XTR" && *available >= self.total => {
                ()
            }
            _ => return None,
        }
        Some(StarsPaymentSubmission {
            id: self.id,
            invoice: self.invoice.clone(),
            credentials,
            save,
        })
    }
}

pub(super) async fn load(
    client: &Client,
    quote: Quote,
    recipient: Option<PeerRef>,
    dark: bool,
) -> Result<Reply> {
    let Quote {
        stars,
        currency,
        amount,
        ..
    } = quote;
    let purpose = if let Some(recipient) = recipient {
        types::InputStorePaymentStarsGift {
            user_id: recipient.into(),
            stars,
            currency: currency.clone(),
            amount,
        }
        .into()
    } else {
        types::InputStorePaymentStarsTopup {
            stars,
            currency: currency.clone(),
            amount,
            spend_purpose_peer: None,
        }
        .into()
    };
    let invoice: enums::InputInvoice = types::InputInvoiceStars { purpose }.into();
    let enums::payments::PaymentForm::Form(form) = fetch(client, &invoice, dark).await? else {
        bail!("Telegram не вернул форму оплаты");
    };
    let checkout = card(invoice, form)?;
    ensure!(
        checkout.currency == currency && checkout.total == amount,
        "Стоимость изменилась. Выберите количество звёзд заново."
    );
    Ok(Reply::StarsPayment(Box::new(checkout)))
}

pub(super) async fn fetch(
    client: &Client,
    invoice: &enums::InputInvoice,
    dark: bool,
) -> Result<enums::payments::PaymentForm> {
    let theme = if dark {
        serde_json::json!({ "bg_color": 0x17212b, "text_color": 0xf5f5f5,
            "hint_color": 0x8499aa, "link_color": 0x6ab2f2, "button_color": 0x2b699c,
            "button_text_color": 0xffffff })
    } else {
        serde_json::json!({ "bg_color": 0xffffff, "text_color": 0x222222,
            "hint_color": 0x6d7880, "link_color": 0x168acd, "button_color": 0x40a7e3,
            "button_text_color": 0xffffff })
    };
    let request = functions::payments::GetPaymentForm {
        invoice: invoice.clone(),
        theme_params: Some(
            types::DataJson {
                data: theme.to_string(),
            }
            .into(),
        ),
    };
    let (form, _) = tokio::join!(
        client.invoke(&request),
        super::bot_payments::load_labels(client)
    );
    Ok(form?)
}

fn validate(terms: &types::Invoice) -> Result<i64> {
    ensure!(
        (!terms.recurring && terms.subscription_period.is_none())
            || (terms.currency == "XTR" && matches!(terms.subscription_period, Some(2_592_000))),
        "Этот счёт предусматривает неподдерживаемый период списания."
    );
    ensure!(
        !terms.name_requested
            && !terms.phone_requested
            && !terms.email_requested
            && !terms.shipping_address_requested
            && !terms.flexible,
        "Эта платёжная форма требует дополнительных данных",
    );
    let amount = terms
        .prices
        .iter()
        .try_fold(0i64, |a, enums::LabeledPrice::Price(p)| {
            a.checked_add(p.amount)
        })
        .context("Некорректная сумма в платёжной форме")?;
    ensure!(
        amount > 0
            && terms.currency.len() == 3
            && terms.currency.bytes().all(|b| b.is_ascii_uppercase()),
        "Некорректная сумма или валюта"
    );
    Ok(amount)
}

pub(super) fn stars(
    invoice: enums::InputInvoice,
    form: types::payments::PaymentFormStars,
) -> Result<StarsCheckout> {
    let enums::Invoice::Invoice(terms) = form.invoice;
    let total = validate(&terms)?;
    ensure!(
        terms.currency == "XTR" && form.bot_id > 0 && terms.prices.len() == 1,
        "Некорректный счёт в звёздах"
    );
    Ok(StarsCheckout {
        id: form.form_id,
        bot: form.bot_id,
        test: terms.test,
        balance: None,
        invoice,
        seller: super::bot_payments::seller(&form.users, form.bot_id),
        provider: String::new(),
        title: form.title,
        description: form.description,
        photo: form.photo,
        prices: Vec::new(),
        total,
        currency: terms.currency,
        native: None,
        methods: Vec::new(),
        subscription_period: terms.subscription_period,
        terms: terms
            .terms_url
            .as_deref()
            .map(|url| checkout_url(url).context("Ссылка на условия оплаты недоступна"))
            .transpose()?,
    })
}

pub(super) fn card(
    invoice: enums::InputInvoice,
    form: types::payments::PaymentForm,
) -> Result<StarsCheckout> {
    let enums::Invoice::Invoice(terms) = form.invoice;
    let total = validate(&terms)?;
    ensure!(
        terms.currency != "XTR" && form.bot_id > 0,
        "Некорректная платёжная форма"
    );
    let terms_url = terms
        .terms_url
        .as_deref()
        .map(|url| checkout_url(url).context("Ссылка на условия оплаты недоступна"))
        .transpose()?;
    let prices: Vec<_> = terms
        .prices
        .into_iter()
        .map(|enums::LabeledPrice::Price(price)| (price.label, price.amount))
        .collect();
    let native = super::card::Provider::parse(
        form.native_provider.as_deref(),
        form.native_params,
        form.can_save_credentials && !form.password_missing,
        terms.test,
    );
    let mut methods = Vec::new();
    if let Some(url) = checkout_url(&form.url) {
        methods.push(("Новая карта".into(), url));
    } else if native.is_some() {
        methods.push(("Новая карта".into(), String::new()));
    }
    for enums::PaymentFormMethod::Method(method) in form.additional_methods.unwrap_or_default() {
        if let Some(url) = checkout_url(&method.url)
            && !methods.iter().any(|(_, existing)| *existing == url)
        {
            methods.push((method.title, url));
        }
    }
    ensure!(!methods.is_empty(), "Telegram не предоставил способ оплаты");
    let seller = super::bot_payments::seller(&form.users, form.bot_id);
    Ok(StarsCheckout {
        bot: form.bot_id,
        test: terms.test,
        balance: None,
        id: form.form_id,
        invoice,
        title: form.title,
        description: form.description,
        seller,
        provider: super::bot_payments::seller(&form.users, form.provider_id),
        photo: form.photo,
        prices,
        currency: terms.currency,
        total,
        methods,
        native,
        terms: terms_url,
        subscription_period: None,
    })
}

pub(super) async fn artwork(client: &Client, id: i64, photo: enums::WebDocument) -> Result<Reply> {
    const MAX_BYTES: usize = 2 * 1024 * 1024;
    let decoded = tokio::time::timeout(Duration::from_secs(9), async {
        let bytes = match photo {
            enums::WebDocument::Document(photo) => {
                ensure!(
                    photo.size > 0 && photo.size as usize <= MAX_BYTES,
                    "Некорректный размер обложки"
                );
                let enums::Config::Config(config) =
                    client.invoke(&functions::help::GetConfig {}).await?;
                crate::telegram::gif_picker::web_preview(client, config.webfile_dc_id, photo)
                    .await?
            }
            enums::WebDocument::NoProxy(photo) => {
                ensure!(
                    photo.size > 0 && photo.size as usize <= MAX_BYTES,
                    "Некорректный размер обложки"
                );
                let url = checkout_url(&photo.url).context("Изображение недоступно")?;
                let http = reqwest::Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?;
                let mut result = http.get(url).send().await?.error_for_status()?;
                ensure!(result.status().is_success(), "Изображение недоступно");
                let mut bytes = Vec::new();
                while let Some(chunk) = result.chunk().await? {
                    ensure!(
                        bytes.len() + chunk.len() <= MAX_BYTES,
                        "Некорректный размер обложки"
                    );
                    bytes.extend_from_slice(&chunk);
                }
                bytes
            }
        };
        let mut reader =
            image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        reader.limits(limits);
        Ok::<_, anyhow::Error>(reader.decode()?.thumbnail(160, 160).into_rgba8())
    })
    .await
    .context("Обложка не загрузилась")??;
    Ok(Reply::StarsPaymentArtwork {
        id,
        image: Arc::new(decoded),
    })
}

pub(super) async fn receipt_artwork(client: &Client, cover: super::ReceiptCover) -> Result<Reply> {
    let image = match cover {
        super::ReceiptCover::Web(photo) => {
            let Reply::StarsPaymentArtwork { image, .. } =
                artwork(client, 0, (*photo).clone()).await?
            else {
                unreachable!()
            };
            image
        }
        super::ReceiptCover::Thumbnail(thumb) => {
            let bytes = tokio::time::timeout(
                Duration::from_secs(9),
                crate::telegram::media::download_thumbnail(client, &thumb, 2 * 1024 * 1024),
            )
            .await??;
            let mut reader =
                image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(2048);
            limits.max_image_height = Some(2048);
            reader.limits(limits);
            Arc::new(
                reader
                    .decode()?
                    .resize_to_fill(120, 120, image::imageops::FilterType::Triangle)
                    .into_rgba8(),
            )
        }
    };
    Ok(Reply::ReceiptArtwork(image))
}

pub(super) async fn submit(client: &Client, submission: StarsPaymentSubmission) -> Result<Reply> {
    let send = async {
        if let Some(data) = submission.credentials {
            client
                .invoke(&functions::payments::SendPaymentForm {
                    form_id: submission.id,
                    invoice: submission.invoice,
                    requested_info_id: None,
                    shipping_option_id: None,
                    credentials: types::InputPaymentCredentials {
                        save: submission.save,
                        data: types::DataJson { data }.into(),
                    }
                    .into(),
                    tip_amount: None,
                })
                .await
        } else {
            client
                .invoke(&functions::payments::SendStarsForm {
                    form_id: submission.id,
                    invoice: submission.invoice,
                })
                .await
        }
    };
    let result = match tokio::time::timeout(Duration::from_secs(30), send).await {
        Ok(Ok(enums::payments::PaymentResult::Result(_))) => StarsPaymentResult::Paid,
        Ok(Ok(enums::payments::PaymentResult::PaymentVerificationNeeded(verification))) => {
            match checkout_url(&verification.url) {
                Some(url) => StarsPaymentResult::Verify(url),
                None => StarsPaymentResult::Unknown,
            }
        }
        Ok(Err(grammers_client::InvocationError::Rpc(error))) => {
            let message = match error.name.as_str() {
                "BALANCE_TOO_LOW" => "Недостаточно звёзд. Пополните баланс и откройте счёт заново.",
                "BOT_PRECHECKOUT_FAILED" => "Бот отклонил платёж.",
                "BOT_PRECHECKOUT_TIMEOUT" => "Бот не ответил вовремя. Проверьте историю операций.",
                "PAYMENT_FAILED" => "Платёж отклонён. Выберите другой способ оплаты.",
                "PAYMENT_FORM_EXPIRED" | "FORM_EXPIRED" => {
                    "Платёжная форма устарела. Откройте её заново."
                }
                "PAYMENT_ALREADY_PAID" | "INVOICE_ALREADY_PAID" => {
                    return Ok(Reply::StarsPaymentResult(StarsPaymentResult::Unknown));
                }
                _ => "Telegram отклонил платёж. Проверьте историю операций перед новой попыткой.",
            };
            bail!(message);
        }
        _ => StarsPaymentResult::Unknown,
    };
    Ok(Reply::StarsPaymentResult(result))
}

#[cfg(test)]
mod tests {
    use super::super::bot_payments::sample_terms;
    use super::*;
    #[test]
    fn monthly_stars_subscriptions_require_an_explicit_period() {
        let mut invoice = sample_terms("XTR", &[60]);
        invoice.recurring = true;
        assert!(validate(&invoice).is_err());
        invoice.subscription_period = Some(2_592_000);
        assert_eq!(validate(&invoice).unwrap(), 60);
        invoice.currency = "RUB".into();
        assert!(validate(&invoice).is_err());
        invoice.currency = "XTR".into();
        invoice.subscription_period = Some(60);
        assert!(validate(&invoice).is_err());
    }

    #[test]
    fn no_charge_with_invalid_total_or_unhandled_requirements() {
        assert!(validate(&sample_terms("RUB", &[i64::MAX, 1])).is_err());
        assert!(validate(&sample_terms("RUB", &[40, -40])).is_err());
        assert!(validate(&sample_terms("XTR", &[-1])).is_err());
        assert_eq!(validate(&sample_terms("RUB", &[200, -20])).unwrap(), 180);
        let mut terms = sample_terms("RUB", &[100]);
        terms.recurring = true;
        assert!(validate(&terms).is_err());
        terms.recurring = false;
        terms.subscription_period = Some(60);
        assert!(validate(&terms).is_err());
        terms.subscription_period = None;
        terms.shipping_address_requested = true;
        assert!(validate(&terms).is_err());
    }

    #[test]
    fn card_methods_and_confirmation_are_separate() {
        let input = types::InputInvoiceSlug {
            slug: "example".into(),
        };
        let methods = [
            "https://example.org/pay",
            "http://example.org/bad",
            "https://example.org/other",
        ]
        .into_iter()
        .map(|url| {
            types::PaymentFormMethod {
                url: url.into(),
                title: "SberPay".into(),
            }
            .into()
        })
        .collect();
        let form = types::payments::PaymentForm {
            can_save_credentials: false,
            password_missing: false,
            form_id: 3,
            bot_id: 42,
            title: "Товар".into(),
            description: "Описание".into(),
            photo: None,
            invoice: sample_terms("RUB", &[190, -9]).into(),
            provider_id: 10,
            url: "https://example.org/pay".into(),
            native_provider: None,
            native_params: None,
            additional_methods: Some(methods),
            saved_info: None,
            saved_credentials: None,
            users: vec![],
        };
        let mut native = form.clone();
        native.can_save_credentials = true;
        native.native_provider = Some("smartglocal".into());
        native.native_params = Some(
            types::DataJson {
                data: r#"{"public_token":"example"}"#.into(),
            }
            .into(),
        );
        let allowed = card(input.clone().into(), native.clone()).unwrap();
        assert!(allowed.authorize_card(None, true).is_none());
        assert!(!allowed.authorize(Some("token".into())).unwrap().save);
        assert!(
            allowed
                .authorize_card(Some("token".into()), true)
                .unwrap()
                .save
        );
        native.password_missing = true;
        let missing = card(input.clone().into(), native).unwrap();
        assert!(missing.authorize_card(Some("token".into()), true).is_none());
        let bill = card(input.into(), form).unwrap();
        assert!(bill.authorize_card(Some("token".into()), true).is_none());
        assert_eq!(bill.total, 181);
        assert_eq!(bill.methods.len(), 2);
        assert_eq!(bill.methods[1].0, "SberPay");
        assert!(bill.authorize(None).is_none());
        let submission = bill.authorize(Some("opaque".into())).unwrap();
        assert!(!format!("{submission:?}").contains("opaque"));
        assert_eq!(submission.id, 3);
    }
}
