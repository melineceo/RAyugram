use anyhow::{Context, Result, bail, ensure};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

#[derive(Clone, Debug)]
pub enum Request {
    Balance,
    Premium,
    PromoVideo(PromoVideo),
    History {
        offset: String,
        filter: Flow,
    },
    Topup,
    StarsGiftOptions(PeerRef),
    BotInvoice { source: bot_payments::Source, dark: bool },
    StarsPayment { quote: Quote, recipient: Option<PeerRef>, dark: bool },
    ReceiptArtwork(ReceiptCover),
    StarsPaymentArtwork { id: i64, photo: tl::enums::WebDocument },
    SubmitStarsPayment(StarsPaymentSubmission),
    StarsRevenue { dark: bool },
    StarsPrograms { peer: Option<PeerRef>, sort: ProgramSort, offset: String },
    StarsJoined { peer: Option<PeerRef>, offset: Option<(i32, String)> },
    JoinStarsProgram { peer: Option<PeerRef>, bot: PeerRef },
    Subscriptions {
        offset: String,
    },
    SetSubscription {
        id: String,
        canceled: bool,
    },
    Business,
    BusinessTimezones,
    SaveWorkHours(Option<tl::types::BusinessWorkHours>),
    QuickReplies,
    QuickReplyMessages(i32),
    QuickReplyChange(QuickChange),
    SaveBusinessAddress {
        address: String,
        location: LocationChange,
    },
    BusinessMap(GeoPoint),
    PickerMap { point: GeoPoint, zoom: i32 },
    BusinessVenues { point: GeoPoint, text: String },
    BusinessMapAddress(GeoPoint),
    SaveAutomation(AutomationChange),
    BusinessBots,
    FindBusinessBot(String),
    SaveBusinessBot { bot: BusinessBot, disconnect: bool },
    BusinessRecipients(String),
    SaveBusinessSponsored(bool),
    BusinessLinks,
    CreateBusinessLink {
        title: String,
        message: String,
    },
    GiftRecipients(String),
    PremiumGifts,
    SaveBusiness(Introduction),
    BusinessIntroSticker(Option<tl::enums::Document>),
    BusinessIntroSets,
    BusinessIntroSet { id: i64, access_hash: i64 },
    Gifts,
    GiftArtwork {
        id: i64,
        document: tl::enums::Document,
    },
    GiftForm {
        recipient: i64,
        gift: Gift,
        message: String,
        private: bool,
        include_upgrade: bool,
        reference: Option<PeerRef>,
    },
    PremiumGiftForm {
        recipient: i64,
        reference: Option<PeerRef>,
        offer: PremiumGiftOffer,
        message: String,
    },
    SendGift(GiftForm),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    #[default]
    All,
    In,
    Out,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Balance(String),
    Premium(Premium),
    PromoVideo {
        id: i64,
        file: std::sync::Arc<super::stories::VideoFile>,
    },
    History(History),
    Topup(Vec<Quote>),
    StarsGiftOptions(Vec<Quote>),
    BotReceipt(Box<bot_payments::Receipt>),
    StarsPayment(Box<StarsCheckout>),
    ReceiptArtwork(std::sync::Arc<image::RgbaImage>),
    StarsPaymentArtwork { id: i64, image: std::sync::Arc<image::RgbaImage> },
    StarsPaymentResult(StarsPaymentResult),
    StarsRevenue(Revenue),
    StarsPrograms(Programs),
    StarsJoined(JoinedPrograms),
    StarsProgramJoined(JoinedProgram),
    Subscriptions(Subscriptions),
    Business(Business),
    BusinessTimezones(Vec<tl::types::Timezone>),
    WorkHours(Option<tl::types::BusinessWorkHours>),
    QuickReplies(Vec<QuickReply>),
    QuickReplyMessages(i32, Vec<QuickMessage>),
    QuickReplyChanged,
    BusinessIntroSticker(std::sync::Arc<crate::media::DecodedMedia>),
    BusinessIntroSets(Vec<tl::types::StickerSet>),
    BusinessIntroSet(i64, Vec<tl::enums::Document>),
    BusinessMap {
        point: GeoPoint,
        image: std::sync::Arc<image::RgbaImage>,
    },
    PickerMap(std::sync::Arc<image::RgbaImage>),
    BusinessVenues(Vec<Venue>),
    BusinessMapAddress(String),
    AutomationSaved(AutomationChange),
    BusinessBots(Vec<BusinessBot>),
    FoundBusinessBot { search: String, peers: Vec<Recipient>, unsupported: bool },
    BusinessBotSaved { bot: BusinessBot, disconnect: bool },
    BusinessLinks(Vec<BusinessLink>),
    GiftRecipients {
        search: String,
        peers: Vec<Recipient>,
    },
    PremiumGifts(Vec<PremiumGiftOffer>),
    Gifts(Vec<Gift>),
    GiftArtwork {
        id: i64,
        image: std::sync::Arc<image::RgbaImage>,
    },
    GiftForm(GiftForm),
    GiftSent,
    GiftUncertain,
    GiftVerification(String),
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub stars: i64,
    pub currency: String,
    pub amount: i64,
    pub extended: bool,
}

