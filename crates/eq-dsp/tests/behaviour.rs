//! What the engine does to sound: impulse response, fades, the modes.

mod common;
use common::*;
use eq_dsp::{Coeffs, Design, Kind, Mode, Program, Stage, engine};

const FS: f64 = 48000.0;

/// Runs `n` frames of silence through, so a fade started by `set` is over.
fn settle(e: &mut eq_dsp::Engine, channels: usize) {
    let mut z = vec![0.0f32; channels * (e.fade_frames() + 10)];
    e.process(&mut z);
}

#[test]
fn impulse_response_of_a_peak_is_the_designed_biquad() {
    let st = peak(1000.0, 9.0, 1.3);
    let c = Coeffs::design(&st, FS, Design::Cookbook);
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Normal, 0.0, vec![st]));
    settle(&mut e, 1);
    let mut io = vec![0.0f32; 2048];
    io[0] = 1.0;
    // in 480-frame buffers, as the system would hand it over
    for chunk in io.chunks_mut(480) {
        e.process(chunk);
    }
    // the reference: direct form I in f64
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut worst = 0.0f64;
    for (i, got) in io.iter().enumerate() {
        let x = if i == 0 { 1.0 } else { 0.0 };
        let y = c.b0 * x + c.b1 * x1 + c.b2 * x2 - c.a1 * y1 - c.a2 * y2;
        (x2, x1, y2, y1) = (x1, x, y1, y);
        worst = worst.max((*got as f64 - y).abs());
    }
    assert!(worst < 1e-6, "impulse response differs from the biquad by {worst}");
    // and its frequency response is the one gain_db reports
    for f in [100.0, 700.0, 1000.0, 1500.0, 5000.0] {
        let w = std::f64::consts::TAU * f / FS;
        let (re, im) = io.iter().enumerate().fold((0.0, 0.0), |(r, i), (n, h)| (r + *h as f64 * (w * n as f64).cos(), i - *h as f64 * (w * n as f64).sin()));
        let db = 20.0 * re.hypot(im).log10();
        assert!((db - c.gain_db(f, FS)).abs() < 0.01, "{f} Hz: {db} vs {}", c.gain_db(f, FS));
    }
}

#[test]
fn preamp_scales_every_channel_and_the_lfe_only_gets_that() {
    let (mut e, mut ctl) = engine(FS, 3, Some(2), 480);
    ctl.set(&program(Mode::Normal, -6.0, vec![Stage { kind: Kind::HighPass, freq: 2000.0, gain_db: 0.0, q: 0.7 }]));
    settle(&mut e, 3);
    // a constant: the high-pass removes it from channels 0 and 1, the LFE keeps it, times the preamp
    let mut io = vec![0.5f32; 3 * 4800];
    e.process(&mut io);
    let last = &io[io.len() - 3..];
    assert!(last[0].abs() < 1e-4 && last[1].abs() < 1e-4, "{last:?}");
    let want = 0.5 * 10f32.powf(-6.0 / 20.0);
    assert!((last[2] - want).abs() < 1e-6, "{} vs {want}", last[2]);
}

#[test]
fn side_filters_touch_only_the_difference() {
    let (mut e, mut ctl) = engine(FS, 2, None, 480);
    let mut p = program(Mode::Normal, 0.0, vec![]);
    p.side = vec![peak(1000.0, 12.0, 1.0)];
    ctl.set(&p);
    settle(&mut e, 2);
    let tone = |n: usize| (std::f64::consts::TAU * 1000.0 * n as f64 / FS).sin() as f32;
    // identical channels: no side signal, the filter must not change them
    let mut same: Vec<f32> = (0..9600).flat_map(|n| [tone(n), tone(n)]).collect();
    let orig = same.clone();
    e.process(&mut same);
    assert!(same.iter().zip(&orig).all(|(a, b)| (a - b).abs() < 1e-6));
    // opposite channels: all side, so +12 dB (x3.98) at 1 kHz
    e.reset();
    let mut opp: Vec<f32> = (0..9600).flat_map(|n| [tone(n), -tone(n)]).collect();
    e.process(&mut opp);
    let peak_out = opp[opp.len() - 4800..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((peak_out - 3.98).abs() < 0.05, "{peak_out}");
}

#[test]
fn flat_is_bit_identical() {
    let (mut e, mut ctl) = engine(FS, 2, None, 480);
    let mut n = Noise(7);
    let mut a = vec![0.0f32; 2 * 1000];
    n.fill(&mut a);
    a[3] = f32::MIN_POSITIVE / 4.0; // a denormal survives too
    a[4] = f32::NAN;
    let orig: Vec<u32> = a.iter().map(|v| v.to_bits()).collect();
    e.process(&mut a);
    assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), orig, "the engine starts flat");
    ctl.set(&Program::flat());
    settle(&mut e, 2);
    e.process(&mut a);
    assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), orig, "an explicit flat program as well");
    // a Flat program carrying stages and a preamp still touches nothing
    let mut p = program(Mode::Flat, -9.0, vec![peak(1000.0, 12.0, 1.0)]);
    p.side = vec![peak(500.0, 6.0, 1.0)];
    ctl.set(&p);
    settle(&mut e, 2);
    e.process(&mut a);
    assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), orig);
}

