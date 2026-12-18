//! The engine's sound path: a tone as text (`program`), its filters designed for a sample rate (`design`), and the
//! real-time engine that runs them (`engine`). No Windows, no allocation on the real-time side. Contract: docs/ENGINE.md.

pub mod design;
pub mod engine;
pub mod program;

pub use design::{Coeffs, Design};
pub use engine::{Control, Engine, engine};
pub use program::{Kind, Mode, ParseError, Program, Stage};
