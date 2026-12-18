//! The per-device status file the engine DLL writes (`layout::status_dir()\{endpoint-guid}.txt`) and the app reads. The
//! format is in docs/ENGINE.md; the parser lives here so both sides agree on it.

use std::fmt;

pub const HEADER: &str = "rustyeq-engine-status 1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainState {
    None,
    /// The device's own effect was set to run first but could not be loaded.
    Failed,
    Clsid(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToneState {
    /// Applied; the length in bytes of the `tone.txt` it came from.
    Ok(u64),
    /// Refused; the offending line (the engine keeps the tone it had).
    Error(String),
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusFile {
    pub version: String,
    pub state: State,
    pub rate: u32,
    pub channels: u32,
    pub chain: ChainState,
    pub tone: ToneState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "status file: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

fn bad<T>(msg: impl Into<String>) -> Result<T, ParseError> {
    Err(ParseError(msg.into()))
}

/// Unknown keys are skipped (a newer engine may add some); every known key is needed, and a repeat is an error.
pub fn parse(text: &str) -> Result<StatusFile, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some(HEADER) {
        return bad(format!("first line is not `{HEADER}`"));
    }
    let (mut version, mut state, mut rate, mut channels, mut chain, mut tone) = (None, None, None, None, None, None);
    for line in lines {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        macro_rules! once {
            ($slot:ident, $val:expr) => {{
                if $slot.is_some() {
                    return bad(format!("`{key}` appears twice"));
                }
                $slot = Some($val);
            }};
        }
        match key {
            "version" => once!(version, rest.to_string()),
            "state" => once!(
                state,
                match rest {
                    "running" => State::Running,
                    "stopped" => State::Stopped,
                    _ => return bad(format!("state `{rest}`")),
                }
            ),
            "rate" => once!(rate, rest.parse::<u32>().or_else(|_| bad(format!("rate `{rest}`")))?),
            "channels" => once!(channels, rest.parse::<u32>().or_else(|_| bad(format!("channels `{rest}`")))?),
            "chain" => once!(
                chain,
                match rest {
                    "none" => ChainState::None,
                    "failed" => ChainState::Failed,
                    c if c.starts_with('{') && c.ends_with('}') => ChainState::Clsid(c.to_string()),
                    _ => return bad(format!("chain `{rest}`")),
                }
            ),
            "tone" => once!(tone, parse_tone(rest)?),
            _ => {}
        }
    }
    let need = |name: &str| ParseError(format!("`{name}` is missing"));
    Ok(StatusFile {
        version: version.ok_or_else(|| need("version"))?,
        state: state.ok_or_else(|| need("state"))?,
        rate: rate.ok_or_else(|| need("rate"))?,
        channels: channels.ok_or_else(|| need("channels"))?,
        chain: chain.ok_or_else(|| need("chain"))?,
        tone: tone.ok_or_else(|| need("tone"))?,
    })
}

fn parse_tone(rest: &str) -> Result<ToneState, ParseError> {
    if rest == "missing" {
        return Ok(ToneState::Missing);
    }
    if let Some(len) = rest.strip_prefix("ok ") {
        return len.trim().parse().map(ToneState::Ok).or_else(|_| bad(format!("tone length `{len}`")));
    }
    // The error is the rest of the line as it is, spaces and all.
    if let Some(line) = rest.strip_prefix("error") {
        return Ok(ToneState::Error(line.trim_start().to_string()));
    }
    bad(format!("tone `{rest}`"))
}

/// LF line ends, as the engine writes them. A line break inside a tone error would break the format, so it is flattened.
pub fn to_text(s: &StatusFile) -> String {
    let chain = match &s.chain {
        ChainState::None => "none".to_string(),
        ChainState::Failed => "failed".to_string(),
        ChainState::Clsid(c) => c.clone(),
    };
    let tone = match &s.tone {
        ToneState::Ok(n) => format!("ok {n}"),
        ToneState::Error(l) => format!("error {}", l.replace(['\r', '\n'], " ")),
        ToneState::Missing => "missing".to_string(),
    };
    let state = match s.state {
        State::Running => "running",
        State::Stopped => "stopped",
    };
    format!(
        "{HEADER}\nversion {}\nstate {state}\nrate {}\nchannels {}\nchain {chain}\ntone {tone}\n",
        s.version, s.rate, s.channels
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(tone: ToneState, chain: ChainState) -> StatusFile {
        StatusFile { version: "0.3.0".into(), state: State::Running, rate: 48000, channels: 2, chain, tone }
    }

    #[test]
    fn round_trips() {
        for tone in [ToneState::Ok(1234), ToneState::Error("main PK 0 1 1".into()), ToneState::Missing] {
            for chain in [ChainState::None, ChainState::Failed, ChainState::Clsid("{62DC1A93-AE24-464C-A43E-452F824C4250}".into())] {
                let s = sample(tone.clone(), chain);
                assert_eq!(parse(&to_text(&s)).unwrap(), s);
            }
        }
        let mut s = sample(ToneState::Missing, ChainState::None);
        s.state = State::Stopped;
        assert_eq!(parse(&to_text(&s)).unwrap(), s);
    }

    #[test]
    fn parses_the_documented_example_with_crlf() {
        let t = "rustyeq-engine-status 1\r\nversion 0.3.0\r\nstate running\r\nrate 48000\r\nchannels 2\r\nchain none\r\ntone ok 213\r\n";
        let s = parse(t).unwrap();
        assert_eq!((s.rate, s.channels, s.tone), (48000, 2, ToneState::Ok(213)));
    }

    #[test]
    fn skips_unknown_keys_and_comments() {
        let t = "rustyeq-engine-status 1\n# hi\nfuture 1\nversion 1\nstate stopped\nrate 44100\nchannels 6\nchain failed\ntone missing\n";
        assert_eq!(parse(t).unwrap().channels, 6);
    }

    #[test]
    fn refuses_bad_files() {
        let ok = to_text(&sample(ToneState::Missing, ChainState::None));
        assert!(parse("").is_err());
        assert!(parse("rustyeq-engine-status 2\n").is_err());
        assert!(parse(&ok.replace("state running\n", "")).is_err());
        assert!(parse(&ok.replace("rate 48000", "rate fast")).is_err());
        assert!(parse(&ok.replace("state running", "state sleeping")).is_err());
        assert!(parse(&ok.replace("tone missing", "tone ok many")).is_err());
        assert!(parse(&ok.replace("chain none", "chain maybe")).is_err());
        assert!(parse(&format!("{ok}rate 1\n")).is_err());
    }

    #[test]
    fn a_tone_error_keeps_its_spaces_and_loses_line_breaks() {
        let s = sample(ToneState::Error("a  b\nc".into()), ChainState::None);
        let back = parse(&to_text(&s)).unwrap();
        assert_eq!(back.tone, ToneState::Error("a  b c".into()));
    }
}
