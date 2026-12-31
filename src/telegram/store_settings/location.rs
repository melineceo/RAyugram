use super::*;
use tl::{enums, functions, types};

pub(super) async fn address(client: &Client, point: GeoPoint) -> Result<Reply> {
    let enums::help::AppConfig::Config(config) = client
        .invoke(&functions::help::GetAppConfig { hash: 0 })
        .await?
    else {
        bail!("Настройки определения адреса недоступны");
    };
    fn member(object: enums::Jsonvalue, key: &str) -> Option<enums::Jsonvalue> {
        let enums::Jsonvalue::JsonObject(object) = object else {
            return None;
        };
        object
            .value
            .into_iter()
            .find_map(|enums::JsonobjectValue::JsonObjectValue(row)| {
                (row.key == key).then_some(row.value)
            })
    }
    let Some(enums::Jsonvalue::JsonString(token)) = member(config.config, "tdesktop_config_map")
        .and_then(|config| member(config, "bgeo"))
        .filter(
            |token| matches!(token, enums::Jsonvalue::JsonString(value) if !value.value.is_empty()),
        )
    else {
        bail!("Telegram не прислал настройки определения адреса");
    };
    let mut url = reqwest::Url::parse("https://api.mapbox.com/search/geocode/v6/reverse")?;
    url.query_pairs_mut()
        .append_pair("longitude", &point.longitude().to_string())
        .append_pair("latitude", &point.latitude().to_string())
        .append_pair("language", "ru")
        .append_pair("access_token", &token.value);
    let unavailable = || anyhow::anyhow!("Не удалось определить адрес на карте");
    let mut response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(7))
        .build()?
        .get(url)
        .header(reqwest::header::REFERER, "http://desktop-app-resource/")
        .send()
        .await
        .map_err(|_| unavailable())?
        .error_for_status()
        .map_err(|_| unavailable())?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        ensure!(
            body.len() + chunk.len() <= 256 * 1024,
            "Слишком большой ответ карты"
        );
        body.extend_from_slice(&chunk);
    }
    let json: serde_json::Value = serde_json::from_slice(&body)?;
    let address = address_from_features(&json).context("Карта не вернула адрес точки")?;
    Ok(Reply::BusinessMapAddress(address))
}

fn address_from_features(json: &serde_json::Value) -> Option<String> {
    let features = json["features"].as_array()?;
    let context = &features.first()?["properties"]["context"];
    let name_for = |key: &str| {
        context[key]["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .or_else(|| {
                features.iter().find_map(|feature| {
                    let properties = &feature["properties"];
                    if properties["feature_type"].as_str() == Some(key) {
                        properties["name"].as_str().filter(|name| !name.is_empty())
                    } else {
                        None
                    }
                })
            })
    };
    let address = [&["neighborhood"][..], &["place", "region"], &["country"]]
        .into_iter()
        .filter_map(|keys| keys.iter().find_map(|key| name_for(key)))
        .collect::<Vec<_>>()
        .join(", ");
    (!address.is_empty()).then_some(address)
}

#[test]
fn region_and_country_can_arrive_as_separate_reverse_geocoding_features() {
    let result = serde_json::json!({ "features": [
        { "properties": { "feature_type": "region", "name": "Москва" } },
        { "properties": { "feature_type": "country", "name": "Россия" } }
    ] });
    assert_eq!(
        address_from_features(&result).as_deref(),
        Some("Москва, Россия")
    );
    assert_eq!(
        address_from_features(&serde_json::json!({ "features": [] })),
        None
    );
}

pub(super) async fn venues(client: &Client, point: GeoPoint, text: String) -> Result<Reply> {
    let enums::Config::Config(config) = client.invoke(&functions::help::GetConfig {}).await?;
    let username = config
        .venue_search_username
        .as_deref()
        .filter(|name| !name.is_empty())
        .context("Telegram не указал бота поиска мест")?;
    let grammers_client::peer::Peer::User(bot) = client
        .resolve_username(username)
        .await?
        .context("Бот поиска мест недоступен")?
    else {
        bail!("Бот поиска мест недоступен");
    };
    let enums::User::User(raw) = bot.raw else {
        bail!("Бот поиска мест недоступен");
    };
    ensure!(
        raw.bot && raw.bot_inline_geo,
        "Бот Telegram не поддерживает поиск мест"
    );
    let bot = types::InputUser {
        user_id: raw.id,
        access_hash: raw.access_hash.context("Бот поиска мест недоступен")?,
    }
    .into();
    let enums::messages::BotResults::Results(result) = client
        .invoke(&functions::messages::GetInlineBotResults {
            bot,
            peer: enums::InputPeer::Empty,
            geo_point: Some(
                types::InputGeoPoint {
                    lat: point.latitude(),
                    long: point.longitude(),
                    accuracy_radius: None,
                }
                .into(),
            ),
            query: text,
            offset: String::new(),
        })
        .await?;
    let places = result
        .results
        .into_iter()
        .filter_map(|row| {
            let message = match row {
                enums::BotInlineResult::Result(value) => value.send_message,
                enums::BotInlineResult::BotInlineMediaResult(value) => value.send_message,
            };
            let enums::BotInlineMessage::MediaVenue(place) = message else {
                return None;
            };
            let enums::GeoPoint::Point(point) = place.geo else {
                return None;
            };
            Some(Venue {
                point: GeoPoint::from_raw(&point)?,
                title: place.title,
                address: place.address,
            })
        })
        .collect();
    Ok(Reply::BusinessVenues(places))
}
