//! Telegram's desktop language catalogue is available before authorization too.
//! Language switching is local. No profile or account options are written.
use grammers_client::Client;
use grammers_tl_types::{enums as e, functions::langpack as f};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const NAME: &str = "tdesktop";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub code: String,
    pub name: String,
}
impl Default for Choice {
    fn default() -> Self {
        Self {
            code: "ru".into(),
            name: "Русский".into(),
        }
    }
}
impl Choice {
    pub fn code(&self) -> &str {
        if valid(&self.code) { &self.code } else { "ru" }
    }
}
fn valid(code: &str) -> bool {
    (2..=48).contains(&code.len())
        && code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
#[derive(Clone, Debug)]
pub struct Language {
    pub choice: Choice,
    pub english: String,
    pub base: Option<String>,
}
#[derive(Clone)]
pub enum Request {
    List,
    Load(Language),
}
pub enum Data {
    List(Vec<Language>),
    Loaded(Pack),
}
pub type Reply = Result<Data, String>;

#[derive(Serialize, Deserialize, Debug)]
pub struct Pack {
    pub choice: Choice,
    pub version: i32,
    pub strings: HashMap<String, String>,
    // Exact matches for shared UI captions only. Message content, names,
    // URLs and strings with parameters are never translated here.
    pub labels: HashMap<String, String>,
}
impl Pack {
    #[cfg(test)]
    pub fn russian() -> Self {
        Self {
            choice: Choice::default(),
            version: 0,
            strings: HashMap::new(),
            labels: HashMap::new(),
        }
    }
    fn from_pair(
        choice: Choice,
        version: i32,
        russian: HashMap<String, String>,
        strings: HashMap<String, String>,
    ) -> Self {
        let mut labels = HashMap::new();
        let mut ambiguous = HashSet::new();
        for (key, label) in russian {
            if label.len() > 512 || label.contains(['{', '\n']) {
                continue;
            }
            if let Some(value) = strings.get(&key)
                && !value.contains(['{', '\n'])
                && let Some(previous) = labels.insert(label.clone(), value.clone())
                && &previous != value
            {
                ambiguous.insert(label);
            }
        }
        labels.retain(|s, _| !ambiguous.contains(s));
        Self {
            choice,
            version,
            strings,
            labels,
        }
    }
}

fn catalogue(data: Vec<e::LangPackLanguage>) -> Vec<Language> {
    let mut seen = HashSet::new();
    data.into_iter()
        .filter_map(|e::LangPackLanguage::Language(l)| {
            if !valid(&l.lang_code)
                || l.native_name.trim().is_empty()
                || !seen.insert(l.lang_code.clone())
            {
                return None;
            }
            Some(Language {
                choice: Choice {
                    code: l.lang_code,
                    name: l.native_name,
                },
                english: l.name,
                base: l.base_lang_code.filter(|c| valid(c)),
            })
        })
        .collect()
}
async fn download(client: &Client, code: &str) -> anyhow::Result<(i32, HashMap<String, String>)> {
    anyhow::ensure!(valid(code));
    let e::LangPackDifference::Difference(diff) = client
        .invoke(&f::GetLangPack {
            lang_pack: NAME.into(),
            lang_code: code.to_owned(),
        })
        .await?;
    anyhow::ensure!(diff.lang_code == code && diff.from_version == 0);
    let mut labels = HashMap::new();
    for item in diff.strings {
        if let e::LangPackString::String(s) = item
            && !s.value.trim().is_empty()
        {
            labels.insert(s.key, s.value);
        }
    }
    anyhow::ensure!(!labels.is_empty());
    Ok((diff.version, labels))
}
async fn request(client: &Client, req: Request) -> anyhow::Result<Data> {
    match req {
        Request::List => {
            let list = catalogue(
                client
                    .invoke(&f::GetLanguages {
                        lang_pack: NAME.into(),
                    })
                    .await?,
            );
            anyhow::ensure!(!list.is_empty());
            Ok(Data::List(list))
        }
        Request::Load(lang) => {
            let code = lang.choice.code.as_str();
            let ((_, russian), (version, translations)) =
                tokio::try_join!(download(client, "ru"), download(client, code))?;
            let mut strings = if let Some(base) = lang.base.as_deref().filter(|&b| b != code) {
                download(client, base).await?.1
            } else {
                HashMap::new()
            };
            strings.extend(translations);
            anyhow::ensure!(
                strings.contains_key("lng_language_name")
                    || strings.contains_key("lng_menu_settings")
            );
            Ok(Data::Loaded(Pack::from_pair(
                lang.choice,
                version,
                russian,
                strings,
            )))
        }
    }
}
pub(super) async fn run(
    client: Client,
    request_data: Request,
    mut reply: tokio::sync::oneshot::Sender<Reply>,
) {
    tokio::select! {
        _=reply.closed()=>{},
        result=tokio::time::timeout(std::time::Duration::from_secs(30),request(&client,request_data))=>{
            let result=result.ok().and_then(Result::ok).ok_or_else(||"Не удалось загрузить языковой пакет.".to_string());
            let _=reply.send(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unambiguous_ui_captions_are_mapped() {
        let ru = [
            ("set", "Настройки"),
            ("1", "Войти"),
            ("2", "Войти"),
            ("x", "{user} текст"),
        ];
        let en = [
            ("set", "Settings"),
            ("1", "Log in"),
            ("2", "Join"),
            ("x", "{user} message"),
        ];
        let map = |pairs: [(&str, &str); 4]| {
            pairs
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let p = Pack::from_pair(
            Choice {
                code: "en".into(),
                name: "English".into(),
            },
            1,
            map(ru),
            map(en),
        );
        assert_eq!(
            p.labels.get("Настройки").map(String::as_str),
            Some("Settings")
        );
        assert!(!p.labels.contains_key("Войти") && !p.labels.contains_key("{user} текст"));
        assert_eq!(p.strings["2"], "Join");
        assert!(!valid("../ru") && valid("pt-br"));
    }
}
