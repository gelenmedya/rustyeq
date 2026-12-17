//! The moving parts of the cards: a dial whose arc shows how far a knob is turned, and the two discs that part with the width.

use tiny_skia::{BlendMode, FillRule, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::paint::{circle, line, linear, pixmap, radial, rgba, solid, stroke};
use crate::palette::*;

/// The dial is designed at this size; everything scales from it.
const DIAL: f32 = 92.0;

/// A dark well, a faint track, a glowing arc clockwise from twelve o'clock for `fraction` of the circle, and the white
/// centre the value is written on.
pub fn render_dial(fraction: f32, size: u32) -> Pixmap {
    let mut p = pixmap(size, size);
    let (c, k, id) = (p.width() as f32 / 2.0, p.width() as f32 / DIAL, Transform::identity());
    if let Some(well) = circle(c, c, c) {
        p.fill_path(&well, &solid(rgba(0x120203, 1.0)), FillRule::Winding, id, None);
    }
    if let Some(halo) = circle(c, c, 36.0 * k) {
        let glow = radial((c, c), (36.0 * k, 36.0 * k), &[(0.0, rgba(0xff6e32, 0.75)), (29.0 / 36.0, rgba(0xff6e32, 0.75)), (1.0, rgba(0xff6e32, 0.0))]);
        p.fill_path(&halo, &glow, FillRule::Winding, id, None);
    }
    if let Some(track) = circle(c, c, 40.0 * k) {
        p.stroke_path(&track, &solid(rgba(WHITE, 0.1)), &stroke(5.0 * k), id, None);
    }
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    if f > 0.002 {
        let steps = ((f * 120.0).ceil() as usize).max(1);
        let mut arc = PathBuilder::new();
        for i in 0..=steps {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * f * i as f32 / steps as f32;
            let (x, y) = (c + 40.0 * k * a.cos(), c + 40.0 * k * a.sin());
            if i == 0 { arc.move_to(x, y) } else { arc.line_to(x, y) }
        }
        if let Some(arc) = arc.finish() {
            p.stroke_path(&arc, &solid(rgba(0xff5a1e, 0.3)), &stroke(11.0 * k), id, None);
            let heat = linear((0.0, 0.0), (p.width() as f32, 0.0), &[(0.0, rgba(YOLK, 1.0)), (0.45, rgba(FLAME, 1.0)), (1.0, rgba(PINK, 1.0))]);
            p.stroke_path(&arc, &heat, &stroke(5.0 * k), id, None);
        }
    }
    if let Some(face) = circle(c, c, 29.0 * k) {
        p.fill_path(&face, &solid(rgba(WHITE, 1.0)), FillRule::Winding, id, None);
    }
    p
}

/// One disc of the pair: red rim, yellow body, dark spindle hole, and a tick that shows it turning.
fn disc(r: f32, turn: f32) -> Pixmap {
    let size = (r * 2.5).ceil() as u32;
    let mut p = pixmap(size, size);
    let (c, id) = (p.width() as f32 / 2.0, Transform::identity());
    if let Some(halo) = circle(c, c, r * 1.25) {
        // only a rim of light outside the disc: a filled halo would show through where the two discs overlap
        let glow = radial((c, c), (r * 1.25, r * 1.25), &[(0.0, rgba(0xff3c1e, 0.0)), (0.78, rgba(0xff3c1e, 0.0)), (0.8, rgba(0xff3c1e, 0.45)), (1.0, rgba(0xff3c1e, 0.0))]);
        p.fill_path(&halo, &glow, FillRule::Winding, id, None);
    }
    for (radius, colour) in [(r, 0xe8262c), (r * 0.65, YOLK), (r * 0.185, 0x1a0406)] {
        if let Some(ring) = circle(c, c, radius) {
            p.fill_path(&ring, &solid(rgba(colour, 1.0)), FillRule::Winding, id, None);
        }
    }
    let a = std::f32::consts::TAU * turn - std::f32::consts::FRAC_PI_2;
    if let Some(tick) = line((c + r * 0.72 * a.cos(), c + r * 0.72 * a.sin()), (c + r * 0.92 * a.cos(), c + r * 0.92 * a.sin())) {
        p.stroke_path(&tick, &solid(rgba(BLACK, 0.35)), &stroke((r * 0.05).max(1.0)), id, None);
    }
    p
}

/// Two discs, one over the other at `width_fraction` 0 and side by side at 1. `turn` is how far round they are, 0 to 1.
pub fn render_discs(width_fraction: f32, turn: f32, w: u32, h: u32) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    let k = hf / DIAL;
    let f = if width_fraction.is_finite() { width_fraction.clamp(0.0, 1.0) } else { 0.0 };
    let one = disc(40.0 * k, if turn.is_finite() { turn.rem_euclid(1.0) } else { 0.0 });
    let half = one.width() as f32 / 2.0;
    for (side, blend) in [(-1.0, BlendMode::SourceOver), (1.0, BlendMode::Screen)] {
        let x = wf / 2.0 + side * 26.0 * k * f - half;
        let paint = PixmapPaint { blend_mode: blend, ..PixmapPaint::default() };
        p.draw_pixmap(x.round() as i32, (hf / 2.0 - half).round() as i32, one.as_ref(), &paint, Transform::identity(), None);
    }
    p
}
