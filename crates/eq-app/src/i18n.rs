//! The interface languages: Turkish, in which the interface is written, English, and every language that has a file in
//! `locales/<code>.json` (embedded at build time, see build.rs). The same languages and codes as rustyfiles.
//!
//! The Turkish text is the key. English comes from `i18n_en::EN`; a locale file maps ids to texts, the id of a key being its
//! FNV-1a 32 hash in hex (`locales/_source.json` lists every key with its id; `scripts/i18n_source.py` keeps that list in step with
//! the code, `scripts/i18n_merge.py` puts a translator's work into a locale file). A text a locale lacks falls back to English,
//! then to the Turkish source.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{LazyLock, OnceLock};

use crate::i18n_en::EN;

include!(concat!(env!("OUT_DIR"), "/keys.rs"));
include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// The language setting. `Other(i)` is `LOCALES[i]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    /// Follow the Windows language.
    #[default]
    System,
    Tr,
    En,
    Other(u16),
}

impl Lang {
    /// "system", "tr", "en" (as they were stored before locale files existed), or a locale code ("de-DE").
    pub fn code(self) -> &'static str {
        match self {
            Lang::System => "system",
            Lang::Tr => "tr",
            Lang::En => "en",
            Lang::Other(i) => LOCALES.get(i as usize).map_or("en", |l| l.0),
        }
    }

    pub fn from_code(code: &str) -> Lang {
        match code {
            "system" => Lang::System,
            "tr" | "tr-TR" => Lang::Tr,
            "en" | "en-US" => Lang::En,
            c => LOCALES.iter().position(|l| l.0.eq_ignore_ascii_case(c)).map_or(Lang::System, |i| Lang::Other(i as u16)),
        }
    }

    /// `System` resolved to a concrete language.
    pub fn resolve(self, windows_locale: &str) -> Lang {
        match self {
            Lang::System => match_tag(windows_locale),
            other => other,
        }
    }

    /// The language's own name for itself ("Deutsch", "日本語").
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::System => "",
            Lang::Tr => "Türkçe",
            Lang::En => "English",
            Lang::Other(_) => {
                let code = self.code();
                NATIVE.iter().find(|n| n.0 == code).map_or(code, |n| n.1)
            }
        }
    }

    /// Every language offered: Turkish, English, then the locale files that are there, by name. Right-to-left languages are left
    /// out until GPUI lays text out right to left (they draw reversed now), as in rustyfiles.
    pub fn all() -> Vec<Lang> {
        let mut v = vec![Lang::Tr, Lang::En];
        let mut others: Vec<Lang> = (0..LOCALES.len() as u16).map(Lang::Other).filter(|l| !l.is_rtl()).collect();
        others.sort_by_key(|l| l.native_name().to_lowercase());
        v.extend(others);
        v
    }

    fn is_rtl(self) -> bool {
        RTL.contains(&self.code())
    }
}

/// Written right to left; translated, but not offered yet (see [`Lang::all`]).
const RTL: &[&str] = &["ar", "he-IL", "fa-IR"];

