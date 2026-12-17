//! Second-order filters as Equalizer APO applies them, and how much each raises or lowers a frequency.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    LowShelf,
    HighShelf,
    Peak,
    HighPass,
    LowPass,
}

impl Kind {
    /// A pass filter cuts everything beyond its corner and has no gain to set, only how sharp its knee is (Q).
    pub fn is_pass(self) -> bool {
        matches!(self, Kind::HighPass | Kind::LowPass)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub b: [f64; 3],
    pub a: [f64; 3],
}

impl Biquad {
    /// The audio-EQ-cookbook filter of this kind. `f0` is a shelf's midpoint, a peak's centre, a high-pass's corner.
    /// `gain_db` is ignored by the two passes.
    pub fn new(kind: Kind, fs: f64, f0: f64, gain_db: f64, q: f64) -> Biquad {
        let a = 10f64.powf(gain_db / 40.0);
        let w = std::f64::consts::TAU * f0 / fs;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        let s = 2.0 * a.sqrt() * al;
        match kind {
            Kind::Peak => Biquad { b: [1.0 + al * a, -2.0 * c, 1.0 - al * a], a: [1.0 + al / a, -2.0 * c, 1.0 - al / a] },
            Kind::LowShelf => Biquad {
                b: [a * ((a + 1.0) - (a - 1.0) * c + s), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - s)],
                a: [(a + 1.0) + (a - 1.0) * c + s, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - s],
            },
            Kind::HighShelf => Biquad {
                b: [a * ((a + 1.0) + (a - 1.0) * c + s), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - s)],
                a: [(a + 1.0) - (a - 1.0) * c + s, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - s],
            },
            Kind::HighPass => Biquad { b: [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], a: [1.0 + al, -2.0 * c, 1.0 - al] },
            Kind::LowPass => Biquad { b: [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], a: [1.0 + al, -2.0 * c, 1.0 - al] },
        }
    }

    /// How many dB a steady tone of `f` Hz comes out louder (or, negative, quieter).
    pub fn gain_db(&self, f: f64, fs: f64) -> f64 {
        let w = std::f64::consts::TAU * f / fs;
        let mag = |k: &[f64; 3]| {
            let re = k[0] + k[1] * w.cos() + k[2] * (2.0 * w).cos();
            let im = k[1] * w.sin() + k[2] * (2.0 * w).sin();
            re.hypot(im)
        };
        20.0 * (mag(&self.b) / mag(&self.a)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Measured through Equalizer APO 1.4.2 at 48 kHz on the owner's machine (2026-12-04). These numbers are the authority.
    fn chain_db(f: f64) -> f64 {
        let fs = 48000.0;
        [
            Biquad::new(Kind::HighPass, fs, 35.0, 0.0, 0.7071),
            Biquad::new(Kind::LowShelf, fs, 75.0, 6.0, 0.71),
            Biquad::new(Kind::Peak, fs, 60.0, 4.0, 1.2),
            Biquad::new(Kind::Peak, fs, 60.0, -4.0, 10.0),
            Biquad::new(Kind::Peak, fs, 70.0, -4.0, 10.0),
        ]
        .iter()
        .map(|b| b.gain_db(f, fs))
        .sum()
    }

    #[test]
    fn matches_equalizer_apo_on_the_owners_tone() {
        for (f, db) in [(40.0, 5.4), (50.0, 7.0), (55.0, 6.6), (65.0, 4.9), (80.0, 4.5), (100.0, 2.8), (150.0, 0.9), (1000.0, 0.0)] {
            assert!((chain_db(f) - db).abs() < 0.25, "{f} Hz: {} vs {db}", chain_db(f));
        }
    }

    #[test]
    fn matches_equalizer_apo_on_the_side_filters() {
        let fs = 48000.0;
        let side = |f: f64| Biquad::new(Kind::Peak, fs, 450.0, 6.0, 0.8).gain_db(f, fs) + Biquad::new(Kind::HighShelf, fs, 7000.0, 5.0, 0.71).gain_db(f, fs);
        for (f, db) in [(150.0, 1.1), (450.0, 6.0), (800.0, 3.1), (1500.0, 0.9), (2500.0, 0.4), (4000.0, 0.5), (8000.0, 3.3), (12000.0, 4.7)] {
            assert!((side(f) - db).abs() < 0.25, "{f} Hz: {} vs {db}", side(f));
        }
    }

    #[test]
    fn zero_gain_is_flat() {
        for k in [Kind::LowShelf, Kind::HighShelf, Kind::Peak] {
            assert!(Biquad::new(k, 48000.0, 1000.0, 0.0, 1.0).gain_db(333.0, 48000.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_low_pass_is_3_db_down_at_its_corner() {
        let lp = Biquad::new(Kind::LowPass, 48000.0, 1000.0, 0.0, 0.7071);
        assert!((lp.gain_db(1000.0, 48000.0) + 3.01).abs() < 0.05, "{}", lp.gain_db(1000.0, 48000.0));
        assert!(lp.gain_db(4000.0, 48000.0) < -23.0, "two octaves above it is 24 dB down");
        assert!(lp.gain_db(100.0, 48000.0) > -0.1, "and well below it nothing happens");
    }

    #[test]
    fn q_lifts_a_pass_filter_at_its_corner() {
        for kind in [Kind::HighPass, Kind::LowPass] {
            let f = Biquad::new(kind, 48000.0, 1000.0, 0.0, 2.0);
            assert!((f.gain_db(1000.0, 48000.0) - 6.02).abs() < 0.1, "{kind:?}: Q 2 is 6 dB up at the corner, got {}", f.gain_db(1000.0, 48000.0));
        }
        assert!(Kind::HighPass.is_pass() && Kind::LowPass.is_pass() && !Kind::Peak.is_pass() && !Kind::LowShelf.is_pass());
    }
}
