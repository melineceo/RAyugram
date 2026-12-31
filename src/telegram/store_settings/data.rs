use super::*;
use tl::{enums, functions, types};

pub(super) async fn premium(
    client: &Client,
    response: types::help::PremiumPromo,
    active: bool,
) -> Premium {
    let mut features = Vec::new();
    let mut business_features = Vec::new();
    let mut limits = std::collections::HashMap::new();
    let mut bot = None;
    let mut slug = None;
    let mut purchase_blocked = false;
    let (config, labels) = tokio::join!(
        client.invoke(&functions::help::GetAppConfig { hash: 0 }),
        promo_labels::load(client),
    );
    if let Ok(enums::help::AppConfig::Config(config)) = config
        && let enums::Jsonvalue::JsonObject(root) = config.config
    {
        for enums::JsonobjectValue::JsonObjectValue(entry) in root.value {
            match (entry.key.as_str(), entry.value) {
                (
                    key @ ("premium_promo_order" | "business_promo_order"),
                    enums::Jsonvalue::JsonArray(order),
                ) => {
                    let target = if key == "premium_promo_order" {
                        &mut features
                    } else {
                        &mut business_features
                    };
                    target.extend(order.value.into_iter().filter_map(|item| match item {
                        enums::Jsonvalue::JsonString(value) => Some(value.value),
                        _ => None,
                    }));
                }
                ("premium_bot_username", enums::Jsonvalue::JsonString(value)) => {
                    bot = Some(value.value)
                }
                ("premium_invoice_slug", enums::Jsonvalue::JsonString(value)) => {
                    slug = Some(value.value)
                }
                ("premium_purchase_blocked", enums::Jsonvalue::JsonBool(value)) => {
                    purchase_blocked = value.value;
                }
                (key, enums::Jsonvalue::JsonNumber(value))
                    if (key.ends_with("_limit_default") || key.ends_with("_limit_premium")
                        || matches!(key, "quick_replies_limit" | "quick_reply_messages_limit"))
                        && (1.0..=f64::from(i32::MAX)).contains(&value.value) =>
                {
                    limits.insert(key.to_owned(), value.value as i32);
                }
                _ => {}
            }
        }
    }
    let valid_key = |key: &String| {
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    let bot = bot.filter(valid_key);
    let invoice_url = slug
        .filter(valid_key)
        .map(|value| format!("https://t.me/invoice/{value}"));
    let offers = response
        .period_options
        .into_iter()
        .map(|enums::PremiumSubscriptionOption::Option(offer)| Offer {
            months: offer.months,
            currency: offer.currency,
            amount: offer.amount,
            current: offer.current,
            url: premium_link(&offer.bot_url).or_else(|| invoice_url.clone()),
        })
        .collect();
    let status_links = parse_status_links(&response.status_text, &response.status_entities);
    let videos = response
        .video_sections
        .into_iter()
        .zip(response.videos)
        .filter_map(|(key, document)| {
            let enums::Document::Document(details) = &document else {
                return None;
            };
            let aspect = details
                .attributes
                .iter()
                .find_map(|attribute| match attribute {
                    enums::DocumentAttribute::Video(video) if video.w > 0 && video.h > 0 => {
                        Some(video.w as f32 / video.h as f32)
                    }
                    _ => None,
                })
                .or_else(|| {
                    details
                        .thumbs
                        .as_ref()?
                        .iter()
                        .find_map(|thumb| match thumb {
                            enums::PhotoSize::Size(size) if size.w > 0 && size.h > 0 => {
                                Some(size.w as f32 / size.h as f32)
                            }
                            _ => None,
                        })
                })
                .unwrap_or(182. / 270.);
            Some((
                key,
                PromoVideo {
                    id: details.id,
                    aspect,
                    document: document.into(),
                },
            ))
        })
        .collect();
    Premium {
        active,
        status: response.status_text,
        offers,
        features,
        business_features,
        labels: labels.into(),
        videos,
        limits,
        status_links,
        bot,
        purchase_blocked,
    }
}

pub(super) async fn promo_video(client: &Client, video: PromoVideo) -> Result<Reply> {
    use tokio::io::AsyncWriteExt;

    const LIMIT: usize = 24 * 1024 * 1024;
    let document = super::super::media::from_raw_document((*video.document).clone());
    let (path, mut file) = super::super::stories::temporary_video("premium").await?;
    let mut chunks = client.iter_download(&document);
    let mut written = 0;
    while let Some(chunk) = chunks.next().await? {
        written += chunk.len();
        ensure!(written <= LIMIT, "Ролик предпросмотра слишком большой");
        file.write_all(&chunk).await?;
    }
    ensure!(written != 0, "Telegram не прислал видео");
    file.flush().await?;
    drop(file);
    Ok(Reply::PromoVideo {
        id: video.id,
        file: path.into(),
    })
}

fn parse_status_links(message: &str, entities: &[enums::MessageEntity]) -> Vec<(String, String)> {
    let text: Vec<_> = message.encode_utf16().collect();
    entities
        .iter()
        .filter_map(|entity| {
            let (offset, length, url) = match entity {
                enums::MessageEntity::TextUrl(value) => {
                    (value.offset, value.length, Some(value.url.as_str()))
                }
                enums::MessageEntity::Url(value) => (value.offset, value.length, None),
                _ => return None,
            };
            let offset = usize::try_from(offset).ok()?;
            let length = usize::try_from(length).ok()?;
            let label = String::from_utf16(text.get(offset..offset.checked_add(length)?)?).ok()?;
            let url = premium_link(url.unwrap_or(&label))?;
            Some((label, url))
        })
        .collect()
}

async fn full_self(client: &Client) -> Result<types::UserFull> {
    let enums::users::UserFull::Full(value) = client
        .invoke(&functions::users::GetFullUser {
            id: enums::InputUser::UserSelf,
        })
        .await?;
    let enums::UserFull::Full(user) = value.full_user;
    Ok(user)
}

pub(super) async fn business(client: &Client) -> Result<Reply> {
    let user = full_self(client).await?;
    let (address, point) = user
        .business_location
        .map(|enums::BusinessLocation::Location(value)| {
            let point = match value.geo_point {
                Some(enums::GeoPoint::Point(point)) => GeoPoint::from_raw(&point),
                _ => None,
            };
            (value.address, point)
        })
        .unwrap_or_default();
    let intro = user
        .business_intro
        .map(|enums::BusinessIntro::Intro(value)| Introduction {
            title: value.title,
            description: value.description,
            sticker: value.sticker,
        })
        .unwrap_or_default();
    Ok(Reply::Business(Business {
        intro,
        address,
        point,
        hours: user
            .business_work_hours
            .map(|enums::BusinessWorkHours::Hours(value)| value),
        greeting: user.business_greeting_message.map(|enums::BusinessGreetingMessage::Message(value)| value),
        away: user.business_away_message.map(|enums::BusinessAwayMessage::Message(value)| value),
        sponsored: user.sponsored_enabled,
    }))
}

pub(super) async fn save_address(
    client: &Client,
    address: String,
    location: LocationChange,
) -> Result<Reply> {
    let address = address.trim();
    let geo_point = match location {
        LocationChange::Set(point) => Some(
            types::InputGeoPoint {
                lat: point.latitude(),
                long: point.longitude(),
                accuracy_radius: None,
            }
            .into(),
        ),
        LocationChange::Clear => None,
        LocationChange::Keep => full_self(client)
            .await?
            .business_location
            .and_then(|enums::BusinessLocation::Location(value)| value.geo_point)
            .and_then(|point| match point {
                enums::GeoPoint::Point(value) => Some(
                    types::InputGeoPoint {
                        lat: value.lat,
                        long: value.long,
                        accuracy_radius: value.accuracy_radius,
                    }
                    .into(),
                ),
                _ => None,
            }),
    };
    ensure!(
        client
            .invoke(&functions::account::UpdateBusinessLocation {
                address: (!address.is_empty()).then(|| address.to_owned()),
                geo_point,
            })
            .await?,
        "Telegram не сохранил адрес"
    );
    business(client).await
}

pub(super) async fn business_map(client: &Client, point: GeoPoint) -> Result<Reply> {
    Ok(Reply::BusinessMap { point, image: map_image(client, point, crate::media::presentation::geo::MAP_ZOOM).await? })
}

pub(super) async fn map_image(client: &Client, point: GeoPoint, zoom: i32) -> Result<std::sync::Arc<image::RgbaImage>> {
    let data = super::super::media::download_geo_map(client, &point, zoom, 1024 * 1024).await?;
    let image = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut reader =
            image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        reader.limits(limits);
        Ok(reader.decode()?.into_rgba8())
    })
    .await??;
    Ok(image.into())
}

