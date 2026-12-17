//! Fetching AutoEq's list of headphones and a model's correction from GitHub, and keeping them on disk
//! (%APPDATA%\rustyeq\autoeq). Nothing of AutoEq ships with the app; this is the only place its data comes in.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eq_core::autoeq::{Correction, Entry, INDEX_URL, SPEAKERS_INDEX_URL, parse_index, parse_measurement, parse_parametric, parse_speaker_index};

const INDEX_FILE: &str = "index.md";
const SPEAKERS_FILE: &str = "speakers.json";
/// The list on disk is used for this long before it is fetched again.
pub const INDEX_FRESH: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn dir() -> PathBuf {
    crate::settings::dir().join("autoeq")
}

/// The file a model's correction is kept in: its path with everything but letters and digits made an underscore.
pub(crate) fn cache_name(path: &str) -> String {
    path.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>() + ".txt"
}

/// The file an entry's correction is kept in. Loudspeakers and headphones are told apart, whatever they are called.
fn file_of(entry: &Entry) -> String {
    if entry.speakers { format!("speaker_{}", cache_name(&entry.path)) } else { cache_name(&entry.path) }
}

fn get(url: &str) -> Result<String, String> {
    // Windows' own certificate store, as the update check uses: it works behind proxies that add their own root
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    response.body_mut().read_to_string().map_err(|e| e.to_string())
}

/// The list of models: from disk while it is fresh, else fetched and kept. When fetching fails, or returns something
/// that is not the list, an old copy is better than none.
pub fn index_in(dir: &Path, fresh_for: Duration, fetch: impl Fn(&str) -> Result<String, String>) -> Result<Vec<Entry>, String> {
    list_in(dir, INDEX_FILE, INDEX_URL, parse_index, fresh_for, fetch)
}

/// Headphones and loudspeakers in one list. One of the two is enough: the other's failure is only logged.
pub fn all_in(dir: &Path, fresh_for: Duration, fetch: impl Fn(&str) -> Result<String, String>) -> Result<Vec<Entry>, String> {
    let headphones = list_in(dir, INDEX_FILE, INDEX_URL, parse_index, fresh_for, &fetch);
    let speakers = list_in(dir, SPEAKERS_FILE, SPEAKERS_INDEX_URL, parse_speaker_index, fresh_for, &fetch);
    match (headphones, speakers) {
        (Ok(mut all), Ok(more)) => {
            all.extend(more);
            Ok(all)
        }
        (Ok(one), Err(e)) | (Err(e), Ok(one)) => {
            log::warn!("one of the two lists could not be had: {e}");
            Ok(one)
        }
        (Err(e), Err(_)) => Err(e),
    }
}

fn list_in(dir: &Path, name: &str, url: &str, parse: fn(&str) -> Vec<Entry>, fresh_for: Duration, fetch: impl Fn(&str) -> Result<String, String>) -> Result<Vec<Entry>, String> {
    let parse_index = parse;
    let file = dir.join(name);
    let kept = std::fs::read_to_string(&file).ok().map(|page| parse_index(&page)).filter(|list| !list.is_empty());
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < fresh_for);
    if let (Some(list), true) = (&kept, fresh) {
        return Ok(list.clone());
    }
    match fetch(url) {
        Ok(page) if !parse_index(&page).is_empty() => {
            let _ = std::fs::create_dir_all(dir);
            if let Err(e) = std::fs::write(&file, &page) {
                log::warn!("the list of headphones could not be kept: {e}");
            }
            Ok(parse_index(&page))
        }
        Ok(_) => kept.ok_or_else(|| "what came back is not the list".to_owned()),
        Err(e) => kept.ok_or(e),
    }
}

/// A model's correction: from disk when it was fetched before, else fetched and kept.
pub fn correction_in(dir: &Path, entry: &Entry, fetch: impl Fn(&str) -> Result<String, String>) -> Result<Correction, String> {
    let file = dir.join(file_of(entry));
    if let Some(kept) = std::fs::read_to_string(&file).ok().and_then(|text| parse_parametric(&text).ok()) {
        return Ok(kept);
    }
    let text = fetch(&entry.eq_url())?;
    let correction = parse_parametric(&text)?;
    let _ = std::fs::create_dir_all(dir);
    if let Err(e) = std::fs::write(&file, &text) {
        log::warn!("the correction could not be kept: {e}");
    }
    Ok(correction)
}

