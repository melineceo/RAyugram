//! External translation transports. Telegram's built-in provider never enters this module.

use std::{sync::OnceLock, time::Duration};

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;

use crate::{
    ayu::settings::TranslationProvider,
    text::{
        entities::{Entity, EntityKind, TextWithEntities},
        offsets::{Utf16Range, utf16_len},
    },
};

const GOOGLE_URL: &str = "https://translation.googleapis.com/language/translate/v2";
const GOOGLE_KEY: &str = "RAYUGRAM_GOOGLE_TRANSLATE_API_KEY";
const YANDEX_URL: &str = "https://translate.yandex.net/api/v1/tr.json/translate";
const YANDEX_USER_AGENT: &str =
    "ru.yandex.translate/21.15.4.21402814 (Xiaomi Redmi K20 Pro; Android 11)";
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const GOOGLE_BATCH_BYTES: usize = 24 * 1024;
const GOOGLE_BATCH_COUNT: usize = 128;

static CLIENT: OnceLock<Result<Client, reqwest::Error>> = OnceLock::new();
static YANDEX_SESSION: OnceLock<String> = OnceLock::new();

pub async fn translate(
    provider: TranslationProvider,
    language: &str,
    texts: &[TextWithEntities],
) -> Result<Vec<TextWithEntities>> {
    let language = language.trim();
    ensure!(
        !language.is_empty()
            && language.len() <= 35
            && language
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
        "Некорректный язык перевода",
    );
    let mut output = texts.to_vec();
    let indexed = texts
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.text.trim().is_empty())
        .map(|(index, item)| (index, item.text.as_str()))
        .collect::<Vec<_>>();
    if indexed.is_empty() {
        return Ok(output);
    }
    let client = CLIENT
        .get_or_init(|| {
            Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(15))
                .build()
        })
        .as_ref()
        .map_err(|_| anyhow!("Не удалось запустить HTTPS-клиент перевода"))?;

    match provider {
        TranslationProvider::Google => google(client, language, &indexed, &mut output).await?,
        TranslationProvider::Yandex => yandex(client, language, &indexed, &mut output).await?,
        _ => bail!("Выбранный провайдер не поддерживает внешний перевод"),
    }
    Ok(output)
}

#[derive(Deserialize)]
struct GoogleResponse {
    data: GoogleData,
}

#[derive(Deserialize)]
struct GoogleData {
    translations: Vec<GoogleText>,
}

#[derive(Deserialize)]
struct GoogleText {
    #[serde(rename = "translatedText")]
    text: String,
}

async fn google(
    client: &Client,
    language: &str,
    indexed: &[(usize, &str)],
    output: &mut [TextWithEntities],
) -> Result<()> {
    let key = std::env::var(GOOGLE_KEY)
        .ok()
        .filter(|key| !key.trim().is_empty())
        .with_context(|| {
            format!("Укажите ключ Google Cloud Translation в переменной {GOOGLE_KEY}")
        })?;
    let mut remaining = indexed;
    while let Some(first) = remaining.first() {
        ensure!(
            first.1.len() <= GOOGLE_BATCH_BYTES,
            "Сообщение слишком длинное для Google Переводчика"
        );
        let mut bytes = 0;
        let batch = remaining
            .iter()
            .take(GOOGLE_BATCH_COUNT)
            .take_while(|(_, text)| {
                bytes += text.len();
                bytes <= GOOGLE_BATCH_BYTES
            })
            .map(|(_, text)| *text)
            .collect::<Vec<_>>();
        let count = batch.len();
        let request = client
            .post(GOOGLE_URL)
            .header("X-Goog-Api-Key", key.trim())
            .json(&serde_json::json!({"q": batch, "target": language, "format": "text"}));
        let response: GoogleResponse = response_json(request, "Google").await?;
        ensure!(
            response.data.translations.len() == count,
            "Google вернул неполный перевод"
        );
        for ((index, _), translated) in remaining.iter().zip(response.data.translations) {
            let text = html_escape::decode_html_entities(&translated.text);
            ensure!(!text.trim().is_empty(), "Google вернул пустой перевод");
            output[*index] = entities_from_text(text.as_ref());
        }
        remaining = &remaining[count..];
    }
    Ok(())
}

#[derive(Deserialize)]
struct YandexResponse {
    code: u16,
    #[serde(default)]
    text: Vec<String>,
}

