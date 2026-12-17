//! The two typefaces of the look, bundled: Bricolage Grotesque for the wordmark (as in rustyfiles), Cal Sans UI for the rest.

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui_kit::{App, SharedString};

static FILES: &[&[u8]] = &[
    include_bytes!("../assets/fonts/BricolageGrotesque96pt-SemiBold.otf"),
    include_bytes!("../assets/fonts/CalSansUI-UIRegular.otf"),
    include_bytes!("../assets/fonts/CalSansUI-UISemiBold.otf"),
];

static LOGO: OnceLock<SharedString> = OnceLock::new();
static TEXT: OnceLock<SharedString> = OnceLock::new();

/// The family whose name contains `needle`: the shortest such name, since longer ones are its styles.
fn pick(names: &[String], needle: &str) -> Option<String> {
    let needle = needle.to_lowercase();
    names.iter().filter(|n| n.to_lowercase().contains(&needle)).min_by_key(|n| n.len()).cloned()
}

/// Hands the bundled fonts to GPUI and learns the family names it knows them by.
pub fn register(cx: &mut App) {
    if let Err(e) = cx.text_system().add_fonts(FILES.iter().map(|b| Cow::Borrowed(*b)).collect()) {
        log::warn!("the bundled fonts could not be loaded: {e}");
    }
    let names = cx.text_system().all_font_names();
    let fallback = || "Segoe UI".to_owned();
    let _ = LOGO.set(pick(&names, "Bricolage").unwrap_or_else(fallback).into());
    let _ = TEXT.set(pick(&names, "Cal Sans").unwrap_or_else(fallback).into());
    log::info!("fonts: logo {:?}, text {:?}", logo(), text());
}

/// Bricolage Grotesque: the wordmark, and nothing else.
pub fn logo() -> SharedString {
    LOGO.get().cloned().unwrap_or_else(|| "Segoe UI".into())
}

/// Cal Sans UI: labels, numbers, buttons.
pub fn text() -> SharedString {
    TEXT.get().cloned().unwrap_or_else(|| "Segoe UI".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_family_is_found_among_the_systems_names() {
        let names = ["Segoe UI".to_owned(), "Cal Sans UI Geo SemiBold".to_owned(), "Cal Sans UI Geo".to_owned(), "Bricolage Grotesque 96pt".to_owned()];
        assert_eq!(pick(&names, "cal sans").as_deref(), Some("Cal Sans UI Geo"), "the shortest name is the family, longer ones are its styles");
        assert_eq!(pick(&names, "Bricolage").as_deref(), Some("Bricolage Grotesque 96pt"));
        assert_eq!(pick(&names, "Comic"), None);
    }
}
