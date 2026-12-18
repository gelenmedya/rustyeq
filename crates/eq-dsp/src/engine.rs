//! The real-time engine. `Engine` lives on the audio thread; `Control` on any other thread. Contract: docs/ENGINE.md,
//! "The engine".

use crate::program::Program;

/// The audio-thread side. Never allocates, locks, frees or calls the system in `process`.
pub struct Engine {}

/// The other side: designs a program for the engine's rate and hands it over without blocking the audio thread.
pub struct Control {}

/// Builds an engine for one stream format. Everything `process` needs is allocated here. `lfe` is the index of the
/// low-frequency channel, which only the preamp touches. Starts as `Program::flat()`.
pub fn engine(rate: f64, channels: usize, lfe: Option<usize>, max_frames: usize) -> (Engine, Control) {
    todo!("{rate} {channels} {lfe:?} {max_frames}")
}

impl Engine {
    /// Processes `io` in place: interleaved f32, `io.len() / channels` frames, at most `max_frames`. Picks up a program
    /// handed over by `Control::set` at the start of the call and crossfades into it.
    pub fn process(&mut self, io: &mut [f32]) {
        todo!("{}", io.len())
    }

    /// Clears the filters' memory (after a gap in the stream). Keeps the program.
    pub fn reset(&mut self) {
        todo!()
    }
}

impl Control {
    /// Designs `p` at the engine's rate and hands it over. Never waits for the audio thread; if called again before the
    /// engine took the previous one, the newer replaces it.
    pub fn set(&mut self, p: &Program) {
        todo!("{p:?}")
    }

    /// Frees programs the engine has finished with. Called by `set`, and from time to time by the owner.
    pub fn collect(&mut self) {
        todo!()
    }
}
