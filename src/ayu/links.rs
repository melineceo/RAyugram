#![allow(dead_code)]

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AyuLink {
    User { id: i64 },
    Chat { id: i64 },
    Settings { setting: Option<String> },
    Support,
}

impl AyuLink {
    pub fn setting_control_id(&self) -> Option<String> {
        match self {
            Self::Settings {
                setting: Some(setting),
            } => Some(format!("ayu/{setting}")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct AbsoluteUrl<'a> {
    input: &'a str,
    scheme: &'a str,
    authority: &'a str,
    authority_start: usize,
    remainder: &'a str,
}

impl<'a> AbsoluteUrl<'a> {
    fn parse(input: &'a str) -> Option<Self> {
        if input.is_empty()
            || input
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return None;
        }

        let scheme_end = input.find(':')?;
        let scheme = input.get(..scheme_end)?;
        if !valid_scheme(scheme) {
            return None;
        }
        let after_scheme = input.get(scheme_end + 1..)?;
        let authority_start = scheme_end + 1;
        let authority_and_rest = after_scheme.strip_prefix("//")?;
        let authority_start = authority_start + 2;
        let authority_end = authority_and_rest
            .find(['/', '?', '#'])
            .map_or(input.len(), |index| authority_start + index);
        let authority = input.get(authority_start..authority_end)?;
        if authority.is_empty() {
            return None;
        }

        Some(Self {
            input,
            scheme,
            authority,
            authority_start,
            remainder: input.get(authority_end..)?,
        })
    }

    fn path(self) -> &'a str {
        let end = self
            .remainder
            .find(['?', '#'])
            .unwrap_or(self.remainder.len());
        &self.remainder[..end]
    }

    fn query(self) -> Option<&'a str> {
        let start = self.remainder.find('?')? + 1;
        let query = &self.remainder[start..];
        let end = query.find('#').unwrap_or(query.len());
        Some(&query[..end])
    }

    fn has_fragment(self) -> bool {
        self.remainder.contains('#')
    }
}

pub fn parse_ayu_link(input: &str) -> Option<AyuLink> {
    // Core::DeepLinks::SettingsDeepLink appends the translated nested
    // checkbox label literally, including spaces. Accept just our known
    // controls here and leave the generic URL parser strict.
    if let Some(setting) = input.strip_prefix("https://t.me/ayuSettings?s=")
        && nested_setting_name(setting)
    {
        return Some(AyuLink::Settings { setting: Some(setting.to_owned()) });
    }
    let url = AbsoluteUrl::parse(input)?;
    if url.scheme.eq_ignore_ascii_case("tg") {
        return parse_tg_link(url);
    }

    if !url.scheme.eq_ignore_ascii_case("https")
        || !url.authority.eq_ignore_ascii_case("t.me")
        || url.has_fragment()
    {
        return None;
    }

    let path = url.path().trim_start_matches('/');
    if path.eq_ignore_ascii_case("ayuSettings") {
        parse_settings_link(url.query())
    } else {
        None
    }
}

