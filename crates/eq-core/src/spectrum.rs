//! What is playing, as levels across the audible range: for showing the sound behind the curve.

/// Levels are in dB relative to full scale, never below this.
pub const FLOOR_DB: f32 = -96.0;
/// A level falls back this fast once the sound that raised it is gone; it rises at once.
const DECAY_DB_PER_SEC: f32 = 36.0;

/// Turns the most recent stretch of sound into one level per band, the bands spread by ratio from 20 Hz to 20 kHz.
pub struct Analyzer {
    fs: f32,
    window: Vec<f32>,
    /// Twice the reciprocal of the window's sum: turns a bin's magnitude into the amplitude of a tone on that bin.
    scale: f32,
    centres: Vec<f32>,
    /// The bins each band takes its level from, first and one past last.
    bins: Vec<(usize, usize)>,
    levels: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
}

/// The discrete Fourier transform of `re + i*im`, in place. The length must be a power of two.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n, "fft needs two slices of one power-of-two length");
    // put the samples in bit-reversed order
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    // combine pairs, then pairs of pairs, and so on
    let mut len = 2;
    while len <= n {
        let angle = -std::f64::consts::TAU / len as f64;
        let (step_re, step_im) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut w_re, mut w_im) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (t_re, t_im) = (re[b] as f64 * w_re - im[b] as f64 * w_im, re[b] as f64 * w_im + im[b] as f64 * w_re);
                re[b] = (re[a] as f64 - t_re) as f32;
                im[b] = (im[a] as f64 - t_im) as f32;
                re[a] = (re[a] as f64 + t_re) as f32;
                im[a] = (im[a] as f64 + t_im) as f32;
                (w_re, w_im) = (w_re * step_re - w_im * step_im, w_re * step_im + w_im * step_re);
            }
        }
        len <<= 1;
    }
}

impl Analyzer {
    /// How much sound one look takes: at 48 kHz about a sixth of a second, which tells 55 Hz from 60.
    pub const SIZE: usize = 8192;
    const FROM_HZ: f32 = 20.0;
    const TO_HZ: f32 = 20000.0;

    pub fn new(fs: f32, bands: usize) -> Analyzer {
        let n = Analyzer::SIZE;
        let window: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
        let scale = 2.0 / window.iter().sum::<f32>();
        let edge = |i: usize| Analyzer::FROM_HZ * (Analyzer::TO_HZ / Analyzer::FROM_HZ).powf(i as f32 / bands.max(1) as f32);
        let (mut centres, mut bins) = (Vec::with_capacity(bands), Vec::with_capacity(bands));
        for i in 0..bands {
            let (lo, hi) = (edge(i), edge(i + 1));
            let centre = (lo * hi).sqrt();
            let (first, last) = ((lo * n as f32 / fs).ceil() as usize, (hi * n as f32 / fs).floor() as usize + 1);
            // a low band is narrower than the space between two bins: it takes the bin nearest its middle
            let (first, last) = if first >= last {
                let k = (centre * n as f32 / fs).round() as usize;
                (k, k + 1)
            } else {
                (first, last)
            };
            centres.push(centre);
            bins.push((first.clamp(1, n / 2 - 1), last.clamp(2, n / 2)));
        }
        Analyzer { fs, window, scale, centres, bins, levels: vec![FLOOR_DB; bands], re: vec![0.0; n], im: vec![0.0; n] }
    }

    pub fn rate(&self) -> f32 {
        self.fs
    }

    /// The middle frequency of each band.
    pub fn centres(&self) -> &[f32] {
        &self.centres
    }

