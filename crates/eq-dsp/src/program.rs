//! A tone as the engine takes it, and its text form (`tone.txt`). Format: docs/ENGINE.md, "The tone file".

use std::fmt;

/// The second-order filter kinds, as in eq-core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Peak,
    LowShelf,
    HighShelf,
    HighPass,
    LowPass,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    pub kind: Kind,
    pub freq: f64,
    /// Ignored by the two passes.
    pub gain_db: f64,
    pub q: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Preamp, then the tone.
    Normal,
    /// The preamp only, so that switching the tone off and on compares at one loudness.
    Bypass,
    /// Only what the tone adds or removes: (preamp + tone) minus (preamp alone).
    Delta,
    /// Nothing at all: the sound passes untouched.
    Flat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub mode: Mode,
    /// Applied to every channel before the filters; 0 or below.
    pub preamp_db: f64,
    pub design: crate::Design,
    /// The output device's correction (a headphone's), on every channel but the LFE.
    pub pre: Vec<Stage>,
    /// The tone, on every channel but the LFE, after `pre`.
    pub main: Vec<Stage>,
    /// Applied to the side (difference) signal of channels 0 and 1 only, after `main`.
    pub side: Vec<Stage>,
}

/// At most this many stages in each of `pre`, `main` and `side`; a longer list is refused when parsed.
pub const MAX_STAGES: usize = 64;

const HEADER: &str = "rustyeq-engine 1";

#[derive(Debug, PartialEq)]
pub enum ParseError {
    /// The first line is not `rustyeq-engine 1`.
    Header,
    /// A line that is not understood, with its number (1-based) and text.
    Line(usize, String),
    TooManyStages,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Header => write!(f, "the first line is not \"{HEADER}\""),
            ParseError::Line(n, text) => write!(f, "line {n} is not understood: {text}"),
            ParseError::TooManyStages => write!(f, "more than {MAX_STAGES} stages in one list"),
        }
    }
}

impl std::error::Error for ParseError {}

impl Program {
    /// Sound passes untouched.
    pub fn flat() -> Program {
        Program { mode: Mode::Flat, preamp_db: 0.0, design: crate::Design::Cookbook, pre: vec![], main: vec![], side: vec![] }
    }

    /// The text form, CRLF line ends, numbers with a point whatever the locale.
    pub fn to_text(&self) -> String {
        // `{}` on an f64 is the shortest text that reads back as the same number, never has an exponent, and always uses
        // a point: exactly what `parse` accepts, so the round trip is exact.
        let mut t = format!("{HEADER}\r\n");
        let mode = match self.mode {
            Mode::Normal => "normal",
            Mode::Bypass => "bypass",
            Mode::Delta => "delta",
            Mode::Flat => "flat",
        };
        t += &format!("mode {mode}\r\npreamp {}\r\n", self.preamp_db);
        t += match self.design {
            crate::Design::Cookbook => "design cookbook\r\n",
            crate::Design::Matched => "design matched\r\n",
        };
        for (key, list) in [("pre", &self.pre), ("main", &self.main), ("side", &self.side)] {
            for s in list {
                let kind = match s.kind {
                    Kind::Peak => "PK",
                    Kind::LowShelf => "LS",
                    Kind::HighShelf => "HS",
                    Kind::HighPass => "HP",
                    Kind::LowPass => "LP",
                };
                t += &format!("{key} {kind} {} {} {}\r\n", s.freq, s.gain_db, s.q);
            }
        }
        t
    }