pub(super) async fn save_intro(
    client: &Client,
    intro: Introduction,
) -> Result<Reply> {
    let Introduction { title, description, sticker } = intro;
    ensure!(
        title.encode_utf16().count() <= 32 && description.encode_utf16().count() <= 70,
        "Превышена длина описания"
    );
    let sticker = sticker.and_then(|document| match document {
            enums::Document::Document(doc) => Some(
                types::InputDocument {
                    id: doc.id,
                    access_hash: doc.access_hash,
                    file_reference: doc.file_reference,
                }
                .into(),
            ),
            _ => None,
        });
    let intro = (!title.is_empty() || !description.is_empty() || sticker.is_some()).then(|| {
        types::InputBusinessIntro {
            title,
            description,
            sticker,
        }
        .into()
    });
    ensure!(
        client
            .invoke(&functions::account::UpdateBusinessIntro { intro })
            .await?,
        "Telegram не сохранил настройки"
    );
    business(client).await
}

pub(super) async fn business_links(client: &Client) -> Result<Reply> {
    let enums::account::BusinessChatLinks::Links(response) = client
        .invoke(&functions::account::GetBusinessChatLinks {})
        .await?;
    Ok(Reply::BusinessLinks(
        response
            .links
            .into_iter()
            .map(|enums::BusinessChatLink::Link(value)| BusinessLink {
                url: value.link,
                title: value.title.unwrap_or_default(),
                message: value.message,
                views: value.views,
            })
            .collect(),
    ))
}