#[test]
fn delta_of_a_flat_program_is_silence() {
    for design in [Design::Cookbook, Design::Matched] {
        let (mut e, mut ctl) = engine(FS, 2, None, 480);
        let mut p = program(Mode::Delta, 0.0, vec![]);
        p.design = design;
        ctl.set(&p);
        settle(&mut e, 2);
        let mut io = vec![0.0f32; 2 * 4000];
        Noise(11).fill(&mut io);
        e.process(&mut io);
        assert!(io.iter().all(|v| *v == 0.0), "{design:?}");
        // with a preamp too: the preamp is in both terms
        let mut p = program(Mode::Delta, -5.0, vec![]);
        p.design = design;
        ctl.set(&p);
        settle(&mut e, 2);
        Noise(12).fill(&mut io);
        e.process(&mut io);
        assert!(io.iter().all(|v| *v == 0.0));
    }
}

#[test]
fn delta_is_what_the_tone_adds() {
    let st = peak(1000.0, 6.0, 1.0);
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Delta, -3.0, vec![st]));
    settle(&mut e, 1);
    let tone: Vec<f32> = (0..9600).map(|n| (std::f64::consts::TAU * 1000.0 * n as f64 / FS).sin() as f32).collect();
    let mut io = tone.clone();
    e.process(&mut io);
    // at the peak's centre the tone is 6 dB up, so (1.995 - 1) times the preamp's 0.708
    let amp = io[io.len() - 480..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((amp - (1.9953 - 1.0) * 0.7079).abs() < 0.01, "{amp}");
}

#[test]
fn bypass_is_the_preamp_alone() {
    let (mut e, mut ctl) = engine(FS, 2, None, 480);
    ctl.set(&program(Mode::Bypass, -6.0, vec![peak(1000.0, 12.0, 1.0)]));
    settle(&mut e, 2);
    let mut io = vec![0.0f32; 2 * 1000];
    Noise(3).fill(&mut io);
    let orig = io.clone();
    e.process(&mut io);
    let g = 10f64.powf(-6.0 / 20.0);
    for (a, b) in io.iter().zip(&orig) {
        assert!((*a as f64 - *b as f64 * g).abs() < 1e-6);
    }
}

#[test]
fn a_set_while_the_engine_is_flat_fades_in_and_ends_at_the_program() {
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Bypass, -20.0, vec![]));
    let mut io = vec![1.0f32; 480 * 3];
    e.process(&mut io);
    assert!(io[0] > 0.99, "fade starts at the old (flat) sound: {}", io[0]);
    assert!((io[479] - 0.1).abs() < 1e-6, "ends at the new: {}", io[479]);
    assert!(io[100] < io[0] && io[200] < io[100], "monotone");
    assert!((io[1000] - 0.1).abs() < 1e-6);
    assert!(e.settled());
}

#[test]
fn fade_weights_sum_to_one_so_correlated_sound_keeps_its_loudness() {
    // the same signal through two sets of equal gain: during the fade the level must not dip
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Bypass, -6.0, vec![]));
    settle(&mut e, 1);
    ctl.set(&program(Mode::Bypass, -6.0, vec![peak(1000.0, 0.0, 1.0)]));
    let mut io = vec![1.0f32; 480];
    e.process(&mut io);
    let g = 10f32.powf(-6.0 / 20.0);
    assert!(io.iter().all(|v| (v - g).abs() < 1e-6), "{:?}", &io[..4]);
}

#[test]
fn a_fade_runs_across_calls_and_a_set_during_it_goes_to_the_newest() {
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Bypass, -6.0, vec![]));
    let mut a = vec![1.0f32; 100];
    e.process(&mut a);
    assert!(!e.settled(), "a fade is running");
    ctl.set(&program(Mode::Bypass, -12.0, vec![]));
    let mut b = vec![1.0f32; 480];
    e.process(&mut b);
    assert!((b.last().unwrap() - 10f32.powf(-12.0 / 20.0)).abs() < 1e-6, "ended at the newest: {}", b.last().unwrap());
    let mut c = vec![1.0f32; 10];
    e.process(&mut c);
    assert!((c[0] - 10f32.powf(-12.0 / 20.0)).abs() < 1e-6);
    assert!(e.settled());
}

