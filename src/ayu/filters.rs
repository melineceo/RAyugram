use crate::{
    ayu::settings::AyuSettings,
    model::{Chat, MediaKind, Message},
    text::{entities::EntityKind, offsets::Utf16Map},
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, VecDeque},
    hash::{Hash, Hasher},
};
// Match the AyuGram text filter without changing Telegram entity offsets.
// Word joiners replace UTF-16 code units, including both halves of non-BMP marks.
pub(crate) fn display_text(value: &str, enabled: bool) -> std::borrow::Cow<'_, str> {
    use std::{borrow::Cow, sync::LazyLock};
    if !enabled || value.is_ascii() {
        return Cow::Borrowed(value);
    }
    static ZALGO: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\p{Mn}{3,}|[\x{202A}-\x{202E}\x{2066}-\x{2069}\x{200E}\x{200F}\x{061C}]")
            .expect("AyuGram Zalgo pattern")
    });
    ZALGO.replace_all(value, |m: &regex::Captures<'_>| "\u{2060}".repeat(m[0].encode_utf16().count()))
}

#[test]
fn zalgo_preserves_short_marks_and_telegram_entity_offsets() {
    let original = "а\u{301}\u{302} 🐈\u{301}\u{302}\u{e0100}\u{202e} link";
    let clean = display_text(original, true);
    assert_eq!(clean, format!("а\u{301}\u{302} 🐈{} link", "\u{2060}".repeat(5)));
    assert_eq!(original.encode_utf16().count(), clean.encode_utf16().count());
    assert_eq!(display_text(original, false), original);
    assert_eq!(display_text("❤️ и 👩‍💻", true), "❤️ и 👩‍💻");
}

mod metadata;
pub use metadata::{MessageMeta, metadata};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub id: Vec<u8>,
    pub text: String,
    pub enabled: bool,
    pub insensitive: bool,
    pub reversed: bool,
    pub dialog: Option<i64>,
    pub excluded: BTreeSet<i64>,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            id: vec![],
            text: String::new(),
            enabled: true,
            insensitive: false,
            reversed: false,
            dialog: None,
            excluded: BTreeSet::new(),
        }
    }
}
#[derive(Clone, Debug)]
pub enum Change {
    Save(Rule),
    Delete(Vec<u8>),
    Replace { before: Vec<Rule>, after: Vec<Rule> },
}

#[cfg(windows)]
mod backend {
    use std::ptr::NonNull;
    use windows_sys::Win32::Globalization::*;
    pub struct Pattern(NonNull<URegularExpression>);
    impl Drop for Pattern {
        fn drop(&mut self) {
            unsafe {
                uregex_close(self.0.as_ptr());
            }
        }
    }
    impl Pattern {
        pub fn compile(s: &str, insensitive: bool) -> Result<Self, String> {
            if s.trim().is_empty() {
                return Err("Введите непустое выражение.".into());
            }
            let utf = s.encode_utf16().collect::<Vec<_>>();
            let mut status = 0;
            let flags = UREGEX_MULTILINE
                | if insensitive {
                    UREGEX_CASE_INSENSITIVE
                } else {
                    0
                };
            // ICU copies the expression. A compiled handle is owned by Pattern.
            let raw = unsafe {
                uregex_open(
                    utf.as_ptr(),
                    utf.len() as i32,
                    flags as u32,
                    std::ptr::null_mut(),
                    &mut status,
                )
            };
            let pattern = NonNull::new(raw).map(Self);
            if status > 0 || pattern.is_none() {
                let name = unsafe { std::ffi::CStr::from_ptr(u_errorName(status).cast()) }
                    .to_string_lossy();
                return Err(format!("Ошибка регулярного выражения: {name}"));
            }
            Ok(pattern.unwrap())
        }
        pub fn matches(&self, text: &str) -> Option<bool> {
            let text = text.encode_utf16().collect::<Vec<_>>();
            let mut status = 0;
            // Each matcher owns its state and is closed before its borrowed UTF-16 text.
            let matcher = Self(NonNull::new(unsafe {
                uregex_clone(self.0.as_ptr(), &mut status)
            })?);
            unsafe {
                uregex_setTimeLimit(matcher.0.as_ptr(), 20, &mut status);
                uregex_setStackLimit(matcher.0.as_ptr(), 1024 * 1024, &mut status);
                uregex_setText(
                    matcher.0.as_ptr(),
                    text.as_ptr(),
                    text.len() as i32,
                    &mut status,
                );
                let found = uregex_find(matcher.0.as_ptr(), 0, &mut status);
                (status <= 0).then_some(found != 0)
            }
        }
    }
}
#[cfg(not(windows))]
mod backend {
    pub struct Pattern(regex::Regex);
    impl Pattern {
        pub fn compile(s: &str, insensitive: bool) -> Result<Self, String> {
            if s.trim().is_empty() {
                return Err("Введите непустое выражение.".into());
            }
            regex::RegexBuilder::new(s)
                .case_insensitive(insensitive)
                .multi_line(true)
                .build()
                .map(Self)
                .map_err(|e| e.to_string())
        }
        pub fn matches(&self, text: &str) -> Option<bool> {
            Some(self.0.is_match(text))
        }
    }
}
pub fn validate(rule: &Rule) -> Result<(), String> {
    backend::Pattern::compile(&rule.text, rule.insensitive).map(drop)
}
pub fn ayu_id(id: i64) -> i64 {
    let Some(peer) = grammers_session::types::PeerId::from_bot_api_dialog_id(id) else {
        return id;
    };
    let bare = peer.bare_id().unwrap_or(id);
    if id < 0 { -bare } else { bare }
}
#[derive(Default)]
pub struct Engine {
    blocked_users: BTreeSet<i64>,
    pub rules: Vec<Rule>,
    compiled: Vec<(usize, backend::Pattern)>,
    cache: RefCell<HashMap<(i64, i32), (u64, bool)>>,
}
impl Engine {
    pub(crate) fn is_blocked(&self, id:i64)->bool {self.blocked_users.contains(&id)}

