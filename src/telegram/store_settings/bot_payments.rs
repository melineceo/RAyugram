//! InvoiceMessage / InvoiceSlug follow payments_checkout_process.cpp.
//! Receipts are read-only. The only source of chargeable forms is Telegram.
use super::{Client, PeerRef, Reply, Transaction, stars_checkout, tl};
use crate::text::{
    entities::{Entity, EntityKind, TextWithEntities},
    offsets::Utf16Range,
};
use anyhow::{Context, Result, bail, ensure};
use std::sync::Arc;
use tl::{enums as e, functions::payments as api, types as t};

// The Russian desktop language pack is common to all accounts. Never cache
// seller names, titles or invoice contents alongside its template strings.
static LABELS: std::sync::OnceLock<std::collections::HashMap<String, e::LangPackString>> =
    std::sync::OnceLock::new();

pub(in crate::telegram) async fn load_labels(client: &Client) {
    if LABELS.get().is_some() {
        return;
    }
    let request = tl::functions::langpack::GetStrings {
        lang_pack: "tdesktop".into(),
        lang_code: "ru".into(),
        keys: [
            "lng_in_dlg_media_count",
            "lng_in_dlg_photo_count",
            "lng_in_dlg_video_count",
            "lng_in_dlg_file_count",
            "lng_in_dlg_audio_count",
            "lng_action_changed_photo_channel",
            "lng_action_removed_photo_channel",
            "lng_action_changed_title_channel",
            "lng_action_changed_photo",
            "lng_action_removed_photo",
            "lng_action_changed_title",
            "lng_in_dlg_photo",
            "lng_in_dlg_video",
            "lng_in_dlg_file",
            "lng_in_dlg_audio",
            "lng_report_details_optional",
            "lng_report_details_non_optional",
            "lng_report_details_message_about",
            "lng_report_button",
            "lng_report_thanks",
            "lng_report_select_messages",
            "lng_report_messages_none",
            "lng_report_messages_count",
            "lng_payments_warning_title",
            "lng_payments_warning_body",
            "lng_credits_box_out_title",
            "lng_credits_box_out_sure",
            "lng_credits_box_out_confirm",
            "lng_credits_box_out_subscription_bot",
            "lng_credits_box_out_subscription_confirm",
            "lng_payments_precheckout_stars_failed",
            "lng_payments_precheckout_stars_timeout",
            "lng_payments_receipt_button",
            "lng_mini_apps_tos_url",
            "lng_profile_bot_privacy_url",
            "lng_credits_box_history_entry_id_copied",
        ]
        .map(str::to_owned)
        .into(),
    };
    if let Ok(Ok(labels)) =
        tokio::time::timeout(std::time::Duration::from_secs(2), client.invoke(&request)).await
    {
        let _ = LABELS.set(
            labels
                .into_iter()
                .filter_map(|item| {
                    let key = match &item {
                        e::LangPackString::String(v) => &v.key,
                        e::LangPackString::Pluralized(v) => &v.key,
                        _ => return None,
                    };
                    Some((key.clone(), item))
                })
                .collect(),
        );
    }
}
pub fn label(key: &str, count: i64, fallback: &str, values: &[(&str, &str)]) -> String {
    let template = match LABELS.get().and_then(|all| all.get(key)) {
        Some(e::LangPackString::String(s)) => s.value.as_str(),
        Some(e::LangPackString::Pluralized(s)) => {
            let variant = match (count % 10, count % 100) {
                (1, n) if n != 11 => &s.one_value,
                (2..=4, n) if !(12..=14).contains(&n) => &s.few_value,
                _ => &s.many_value,
            };
            variant.as_deref().unwrap_or(&s.other_value)
        }
        _ => fallback,
    };
    // Replace only placeholders in the template, never inside seller-supplied data.
    static FIELD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\{([a-z0-9_]+)\}").unwrap());
    let amount = count.to_string();
    let template = template.replace("**", "");
    FIELD
        .replace_all(&template, |capture: &regex::Captures<'_>| {
            match &capture[1] {
                "count" => amount.clone(),
                "emoji" => "⭐".to_string(),
                key => values
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, s)| s.to_string())
                    .unwrap_or_default(),
            }
        })
        .into_owned()
}

