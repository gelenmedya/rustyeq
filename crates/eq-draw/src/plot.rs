//! Where a frequency and a gain sit on the plot. The one place that knows; drawing and pointer handling both ask here.

pub const F_MIN: f32 = 20.0;
pub const F_MAX: f32 = 20000.0;
/// The plot shows +/- this many dB.
pub const G_MAX: f32 = 15.0;
/// Room kept above +G_MAX and below -G_MAX.
pub const PAD_Y: f32 = 16.0;

/// Frequencies are spread by ratio: every octave is as wide as the next.
pub fn x_of(hz: f32, w: f32) -> f32 {
    w * (hz / F_MIN).ln() / (F_MAX / F_MIN).ln()
}

pub fn hz_at(x: f32, w: f32) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(x / w.max(1.0))
}

pub fn y_of(db: f32, h: f32) -> f32 {
    h / 2.0 - db / G_MAX * (h / 2.0 - PAD_Y)
}

pub fn db_at(y: f32, h: f32) -> f32 {
    (h / 2.0 - y) / (h / 2.0 - PAD_Y).max(1.0) * G_MAX
}
