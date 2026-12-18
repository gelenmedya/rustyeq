//! Filter coefficients for a sample rate. Contract: docs/ENGINE.md, "Filter design".

use crate::program::Stage;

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

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// The stage's filter at sample rate `fs`. A frequency at or above Nyquist, or a non-finite number, gives a safe filter
    /// (identity for peaks and shelves, see ENGINE.md) rather than an unstable one.
    pub fn design(stage: &Stage, fs: f64, design: Design) -> Coeffs {
        todo!("{stage:?} {fs} {design:?}")
    }

    /// The gain in dB at frequency `f`.
    pub fn gain_db(&self, f: f64, fs: f64) -> f64 {
        todo!("{f} {fs}")
    }
}
