//! A decaying tail must not run through the processor's slow denormal path.

mod common;
use common::*;
use eq_dsp::{Kind, Mode, Stage, engine};
use std::time::Instant;

fn lp(freq: f64) -> Stage {
    Stage { kind: Kind::LowPass, freq, gain_db: 0.0, q: 0.7 }
}

/// Time to run `buffers` buffers of 480 frames of 2 channels through ten low-passes at 20 Hz: a long, slow tail. The
/// preamp (-6000 dB, 1e-300) puts the whole ring-out at the bottom of the range of f64, so that the run goes through
/// the denormals (below 2.2e-308) instead of taking minutes to get there.
fn run(first: &[f32], buffers: usize) -> f64 {
    let (mut e, mut ctl) = engine(48000.0, 2, None, 480);
    ctl.set(&program(Mode::Normal, -6000.0, (0..10).map(|_| lp(20.0)).collect()));
    let mut io = vec![0.0f32; 2 * 480];
    e.process(&mut io); // the fade into the program
    e.process(&mut io);
    io[..first.len()].copy_from_slice(first);
    let t = Instant::now();
    e.process(&mut io);
    let mut z = vec![0.0f32; 2 * 480];
    for _ in 0..buffers {
        z.fill(0.0);
        e.process(&mut z);
    }
    t.elapsed().as_secs_f64()
}

#[test]
fn a_tail_into_silence_is_not_slowed_down_by_denormals() {
    // 10 stages of a 20 Hz low-pass decay through the denormal range of f64 (below 2.2e-308) on the way to zero for about
    // 40 of the 100 buffers; without flush-to-zero, that part of the run costs 50 to 150 times more per operation.
    let mut impulse = vec![0.0f32; 2 * 480];
    impulse[0] = 1.0;
    impulse[1] = -1.0;
    // the baseline: the same work on loud noise (no denormal anywhere), as many buffers as the tail lasts
    let buffers = 100;
    let mut best_ratio = f64::MAX;
    for _ in 0..5 {
        let tail = run(&impulse, buffers);
        let (mut e, mut ctl) = engine(48000.0, 2, None, 480);
        ctl.set(&program(Mode::Normal, 0.0, (0..10).map(|_| lp(20.0)).collect()));
        let mut io = vec![0.0f32; 2 * 480];
        e.process(&mut io);
        e.process(&mut io);
        let mut n = Noise(9);
        let t = Instant::now();
        for _ in 0..buffers + 1 {
            n.fill(&mut io);
            e.process(&mut io);
        }
        let loud = t.elapsed().as_secs_f64();
        best_ratio = best_ratio.min(tail / loud);
        eprintln!("tail {tail:.4} s, loud noise {loud:.4} s, ratio {:.2}", tail / loud);
    }
    assert!(best_ratio < 2.0, "the tail runs {best_ratio:.2} times slower than loud noise");
}

/// The timing test above cannot see a CPU that handles denormals cheaply, so this one looks at the numbers: with FTZ/DAZ
/// on, a result in the denormal range of f32 comes out as exactly zero and a denormal input is read as zero.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn denormals_are_flushed_to_zero_on_the_way_through() {
    let (mut e, mut ctl) = engine(48000.0, 1, None, 480);
    // the preamp alone: 0.5 * 10^(-760/20) = 5e-39, a denormal f32
    ctl.set(&program(Mode::Bypass, -760.0, vec![]));
    let mut io = vec![0.0f32; 480];
    e.process(&mut io);
    io.fill(0.5);
    e.process(&mut io);
    assert!(io.iter().all(|v| *v == 0.0), "a denormal result must be flushed: {:?}", &io[..2]);
    // a denormal input
    ctl.set(&program(Mode::Normal, 0.0, vec![Stage { kind: Kind::Peak, freq: 1000.0, gain_db: 6.0, q: 1.0 }]));
    e.process(&mut io);
    e.process(&mut io);
    io.fill(f32::MIN_POSITIVE / 8.0);
    e.process(&mut io);
    assert!(io.iter().all(|v| *v == 0.0), "a denormal input must be read as zero: {:?}", &io[..2]);
}
