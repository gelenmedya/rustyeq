//! Times the engine: `cargo run --release -p eq-dsp --example bench`. Prints nanoseconds per frame (all channels of one
//! frame) for 2 and 8 channels with 10 and 32 stages, on 480-frame buffers, without and with a fade running.

use eq_dsp::{Design, Kind, Mode, Program, Stage, engine};
use std::hint::black_box;
use std::time::Instant;

fn program(stages: usize) -> Program {
    let st = |i: usize| Stage { kind: [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::Peak][i % 4], freq: 60.0 * 1.25f64.powi(i as i32), gain_db: if i.is_multiple_of(2) { 3.0 } else { -2.0 }, q: 1.0 };
    Program { mode: Mode::Normal, preamp_db: -3.0, design: Design::Cookbook, pre: vec![], main: (0..stages).map(st).collect(), side: vec![] }
}

fn main() {
    println!("{:>8} {:>7} {:>14} {:>14}", "channels", "stages", "steady ns/frm", "fading ns/frm");
    for channels in [2usize, 8] {
        for stages in [10usize, 32] {
            let (mut e, mut ctl) = engine(48000.0, channels, None, 480);
            ctl.set(&program(stages));
            let mut io: Vec<f32> = (0..channels * 480).map(|i| ((i * 7919) % 2001) as f32 / 1000.0 - 1.0).collect();
            let mut keep = io.clone();
            for _ in 0..200 {
                e.process(&mut io); // warm up, and past the first fade
            }
            let rounds = 4000;
            let t = Instant::now();
            for _ in 0..rounds {
                io.copy_from_slice(&keep);
                e.process(black_box(&mut io));
            }
            let steady = t.elapsed().as_secs_f64() * 1e9 / (rounds * 480) as f64;
            // a set before every call: the engine runs the old and the new side by side the whole time (fade is 480 frames)
            let t = Instant::now();
            for i in 0..rounds {
                ctl.set(&program(stages + i % 2)); // designing is control-side work; subtracted below
                io.copy_from_slice(&keep);
                e.process(black_box(&mut io));
            }
            let both = t.elapsed().as_secs_f64();
            let t = Instant::now();
            for i in 0..rounds {
                ctl.set(&program(stages + i % 2));
            }
            let design_only = t.elapsed().as_secs_f64();
            let fading = (both - design_only).max(0.0) * 1e9 / (rounds * 480) as f64;
            keep[0] += 0.0;
            println!("{channels:>8} {stages:>7} {steady:>14.1} {fading:>14.1}");
        }
    }
}
