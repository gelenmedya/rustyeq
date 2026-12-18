//! Filter coefficients for a sample rate. Contract: docs/ENGINE.md, "Filter design".

use crate::program::{Kind, Stage};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Design {
    /// Robert Bristow-Johnson's audio-EQ cookbook, exactly as eq-core's `Biquad::new` and Equalizer APO compute it.
    Cookbook,
    /// Vicanek's matched second-order filters: the same response as the analog prototype up to Nyquist, where the
    /// cookbook's peaks and shelves cramp.
    Matched,
}

/// A normalized biquad: y = b0 x + b1 x1 + b2 x2 - a1 y1 - a2 y2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// Frequencies from here up are treated as beyond Nyquist (ENGINE.md).
const NYQUIST_GUARD: f64 = 0.499;

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// The stage's filter at sample rate `fs`. A frequency at or above Nyquist, or a non-finite number, gives a safe filter
    /// (identity for peaks and shelves, see ENGINE.md) rather than an unstable one.
    pub fn design(stage: &Stage, fs: f64, design: Design) -> Coeffs {
        let Stage { kind, freq, gain_db, q } = *stage;
        let pass = matches!(kind, Kind::HighPass | Kind::LowPass);
        // a pass has no gain to set, so a junk gain there is not a reason to refuse it
        let gain_db = if pass { 0.0 } else { gain_db };
        let sane = fs.is_finite() && fs > 0.0 && freq.is_finite() && freq > 0.0 && gain_db.is_finite() && q.is_finite() && q > 0.0;
        if !sane || freq >= NYQUIST_GUARD * fs {
            return Coeffs::IDENTITY;
        }
        let c = match design {
            Design::Cookbook => Some(cookbook(kind, fs, freq, gain_db, q)),
            Design::Matched => matched(kind, fs, freq, gain_db, q).or_else(|| Some(cookbook(kind, fs, freq, gain_db, q))),
        };
        // an absurd gain (hundreds of dB) overflows the formulas: identity beats NaN in the audio path
        c.filter(|c| [c.b0, c.b1, c.b2, c.a1, c.a2].iter().all(|v| v.is_finite())).unwrap_or(Coeffs::IDENTITY)
    }

    /// The gain in dB at frequency `f`.
    pub fn gain_db(&self, f: f64, fs: f64) -> f64 {
        let w = TAU * f / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        // |b0 + b1 z^-1 + b2 z^-2| with z^-1 = e^-jw, over the same with 1, a1, a2
        let mag = |k0: f64, k1: f64, k2: f64| (k0 + k1 * c1 + k2 * c2).hypot(k1 * s1 + k2 * s2);
        20.0 * (mag(self.b0, self.b1, self.b2) / mag(1.0, self.a1, self.a2)).log10()
    }
}