#[derive(Clone, Debug)]
pub struct Premium {
    pub active: bool,
    pub status: String,
    pub offers: Vec<Offer>,
    pub features: Vec<String>,
    pub business_features: Vec<String>,
    pub labels: std::sync::Arc<PromoLabels>,
    pub videos: std::collections::HashMap<String, PromoVideo>,
    pub limits: std::collections::HashMap<String, i32>,
    pub status_links: Vec<(String, String)>,
    pub bot: Option<String>,
    pub purchase_blocked: bool,
}

#[derive(Clone, Debug)]
pub struct PromoVideo {
    pub id: i64,
    pub aspect: f32,
    document: std::sync::Arc<tl::enums::Document>,
}

impl PromoVideo {
    // Only read the embedded cached/stripped thumbnail. Fetching the video
    // itself is a separate asynchronous request owned by the current slide.
    pub(crate) fn blurred_preview(&self) -> Option<std::sync::Arc<image::RgbaImage>> {
        let doc = super::media::from_raw_document(self.document.as_ref().clone());
        super::preview::blurred_thumbnail(&grammers_client::media::Media::Document(doc), true)
    }
}

impl Premium {
    pub fn subscribe_url(&self, offer: Option<&Offer>, reference: &str) -> Option<String> {
        offer
            .and_then(|offer| offer.url.clone())
            .or_else(|| {
                self.bot
                    .as_ref()
                    .map(|bot| format!("https://t.me/{bot}?start={reference}"))
            })
            .or_else(|| self.offers.iter().find_map(|offer| offer.url.clone()))
    }
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub months: i32,
    pub currency: String,
    pub amount: i64,
    pub current: bool,
    pub url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct History {
    pub balance: String,
    pub rows: Vec<Transaction>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ReceiptCover {
    Thumbnail(std::sync::Arc<crate::telegram::media::Thumbnail>),
    Web(std::sync::Arc<tl::enums::WebDocument>),
}

#[derive(Clone, Debug)]
pub struct Transaction {
    pub partner: String,
    pub cover: Option<ReceiptCover>,
    pub post: Option<(i32,String,bool)>,
    pub id: String,
    pub peer: Option<i64>,
    pub title: String,
    pub description: String,
    pub detail: String,
    pub date: i32,
    pub amount: String,
    pub outgoing: bool,
    pub url: Option<String>,
    pub gift: Option<(i64, std::sync::Arc<tl::enums::Document>)>,
}

#[derive(Clone, Debug)]
pub struct Subscriptions {
    pub rows: Vec<Subscription>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Subscription {
    pub id: String,
    pub peer: i64,
    pub title: String,
    pub product: String,
    pub amount: i64,
    pub period: i32,
    pub until: i32,
    pub canceled: bool,
    pub bot_canceled: bool,
    pub missing_balance: bool,
    pub invite_hash: Option<String>,
    pub invoice_slug: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Business {
    pub intro: Introduction,
    pub address: String,
    pub point: Option<GeoPoint>,
    pub hours: Option<tl::types::BusinessWorkHours>,
    pub greeting: Option<tl::types::BusinessGreetingMessage>,
    pub away: Option<tl::types::BusinessAwayMessage>,
    pub sponsored: bool,
}

#[derive(Clone, Debug)]
pub struct QuickReply {
    pub id: i32,
    pub name: String,
    pub count: i32,
}

#[derive(Clone, Debug)]
pub struct QuickMessage {
    pub id: i32,
    pub text: String,
    pub entities: Vec<tl::enums::MessageEntity>,
    pub attachment: Option<String>,
}

#[derive(Clone, Debug)]
pub enum QuickChange {
    Add {
        name: String,
        text: String,
        entities: Vec<tl::enums::MessageEntity>,
        file: Option<(std::path::PathBuf, bool)>,
        random_id: i64,
    },
    Edit {
        shortcut: i32,
        message: i32,
        text: String,
        entities: Vec<tl::enums::MessageEntity>,
    },
    Rename(i32, String),
    Delete(i32),
    DeleteMessage(i32, i32),
}

use crate::media::presentation::geo::GeoPoint;

#[derive(Clone, Copy, Debug)]
pub enum LocationChange {
    Keep,
    Clear,
    Set(GeoPoint),
}

#[derive(Clone, Debug)]
pub struct Venue {
    pub title: String,
    pub address: String,
    pub point: GeoPoint,
}

#[derive(Clone, Debug)]
pub struct BusinessLink {
    pub url: String,
    pub title: String,
    pub message: String,
    pub views: i32,
}

#[derive(Clone, Debug)]
pub struct Recipient {
    pub(crate) flags: super::PeerFlags,
    pub id: i64,
    pub reference: PeerRef,
    pub title: String,
    pub username: Option<String>,
    pub online: bool,
}

#[derive(Clone, Debug)]
pub struct PremiumGiftOffer {
    pub months: i32,
    pub stars: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Introduction {
    pub title: String,
    pub description: String,
    pub sticker: Option<tl::enums::Document>,
}

#[derive(Clone, Debug)]
pub struct Gift {
    pub id: i64,
    pub title: String,
    pub emoji: String,
    pub stars: i64,
    pub premium: bool,
    pub remaining: Option<i32>,
    pub upgrade: Option<i64>,
    pub birthday: bool,
    pub sticker: tl::enums::Document,
}

#[derive(Clone, Debug)]
pub struct GiftForm {
    id: i64,
    invoice: tl::enums::InputInvoice,
    pub title: String,
    pub recipient: i64,
    pub total: i64,
}

pub(super) fn stars_number(amount: &tl::enums::StarsAmount, signed: bool) -> String {
    let tl::enums::StarsAmount::Amount(value) = amount else {
        return String::new();
    };
    let units = i128::from(value.amount) * 1_000_000_000 + i128::from(value.nanos);
    let whole = units.abs() / 1_000_000_000;
    let decimal = units.abs() % 1_000_000_000;
    let sign = if units < 0 {
        "−"
    } else if signed && units > 0 {
        "+"
    } else {
        ""
    };
    if decimal == 0 {
        format!("{sign}{whole}")
    } else {
        let fraction = format!("{decimal:09}");
        format!("{sign}{whole},{}", fraction.trim_end_matches('0'))
    }
}

pub(super) fn checkout_url(url: &str) -> Option<String> {
    // Only open TLS checkout addresses returned by Telegram. No payment data
    // or session material is passed through the URL by this client.
    reqwest::Url::parse(url)
        .ok()
        .filter(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .map(Into::into)
}

fn premium_link(url: &str) -> Option<String> {
    let normalized = checkout_url(url)?;
    reqwest::Url::parse(&normalized)
        .ok()
        .filter(|link| link.host_str() == Some("t.me"))
        .map(Into::into)
}

mod automation;
mod business_edit;
pub(super) use business_edit::timezone_list;
mod credits;
pub(super) use credits::programs as suggested_programs;
mod data;
pub(super) use data::stars_form;
pub(crate) mod card;
mod stars_checkout;
pub(crate) mod bot_payments;
pub use credits::{JoinedProgram, JoinedPrograms, Program, ProgramSort, Programs, Revenue};
pub(super) use credits::{cache_names, peer_revenue_balance, transaction};
pub use stars_checkout::{StarsCheckout, StarsPaymentResult, StarsPaymentSubmission};
mod location;
pub(crate) mod promo_labels;

pub(crate) use business_edit::valid_shortcut;
pub use automation::{Audience, AutomationChange, BusinessBot};
use promo_labels::PromoLabels;
use data::*;

pub async fn run(
    client: &Client,
    session: &grammers_session::storages::SqliteSession,
    request: Request,
    recipient: Option<PeerRef>,
) -> Result<Reply> {
    use tl::{enums, functions};
    match request {
        Request::Balance => {
            let enums::payments::StarsStatus::Status(response) = client
                .invoke(&functions::payments::GetStarsStatus {
                    ton: false,
                    peer: enums::InputPeer::PeerSelf,
                })
                .await?;
            Ok(Reply::Balance(stars_number(&response.balance, false)))
        }
        Request::Premium => {
            let enums::help::PremiumPromo::Promo(response) =
                client.invoke(&functions::help::GetPremiumPromo {}).await?;
            let active = response
                .users
                .iter()
                .any(|user| matches!(user, enums::User::User(u) if u.is_self && u.premium));
            Ok(Reply::Premium(premium(client, response, active).await))
        }
        Request::PromoVideo(video) => {
            tokio::time::timeout(std::time::Duration::from_secs(25), data::promo_video(client, video))
                .await
                .context("Telegram не прислал ролик вовремя")?
        }
        Request::History { offset, filter } => credits::history(client, session, offset, filter).await,
        Request::Topup => {
            let options = client
                .invoke(&functions::payments::GetStarsTopupOptions {})
                .await?;
            Ok(Reply::Topup(
                options
                    .into_iter()
                    .filter_map(|enums::StarsTopupOption::Option(item)| {
                        (item.stars > 0 && item.amount > 0).then_some(Quote {
                            stars: item.stars,
                            currency: item.currency,
                            amount: item.amount,
                            extended: item.extended,
                        })
                    })
                    .collect(),
            ))
        }
        Request::Subscriptions { offset } => subscriptions(client, session, offset).await,
        Request::SetSubscription { id, canceled } => {
            ensure!(
                client
                    .invoke(&functions::payments::ChangeStarsSubscription {
                        peer: enums::InputPeer::PeerSelf,
                        subscription_id: id,
                        canceled: Some(canceled),
                    })
                    .await?,
                "Telegram не изменил подписку"
            );
            subscriptions(client, session, String::new()).await
        }
        Request::StarsGiftOptions(peer) => credits::gift_options(client, peer).await,
        Request::BotInvoice { source, dark } => tokio::time::timeout(
            std::time::Duration::from_secs(25), bot_payments::load(client, source, recipient, dark),
        ).await.context("Не удалось загрузить счёт. Попробуйте ещё раз.")?,
        Request::StarsPayment { quote, recipient, dark } => stars_checkout::load(client, quote, recipient, dark).await,
        Request::ReceiptArtwork(cover) => stars_checkout::receipt_artwork(client,cover).await,
        Request::StarsPaymentArtwork { id, photo } => stars_checkout::artwork(client, id, photo).await,
        Request::SubmitStarsPayment(submission) => stars_checkout::submit(client, submission).await,
        Request::StarsRevenue { dark } => credits::revenue(client, dark).await,
        Request::StarsPrograms { peer, sort, offset } => credits::programs(client, session, peer, sort, offset).await,
        Request::StarsJoined { peer, offset } => credits::joined(client, session, peer, offset).await,
        Request::JoinStarsProgram { peer, bot } => credits::connect(client, session, peer, bot).await,
        Request::Business => business(client).await,
        Request::BusinessTimezones => business_edit::timezones(client).await,
        Request::SaveWorkHours(hours) => business_edit::save_hours(client, hours).await,
        Request::QuickReplies => business_edit::quick_replies(client).await,
        Request::QuickReplyMessages(id) => business_edit::quick_messages(client, id).await,
        Request::QuickReplyChange(change) => business_edit::change_quick_reply(client, change).await,
        Request::SaveBusinessAddress { address, location } => save_address(client, address, location).await,
        Request::BusinessMap(point) => business_map(client, point).await,
        Request::PickerMap { point, zoom } => Ok(Reply::PickerMap(data::map_image(client, point, zoom).await?)),
        Request::BusinessVenues { point, text } => location::venues(client, point, text).await,
        Request::BusinessMapAddress(point) => location::address(client, point).await,
        Request::SaveAutomation(change) => automation::save_messages(client, session, change).await,
        Request::BusinessBots => automation::connected(client,session).await,
        Request::FindBusinessBot(search) => automation::find_bot(client,session,search).await,
        Request::SaveBusinessBot { bot, disconnect } => automation::save_bot(client, session, bot, disconnect).await,
        Request::BusinessRecipients(search) => recipients(client, search, Some(session)).await,
        Request::SaveBusinessSponsored(enabled) => {
            ensure!(
                client
                    .invoke(&functions::account::ToggleSponsoredMessages { enabled })
                    .await?,
                "Telegram не изменил показ рекламы"
            );
            business(client).await
        }
        Request::BusinessLinks => business_links(client).await,
        Request::CreateBusinessLink { title, message } => {
            client
                .invoke(&functions::account::CreateBusinessChatLink {
                    link: tl::types::InputBusinessChatLink {
                        message,
                        entities: None,
                        title: (!title.trim().is_empty()).then_some(title),
                    }
                    .into(),
                })
                .await?;
            business_links(client).await
        }
        Request::SaveBusiness(intro) => save_intro(client, intro).await,
        Request::BusinessIntroSticker(document) => business_edit::intro_sticker(client, document).await,
        Request::BusinessIntroSets => business_edit::intro_sets(client).await,
        Request::BusinessIntroSet { id, access_hash } => business_edit::intro_set(client, id, access_hash).await,
        Request::GiftRecipients(search) => recipients(client, search, None).await,
        Request::PremiumGifts => {
            let offers = client
                .invoke(&functions::payments::GetPremiumGiftCodeOptions { boost_peer: None })
                .await?;
            Ok(Reply::PremiumGifts(
                offers
                    .into_iter()
                    .filter_map(|enums::PremiumGiftCodeOption::Option(value)| {
                        (value.users == 1
                            && value.months > 0
                            && value.currency == "XTR"
                            && value.amount > 0)
                            .then_some(PremiumGiftOffer {
                                months: value.months,
                                stars: value.amount,
                            })
                    })
                    .collect(),
            ))
        }
        Request::Gifts => {
            let enums::payments::StarGifts::Gifts(response) = client
                .invoke(&functions::payments::GetStarGifts { hash: 0 })
                .await?
            else {
                bail!("Каталог подарков недоступен")
            };
            let gifts = response
                .gifts
                .into_iter()
                .filter_map(|value| {
                    let enums::StarGift::Gift(gift) = value else {
                        return None;
                    };
                    if gift.sold_out
                        || gift.auction
                        || gift.stars <= 0
                        || gift.per_user_remains == Some(0)
                    {
                        return None;
                    }
                    let emoji = match &gift.sticker {
                        enums::Document::Document(doc) => doc
                            .attributes
                            .iter()
                            .find_map(|attr| match attr {
                                enums::DocumentAttribute::Sticker(sticker) => {
                                    Some(sticker.alt.clone())
                                }
                                _ => None,
                            })
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    Some(Gift {
                        id: gift.id,
                        title: gift.title.unwrap_or_else(|| "Подарок".into()),
                        emoji,
                        stars: gift.stars,
                        premium: gift.require_premium,
                        remaining: gift.availability_remains,
                        upgrade: gift
                            .upgrade_stars
                            .filter(|stars| *stars > 0 && gift.stars.checked_add(*stars).is_some()),
                        birthday: gift.birthday,
                        sticker: gift.sticker,
                    })
                })
                .collect();
            Ok(Reply::Gifts(gifts))
        }
        Request::GiftArtwork { id, document } => gift_artwork(client, id, document).await,
        Request::GiftForm {
            recipient: chat,
            gift,
            message,
            private,
            include_upgrade,
            reference,
        } => {
            let peer = reference.or(recipient).context("Получатель недоступен")?;
            ensure!(
                peer.id.kind() == grammers_session::types::PeerKind::User,
                "Выберите пользователя Telegram"
            );
            let expected = gift.stars
                + include_upgrade
                    .then_some(gift.upgrade)
                    .flatten()
                    .unwrap_or_default();
            let invoice: enums::InputInvoice = tl::types::InputInvoiceStarGift {
                hide_name: private,
                include_upgrade,
                peer: peer.into(),
                gift_id: gift.id,
                message: gift_text(message)?,
            }
            .into();
            stars_form(client, invoice, gift.title, chat, expected).await
        }
        Request::PremiumGiftForm {
            recipient: chat,
            reference,
            offer,
            message,
        } => {
            let peer = reference.or(recipient).context("Получатель недоступен")?;
            ensure!(
                peer.id.kind() == grammers_session::types::PeerKind::User,
                "Выберите пользователя Telegram"
            );
            let invoice: enums::InputInvoice = tl::types::InputInvoicePremiumGiftStars {
                user_id: peer.into(),
                months: offer.months,
                message: gift_text(message)?,
            }
            .into();
            stars_form(
                client,
                invoice,
                format!("Telegram Premium · {} мес.", offer.months),
                chat,
                offer.stars,
            )
            .await
        }
        Request::SendGift(form) => send_gift(client,form).await,
    }
}

pub(super) async fn send_gift(client:&Client,form:GiftForm) -> Result<Reply> {
    use tl::{enums,functions};
    match client
        .invoke(&functions::payments::SendStarsForm {
            form_id: form.id,
            invoice: form.invoice,
        })
        .await
    {
        Ok(enums::payments::PaymentResult::Result(_)) => Ok(Reply::GiftSent),
        Ok(enums::payments::PaymentResult::PaymentVerificationNeeded(value)) => {
            Ok(Reply::GiftVerification(
                checkout_url(&value.url).context("Подтверждение платежа недоступно")?,
            ))
        }
        Err(error @ grammers_client::InvocationError::Rpc(_)) => Err(error.into()),
        Err(_) => Ok(Reply::GiftUncertain),
    }
}

#[test]
fn stars_balance_formats_fractional_amounts_without_float_rounding() {
    let amount = |amount, nanos| tl::types::StarsAmount { amount, nanos }.into();
    assert_eq!(stars_number(&amount(59, 0), false), "59");
    assert_eq!(stars_number(&amount(0, -250_000_000), true), "−0,25");
    assert!(premium_link("https://other.example/premium").is_none());
}
