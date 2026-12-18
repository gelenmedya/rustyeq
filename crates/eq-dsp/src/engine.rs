//! The real-time engine. `Engine` lives on the audio thread; `Control` on any other thread. Contract: docs/ENGINE.md,
//! "The engine".
//!
//! # The handover
//!
//! A designed program is a heap `Set` (coefficients, filter state, preamp). Two atomic pointer slots connect the sides:
//!
//! - `next`: `Control::set` swaps a new `Set` in (a previous one nobody took is freed by `Control`, "the newer replaces
//!   it"). `Engine::process` swaps null in and takes whatever came out. Each swap is one atomic read-modify-write, so
//!   exactly one side ends up owning a given pointer; the audio thread never waits. `AcqRel` on both swaps: the Release
//!   half of the writer publishes the `Set`'s contents (its coefficients, written before the swap) and the Acquire half of
//!   the reader makes them visible.
//! - `returned`: a stack of sets the engine is done with, linked through `Set::link`. Only the engine pushes (a
//!   compare-exchange loop that can only retry when `Control` emptied the stack in between, so it is bounded in
//!   practice), only `Control::collect` pops, and it pops everything at once with one swap, so there is no ABA problem.
//!   Push is `Release` (publishes `link`), the pop-all swap is `Acquire`. Nothing is freed on the audio thread.
//!
//! Both sides share the slots through an `Arc`, so dropping either side whenever is safe: the last one to go frees what is
//! left in the slots.

use crate::design::Coeffs;
use crate::program::{Kind, Mode, Program};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

/// How long a change of tone is crossfaded.
const FADE_SECONDS: f64 = 0.010;

/// The stage lists' shape: what a state may be copied across to (same count, same kind at every position).
#[derive(PartialEq)]
struct Shape {
    n_pre: usize,
    chain: Vec<Kind>,
    side: Vec<Kind>,
}

/// One designed program with the memory of its filters.
struct Set {
    mode: Mode,
    /// Linear preamp.
    gain: f64,
    /// `pre` then `main`, on every channel but the LFE.
    chain: Vec<Coeffs>,
    side: Vec<Coeffs>,
    shape: Shape,
    /// TDF-II state of the chain, structure of arrays: stage `s` has `[z1 for every channel | z2 for every channel]` at
    /// `2 * s * channels`, so the loop over channels reads and writes contiguous memory and vectorizes.
    z: Vec<f64>,
    /// The side filters' state: `[z1, z2]` per stage (one signal).
    zs: Vec<f64>,
    /// Link of the `returned` stack. Only touched by whoever owns the set, or by the pusher before the Release push.
    link: *mut Set,
}

// SAFETY: `link` is the only non-Send field and is only a pointer to another `Set` that is owned by the same stack; a
// `Set` is handed between threads whole, through the atomic slots.
unsafe impl Send for Set {}

impl Set {
    fn new(p: &Program, rate: f64, channels: usize) -> Set {
        // Bypass and Flat never run a filter, so they carry none: a shorter list is less to copy and to run.
        let runs = matches!(p.mode, Mode::Normal | Mode::Delta);
        let design = |l: &[crate::Stage]| -> Vec<Coeffs> { if runs { l.iter().map(|s| Coeffs::design(s, rate, p.design)).collect() } else { Vec::new() } };
        let kinds = |l: &[crate::Stage]| -> Vec<Kind> { if runs { l.iter().map(|s| s.kind).collect() } else { Vec::new() } };
        let (pre, main) = (design(&p.pre), design(&p.main));
        let n_pre = pre.len();
        let chain: Vec<Coeffs> = pre.into_iter().chain(main).collect();
        let side = design(&p.side);
        let shape = Shape { n_pre, chain: kinds(&p.pre).into_iter().chain(kinds(&p.main)).collect(), side: kinds(&p.side) };
        let preamp = if p.preamp_db.is_finite() { p.preamp_db.min(0.0) } else { 0.0 };
        Set {
            mode: p.mode,
            gain: 10f64.powf(preamp / 20.0),
            z: vec![0.0; 2 * chain.len() * channels],
            zs: vec![0.0; 2 * side.len()],
            chain,
            side,
            shape,
            link: ptr::null_mut(),
        }
    }

    fn runs_filters(&self) -> bool {
        matches!(self.mode, Mode::Normal | Mode::Delta)
    }