/// Names in their own language, for every locale rustyfiles ships (shown when a file exists).
const NATIVE: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("ar", "العربية"),
    ("be-BY", "Беларуская"),
    ("bg", "Български"),
    ("ca", "Català"),
    ("cs-CZ", "Čeština"),
    ("da", "Dansk"),
    ("de-DE", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en-GB", "English (United Kingdom)"),
    ("es-419", "Español (Latinoamérica)"),
    ("es-ES", "Español (España)"),
    ("fa-IR", "فارسی"),
    ("fi-FI", "Suomi"),
    ("fil-PH", "Filipino"),
    ("fr-FR", "Français"),
    ("he-IL", "עברית"),
    ("hi-IN", "हिन्दी"),
    ("hr-HR", "Hrvatski"),
    ("hu-HU", "Magyar"),
    ("hy-AM", "Հայերեն"),
    ("id-ID", "Bahasa Indonesia"),
    ("it-IT", "Italiano"),
    ("ja-JP", "日本語"),
    ("ka", "ქართული"),
    ("km-KH", "ខ្មែរ"),
    ("ko-KR", "한국어"),
    ("lt-LT", "Lietuvių"),
    ("lv-LV", "Latviešu"),
    ("ms-MY", "Bahasa Melayu"),
    ("nb-NO", "Norsk bokmål"),
    ("nl-NL", "Nederlands"),
    ("pl-PL", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("ro-RO", "Română"),
    ("ru-RU", "Русский"),
    ("sk-SK", "Slovenčina"),
    ("sq-AL", "Shqip"),
    ("sr-Cyrl", "Српски"),
    ("sv-SE", "Svenska"),
    ("ta", "தமிழ்"),
    ("th-TH", "ไทย"),
    ("uk-UA", "Українська"),
    ("vi", "Tiếng Việt"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
];

/// Picks the translation for a Windows language tag ("de-AT", "zh-TW", "sr-Cyrl-RS") among the locale files there are.
fn match_tag(tag: &str) -> Lang {
    match_in(tag, &LOCALES.iter().map(|l| l.0).collect::<Vec<_>>())
}

/// [`match_tag`] over a given list of locale codes (Lang::Other(i) is the i-th of it), so that a test can use a list of its own.
fn match_in(tag: &str, codes: &[&str]) -> Lang {
    let tag = tag.trim();
    let lower = tag.to_ascii_lowercase();
    let lang = lower.split('-').next().unwrap_or("");
    match lang {
        "tr" => return Lang::Tr,
        "en" if lower != "en-gb" => return Lang::En,
        // right to left: English until GPUI can draw it
        "ar" | "he" | "iw" | "fa" => return Lang::En,
        _ => {}
    }
    let pick = |code: &str| codes.iter().position(|l| l.eq_ignore_ascii_case(code)).map(|i| Lang::Other(i as u16));
    // exact tag first ("pt-BR", "en-GB", "es-ES")
    if let Some(l) = pick(tag) {
        return l;
    }
    let special = match lang {
        "zh" => Some(if ["-tw", "-hk", "-mo", "-hant"].iter().any(|s| lower.contains(s)) { "zh-Hant" } else { "zh-Hans" }),
        "sr" => Some("sr-Cyrl"),
        "no" | "nb" | "nn" => Some("nb-NO"),
        "es" => Some(if lower == "es-es" { "es-ES" } else { "es-419" }),
        "pt" => Some(if lower == "pt-br" { "pt-BR" } else { "pt-PT" }),
        "en" => Some("en-GB"),
        _ => None,
    };
    if let Some(l) = special.and_then(pick) {
        return l;
    }
    // same language, any region ("de-AT" → "de-DE")
    codes.iter().position(|l| l.split('-').next().is_some_and(|x| x.eq_ignore_ascii_case(lang))).map_or(Lang::En, |i| Lang::Other(i as u16))
}

// 0 = Tr, 1 = En, 2 + i = LOCALES[i] (resolved; never System).
static ACTIVE: AtomicU16 = AtomicU16::new(0);

/// Sets the language by its code ("tr", "en", a locale code). "system" or an unknown code is Turkish, as it always was: the
/// code to give is [`pick_language`]'s.
pub fn set_language(code: &str) {
    let n = match Lang::from_code(code) {
        Lang::En => 1,
        Lang::Other(i) => 2 + i,
        _ => 0,
    };
    ACTIVE.store(n, Ordering::Relaxed);
}

/// The active (resolved) language.
pub fn active() -> Lang {
    match ACTIVE.load(Ordering::Relaxed) {
        0 => Lang::Tr,
        1 => Lang::En,
        n => Lang::Other(n - 2),
    }
}

pub fn is_tr() -> bool {
    active() == Lang::Tr
}

/// The code of the language to use: the one in settings when it is one we have, else the best one for the Windows locale
/// (Turkish on a Turkish Windows, a translation where there is a file for it, else English).
pub fn pick_language(setting: Option<&str>, windows_locale: &str) -> &'static str {
    match setting.map(Lang::from_code).unwrap_or_default() {
        Lang::System => match_tag(windows_locale).code(),
        l => l.code(),
    }
}

/// The user's Windows locale, like "tr-TR".
pub fn windows_locale() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
}