pub(crate) fn valid_public_username(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphabetic()
        && name.as_bytes()[name.len() - 1].is_ascii_alphanumeric()
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

// core/local_url_handlers.cpp routes call invitations before public peer URLs.
// Core::ShowStickerSet and TryConvertUrlToLocal. Set names are
// case-sensitive, even when the URL verb uses a different case.
pub(crate) fn sticker_set(input:&str)->Option<String>{
    let url=AbsoluteUrl::parse(input)?;
    if url.has_fragment(){return None;}
    let (verb,name)=if url.scheme.eq_ignore_ascii_case("tg")&&matches!(url.path(),""|"/"){
        let mut args=url.query()?.split('&');
        let (key,value)=args.next()?.split_once('=')?;
        if !key.eq_ignore_ascii_case("set")||args.any(|kv|kv.split('=').next().is_some_and(|k|k.eq_ignore_ascii_case("set"))){return None;}
        (url.authority,value)
    }else if telegram_web_url(url){
        url.path().strip_prefix('/')?.split_once('/')?
    }else{return None};
    ((verb.eq_ignore_ascii_case("addemoji")||verb.eq_ignore_ascii_case("addstickers"))
        &&!name.is_empty()&&name.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'))).then(||name.to_owned())
}

#[test]
fn only_open_well_formed_sticker_set_urls(){
    for raw in ["https://t.me/addemoji/aBc_1.9","https://telegram.me/addstickers/aBc_1.9?ref=1",
        "TG://ADDEMOJI/?set=aBc_1.9","tg://addstickers?set=aBc_1.9&foo=2"]{
        assert_eq!(sticker_set(raw).as_deref(),Some("aBc_1.9"));
    }
    for raw in ["https://t.me@x.invalid/addstickers/pack","https://t.me/addemoji/name/post",
        "tg://addemoji?set=foo&SET=no","tg://addstickers?set=","tg://addemoji?set=f%20oo"]{
        assert_eq!(sticker_set(raw),None);
    }
}
pub(crate) fn conference_slug(input:&str)->Option<String>{
    let url=AbsoluteUrl::parse(input)?;
    if url.has_fragment(){return None;}
    let slug=if url.scheme.eq_ignore_ascii_case("tg") && url.authority.eq_ignore_ascii_case("call")
        && matches!(url.path(),""|"/"){
        let query=url.query()?;
        let mut args=query.split('&');
        let (key,slug)=args.next()?.split_once('=')?;
        if !key.eq_ignore_ascii_case("slug") || args.any(|kv|kv.split('=').next().is_some_and(|k|k.eq_ignore_ascii_case("slug"))){return None;}
        slug
    }else if telegram_web_url(url){
        let (name,slug)=url.path().strip_prefix('/')?.split_once('/')?;
        if !name.eq_ignore_ascii_case("call"){return None;}
        slug
    }else{return None;};
    (!slug.is_empty() && slug.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'.'|b'_'|b'-'))).then(||slug.to_owned())
}

pub(crate) fn parse_public_peer_url(input: &str) -> Option<(String, Option<i32>, Option<i32>, bool)> {
    let url = AbsoluteUrl::parse(input)?;
    if url.has_fragment() {
        return None;
    }
    if url.scheme.eq_ignore_ascii_case("tg") && url.authority.eq_ignore_ascii_case("resolve") {
        let query = url.query()?;
        if !url.path().is_empty()
            || query.split('&').any(|pair| {
                let key = pair.split('=').next().unwrap_or_default();
                !matches!(key, "domain" | "post" | "profile" | "topic" | "thread")
            })
        {
            return None;
        }
        let name = query_param(query, "domain").filter(|name| valid_public_username(name))?;
        let post = match query_param(query, "post") {
            Some(post) => Some(positive_post(&post)?),
            None => None,
        };
        let topic = query_param(query, "topic").or_else(|| query_param(query, "thread"));
        let topic = match topic {
            Some(topic) => Some(positive_post(&topic)?),
            None => None,
        };
        return Some((name, post, topic, query_param(query, "profile").is_some()));
    }
    let profile = url.query().is_some_and(|query|
        query == "profile" || query.starts_with("profile=") && !query.contains('&'));
    if !telegram_web_url(url) {
        return None;
    }
    let path = url.path().strip_prefix('/')?.trim_end_matches('/');
    let thread = match url.query() {
        Some(query) if !profile => Some(positive_post(query.strip_prefix("thread=")?)?),
        _ => None,
    };
    let (name, post, topic) = match path.split_once('/') {
        Some((name, post)) => {
            let (post, topic) = message_path(post)?;
            (name, Some(post), topic)
        }
        None => (path, None, None),
    };
    if !valid_public_username(name)
        || matches!(name.to_ascii_lowercase().as_str(),
            "addemoji" | "addlist" | "addstickers" | "ayusettings" | "boost" | "c" | "confirmphone"
            | "contact" | "giftcode" | "invoice" | "joinchat" | "login" | "proxy" | "setlanguage"
            | "share" | "socks")
    {
        return None;
    }
    Some((name.to_owned(), post, topic.or(thread), profile))
}

pub(crate) fn parse_private_post_url(input: &str) -> Option<(i64, i32, Option<i32>)> {
    let url = AbsoluteUrl::parse(input)?;
    if url.has_fragment() {
        return None;
    }
    let (channel, post, topic) = if url.scheme.eq_ignore_ascii_case("tg")
        && url.authority.eq_ignore_ascii_case("privatepost")
        && url.path().is_empty()
    {
        let query = url.query()?;
        if query.split('&').any(|pair| {
            !matches!(pair.split_once('=').map(|(key, _)| key), Some("channel" | "post" | "topic" | "thread"))
        }) {
            return None;
        }
        let topic = query_param(query, "topic").or_else(|| query_param(query, "thread"));
        let topic = match topic {
            Some(value) => Some(positive_post(&value)?),
            None => None,
        };
        (query_param(query, "channel")?.parse().ok()?, positive_post(&query_param(query, "post")?)?, topic)
    } else if telegram_web_url(url) {
        let (channel, rest) = url.path().strip_prefix("/c/")?.trim_end_matches('/').split_once('/')?;
        let (post, topic) = message_path(rest)?;
        let thread = match url.query() {
            Some(query) => Some(positive_post(query.strip_prefix("thread=")?)?),
            None => None,
        };
        (channel.parse().ok()?, post, topic.or(thread))
    } else {
        return None;
    };
    let id = grammers_session::types::PeerId::channel(channel)?.bot_api_dialog_id()?;
    Some((id, post, topic))
}