/// A model's measurement, for drawing: from disk when it was fetched before, else fetched and kept. Without it the
/// correction still works, so a failure here is nothing more than an empty line.
pub fn measurement_in(dir: &Path, entry: &Entry, fetch: impl Fn(&str) -> Result<String, String>) -> Vec<(f32, f32)> {
    if entry.speakers {
        return Vec::new(); // spinorama's corrections come without a curve of this kind
    }
    let file = dir.join(cache_name(&entry.path).replace(".txt", ".csv"));
    if let Some(kept) = std::fs::read_to_string(&file).ok().and_then(|text| parse_measurement(&text).ok()) {
        return kept;
    }
    let Ok(text) = fetch(&entry.csv_url()) else { return Vec::new() };
    let Ok(measured) = parse_measurement(&text) else { return Vec::new() };
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&file, &text);
    measured
}

pub fn measurement_at(dir: &Path, entry: &Entry) -> Vec<(f32, f32)> {
    measurement_in(dir, entry, get)
}

/// The list and a correction kept in a folder of the caller's choosing (the MCP server's settings folder).
pub fn index_at(dir: &Path) -> Result<Vec<Entry>, String> {
    all_in(dir, INDEX_FRESH, get)
}

pub fn correction_at(dir: &Path, entry: &Entry) -> Result<Correction, String> {
    correction_in(dir, entry, get)
}

pub fn index() -> Result<Vec<Entry>, String> {
    all_in(&dir(), INDEX_FRESH, get)
}

