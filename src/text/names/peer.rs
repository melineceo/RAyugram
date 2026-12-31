//! Local half of PeerListContent search. The server still receives the original query.
//! Sources: data_peer.cpp::fillNames, core/utils.cpp and lib_ui TextUtilities.
use super::unaccented;
use std::{collections::HashMap, sync::LazyLock};

fn clean(s: &str) -> &str {
    s.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(c as u32,
        0..=31 | 127..=155 | 157..=159 | 8203 | 8232..=8236 | 65024..=65038)
    })
}

pub(crate) fn display_name(first: Option<&str>, last: Option<&str>) -> String {
    let first = clean(first.unwrap_or_default());
    let last = clean(last.unwrap_or_default());
    let title = match (first, last) {
        ("", s) | (s, "") => s.to_owned(),
        (f, l) => format!("{f} {l}"),
    };
    if title.contains(['\n', '\u{9c}']) {
        title.replace(['\n', '\u{9c}'], " ")
    } else {
        title
    }
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_whitespace() || "@-+()[]{}<>,.:!_;\"'\0".contains(c))
        .filter(|s| !s.is_empty())
}

fn translit(name: &str) -> String {
    match name {
        "Александр" | "александр" => return "alexander".into(),
        "Филипп" | "филипп" => return "philip".into(),
        "Гай" | "гай" => return "gai".into(),
        "Ильин" | "ильин" => return "ilyin".into(),
        _ => {}
    }
    // Search words are case-insensitive, but the special pairs are not.
    let mut rest = name.chars().peekable();
    let mut out = String::with_capacity(name.len());
    while let Some(c) = rest.next() {
        let pair = match (c, rest.peek().copied()) {
            ('и', Some('я')) => "ia",
            ('и' | 'ы' | 'Ы', Some('й')) => "y",
            ('к', Some('с')) => "x",
            ('ь', Some('е')) => "ye",
            _ => "",
        };
        if !pair.is_empty() {
            rest.next();
            out.push_str(pair);
            continue;
        }
        out.push_str(match c {
            'А' | 'а' => "a",
            'Б' | 'б' => "b",
            'В' | 'в' => "v",
            'Г' | 'г' | 'Ґ' | 'ґ' => "g",
            'Д' | 'д' => "d",
            'Е' | 'е' | 'Э' | 'э' => "e",
            'Є' | 'є' => "ye",
            'Ё' | 'ё' => "yo",
            'Ж' | 'ж' => "zh",
            'З' | 'з' => "z",
            'И' | 'и' | 'І' | 'і' => "i",
            'Ї' | 'ї' => "yi",
            'Й' => "j",
            'й' | 'Ы' | 'ы' => "y",
            'К' | 'к' => "k",
            'Л' | 'л' => "l",
            'М' | 'м' => "m",
            'Н' | 'н' => "n",
            'О' | 'о' => "o",
            'П' | 'п' => "p",
            'Р' | 'р' => "r",
            'С' | 'с' => "s",
            'Т' | 'т' => "t",
            'У' | 'у' => "u",
            'Ў' | 'ў' => "w",
            'Ф' | 'ф' => "f",
            'Х' | 'х' => "kh",
            'Ц' | 'ц' => "ts",
            'Ч' | 'ч' => "ch",
            'Ш' | 'ш' => "sh",
            'Щ' | 'щ' => "sch",
            'Ю' | 'ю' => "yu",
            'Я' | 'я' => "ya",
            'ъ' | 'ь' => "",
            _ => {
                out.push(c);
                continue;
            }
        });
    }
    out
}

fn layout(letters: &str) -> HashMap<char, char> {
    "qwertyuiop[]asdfghjkl;'zxcvbnm,."
        .chars()
        .zip(letters.chars())
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .collect()
}

/// Store a single string per peer so searches never have to refold every
/// contact when the user moves the selection or a status changes.
#[derive(Clone, Debug)]
pub(crate) struct Index(String);

impl Index {
    pub(crate) fn new<'a>(title: &str, aliases: impl IntoIterator<Item = &'a str>) -> Self {
        static RU: LazyLock<HashMap<char, char>> =
            LazyLock::new(|| layout("йцукенгшщзхъфывапролджэячсмитьбю"));
        static UA: LazyLock<HashMap<char, char>> =
            LazyLock::new(|| layout("йцукенгшщзхїфівапролджєячсмитьбю"));
        let mut index = unaccented(title);
        if index.contains(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')) {
            let latin = translit(&index);
            index.push(' ');
            index.push_str(&latin);
        }
        for alias in aliases {
            if !alias.is_empty() {
                index.push(' ');
                index.push_str(&unaccented(alias));
            }
        }
        // Map the whole string before tokenization: punctuation can be a letter
        // in the other layout (e.g. [] -> хъ).
        let mut index = index.to_lowercase();
        let change = |table: &HashMap<char, char>| {
            index
                .chars()
                .map(|c| table.get(&c).copied().unwrap_or(c))
                .collect::<String>()
        };
        let ru = change(&RU);
        let ua = change(&UA);
        if ru != index {
            index.push(' ');
            index.push_str(&ru);
        }
        if ru != ua {
            index.push(' ');
            index.push_str(&ua);
        }
        Self(unaccented(&index))
    }
}

pub(crate) struct Query(Vec<String>);
impl Query {
    pub(crate) fn new(input: &str) -> Self {
        Self(
            words(&unaccented(&input.trim().to_lowercase()))
                .map(str::to_owned)
                .collect(),
        )
    }
    pub(crate) fn empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(crate) fn matches(&self, index: &Index) -> bool {
        self.0
            .iter()
            .all(|part| words(&index.0).any(|s| s.starts_with(part)))
    }
    pub(crate) fn matches_name<'a>(
        &self,
        title: &str,
        aliases: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        self.empty() || self.matches(&Index::new(title, aliases))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_name_uses_surname_for_empty_first_name() {
        assert_eq!(display_name(Some(" \u{200b}"), Some(" Q\nA ")), "Q A");
        assert_eq!(display_name(Some(" .*  "), None), ".*");
        assert_eq!(display_name(Some("A"), Some("  B  ")), "A B");
    }

    #[test]
    fn local_search_uses_word_prefixes_transliteration_and_layouts() {
        let who = Index::new("Алёксей-Иванов [José]", ["sample_member"]);
        for q in [
            "Иван алекс",
            "ivan ale",
            "@sam mem",
            "JOSE",
            "bdfy",
            "ив-ал",
            "ыфьзд",
            "іфьзд",
            " @ ",
        ] {
            assert!(Query::new(q).matches(&who), "{q}");
        }
        for q in ["петров", "анов", "иван missing", "memb_er", "Jose/Иван"] {
            assert!(!Query::new(q).matches(&who), "{q}");
        }
        assert!(Query::new("Alexander").matches_name("Александр", None));
        assert!(Query::new("petr").matches_name("Пётр", None));
        assert!(Query::new("philip").matches_name("Филипп", None));
        assert!(Query::new("ghbdtn").matches_name("Привет", None));
        assert!(Query::new("foo").matches_name("Канал", ["one", "bar_foo"]));
    }
}