    /// The levels after this look at the newest sound (the end of `samples`), `dt` seconds after the last look.
    /// A band reads the level of the strongest tone in it: a full-scale sine reads 0 dB.
    pub fn feed(&mut self, samples: &[f32], dt: f32) -> &[f32] {
        let n = Analyzer::SIZE;
        let newest = &samples[samples.len().saturating_sub(n)..];
        let pad = n - newest.len();
        for i in 0..n {
            let s = if i < pad { 0.0 } else { newest[i - pad] };
            self.re[i] = if s.is_finite() { s * self.window[i] } else { 0.0 };
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let fall = DECAY_DB_PER_SEC * if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        for (level, (first, last)) in self.levels.iter_mut().zip(&self.bins) {
            let strongest = (*first..*last).map(|k| self.re[k].hypot(self.im[k])).fold(0.0f32, f32::max) * self.scale;
            let now = if strongest > 0.0 { 20.0 * strongest.log10() } else { FLOOR_DB };
            *level = now.max(*level - fall).max(FLOOR_DB);
        }
        &self.levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, amp: f32, fs: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / fs).sin()).collect()
    }

    #[test]
    fn a_tone_on_a_bin_comes_out_in_that_bin() {
        let n = 1024;
        let (mut re, mut im) = (sine(48000.0 * 37.0 / n as f32, 1.0, 48000.0, n), vec![0.0; n]);
        fft(&mut re, &mut im);
        let mag: Vec<f32> = re.iter().zip(&im).map(|(r, i)| r.hypot(*i)).collect();
        let peak = (0..n / 2).max_by(|a, b| mag[*a].total_cmp(&mag[*b])).unwrap();
        assert_eq!(peak, 37);
        assert!((mag[37] - n as f32 / 2.0).abs() < 0.5, "{}", mag[37]);
        assert!(mag[36] < 0.01 && mag[38] < 0.01);
    }

    #[test]
    fn a_tone_reads_its_level_in_its_band_and_nothing_elsewhere() {
        let mut a = Analyzer::new(48000.0, 64);
        let levels = a.feed(&sine(1000.0, 0.5, 48000.0, Analyzer::SIZE), 0.0).to_vec();
        let at = |hz: f32| a.centres().iter().enumerate().min_by(|x, y| (x.1 / hz).ln().abs().total_cmp(&(y.1 / hz).ln().abs())).unwrap().0;
        assert!((levels[at(1000.0)] - -6.0).abs() < 1.5, "{}", levels[at(1000.0)]);
        assert!(levels[at(100.0)] < -60.0 && levels[at(8000.0)] < -60.0);
    }

    #[test]
    fn low_tones_are_told_apart() {
        let mut a = Analyzer::new(48000.0, 64);
        let levels = a.feed(&sine(55.0, 0.5, 48000.0, Analyzer::SIZE), 0.0).to_vec();
        let at = |hz: f32| a.centres().iter().enumerate().min_by(|x, y| (x.1 / hz).ln().abs().total_cmp(&(y.1 / hz).ln().abs())).unwrap().0;
        assert!(levels[at(55.0)] > -9.0);
        assert!(levels[at(55.0)] > levels[at(110.0)] + 30.0, "an octave up is quiet: {} vs {}", levels[at(55.0)], levels[at(110.0)]);
    }

    #[test]
    fn the_bands_run_from_20_hz_to_20_khz_by_ratio() {
        let a = Analyzer::new(44100.0, 64);
        let c = a.centres();
        assert_eq!(c.len(), 64);
        assert!(c[0] > 20.0 && c[0] < 23.0 && c[63] > 17500.0 && c[63] < 20000.0);
        assert!(((c[10] / c[9]) / (c[40] / c[39]) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn silence_is_the_floor_and_a_level_falls_gradually() {
        let mut a = Analyzer::new(48000.0, 64);
        assert!(a.feed(&vec![0.0; Analyzer::SIZE], 0.0).iter().all(|l| *l == FLOOR_DB));
        let loud = a.feed(&sine(1000.0, 0.5, 48000.0, Analyzer::SIZE), 0.0).iter().cloned().fold(FLOOR_DB, f32::max);
        let after = a.feed(&vec![0.0; Analyzer::SIZE], 0.5).iter().cloned().fold(FLOOR_DB, f32::max);
        assert!((loud - after - 18.0).abs() < 0.5, "half a second later it is 18 dB down: {loud} then {after}");
        let long_after = a.feed(&vec![0.0; Analyzer::SIZE], 60.0).iter().cloned().fold(FLOOR_DB, f32::max);
        assert_eq!(long_after, FLOOR_DB);
    }

    #[test]
    fn too_little_sound_is_taken_as_it_is() {
        let mut a = Analyzer::new(48000.0, 64);
        assert_eq!(a.feed(&[0.3; 100], 0.0).len(), 64);
        assert_eq!(a.feed(&[], 0.0).len(), 64);
        assert!(a.feed(&[f32::NAN; 9000], 0.0).iter().all(|l| l.is_finite()));
    }
}
