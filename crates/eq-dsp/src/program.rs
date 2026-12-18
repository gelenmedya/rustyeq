//! A tone as the engine takes it, and its text form (`tone.txt`). Format: docs/ENGINE.md, "The tone file".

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

#[derive(Debug, PartialEq)]
pub enum ParseError {
    /// The first line is not `rustyeq-engine 1`.
    Header,
    /// A line that is not understood, with its number (1-based) and text.
    Line(usize, String),
    TooManyStages,
}

impl Program {
    /// Sound passes untouched.
    pub fn flat() -> Program {
        todo!()
    }

    /// The text form, CRLF line ends, numbers with a point whatever the locale.
    pub fn to_text(&self) -> String {
        todo!()
    }

    /// Reads the text form. Unknown keys are an error, not ignored: the app and the engine are released together.
    pub fn parse(text: &str) -> Result<Program, ParseError> {
        todo!("{text}")
    }
}
