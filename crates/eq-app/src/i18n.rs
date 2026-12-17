//! Two languages: Turkish, in which the interface is written, and English.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::i18n_en::EN;

include!(concat!(env!("OUT_DIR"), "/keys.rs"));

/// The interface is written in Turkish; this says whether to show it in English instead.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_language(code: &str) {
    ENGLISH.store(code == "en", Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// The language to use: the one in settings when it is one we have, else Turkish on a Turkish Windows, else English.
pub fn pick_language(setting: Option<&str>, windows_locale: &str) -> &'static str {
    match setting {
        Some("tr") => "tr",
        Some("en") => "en",
        _ if windows_locale.to_ascii_lowercase().starts_with("tr") => "tr",
        _ => "en",
    }
}

/// The user's Windows locale, like "tr-TR".
pub fn windows_locale() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)])
}

/// The text to show for a Turkish interface string. Without an English text the Turkish one is shown.
pub fn t(tr: &'static str) -> &'static str {
    if !is_english() {
        return tr;
    }
    EN.iter().find(|(k, _)| *k == tr).map_or(tr, |(_, en)| en)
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
    let digits = if is_english() { digits } else { digits.replace('.', ",") };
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
        assert_eq!(pick_language(None, "de-DE"), "en");
        assert_eq!(pick_language(Some("xx"), "tr-TR"), "tr");
    }
}
