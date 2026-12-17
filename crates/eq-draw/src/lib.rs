//! The look of rustyeq, drawn into pixmaps: the curve's stage, the dials, the discs, the surfaces.
//! Nothing here knows about a window, so the look can be tested and looked at (`cargo run -p eq-draw --example sheet`).
//! All sizes are in physical pixels; `scale` multiplies line widths and radii for a scaled display.

pub mod backdrop;
pub mod controls;
mod live;
mod paint;
pub mod palette;
pub mod plot;
pub mod stage;
#[cfg(test)]
mod tests;

pub use backdrop::{Card, Pill, ember_origin, ember_size, render_backdrop, render_card, render_ember, render_pill, render_window};
pub use controls::{render_dial, render_discs};
pub use paint::{dim, to_bgra};
pub use plot::{F_MAX, F_MIN, G_MAX, PAD_Y, db_at, hz_at, x_of, y_of};
pub use stage::{Dot, Live, StageModel, render_live, render_stage, render_stage_front, render_stage_ground};