    pub fn update_blocked(&mut self, id:i64, blocked:bool) {
        if id<=0 {return;}
        if blocked {self.blocked_users.insert(id);}
        else {self.blocked_users.remove(&id);}
    }

    pub fn set_blocked(&mut self, ids: impl IntoIterator<Item = i64>) {
        self.blocked_users = ids.into_iter().filter(|id| *id > 0).collect();
    }

    pub fn replace(&mut self, rules: Vec<Rule>) {
        self.compiled = rules
            .iter()
            .enumerate()
            .filter(|(_, r)| r.enabled)
            .filter_map(|(i, r)| {
                backend::Pattern::compile(&r.text, r.insensitive)
                    .ok()
                    .map(|p| (i, p))
            })
            .collect();
        self.rules = rules;
        self.cache.get_mut().clear();
    }
    pub fn hidden(
        &self,
        settings: &AyuSettings,
        chat: &Chat,
        messages: &VecDeque<Message>,
    ) -> BTreeSet<i32> {
        if !settings.filters_enabled {
            return BTreeSet::new();
        }
        let did = ayu_id(chat.id);
        let patterns = self
            .compiled
            .iter()
            .filter(|(i, _)| {
                let r = &self.rules[*i];
                r.dialog.is_none_or(|id| id == did) && !r.excluded.contains(&did)
            })
            .collect::<Vec<_>>();
        let regex = (settings.filters_enabled_in_chats || chat.broadcast) && !patterns.is_empty();
        let mut hidden = BTreeSet::new();
        let use_blocked = settings.hide_from_blocked && !self.blocked_users.is_empty();
        if !regex && !use_blocked && settings.shadow_ban_ids.is_empty() {
            return hidden;
        }
        let mut groups: HashMap<i64, String> = HashMap::new();
        if regex {
            for m in messages {
                if let Some(group) = m.grouped_id {
                    let s = extract(m);
                    if !s.is_empty() {
                        let text = groups.entry(group).or_default();
                        text.push_str(&s);
                        text.push('\n');
                    }
                }
            }
        }
        let mut cache = self.cache.borrow_mut();
        if cache.len() > 80_000 {
            cache.clear();
        }
        for m in messages {
            if m.outgoing {
                continue;
            }
            let sender = m.sender_id.unwrap_or(chat.id);
            let blocked = |id| {
                (use_blocked && self.blocked_users.contains(&id))
                    || (!settings.shadow_ban_ids.is_empty() && settings.is_shadow_banned(ayu_id(id)))
            };
            if sender != chat.id
                && (blocked(sender) || m.forwarded_from.as_ref().and_then(|f| f.peer_id).is_some_and(blocked))
            {
                hidden.insert(m.id);
                continue;
            }
            if !regex {
                continue;
            }
            let mut text = m
                .grouped_id
                .and_then(|g| groups.get(&g))
                .cloned()
                .unwrap_or_else(|| extract(m));
            text.push_str(&m.filter_meta.buttons);
            let kind = m.filter_meta.kind.unwrap_or_else(|| message_type(m));
            text.push_str(&format!("\n<type>{kind}</type>"));
            let fingerprint = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                text.hash(&mut h);
                h.finish()
            };
            let entry = cache
                .entry((chat.id, m.id))
                .or_insert((!fingerprint, false));
            if entry.0 != fingerprint {
                *entry = (
                    fingerprint,
                    patterns.iter().any(|(i, p)| {
                        p.matches(&text)
                            .is_some_and(|found| found != self.rules[*i].reversed)
                    }),
                );
            }
            if entry.1 {
                hidden.insert(m.id);
            }
        }
        hidden
    }
}
fn extract(m: &Message) -> String {
    if m.is_service || m.filter_meta.empty_original {
        return String::new();
    }
    let mut result = m.formatted.text.clone();
    let mut map = None;
    for e in &m.formatted.entities {
        let url = match &e.kind {
            EntityKind::TextUrl { url } => Some(url.as_str()),
            EntityKind::Url => {
                let map = map.get_or_insert_with(|| Utf16Map::new(&m.formatted.text));
                map.range_to_utf8(e.range)
                    .ok()
                    .and_then(|range| m.formatted.text.get(range))
            }
            _ => None,
        };
        if let Some(url) = url {
            result.push('\n');
            result.push_str(url);
        }
    }
    result.trim().to_owned()
}
fn message_type(m: &Message) -> i32 {
    let Some(media) = &m.media else {
        return if m.is_service { 10 } else { 0 };
    };
    if media.geo.is_some() {
        return 4;
    }
    match media.kind {
        MediaKind::Photo => 1,
        MediaKind::Video if media.round => 5,
        MediaKind::Video => 3,
        MediaKind::Audio if media.voice_waveform.is_some() => 2,
        MediaKind::Audio => 14,
        MediaKind::Gif => 8,
        MediaKind::Sticker => 13,
        MediaKind::Document => 9,
    }
}
