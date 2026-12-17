//! The filters a tone comes to, and the loudness it has to give up for them.

use crate::filter::{Biquad, Kind};
use crate::speaker::Speaker;
use crate::tone::Tone;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    pub kind: Kind,
    pub freq: f64,
    pub gain_db: f64,
    pub q: f64,
}

/// `main` is applied to both channels; `side` only to what differs between left and right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chain {
    /// What the output device needs before any tone: a headphone's correction. Applied to both channels, like `main`,
    /// but not part of the tone's own curve.
    pub pre: Vec<Stage>,
    pub main: Vec<Stage>,
    pub side: Vec<Stage>,
}

/// The loudness kept in hand above the computed peak, for what phase does to the peaks of real music.
pub const MARGIN_DB: f64 = 0.5;
const GRID: usize = 1200;
const GRID_FROM_HZ: f64 = 5.0;
const GRID_TO_HZ: f64 = 20000.0;

impl Tone {
    /// The filters this tone comes to. The protection filter needs a speaker to know where to sit.
    pub fn chain(&self, sp: Option<&Speaker>) -> Chain {
        self.chain_with(sp, &[])
    }

    /// The tone's filters over a correction for the output device. A tone that is switched off applies nothing at all.
    pub fn chain_with(&self, sp: Option<&Speaker>, correction: &[crate::tone::Band]) -> Chain {
        if !self.enabled {
            return Chain::default();
        }
        let pre = correction.iter().map(|b| Stage { kind: b.kind, freq: b.freq as f64, gain_db: b.gain_db as f64, q: b.q as f64 }).collect();
        let mut main = Vec::new();
        if let (true, Some(sp)) = (self.protection, sp) {
            main.push(Stage { kind: Kind::HighPass, freq: sp.protection_hz() as f64, gain_db: 0.0, q: 0.7071 });
        }
        main.extend(self.bands.iter().filter(|b| b.gain_db.abs() >= 0.05 || b.kind.is_pass()).map(|b| Stage {
            kind: b.kind,
            freq: b.freq as f64,
            gain_db: b.gain_db as f64,
            q: b.q as f64,
        }));
        let w = self.width as f64;
        let side = if w < 0.004 {
            Vec::new()
        } else {
            vec![
                Stage { kind: Kind::Peak, freq: 450.0, gain_db: 6.0 * w, q: 0.8 },
                Stage { kind: Kind::HighShelf, freq: 7000.0, gain_db: 5.0 * w, q: 0.71 },
            ]
        };
        Chain { pre, main, side }
    }
}

/// A chain's filters at one sample rate, built once so that asking about many frequencies is cheap (a curve is hundreds).
pub struct Response {
    pre: Vec<Biquad>,
    main: Vec<Biquad>,
    side: Vec<Biquad>,
    fs: f64,
}

impl Response {
    /// What both channels get at `f`.
    pub fn gain_db(&self, f: f64) -> f64 {
        self.main.iter().map(|b| b.gain_db(f, self.fs)).sum()
    }

    /// What is added, on top of `gain_db`, to the part of the sound that differs between left and right.
    pub fn side_gain_db(&self, f: f64) -> f64 {
        self.side.iter().map(|b| b.gain_db(f, self.fs)).sum()
    }

    /// What the output device's correction does at `f`, under the tone.
    pub fn pre_gain_db(&self, f: f64) -> f64 {
        self.pre.iter().map(|b| b.gain_db(f, self.fs)).sum()
    }
}

impl Chain {
    pub fn response(&self, fs: f64) -> Response {
        let build = |stages: &[Stage]| stages.iter().map(|s| Biquad::new(s.kind, fs, s.freq, s.gain_db, s.q)).collect();
        Response { pre: build(&self.pre), main: build(&self.main), side: build(&self.side), fs }
    }

    /// What both channels get at `f`.
    pub fn gain_db(&self, f: f64, fs: f64) -> f64 {
        self.response(fs).gain_db(f)
    }

    /// What is added, on top of `gain_db`, to the part of the sound that differs between left and right.
    pub fn side_gain_db(&self, f: f64, fs: f64) -> f64 {
        self.response(fs).side_gain_db(f)
    }

    /// The most any tone can come out louder: the worst case is left and right in opposite phase, which gets both gains.
    pub fn peak_db(&self, fs: f64) -> f64 {
        let (nyquist, r) = (fs / 2.0, self.response(fs));
        (0..GRID)
            .map(|i| GRID_FROM_HZ * (GRID_TO_HZ / GRID_FROM_HZ).powf(i as f64 / (GRID - 1) as f64))
            .filter(|f| *f < nyquist)
            .map(|f| r.pre_gain_db(f) + r.gain_db(f) + r.side_gain_db(f).max(0.0))
            .fold(0.0, f64::max)
    }

