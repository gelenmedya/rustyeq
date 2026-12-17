//! Equalizer APO on disk: where it is, whether its config is ours, and writing our tone into it.
//!
//! Its `config.txt` is one line when ours, `Include: rustyeq.txt`; everything the app sets goes into `rustyeq.txt`.
//! What was in `config.txt` before the app first took it over is kept once, in `config.rustyeq-backup.txt`.

use std::io;
use std::path::PathBuf;

use eq_core::config::{ConfigError, validate};

pub const TONE_FILE: &str = "rustyeq.txt";
pub const BACKUP_FILE: &str = "config.rustyeq-backup.txt";
pub const INCLUDE_LINE: &str = "Include: rustyeq.txt";
/// Exists for as long as a by-ear test has the flat tone in place; found again after a crash.
const TESTING_MARKER: &str = "rustyeq.testing";

#[derive(Clone, Debug, PartialEq)]
pub struct Apo {
    pub install: PathBuf,
    pub config: PathBuf,
}

#[derive(Debug, PartialEq)]
pub enum Owner {
    /// `config.txt` includes our file and nothing else.
    Ours,
    /// Something else is in `config.txt`: Peace, a hand-written setup, another tool.
    Other,
    NoConfig,
}

#[derive(Debug)]
pub enum WriteError {
    /// The text would be half-ignored by Equalizer APO; nothing was written.
    Invalid(ConfigError),
    Io(io::Error),
}