pub(super) async fn subscriptions(client: &Client, session: &grammers_session::storages::SqliteSession, offset: String) -> Result<Reply> {
    let enums::payments::StarsStatus::Status(response) = client
        .invoke(&functions::payments::GetStarsSubscriptions {
            missing_balance: false,
            peer: enums::InputPeer::PeerSelf,
            offset: offset.clone(),
        })
        .await?;
    let names = credits::cache_names(client, session, response.users, response.chats).await;
    let rows = response
        .subscriptions
        .unwrap_or_default()
        .into_iter()
        .map(|enums::StarsSubscription::Subscription(value)| {
            let peer = super::super::peer_id(&value.peer);
            let enums::StarsSubscriptionPricing::Pricing(pricing) = value.pricing;
            Subscription {
                id: value.id,
                peer,
                title: names
                    .get(&peer)
                    .cloned()
                    .unwrap_or_else(|| "Подписка".into()),
                product: value.title.unwrap_or_default(),
                amount: pricing.amount,
                period: pricing.period,
                until: value.until_date,
                canceled: value.canceled,
                bot_canceled: value.bot_canceled,
                missing_balance: value.missing_balance,
                invite_hash: value.chat_invite_hash,
                invoice_slug: value.invoice_slug,
            }
        })
        .collect();
    Ok(Reply::Subscriptions(Subscriptions {
        rows,
        next: response
            .subscriptions_next_offset
            .filter(|next| !next.is_empty() && *next != offset),
    }))
}

pub(super) async fn recipients(client: &Client, search: String, business: Option<&grammers_session::storages::SqliteSession>) -> Result<Reply> {
    use std::collections::HashSet;
    let users = if search.is_empty() {
        use super::super::directory::{Action, execute};
        let response = execute(client, Action::Contacts).await?;
        response
            .peers
            .into_iter()
            .filter_map(|peer| match peer {
                grammers_client::peer::Peer::User(user) => Some(user.raw),
                _ => None,
            })
            .collect::<Vec<_>>()
    } else {
        let enums::contacts::Found::Found(response) = client
            .invoke(&functions::contacts::Search {
                broadcasts: false,
                bots: false,
                q: search.clone(),
                limit: 30,
            })
            .await?;
        let ids: HashSet<_> = response
            .my_results
            .into_iter()
            .chain(response.results)
            .filter_map(|peer| match peer {
                enums::Peer::User(peer) => Some(peer.user_id),
                _ => None,
            })
            .collect();
        response
            .users
            .into_iter()
            .filter(|user| ids.contains(&user.id()))
            .collect()
    };
    if let Some(session) = business && !search.is_empty() {
        automation::cache_users(client,session,&users).await;
    }
    let mut peers = users
        .into_iter()
        .filter_map(|user| {
            let enums::User::User(raw) = &user else {
                return None;
            };
            if raw.deleted
                || (business.is_none() && (raw.bot || raw.id == 777000))
                || raw.is_self
                || raw.access_hash.is_none()
            {
                return None;
            }
            let reference = PeerRef::from(raw);
            let online = matches!(raw.status, Some(enums::UserStatus::Online(_)));
            let flags = crate::telegram::PeerFlags::from(raw);
            let username = raw.username.clone();
            let user = grammers_client::peer::User::from_raw(client, user);
            Some(Recipient {
                flags,
                id: user.id().bot_api_dialog_id()?,
                reference,
                title: user.full_name(),
                username,
                online,
            })
        })
        .collect::<Vec<_>>();
    if search.is_empty() {
        peers.sort_by_cached_key(|peer| peer.title.to_lowercase());
    }
    Ok(Reply::GiftRecipients { search, peers })
}