/// The audio-EQ cookbook, the formulas of `eq-core::filter::Biquad::new`, divided by a0.
fn cookbook(kind: Kind, fs: f64, f0: f64, gain_db: f64, q: f64) -> Coeffs {
    let a = 10f64.powf(gain_db / 40.0);
    let w = TAU * f0 / fs;
    let (c, al) = (w.cos(), w.sin() / (2.0 * q));
    let s = 2.0 * a.sqrt() * al;
    let (b, a): ([f64; 3], [f64; 3]) = match kind {
        Kind::Peak => ([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a]),
        Kind::LowShelf => (
            [a * ((a + 1.0) - (a - 1.0) * c + s), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - s)],
            [(a + 1.0) + (a - 1.0) * c + s, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - s],
        ),
        Kind::HighShelf => (
            [a * ((a + 1.0) + (a - 1.0) * c + s), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - s)],
            [(a + 1.0) - (a - 1.0) * c + s, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - s],
        ),
        Kind::HighPass => ([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
        Kind::LowPass => ([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], [1.0 + al, -2.0 * c, 1.0 - al]),
    };
    Coeffs { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
}

/// Vicanek, "Matched Second Order Digital Filters" (2016). The poles are the analog prototype's, mapped by impulse
/// invariance (eq. 12), so a resonance keeps its width near Nyquist; the zeros are chosen to hit the prototype's
/// magnitude where it matters. Works on |H|^2 in the basis phi = (cos^2(w/2), sin^2(w/2), 4 cos^2 sin^2) of eq. 25-27, where
/// B0 = (b0+b1+b2)^2, B1 = (b0-b1+b2)^2, B2 = -4 b0 b2 are the numerator's values at DC, Nyquist and the third basis
/// function, and the b follow by eq. 29. Returns None when the match is not realizable as a minimum-phase biquad.
///
/// - Peak and shelves (the paper has only the peak, 4.4; the shelves use the same recipe): the prototype's magnitude at
///   DC and at Nyquist fix B0 and B1, its magnitude at the centre fixes B2.
/// - Where the closed form still strays (a wide peak, a shelf or a pass above fs/4: impulse-invariance poles are a
///   compromise there), the pole pair is polished, see `polish`.
/// - Low-pass: the same three points (the paper's 4.1 matches DC and the corner with b2 = 0, but is 3 dB off by 8 kHz at 48
///   kHz; matching Nyquist too is better, and 4.1 stays as the fallback).
/// - High-pass (4.2): a double zero at DC, the prototype's magnitude (Q) at the corner.
fn matched(kind: Kind, fs: f64, f0: f64, gain_db: f64, q: f64) -> Option<Coeffs> {
    let w0 = TAU * f0 / fs;
    let a = 10f64.powf(gain_db / 40.0);
    let sa = a.sqrt();
    // The analog prototype in units of the centre frequency: (n2 s^2 + n1 s + n0) / (d2 s^2 + d1 s + d0), RBJ's analog forms.
    let ([n2, n1, n0], [d2, d1, d0]) = match kind {
        Kind::Peak => ([1.0, a / q, 1.0], [1.0, 1.0 / (a * q), 1.0]),
        // RBJ's shelves: A (A s^2 + m s + 1) / (s^2 + m s + A) for the high one, the mirror image for the low one, m = sqrt(A)/Q.
        // A = 10^(dB/40), so a shelf has gain A^2 at its flat end and A at its midpoint.
        Kind::LowShelf => ([a, sa / q * a, a * a], [a, sa / q, 1.0]),
        Kind::HighShelf => ([a * a, sa / q * a, a], [1.0, sa / q, a]),
        Kind::HighPass => ([1.0, 0.0, 0.0], [1.0, 1.0 / q, 1.0]),
        Kind::LowPass => ([0.0, 0.0, 1.0], [1.0, 1.0 / q, 1.0]),
    };
    // |Ha(j omega)|^2 with omega in units of the centre frequency.
    let mag2 = |om: f64| {
        let o2 = om * om;
        let (nr, ni) = (n0 - n2 * o2, n1 * om);
        let (dr, di) = (d0 - d2 * o2, d1 * om);
        (nr * nr + ni * ni) / (dr * dr + di * di)
    };
    // poles: d2 s^2 + d1 s + d0, natural frequency wp (rad/sample) and damping z, then eq. 12
    let wp = w0 * (d0 / d2).sqrt();
    let z = d1 / (2.0 * (d0 * d2).sqrt());
    let decay = (-z * wp).exp();
    let a1 = if z <= 1.0 { -2.0 * decay * (wp * (1.0 - z * z).sqrt()).cos() } else { -2.0 * decay * (wp * (z * z - 1.0).sqrt()).cosh() };
    let a2 = decay * decay;
    let p1 = (w0 / 2.0).sin().powi(2);
    let (p0, p2) = (1.0 - p1, 4.0 * p1 * (1.0 - p1));

    // the numerator for a given pole pair
    let numerator = |a1: f64, a2: f64| {
        let (aa0, aa1, aa2) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
        let at_centre = aa0 * p0 + aa1 * p1 + aa2 * p2;
        let (b0, b1, b2) = match kind {
            Kind::HighPass => {
                let b0 = (at_centre * mag2(1.0)).sqrt() / (4.0 * p1);
                (b0, -2.0 * b0, b0)
            }
            _ => {
                let bb0 = aa0 * mag2(0.0);
                let bb1 = aa1 * mag2(PI / w0);
                let bb2 = (at_centre * mag2(1.0) - bb0 * p0 - bb1 * p1) / p2;
                match from_squares(bb0, bb1, bb2) {
                    Some(b) => b,
                    // a low-pass whose three-point match is not minimum phase falls back to the paper's 4.1 (b2 = 0)
                    None if kind == Kind::LowPass => {
                        let bb1 = ((at_centre * mag2(1.0) - aa0 * p0) / p1).max(0.0);
                        let b0 = 0.5 * (aa0.sqrt() + bb1.sqrt());
                        (b0, aa0.sqrt() - b0, 0.0)
                    }
                    None => return None,
                }
            }
        };
        [b0, b1, b2].iter().all(|v| v.is_finite()).then_some(Coeffs { b0, b1, b2, a1, a2 })
    };
    let first = numerator(a1, a2)?;
    Some(polish(first, fs, f0, &mag2, &numerator).unwrap_or(first))
}

/// Worst dB distance of `c` from the analog prototype over a grid that is half log-spaced (20 Hz to Nyquist) and half
/// linear: the log half is where the ear is, the linear half is where a wide peak near Nyquist strays. Where the prototype
/// is more than 30 dB down (a pass filter's stop band) a dB of difference means nothing and is left out.
fn stray(c: &Coeffs, fs: f64, f0: f64, mag2: &dyn Fn(f64) -> f64) -> f64 {
    let nyq = 0.5 * fs;
    (0..64)
        .map(|i| if i < 32 { 20.0 * (0.999 * nyq / 20.0).powf(i as f64 / 31.0) } else { nyq * ((i - 32) as f64 + 0.5) / 32.0 })
        .map(|f| (c.gain_db(f, fs), 10.0 * mag2(f / f0).log10()))
        .filter(|&(_, want)| want > -30.0)
        .map(|(got, want)| (got - want).abs())
        .fold(0.0, f64::max)
}

/// Impulse-invariance poles are exact for a narrow resonance and a compromise for a wide one near Nyquist (a +6 dB peak of
/// Q 1 at 16 kHz at 44.1 kHz strays 0.8 dB). When the closed form is further than 0.1 dB from the prototype, nudge the pole
/// radius and angle by a small pattern search (the numerator is re-solved for every trial, so DC, centre and Nyquist stay
/// matched) and keep the best. Bounded work (about 5000 magnitude evaluations), deterministic, run on the control thread.
fn polish(first: Coeffs, fs: f64, f0: f64, mag2: &dyn Fn(f64) -> f64, numerator: &dyn Fn(f64, f64) -> Option<Coeffs>) -> Option<Coeffs> {
    let mut best = stray(&first, fs, f0, mag2);
    if best < 0.1 || first.a2 <= 0.0 {
        return None;
    }
    let r0 = first.a2.sqrt();
    let c0 = -first.a1 / (2.0 * r0);
    if c0.abs() >= 1.0 {
        return None; // real poles: nothing to rotate
    }
    let (mut r, mut th, mut step, mut found) = (r0, c0.acos(), 0.1, None);
    for _ in 0..80 {
        let mut moved = false;
        for (dr, dth) in [(step * r, 0.0), (-step * r, 0.0), (0.0, step * th), (0.0, -step * th)] {
            let (nr, nth) = (r + dr, th + dth);
            if !(nr > 0.0 && nr < 1.0 && nth > 0.0 && nth < PI) {
                continue;
            }
            if let Some(c) = numerator(-2.0 * nr * nth.cos(), nr * nr) {
                let e = stray(&c, fs, f0, mag2);
                if e < best {
                    (best, r, th, found, moved) = (e, nr, nth, Some(c), true);
                }
            }
        }
        if !moved {
            step *= 0.5;
        }
    }
    found
}

/// From the numerator's three squared quantities to b0, b1, b2 (eq. 29), minimum phase.
fn from_squares(bb0: f64, bb1: f64, bb2: f64) -> Option<(f64, f64, f64)> {
    if bb0 < 0.0 || bb1 < 0.0 {
        return None;
    }
    let (r0, r1) = (bb0.sqrt(), bb1.sqrt());
    let w = 0.5 * (r0 + r1);
    let disc = w * w + bb2;
    if disc < 0.0 {
        return None;
    }
    let b0 = 0.5 * (w + disc.sqrt());
    Some((b0, 0.5 * (r0 - r1), -bb2 / (4.0 * b0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(kind: Kind, freq: f64, gain_db: f64, q: f64) -> Stage {
        Stage { kind, freq, gain_db, q }
    }

    fn near(c: &Coeffs, want: [f64; 5], tol: f64) {
        let got = [c.b0, c.b1, c.b2, c.a1, c.a2];
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < tol, "{got:?} vs {want:?}");
        }
    }

    // Reference values: eq-core's Biquad::new formulas (crates/eq-core/src/filter.rs) evaluated in double precision and divided
    // by a0 (a scratch script written from those formulas). eq-dsp cannot depend on eq-core, so they are written down here.
    #[test]
    fn cookbook_equals_eq_core_reference_values() {
        let cases: [(Kind, f64, f64, f64, f64, [f64; 5]); 6] = [
            (Kind::Peak, 48000.0, 1000.0, 6.0, 1.0, [1.043953086990335, -1.8953207239365961, 0.8677222847598566, -1.8953207239365961, 0.9116753717501915]),
            (Kind::Peak, 44100.0, 60.0, -4.0, 10.0, [0.9998015275719261, -1.998851355034682, 0.9991228654482015, -1.998851355034682, 0.9989243930201275]),
            (Kind::LowShelf, 48000.0, 75.0, 6.0, 0.71, [1.0024027786152252, -1.9883314587558054, 0.9860640370206801, -1.9883652176257105, 0.9884330567660001]),
            (Kind::HighShelf, 48000.0, 7000.0, 5.0, 0.71, [1.4918168215440004, -1.3675606866634193, 0.48579894846343674, -0.635537939147914, 0.2455930224919317]),
            (Kind::HighPass, 48000.0, 35.0, 0.0, 0.8, [0.997139522462193, -1.994279044924386, 0.997139522462193, -1.9942685798865094, 0.9942895099622624]),
            (Kind::LowPass, 44100.0, 1000.0, 0.0, 2.0, [0.004892583833893166, 0.009785167667786332, 0.004892583833893166, -1.9118664040428421, 0.9314367393784149]),
        ];
        for (kind, fs, f, db, q, want) in cases {
            near(&Coeffs::design(&st(kind, f, db, q), fs, Design::Cookbook), want, 1e-9);
        }
    }

    #[test]
    fn a_pass_ignores_its_gain() {
        let a = Coeffs::design(&st(Kind::LowPass, 1000.0, 0.0, 1.0), 48000.0, Design::Cookbook);
        let b = Coeffs::design(&st(Kind::LowPass, 1000.0, 9.0, 1.0), 48000.0, Design::Cookbook);
        assert_eq!(a, b);
    }

    #[test]
    fn gain_db_of_identity_is_zero() {
        assert!(Coeffs::IDENTITY.gain_db(1234.0, 48000.0).abs() < 1e-12);
    }

    #[test]
    fn gain_db_at_the_centre_of_a_peak_is_its_gain() {
        for design in [Design::Cookbook, Design::Matched] {
            for db in [-12.0, -3.0, 0.5, 6.0, 12.0] {
                let c = Coeffs::design(&st(Kind::Peak, 1000.0, db, 1.0), 48000.0, design);
                assert!((c.gain_db(1000.0, 48000.0) - db).abs() < 0.01, "{design:?} {db}: {}", c.gain_db(1000.0, 48000.0));
            }
        }
    }

    // The analog prototype's magnitude in dB at f, for a stage whose centre/corner is f0.
    fn analog_db(kind: Kind, f0: f64, db: f64, q: f64, f: f64) -> f64 {
        let a = 10f64.powf(db / 40.0);
        let m = a.sqrt() / q;
        let o = f / f0;
        let ([n2, n1, n0], [d2, d1, d0]) = match kind {
            Kind::Peak => ([1.0, a / q, 1.0], [1.0, 1.0 / (a * q), 1.0]),
            Kind::LowShelf => ([a, m * a, a * a], [a, m, 1.0]),
            Kind::HighShelf => ([a * a, m * a, a], [1.0, m, a]),
            Kind::HighPass => ([1.0, 0.0, 0.0], [1.0, 1.0 / q, 1.0]),
            Kind::LowPass => ([0.0, 0.0, 1.0], [1.0, 1.0 / q, 1.0]),
        };
        let m2 = |c2: f64, c1: f64, c0: f64| ((c0 - c2 * o * o).powi(2) + (c1 * o).powi(2)).sqrt();
        20.0 * (m2(n2, n1, n0) / m2(d2, d1, d0)).log10()
    }

    #[test]
    fn matched_peak_near_nyquist_follows_the_analog_curve() {
        // ENGINE.md: at 44.1 kHz, a +6 dB peak of Q 1 at 16 kHz within 0.5 dB of the analog response
        let (fs, f0) = (44100.0, 16000.0);
        let s = st(Kind::Peak, f0, 6.0, 1.0);
        let m = Coeffs::design(&s, fs, Design::Matched);
        let c = Coeffs::design(&s, fs, Design::Cookbook);
        let (mut worst_m, mut worst_c) = (0.0f64, 0.0f64);
        for i in 1..440 {
            let f = i as f64 * 50.0;
            worst_m = worst_m.max((m.gain_db(f, fs) - analog_db(Kind::Peak, f0, 6.0, 1.0, f)).abs());
            worst_c = worst_c.max((c.gain_db(f, fs) - analog_db(Kind::Peak, f0, 6.0, 1.0, f)).abs());
        }
        assert!(worst_m < 0.5, "matched strays {worst_m} dB");
        assert!(worst_c > 1.0, "the cookbook is expected to cramp here ({worst_c} dB), or the test proves nothing");
        assert!((m.gain_db(f0, fs) - 6.0).abs() < 1e-6, "exact at the centre");
    }

    #[test]
    fn matched_follows_the_analog_curve_for_every_kind() {
        // (kind, f0, dB, Q, fs, tolerance dB): the passes are matched at the corner only, so they get a looser band
        let cases = [
            (Kind::Peak, 1000.0, 6.0, 1.0, 48000.0, 0.3),
            (Kind::Peak, 10000.0, -9.0, 2.0, 48000.0, 0.5),
            (Kind::Peak, 16000.0, 6.0, 1.0, 44100.0, 0.5),
            (Kind::LowShelf, 200.0, 6.0, 0.71, 48000.0, 0.3),
            (Kind::LowShelf, 5000.0, -8.0, 0.71, 44100.0, 0.5),
            (Kind::HighShelf, 7000.0, 5.0, 0.71, 48000.0, 0.5),
            (Kind::HighShelf, 12000.0, 8.0, 1.0, 44100.0, 0.6),
            (Kind::HighPass, 100.0, 0.0, 0.7, 48000.0, 0.3),
            (Kind::HighPass, 8000.0, 0.0, 0.7, 48000.0, 1.5),
            (Kind::LowPass, 1000.0, 0.0, 0.7, 48000.0, 0.3),
            (Kind::LowPass, 8000.0, 0.0, 2.0, 48000.0, 1.5),
        ];
        for (kind, f0, db, q, fs, tol) in cases {
            let c = Coeffs::design(&st(kind, f0, db, q), fs, Design::Matched);
            // far into a pass's stop band the analog curve is at -60 dB and below, where "within a dB" means nothing
            let worst = (1..400).map(|i| i as f64 * fs / 2.0 / 400.0).filter(|&f| analog_db(kind, f0, db, q, f) > -30.0).map(|f| (c.gain_db(f, fs) - analog_db(kind, f0, db, q, f)).abs()).fold(0.0, f64::max);
            assert!(worst < tol, "{kind:?} {f0} Hz {db} dB Q {q} at {fs}: strays {worst} dB (limit {tol})");
        }
    }

    #[test]
    fn matched_agrees_with_the_cookbook_low_in_the_band() {
        // up to fs/8 the two agree within 0.1 dB where the response is above -6 dB (further down the cookbook's own
        // warping of a steep skirt is what differs)
        let fs = 48000.0;
        for (kind, f0, db, q, tol) in [
            (Kind::Peak, 100.0, 6.0, 1.0, 0.1),
            (Kind::Peak, 1000.0, -6.0, 1.0, 0.1),
            (Kind::LowShelf, 100.0, 6.0, 0.71, 0.1),
            (Kind::HighShelf, 1000.0, 5.0, 0.71, 0.1),
            (Kind::HighPass, 60.0, 0.0, 0.7, 0.1),
            (Kind::LowPass, 1500.0, 0.0, 0.7, 0.1),
        ] {
            let s = st(kind, f0, db, q);
            let (m, c) = (Coeffs::design(&s, fs, Design::Matched), Coeffs::design(&s, fs, Design::Cookbook));
            for i in 1..=120 {
                let f = i as f64 * fs / 8.0 / 120.0;
                if c.gain_db(f, fs) < -6.0 {
                    continue;
                }
                assert!((m.gain_db(f, fs) - c.gain_db(f, fs)).abs() < tol, "{kind:?} {f0} Hz at {f} Hz: {} vs {}", m.gain_db(f, fs), c.gain_db(f, fs));
            }
        }
    }

    #[test]
    fn matched_filters_are_stable() {
        let fs = 48000.0;
        for kind in [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::HighPass, Kind::LowPass] {
            for f in [20.0, 100.0, 1000.0, 5000.0, 12000.0, 20000.0, 23000.0] {
                for db in [-20.0, -6.0, 0.0, 6.0, 20.0] {
                    for q in [0.1, 0.5, 0.7, 1.0, 4.0, 20.0] {
                        for design in [Design::Cookbook, Design::Matched] {
                            let c = Coeffs::design(&st(kind, f, db, q), fs, design);
                            assert!(c.a2.abs() < 1.0 && c.a1.abs() < 1.0 + c.a2, "{design:?} {kind:?} {f} {db} {q}: {c:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn zero_gain_matched_is_flat() {
        for kind in [Kind::Peak, Kind::LowShelf, Kind::HighShelf] {
            let c = Coeffs::design(&st(kind, 3000.0, 0.0, 1.0), 48000.0, Design::Matched);
            for f in [50.0, 1000.0, 3000.0, 12000.0, 20000.0] {
                assert!(c.gain_db(f, 48000.0).abs() < 1e-6, "{kind:?} at {f}: {}", c.gain_db(f, 48000.0));
            }
        }
    }

    #[test]
    fn at_or_above_nyquist_is_identity() {
        let fs = 48000.0;
        for design in [Design::Cookbook, Design::Matched] {
            for kind in [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::HighPass, Kind::LowPass] {
                for f in [0.499 * fs, 24000.0, 30000.0, 1e9] {
                    assert_eq!(Coeffs::design(&st(kind, f, 6.0, 1.0), fs, design), Coeffs::IDENTITY, "{design:?} {kind:?} {f}");
                }
                assert_ne!(Coeffs::design(&st(kind, 0.498 * fs, 6.0, 1.0), fs, design), Coeffs::IDENTITY, "{design:?} {kind:?} just below the guard");
            }
        }
    }

    #[test]
    fn junk_is_identity() {
        let ok = st(Kind::Peak, 1000.0, 6.0, 1.0);
        for design in [Design::Cookbook, Design::Matched] {
            for bad in [
                Stage { freq: f64::NAN, ..ok },
                Stage { freq: f64::INFINITY, ..ok },
                Stage { freq: 0.0, ..ok },
                Stage { freq: -5.0, ..ok },
                Stage { gain_db: f64::NAN, ..ok },
                Stage { gain_db: f64::INFINITY, ..ok },
                Stage { gain_db: 1e5, ..ok },
                Stage { q: 0.0, ..ok },
                Stage { q: -1.0, ..ok },
                Stage { q: f64::NAN, ..ok },
            ] {
                assert_eq!(Coeffs::design(&bad, 48000.0, design), Coeffs::IDENTITY, "{design:?} {bad:?}");
            }
            for fs in [0.0, -1.0, f64::NAN, f64::INFINITY] {
                assert_eq!(Coeffs::design(&ok, fs, design), Coeffs::IDENTITY);
            }
        }
    }
}
