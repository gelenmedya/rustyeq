//! The stage: the tone's curve as a glowing line with heat under it, on a grid, with the speaker's limit as smoke.

use eq_core::chain::Chain;
use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, Rect, StrokeDash, Transform};

use crate::paint::{circle, dim, line, linear, pixmap, rgba, round_rect, solid, stroke};
use crate::palette::*;
use crate::plot::{F_MAX, F_MIN, G_MAX, x_of, y_of};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dot {
    /// The band a knob turns.
    Knob,
    /// A point the user added.
    User,
    /// A narrow cut, such as a room test suggests.
    Cut,
    /// Marked "gürlüyor" in the room test.
    Boom,
    /// Marked "kayboluyor".
    Vanish,
}

pub struct StageModel<'a> {
    pub chain: &'a Chain,
    pub fs: f64,
    /// Below this the speaker plays nothing useful; smoke covers it.
    pub limit_hz: Option<f32>,
    /// Frequency, gain, kind.
    pub dots: &'a [(f32, f32, Dot)],
    /// Where the test tone is now.
    pub probe_hz: Option<f32>,
    pub delta: bool,
    /// 0 lit, 1 as when the tone is switched off.
    pub dim: f32,
    /// Which of `dots` is the one being edited: it wears a ring.
    pub selected: Option<usize>,
    /// The headphones' measured response as distance from their target (Hz, dB), drawn as a thin line when given.
    pub measured: &'a [(f32, f32)],
    /// The sound that is playing, drawn behind the curve.
    pub live: Option<Live<'a>>,
}

/// What is playing, as levels per band, now and a little while back.
pub struct Live<'a> {
    /// Each band's middle frequency.
    pub centres: &'a [f32],
    /// The sound before the tone, in dB relative to full scale, one level per band: the newest look first, older
    /// ones after it. They are drawn one behind the other.
    pub rows: &'a [Vec<f32>],
    /// False when only what comes out is known (while only the difference is played): then no input is drawn.
    pub has_input: bool,
    /// How far the kept looks (every row but the first) are on their way to the next step back, 0 to 1. The second row
    /// starts out where the first is and slides back from there, so that the landscape flows instead of jumping.
    pub phase: f32,
}

const GRID_HZ: [f32; 8] = [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0];
const GRID_DB: [f32; 5] = [-12.0, -6.0, 0.0, 6.0, 12.0];
const CORNER: f32 = 26.0;
/// One point of the curve every this many pixels.
const STEP_PX: f32 = 2.0;
/// The smoke thins out a little above the limit.
const SMOKE_REACH: f32 = 1.15;

/// The whole stage in one picture: the glass, the playing sound if there is any, and everything in front of it.
/// The app draws the three as layers of their own (`render_stage_ground`, `render_live`, `render_stage_front`), so that
/// only the sound is redrawn while it plays; laid over one another they are this picture.
pub fn render_stage(m: &StageModel, w: u32, h: u32, scale: f32) -> Pixmap {
    let mut p = pixmap(w, h);
    let s = scale.max(0.1);
    ground(&mut p, s);
    if let Some(live) = &m.live {
        let (wf, hf) = (p.width() as f32, p.height() as f32);
        crate::live::draw(&mut p, live, &m.chain.response(m.fs), wf, hf, s);
    }
    front(&mut p, m, s);
    dim(&mut p, m.dim);
    p
}

/// The dark glass the plot sits on, alone.
pub fn render_stage_ground(w: u32, h: u32, scale: f32, dim_amount: f32) -> Pixmap {
    let mut p = pixmap(w, h);
    ground(&mut p, scale.max(0.1));
    dim(&mut p, dim_amount);
    p
}

/// The playing sound alone, on a clear ground.
pub fn render_live(live: &Live, chain: &Chain, fs: f64, w: u32, h: u32, scale: f32, dim_amount: f32) -> Pixmap {
    let mut p = pixmap(w, h);
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    crate::live::draw(&mut p, live, &chain.response(fs), wf, hf, scale.max(0.1));
    dim(&mut p, dim_amount);
    p
}

/// Everything in front of the sound, on a clear ground: grid, curve, smoke, the test tone's place, the points.
/// `m.live` is not looked at.
pub fn render_stage_front(m: &StageModel, w: u32, h: u32, scale: f32) -> Pixmap {
    let mut p = pixmap(w, h);
    front(&mut p, m, scale.max(0.1));
    dim(&mut p, m.dim);
    p
}