static ENGLISH: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| EN.iter().copied().collect());

/// The id of a key: FNV-1a 32 over its UTF-8 bytes (the same as scripts/i18n_source.py).
pub fn key_id(key: &str) -> u32 {
    key.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// Parses one locale file: `{"<8 hex digits>": "text"}`. A file of another shape is an error.
fn parse_locale(json: &str) -> Result<HashMap<u32, String>, String> {
    let raw: HashMap<String, String> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    raw.into_iter()
        .map(|(k, v)| {
            if k.len() != 8 {
                return Err(format!("{k:?} is not an id"));
            }
            u32::from_str_radix(&k, 16).map(|id| (id, v)).map_err(|_| format!("{k:?} is not an id"))
        })
        .collect()
}

/// Parsed locale files, each on first use. Texts are leaked once (a few hundred per language).
static TABLES: LazyLock<Vec<OnceLock<HashMap<u32, &'static str>>>> = LazyLock::new(|| LOCALES.iter().map(|_| OnceLock::new()).collect());

fn table(i: u16) -> Option<&'static HashMap<u32, &'static str>> {
    let cell = TABLES.get(i as usize)?;
    Some(cell.get_or_init(|| {
        let loaded = parse_locale(LOCALES[i as usize].1).unwrap_or_else(|e| {
            log::warn!("i18n: {} unreadable: {e}", LOCALES[i as usize].0);
            HashMap::new()
        });
        loaded.into_iter().map(|(k, v)| (k, &*Box::leak(v.into_boxed_str()))).collect()
    }))
}

/// A locale's text for a key: its own, else English, else the Turkish key itself.
fn in_locale(table: &HashMap<u32, &'static str>, tr: &'static str) -> &'static str {
    table.get(&key_id(tr)).copied().or_else(|| ENGLISH.get(tr).copied()).unwrap_or(tr)
}

/// The text to show for a Turkish interface string: the active language's own, else English, else the Turkish one.
pub fn t(tr: &'static str) -> &'static str {
    match active() {
        Lang::Tr | Lang::System => tr,
        Lang::En => ENGLISH.get(tr).copied().unwrap_or(tr),
        Lang::Other(i) => table(i).map_or_else(|| ENGLISH.get(tr).copied().unwrap_or(tr), |t| in_locale(t, tr)),
    }
}

#[macro_export]
macro_rules! t {
    ($s:literal) => {
        $crate::i18n::t($s)
    };
}

/// A number for the screen: a real minus sign, a plus on what is above zero, a comma for the decimals in Turkish.
pub fn number(v: f32, decimals: usize) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let digits = format!("{:.*}", decimals, v.abs());
    let zero = digits.bytes().all(|b| b == b'0' || b == b'.');
    let sign = if zero { "" } else if v > 0.0 { "+" } else { "\u{2212}" };
    let digits = if is_tr() { digits.replace('.', ",") } else { digits };
    format!("{sign}{digits}")
}