impl From<io::Error> for WriteError {
    fn from(e: io::Error) -> Self {
        WriteError::Io(e)
    }
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Invalid(e) => write!(f, "{e:?}"),
            WriteError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl Apo {
    /// Where Equalizer APO's installer says it is; `None` when it is not installed.
    pub fn find() -> Option<Apo> {
        let key = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\EqualizerAPO").ok()?;
        let install = key.get_string("InstallPath").ok()?;
        let config = key.get_string("ConfigPath").ok()?;
        Some(Apo { install: install.into(), config: config.into() })
    }

    /// A known place, for tests.
    pub fn at(install: PathBuf, config: PathBuf) -> Apo {
        Apo { install, config }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.config.join(name)
    }

    pub fn owner(&self) -> io::Result<Owner> {
        let text = match std::fs::read_to_string(self.file("config.txt")) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Owner::NoConfig),
            Err(e) => return Err(e),
        };
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        Ok(if lines.next() == Some(INCLUDE_LINE) && lines.next().is_none() { Owner::Ours } else { Owner::Other })
    }

    /// Makes `config.txt` ours. What was there the first time is kept; later calls never touch that copy.
    pub fn take_over(&self) -> io::Result<()> {
        let (config, backup) = (self.file("config.txt"), self.file(BACKUP_FILE));
        if !backup.exists() && config.exists() && self.owner()? != Owner::Ours {
            std::fs::copy(&config, &backup)?;
        }
        std::fs::write(config, format!("{INCLUDE_LINE}\r\n"))
    }

    /// Puts back what was in `config.txt` before the app first took it over. `false` when nothing was kept.
    pub fn restore_previous(&self) -> io::Result<bool> {
        let backup = self.file(BACKUP_FILE);
        if !backup.exists() {
            return Ok(false);
        }
        std::fs::copy(backup, self.file("config.txt"))?;
        Ok(true)
    }

    /// Writes the tone, whole, in one write; a text Equalizer APO would half-ignore is refused and the old one stays.
    pub fn write_tone(&self, text: &str) -> Result<(), WriteError> {
        validate(text).map_err(WriteError::Invalid)?;
        Ok(std::fs::write(self.file(TONE_FILE), text)?)
    }

    /// Puts the flat tone in place for a by-ear test and leaves a mark, so that a crash cannot leave it there for good.
    pub fn begin_test(&self, flat: &str) -> Result<(), WriteError> {
        validate(flat).map_err(WriteError::Invalid)?;
        std::fs::write(self.file(TESTING_MARKER), b"")?;
        self.write_tone(flat)
    }

    /// Puts the tone back and only then removes the mark.
    pub fn end_test(&self, tone: &str) -> Result<(), WriteError> {
        self.write_tone(tone)?;
        match std::fs::remove_file(self.file(TESTING_MARKER)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub fn interrupted_test(&self) -> bool {
        self.file(TESTING_MARKER).exists()
    }

    /// Equalizer APO's own tool for choosing which sound devices it works on.
    pub fn device_selector(&self) -> PathBuf {
        self.install.join("DeviceSelector.exe")
    }
}

/// The sample rate Windows mixes at for the default output, which is the rate Equalizer APO's filters run at.
pub fn output_sample_rate() -> Option<f64> {
    use windows::Win32::Media::Audio::{IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
        let mix = client.GetMixFormat().ok()?;
        let rate = (*mix).nSamplesPerSec;
        CoTaskMemFree(Some(mix as *const _));
        Some(rate as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const GOOD: &str = "# t\r\nPreamp: -3 dB\r\nChannel: L R\r\nFilter: ON PK Fc 60 Hz Gain 3 dB Q 1\r\n";

    fn read(d: &tempfile::TempDir, name: &str) -> String {
        std::fs::read_to_string(d.path().join(name)).unwrap()
    }

    #[test]
    fn taking_over_backs_up_once() {
        let d = tempdir().unwrap();
        std::fs::write(d.path().join("config.txt"), "Include: peace.txt\r\n").unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        assert_eq!(a.owner().unwrap(), Owner::Other);
        a.take_over().unwrap();
        assert_eq!(a.owner().unwrap(), Owner::Ours);
        std::fs::write(d.path().join("config.txt"), "Preamp: -1 dB\r\n").unwrap();
        a.take_over().unwrap();
        assert_eq!(read(&d, BACKUP_FILE), "Include: peace.txt\r\n");
        assert!(a.restore_previous().unwrap());
        assert_eq!(read(&d, "config.txt"), "Include: peace.txt\r\n");
    }

    #[test]
    fn a_foreign_rewrite_is_seen() {
        let d = tempdir().unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        a.take_over().unwrap();
        assert_eq!(a.owner().unwrap(), Owner::Ours);
        std::fs::write(d.path().join("config.txt"), "Include: peace.txt\r\n").unwrap();
        assert_eq!(a.owner().unwrap(), Owner::Other);
        std::fs::write(d.path().join("config.txt"), "Include: rustyeq.txt\r\nInclude: peace.txt\r\n").unwrap();
        assert_eq!(a.owner().unwrap(), Owner::Other, "our line beside someone else's is two equalizers stacked");
    }

    #[test]
    fn no_config_txt_is_its_own_state() {
        let d = tempdir().unwrap();
        assert_eq!(Apo::at(d.path().into(), d.path().into()).owner().unwrap(), Owner::NoConfig);
    }

    #[test]
    fn nothing_to_restore_without_a_backup() {
        let d = tempdir().unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        a.take_over().unwrap(); // there was no config.txt, so there is nothing to keep
        assert!(!a.restore_previous().unwrap());
        assert_eq!(a.owner().unwrap(), Owner::Ours);
    }

    #[test]
    fn an_invalid_tone_is_never_written() {
        let d = tempdir().unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        a.write_tone(GOOD).unwrap();
        assert!(matches!(a.write_tone("Preamp:  dB\r\n"), Err(WriteError::Invalid(ConfigError::NoPreamp))));
        assert_eq!(read(&d, TONE_FILE), GOOD);
    }

    #[test]
    fn an_interrupted_test_is_found_again() {
        let d = tempdir().unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        assert!(!a.interrupted_test());
        a.begin_test("# t\r\nPreamp: 0 dB\r\n").unwrap();
        assert!(a.interrupted_test());
        let b = Apo::at(d.path().into(), d.path().into()); // the app, started again after it died
        assert!(b.interrupted_test());
        b.end_test(GOOD).unwrap();
        assert!(!b.interrupted_test());
        assert_eq!(read(&d, TONE_FILE), GOOD);
    }

    #[test]
    fn a_test_that_cannot_put_the_tone_back_stays_marked() {
        let d = tempdir().unwrap();
        let a = Apo::at(d.path().into(), d.path().into());
        a.begin_test("# t\r\nPreamp: 0 dB\r\n").unwrap();
        assert!(a.end_test("not a config").is_err());
        assert!(a.interrupted_test(), "the flat tone is still in place, so the next start must try again");
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_an_error_not_a_silence() {
        let a = Apo::at(r"Z:\nope".into(), r"Z:\nope".into());
        assert!(matches!(a.write_tone(GOOD), Err(WriteError::Io(_))));
    }

    #[test]
    fn the_device_selector_is_beside_the_engine() {
        let a = Apo::at(r"C:\Program Files\EqualizerAPO".into(), r"C:\x".into());
        assert_eq!(a.device_selector(), PathBuf::from(r"C:\Program Files\EqualizerAPO\DeviceSelector.exe"));
    }

    #[test]
    fn a_sample_rate_when_there_is_a_device() {
        assert!(output_sample_rate().is_none_or(|r| (8000.0..=768000.0).contains(&r)));
    }
}

/// Against the real engine. Needs Equalizer APO; swaps the live config for a few seconds at a time and puts it back:
/// `cargo test -p eq-win --lib apo::live -- --ignored --test-threads=1`
#[cfg(test)]
mod live {
    use super::*;
    use crate::bench::{LiveConfigGuard, sweep_peak_db, tone_out};
    use eq_core::config::{Mode, config_text};
    use eq_core::speaker::builtin;
    use eq_core::tone::{Role, Tone};

    const FS: f64 = 48000.0;

    fn engine() -> Apo {
        Apo::find().expect("Equalizer APO is not installed")
    }

    /// How many dB louder than it went in a tone came out, the preamp taken out of the sum.
    fn gain_db(out: f32, input: f32, preamp_db: f64) -> f64 {
        20.0 * (out as f64 / input as f64).log10() - preamp_db
    }

    #[test]
    #[ignore]
    fn our_curve_is_what_the_engine_does() {
        let (a, sp, tone) = (engine(), builtin().remove(0), Tone::owners());
        let chain = tone.chain(Some(&sp));
        let preamp = chain.preamp_db(Some(FS));
        let _g = LiveConfigGuard::swap(&a, &config_text(&tone, Some(&sp), Mode::Normal, Some(FS))).unwrap();
        for f in [40.0, 55.0, 80.0, 150.0, 1000.0] {
            let got = gain_db(tone_out(&a, f, 0.2, 0.2).unwrap().0, 0.2, preamp);
            assert!((got - chain.gain_db(f, FS)).abs() < 0.25, "{f} Hz: engine {got:.2}, ours {:.2}", chain.gain_db(f, FS));
        }
    }

    /// HPQ and LPQ are the engine's pass filters with a Q of one's own; ours must be the same curves.
    #[test]
    #[ignore]
    fn pass_filters_with_q_sound_as_computed() {
        use eq_core::filter::Kind;
        use eq_core::tone::Band;
        let a = engine();
        let mut tone = Tone::for_speaker(None);
        tone.bands.push(Band { kind: Kind::HighPass, freq: 120.0, gain_db: 0.0, q: 2.0, role: None });
        tone.bands.push(Band { kind: Kind::LowPass, freq: 9000.0, gain_db: 0.0, q: 1.5, role: None });
        let chain = tone.chain(None);
        let preamp = chain.preamp_db(Some(FS));
        let _g = LiveConfigGuard::swap(&a, &config_text(&tone, None, Mode::Normal, Some(FS))).unwrap();
        for f in [60.0, 120.0, 1000.0, 9000.0, 15000.0] {
            let got = gain_db(tone_out(&a, f, 0.2, 0.2).unwrap().0, 0.2, preamp);
            assert!((got - chain.gain_db(f, FS)).abs() < 0.3, "{f} Hz: engine {got:.2}, ours {:.2}", chain.gain_db(f, FS));
        }
    }

    #[test]
    #[ignore]
    fn no_built_in_tone_clips_a_full_scale_sweep() {
        let (a, sp) = (engine(), builtin().remove(0));
        let mut loud = Tone::owners();
        loud.band_mut(Role::Bass).gain_db = 12.0;
        loud.band_mut(Role::Treble).gain_db = 12.0;
        for tone in [Tone::owners(), loud] {
            let _g = LiveConfigGuard::swap(&a, &config_text(&tone, Some(&sp), Mode::Normal, Some(FS))).unwrap();
            let peak = sweep_peak_db(&a).unwrap();
            assert!(peak <= 0.0, "a full-scale sweep reaches {peak:.2} dB");
        }
    }

    #[test]
    #[ignore]
    fn width_leaves_the_centre_alone_and_raises_the_side() {
        let (a, sp, tone) = (engine(), builtin().remove(0), Tone::owners());
        let chain = tone.chain(Some(&sp));
        let preamp = chain.preamp_db(Some(FS));
        let _g = LiveConfigGuard::swap(&a, &config_text(&tone, Some(&sp), Mode::Normal, Some(FS))).unwrap();
        let centre = gain_db(tone_out(&a, 450.0, 0.2, 0.2).unwrap().0, 0.2, preamp);
        assert!((centre - chain.gain_db(450.0, FS)).abs() < 0.1, "centre {centre:.2}");
        let side = gain_db(tone_out(&a, 450.0, 0.2, -0.2).unwrap().0, 0.2, preamp);
        assert!((side - chain.gain_db(450.0, FS) - 6.0).abs() < 0.25, "side {side:.2}");
    }

    #[test]
    #[ignore]
    fn delta_of_a_flat_tone_is_silence() {
        let a = engine();
        let _g = LiveConfigGuard::swap(&a, &config_text(&Tone::for_speaker(None), None, Mode::Delta, Some(FS))).unwrap();
        let (l, r) = tone_out(&a, 1000.0, 0.2, 0.2).unwrap();
        assert!(l < 0.0005 && r < 0.0005, "{l} {r}");
    }

    #[test]
    #[ignore]
    fn delta_of_the_owners_tone_is_the_bass_it_adds() {
        let (a, sp) = (engine(), builtin().remove(0));
        let _g = LiveConfigGuard::swap(&a, &config_text(&Tone::owners(), Some(&sp), Mode::Delta, Some(FS))).unwrap();
        let (bass, _) = tone_out(&a, 55.0, 0.2, 0.2).unwrap();
        let (mid, _) = tone_out(&a, 1000.0, 0.2, 0.2).unwrap();
        assert!(bass > 20.0 * mid, "55 Hz {bass}, 1 kHz {mid}");
    }

    #[test]
    #[ignore]
    fn the_tone_reaches_the_engine_through_our_include_line() {
        let (a, sp, tone) = (engine(), builtin().remove(0), Tone::owners());
        let chain = tone.chain(Some(&sp));
        let _g = LiveConfigGuard::swap(&a, "# placeholder\r\n").unwrap();
        a.write_tone(&config_text(&tone, Some(&sp), Mode::Normal, Some(FS))).unwrap();
        a.take_over().unwrap();
        assert_eq!(a.owner().unwrap(), Owner::Ours);
        let got = gain_db(tone_out(&a, 55.0, 0.2, 0.2).unwrap().0, 0.2, chain.preamp_db(Some(FS)));
        assert!((got - chain.gain_db(55.0, FS)).abs() < 0.25, "{got:.2}");
    }
}