    /// Takes the filters' memory from the set this one replaces, when the two have the same shape.
    fn adopt_state(&mut self, from: &Set) {
        if self.runs_filters() && from.runs_filters() && self.shape == from.shape {
            self.z.copy_from_slice(&from.z);
            self.zs.copy_from_slice(&from.zs);
        }
    }

    fn clear_state(&mut self) {
        self.z.fill(0.0);
        self.zs.fill(0.0);
    }

    /// One frame: `inp` (what came in) to `out`, every lane an f64. `dry` is scratch.
    #[inline(always)]
    fn frame(&mut self, inp: &[f64], out: &mut [f64], dry: &mut [f64], lfe: Option<usize>, side_ok: bool) {
        if self.mode == Mode::Flat {
            out.copy_from_slice(inp);
            return;
        }
        let g = self.gain;
        for ((d, o), x) in dry.iter_mut().zip(out.iter_mut()).zip(inp) {
            *d = x * g;
            *o = *d;
        }
        if !self.runs_filters() {
            return;
        }
        let n = out.len();
        for (k, z) in self.chain.iter().zip(self.z.chunks_exact_mut(2 * n)) {
            let (z1, z2) = z.split_at_mut(n);
            // transposed direct form II; one stage over every channel, no dependency between the lanes
            for ((x, z1), z2) in out.iter_mut().zip(z1.iter_mut()).zip(z2.iter_mut()) {
                let y = k.b0 * *x + *z1;
                *z1 = k.b1 * *x - k.a1 * y + *z2;
                *z2 = k.b2 * *x - k.a2 * y;
                *x = y;
            }
        }
        if let Some(l) = lfe {
            out[l] = dry[l]; // the LFE only gets the preamp
        }
        if side_ok && !self.side.is_empty() {
            let (m, mut s) = (0.5 * (out[0] + out[1]), 0.5 * (out[0] - out[1]));
            for (k, z) in self.side.iter().zip(self.zs.as_chunks_mut::<2>().0.iter_mut()) {
                let y = k.b0 * s + z[0];
                z[0] = k.b1 * s - k.a1 * y + z[1];
                z[1] = k.b2 * s - k.a2 * y;
                s = y;
            }
            out[0] = m + s;
            out[1] = m - s;
        }
        if self.mode == Mode::Delta {
            for (o, d) in out.iter_mut().zip(dry.iter()) {
                *o -= *d;
            }
        }
    }
}

/// The two pointer slots, and whatever is left in them when both sides are gone.
struct Shared {
    next: AtomicPtr<Set>,
    returned: AtomicPtr<Set>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // both sides are gone: nobody else can touch the slots
        let n = self.next.swap(ptr::null_mut(), Ordering::Acquire);
        if !n.is_null() {
            drop(unsafe { Box::from_raw(n) });
        }
        free_stack(self.returned.swap(ptr::null_mut(), Ordering::Acquire));
    }
}

fn free_stack(mut p: *mut Set) {
    while !p.is_null() {
        // SAFETY: every pointer on the stack came from `Box::into_raw` in `push_returned` and is owned by the stack.
        let b = unsafe { Box::from_raw(p) };
        p = b.link;
    }
}

/// The audio-thread side. Never allocates, locks, frees or calls the system in `process`.
pub struct Engine {
    shared: Arc<Shared>,
    channels: usize,
    lfe: Option<usize>,
    side_ok: bool,
    max_frames: usize,
    /// The program playing now (while a fade runs: the one being faded in).
    cur: Box<Set>,
    /// While a fade runs: the program being faded out.
    old: Option<Box<Set>>,
    fade_len: usize,
    fade_pos: usize,
    /// Weight of the new set at each frame of a fade; the old one's is 1 minus it.
    fade_table: Vec<f64>,
    // scratch, one lane per channel
    inp: Vec<f64>,
    out_old: Vec<f64>,
    out_new: Vec<f64>,
    dry: Vec<f64>,
}

/// The other side: designs a program for the engine's rate and hands it over without blocking the audio thread.
pub struct Control {
    shared: Arc<Shared>,
    rate: f64,
    channels: usize,
}

