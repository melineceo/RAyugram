//! The same local system dictionaries as Telegram/lib_spellcheck on Windows.
//! All COM objects are created, used and destroyed on the checker thread.
use super::{Change, Utf16Range};
use windows::{
    Win32::{
        Foundation::S_OK,
        Globalization::{
            CORRECTIVE_ACTION_GET_SUGGESTIONS, CORRECTIVE_ACTION_REPLACE, GetUserDefaultLocaleName,
            GetUserPreferredUILanguages, ISpellChecker, ISpellChecker2, ISpellCheckerFactory,
            MUI_LANGUAGE_NAME, SpellCheckerFactory,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
    },
    core::{HSTRING, Interface, PWSTR},
};

fn languages() -> Vec<String> {
    let mut result = Vec::new();
    let mut locale = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut locale) };
    if n > 1 {
        result.push(String::from_utf16_lossy(&locale[..n as usize - 1]));
    }
    let spelling = std::env::var_os("APPDATA").and_then(|p| {
        std::fs::read_dir(
            std::path::PathBuf::from(p)
                .join("Microsoft")
                .join("Spelling"),
        )
        .ok()
    });
    if let Some(entries) = spelling {
        // Only language names, never the contents of a user dictionary.
        let mut names = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|f| f.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| s.len() < 85 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            .collect::<Vec<_>>();
        names.sort();
        result.extend(names);
    } else {
        let (mut count, mut size) = (0, 0);
        unsafe {
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size).is_ok()
                && (1..=65536).contains(&size)
            {
                let mut buf = vec![0u16; size as usize];
                if GetUserPreferredUILanguages(
                    MUI_LANGUAGE_NAME,
                    &mut count,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut size,
                )
                .is_ok()
                {
                    result.extend(
                        buf.split(|&u| u == 0)
                            .filter(|s| !s.is_empty())
                            .map(String::from_utf16_lossy),
                    );
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    result.retain(|s| seen.insert(s.to_ascii_lowercase()));
    result
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) struct Checker {
    dictionaries: Vec<(String, ISpellChecker)>,
    _apartment: Apartment,
}

impl Checker {
    pub(super) fn new() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = Apartment;
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let dictionaries = languages()
                .into_iter()
                .filter_map(|lang| {
                    let tag = HSTRING::from(&lang);
                    if !factory.IsSupported(&tag).ok()?.as_bool() {
                        return None;
                    }
                    let checker = factory.CreateSpellChecker(&tag).ok()?;
                    Some((lang, checker))
                })
                .collect::<Vec<_>>();
            (!dictionaries.is_empty()).then_some(Self {
                dictionaries,
                _apartment: apartment,
            })
        }
    }

    pub(super) fn check(&self, text: &str, word: bool) -> Vec<Utf16Range> {
        let mut result: Option<Vec<Utf16Range>> = None;
        let normalized = HSTRING::from(text.replace('’', "'").replace('\0', " "));
        for (lang, checker) in &self.dictionaries {
            let Ok(errors) = (unsafe {
                if word || lang.starts_with("fa-") {
                    checker.Check(&normalized)
                } else {
                    checker.ComprehensiveCheck(&normalized)
                }
            }) else {
                continue;
            };
            let mut ranges = Vec::new();
            loop {
                let mut value = None;
                if unsafe { errors.Next(&mut value) } != S_OK {
                    break;
                }
                let Some(value) = value else { break };
                let (Ok(start), Ok(length), Ok(action)) =
                    (unsafe { (value.StartIndex(), value.Length(), value.CorrectiveAction()) })
                else {
                    continue;
                };
                if length == 0
                    || !matches!(
                        action,
                        CORRECTIVE_ACTION_GET_SUGGESTIONS | CORRECTIVE_ACTION_REPLACE
                    )
                {
                    continue;
                }
                let range = Utf16Range::new(start as usize, length as usize);
                if result.as_ref().is_none_or(|prev| prev.contains(&range)) {
                    ranges.push(range);
                }
            }
            // A word is misspelled only when every installed checker rejects it.
            if ranges.is_empty() {
                return vec![];
            }
            result = Some(ranges);
        }
        result.unwrap_or_default()
    }

    pub(super) fn suggestions(&self, text: &str) -> Vec<String> {
        let mut result = Vec::new();
        let word = HSTRING::from(text.replace('’', "'"));
        for (_, checker) in &self.dictionaries {
            let Ok(words) = (unsafe { checker.Suggest(&word) }) else {
                continue;
            };
            loop {
                let mut buf = [PWSTR::null()];
                if unsafe { words.Next(&mut buf, None) } != S_OK || buf[0].is_null() {
                    break;
                }
                let guess = unsafe { buf[0].to_string() };
                unsafe { CoTaskMemFree(Some(buf[0].0.cast())) };
                if let Ok(s) = guess
                    && !s.is_empty()
                    && s != text
                    && !result.contains(&s)
                {
                    result.push(s);
                    if result.len() == 5 {
                        return result;
                    }
                }
            }
        }
        result
    }

    pub(super) fn change(&self, text: &str, action: Change) -> bool {
        let word = HSTRING::from(text.replace('’', "'"));
        let mut changed = false;
        for (_, checker) in &self.dictionaries {
            let result = unsafe {
                match action {
                    Change::Add => checker.Add(&word),
                    Change::Remove => checker
                        .cast::<ISpellChecker2>()
                        .and_then(|checker| checker.Remove(&word)),
                    Change::Ignore => checker.Ignore(&word),
                }
            };
            changed |= result.is_ok();
        }
        changed
    }
}

#[cfg(test)]
#[test]
fn local_dictionaries_check_and_suggest_on_a_worker_without_writes() {
    std::thread::spawn(|| {
        let Some(engine) = Checker::new() else { return };
        let mut checked = 0;
        for (lang, right, wrong) in [("en", "hello", "helllo"), ("ru", "привет", "превет")]
        {
            if !engine
                .dictionaries
                .iter()
                .any(|(name, _)| name.starts_with(lang))
            {
                continue;
            }
            let sentence = format!("😀 {right} {wrong}");
            let wrong_range = Utf16Range::new(
                4 + right.encode_utf16().count(),
                wrong.encode_utf16().count(),
            );
            assert!(engine.check(right, true).is_empty());
            assert!(!engine.check(wrong, true).is_empty(), "{lang}");
            assert!(
                engine.check(&sentence, false).contains(&wrong_range),
                "{lang}"
            );
            let suggestions = engine.suggestions(wrong);
            assert!(!suggestions.is_empty() && suggestions.len() <= 5);
            checked += 1;
        }
        println!("Local spellchecking languages tested: {checked}");
    })
    .join()
    .unwrap();
}