async fn yandex(
    client: &Client,
    language: &str,
    indexed: &[(usize, &str)],
    output: &mut [TextWithEntities],
) -> Result<()> {
    let id = YANDEX_SESSION.get_or_init(|| format!("{}-0-0", uuid::Uuid::new_v4().simple()));
    for &(index, text) in indexed {
        let request = client
            .post(YANDEX_URL)
            .query(&[("srv", "android"), ("id", id.as_str())])
            .header(reqwest::header::USER_AGENT, YANDEX_USER_AGENT)
            .form(&[("lang", language), ("text", text)]);
        let response: YandexResponse = response_json(request, "Яндекс").await?;
        ensure!(
            response.code == 200,
            "Яндекс вернул ошибку {}",
            response.code
        );
        let text = response.text.concat();
        ensure!(!text.trim().is_empty(), "Яндекс вернул пустой перевод");
        output[index] = entities_from_text(&text);
    }
    Ok(())
}

async fn response_json<T: serde::de::DeserializeOwned>(
    request: RequestBuilder,
    provider: &str,
) -> Result<T> {
    let mut response = request
        .send()
        .await
        .map_err(|error| error.without_url())
        .with_context(|| format!("Не удалось подключиться к сервису {provider}"))?;
    ensure!(
        response.status().is_success(),
        "{provider} вернул HTTP {}",
        response.status()
    );
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url())?
    {
        ensure!(
            body.len() + chunk.len() <= MAX_RESPONSE_BYTES,
            "Ответ {provider} слишком большой"
        );
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).with_context(|| format!("Некорректный ответ {provider}"))
}

fn entities_from_text(text: &str) -> TextWithEntities {
    let text = text.trim();
    let mut result = TextWithEntities::plain(text);
    let mut utf16_offset = 0;
    for token in text.split_inclusive(char::is_whitespace) {
        let start_trimmed = token.trim_start_matches(['"', '\'', '`', '«', '(', '[', '{', '<']);
        let trimmed = start_trimmed
            .trim_end_matches(|c: char| c.is_whitespace() || ".,;!?:\"'»)]}>".contains(c));
        let leading = token.len() - start_trimmed.len();
        if !trimmed.is_empty()
            && let Some(kind) = entity_kind(trimmed)
        {
            result.entities.push(Entity::new(
                kind,
                Utf16Range::new(
                    utf16_offset + utf16_len(&token[..leading]),
                    utf16_len(trimmed),
                ),
            ));
        }
        utf16_offset += utf16_len(token);
    }
    result
}

fn entity_kind(token: &str) -> Option<EntityKind> {
    let ascii_word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    if let Some(username) = token.strip_prefix('@') {
        return (username.len() <= 32 && ascii_word(username)).then_some(EntityKind::Mention);
    }
    if let Some(tag) = token.strip_prefix('#') {
        return (!tag.is_empty() && tag.chars().all(|c| c.is_alphanumeric() || c == '_'))
            .then_some(EntityKind::Hashtag);
    }
    if let Some(command) = token.strip_prefix('/') {
        let valid = match command.split_once('@') {
            Some((name, bot)) => ascii_word(name) && ascii_word(bot),
            None => ascii_word(command),
        };
        return valid.then_some(EntityKind::BotCommand);
    }
    let candidate = token
        .strip_prefix("www.")
        .map(|_| format!("https://{token}"));
    let url = reqwest::Url::parse(candidate.as_deref().unwrap_or(token)).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(EntityKind::Url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::offsets::Utf16Map;

    #[test]
    fn translated_entities_use_utf16_offsets_and_exclude_surrounding_punctuation() {
        let text = entities_from_text("🙂 (@telegram), #Привет /start@bot https://telegram.org/.");
        text.validate().unwrap();
        let map = Utf16Map::new(&text.text);
        let recognized = text
            .entities
            .iter()
            .map(|entity| (&entity.kind, map.slice(entity.range).unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(
            recognized,
            [
                (&EntityKind::Mention, "@telegram"),
                (&EntityKind::Hashtag, "#Привет"),
                (&EntityKind::BotCommand, "/start@bot"),
                (&EntityKind::Url, "https://telegram.org/"),
            ]
        );
    }

    #[test]
    fn translation_response_parsers_keep_text_and_support_plain_text_entities() {
        let google: GoogleResponse =
            serde_json::from_str(r#"{"data":{"translations":[{"translatedText":"A &amp; B"}]}}"#)
                .unwrap();
        assert_eq!(
            html_escape::decode_html_entities(&google.data.translations[0].text),
            "A & B"
        );
        let yandex: YandexResponse =
            serde_json::from_str(r#"{"code":200,"text":["Привет","!"]}"#).unwrap();
        assert_eq!(yandex.text.concat(), "Привет!");
    }
}
