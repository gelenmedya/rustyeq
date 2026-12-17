//! A tone: the bands the user set, how wide, and for which speaker.

use serde::{Deserialize, Serialize};

use crate::filter::Kind;
use crate::speaker::Speaker;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Role {
    Bass,
    Treble,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub kind: Kind,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    /// The band a knob turns. Every other band is a point the user (or a room test) added.
    pub role: Option<Role>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    pub bands: Vec<Band>,
    /// 0 is off, 1 is the owner's pick, 1.5 the most.
    pub width: f32,
    pub protection: bool,
    pub speaker: Option<String>,
    pub enabled: bool,
}

pub const KNOB_DB: f32 = 12.0;
pub const POINT_DB: f32 = 15.0;
pub const Q_MIN: f32 = 0.3;
pub const Q_MAX: f32 = 12.0;
pub const WIDTH_MAX: f32 = 1.5;
pub const SHELF_Q: f32 = 0.71;
pub const TREBLE_HZ: f32 = 8000.0;
pub const BASS_HZ_UNKNOWN: f32 = 80.0;

impl Band {
    fn knob(role: Role, freq: f32) -> Band {
        let kind = if role == Role::Bass { Kind::LowShelf } else { Kind::HighShelf };
        Band { kind, freq, gain_db: 0.0, q: SHELF_Q, role: Some(role) }
    }
}

impl Tone {
    /// A flat tone whose Bas shelf and protection filter suit the speaker, when there is one.
    pub fn for_speaker(sp: Option<&Speaker>) -> Tone {
        let bass_hz = sp.map_or(BASS_HZ_UNKNOWN, Speaker::bass_centre_hz);
        Tone {
            bands: vec![Band::knob(Role::Bass, bass_hz), Band::knob(Role::Treble, TREBLE_HZ)],
            width: 0.0,
            protection: sp.is_some(),
            speaker: sp.map(|s| s.id.clone()),
            enabled: true,
        }
    }

    /// The band a knob turns. A tone that lost it (a hand-edited file) gets it back, flat.
    pub fn band_mut(&mut self, role: Role) -> &mut Band {
        let i = match self.bands.iter().position(|b| b.role == Some(role)) {
            Some(i) => i,
            None => {
                self.bands.push(Band::knob(role, if role == Role::Bass { BASS_HZ_UNKNOWN } else { TREBLE_HZ }));
                self.bands.len() - 1
            }
        };
        &mut self.bands[i]
    }

    pub fn band(&self, role: Role) -> Option<&Band> {
        self.bands.iter().find(|b| b.role == Some(role))
    }

    /// Brings every value back inside what the app allows; a file from elsewhere may hold anything.
    pub fn clamp(&mut self) {
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        for b in &mut self.bands {
            let most = if b.role.is_some() { KNOB_DB } else { POINT_DB };
            b.gain_db = if b.kind.is_pass() { 0.0 } else { finite(b.gain_db, 0.0).clamp(-most, most) };
            b.q = finite(b.q, SHELF_Q).clamp(Q_MIN, Q_MAX);
            b.freq = finite(b.freq, 1000.0).clamp(20.0, 20000.0);
        }
        self.width = finite(self.width, 0.0).clamp(0.0, WIDTH_MAX);
    }

    /// The tone the author settled on by ear on a pair of JBL 305P MkII: a bass shelf, a lift at 60 Hz, two narrow cuts
    /// where his room booms, and the width at 1.
    pub fn owners() -> Tone {
        let point = |freq, gain_db, q| Band { kind: Kind::Peak, freq, gain_db, q, role: None };
        Tone {
            bands: vec![
                Band { gain_db: 6.0, ..Band::knob(Role::Bass, 75.0) },
                point(60.0, 4.0, 1.2),
                point(60.0, -4.0, 10.0),
                point(70.0, -4.0, 10.0),
                Band::knob(Role::Treble, TREBLE_HZ),
            ],
            width: 1.0,
            protection: true,
            speaker: Some("jbl-305p-mkii".into()),
            enabled: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_tone_is_what_the_spec_records() {
        let t = Tone::owners();
        let b = |i: usize| (t.bands[i].kind, t.bands[i].freq, t.bands[i].gain_db, t.bands[i].q);
        assert_eq!(b(0), (Kind::LowShelf, 75.0, 6.0, 0.71));
        assert_eq!(t.bands[0].role, Some(Role::Bass));
        assert!(t.bands.contains(&Band { kind: Kind::Peak, freq: 60.0, gain_db: 4.0, q: 1.2, role: None }));
        assert_eq!(t.bands.iter().filter(|b| b.gain_db == -4.0 && b.q == 10.0).map(|b| b.freq).collect::<Vec<_>>(), [60.0, 70.0]);
        assert_eq!((t.width, t.protection), (1.0, true));
    }

    #[test]
    fn clamp_keeps_the_ranges() {
        let mut t = Tone::owners();
        t.band_mut(Role::Bass).gain_db = 40.0;
        t.width = 9.0;
        t.bands[1].q = 99.0;
        t.clamp();
        assert_eq!((t.band_mut(Role::Bass).gain_db, t.width, t.bands[1].q), (12.0, 1.5, 12.0));
    }

    #[test]
    fn a_tone_survives_toml() {
        let t = Tone::owners();
        assert_eq!(toml::from_str::<Tone>(&toml::to_string(&t).unwrap()).unwrap(), t);
    }

    #[test]
    fn a_fresh_tone_is_flat_and_follows_the_speaker() {
        let sp = crate::speaker::builtin().remove(0);
        let (with, without) = (Tone::for_speaker(Some(&sp)), Tone::for_speaker(None));
        assert_eq!((with.bands[0].freq, with.protection, with.width), (75.0, true, 0.0));
        assert_eq!((without.bands[0].freq, without.protection), (80.0, false));
        assert!(with.bands.iter().all(|b| b.gain_db == 0.0));
    }

    #[test]
    fn a_pass_band_has_no_gain_and_is_never_left_out() {
        let mut t = Tone::for_speaker(None);
        t.bands.push(Band { kind: Kind::LowPass, freq: 9000.0, gain_db: 7.0, q: 0.7071, role: None });
        t.bands.push(Band { kind: Kind::HighPass, freq: 50.0, gain_db: -3.0, q: 99.0, role: None });
        t.clamp();
        assert_eq!((t.bands[2].gain_db, t.bands[3].gain_db, t.bands[3].q), (0.0, 0.0, 12.0));
        let chain = t.chain(None);
        assert_eq!(chain.main.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::LowPass, Kind::HighPass], "flat shelves are left out, passes never");
        assert_eq!(toml::from_str::<Tone>(&toml::to_string(&t).unwrap()).unwrap(), t);
    }
}
