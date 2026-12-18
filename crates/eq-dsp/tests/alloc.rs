//! `process` must not allocate or free: counted with a global allocator, per thread, so another thread's allocations
//! (the control thread designing programs, the test harness) are not mixed in.

mod common;
use common::*;
use eq_dsp::{Design, Kind, Mode, Program, Stage, engine};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    // const-initialized, no destructor: touching it from inside the allocator allocates nothing
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static FREES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        FREES.with(|c| c.set(c.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn counts() -> (usize, usize) {
    (ALLOCS.with(Cell::get), FREES.with(Cell::get))
}

fn busy_program(mode: Mode, design: Design, stages: usize) -> Program {
    let st = |i: usize| Stage { kind: [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::HighPass, Kind::LowPass][i % 5], freq: 100.0 * (i + 1) as f64, gain_db: 3.0, q: 1.0 };
    Program { mode, preamp_db: -3.0, design, pre: (0..stages).map(st).collect(), main: (0..stages).map(st).collect(), side: (0..stages).map(st).collect() }
}

#[test]
fn process_makes_no_allocations_and_no_frees() {
    let (mut e, mut ctl) = engine(48000.0, 6, Some(3), 480);
    let mut io = vec![0.0f32; 6 * 480];
    Noise(1).fill(&mut io);
    let before = counts();
    let quiet = |e: &mut eq_dsp::Engine, io: &mut [f32]| {
        let c = counts();
        e.process(io);
        assert_eq!(counts(), c, "process() allocated or freed");
    };
    // the first set, a fade into it and its end, with the old set going back to the control side
    ctl.set(&busy_program(Mode::Normal, Design::Cookbook, 8));
    let after_set = counts();
    assert!(after_set.0 > before.0, "the counter works: set() allocates");
    for _ in 0..3 {
        quiet(&mut e, &mut io);
    }
    // sets of every mode and design, picked up one after another, and a set in the middle of a fade
    for (i, (mode, design)) in [(Mode::Delta, Design::Matched), (Mode::Bypass, Design::Cookbook), (Mode::Flat, Design::Cookbook), (Mode::Normal, Design::Matched)].into_iter().enumerate() {
        ctl.set(&busy_program(mode, design, 3 + i));
        quiet(&mut e, &mut io);
        ctl.set(&busy_program(Mode::Normal, design, 5)); // replaces the one the fade is heading to
        quiet(&mut e, &mut io);
        quiet(&mut e, &mut io);
    }
    // collect between calls, and a set that replaces one nobody took
    ctl.collect();
    ctl.set(&busy_program(Mode::Normal, Design::Cookbook, 2));
    ctl.set(&busy_program(Mode::Normal, Design::Cookbook, 4));
    quiet(&mut e, &mut io);
    ctl.collect();
    // pieces, partial buffers, silence, reset
    let mut big = vec![0.5f32; 6 * 2000];
    quiet(&mut e, &mut big);
    quiet(&mut e, &mut io[..6 * 37 + 2]);
    quiet(&mut e, &mut []);
    e.reset();
    assert!(e.settled());
}

#[test]
fn a_busy_control_thread_does_not_make_the_audio_thread_allocate() {
    let (mut e, mut ctl) = engine(44100.0, 2, None, 441);
    let t = std::thread::spawn(move || {
        for i in 0..300 {
            ctl.set(&busy_program(if i % 7 == 0 { Mode::Delta } else { Mode::Normal }, if i % 2 == 0 { Design::Cookbook } else { Design::Matched }, 1 + i % 6));
            if i % 3 == 0 {
                ctl.collect();
            }
            std::thread::yield_now();
        }
        ctl
    });
    let mut io = vec![0.1f32; 2 * 441];
    let c = counts();
    for _ in 0..2000 {
        e.process(&mut io);
        std::thread::yield_now();
    }
    assert_eq!(counts(), c, "process() allocated or freed while the control thread was busy");
    let _ctl = t.join().unwrap();
}
