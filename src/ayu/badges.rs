//! Public AyuGram badge directory (ayu/utils/rc_manager.cpp).
//! One anonymous download shared across sessions. Lookups never leave this process.
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const PRIMARY: &str = "https://update.ayugram.one/rc/current/desktop2";
const FALLBACK: &str = "https://api.exteragram.app/api/v1/profiles/compact";
const LIMIT: usize = 2 * 1024 * 1024;
// The offline defaults are the public IDs bundled by AyuGram, not account data.
const BUILTIN: &[i64] = &[
    139303278, 168769611, 668557709, 880708503, 963080346, 1156270028, 1282540315, 1348136086,
    1374434073, 1752394339, 1773117711, 2135966128, 5079320635, 5118627360, 5184725450, 5330087923,
    5800413909, 6007644928, 7380551229, 7738913005, 7818249287, 8083933640, 8512951856, 1172503281,
    1434550607, 1524581881, 1559501352, 1571726392, 1632728092, 1725670701, 1754537498, 1794457129,
    1815864846, 1877362358, 1905581924, 1947958814, 1976430343, 2130395384, 2331068091, 2401498637,
    2562664432, 2564770112, 2685666919, 3116497667, 3212977677, 3572293253,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Badge {
    Official,
    Supporter,
    Custom {
        document: i64,
        text: Arc<str>,
        developer: bool,
    },
}

impl Badge {
    pub(crate) fn document(&self) -> Option<i64> {
        if let Self::Custom { document, .. } = self {
            Some(*document)
        } else {
            None
        }
    }
}

#[derive(Clone)]
pub(crate) struct Support {
    pub(crate) username: String,
    pub(crate) usd: String,
    pub(crate) ton: String,
    pub(crate) rub: String,
}

impl Default for Support {
    // RCManager's defaults before the public directory has arrived.
    fn default()->Self{Self{username:"ayugramOwner".into(),usd:"5.00".into(),ton:"3.50".into(),rub:"386".into()}}
}

struct Directory {
    official: HashSet<i64>,
    supporters: HashSet<i64>,
    custom: HashMap<i64, (i64, Arc<str>)>,
    support: Support,
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|&id| id != 0)
}