fn ground(p: &mut Pixmap, s: f32) {
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    if let Some(frame) = round_rect(0.0, 0.0, wf, hf, CORNER * s) {
        p.fill_path(&frame, &linear((0.0, 0.0), (0.0, hf), &[(0.0, rgba(BLACK, 0.34)), (1.0, rgba(BLACK, 0.12))]), FillRule::Winding, Transform::identity(), None);
    }
}

fn front(p: &mut Pixmap, m: &StageModel, s: f32) {
    let (wf, hf) = (p.width() as f32, p.height() as f32);
    let Some(frame) = round_rect(0.0, 0.0, wf, hf, CORNER * s) else { return };
    let Some(mut clip) = Mask::new(p.width(), p.height()) else { return };
    clip.fill_path(&frame, FillRule::Winding, true, Transform::identity());
    let id = Transform::identity();
    let clamp = |db: f64| (db as f32).clamp(-G_MAX, G_MAX);
    let finite_hz = |hz: f32| hz.is_finite() && (F_MIN..=F_MAX).contains(&hz);
    let response = m.chain.response(m.fs);

    for hz in GRID_HZ {
        if let Some(l) = line((x_of(hz, wf), 0.0), (x_of(hz, wf), hf)) {
            p.stroke_path(&l, &solid(rgba(ASH, 0.09)), &stroke(1.0), id, Some(&clip));
        }
    }
    for db in GRID_DB {
        if let Some(l) = line((0.0, y_of(db, hf)), (wf, y_of(db, hf))) {
            p.stroke_path(&l, &solid(rgba(ASH, if db == 0.0 { 0.3 } else { 0.09 })), &stroke(1.0), id, Some(&clip));
        }
    }

    // what the headphones were measured to do, against their target: a thin plain line
    let mut measured = PathBuilder::new();
    for (i, (hz, db)) in m.measured.iter().filter(|(hz, db)| finite_hz(*hz) && db.is_finite()).enumerate() {
        let (x, y) = (x_of(*hz, wf), y_of(db.clamp(-G_MAX, G_MAX), hf));
        if i == 0 {
            measured.move_to(x, y);
        } else {
            measured.line_to(x, y);
        }
    }
    if let Some(measured) = measured.finish() {
        p.stroke_path(&measured, &solid(rgba(0x7fd4ff, 0.75)), &stroke(1.4 * s), id, Some(&clip));
    }

    // the output device's correction (a headphone's): a quiet dashed line of its own, under the tone's curve
    if !m.chain.pre.is_empty() {
        let n = ((wf / STEP_PX) as usize).max(2);
        let mut pre = PathBuilder::new();
        for i in 0..=n {
            let x = wf * i as f32 / n as f32;
            let hz = (crate::plot::hz_at(x, wf) as f64).min(m.fs / 2.0 - 1.0);
            let y = y_of(clamp(response.pre_gain_db(hz)), hf);
            if i == 0 {
                pre.move_to(x, y);
            } else {
                pre.line_to(x, y);
            }
        }
        if let Some(pre) = pre.finish() {
            let mut dashed = stroke(1.6 * s);
            dashed.dash = StrokeDash::new(vec![7.0 * s, 5.0 * s], 0.0);
            p.stroke_path(&pre, &solid(rgba(ASH, 0.6)), &dashed, id, Some(&clip));
        }
    }

    // the curves, one point every couple of pixels
    let n = ((wf / STEP_PX) as usize).max(2);
    let (mut curve, mut side) = (PathBuilder::new(), PathBuilder::new());
    for i in 0..=n {
        let x = wf * i as f32 / n as f32;
        let hz = (crate::plot::hz_at(x, wf) as f64).min(m.fs / 2.0 - 1.0);
        let (y, ys) = (y_of(clamp(response.gain_db(hz)), hf), y_of(clamp(response.side_gain_db(hz)), hf));
        if i == 0 {
            curve.move_to(x, y);
            side.move_to(x, ys);
        } else {
            curve.line_to(x, y);
            side.line_to(x, ys);
        }
    }
    if let Some(curve) = curve.finish() {
        // heat between the curve and the zero line
        let mut area = PathBuilder::new();
        area.push_path(&curve);
        area.line_to(wf, y_of(0.0, hf));
        area.line_to(0.0, y_of(0.0, hf));
        area.close();
        if let Some(area) = area.finish() {
            let heat = linear((0.0, y_of(12.0, hf)), (0.0, y_of(0.0, hf)), &[(0.0, rgba(0xffb01a, 0.9)), (0.6, rgba(FLAME, 0.5)), (1.0, rgba(EMBER, 0.1))]);
            p.fill_path(&area, &heat, FillRule::Winding, id, Some(&clip));
        }
        if !m.chain.side.is_empty()
            && let Some(side) = side.finish()
        {
            let mut dotted = stroke(1.6 * s);
            dotted.dash = StrokeDash::new(vec![2.0 * s, 7.0 * s], 0.0);
            p.stroke_path(&side, &solid(rgba(YOLK, 0.85)), &dotted, id, Some(&clip));
        }
        // the line glows because it is drawn three times, wide and faint under narrow and full
        for (width, a) in [(14.0, 0.12), (8.0, 0.25), (3.2, 1.0)] {
            let heat = linear((0.0, 0.0), (wf, 0.0), &[(0.0, rgba(YOLK, a)), (0.45, rgba(FLAME, a)), (1.0, rgba(PINK, a))]);
            p.stroke_path(&curve, &heat, &stroke(width * s), id, Some(&clip));
        }
    }

    // smoke where the speaker cannot follow, and a dashed line where it ends
    if let Some(limit) = m.limit_hz.filter(|hz| finite_hz(*hz)) {
        let reach = x_of(limit * SMOKE_REACH, wf);
        if let Some(r) = Rect::from_xywh(0.0, 0.0, reach.max(1.0), hf) {
            let smoke = linear((0.0, 0.0), (reach, 0.0), &[(0.0, rgba(BLACK, 0.82)), (0.7, rgba(BLACK, 0.5)), (1.0, rgba(BLACK, 0.0))]);
            p.fill_rect(r, &smoke, id, Some(&clip));
        }
        if let Some(l) = line((x_of(limit, wf), 0.0), (x_of(limit, wf), hf)) {
            let mut dashed = stroke(1.2 * s);
            dashed.dash = StrokeDash::new(vec![3.0 * s, 5.0 * s], 0.0);
            p.stroke_path(&l, &solid(rgba(YOLK, 0.55)), &dashed, id, Some(&clip));
        }
    }

    if let Some(hz) = m.probe_hz.filter(|hz| finite_hz(*hz))
        && let Some(l) = line((x_of(hz, wf), 0.0), (x_of(hz, wf), hf))
    {
        p.stroke_path(&l, &solid(rgba(ASH, 0.18)), &stroke(7.0 * s), id, Some(&clip));
        p.stroke_path(&l, &solid(rgba(ASH, 0.9)), &stroke(1.5 * s), id, Some(&clip));
    }

    for (n, (hz, db, kind)) in m.dots.iter().enumerate() {
        if !hz.is_finite() || !db.is_finite() {
            continue;
        }
        let (x, y) = (x_of(hz.clamp(F_MIN, F_MAX), wf), y_of(db.clamp(-G_MAX, G_MAX), hf));
        if m.selected == Some(n)
            && let Some(ring) = circle(x, y, 12.0 * s)
        {
            p.fill_path(&ring, &solid(rgba(WHITE, 0.1)), FillRule::Winding, id, Some(&clip));
            p.stroke_path(&ring, &solid(rgba(ASH, 0.95)), &stroke(1.5 * s), id, Some(&clip));
        }
        let mut ring = |r: f32, fill: tiny_skia::Color, edge: tiny_skia::Color, edge_w: f32, glow: Option<u32>| {
            if let (Some(g), Some(halo)) = (glow, circle(x, y, (r + 5.0) * s)) {
                p.fill_path(&halo, &solid(rgba(g, 0.28)), FillRule::Winding, id, Some(&clip));
            }
            if let Some(c) = circle(x, y, r * s) {
                p.fill_path(&c, &solid(fill), FillRule::Winding, id, Some(&clip));
                p.stroke_path(&c, &solid(edge), &stroke(edge_w * s), id, Some(&clip));
            }
        };
        match kind {
            Dot::Knob => ring(6.5, rgba(WHITE, 1.0), rgba(FLAME, 1.0), 3.0, Some(FLAME)),
            Dot::User => ring(5.0, rgba(WHITE, 1.0), rgba(YOLK, 1.0), 2.5, Some(YOLK)),
            Dot::Cut => ring(4.5, rgba(COAL, 1.0), rgba(ASH, 1.0), 1.6, None),
            Dot::Boom => ring(5.0, rgba(YOLK, 1.0), rgba(COAL, 1.0), 1.5, Some(YOLK)),
            Dot::Vanish => ring(5.0, rgba(BLACK, 0.0), rgba(ASH, 0.8), 1.6, None),
        }
    }
}
