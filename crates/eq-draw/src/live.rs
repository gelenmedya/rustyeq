//! The sound that is playing, drawn behind the curve as a lit landscape: the newest look in front, older ones sliding
//! back and up behind it, each hiding what lies behind its own ridge. In front, what went in and what comes out are two
//! ridges in two colours, and the part the tone raises by 3 dB or more stands out as a raised yellow band.
//!
//! This is redrawn many times a second, so it is drawn cheaply: no clip mask (nothing here reaches the stage's round
//! corners), one fill for each ridge's body, and no smoothing of the body's edge, which the ridge's line covers.

use eq_core::chain::Response;
use tiny_skia::{Color, FillRule, Path, PathBuilder, Pixmap, Transform};

use crate::paint::{linear, rgba, solid, stroke};
use crate::palette::*;
use crate::plot::x_of;
use crate::stage::Live;

/// The levels the landscape spans, in dB relative to full scale.
const TOP_DB: f32 = -6.0;
const BOTTOM_DB: f32 = -78.0;
/// No more looks than this are drawn, however many are handed in.
const ROWS_MAX: usize = 14;
/// A ridge this much above what went in is "raised by the tone".
const RAISED_DB: f32 = 3.0;
/// The landscape's floor sits this far above the stage's bottom edge (room for the frequency labels).
const FLOOR_PX: f32 = 26.0;
/// How much of the stage's height the loudest sound reaches, in the front row.
const REACH: f32 = 0.56;
/// Each look further back is this much higher up, narrower and lower.
const STEP_UP_PX: f32 = 9.0;
const STEP_NARROW: f32 = 0.028;
const STEP_LOW: f32 = 0.015;

/// Where a level at a frequency lands in the look `back` steps behind the front one. `back` need not be whole: between
/// two keeps the older looks are on their way from one step to the next.
struct Place {
    w: f32,
    h: f32,
    s: f32,
}

impl Place {
    fn floor(&self, back: f32) -> f32 {
        self.h - (FLOOR_PX + STEP_UP_PX * back) * self.s
    }

    fn x(&self, hz: f32, back: f32) -> f32 {
        let centre = self.w / 2.0;
        centre + (x_of(hz, self.w) - centre) * (1.0 - STEP_NARROW * back)
    }

    fn y(&self, db: f32, back: f32) -> f32 {
        let level = if db.is_finite() { ((db - BOTTOM_DB) / (TOP_DB - BOTTOM_DB)).clamp(0.0, 1.0) } else { 0.0 };
        self.floor(back) - level * REACH * self.h * (1.0 - STEP_LOW * back)
    }
}

