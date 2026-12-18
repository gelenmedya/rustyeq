//! Shared helpers of the integration tests.
#![allow(dead_code)]

use eq_dsp::{Design, Kind, Mode, Program, Stage};

pub fn peak(freq: f64, gain_db: f64, q: f64) -> Stage {
    Stage { kind: Kind::Peak, freq, gain_db, q }
}

pub fn program(mode: Mode, preamp_db: f64, main: Vec<Stage>) -> Program {
    Program { mode, preamp_db, design: Design::Cookbook, pre: vec![], main, side: vec![] }
}

/// A deterministic noise in -1..1 (xorshift), so a test is repeatable.
pub struct Noise(pub u64);

impl Noise {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0) as f32
    }

    pub fn fill(&mut self, buf: &mut [f32]) {
        buf.iter_mut().for_each(|s| *s = self.next());
    }
}