    /// Reads the text form. Unknown keys are an error, not ignored: the app and the engine are released together.
    pub fn parse(text: &str) -> Result<Program, ParseError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(ParseError::Header);
        }
        let mut p = Program::flat();
        p.mode = Mode::Normal;
        let (mut seen_mode, mut seen_preamp, mut seen_design) = (false, false, false);
        for (i, raw) in lines.enumerate() {
            let no = i + 2;
            let bad = || ParseError::Line(no, raw.to_string());
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let w: Vec<&str> = line.split_ascii_whitespace().collect();
            match (w[0], w.len()) {
                ("mode", 2) if !seen_mode => {
                    p.mode = match w[1] {
                        "normal" => Mode::Normal,
                        "bypass" => Mode::Bypass,
                        "delta" => Mode::Delta,
                        "flat" => Mode::Flat,
                        _ => return Err(bad()),
                    };
                    seen_mode = true;
                }
                ("preamp", 2) if !seen_preamp => {
                    p.preamp_db = number(w[1]).ok_or_else(bad)?.min(0.0);
                    seen_preamp = true;
                }
                ("design", 2) if !seen_design => {
                    p.design = match w[1] {
                        "cookbook" => crate::Design::Cookbook,
                        "matched" => crate::Design::Matched,
                        _ => return Err(bad()),
                    };
                    seen_design = true;
                }
                ("pre" | "main" | "side", 5) => {
                    let kind = match w[1] {
                        "PK" => Kind::Peak,
                        "LS" => Kind::LowShelf,
                        "HS" => Kind::HighShelf,
                        "HP" => Kind::HighPass,
                        "LP" => Kind::LowPass,
                        _ => return Err(bad()),
                    };
                    let (freq, gain_db, q) = (number(w[2]).ok_or_else(bad)?, number(w[3]).ok_or_else(bad)?, number(w[4]).ok_or_else(bad)?);
                    if freq <= 0.0 || q <= 0.0 {
                        return Err(bad());
                    }
                    let list = match w[0] {
                        "pre" => &mut p.pre,
                        "main" => &mut p.main,
                        _ => &mut p.side,
                    };
                    if list.len() >= MAX_STAGES {
                        return Err(ParseError::TooManyStages);
                    }
                    list.push(Stage { kind, freq, gain_db, q });
                }
                _ => return Err(bad()),
            }
        }
        Ok(p)
    }
}