fn telegram_web_url(url: AbsoluteUrl<'_>) -> bool {
    is_web_url(url.input) && ["t.me", "telegram.me", "telegram.dog"]
        .iter().any(|host| url.authority.eq_ignore_ascii_case(host))
}

fn message_path(path: &str) -> Option<(i32, Option<i32>)> {
    match path.split_once('/') {
        Some((topic, post)) => Some((positive_post(post)?, Some(positive_post(topic)?))),
        None => Some((positive_post(path)?, None)),
    }
}

fn positive_post(post: &str) -> Option<i32> {
    post.parse::<i32>().ok().filter(|id| *id > 0)
}

pub fn settings_link(setting: &str) -> Option<String> {
    if !valid_setting_name(setting) {
        return None;
    }
    Some(format!("https://t.me/ayuSettings?s={setting}"))
}

fn parse_tg_link(url: AbsoluteUrl<'_>) -> Option<AyuLink> {
    let path = url.path();
    if !path.is_empty() && path != "/" && !url.authority.eq_ignore_ascii_case("ayu") {
        return None;
    }

    if url.authority.eq_ignore_ascii_case("user") && path.is_empty() {
        return query_param(url.query()?, "id")
            .and_then(parse_positive_id)
            .map(|id| AyuLink::User { id });
    }
    if url.authority.eq_ignore_ascii_case("chat") && path.is_empty() {
        return query_param(url.query()?, "id")
            .and_then(parse_positive_id)
            .map(|id| AyuLink::Chat { id });
    }
    if url.authority.eq_ignore_ascii_case("ayuSettings") && (path.is_empty() || path == "/") {
        return parse_settings_link(url.query());
    }
    if (url.authority.eq_ignore_ascii_case("support")
        || url.authority.eq_ignore_ascii_case("donate"))
        && (path.is_empty() || path == "/")
        && url.query().is_none()
        && !url.has_fragment()
    {
        return Some(AyuLink::Support);
    }
    if url.authority.eq_ignore_ascii_case("ayu") && url.query().is_none() {
        let section = path.trim_start_matches('/');
        if matches!(
            section.to_ascii_lowercase().as_str(),
            "settings" | "preferences" | "prefs"
        ) {
            return Some(AyuLink::Settings { setting: None });
        }
    }
    None
}

fn parse_settings_link(query: Option<&str>) -> Option<AyuLink> {
    let setting = query.and_then(|query| query_param(query, "s"));
    if let Some(setting) = &setting {
        if setting.is_empty() {
            return Some(AyuLink::Settings { setting: None });
        }
        if !valid_setting_name(setting) {
            return None;
        }
    }
    Some(AyuLink::Settings { setting })
}

fn nested_setting_name(setting: &str) -> bool {
    super::settings::checks::find(setting).is_some()
}

fn valid_setting_name(setting: &str) -> bool {
    if nested_setting_name(setting) {
        return true;
    }
    !setting.is_empty()
        && setting.len() <= 128
        && setting
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn parse_positive_id(value: String) -> Option<i64> {
    value.parse::<i64>().ok().filter(|id| *id > 0)
}

fn query_param(query: &str, wanted: &str) -> Option<String> {
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_query_component(key)?.eq_ignore_ascii_case(wanted) {
            return decode_query_component(value);
        }
    }
    None
}