pub(crate) fn price(currency: &str, amount: i64) -> String {
    // Telegram charges in integer minor units. Keep quotes as integers for RPCs.
    let places = match currency {
        "XTR" | "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF"
        | "UGX" | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    };
    let scale = 10u64.pow(places);
    let sign = if amount < 0 { "−" } else { "" };
    let amount = amount.unsigned_abs();
    if places == 0 {
        format!("{sign}{amount} {currency}")
    } else {
        format!(
            "{sign}{},{:0width$} {currency}",
            amount / scale,
            amount % scale,
            width = places as usize
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoice {
    pub title: String,
    pub description: String,
    pub test: bool,
    pub total: i64,
    pub currency: String,
    pub receipt: Option<i32>,
    pub seller: Option<i64>,
}
impl Invoice {
    pub fn parse(m: &t::Message) -> Option<Self> {
        let e::MessageMedia::Invoice(i) = m.media.as_ref()? else {
            return None;
        };
        let seller = m.via_bot_id.or_else(|| {
            match m.fwd_from.as_ref() {
                Some(e::MessageFwdHeader::Header(h)) => h.from_id.as_ref(),
                None => m.from_id.as_ref().or(Some(&m.peer_id)),
            }
            .and_then(|p| match p {
                e::Peer::User(u) => Some(u.user_id),
                _ => None,
            })
        });
        Some(Self {
            title: i.title.clone(),
            description: i.description.clone(),
            test: i.test,
            total: i.total_amount,
            currency: i.currency.clone(),
            receipt: i.receipt_msg_id.filter(|id| *id > 0),
            seller,
        })
    }
    pub fn mark_paid(message: &mut crate::model::Message, receipt_id: i32) {
        if message.is_service || message.local_deleted || receipt_id <= 0 {
            return;
        }
        let Some(invoice) = message.invoice.as_mut() else {
            return;
        };
        let invoice = Arc::make_mut(invoice);
        if invoice.receipt.is_some() {
            return;
        }
        invoice.receipt = Some(receipt_id);
        message.formatted = invoice.caption();
        message.text.clone_from(&message.formatted.text);
        if let Some(k) = &mut message.keyboard
            && let e::ReplyMarkup::ReplyInlineMarkup(k) = &mut Arc::make_mut(k).markup
        {
            for e::KeyboardInlineButtonRow::Row(row) in &mut k.rows {
                for e::KeyboardInlineButton::Button(b) in &mut row.buttons {
                    if matches!(b.r#type, e::InlineButtonType::Buy) {
                        b.text = crate::telegram::bots::buy_text(&b.text, true);
                    }
                }
            }
        }
    }

    pub fn caption(&self) -> TextWithEntities {
        let mut body = TextWithEntities::plain(&self.title);
        let mut bold = |offset: usize, len: usize| {
            if len > 0 {
                body.entities
                    .push(Entity::new(EntityKind::Bold, Utf16Range::new(offset, len)))
            }
        };
        bold(0, self.title.encode_utf16().count());
        if !self.description.is_empty() {
            if !body.text.is_empty() {
                body.text.push('\n');
            }
            body.text.push_str(&self.description);
        }
        if self.currency != "XTR" || self.test || self.receipt.is_some() {
            let amount = if self.currency == "XTR" {
                format!("⭐ {}", self.total)
            } else {
                price(&self.currency, self.total)
            };
            if !body.text.is_empty() {
                body.text.push('\n');
            }
            bold(
                body.text.encode_utf16().count(),
                amount.encode_utf16().count(),
            );
            body.text.push_str(&amount);
            body.text
                .push_str(match (self.receipt.is_some(), self.test) {
                    (true, true) => " ТЕСТОВЫЙ ЧЕК",
                    (true, false) => " ЧЕК",
                    (false, true) => " ТЕСТОВЫЙ СЧЁТ",
                    (false, false) => " СЧЁТ",
                });
        }
        body
    }
    pub fn check(&self, currency: &str, total: i64, test: bool, bot: i64) -> Result<()> {
        ensure!(
            self.receipt.is_none()
                && self.total == total
                && self.currency == currency
                && self.test == test
                && self.seller.is_none_or(|expected| expected == bot),
            "Счёт изменился. Откройте сообщение заново."
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Message {
        chat: i64,
        id: i32,
        invoice: Arc<Invoice>,
    },
    Slug(String),
    Giveaway(Arc<crate::telegram::channel_tools::boosts::Order>),
}
impl Source {
    pub fn chat(&self) -> Option<i64> {
        match self {
            Self::Message { chat, .. } => Some(*chat),
            Self::Giveaway(order) => Some(order.chat),
            _ => None,
        }
    }
}
pub fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 2048
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
pub fn link(value: &str) -> Option<String> {
    let u = reqwest::Url::parse(value).ok()?;
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some() {
        return None;
    }
    let slug = match (u.scheme(), u.host_str()?) {
        ("tg", "invoice") if matches!(u.path(), "" | "/") => u
            .query_pairs()
            .find(|(key, _)| key == "slug")?
            .1
            .into_owned(),
        ("http" | "https", "t.me" | "telegram.me" | "telegram.dog" | "www.t.me") => u
            .path()
            .strip_prefix("/$")
            .or_else(|| u.path().strip_prefix("/invoice/"))?
            .to_owned(),
        _ => return None,
    };
    valid_slug(&slug).then_some(slug)
}

#[derive(Debug, Clone)]
pub enum Receipt {
    Stars(Transaction),
    Card {
        title: String,
        description: String,
        seller: String,
        bot: i64,
        date: i32,
        total: String,
        method: String,
        test: bool,
    },
}

pub(super) fn seller(users: &[e::User], id: i64) -> String {
    users
        .iter()
        .find_map(|u| {
            let e::User::User(u) = u else { return None };
            (u.id == id).then(|| {
                [u.first_name.as_deref(), u.last_name.as_deref()]
                    .into_iter()
                    .flatten()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.to_string())
}

fn receipt(r: e::payments::PaymentReceipt) -> Receipt {
    match r {
        e::payments::PaymentReceipt::Stars(r) => Receipt::Stars(Transaction {
            partner: seller(&r.users, r.bot_id),
            cover: r.photo.map(|photo| super::ReceiptCover::Web(photo.into())),
            post: None,
            id: r.transaction_id,
            peer: Some(r.bot_id),
            title: seller(&r.users, r.bot_id),
            description: r.title,
            detail: r.description,
            amount: format!("−{}", r.total_amount.unsigned_abs()),
            outgoing: true,
            date: r.date,
            url: None,
            gift: None,
        }),
        e::payments::PaymentReceipt::Receipt(r) => {
            let e::Invoice::Invoice(terms) = r.invoice;
            Receipt::Card {
                seller: seller(&r.users, r.bot_id),
                bot: r.bot_id,
                title: r.title,
                description: r.description,
                total: price(&r.currency, r.total_amount),
                date: r.date,
                method: r.credentials_title,
                test: terms.test,
            }
        }
    }
}

pub(super) async fn load(
    client: &Client,
    source: Source,
    peer: Option<PeerRef>,
    dark: bool,
) -> Result<Reply> {
    let mut giveaway = None;
    let (input, expected) = match source {
        Source::Message { id, invoice, .. } => {
            let peer = peer.context("Чат недоступен")?.into();
            ensure!(id > 0, "Сообщение недоступно");
            if let Some(msg_id) = invoice.receipt {
                let data = client
                    .invoke(&api::GetPaymentReceipt { peer, msg_id })
                    .await?;
                return Ok(Reply::BotReceipt(Box::new(receipt(data))));
            }
            (
                t::InputInvoiceMessage { peer, msg_id: id }.into(),
                Some(invoice),
            )
        }
        Source::Giveaway(order) => {
            let input=order.invoice(client,peer.context("Канал недоступен")?).await?;
            giveaway=Some(order);
            (input,None)
        }
        Source::Slug(slug) => {
            ensure!(valid_slug(&slug), "Неверная ссылка на счёт");
            (t::InputInvoiceSlug { slug }.into(), None)
        }
    };
    let form = stars_checkout::fetch(client, &input, dark).await?;
    let mut checkout = match form {
        e::payments::PaymentForm::Form(form) => stars_checkout::card(input, form)?,
        e::payments::PaymentForm::Stars(form) => stars_checkout::stars(input, form)?,
        _ => bail!("Telegram вернул другой тип счёта"),
    };
    if let Some(order)=giveaway{order.check_total(&checkout.currency,checkout.total)?;}
    if let Some(expected) = expected {
        expected.check(
            &checkout.currency,
            checkout.total,
            checkout.test,
            checkout.bot,
        )?;
        ensure!(
            expected.title == checkout.title && expected.description == checkout.description,
            "Описание счёта изменилось. Откройте сообщение заново."
        );
    }
    if checkout.currency == "XTR" {
        let e::payments::StarsStatus::Status(status) = client
            .invoke(&api::GetStarsStatus {
                ton: false,
                peer: e::InputPeer::PeerSelf,
            })
            .await?;
        let e::StarsAmount::Amount(value) = &status.balance else {
            bail!("Баланс звёзд недоступен")
        };
        checkout.balance = Some((
            value.amount.saturating_sub(i64::from(value.nanos < 0)),
            super::stars_number(&status.balance, false),
        ));
    }
    Ok(Reply::StarsPayment(Box::new(checkout)))
}

#[cfg(test)]
pub(crate) fn sample_terms(currency: &str, amounts: &[i64]) -> t::Invoice {
    t::Invoice {
        test: false,
        name_requested: false,
        phone_requested: false,
        email_requested: false,
        shipping_address_requested: false,
        flexible: false,
        phone_to_provider: false,
        email_to_provider: false,
        recurring: false,
        currency: currency.into(),
        prices: amounts
            .iter()
            .map(|&amount| {
                t::LabeledPrice {
                    label: "Товар".into(),
                    amount,
                }
                .into()
            })
            .collect(),
        max_tip_amount: None,
        suggested_tip_amounts: None,
        terms_url: None,
        subscription_period: None,
    }
}

#[cfg(test)]
pub(crate) fn sample_stars() -> super::StarsCheckout {
    let mut form = stars_checkout::stars(
        t::InputInvoiceSlug {
            slug: "test_invoice".into(),
        }
        .into(),
        t::payments::PaymentFormStars {
            form_id: 193,
            bot_id: 42,
            title: "Покупка".into(),
            description: "Описание".into(),
            invoice: sample_terms("XTR", &[15]).into(),
            photo: None,
            users: vec![],
        },
    )
    .unwrap();
    form.balance = Some((15, "15".into()));
    form
}

#[cfg(test)]
mod tests {
    use super::*;
    fn invoice() -> Invoice {
        Invoice {
            seller: Some(42),
            title: "🎁 Покупка".into(),
            description: "📦".into(),
            total: 15,
            currency: "XTR".into(),
            receipt: None,
            test: false,
        }
    }
    #[test]
    fn buy_and_paid_captions() {
        let mut i = invoice();
        let caption = i.caption();
        assert_eq!(caption.text, "🎁 Покупка\n📦");
        assert_eq!(caption.entities[0].range, Utf16Range::new(0, 10));
        i.receipt = Some(102);
        let caption = i.caption();
        assert!(caption.text.ends_with("⭐ 15 ЧЕК"));
        assert!(caption.validate().is_ok());
        assert_eq!(caption.entities[1].range.offset, 14);
        assert_eq!(
            crate::telegram::bots::buy_text("XTR 15 EXTR", false),
            "⭐ 15 EXTR"
        );
        assert_eq!(
            crate::telegram::bots::buy_text("XTR 15", true),
            "Посмотреть чек"
        );
    }
    #[test]
    fn seller_test_mode_total_currency_and_receipt_are_bound() {
        let mut i = invoice();
        assert!(i.check("XTR", 15, false, 42).is_ok());
        assert!(i.check("RUB", 15, false, 42).is_err());
        assert!(i.check("XTR", 16, false, 42).is_err());
        assert!(i.check("XTR", 15, true, 42).is_err());
        assert!(i.check("XTR", 15, false, 43).is_err());
        i.receipt = Some(5);
        assert!(i.check("XTR", 15, false, 42).is_err());
    }
    #[test]
    fn telegram_invoice_links_only() {
        for valid in [
            "https://t.me/$Aa_09-b",
            "https://telegram.me/invoice/Aa_09-b?x=1",
            "tg://invoice?slug=Aa_09-b",
        ] {
            assert_eq!(link(valid).as_deref(), Some("Aa_09-b"));
        }
        for invalid in [
            "https://example.org/$a",
            "https://t.me/$",
            "tg://invoice?slug=a%2Fb",
            "https://t.me/invoice/a/b",
            "https://t.me@host.org/$x",
            "tg://invoice?slug=%22%3B",
        ] {
            assert!(link(invalid).is_none());
        }
    }
    #[test]
    fn stars_receipt_has_no_submission_and_no_double_negative() {
        let data = t::payments::PaymentReceiptStars {
            date: 72,
            bot_id: 42,
            title: "Продукт".into(),
            description: "Описание".into(),
            photo: None,
            invoice: sample_terms("XTR", &[15]).into(),
            currency: "XTR".into(),
            total_amount: -15,
            transaction_id: "operation".into(),
            users: vec![],
        };
        let Receipt::Stars(tx) = receipt(data.into()) else {
            panic!()
        };
        assert_eq!(tx.amount, "−15");
        assert_eq!(tx.peer, Some(42));
        assert_eq!(tx.id, "operation");
    }
    #[test]
    fn exact_minor_units_include_discounts() {
        assert_eq!(price("RUB", 18199), "181,99 RUB");
        assert_eq!(price("RUB", -1), "−0,01 RUB");
        assert_eq!(price("JPY", 3), "3 JPY");
        assert_eq!(price("KWD", 1001), "1,001 KWD");
    }
    #[test]
    fn stars_need_balance_and_never_use_card_credentials() {
        let mut form = sample_stars();
        assert!(form.authorize(None).is_some());
        assert!(form.authorize(Some("token".into())).is_none());
        form.balance = Some((14, "14".into()));
        assert!(form.authorize(None).is_none());
        form.balance = None;
        assert!(form.authorize(None).is_none());
    }
}

#[test]
fn seller_names_cannot_rewrite_amount_or_provider() {
    assert_eq!(
        label(
            "test",
            15,
            "**{bot}** {count} {emoji} {provider}",
            &[("bot", "{provider}{count}"), ("provider", "Provider")]
        ),
        "{provider}{count} 15 ⭐ Provider"
    );
}