pub fn correction(entry: &Entry) -> Result<Correction, String> {
    correction_in(&dir(), entry, get)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const PAGE: &str = "- [Sennheiser HD 650](./oratory1990/over-ear/Sennheiser%20HD%20650)\n";
    const EQ: &str = "Preamp: -6.1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70\n";

    #[test]
    fn the_list_is_fetched_once_and_then_read_from_disk() {
        let (d, calls) = (tempfile::tempdir().unwrap(), Cell::new(0));
        let fetch = |url: &str| {
            calls.set(calls.get() + 1);
            assert_eq!(url, INDEX_URL);
            Ok(PAGE.to_owned())
        };
        assert_eq!(index_in(d.path(), INDEX_FRESH, fetch).unwrap().len(), 1);
        assert_eq!(index_in(d.path(), INDEX_FRESH, fetch).unwrap()[0].name, "Sennheiser HD 650");
        assert_eq!(calls.get(), 1, "fresh on disk: not fetched again");
        assert_eq!(index_in(d.path(), Duration::ZERO, fetch).unwrap().len(), 1);
        assert_eq!(calls.get(), 2, "stale: fetched again");
    }

    #[test]
    fn an_old_list_is_better_than_none() {
        let d = tempfile::tempdir().unwrap();
        assert!(index_in(d.path(), INDEX_FRESH, |_| Err("offline".into())).is_err(), "nothing kept, nothing fetched");
        assert!(index_in(d.path(), INDEX_FRESH, |_| Ok("<html>404</html>".into())).is_err(), "an error page is not a list");
        assert!(!d.path().join(INDEX_FILE).exists(), "and is not kept as one");
        index_in(d.path(), INDEX_FRESH, |_| Ok(PAGE.into())).unwrap();
        assert_eq!(index_in(d.path(), Duration::ZERO, |_| Err("offline".into())).unwrap().len(), 1, "stale and offline: the kept list");
        assert_eq!(index_in(d.path(), Duration::ZERO, |_| Ok("<html>".into())).unwrap().len(), 1, "an error page does not replace it");
        assert!(std::fs::read_to_string(d.path().join(INDEX_FILE)).unwrap().contains("HD 650"));
    }

    #[test]
    fn a_correction_is_fetched_once_and_an_error_page_is_never_kept() {
        let (d, calls) = (tempfile::tempdir().unwrap(), Cell::new(0));
        let entry = &parse_index(PAGE)[0];
        assert!(correction_in(d.path(), entry, |_| Ok("404: Not Found".into())).is_err());
        assert!(correction_in(d.path(), entry, |_| Err("offline".into())).is_err());
        let fetch = |url: &str| {
            calls.set(calls.get() + 1);
            assert!(url.ends_with("Sennheiser%20HD%20650%20ParametricEQ.txt"), "{url}");
            Ok(EQ.to_owned())
        };
        assert_eq!(correction_in(d.path(), entry, fetch).unwrap().bands.len(), 1);
        assert_eq!(correction_in(d.path(), entry, |_| Err("offline".into())).unwrap().bands[0].freq, 105.0, "kept: no network needed");
        assert_eq!(calls.get(), 1);
        assert_eq!(cache_name("a/b c/D-1 (x)"), "a_b_c_D_1__x_.txt");
        // the measurement beside it: kept once fetched, and its absence is not an error
        assert!(measurement_in(d.path(), entry, |_| Err("offline".into())).is_empty());
        let csv = |url: &str| {
            assert!(url.ends_with("Sennheiser%20HD%20650.csv"), "{url}");
            Ok("frequency,error_smoothed\n100,1.5\n200,2.5\n".to_owned())
        };
        assert_eq!(measurement_in(d.path(), entry, csv), [(100.0, 1.5), (200.0, 2.5)]);
        assert_eq!(measurement_in(d.path(), entry, |_| Err("offline".into())).len(), 2);
    }

    #[test]
    fn headphones_and_loudspeakers_make_one_list_and_one_of_them_is_enough() {
        let d = tempfile::tempdir().unwrap();
        let both = |url: &str| if url == INDEX_URL { Ok(PAGE.to_owned()) } else { Ok(r#"{"tree":[{"path":"JBL 305P Mark ii","type":"tree"}]}"#.to_owned()) };
        let all = all_in(d.path(), INDEX_FRESH, both).unwrap();
        assert_eq!(all.iter().map(|e| (e.name.as_str(), e.speakers)).collect::<Vec<_>>(), [("Sennheiser HD 650", false), ("JBL 305P Mark ii", true)]);
        let e = tempfile::tempdir().unwrap();
        let only_headphones = |url: &str| if url == INDEX_URL { Ok(PAGE.to_owned()) } else { Err("rate limited".to_owned()) };
        assert_eq!(all_in(e.path(), INDEX_FRESH, only_headphones).unwrap().len(), 1);
        assert!(all_in(tempfile::tempdir().unwrap().path(), INDEX_FRESH, |_| Err("offline".into())).is_err());
        // a loudspeaker's correction is kept apart from headphones of the same name, and has no measurement to draw
        let speaker = &all[1];
        let eq = |url: &str| {
            assert!(url.ends_with("/datas/eq/JBL%20305P%20Mark%20ii/iir-autoeq.txt"), "{url}");
            Ok("EQ for JBL 305P Mark ii computed from ErinsAudioCorner data\nPreamp: -2.8 dB\nFilter  1: ON LS Fc 51 Hz Gain +2.96 dB Q 1.27\n".to_owned())
        };
        let c = correction_in(d.path(), speaker, eq).unwrap();
        assert_eq!((c.bands.len(), c.measured_by.as_deref()), (1, Some("ErinsAudioCorner")));
        assert!(d.path().join("speaker_JBL_305P_Mark_ii.txt").exists());
        assert!(measurement_in(d.path(), speaker, |_| panic!("nothing is fetched")).is_empty());
    }

    /// Needs the network: `cargo test -p eq-app --lib autoeq::tests::github -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn github_gives_the_list_and_a_model() {
        let d = tempfile::tempdir().unwrap();
        let list = index_in(d.path(), INDEX_FRESH, get).unwrap();
        println!("{} models; the first: {:?}", list.len(), list[0]);
        assert!(list.len() > 3000);
        let hd650 = eq_core::autoeq::search(&list, "sennheiser hd 650", 1)[0];
        let c = correction_in(d.path(), hd650, get).unwrap();
        println!("{} from {}: preamp {}, {} filters", hd650.name, hd650.source, c.preamp_db, c.bands.len());
        assert!(c.bands.len() >= 5);
    }
}
