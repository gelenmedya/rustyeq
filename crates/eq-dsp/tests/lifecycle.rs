//! Dropping `Control` while the `Engine` runs and the other way round, on threads, neither leaks nor crashes. Leaks are
//! counted with a global allocator: every byte allocated is freed by the end.

mod common;
use common::*;
use eq_dsp::{Design, Mode, engine};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::SeqCst);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_add(n as isize - l.size() as isize, Ordering::SeqCst);
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn prog(i: usize) -> eq_dsp::Program {
    let mut p = program(if i.is_multiple_of(5) { Mode::Delta } else { Mode::Normal }, -1.0, (0..1 + i % 7).map(|k| peak(200.0 * (k + 1) as f64, 2.0 + (i % 4) as f64, 1.0)).collect());
    p.design = if i.is_multiple_of(2) { Design::Matched } else { Design::Cookbook };
    p
}

#[test]
fn dropping_either_side_whenever_does_not_leak_or_crash() {
    // one scenario at a time in this test, so nothing else allocates while it counts
    let base = LIVE.load(Ordering::SeqCst);
    for round in 0..40usize {
        let (mut e, mut ctl) = engine(48000.0, 2, None, 480);
        // sets nobody took, a set the engine took, sets it gave back and nobody collected
        for i in 0..5 {
            ctl.set(&prog(i + round));
        }
        let mut io = vec![0.25f32; 2 * 480];
        e.process(&mut io);
        ctl.set(&prog(round));
        e.process(&mut io);
        ctl.set(&prog(round + 1));
        match round % 4 {
            0 => {
                drop(ctl);
                e.process(&mut io); // the engine runs on, a set pending in the slot is freed at the end
                drop(e);
            }
            1 => {
                drop(e);
                ctl.set(&prog(3)); // sets into a slot nobody reads
                ctl.collect();
                drop(ctl);
            }
            2 => {
                // both on threads, the control side dropped mid-stream and the engine after it
                let t = std::thread::spawn(move || {
                    for i in 0..200 {
                        ctl.set(&prog(i));
                        std::thread::yield_now();
                    }
                    // ctl dropped here
                });
                for _ in 0..500 {
                    e.process(&mut io);
                    std::thread::yield_now();
                }
                t.join().unwrap();
                e.process(&mut io);
                drop(e);
            }
            _ => {
                // the engine dropped by its thread while the control thread still sets
                let t = std::thread::spawn(move || {
                    for _ in 0..300 {
                        e.process(&mut io);
                        std::thread::yield_now();
                    }
                    // e dropped here
                });
                for i in 0..400 {
                    ctl.set(&prog(i));
                    std::thread::yield_now();
                }
                t.join().unwrap();
                ctl.set(&prog(1));
                drop(ctl);
            }
        }
    }
    assert_eq!(LIVE.load(Ordering::SeqCst), base, "bytes still allocated after every engine and control is gone");
}
