//! The surfaces everything else sits on: the window's ember-lit dark, the cards, the pills and buttons.

use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, Rect, Transform};

use crate::paint::{linear, pixmap, radial, rgba, round_rect, solid, stroke};
use crate::palette::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Card {
    Bass,
    Treble,
    Width,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pill {
    /// Faint glass, for the pickers in the header and for menus.
    Glass,
    /// The glossy black button.
    Glossy,
    /// The same button switched on: yellow.
    GlossyOn,
    /// The round power button, lit.
    Power,
    PowerOff,
    /// The round - and + of a card.
    Step,
}

/// The whole window's background with its slow ember light at `drift` (0 to 1) along its way: the sum of
/// `render_backdrop` and `render_ember`, for a still picture.
pub fn render_window(w: u32, h: u32, drift: f32) -> Pixmap {
    let mut p = render_backdrop(w, h);
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    let d = if drift.is_finite() { drift.clamp(0.0, 1.0) } else { 0.0 };
    let (ew, eh) = ember_size(wf, hf);
    let ember = render_ember(ew.round() as u32, eh.round() as u32);
    let (x, y) = ember_origin(wf, hf, d);
    p.draw_pixmap(x.round() as i32, y.round() as i32, ember.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
    p
}

/// The size of the ember light for a window of this size.
pub fn ember_size(w: f32, h: f32) -> (f32, f32) {
    (2.0 * 0.38 * 1.6 * w, 2.0 * 0.30 * 1.6 * h)
}

/// Where the ember light's top left corner is at `drift` (0 to 1) along its way across the window.
pub fn ember_origin(w: f32, h: f32, drift: f32) -> (f32, f32) {
    let (ew, eh) = ember_size(w, h);
    let (tx, ty) = (-0.16 + 0.34 * drift, -0.08 + 0.20 * drift);
    (w / 2.0 + 1.6 * w * tx - ew / 2.0, h / 2.0 + 1.6 * h * ty - eh / 2.0)
}

/// The ember light alone, on nothing: a soft oval that the window moves about instead of redrawing its background.
pub fn render_ember(w: u32, h: u32) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    if let Some(all) = Rect::from_xywh(0.0, 0.0, wf, hf) {
        let light = radial((wf / 2.0, hf / 2.0), (wf / 2.0, hf / 2.0), &[(0.0, rgba(FLAME, 0.2)), (0.7, rgba(FLAME, 0.0)), (1.0, rgba(FLAME, 0.0))]);
        p.fill_rect(all, &light, Transform::identity(), None);
    }
    p
}

/// The window's background without the moving light.
pub fn render_backdrop(w: u32, h: u32) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf, id) = (p.width() as f32, p.height() as f32, Transform::identity());
    let Some(all) = Rect::from_xywh(0.0, 0.0, wf, hf) else { return p };

    // a 160 degree gradient, as CSS measures it: mostly downward, leaning right
    let (dx, dy) = (160f32.to_radians().sin(), -160f32.to_radians().cos());
    let half = (wf * dx.abs() + hf * dy.abs()) / 2.0;
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let base = linear((cx - dx * half, cy - dy * half), (cx + dx * half, cy + dy * half), &[(0.0, rgba(0x1a0406, 1.0)), (0.55, rgba(COAL, 1.0)), (1.0, rgba(0x150305, 1.0))]);
    p.fill_rect(all, &base, id, None);

    let top_right = radial((0.82 * wf, 0.08 * hf), (1.2 * wf, 0.9 * hf), &[(0.0, rgba(EMBER, 0.55)), (0.58, rgba(EMBER, 0.0)), (1.0, rgba(EMBER, 0.0))]);
    p.fill_rect(all, &top_right, id, None);
    let bottom_left = radial((0.10 * wf, hf), (0.9 * wf, 0.8 * hf), &[(0.0, rgba(0x78080e, 0.7)), (0.6, rgba(0x78080e, 0.0)), (1.0, rgba(0x78080e, 0.0))]);
    p.fill_rect(all, &bottom_left, id, None);
    p
}

/// A card's body: its colour falling away from the top centre, a light top edge, a dark bottom, and the wedge that points
/// at the dial.
pub fn render_card(card: Card, w: u32, h: u32, scale: f32) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf, s, id) = (p.width() as f32, p.height() as f32, scale.max(0.1), Transform::identity());
    let Some(frame) = round_rect(0.0, 0.0, wf, hf, 28.0 * s) else { return p };
    let Some(mut clip) = Mask::new(p.width(), p.height()) else { return p };
    clip.fill_path(&frame, FillRule::Winding, true, id);
    let Some(all) = Rect::from_xywh(0.0, 0.0, wf, hf) else { return p };

    let [top, mid, deep] = match card {
        Card::Bass => [0xe2531f, 0x8a1408, 0x3a0606],
        Card::Treble => [0xd21f5e, 0x7c0a44, 0x2c0518],
        Card::Width => [EMBER, 0x6d0a10, 0x2a0406],
    };
    let body = radial((wf / 2.0, 0.0), (1.2 * wf, 1.2 * hf), &[(0.0, rgba(top, 1.0)), (0.55, rgba(mid, 1.0)), (1.0, rgba(deep, 1.0))]);
    p.fill_rect(all, &body, id, Some(&clip));
    let shade = linear((0.0, hf - 48.0 * s), (0.0, hf), &[(0.0, rgba(BLACK, 0.0)), (1.0, rgba(BLACK, 0.34))]);
    p.fill_rect(all, &shade, id, Some(&clip));

    let (x0, ww, wh) = (wf / 2.0 - 43.0 * s, 86.0 * s, 46.0 * s);
    let mut wedge = PathBuilder::new();
    wedge.move_to(x0, 0.0);
    wedge.line_to(x0 + ww, 0.0);
    wedge.line_to(x0 + ww * 0.68, wh);
    wedge.line_to(x0 + ww * 0.32, wh);
    wedge.close();
    if let Some(wedge) = wedge.finish() {
        p.fill_path(&wedge, &linear((0.0, 0.0), (0.0, wh), &[(0.0, rgba(BLACK, 0.32)), (1.0, rgba(BLACK, 0.0))]), FillRule::Winding, id, Some(&clip));
    }

    let edge = linear((0.0, 0.0), (0.0, 16.0 * s), &[(0.0, rgba(WHITE, 0.28)), (1.0, rgba(WHITE, 0.0))]);
    p.stroke_path(&frame, &edge, &stroke(1.5 * s), id, Some(&clip));
    p
}

