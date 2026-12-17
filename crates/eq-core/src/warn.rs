//! What the app says, in one line, when a tone asks a speaker for something it cannot give.

use crate::speaker::Speaker;
use crate::tone::{Role, Tone};

#[derive(Clone, Debug, PartialEq)]
pub enum Warning {
    /// A boost aimed below what the speaker plays.
    BelowLimit { limit_hz: f32, boost_db: f32 },
    /// A boost inside a region a published measurement calls out.
    Caution { note: String },
    /// So much bass that the speaker's own limiter will flatten it at volume.
    SpeakerLimiter,
}

/// A band counts as a boost worth a word above this.
const BOOST_DB: f32 = 3.0;
/// Above this much bass the speaker's own limiter starts to matter.
const LIMITER_DB: f32 = 9.0;

/// At most one warning of each kind, in the order they are listed in `Warning`.
pub fn warnings(tone: &Tone, sp: Option<&Speaker>) -> Vec<Warning> {
    let mut out = Vec::new();
    if !tone.enabled {
        return out;
    }
    let boosts = || tone.bands.iter().filter(|b| b.gain_db > BOOST_DB);
    if let Some(sp) = sp {
        let limit = sp.limit_hz();
        if let Some(b) = boosts().filter(|b| b.freq < limit).max_by(|a, b| a.gain_db.total_cmp(&b.gain_db)) {
            out.push(Warning::BelowLimit { limit_hz: limit, boost_db: b.gain_db });
        }
        if let Some(c) = sp.cautions.iter().find(|c| boosts().any(|b| (c.from_hz..=c.to_hz).contains(&b.freq))) {
            out.push(Warning::Caution { note: c.note.clone() });
        }
    }
    if tone.band(Role::Bass).is_some_and(|b| b.gain_db > LIMITER_DB) {
        out.push(Warning::SpeakerLimiter);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Kind;
    use crate::speaker::builtin;
    use crate::tone::Band;

    #[test]
    fn a_boost_below_the_limit_is_called_out() {
        let sp = builtin().remove(0);
        let mut t = Tone::for_speaker(Some(&sp));
        t.bands.push(Band { kind: Kind::Peak, freq: 20.0, gain_db: 10.0, q: 1.0, role: None });
        assert!(warnings(&t, Some(&sp)).iter().any(|w| matches!(w, Warning::BelowLimit { limit_hz, .. } if *limit_hz == 43.0)));
    }

    #[test]
    fn the_resonant_region_is_called_out() {
        let sp = builtin().remove(0);
        let mut t = Tone::for_speaker(Some(&sp));
        t.bands.push(Band { kind: Kind::Peak, freq: 120.0, gain_db: 5.0, q: 1.0, role: None });
        assert!(warnings(&t, Some(&sp)).iter().any(|w| matches!(w, Warning::Caution { .. })));
    }

    #[test]
    fn the_owners_tone_warns_about_nothing() {
        let sp = builtin().remove(0);
        assert!(warnings(&Tone::owners(), Some(&sp)).is_empty());
    }

    #[test]
    fn a_lot_of_bass_meets_the_speakers_own_limiter() {
        let sp = builtin().remove(0);
        let mut t = Tone::owners();
        t.band_mut(Role::Bass).gain_db = 10.0;
        assert_eq!(warnings(&t, Some(&sp)), [Warning::SpeakerLimiter]);
    }

    #[test]
    fn without_a_speaker_only_the_limiter_can_be_said() {
        let mut t = Tone::for_speaker(None);
        t.bands.push(Band { kind: Kind::Peak, freq: 20.0, gain_db: 10.0, q: 1.0, role: None });
        assert!(warnings(&t, None).is_empty());
    }
}