    /// The preamp that keeps a full-scale tone from clipping at 44.1 kHz, 48 kHz and the device's own rate,
    /// rounded down to a tenth of a dB. A chain that raises nothing needs none.
    pub fn preamp_db(&self, device_rate: Option<f64>) -> f64 {
        let peak = [Some(44100.0), Some(48000.0), device_rate].into_iter().flatten().map(|fs| self.peak_db(fs)).fold(0.0, f64::max);
        if peak < 0.05 {
            return 0.0;
        }
        -((peak + MARGIN_DB) * 10.0).ceil() / 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker::builtin;
    use crate::tone::Role;

    #[test]
    fn the_owners_preamp() {
        let sp = builtin().remove(0);
        let c = Tone::owners().chain(Some(&sp));
        assert!((c.peak_db(48000.0) - 7.1).abs() < 0.35, "{}", c.peak_db(48000.0));
        let p = c.preamp_db(Some(48000.0));
        assert!((-7.95..=-7.4).contains(&p), "{p}");
    }

    #[test]
    fn a_flat_tone_needs_no_preamp() {
        assert_eq!(Tone::for_speaker(None).chain(None).preamp_db(None), 0.0);
    }

    #[test]
    fn disabled_is_an_empty_chain() {
        let mut t = Tone::owners();
        t.enabled = false;
        let c = t.chain(None);
        assert!(c.main.is_empty() && c.side.is_empty());
    }

    #[test]
    fn the_preamp_covers_every_rate() {
        let mut t = Tone::owners();
        t.band_mut(Role::Treble).gain_db = 12.0;
        let c = t.chain(None);
        let p = c.preamp_db(Some(96000.0));
        for fs in [44100.0, 48000.0, 96000.0] {
            assert!(c.peak_db(fs) + p <= -0.49, "{fs}");
        }
    }

    #[test]
    fn everything_at_maximum_still_gives_a_number() {
        let mut t = Tone::owners();
        for b in &mut t.bands {
            b.gain_db = 15.0;
        }
        t.width = 1.5;
        t.clamp();
        let p = t.chain(None).preamp_db(None);
        assert!(p.is_finite() && p < -20.0, "{p}");
    }

    #[test]
    fn the_protection_filter_comes_first_and_only_with_a_speaker() {
        let sp = builtin().remove(0);
        let t = Tone::owners();
        assert_eq!(t.chain(Some(&sp)).main[0], Stage { kind: Kind::HighPass, freq: 35.0, gain_db: 0.0, q: 0.7071 });
        assert!(t.chain(None).main.iter().all(|s| s.kind != Kind::HighPass));
    }

    #[test]
    fn a_band_at_zero_is_left_out() {
        let sp = builtin().remove(0);
        assert_eq!(Tone::owners().chain(Some(&sp)).main.len(), 5); // high-pass, shelf, peak, two cuts; the treble band at 0 dB is not there
    }
}

#[cfg(test)]
mod correction_tests {
    use super::*;
    use crate::tone::Band;

    fn shelf() -> Vec<Band> {
        vec![Band { kind: Kind::LowShelf, freq: 105.0, gain_db: 6.4, q: 0.7, role: None }]
    }

    #[test]
    fn a_correction_is_under_the_tone_and_the_preamp_covers_both() {
        let flat = Tone::for_speaker(None).chain(None);
        assert_eq!(flat.preamp_db(Some(48000.0)), 0.0);
        let corrected = Tone::for_speaker(None).chain_with(None, &shelf());
        assert_eq!(corrected.pre.len(), 1);
        assert!((corrected.preamp_db(Some(48000.0)) + 6.9).abs() < 0.15, "6.4 dB of shelf and the margin: {}", corrected.preamp_db(Some(48000.0)));
        let r = corrected.response(48000.0);
        assert!(r.gain_db(30.0).abs() < 1e-6, "the tone's own curve does not show the correction");
        assert!((r.pre_gain_db(30.0) - 6.4).abs() < 0.3);
        assert!(flat.response(48000.0).pre_gain_db(30.0).abs() < 1e-9);
    }

    #[test]
    fn a_tone_switched_off_takes_its_correction_with_it() {
        let mut tone = Tone::for_speaker(None);
        tone.enabled = false;
        assert_eq!(tone.chain_with(None, &shelf()), Chain::default(), "off is off: nothing is applied at all");
    }
}
