use std::{collections::HashMap, time::Duration};

use grammers_client::Client;
use grammers_tl_types::{enums::LangPackString, functions::langpack::GetStrings};

const PREMIUM: &[(&str, &str)] = &[
    ("stories", "stories"),
    ("more_upload", "more_upload"),
    ("double_limits", "double_limits"),
    ("business", "business"),
    ("last_seen", "last_seen"),
    ("voice_to_text", "voice_to_text"),
    ("faster_download", "faster_download"),
    ("translations", "translation"),
    ("animated_emoji", "animated_emoji"),
    ("emoji_status", "emoji_status"),
    ("saved_tags", "tags_for_messages"),
    ("peer_colors", "peer_colors"),
    ("wallpapers", "wallpapers"),
    ("profile_badge", "profile_badge"),
    ("message_privacy", "message_privacy"),
    ("advanced_chat_management", "advanced_chat_management"),
    ("no_ads", "no_ads"),
    ("infinite_reactions", "infinite_reactions"),
    ("animated_userpics", "animated_userpics"),
    ("premium_stickers", "premium_stickers"),
    ("effects", "effects"),
    ("todo", "todo_lists"),
    ("no_forwards", "no_forwards"),
    ("ai_compose", "ai_compose"),
    ("rich_formatting", "rich_formatting"),
    ("folder_tags", "filter_tags"),
];

const BUSINESS: &[(&str, &str)] = &[
    ("business_location", "location"),
    ("business_hours", "opening_hours"),
    ("quick_replies", "quick_replies"),
    ("greeting_message", "greeting_messages"),
    ("away_message", "away_messages"),
    ("business_bots", "chatbots"),
    ("business_intro", "chat_intro"),
    ("business_links", "chat_links"),
];

pub(crate) const NEW_BADGE: &str = "lng_premium_summary_new_badge";
const OTHER: &[&str] = &[
    NEW_BADGE,
    "lng_business_title",
    "lng_business_unlocked",
    "lng_business_about",
    "lng_chatbots_warning_title",
    "lng_chatbots_warning_both_text",
    "lng_chatbots_warning_gifts_text",
    "lng_chatbots_warning_stars_text",
    "lng_chatbots_warning_username_text",
];

#[derive(Debug, Default)]
pub struct PromoLabels {
    rows: HashMap<&'static str, [Option<String>; 2]>,
    other: HashMap<&'static str, String>,
}

impl PromoLabels {
    pub(crate) fn row<'a>(&'a self, id: &str, fallback: (&'a str, &'a str)) -> (&'a str, &'a str) {
        let id = if id == "unique_reactions" {
            "infinite_reactions"
        } else {
            id
        };
        self.rows.get(id).map_or(fallback, |[title, about]| {
            (
                title.as_deref().unwrap_or(fallback.0),
                about.as_deref().unwrap_or(fallback.1),
            )
        })
    }

    pub(crate) fn text<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.other.get(key).map_or(fallback, String::as_str)
    }
}

pub(super) async fn load(client: &Client) -> PromoLabels {
    // Match the settings sections' EntryMaps and the app's Russian interface.
    let rows: Vec<_> = [("lng_premium_summary", PREMIUM), ("lng_business", BUSINESS)]
        .into_iter()
        .flat_map(|(prefix, rows)| {
            rows.iter().map(move |&(id, suffix)| {
                (
                    id,
                    [
                        format!("{prefix}_subtitle_{suffix}"),
                        format!("{prefix}_about_{suffix}"),
                    ],
                )
            })
        })
        .collect();
    let keys = rows
        .iter()
        .flat_map(|(_, keys)| keys.iter().cloned())
        .chain(OTHER.iter().map(|&key| key.to_owned()))
        .collect();
    let request = GetStrings {
        lang_pack: "tdesktop".into(),
        lang_code: "ru".into(),
        keys,
    };
    let Ok(Ok(strings)) =
        tokio::time::timeout(Duration::from_secs(4), client.invoke(&request)).await
    else {
        return PromoLabels::default();
    };
    let mut strings: HashMap<_, _> = strings
        .into_iter()
        .filter_map(|string| match string {
            LangPackString::String(value) if !value.value.trim().is_empty() => {
                Some((value.key, value.value))
            }
            _ => None,
        })
        .collect();
    PromoLabels {
        rows: rows
            .into_iter()
            .map(|(id, keys)| (id, keys.map(|key| strings.remove(&key))))
            .collect(),
        other: OTHER
            .iter()
            .filter_map(|&key| Some((key, strings.remove(key)?)))
            .collect(),
    }
}