/// Tests that depend on the language take this, so that they do not change it under one another.
#[cfg(test)]
pub fn test_language(code: &str) -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_language(code);
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_the_turkish_way() {
        let _l = test_language("tr");
        assert_eq!(number(-7.6, 1), "\u{2212}7,6");
        assert_eq!(number(6.0, 0), "+6");
        assert_eq!(number(0.0, 0), "0");
        set_language("en");
        assert_eq!(number(-7.6, 1), "\u{2212}7.6");
    }

    #[test]
    fn a_value_that_rounds_to_zero_has_no_sign() {
        let _l = test_language("tr");
        assert_eq!(number(-0.04, 1), "0,0");
        assert_eq!(number(f32::NAN, 1), "0,0");
    }

    #[test]
    fn every_key_has_english() {
        for k in ALL_KEYS {
            assert!(crate::i18n_en::EN.iter().any(|(tr, _)| tr == k), "no English for {k:?}");
        }
    }

    #[test]
    fn english_is_looked_up_and_turkish_is_the_fallback() {
        let _l = test_language("en");
        assert_eq!(t("Ton"), "Tone");
        assert_eq!(t("bunun çevirisi yok"), "bunun çevirisi yok");
        set_language("tr");
        assert_eq!(t("Ton"), "Ton");
    }

    #[test]
    fn the_language_follows_the_setting_then_windows() {
        assert_eq!(pick_language(Some("en"), "tr-TR"), "en");
        assert_eq!(pick_language(None, "tr-TR"), "tr");
        assert_eq!(pick_language(Some("system"), "tr-TR"), "tr");
        assert_eq!(pick_language(None, "xx-XX"), "en");
        assert_eq!(pick_language(Some("xx"), "tr-TR"), "tr");
    }

    /// The matching of a Windows tag, over a list of codes of its own, so that it does not depend on which files exist.
    #[test]
    fn windows_tags_match_the_locale_codes() {
        let codes = ["de-DE", "en-GB", "es-419", "es-ES", "pt-BR", "pt-PT", "sr-Cyrl", "nb-NO", "zh-Hans", "zh-Hant", "ar"];
        let code = |tag: &str| match match_in(tag, &codes) {
            Lang::Other(i) => codes[i as usize],
            Lang::Tr => "tr",
            Lang::En => "en",
            Lang::System => "system",
        };
        assert_eq!(code("tr-TR"), "tr");
        assert_eq!(code("en-US"), "en");
        assert_eq!(code("en-GB"), "en-GB");
        assert_eq!(code("de-AT"), "de-DE");
        assert_eq!(code("es-MX"), "es-419");
        assert_eq!(code("es-ES"), "es-ES");
        assert_eq!(code("pt-BR"), "pt-BR");
        assert_eq!(code("pt-AO"), "pt-PT");
        assert_eq!(code("zh-TW"), "zh-Hant");
        assert_eq!(code("zh-CN"), "zh-Hans");
        assert_eq!(code("sr-Cyrl-RS"), "sr-Cyrl");
        assert_eq!(code("nn-NO"), "nb-NO");
        assert_eq!(code("fr-FR"), "en", "no file: English");
        assert_eq!(code("ar-SA"), "en", "right to left is not offered yet");
    }

    #[test]
    fn the_picker_offers_what_there_is_and_no_right_to_left() {
        let offered = Lang::all();
        assert_eq!(offered[..2], [Lang::Tr, Lang::En]);
        assert_eq!(offered.len(), 2 + LOCALES.iter().filter(|l| !RTL.contains(&l.0)).count(), "one entry for each file, none for a held-back one");
        for l in offered {
            assert_eq!(Lang::from_code(l.code()), l);
            assert!(!l.native_name().is_empty());
            assert!(!l.is_rtl());
        }
        assert_eq!(Lang::from_code("xx-YY"), Lang::System);
        for (code, _) in LOCALES {
            assert!(NATIVE.iter().any(|n| n.0 == *code), "{code}: no native name");
        }
    }

    #[test]
    fn a_missing_text_falls_back_to_english() {
        // a locale that has only some texts: the others are the English ones, and a text nobody has is its Turkish key
        let mut own = HashMap::new();
        own.insert(key_id("Ton"), "Klang");
        assert_eq!(in_locale(&own, "Ton"), "Klang");
        assert_eq!(in_locale(&own, "Bas"), "Bass");
        assert_eq!(in_locale(&own, "hiç yok"), "hiç yok");
        // every locale file there is: a text it lacks is English, never Turkish
        let _l = test_language("en");
        for i in 0..LOCALES.len() as u16 {
            set_language(Lang::Other(i).code());
            for (tr, en) in EN {
                let own = table(i).unwrap().get(&key_id(tr)).copied();
                assert_eq!(t(tr), own.unwrap_or(en), "{}: {tr:?}", LOCALES[i as usize].0);
            }
        }
    }

    #[test]
    fn ids_match_the_tools() {
        // python: fnv1a32("Aranacak metin") in scripts/i18n_source.py gives 29b4f21c
        assert_eq!(format!("{:08x}", key_id("Aranacak metin")), "29b4f21c");
    }

    #[test]
    fn a_locale_file_of_the_wrong_shape_is_refused() {
        assert!(parse_locale(r#"{"29b4f21c": "Gesuchter Text"}"#).is_ok());
        assert!(parse_locale("[]").is_err(), "a list is not a locale");
        assert!(parse_locale(r#"{"29b4f21c": 3}"#).is_err(), "a text must be a text");
        assert!(parse_locale(r#"{"Aranacak metin": "x"}"#).is_err(), "a key is not an id");
        assert!(parse_locale(r#"{"29b4f21": "x"}"#).is_err(), "an id has eight digits");
        assert!(parse_locale(r#"{"zzzzzzzz": "x"}"#).is_err(), "an id is hexadecimal");
    }

    /// Every locale file there is: the right shape, only ids of _source.json, the placeholders of the English text kept.
    #[test]
    fn every_locale_file_has_the_right_shape() {
        let source = source();
        for (code, json) in LOCALES {
            let loaded = parse_locale(json).unwrap_or_else(|e| panic!("{code}: {e}"));
            for (id, text) in loaded {
                let entry = source.iter().find(|e| key_id(&e.key) == id).unwrap_or_else(|| panic!("{code}: {id:08x} is not in _source.json"));
                assert!(!text.trim().is_empty(), "{code}: {id:08x} is empty");
                assert_eq!(placeholders(&text), placeholders(&entry.en), "{code}: {id:08x} has other placeholders than {:?}", entry.en);
            }
        }
    }

    #[derive(serde::Deserialize)]
    struct Entry {
        id: String,
        key: String,
        tr: String,
        en: String,
        #[serde(default)]
        note: Option<String>,
    }

    fn source() -> Vec<Entry> {
        serde_json::from_str(include_str!("../locales/_source.json")).expect("_source.json is a list of {id, key, tr, en}")
    }

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text.match_indices('{').filter_map(|(i, _)| text[i..].find('}').map(|j| &text[i..=i + j])).collect();
        found.sort_unstable();
        found
    }

    /// _source.json is what the translators work from: it must be the program's texts, no more and no fewer.
    #[test]
    fn the_source_list_is_the_programs_texts() {
        let source = source();
        for e in &source {
            assert_eq!(e.id, format!("{:08x}", key_id(&e.key)), "{:?}: the id is not its key's", e.key);
            assert_eq!(e.tr, e.key);
            assert!(ALL_KEYS.contains(&e.key.as_str()), "{:?} is in _source.json and not in the code (run scripts/i18n_source.py)", e.key);
            assert_eq!(EN.iter().find(|(tr, _)| *tr == e.key).map(|p| p.1), Some(e.en.as_str()), "{:?}: other English than i18n_en.rs (run scripts/i18n_source.py)", e.key);
            if e.en.split_whitespace().count() <= 2 {
                assert!(e.note.as_deref().is_some_and(|n| !n.trim().is_empty()), "{:?} is one or two words and has no note", e.key);
            }
        }
        for k in ALL_KEYS {
            assert!(source.iter().any(|e| e.key == *k), "{k:?} is in the code and not in _source.json (run scripts/i18n_source.py)");
        }
        let ids: std::collections::HashSet<_> = source.iter().map(|e| &e.id).collect();
        assert_eq!(ids.len(), source.len(), "two texts share an id");
    }
}
