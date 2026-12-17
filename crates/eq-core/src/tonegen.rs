//! The test tones: a quiet sine that starts, moves and stops without a click.

/// -20 dBFS: loud enough to judge, far from anything that could hurt a speaker.
pub const TONE_AMPLITUDE: f32 = 0.1;
/// A tone that starts or stops abruptly clicks, and a click reads as "I hear it".
const FADE_SECS: f32 = 0.05;

pub struct ToneGen {
    fs: f32,
    phase: f32,
    hz: f32,
    on: bool,
    /// 0 silent .. 1 full, moved linearly; the sound follows it on a raised cosine.
    level: f32,
    glide: Option<Glide>,
}

struct Glide {
    from: f32,
    to: f32,
    secs: f32,
    at: f32,
}

impl ToneGen {
    pub fn new(fs: f32) -> ToneGen {
        ToneGen { fs, phase: 0.0, hz: 0.0, on: false, level: 0.0, glide: None }
    }

    /// A steady tone, or with `None` a fade to silence. A new frequency takes over where the wave is, so nothing clicks.
    pub fn set(&mut self, hz: Option<f32>) {
        self.glide = None;
        match hz {
            Some(hz) => {
                self.hz = hz;
                self.on = true;
            }
            None => self.on = false,
        }
    }

    /// A tone that slides from one frequency to another, an equal musical step per second, and then holds the last one.
    pub fn glide(&mut self, from_hz: f32, to_hz: f32, secs: f32) {
        self.hz = from_hz;
        self.on = true;
        self.glide = Some(Glide { from: from_hz, to: to_hz, secs: secs.max(0.001), at: 0.0 });
    }

    /// What is sounding now, fade-out included; `None` once it is silent.
    pub fn hz(&self) -> Option<f32> {
        (self.on || self.level > 0.0).then_some(self.hz)
    }

    /// The next samples, the same on every channel of each frame.
    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        let step = 1.0 / (FADE_SECS * self.fs);
        for frame in out.chunks_mut(channels.max(1)) {
            self.level = if self.on { (self.level + step).min(1.0) } else { (self.level - step).max(0.0) };
            if let Some(g) = &mut self.glide {
                g.at += 1.0 / self.fs;
                self.hz = if g.at >= g.secs { g.to } else { g.from * (g.to / g.from).powf(g.at / g.secs) };
            }
            let gain = 0.5 - 0.5 * (std::f32::consts::PI * self.level).cos();
            let sample = if self.level > 0.0 { TONE_AMPLITUDE * gain * self.phase.sin() } else { 0.0 };
            frame.fill(sample);
            if self.level > 0.0 {
                self.phase = (self.phase + std::f32::consts::TAU * self.hz / self.fs) % std::f32::consts::TAU;
            } else {
                self.phase = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_starts_and_ends_without_a_click() {
        let mut g = ToneGen::new(48000.0);
        g.set(Some(100.0));
        let mut a = vec![0.0; 4800];
        g.fill(&mut a, 1);
        assert!(a[0].abs() < 1e-3);
        assert!(a[..240].iter().all(|s| s.abs() < 0.02)); // 50 ms fade in: 5 ms in it is still quiet
        let mut b = vec![0.0; 48000];
        g.fill(&mut b, 1);
        let peak = b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((peak - TONE_AMPLITUDE).abs() < 0.002, "{peak}");
        g.set(None);
        let mut c = vec![0.0; 4800];
        g.fill(&mut c, 1);
        assert!(c[4700..].iter().all(|s| s.abs() < 1e-3));
        assert_eq!(g.hz(), None);
    }

    #[test]
    fn a_glide_reaches_its_end_and_stays_in_step() {
        let mut g = ToneGen::new(48000.0);
        g.glide(30.0, 200.0, 1.0);
        let mut a = vec![0.0; 2 * 2 * 48000];
        g.fill(&mut a, 2);
        assert!((g.hz().unwrap() - 200.0).abs() < 0.5);
        assert!(a.chunks(2).all(|f| f[0] == f[1]));
        assert!(a.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).all(|w| (w[1] - w[0]).abs() < 0.01)); // no jump between samples
    }

    #[test]
    fn a_new_frequency_keeps_the_wave_whole() {
        let mut g = ToneGen::new(48000.0);
        g.set(Some(100.0));
        let mut a = vec![0.0; 9600];
        g.fill(&mut a, 1);
        g.set(Some(63.0));
        let mut b = vec![0.0; 960];
        g.fill(&mut b, 1);
        assert!((b[0] - a[9599]).abs() < 0.003, "{} then {}", a[9599], b[0]);
        assert_eq!(g.hz(), Some(63.0));
    }

    #[test]
    fn silence_before_anything_is_asked() {
        let mut g = ToneGen::new(44100.0);
        let mut a = vec![1.0; 64];
        g.fill(&mut a, 2);
        assert!(a.iter().all(|s| *s == 0.0));
        assert_eq!(g.hz(), None);
    }
}