/// `-?digits[.digits]` and nothing else: no `+`, no exponent, no `inf` or `nan`, no `.5`, whatever Rust's own parser
/// would let through. Finite or refused (a 400-digit number reads as infinity).
fn number(s: &str) -> Option<f64> {
    let b = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = b.split_once('.').map_or((b, None), |(i, f)| (i, Some(f)));
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit());
    if !digits(int) || frac.is_some_and(|f| !digits(f)) {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Design;

    fn st(kind: Kind, freq: f64, gain_db: f64, q: f64) -> Stage {
        Stage { kind, freq, gain_db, q }
    }

    fn sample() -> Program {
        Program {
            mode: Mode::Delta,
            preamp_db: -7.25,
            design: Design::Matched,
            pre: vec![st(Kind::Peak, 60.0, 4.0, 1.2)],
            main: vec![st(Kind::HighPass, 35.0, 0.0, 0.7), st(Kind::LowShelf, 75.0, 6.0, 0.71), st(Kind::HighShelf, 7000.5, -3.3, 0.9), st(Kind::LowPass, 18000.0, 0.0, 1.0)],
            side: vec![st(Kind::Peak, 450.0, 6.0, 0.8)],
        }
    }

    fn line_err(text: &str, no: usize) {
        match Program::parse(text) {
            Err(ParseError::Line(n, _)) => assert_eq!(n, no, "{text:?}"),
            other => panic!("{text:?} gave {other:?}"),
        }
    }

    #[test]
    fn round_trip_is_exact() {
        let p = sample();
        assert_eq!(Program::parse(&p.to_text()), Ok(p));
        let q = Program { mode: Mode::Normal, preamp_db: -0.1 + -0.2, ..sample() };
        assert_eq!(Program::parse(&q.to_text()), Ok(q), "an awkward float survives");
        assert_eq!(Program::parse(&Program::flat().to_text()), Ok(Program::flat()));
    }

    #[test]
    fn text_has_crlf_and_the_documented_shape() {
        let t = sample().to_text();
        assert!(t.starts_with("rustyeq-engine 1\r\nmode delta\r\npreamp -7.25\r\ndesign matched\r\npre PK 60 4 1.2\r\nmain HP 35 0 0.7\r\n"));
        assert!(t.ends_with("side PK 450 6 0.8\r\n"));
        assert_eq!(t.matches('\n').count(), t.matches("\r\n").count());
    }

    #[test]
    fn the_example_of_the_contract_parses() {
        let t = "rustyeq-engine 1\nmode normal\npreamp -7.25\ndesign cookbook\npre PK 60 4 1.2\nmain HP 35 0 0.7071\nmain LS 75 6 0.71\nside PK 450 6 0.8\n";
        let p = Program::parse(t).unwrap();
        assert_eq!((p.pre.len(), p.main.len(), p.side.len()), (1, 2, 1));
        assert_eq!(p.preamp_db, -7.25);
    }

    #[test]
    fn missing_keys_mean_normal_zero_cookbook() {
        let p = Program::parse("rustyeq-engine 1\n").unwrap();
        assert_eq!((p.mode, p.preamp_db, p.design), (Mode::Normal, 0.0, Design::Cookbook));
    }

    #[test]
    fn comments_blanks_and_both_line_ends() {
        let p = Program::parse("rustyeq-engine 1\r\n\r\n# a note\r\n  \r\nmode bypass\r\nmain PK 1000 3 1").unwrap();
        assert_eq!((p.mode, p.main.len()), (Mode::Bypass, 1));
    }

    #[test]
    fn a_positive_preamp_is_clamped_to_zero() {
        assert_eq!(Program::parse("rustyeq-engine 1\npreamp 3.5\n").unwrap().preamp_db, 0.0);
    }

    #[test]
    fn header_errors() {
        for t in ["", "\n", "rustyeq-engine 2\n", "rustyeq-engine 1 \n", "RustyEQ-engine 1\n", "mode normal\n", "\nrustyeq-engine 1\n", "\u{feff}rustyeq-engine 1\n"] {
            assert_eq!(Program::parse(t), Err(ParseError::Header), "{t:?}");
        }
    }

    #[test]
    fn unknown_and_malformed_lines_are_errors_with_their_number() {
        line_err("rustyeq-engine 1\nvolume 3\n", 2);
        line_err("rustyeq-engine 1\n\n# x\nmode loud\n", 4);
        line_err("rustyeq-engine 1\nmode\n", 2);
        line_err("rustyeq-engine 1\nmode normal extra\n", 2);
        line_err("rustyeq-engine 1\ndesign vicanek\n", 2);
        line_err("rustyeq-engine 1\npreamp\n", 2);
        line_err("rustyeq-engine 1\nMODE normal\n", 2);
        line_err("rustyeq-engine 1\nmain PK 1000 3\n", 2);
        line_err("rustyeq-engine 1\nmain PK 1000 3 1 9\n", 2);
        line_err("rustyeq-engine 1\nmain XX 1000 3 1\n", 2);
        line_err("rustyeq-engine 1\nmain pk 1000 3 1\n", 2);
        line_err("rustyeq-engine 1\nmid PK 1000 3 1\n", 2);
    }

    #[test]
    fn a_key_at_most_once() {
        line_err("rustyeq-engine 1\nmode normal\nmode bypass\n", 3);
        line_err("rustyeq-engine 1\npreamp -1\npreamp -2\n", 3);
        line_err("rustyeq-engine 1\ndesign cookbook\ndesign matched\n", 3);
    }

    #[test]
    fn numbers_are_plain_decimals() {
        for bad in ["1e3", "1E3", "+5", "inf", "-inf", "nan", "NaN", ".5", "5.", "1,5", "--1", "0x10", "1.2.3", "", "-", "1_000", "١٢"] {
            line_err(&format!("rustyeq-engine 1\npreamp {bad}\n"), 2);
            line_err(&format!("rustyeq-engine 1\nmain PK {bad} 3 1\n"), 2);
            line_err(&format!("rustyeq-engine 1\nmain PK 1000 {bad} 1\n"), 2);
            line_err(&format!("rustyeq-engine 1\nmain PK 1000 3 {bad}\n"), 2);
        }
        let huge = "9".repeat(400);
        line_err(&format!("rustyeq-engine 1\nmain PK {huge} 3 1\n"), 2);
        assert!(Program::parse("rustyeq-engine 1\nmain PK 1000 -3.5 0.7\npreamp -0\n").is_ok());
    }

    #[test]
    fn frequency_and_q_must_be_above_zero() {
        for (f, q) in [("0", "1"), ("-5", "1"), ("1000", "0"), ("1000", "-1")] {
            line_err(&format!("rustyeq-engine 1\nmain PK {f} 3 {q}\n"), 2);
        }
    }

    #[test]
    fn at_most_64_stages_per_list() {
        let list = |key: &str, n: usize| (0..n).map(|_| format!("{key} PK 1000 1 1\n")).collect::<String>();
        for key in ["pre", "main", "side"] {
            assert!(Program::parse(&format!("rustyeq-engine 1\n{}", list(key, 64))).is_ok(), "{key}");
            assert_eq!(Program::parse(&format!("rustyeq-engine 1\n{}", list(key, 65))), Err(ParseError::TooManyStages), "{key}");
        }
        // 64 in each of three lists is fine: the limit is per list
        let all = format!("rustyeq-engine 1\n{}{}{}", list("pre", 64), list("main", 64), list("side", 64));
        assert!(Program::parse(&all).is_ok());
    }

    #[test]
    fn errors_display() {
        assert!(ParseError::Header.to_string().contains("rustyeq-engine 1"));
        assert!(ParseError::Line(3, "x".into()).to_string().contains("line 3"));
        assert!(ParseError::TooManyStages.to_string().contains("64"));
    }
}
