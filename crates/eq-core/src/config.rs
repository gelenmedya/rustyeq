//! The text Equalizer APO reads. It ignores a line it cannot parse without a word, so what is written here is
//! built from checked numbers and checked again before it leaves.

use crate::chain::{Chain, Stage};
use crate::filter::Kind;
use crate::speaker::Speaker;
use crate::tone::Tone;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// The tone.
    Normal,
    /// No tone, but the tone's preamp, so that switching it off and on compares at one loudness.
    Bypass,
    /// Only what the tone adds or removes: the processed sound minus the unprocessed one.
    Delta,
    /// Nothing at all, for the by-ear tests.
    Flat,
}

#[derive(Debug, PartialEq)]
pub enum ConfigError {
    /// The first setting is not a preamp with a number in it.
    NoPreamp,
    BadLine(String),
    NotAscii,
}

pub const HEADER: &str = "# rustyeq 1 - written by the app, edits are overwritten";

/// A number as Equalizer APO wants it: a point for the decimal mark whatever the system's locale says,
/// at most two decimals, no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{:.2}", if v.is_finite() { v } else { 0.0 });
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

/// The knee of a pass filter written without a Q.
const PASS_Q: f64 = 0.7071;

fn filter_line(s: &Stage) -> String {
    let code = match s.kind {
        Kind::HighPass | Kind::LowPass => {
            // Equalizer APO's HP and LP have the flattest knee (Q 0.7071); any other knee is HPQ or LPQ with its Q
            let code = if s.kind == Kind::HighPass { "HP" } else { "LP" };
            return if (s.q - PASS_Q).abs() < 0.005 { format!("Filter: ON {code} Fc {} Hz", num(s.freq)) } else { format!("Filter: ON {code}Q Fc {} Hz Q {}", num(s.freq), num(s.q)) };
        }
        Kind::LowShelf => "LSC",
        Kind::HighShelf => "HSC",
        Kind::Peak => "PK",
    };
    format!("Filter: ON {code} Fc {} Hz Gain {} dB Q {}", num(s.freq), num(s.gain_db), num(s.q))
}

/// The tone's own lines. Its filters name their channels so that they leave alone the copy `Delta` keeps.
fn tone_lines(chain: &Chain) -> Vec<String> {
    let mut l = Vec::new();
    if chain.pre.is_empty() && chain.main.is_empty() && chain.side.is_empty() {
        return l;
    }
    l.push("Channel: L R".into());
    l.extend(chain.pre.iter().chain(&chain.main).map(filter_line));
    if !chain.side.is_empty() {
        // split into what the channels share (M) and what differs (S), equalize S alone, put them back together
        l.push("Copy: M=0.5*L+0.5*R S=0.5*L+-0.5*R".into());
        l.push("Channel: S".into());
        l.extend(chain.side.iter().map(filter_line));
        l.push("Channel: L R".into());
        l.push("Copy: L=M+S R=M+-1*S".into());
    }
    l
}

/// The whole file for `rustyeq.txt`.
pub fn config_text(tone: &Tone, sp: Option<&Speaker>, mode: Mode, device_rate: Option<f64>) -> String {
    config_text_with(tone, sp, &[], mode, device_rate)
}

/// The whole file, for a tone over a correction for the output device (a headphone's).
pub fn config_text_with(tone: &Tone, sp: Option<&Speaker>, correction: &[crate::tone::Band], mode: Mode, device_rate: Option<f64>) -> String {
    let chain = tone.chain_with(sp, correction);
    let mut l = vec![HEADER.to_owned()];
    if mode == Mode::Flat {
        l.push("Preamp: 0 dB".into());
    } else {
        l.push(format!("Preamp: {} dB", num(chain.preamp_db(device_rate).min(0.0))));
        match mode {
            Mode::Normal => l.extend(tone_lines(&chain)),
            Mode::Delta => {
                l.push("Copy: DL=L DR=R".into());
                l.extend(tone_lines(&chain));
                l.push("Copy: L=L+-1*DL R=R+-1*DR".into());
                l.push("Channel: L R".into());
            }
            Mode::Bypass | Mode::Flat => {}
        }
    }
    let mut text = l.join("\r\n");
    text.push_str("\r\n");
    text
}

/// The same text for one of Equalizer APO's stages only (`pre-mix` or `post-mix`): `Stage:` after the header.
/// Measured on build 26300: where rustyeq's engine took the post-mix slot, Equalizer APO's pre-mix copy applies the
/// tone by itself (it does so wherever its own post-mix copy is missing), so with both on a device the engine's turn
/// needs `Stage: post-mix`, or the tone is applied twice.
pub fn in_stage(text: &str, stage: &str) -> String {
    match text.split_once("\r\n") {
        Some((header, rest)) if header == HEADER => format!("{header}\r\nStage: {stage}\r\n{rest}"),
        _ => format!("Stage: {stage}\r\n{text}"),
    }
}

