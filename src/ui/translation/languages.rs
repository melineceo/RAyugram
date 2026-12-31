// The chooser follows TranslationLanguagesList in ui/boxes/choose_language_box.cpp.
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "английский", "English"),
    ("ar", "арабский", "العربية"),
    ("be", "белорусский", "беларуская"),
    ("ca", "каталанский", "català"),
    ("zh", "китайский", "简体中文"),
    ("nl", "нидерландский", "Nederlands"),
    ("fr", "французский", "français"),
    ("de", "немецкий", "Deutsch"),
    ("id", "индонезийский", "Indonesia"),
    ("it", "итальянский", "italiano"),
    ("ja", "японский", "日本語"),
    ("ko", "корейский", "한국어"),
    ("pl", "польский", "polski"),
    ("pt", "португальский", "português"),
    ("ru", "русский", "русский"),
    ("es", "испанский", "español"),
    ("uk", "украинский", "українська"),
    ("af", "африкаанс", "Afrikaans"),
    ("sq", "албанский", "албанский"),
    ("am", "амхарский", "አማርኛ"),
    ("hy", "армянский", "армянский"),
    ("az", "азербайджанский", "azərbaycan"),
    ("eu", "баскский", "баскский"),
    ("bs", "боснийский", "bosanski"),
    ("bg", "болгарский", "български"),
    ("my", "бирманский", "бирманский"),
    ("hr", "хорватский", "hrvatski"),
    ("cs", "чешский", "čeština"),
    ("da", "датский", "dansk"),
    ("eo", "эсперанто", "эсперанто"),
    ("et", "эстонский", "eesti"),
    ("fi", "финский", "suomi"),
    ("gd", "гэльский", "гэльский"),
    ("gl", "галисийский", "галисийский"),
    ("ka", "грузинский", "грузинский"),
    ("el", "греческий", "Ελληνικά"),
    ("guz", "guz", "guz"),
    ("ha", "хауса", "хауса"),
    ("he", "иврит", "עברית"),
    ("hu", "венгерский", "magyar"),
    ("is", "исландский", "исландский"),
    ("ig", "игбо", "игбо"),
    ("ga", "ирландский", "ирландский"),
    ("kk", "казахский", "қазақ тілі"),
    ("rw", "киньяруанда", "киньяруанда"),
    ("ku", "курдский", "курдский"),
    ("lo", "лаосский", "лаосский"),
    ("lv", "латышский", "latviešu"),
    ("lt", "литовский", "lietuvių"),
    ("lb", "люксембургский", "люксембургский"),
    ("mk", "македонский", "македонский"),
    ("mg", "малагасийский", "малагасийский"),
    ("ms", "малайский", "Melayu"),
    ("mt", "мальтийский", "мальтийский"),
    ("mi", "маори", "маори"),
    ("mn", "монгольский", "монгольский"),
    ("ne", "непальский", "непальский"),
    ("ps", "пушту", "пушту"),
    ("fa", "персидский", "فارسی"),
    ("ro", "румынский", "română"),
    ("sr", "сербский", "српски"),
    ("sn", "шона", "шона"),
    ("sd", "синдхи", "سنڌي"),
    ("si", "сингальский", "сингальский"),
    ("sk", "словацкий", "slovenčina"),
    ("sl", "словенский", "slovenščina"),
    ("so", "сомали", "сомали"),
    ("su", "сунданский", "сунданский"),
    ("sw", "суахили", "Kiswahili"),
    ("sv", "шведский", "svenska"),
    ("tg", "таджикский", "таджикский"),
    ("tt", "татарский", "татарский"),
    ("teo", "teo", "teo"),
    ("th", "тайский", "ไทย"),
    ("tr", "турецкий", "Türkçe"),
    ("tk", "туркменский", "туркменский"),
    ("ur", "урду", "اردو"),
    ("uz", "узбекский", "o‘zbek"),
    ("vi", "вьетнамский", "Tiếng Việt"),
    ("cy", "валлийский", "валлийский"),
    ("fy", "западнофризский", "западнофризский"),
    ("xh", "коса", "коса"),
    ("yi", "идиш", "идиш"),
];

pub fn name(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|item| item.0 == code)
        .map_or(code, |item| item.1)
}

#[cfg(windows)]
pub fn recognize(text: &str) -> Option<String> {
    use std::{mem::size_of, ptr, slice};
    use windows_sys::Win32::Globalization::*;
    if text.is_empty() {
        return None;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut guid = ELS_GUID_LANGUAGE_DETECTION;
    let options = MAPPING_ENUM_OPTIONS {
        Size: size_of::<MAPPING_ENUM_OPTIONS>(),
        pGuid: &mut guid,
        ..Default::default()
    };
    let mut services = ptr::null_mut();
    let mut count = 0;
    // ELS owns both returned buffers. Read the first bounded UTF-16 locale before freeing them.
    unsafe {
        if MappingGetServices(&options, &mut services, &mut count) < 0 || services.is_null() {
            return None;
        }
        let mut bag = MAPPING_PROPERTY_BAG {
            Size: size_of::<MAPPING_PROPERTY_BAG>(),
            ..Default::default()
        };
        let result = if count > 0
            && MappingRecognizeText(
                services,
                units.as_ptr(),
                units.len() as u32,
                0,
                ptr::null(),
                &mut bag,
            ) == 0
        {
            let locale = if bag.dwRangesCount > 0 && !bag.prgResultRanges.is_null() {
                let range = &*bag.prgResultRanges;
                if !range.pData.is_null() && range.dwDataSize >= 4 {
                    let data = slice::from_raw_parts(
                        range.pData.cast::<u16>(),
                        range.dwDataSize as usize / 2,
                    );
                    String::from_utf16(&data[..2])
                        .ok()
                        .filter(|s| s.bytes().all(|b| b.is_ascii_alphabetic()))
                } else {
                    None
                }
            } else {
                None
            };
            MappingFreePropertyBag(&bag);
            locale
        } else {
            None
        };
        MappingFreeServices(services);
        result
    }
}

#[cfg(not(windows))]
pub fn recognize(_text: &str) -> Option<String> {
    None
}