#[test]
fn more_than_max_frames_is_processed_in_pieces_with_the_same_result() {
    let make = |max| {
        let (e, mut ctl) = engine(FS, 2, None, max);
        ctl.set(&program(Mode::Normal, -2.0, vec![peak(800.0, 7.0, 2.0), peak(5000.0, -4.0, 1.0)]));
        (e, ctl)
    };
    let mut io = vec![0.0f32; 2 * 5000];
    Noise(5).fill(&mut io);
    let (mut a, _ca) = make(64);
    let (mut b, _cb) = make(5000);
    let (mut x, mut y) = (io.clone(), io.clone());
    a.process(&mut x);
    b.process(&mut y);
    assert_eq!(x, y);
    // a trailing partial frame is left alone
    let (mut c, _cc) = make(64);
    let mut z = io[..2 * 100 + 1].to_vec();
    c.process(&mut z);
    assert_eq!(z[200], io[200]);
}

#[test]
fn zero_frames_and_state_reset() {
    let (mut e, mut ctl) = engine(FS, 2, None, 480);
    ctl.set(&program(Mode::Normal, 0.0, vec![peak(100.0, 12.0, 4.0)]));
    e.process(&mut []);
    settle(&mut e, 2);
    let mut burst = vec![1.0f32; 2 * 480];
    e.process(&mut burst);
    e.reset();
    let mut silence = vec![0.0f32; 2 * 480];
    e.process(&mut silence);
    assert!(silence.iter().all(|v| *v == 0.0), "no tail after reset");
}

#[test]
fn a_nan_in_the_input_does_not_poison_the_filters_for_ever() {
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Normal, 0.0, vec![peak(1000.0, 6.0, 1.0)]));
    settle(&mut e, 1);
    let mut io = vec![0.0f32; 480];
    io[10] = f32::NAN;
    e.process(&mut io);
    let mut after = vec![0.1f32; 480];
    e.process(&mut after);
    assert!(after.iter().all(|v| v.is_finite()));
}

#[cfg(target_arch = "x86_64")]
#[test]
#[allow(deprecated)]
fn the_callers_floating_point_mode_is_restored() {
    use core::arch::x86_64::{_mm_getcsr, _mm_setcsr};
    let (mut e, mut ctl) = engine(FS, 1, None, 480);
    ctl.set(&program(Mode::Normal, 0.0, vec![peak(1000.0, 6.0, 1.0)]));
    let mut io = vec![0.1f32; 480];
    unsafe {
        let before = _mm_getcsr();
        e.process(&mut io);
        assert_eq!(_mm_getcsr(), before);
        _mm_setcsr(before | 0x8040);
        e.process(&mut io);
        assert_eq!(_mm_getcsr(), before | 0x8040);
        _mm_setcsr(before);
    }
}

/// The largest sample-to-sample step of a 1 kHz sine at 48 kHz that switches between +12 dB and -12 dB peaks at 1 kHz every
/// 20 ms. Run with several buffer sizes: the fade must not care where a call boundary falls.
#[test]
fn switching_a_peak_every_20_ms_does_not_click() {
    let amp = 0.1f64;
    let (hi, lo) = (10f64.powf(12.0 / 20.0), 10f64.powf(-12.0 / 20.0));
    for buf in [480usize, 96, 1000, 7] {
        let (mut e, mut ctl) = engine(FS, 1, None, 4096);
        let boost = program(Mode::Normal, 0.0, vec![peak(1000.0, 12.0, 1.0)]);
        let cut = program(Mode::Normal, 0.0, vec![peak(1000.0, -12.0, 1.0)]);
        ctl.set(&boost);
        let mut n = 0usize;
        let mut run = |e: &mut eq_dsp::Engine, frames: usize, out: &mut Vec<f32>| {
            let mut io: Vec<f32> = (n..n + frames).map(|i| (amp * (std::f64::consts::TAU * 1000.0 * i as f64 / FS).sin()) as f32).collect();
            e.process(&mut io);
            out.extend_from_slice(&io);
            n += frames;
        };
        let mut warm = Vec::new();
        for _ in 0..(4800 / buf + 1) {
            run(&mut e, buf, &mut warm);
        }
        let mut out = warm[warm.len() - 1..].to_vec(); // so the first step is measured too
        for round in 0..40 {
            ctl.set(if round % 2 == 0 { &cut } else { &boost });
            let mut done = 0;
            while done < 960 {
                let f = buf.min(960 - done);
                run(&mut e, f, &mut out);
                done += f;
            }
        }
        let jump = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max) as f64;
        // Bound: a sine of the largest amplitude ever reached (amp * hi) steps at most 2 sin(w/2) times that, w = 2 pi / 48;
        // the fade's own envelope moves the amplitude by at most (hi - lo) * amp * pi / (2 * 480) per frame (the raised
        // cosine's steepest slope), and the 1 kHz sine's step is at most 1 of those. A hard switch would jump by about
        // (hi - lo) * amp = 0.37, seven times more.
        let step = 2.0 * (std::f64::consts::PI / 48.0).sin();
        let bound = amp * hi * step + (hi - lo) * amp * std::f64::consts::PI / 960.0 + 1e-4;
        let _ = lo;
        assert!(jump < bound, "buffers of {buf}: largest step {jump} against a bound of {bound}");
        eprintln!("buffers of {buf}: largest step {jump:.5}, bound {bound:.5}");
    }
}
