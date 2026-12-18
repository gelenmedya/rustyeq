//! What the app remembers between runs: %APPDATA%\rustyeq\settings.toml.

use std::path::PathBuf;

use eq_core::tone::Tone;
use serde::{Deserialize, Serialize};

/// Headphones picked from AutoEq's list, with the correction that was fetched for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Headphone {
    pub name: String,
    /// Who measured them ("oratory1990", ...): shown as credit.
    pub source: String,
    /// The model's folder under AutoEq's results.
    pub path: String,
    pub bands: Vec<eq_core::tone::Band>,
    /// Loudspeakers (from spinorama.org), not headphones: their own test's limit still counts.
    #[serde(default)]
    pub speakers: bool,
    /// How far the measured response is from the target, in dB over Hz: what the correction answers. Empty when it
    /// could not be fetched.
    #[serde(default)]
    pub measured: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A built-in speaker's id, or "custom".
    pub speaker: Option<String>,
    /// The -3 dB figure the user typed in from the box.
    pub custom_limit_hz: Option<f32>,
    /// What the speaker test found.
    pub tested_limit_hz: Option<f32>,
    /// "tr" or "en"; unset follows Windows.
    pub language: Option<String>,
    /// The room test's marks: "booms", "vanishes" or "good", and the frequency.
    pub marks: Vec<(String, f32)>,
    /// The name shown on the tone pill, when the tone is one that was picked and not changed since.
    pub tone_name: Option<String>,
    /// True when the headphones' correction was switched off.
    pub correction_off: bool,
    /// When Windows had started (seconds since 1970) at the time Equalizer APO's devices were last changed from the
    /// app: while it is still that start of Windows, the change waits for a restart.
    pub apo_changed_boot: Option<u64>,
    /// Where rustyeq's own engine and Equalizer APO's pre-mix copy share the device: the tone is played by Equalizer APO
    /// instead of the engine (to compare the two).
    pub play_with_apo: bool,
    /// Equalizer APO is used too (Settings): its config is written, its menu and messages shown. Off by default: rustyeq's
    /// own engine plays the tone, and Equalizer APO, if installed, is given a flat config so it adds nothing.
    pub use_apo: bool,
    /// The engine's filters matched to the analog curve up to Nyquist (Vicanek) instead of the cookbook's (Settings).
    pub matched_filters: bool,
    /// Last, because TOML wants tables after plain values.
    pub tone: Option<Tone>,
    pub headphone: Option<Headphone>,
}

pub const FILE: &str = "settings.toml";

/// Where settings and tones live. `RUSTYEQ_CONFIG_DIR` points it elsewhere, for tests and for a portable copy.
pub fn dir() -> PathBuf {
    dir_from(std::env::var_os("RUSTYEQ_CONFIG_DIR").map(PathBuf::from))
}

fn dir_from(over: Option<PathBuf>) -> PathBuf {
    over.unwrap_or_else(|| dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("rustyeq"))
}

impl Settings {
    pub fn load() -> Settings {
        Settings::load_from(&dir())
    }

    /// The settings in `folder`. A file that cannot be read as settings is set aside as `settings.toml.bad`, never deleted.
    pub fn load_from(folder: &std::path::Path) -> Settings {
        let path = folder.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else { return Settings::default() };
        match toml::from_str::<Settings>(&text) {
            Ok(mut s) => {
                if let Some(t) = &mut s.tone {
                    t.clamp();
                }
                s
            }
            Err(e) => {
                log::warn!("settings.toml could not be read ({e}); starting fresh and keeping it as settings.toml.bad");
                let _ = std::fs::rename(&path, folder.join("settings.toml.bad"));
                Settings::default()
            }
        }
    }

    pub fn save(&self) {
        if let Err(e) = self.save_in(&dir()) {
            log::warn!("settings could not be saved: {e}");
        }
    }

    pub fn save_in(&self, folder: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(folder.join(FILE), text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let s = Settings {
            tone: Some(Tone::owners()),
            speaker: Some("jbl-305p-mkii".into()),
            tested_limit_hz: Some(50.0),
            marks: vec![("booms".into(), 60.0), ("good".into(), 55.0)],
            ..Settings::default()
        };
        s.save_in(d.path()).unwrap();
        assert_eq!(Settings::load_from(d.path()), s);
    }

    #[test]
    fn a_broken_settings_file_is_a_fresh_start() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(FILE), "tone = [").unwrap();
        assert_eq!(Settings::load_from(d.path()), Settings::default());
        assert_eq!(std::fs::read_to_string(d.path().join("settings.toml.bad")).unwrap(), "tone = [");
    }

    #[test]
    fn no_file_is_the_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load_from(&d.path().join("not-there")), Settings::default());
    }

    #[test]
    fn a_tone_from_a_file_is_brought_into_range() {
        let d = tempfile::tempdir().unwrap();
        let mut wild = Tone::owners();
        wild.width = 40.0;
        Settings { tone: Some(wild), ..Settings::default() }.save_in(d.path()).unwrap();
        assert_eq!(Settings::load_from(d.path()).tone.unwrap().width, 1.5);
    }

    #[test]
    fn the_folder_can_be_pointed_elsewhere() {
        assert!(dir_from(Some("C:/somewhere".into())).ends_with("somewhere"));
        assert!(dir_from(None).ends_with("rustyeq"));
    }
}

impl gpui_kit::Global for Settings {}