/// Builds an engine for one stream format. Everything `process` needs is allocated here. `lfe` is the index of the
/// low-frequency channel, which only the preamp touches. Starts as `Program::flat()`.
pub fn engine(rate: f64, channels: usize, lfe: Option<usize>, max_frames: usize) -> (Engine, Control) {
    let channels = channels.max(1);
    let rate = if rate.is_finite() && rate > 0.0 { rate } else { 48000.0 };
    let shared = Arc::new(Shared { next: AtomicPtr::new(ptr::null_mut()), returned: AtomicPtr::new(ptr::null_mut()) });
    let fade_len = ((rate * FADE_SECONDS).round() as usize).max(1);
    // raised cosine: the new set's weight rises 0 -> 1 with zero slope at both ends; old = 1 - new, so the weights sum to 1
    let fade_table = (0..fade_len).map(|i| 0.5 * (1.0 - (std::f64::consts::PI * (i + 1) as f64 / fade_len as f64).cos())).collect();
    let lane = || vec![0.0; channels];
    let e = Engine {
        shared: shared.clone(),
        channels,
        lfe: lfe.filter(|&l| l < channels),
        // the side filters work on channels 0 and 1; if one of those is the LFE there is no stereo pair to speak of
        side_ok: channels >= 2 && lfe.is_none_or(|l| l > 1),
        max_frames: max_frames.max(1),
        cur: Box::new(Set::new(&Program::flat(), rate, channels)),
        old: None,
        fade_len,
        fade_pos: 0,
        fade_table,
        inp: lane(),
        out_old: lane(),
        out_new: lane(),
        dry: lane(),
    };
    (e, Control { shared, rate, channels })
}

/// Flush-to-zero and denormals-are-zero for the span of one `process` call, the caller's setting restored on exit
/// (audiodg's other code must not see our mode). A denormal in a long filter tail costs 100 times a normal number.
struct FpGuard {
    #[cfg(target_arch = "x86_64")]
    saved: u32,
    #[cfg(target_arch = "aarch64")]
    saved: u64,
}