fn decode_query_component(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = hex_value(*bytes.get(index + 1)?)?;
                let low = hex_value(*bytes.get(index + 2)?)?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn is_web_url(input: &str) -> bool {
    let Some(scheme) = url_scheme(input) else {
        return false;
    };
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

pub fn is_unsafe_external_url(input: &str) -> bool {
    const BLOCKED: &[&str] = &[
        "file",
        "smb",
        "nfs",
        "afp",
        "cifs",
        "dav",
        "davs",
        "webdav",
        "search",
        "search-ms",
        "shell",
        "javascript",
        "vbscript",
        "jar",
        "jnlp",
        "jnlps",
        "mk",
        "its",
        "mhtml",
        "hcp",
        "res",
    ];

    let Some(scheme) = url_scheme(input) else {
        return true;
    };
    let scheme = scheme.to_ascii_lowercase();
    scheme.len() < 2 || BLOCKED.contains(&scheme.as_str()) || scheme.starts_with("ms-")
}

fn url_scheme(input: &str) -> Option<&str> {
    let end = input.find(':')?;
    let scheme = &input[..end];
    valid_scheme(scheme).then_some(scheme)
}

fn valid_scheme(scheme: &str) -> bool {
    let mut bytes = scheme.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

pub fn spotify_uri(input: &str) -> Option<String> {
    let with_scheme = input.contains("://");
    let normalized = (!with_scheme).then(|| format!("https://{input}"));
    let url = AbsoluteUrl::parse(normalized.as_deref().unwrap_or(input))?;
    if !is_web_url(url.input) || url.has_fragment() {
        return None;
    }

    let host = url.authority.to_ascii_lowercase();
    let subdomain = host.strip_suffix(".spotify.com")?;
    if subdomain.is_empty()
        || !subdomain
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return None;
    }

    if let Some(query) = url.query()
        && query.strip_prefix("si=").is_none_or(str::is_empty)
    {
        return None;
    }

    let path = url.path().trim_start_matches('/');
    let mut segments = path.split('/');
    let kind = segments.next()?.to_ascii_lowercase();
    if !matches!(
        kind.as_str(),
        "track" | "album" | "artist" | "user" | "playlist"
    ) {
        return None;
    }

    let identifiers = segments.collect::<Vec<_>>();
    if identifiers.is_empty()
        || identifiers.iter().any(|segment| {
            segment.is_empty()
                || !segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
    {
        return None;
    }

    Some(format!("spotify:{kind}:{}", identifiers.join(":")))
}

pub fn better_link_preview(input: &str, enabled: bool) -> String {
    if !enabled {
        return input.to_owned();
    }

    let Some(url) = AbsoluteUrl::parse(input) else {
        return input.to_owned();
    };
    if !is_web_url(url.input) {
        return input.to_owned();
    }

    let host_and_port = url
        .authority
        .rsplit_once('@')
        .map_or(url.authority, |(_, host_and_port)| host_and_port);
    if host_and_port.starts_with('[') {
        return input.to_owned();
    }
    let host = host_and_port
        .rsplit_once(':')
        .map_or(host_and_port, |(host, _)| host);
    if host.is_empty() {
        return input.to_owned();
    }

    let host = host.to_ascii_lowercase();
    let replacement = if host == "twitter.com" || host == "x.com" {
        Some("fixupx.com".to_owned())
    } else if host == "tiktok.com" || host.ends_with(".tiktok.com") {
        Some(host.replace("tiktok.com", "kktiktok.com"))
    } else if host == "reddit.com" || host == "www.reddit.com" {
        Some("vxreddit.com".to_owned())
    } else if host == "instagram.com" || host == "www.instagram.com" {
        Some("kkclip.com".to_owned())
    } else if host == "pixiv.net" || host == "www.pixiv.net" {
        Some("phixiv.net".to_owned())
    } else {
        None
    };

    let Some(replacement) = replacement else {
        return input.to_owned();
    };
    let host_offset = url.authority.len() - host_and_port.len();
    let start = url.authority_start + host_offset;
    let end = start + host.len();
    let mut output = String::with_capacity(input.len() + replacement.len() - host.len());
    output.push_str(&input[..start]);
    output.push_str(&replacement);
    output.push_str(&input[end..]);
    output
}

#[cfg(test)]
#[test]
fn conference_links_keep_the_case_and_reject_other_origins(){
    for input in ["tg://call?slug=aB-0_5.6","tg://call/?slug=aB-0_5.6&foo=1","https://t.me/call/aB-0_5.6","https://telegram.me/call/aB-0_5.6?test=1"]{
        assert_eq!(conference_slug(input).as_deref(),Some("aB-0_5.6"));
    }
    for input in ["tg://call?slug=","tg://call?slug=x&slug=y","https://t.me/call/one/two","https://t.me/call/a%2fb","https://t.me.invalid/call/123","https://t.me@attacker.test/call/123"] {
        assert!(conference_slug(input).is_none(),"{input}");
    }
}