pub(super) fn gift_text(text: String) -> Result<Option<enums::TextWithEntities>> {
    ensure!(
        text.encode_utf16().count() <= 255,
        "Подпись к подарку слишком длинная"
    );
    Ok((!text.trim().is_empty()).then(|| {
        types::TextWithEntities {
            text,
            entities: vec![],
        }
        .into()
    }))
}

pub(in crate::telegram) async fn stars_form(
    client: &Client,
    invoice: enums::InputInvoice,
    title: String,
    recipient: i64,
    expected: i64,
) -> Result<Reply> {
    let form = client
        .invoke(&functions::payments::GetPaymentForm {
            invoice: invoice.clone(),
            theme_params: None,
        })
        .await?;
    let (id, price) = match form {
        enums::payments::PaymentForm::StarGift(form) => (form.form_id, form.invoice),
        enums::payments::PaymentForm::Stars(form) => (form.form_id, form.invoice),
        _ => bail!("Оплата звёздами сейчас недоступна"),
    };
    let enums::Invoice::Invoice(price) = price;
    let total = price
        .prices
        .into_iter()
        .map(|enums::LabeledPrice::Price(price)| price.amount)
        .try_fold(0i64, i64::checked_add)
        .context("Не удалось проверить сумму платежа")?;
    ensure!(
        price.currency == "XTR" && total > 0 && total == expected,
        "Цена изменилась. Обновите каталог подарков"
    );
    Ok(Reply::GiftForm(GiftForm {
        id,
        invoice,
        title,
        recipient,
        total,
    }))
}

pub(super) async fn gift_artwork(
    client: &Client,
    id: i64,
    document: enums::Document,
) -> Result<Reply> {
    use super::super::{media, stickers};

    let document = media::from_raw_document(document);
    let thumbnail = async {
        stickers::thumbnail(client, &document, 112)
            .await
            .and_then(|decoded| visible_gift_frame(decoded.frames))
    };
    let original = async {
        if document.mime_type() == Some("image/png") {
            let data = media::download_with_limit(client, &document, 256 * 1024)
                .await
                .ok()?;
            let image = image::load_from_memory(&data).ok()?.into_rgba8();
            return visible_gift_frame([image::imageops::thumbnail(&image, 112, 112)]);
        }
        stickers::original(client, &document, 112)
            .await
            .and_then(|(_, decoded)| visible_gift_frame(decoded.frames))
    };
    tokio::pin!(thumbnail, original);
    let image = tokio::select! {
        result = &mut thumbnail => match result {
            Some(image) => Some(image),
            None => original.await,
        },
        result = &mut original => match result {
            Some(image) => Some(image),
            None => thumbnail.await,
        },
    }
    .context("Изображение подарка недоступно")?;
    Ok(Reply::GiftArtwork {
        id,
        image: image.into(),
    })
}

fn visible_gift_frame(
    frames: impl IntoIterator<Item = image::RgbaImage>,
) -> Option<image::RgbaImage> {
    // A legitimate sticker can start on a fully transparent frame. Use the
    // most visible pose for the static catalog rather than caching a blank.
    frames
        .into_iter()
        .map(|frame| {
            let coverage = frame.pixels().filter(|pixel| pixel[3] > 24).count();
            (coverage, frame)
        })
        .filter(|(coverage, _)| *coverage > 0)
        .max_by_key(|(coverage, _)| *coverage)
        .map(|(_, frame)| frame)
}

#[test]
fn gift_sticker_frame_skips_transparent_opening() {
    let blank = image::RgbaImage::new(2, 2);
    let partial = image::RgbaImage::from_fn(2, 2, |x, _| {
        image::Rgba([255, 0, 0, if x == 0 { 0 } else { 255 }])
    });
    let visible = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
    assert_eq!(
        visible_gift_frame([blank.clone(), partial, visible.clone()]),
        Some(visible)
    );
    assert!(visible_gift_frame([blank]).is_none());
}