fn parse(bytes: &[u8]) -> Option<Directory> {
    if bytes.len() > LIMIT {
        return None;
    }
    let data: Value = serde_json::from_slice(bytes).ok()?;
    let root = data.as_object()?;
    if ![
        "developers",
        "officialChannels",
        "supporters",
        "supporterChannels",
        "customBadges",
    ]
    .iter()
    .any(|key| root.get(*key).is_some_and(Value::is_array))
    {
        return None;
    }
    let list = |key: &str| {
        root.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let official = list("developers")
        .chain(list("officialChannels"))
        .filter_map(number)
        .collect();
    let supporters = list("supporters")
        .chain(list("supporterChannels"))
        .filter_map(number)
        .collect();
    let custom = list("customBadges")
        .filter_map(|entry| {
            let id = number(&entry["id"])?;
            let badge = &entry["badge"];
            let document = number(&badge["documentId"])?;
            let text = badge["text"]
                .as_str()
                .filter(|s| s.len() <= 4096)
                .unwrap_or_default();
            Some((id, (document, Arc::from(text))))
        })
        .collect();
    // Only a Telegram username is accepted for the local profile link. Never
    // execute URLs, scripts or markup from badge descriptions.
    let defaults=Support::default();
    let username = data["donateUsername"]
        .as_str()
        .map(|s| s.trim_start_matches('@'))
        .filter(|s| {
            (5..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .unwrap_or(&defaults.username)
        .to_owned();
    let amount = |key: &str, default: &str| {
        data[key]
            .as_str()
            .filter(|s| {
                s.len() <= 14
                    && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    && s.parse::<f64>().is_ok_and(|v| v > 0.)
            })
            .unwrap_or(default)
            .to_owned()
    };
    Some(Directory {
        official,
        supporters,
        custom,
        support: Support {
            username,
            usd: amount("donateAmountUsd", &defaults.usd),
            ton: amount("donateAmountTon", &defaults.ton),
            rub: amount("donateAmountRub", &defaults.rub),
        },
    })
}

impl Directory {
    fn lookup(&self, id: i64) -> Option<Badge> {
        let developer = self.official.contains(&id);
        if let Some((document, text)) = self.custom.get(&id) {
            Some(Badge::Custom {
                document: *document,
                text: text.clone(),
                developer,
            })
        } else if developer {
            Some(Badge::Official)
        } else {
            self.supporters.contains(&id).then_some(Badge::Supporter)
        }
    }
}

async fn download(client: &reqwest::Client, url: &'static str) -> Option<Directory> {
    let mut r = client.get(url).send().await.ok()?;
    if !r.status().is_success() || r.content_length().is_some_and(|size| size > LIMIT as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.ok()? {
        if chunk.len() > LIMIT - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    parse(&bytes)
}

async fn refresh(fallback: bool) -> Option<(Directory, bool)> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt|{
            if attempt.url().scheme()=="https" && attempt.previous().len()<5 {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .ok()?;
    if !fallback && let Some(data) = download(&client, PRIMARY).await {
        return Some((data, false));
    }
    download(&client, FALLBACK).await.map(|data| (data, true))
}

#[derive(Default)]
struct Cache {
    next: Option<Instant>,
    data: Option<Directory>,
    fallback: bool,
}
fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Start once the session is visible. Do not block drawing, spawn
/// multiple loads for multiple accounts or discard valid data on an outage.
pub(crate) fn request(repaint: impl FnOnce() + Send + 'static) {
    if cfg!(test) {
        return;
    }
    let fallback = {
        let Ok(mut c) = cache().lock() else {
            return;
        };
        let now = Instant::now();
        if c.next.is_some_and(|t| t > now) {
            return;
        }
        c.next = Some(now + Duration::from_secs(3600));
        c.fallback
    };
    let _ = std::thread::Builder::new()
        .name("ayu-badges".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let Some((data, fallback)) = runtime.block_on(refresh(fallback)) else {
                return;
            };
            if let Ok(mut c) = cache().lock() {
                c.data = Some(data);
                c.fallback = fallback;
            }
            repaint();
        });
}

pub(crate) fn lookup(id: i64) -> Option<Badge> {
    if let Ok(c) = cache().lock()
        && let Some(data) = &c.data
    {
        return data.lookup(id);
    }
    BUILTIN.contains(&id).then_some(Badge::Official)
}
// Eligibility uses the actual directory lists, independent of the visible
// badge, which may have been replaced by a custom emoji.
pub(crate) fn supporting_account(id:i64) -> bool {
    if let Ok(cache) = cache().lock() && let Some(data) = &cache.data {
        data.official.contains(&id) || data.supporters.contains(&id)
    } else {
        BUILTIN.contains(&id)
    }
}

pub(crate) fn support() -> Option<Support> {
    Some(cache().lock().ok()?.data.as_ref()?.support.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_bare_ids_and_gives_custom_badges_priority() {
        let d=parse(br#"{"developers":[1,2],"officialChannels":["3"],"supporters":["1",2,4],"supporterChannels":[5],
          "customBadges":[{"id":"1","badge":{"documentId":"9007199254740997","text":"description"}},
           {"id":5,"badge":{"documentId":0}},{"id":6,"badge":{"documentId":7}}]}"#).unwrap();
        assert_eq!(
            d.lookup(1),
            Some(Badge::Custom {
                document: 9007199254740997,
                text: "description".into(),
                developer: true
            })
        );
        for id in [2, 3] {
            assert_eq!(d.lookup(id), Some(Badge::Official));
        }
        for id in [4, 5] {
            assert_eq!(d.lookup(id), Some(Badge::Supporter));
        }
        assert_eq!(d.lookup(6).unwrap().document(), Some(7));
        assert_eq!(d.lookup(99), None);
    }
    #[test]
    fn rejects_error_pages_and_external_links() {
        for bytes in [
            b"[]".as_slice(),
            b"not json",
            br#"{"error":"invalid"}"#,
            &vec![0; LIMIT + 1],
        ] {
            assert!(parse(bytes).is_none());
        }
        let d=parse(br#"{"developers":[],"donateUsername":"https://invalid.example","donateAmountUsd":"not money"}"#).unwrap();
        assert_eq!(d.support.username, "ayugramOwner");
        assert_eq!(d.support.usd, "5.00");
    }
}