fn is_number(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, "0"));
    !whole.is_empty() && !frac.is_empty() && whole.bytes().all(|b| b.is_ascii_digit()) && frac.bytes().all(|b| b.is_ascii_digit())
}

fn is_preamp(line: &str) -> bool {
    line.strip_prefix("Preamp: ").and_then(|r| r.strip_suffix(" dB")).is_some_and(|n| is_number(n) && (n == "0" || n.starts_with('-')))
}

/// Every `Fc`, `Gain` and `Q` in a filter line is followed by a number.
fn filter_ok(line: &str) -> bool {
    let words: Vec<&str> = line.split(' ').collect();
    let after = |key: &str| words.iter().position(|w| *w == key).map(|i| words.get(i + 1).copied().unwrap_or(""));
    ["Fc", "Gain", "Q"].iter().all(|k| after(k).is_none_or(is_number)) && after("Fc").is_some()
}

/// Refuses a text that Equalizer APO would half-ignore. Meant for what this module writes, not for arbitrary config files.
pub fn validate(text: &str) -> Result<(), ConfigError> {
    if !text.is_ascii() {
        return Err(ConfigError::NotAscii);
    }
    let mut settings = text.lines().map(str::trim_end).filter(|l| !l.is_empty() && !l.starts_with('#') && *l != "Stage: pre-mix" && *l != "Stage: post-mix");
    if !settings.next().is_some_and(is_preamp) {
        return Err(ConfigError::NoPreamp);
    }
    for line in settings {
        let ok = !line.contains("  ")
            && (is_preamp(line) || line.starts_with("Copy: ") || line.starts_with("Channel: ") || (line.starts_with("Filter: ON ") && filter_ok(line)));
        if !ok {
            return Err(ConfigError::BadLine(line.to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker::builtin;
    use crate::tone::Role;

    fn lines(m: Mode) -> Vec<String> {
        let sp = builtin().remove(0);
        config_text(&Tone::owners(), Some(&sp), m, Some(48000.0)).lines().map(str::to_owned).collect()
    }

    #[test]
    fn a_tone_for_one_stage_says_so_once_and_still_validates() {
        let text = in_stage(&config_text(&Tone::owners(), None, Mode::Normal, Some(48000.0)), "post-mix");
        let l: Vec<&str> = text.lines().collect();
        assert_eq!((l[0], l[1]), (HEADER, "Stage: post-mix"));
        assert!(l[2].starts_with("Preamp: "));
        assert_eq!(validate(&text), Ok(()));
    }

    #[test]
    fn the_owners_tone_as_text() {
        let l = lines(Mode::Normal);
        assert_eq!(l[0], "# rustyeq 1 - written by the app, edits are overwritten");
        assert!(l[1].starts_with("Preamp: -7.") && l[1].ends_with(" dB"), "{}", l[1]);
        assert_eq!(
            &l[2..],
            [
                "Channel: L R",
                "Filter: ON HP Fc 35 Hz",
                "Filter: ON LSC Fc 75 Hz Gain 6 dB Q 0.71",
                "Filter: ON PK Fc 60 Hz Gain 4 dB Q 1.2",
                "Filter: ON PK Fc 60 Hz Gain -4 dB Q 10",
                "Filter: ON PK Fc 70 Hz Gain -4 dB Q 10",
                "Copy: M=0.5*L+0.5*R S=0.5*L+-0.5*R",
                "Channel: S",
                "Filter: ON PK Fc 450 Hz Gain 6 dB Q 0.8",
                "Filter: ON HSC Fc 7000 Hz Gain 5 dB Q 0.71",
                "Channel: L R",
                "Copy: L=M+S R=M+-1*S"
            ]
        );
    }

    #[test]
    fn bypass_keeps_only_the_preamp() {
        let (n, b) = (lines(Mode::Normal), lines(Mode::Bypass));
        assert_eq!(b.len(), 2);
        assert_eq!(b[1], n[1]);
    }

    #[test]
    fn delta_wraps_the_tone() {
        let (n, d) = (lines(Mode::Normal), lines(Mode::Delta));
        assert_eq!(d[1], n[1]);
        assert_eq!(d[2], "Copy: DL=L DR=R");
        assert_eq!(&d[3..d.len() - 2], &n[2..]);
        assert_eq!(&d[d.len() - 2..], ["Copy: L=L+-1*DL R=R+-1*DR", "Channel: L R"]);
    }

    #[test]
    fn flat_is_for_the_tests() {
        assert_eq!(lines(Mode::Flat)[1..], ["Preamp: 0 dB"]);
    }

    #[test]
    fn width_zero_writes_no_width_lines() {
        let mut t = Tone::owners();
        t.width = 0.0;
        assert!(!config_text(&t, None, Mode::Normal, None).contains("Copy:"));
    }

    #[test]
    fn crlf_ascii_and_never_a_comma() {
        let t = config_text(&Tone::owners(), None, Mode::Delta, None);
        assert!(t.is_ascii() && t.ends_with("\r\n") && !t.replace("\r\n", "").contains('\n'));
        // the header comment has a comma in its sentence; no line Equalizer APO acts on may have one
        assert!(t.lines().filter(|l| !l.starts_with('#')).all(|l| !l.contains(',')));
        assert_eq!(t.lines().filter(|l| l.starts_with('#')).count(), 1);
    }

    #[test]
    fn numbers_are_trimmed() {
        let mut t = Tone::for_speaker(None);
        t.band_mut(Role::Bass).gain_db = 2.50;
        t.band_mut(Role::Bass).freq = 80.0;
        assert!(config_text(&t, None, Mode::Normal, None).contains("Filter: ON LSC Fc 80 Hz Gain 2.5 dB Q 0.71"));
    }

    #[test]
    fn every_mode_validates() {
        for m in [Mode::Normal, Mode::Bypass, Mode::Delta, Mode::Flat] {
            let sp = builtin().remove(0);
            assert_eq!(validate(&config_text(&Tone::owners(), Some(&sp), m, None)), Ok(()));
        }
    }

    #[test]
    fn the_missing_number_that_bit_us_is_refused() {
        assert_eq!(validate("Preamp:  dB\r\nFilter: ON PK Fc 60 Hz Gain 4 dB Q 1.2\r\n"), Err(ConfigError::NoPreamp));
    }

    #[test]
    fn a_stray_line_is_refused() {
        assert!(matches!(validate("Preamp: -3 dB\r\nTrue\r\n"), Err(ConfigError::BadLine(_))));
    }

    #[test]
    fn the_maximum_tone_validates() {
        let mut t = Tone::owners();
        for b in &mut t.bands {
            b.gain_db = 15.0;
        }
        t.width = 1.5;
        t.clamp();
        assert_eq!(validate(&config_text(&t, None, Mode::Normal, None)), Ok(()));
    }

    #[test]
    fn a_filter_without_its_number_is_refused() {
        assert!(matches!(validate("Preamp: -3 dB\r\nFilter: ON PK Fc 60 Hz Gain dB Q 1.2\r\n"), Err(ConfigError::BadLine(_))));
        assert!(matches!(validate("Preamp: -3 dB\r\nFilter: ON PK Fc 60 Hz Gain 4,5 dB Q 1.2\r\n"), Err(ConfigError::BadLine(_))));
    }

    #[test]
    fn nothing_but_comments_has_no_preamp() {
        assert_eq!(validate("# only this\r\n"), Err(ConfigError::NoPreamp));
        assert_eq!(validate("Pr\u{e9}amp: -3 dB\r\n"), Err(ConfigError::NotAscii));
    }

    #[test]
    fn a_tone_switched_off_writes_nothing_but_a_zero_preamp() {
        let mut t = Tone::owners();
        t.enabled = false;
        assert_eq!(config_text(&t, None, Mode::Normal, None), format!("{HEADER}\r\nPreamp: 0 dB\r\n"));
    }

    #[test]
    fn pass_filters_the_user_adds_carry_their_q() {
        let sp = crate::speaker::builtin().remove(0);
        let mut tone = Tone::for_speaker(Some(&sp));
        let pass = |kind, freq, q| crate::tone::Band { kind, freq, gain_db: 0.0, q, role: None };
        tone.bands.push(pass(Kind::HighPass, 120.0, 2.0));
        tone.bands.push(pass(Kind::LowPass, 9000.0, 0.7071));
        let text = config_text(&tone, Some(&sp), Mode::Normal, Some(48000.0));
        assert!(text.contains("Filter: ON HPQ Fc 120 Hz Q 2\r\n"), "{text}");
        assert!(text.contains("Filter: ON LP Fc 9000 Hz\r\n"), "{text}");
        assert!(text.contains("Filter: ON HP Fc 35 Hz\r\n"), "the protection filter is written as before: {text}");
        assert_eq!(validate(&text), Ok(()));
    }
}
