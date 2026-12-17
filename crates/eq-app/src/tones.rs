//! Tones to pick from: a few that come with the app, and the user's own, kept as files in `tones\` beside the settings.

use std::path::{Path, PathBuf};

use eq_core::speaker::Speaker;
use eq_core::tone::Tone;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct NamedTone {
    pub name: String,
    pub tone: Tone,
    pub built_in: bool,
}

/// A user's tone on disk.
#[derive(Serialize, Deserialize)]
struct ToneFile {
    name: String,
    tone: Tone,
}

use eq_core::tone::Role;

use crate::t;

fn named(name: &str, tone: Tone) -> NamedTone {
    NamedTone { name: name.to_owned(), tone, built_in: true }
}

/// The tones that come with the app, with their bass shelf and protection filter where this speaker wants them.
pub fn built_in(sp: Option<&Speaker>) -> Vec<NamedTone> {
    let flat = Tone::for_speaker(sp);
    let mut full = flat.clone();
    full.band_mut(Role::Bass).gain_db = 6.0;
    let mut wide = full.clone();
    wide.width = 1.0;
    vec![named(t!("Düz"), flat), named(t!("Dolgun"), full), named(t!("Dolgun ve geniş"), wide)]
}

pub fn tones_dir() -> PathBuf {
    crate::settings::dir().join("tones")
}

/// The file a tone of this name is kept in: the name with what Windows does not allow in a file name taken out.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let safe = safe.trim_matches(|c: char| c == ' ' || c == '.');
    let device = ["CON", "PRN", "AUX", "NUL"].iter().any(|d| safe.eq_ignore_ascii_case(d))
        || (safe.len() == 4 && (safe[..3].eq_ignore_ascii_case("COM") || safe[..3].eq_ignore_ascii_case("LPT")) && safe.as_bytes()[3].is_ascii_digit());
    match (safe.is_empty(), device) {
        (true, _) => "ton.toml".to_owned(),
        (_, true) => format!("_{safe}.toml"),
        _ => format!("{safe}.toml"),
    }
}

/// The user's tones in `dir`, by name. A file that is not a tone is passed over.
pub fn load_user_in(dir: &Path) -> Vec<NamedTone> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut tones: Vec<NamedTone> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|p| match std::fs::read_to_string(&p).ok().and_then(|t| toml::from_str::<ToneFile>(&t).ok()) {
            Some(mut f) => {
                f.tone.clamp();
                Some(NamedTone { name: f.name, tone: f.tone, built_in: false })
            }
            None => {
                log::warn!("{} is not a tone, skipping it", p.display());
                None
            }
        })
        .collect();
    tones.sort_by_key(|t| t.name.to_lowercase());
    tones
}

pub fn save_user_in(dir: &Path, name: &str, tone: &Tone) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file_name(name));
    let text = toml::to_string(&ToneFile { name: name.to_owned(), tone: tone.clone() }).map_err(std::io::Error::other)?;
    std::fs::write(&path, text)?;
    Ok(path)
}

pub fn delete_user_in(dir: &Path, name: &str) -> std::io::Result<()> {
    std::fs::remove_file(dir.join(file_name(name)))
}

pub fn load_user() -> Vec<NamedTone> {
    load_user_in(&tones_dir())
}

pub fn save_user(name: &str, tone: &Tone) -> std::io::Result<PathBuf> {
    save_user_in(&tones_dir(), name, tone)
}

pub fn delete_user(name: &str) -> std::io::Result<()> {
    delete_user_in(&tones_dir(), name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::test_language;
    use eq_core::speaker::builtin;
    use eq_core::tone::Role;

    #[test]
    fn the_built_in_tones_follow_the_speaker() {
        let _l = test_language("tr");
        let sp = builtin().remove(0);
        let (with, without) = (built_in(Some(&sp)), built_in(None));
        assert_eq!(with.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Düz", "Dolgun", "Dolgun ve geniş"]);
        assert!(with.iter().all(|t| t.built_in));
        let bass = |t: &NamedTone| t.tone.band(Role::Bass).map(|b| (b.freq, b.gain_db)).unwrap();
        assert_eq!((bass(&with[0]), bass(&with[1]), bass(&with[2])), ((75.0, 0.0), (75.0, 6.0), (75.0, 6.0)));
        assert_eq!((with[1].tone.width, with[2].tone.width, with[2].tone.protection), (0.0, 1.0, true));
        assert_eq!((bass(&without[1]), without[1].tone.protection), ((80.0, 6.0), false));
    }

    #[test]
    fn a_users_tone_is_saved_found_and_removed() {
        let d = tempfile::tempdir().unwrap();
        let path = save_user_in(d.path(), "Gece", &Tone::owners()).unwrap();
        assert_eq!(path, d.path().join("Gece.toml"));
        save_user_in(d.path(), "Akşam", &Tone::for_speaker(None)).unwrap();
        let found = load_user_in(d.path());
        assert_eq!(found.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Akşam", "Gece"]);
        assert_eq!(found[1], NamedTone { name: "Gece".into(), tone: Tone::owners(), built_in: false });
        delete_user_in(d.path(), "Gece").unwrap();
        assert_eq!(load_user_in(d.path()).len(), 1);
    }

    #[test]
    fn a_name_becomes_a_safe_file_name_and_stays_the_name() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(save_user_in(d.path(), "a/b:c", &Tone::owners()).unwrap(), d.path().join("a_b_c.toml"));
        assert_eq!(load_user_in(d.path())[0].name, "a/b:c");
        assert_eq!(file_name(r"a\b"), "a_b.toml", "a backslash would be a folder");
        assert_eq!(file_name("  "), "ton.toml");
        assert_eq!(file_name("CON"), "_CON.toml", "Windows will not open a file named after a device");
    }

    #[test]
    fn a_file_that_is_not_a_tone_is_skipped() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("broken.toml"), "name = [").unwrap();
        std::fs::write(d.path().join("notes.txt"), "hello").unwrap();
        save_user_in(d.path(), "Gece", &Tone::owners()).unwrap();
        assert_eq!(load_user_in(d.path()).len(), 1);
        assert!(load_user_in(&d.path().join("not-there")).is_empty());
    }

    #[test]
    fn a_tone_from_a_file_is_brought_into_range() {
        let d = tempfile::tempdir().unwrap();
        let mut wild = Tone::owners();
        wild.width = 40.0;
        save_user_in(d.path(), "wild", &wild).unwrap();
        assert_eq!(load_user_in(d.path())[0].tone.width, 1.5);
    }
}