/// A pill or round button filling the whole pixmap, its ends fully round.
/// The sign every power button carries, so that the disc reads as a button: a ring open at the top with a bar in the gap.
fn power_sign(p: &mut Pixmap, colour: tiny_skia::Color, s: f32) {
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    let (cx, cy, r) = (wf / 2.0, hf / 2.0 + 0.5 * s, 0.2 * hf.min(wf));
    let mut pen = stroke(2.4 * s);
    pen.line_cap = tiny_skia::LineCap::Round;
    // the ring: from 38 degrees right of the top, the long way round, to 38 degrees left of it
    let (from, sweep, steps) = (-90.0f32 + 38.0, 360.0f32 - 76.0, 48);
    let mut ring = tiny_skia::PathBuilder::new();
    for i in 0..=steps {
        let a = (from + sweep * i as f32 / steps as f32).to_radians();
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            ring.move_to(x, y);
        } else {
            ring.line_to(x, y);
        }
    }
    if let Some(ring) = ring.finish() {
        p.stroke_path(&ring, &solid(colour), &pen, Transform::identity(), None);
    }
    if let Some(bar) = crate::paint::line((cx, cy - 1.15 * r), (cx, cy - 0.15 * r)) {
        p.stroke_path(&bar, &solid(colour), &pen, Transform::identity(), None);
    }
}

pub fn render_pill(w: u32, h: u32, scale: f32, kind: Pill) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf, s, id) = (p.width() as f32, p.height() as f32, scale.max(0.1), Transform::identity());
    let Some(frame) = round_rect(0.0, 0.0, wf, hf, hf / 2.0) else { return p };
    let Some(mut clip) = Mask::new(p.width(), p.height()) else { return p };
    clip.fill_path(&frame, FillRule::Winding, true, id);
    let down = |stops: &[(f32, tiny_skia::Color)]| linear((0.0, 0.0), (0.0, hf), stops);
    let corner = (wf / 2.0).hypot(0.65 * hf);
    let lit = |a: u32, b: u32, c: u32| radial((wf / 2.0, 0.35 * hf), (corner, corner), &[(0.0, rgba(a, 1.0)), (0.62, rgba(b, 1.0)), (1.0, rgba(c, 1.0))]);

    let (body, highlight) = match kind {
        Pill::Glass => (down(&[(0.0, rgba(WHITE, 0.13)), (1.0, rgba(WHITE, 0.04))]), 0.22),
        Pill::Glossy => (down(&[(0.0, rgba(0x4a4747, 1.0)), (0.34, rgba(0x0c0b0b, 1.0)), (0.7, rgba(BLACK, 1.0)), (1.0, rgba(0x2a2727, 1.0))]), 0.35),
        Pill::GlossyOn => (down(&[(0.0, rgba(0xffd86a, 1.0)), (0.4, rgba(YOLK, 1.0)), (1.0, rgba(0xd98a00, 1.0))]), 0.5),
        Pill::Power => (lit(0xff6a3a, EMBER, 0x5a060a), 0.5),
        Pill::PowerOff => (lit(0x8a8686, 0x4a4747, 0x1c1a1a), 0.25),
        Pill::Step => (solid(rgba(BLACK, 0.18)), 0.0),
    };
    p.fill_path(&frame, &body, FillRule::Winding, id, None);
    if kind == Pill::Glass {
        let shade = down(&[(0.0, rgba(BLACK, 0.0)), (0.6, rgba(BLACK, 0.0)), (1.0, rgba(BLACK, 0.25))]);
        p.fill_path(&frame, &shade, FillRule::Winding, id, None);
    }
    if highlight > 0.0 {
        let edge = linear((0.0, 0.0), (0.0, hf * 0.45), &[(0.0, rgba(WHITE, highlight)), (1.0, rgba(WHITE, 0.0))]);
        p.stroke_path(&frame, &edge, &stroke(1.5 * s), id, Some(&clip));
    }
    if matches!(kind, Pill::Power | Pill::PowerOff) {
        power_sign(&mut p, if kind == Pill::Power { rgba(WHITE, 0.96) } else { rgba(ASH, 0.75) }, s);
    }
    p
}
