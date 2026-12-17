//! What rustyeq needs from Windows: Equalizer APO's folder, and a sound device to play test tones on.

pub mod apo;
pub mod devices;
pub mod loopback;
pub mod player;
#[cfg(test)]
mod bench;

pub use apo::{Apo, Owner, WriteError, output_sample_rate};
pub use loopback::Loopback;
pub use player::TonePlayer;