impl FpGuard {
    #[inline]
    #[allow(deprecated)]
    fn new() -> FpGuard {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: reads and writes MXCSR, which exists on every x86-64 CPU; only the FTZ (bit 15) and DAZ (bit 6) bits change.
        unsafe {
            use core::arch::x86_64::{_mm_getcsr, _mm_setcsr};
            let saved = _mm_getcsr();
            _mm_setcsr(saved | 0x8040);
            FpGuard { saved }
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: reads and writes FPCR, always present on aarch64; only FZ (bit 24) changes.
        unsafe {
            let saved: u64;
            core::arch::asm!("mrs {0}, fpcr", out(reg) saved, options(nomem, nostack, preserves_flags));
            core::arch::asm!("msr fpcr, {0}", in(reg) saved | (1 << 24), options(nomem, nostack));
            FpGuard { saved }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        FpGuard {}
    }
}

impl Drop for FpGuard {
    #[inline]
    #[allow(deprecated)]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: puts back the value read in `new`.
        unsafe {
            core::arch::x86_64::_mm_setcsr(self.saved);
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: puts back the value read in `new`.
        unsafe {
            core::arch::asm!("msr fpcr, {0}", in(reg) self.saved, options(nomem, nostack));
        }
    }
}

impl Engine {
    /// Processes `io` in place: interleaved f32, `io.len() / channels` frames, at most `max_frames`. Picks up a program
    /// handed over by `Control::set` at the start of the call and crossfades into it. More frames than `max_frames` are
    /// processed in pieces; a trailing partial frame is left as it is.
    pub fn process(&mut self, io: &mut [f32]) {
        self.take_new();
        if self.old.is_none() && self.cur.mode == Mode::Flat {
            return; // bit-identical: not even converted to f64 and back
        }
        let _fp = FpGuard::new();
        let n = self.channels;
        let whole = io.len() / n * n;
        for piece in io[..whole].chunks_mut(self.max_frames * n) {
            self.run(piece);
        }
        self.sanitize();
    }

    /// Clears the filters' memory (after a gap in the stream). Keeps the program.
    pub fn reset(&mut self) {
        self.cur.clear_state();
        if let Some(o) = self.old.as_mut() {
            o.clear_state();
        }
    }

    /// True when nothing is going to change the sound by itself: no fade running, none waiting, and the mode is not
    /// `Delta` (which makes sound out of nothing but a filter's tail). The DLL skips silent buffers only then.
    pub fn settled(&self) -> bool {
        self.old.is_none() && self.cur.mode != Mode::Delta && self.shared.next.load(Ordering::Relaxed).is_null()
    }

    /// Length of a crossfade in frames: `round(rate * 0.010)`.
    pub fn fade_frames(&self) -> usize {
        self.fade_len
    }

    /// Picks up a program from `Control`, if one is waiting.
    fn take_new(&mut self) {
        let p = self.shared.next.swap(ptr::null_mut(), Ordering::AcqRel);
        if p.is_null() {
            return;
        }
        // SAFETY: the swap made this pointer ours alone; it came from `Box::into_raw` in `Control::set`.
        let mut new = unsafe { Box::from_raw(p) };
        new.adopt_state(&self.cur);
        let prev = std::mem::replace(&mut self.cur, new);
        if self.old.is_some() {
            // A set during a running fade: the fade goes on, now into the newest. The one it was heading for is done with.
            self.push_returned(prev);
        } else {
            self.old = Some(prev);
            self.fade_pos = 0;
        }
    }

    fn push_returned(&self, set: Box<Set>) {
        let raw = Box::into_raw(set);
        let mut head = self.shared.returned.load(Ordering::Relaxed);
        loop {
            // SAFETY: `raw` is ours until the compare-exchange publishes it.
            unsafe { (*raw).link = head };
            match self.shared.returned.compare_exchange_weak(head, raw, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(h) => head = h,
            }
        }
    }

    fn run(&mut self, piece: &mut [f32]) {
        let n = self.channels;
        let mut frames = piece.chunks_exact_mut(n);
        if let Some(old) = self.old.as_deref_mut() {
            let left = self.fade_len - self.fade_pos;
            for f in frames.by_ref().take(left) {
                for (x, s) in self.inp.iter_mut().zip(f.iter()) {
                    *x = *s as f64;
                }
                old.frame(&self.inp, &mut self.out_old, &mut self.dry, self.lfe, self.side_ok);
                self.cur.frame(&self.inp, &mut self.out_new, &mut self.dry, self.lfe, self.side_ok);
                let w = self.fade_table[self.fade_pos];
                for ((s, o), c) in f.iter_mut().zip(&self.out_old).zip(&self.out_new) {
                    *s = (o * (1.0 - w) + c * w) as f32;
                }
                self.fade_pos += 1;
            }
            if self.fade_pos >= self.fade_len {
                if let Some(done) = self.old.take() {
                    self.push_returned(done);
                }
                self.fade_pos = 0;
            }
        }
        if self.cur.mode == Mode::Flat {
            return; // the rest of the piece passes untouched
        }
        for f in frames {
            for (x, s) in self.inp.iter_mut().zip(f.iter()) {
                *x = *s as f64;
            }
            self.cur.frame(&self.inp, &mut self.out_new, &mut self.dry, self.lfe, self.side_ok);
            for (s, o) in f.iter_mut().zip(&self.out_new) {
                *s = *o as f32;
            }
        }
    }

    /// A NaN or an infinity in the input would stay in a recursive filter for ever: forget the memory of a set that has
    /// caught one. (The sum of finite numbers is finite unless something is wrong.)
    fn sanitize(&mut self) {
        let bad = |s: &Set| !(s.z.iter().sum::<f64>() + s.zs.iter().sum::<f64>()).is_finite();
        if bad(&self.cur) {
            self.cur.clear_state();
        }
        if let Some(o) = self.old.as_mut()
            && bad(o)
        {
            o.clear_state();
        }
    }
}

impl Control {
    /// Designs `p` at the engine's rate and hands it over. Never waits for the audio thread; if called again before the
    /// engine took the previous one, the newer replaces it.
    pub fn set(&mut self, p: &Program) {
        let set = Box::into_raw(Box::new(Set::new(p, self.rate, self.channels)));
        let prev = self.shared.next.swap(set, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: the engine did not take it, and the swap made it ours.
            drop(unsafe { Box::from_raw(prev) });
        }
        self.collect();
    }

    /// Frees programs the engine has finished with. Called by `set`, and from time to time by the owner.
    pub fn collect(&mut self) {
        free_stack(self.shared.returned.swap(ptr::null_mut(), Ordering::Acquire));
    }
}