/// One colour laid over another, as the single colour that looks the same.
fn over(top: Color, under: Color) -> Color {
    let a = top.alpha() + under.alpha() * (1.0 - top.alpha());
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, u: f32| ((t * top.alpha() + u * under.alpha() * (1.0 - top.alpha())) / a).clamp(0.0, 1.0);
    Color::from_rgba(mix(top.red(), under.red()), mix(top.green(), under.green()), mix(top.blue(), under.blue()), a.clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
}

/// A soft line through the points: each point pulls the line towards it without a corner.
fn smooth(b: &mut PathBuilder, pts: &[(f32, f32)], start: bool) {
    let Some(first) = pts.first() else { return };
    if start {
        b.move_to(first.0, first.1);
    } else {
        b.line_to(first.0, first.1);
    }
    for pair in pts.windows(2) {
        let mid = ((pair[0].0 + pair[1].0) / 2.0, (pair[0].1 + pair[1].1) / 2.0);
        b.quad_to(pair[0].0, pair[0].1, mid.0, mid.1);
    }
    if let Some(last) = pts.last() {
        b.line_to(last.0, last.1);
    }
}

/// The landscape is worked out on columns this far apart.
const COLUMN_PX: f32 = 3.0;
/// How many straight pieces stand for each bend of the soft line.
const PIECES: usize = 4;

/// The soft line through the points (the one `smooth` draws) as a height at each of the picture's columns `xs`; NaN
/// where the line does not reach. The points' x must rise.
fn heights(pts: &[(f32, f32)], xs: &[f32]) -> Vec<f32> {
    let mut out = vec![f32::NAN; xs.len()];
    if pts.len() < 2 {
        return out;
    }
    let mut dense: Vec<(f32, f32)> = Vec::with_capacity(pts.len() * PIECES + 2);
    dense.push(pts[0]);
    let mut from = pts[0];
    for pair in pts.windows(2) {
        let (ctrl, to) = (pair[0], ((pair[0].0 + pair[1].0) / 2.0, (pair[0].1 + pair[1].1) / 2.0));
        for i in 1..=PIECES {
            let t = i as f32 / PIECES as f32;
            let u = 1.0 - t;
            dense.push((u * u * from.0 + 2.0 * u * t * ctrl.0 + t * t * to.0, u * u * from.1 + 2.0 * u * t * ctrl.1 + t * t * to.1));
        }
        from = to;
    }
    dense.push(pts[pts.len() - 1]);
    let (first, last) = (dense[0].0, dense[dense.len() - 1].0);
    let mut i = 0;
    for (j, x) in xs.iter().enumerate() {
        if !(*x >= first && *x <= last) {
            continue;
        }
        while i + 2 < dense.len() && dense[i + 1].0 < *x {
            i += 1;
        }
        let (a, b) = (dense[i], dense[i + 1]);
        let span = b.0 - a.0;
        out[j] = if span > 1e-6 { a.1 + (b.1 - a.1) * ((*x - a.0) / span).clamp(0.0, 1.0) } else { a.1.min(b.1) };
    }
    out
}

/// The ridge as a line, and as the shape between it and the floor.
fn ridge(pts: &[(f32, f32)], floor: f32) -> Option<(Path, Path)> {
    let (first, last) = (pts.first()?, pts.last()?);
    let mut line = PathBuilder::new();
    smooth(&mut line, pts, true);
    let mut body = PathBuilder::new();
    body.move_to(first.0, floor);
    smooth(&mut body, pts, false);
    body.line_to(last.0, floor);
    body.close();
    Some((line.finish()?, body.finish()?))
}

pub(crate) fn draw(p: &mut Pixmap, live: &Live, response: &Response, w: f32, h: f32, s: f32) {
    let bands = live.centres.len();
    if bands < 2 {
        return;
    }
    let (place, id) = (Place { w, h, s }, Transform::identity());
    let gain: Vec<f32> = live.centres.iter().map(|hz| if live.has_input { (response.gain_db(*hz as f64) + response.pre_gain_db(*hz as f64)) as f32 } else { 0.0 }).collect();
    let rows: Vec<&Vec<f32>> = live.rows.iter().filter(|r| r.len() == bands).take(ROWS_MAX).collect();
    // the front look stays in front; the kept ones behind it are `phase` of a step further on their way back
    let phase = if live.phase.is_finite() { live.phase.clamp(0.0, 1.0) } else { 0.0 };
    let step_of = |k: usize| if k == 0 { 0.0 } else { (k - 1) as f32 + phase };
    let coal = rgba(COAL, 0.92);

    // Front to back, each look painted only where no nearer one stands in front of it: `horizon` is, column by column,
    // the highest ridge so far. Painting back to front and letting the nearer cover the farther looks the same and
    // costs many times more (measured: 8.8 ms against this at 1008x312), since most of every far body is hidden.
    let columns = ((w / (COLUMN_PX * s)).ceil() as usize).clamp(1, 4096) + 1;
    let xs: Vec<f32> = (0..columns).map(|j| w * j as f32 / (columns - 1) as f32).collect();
    let mut horizon = vec![f32::INFINITY; columns];
    let mut lines: Vec<(Path, Color, f32)> = Vec::new();
    for (k, row) in rows.iter().enumerate() {
        let back = step_of(k);
        let floor = place.floor(back);
        let out: Vec<(f32, f32)> = (0..bands).map(|i| (place.x(live.centres[i], back), place.y(row[i] + gain[i], back))).collect();
        let ys = heights(&out, &xs);
        let near = (1.0 - back / ROWS_MAX as f32).max(0.0).powf(1.5); // 1 in front, fading with distance
        // the body: from the ridge down to its own floor or to whatever stands in front, whichever comes first
        let bottoms: Vec<f32> = horizon.iter().map(|hz| hz.min(floor)).collect();
        let tops: Vec<f32> = ys.iter().zip(&bottoms).map(|(y, b)| if y.is_finite() { y.min(*b) } else { *b }).collect();
        if tops.iter().zip(&bottoms).any(|(t, b)| b - t > 0.01) {
            let mut body = PathBuilder::new();
            body.move_to(xs[0], tops[0]);
            for j in 1..columns {
                body.line_to(xs[j], tops[j]);
            }
            for j in (0..columns).rev() {
                body.line_to(xs[j], bottoms[j]);
            }
            body.close();
            if let Some(body) = body.finish() {
                // a nearly solid dark body with the light on it
                let top = floor - REACH * h;
                let mut lit = linear(
                    (0.0, top),
                    (0.0, floor),
                    &[(0.0, over(rgba(FLAME, 0.85 * near), coal)), (0.55, over(rgba(EMBER, 0.45 * near), coal)), (1.0, over(rgba(WINE, 0.1 * near), coal))],
                );
                lit.anti_alias = false; // its upper edge is under the ridge's line
                p.fill_path(&body, &lit, FillRule::Winding, id, None);
            }
        }
        // the ridge's line, where it shows above everything nearer
        let mut line = PathBuilder::new();
        let mut drawing = false;
        for j in 0..columns {
            if ys[j].is_finite() && ys[j] < horizon[j] {
                if drawing {
                    line.line_to(xs[j], ys[j]);
                } else {
                    line.move_to(xs[j], ys[j]);
                    drawing = true;
                }
            } else {
                drawing = false;
            }
        }
        if let Some(line) = line.finish() {
            lines.push((line, rgba(FLAME, 0.35 + 0.65 * near), (if k == 0 { 2.0 } else { 1.0 }) * s));
        }
        for (hz, y) in horizon.iter_mut().zip(&ys) {
            if y.is_finite() {
                *hz = hz.min(*y);
            }
        }
    }
    // the lines last, the farthest first, so that no body paints over a nearer line's edge
    for (line, colour, width) in lines.iter().rev() {
        p.stroke_path(line, &solid(*colour), &stroke(*width), id, None);
    }

    let Some(now) = rows.first().filter(|_| live.has_input) else { return };
    let inp: Vec<(f32, f32)> = (0..bands).map(|i| (place.x(live.centres[i], 0.0), place.y(now[i], 0.0))).collect();
    let out: Vec<(f32, f32)> = (0..bands).map(|i| (place.x(live.centres[i], 0.0), place.y(now[i] + gain[i], 0.0))).collect();

    // the raised part: every run of bands the tone lifts by 3 dB or more, as a slab between the two ridges with a side
    // face behind it, so that it reads as standing proud of the rest
    let mut i = 0;
    while i < bands {
        if gain[i] < RAISED_DB {
            i += 1;
            continue;
        }
        let from = i;
        while i < bands && gain[i] >= RAISED_DB {
            i += 1;
        }
        let (a, b) = (from.saturating_sub(1), i.min(bands - 1));
        let mut slab = PathBuilder::new();
        smooth(&mut slab, &out[a..=b], true);
        let back_along: Vec<(f32, f32)> = inp[a..=b].iter().rev().copied().collect();
        smooth(&mut slab, &back_along, false);
        slab.close();
        let Some(slab) = slab.finish() else { continue };
        let lift = Transform::from_translate(5.0 * s, -4.0 * s);
        p.fill_path(&slab, &solid(rgba(0x9a5a00, 0.9)), FillRule::Winding, lift, None);
        p.fill_path(&slab, &solid(rgba(YOLK, 0.94)), FillRule::Winding, id, None);
        p.stroke_path(&slab, &solid(rgba(0xfff0b0, 0.9)), &stroke(1.0 * s), id, None);
    }

    // what went in: a second ridge in its own colour, over everything, so it shows inside the output and above it
    if let Some((line, body)) = ridge(&inp, place.floor(0.0)) {
        p.fill_path(&body, &solid(rgba(PLUM, 0.22)), FillRule::Winding, id, None);
        p.stroke_path(&line, &solid(rgba(0xff8ad0, 0.95)), &stroke(1.6 * s), id, None);
    }
}
