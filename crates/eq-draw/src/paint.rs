//! Small helpers over tiny-skia, so that the drawing code reads as what it draws.

use tiny_skia::{Color, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform};

/// `0xRRGGBB` with an opacity.
pub fn rgba(hex: u32, a: f32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn solid(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn stops(s: &[(f32, Color)]) -> Vec<GradientStop> {
    s.iter().map(|(at, c)| GradientStop::new(*at, *c)).collect()
}

/// A gradient along the line from one point to the other. Falls back to its first colour when the line has no length.
pub fn linear(from: (f32, f32), to: (f32, f32), s: &[(f32, Color)]) -> Paint<'static> {
    let mut p = solid(s[0].1);
    if let Some(sh) = LinearGradient::new(Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1), stops(s), SpreadMode::Pad, Transform::identity()) {
        p.shader = sh;
    }
    p
}

/// A gradient outward from a centre, as an ellipse with the given radii.
pub fn radial(centre: (f32, f32), radii: (f32, f32), s: &[(f32, Color)]) -> Paint<'static> {
    let mut p = solid(s[s.len() - 1].1);
    let t = Transform::from_row(radii.0.max(0.01), 0.0, 0.0, radii.1.max(0.01), centre.0, centre.1);
    if let Some(sh) = RadialGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, 0.0), 1.0, stops(s), SpreadMode::Pad, t) {
        p.shader = sh;
    }
    p
}

pub fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let k = r * 0.5523; // how far a cubic's handle reaches to stand in for a quarter circle
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}

pub fn circle(cx: f32, cy: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(cx, cy, r.max(0.01))
}

pub fn line(from: (f32, f32), to: (f32, f32)) -> Option<Path> {
    let mut b = PathBuilder::new();
    b.move_to(from.0, from.1);
    b.line_to(to.0, to.1);
    b.finish()
}

/// A round-capped, round-joined stroke of this width.
pub fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() }
}

/// A pixmap of at least one pixel: a layout that has not been measured yet asks for zero.
pub fn pixmap(w: u32, h: u32) -> Pixmap {
    Pixmap::new(w.max(1), h.max(1)).expect("a pixmap of at least 1 x 1")
}

/// The bytes of a drawn pixmap as GPUI wants them: tiny-skia draws premultiplied RGBA, GPUI takes BGRA with the alpha
/// not yet multiplied in. Returns width, height, bytes.
pub fn to_bgra(p: Pixmap) -> (u32, u32, Vec<u8>) {
    let (w, h) = (p.width(), p.height());
    let mut data = p.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
        px.swap(0, 2);
    }
    (w, h, data)
}

/// Takes colour out and darkens, in place: how the stage and cards look while the tone is switched off.
pub fn dim(p: &mut Pixmap, amount: f32) {
    let a = amount.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let (keep, bright) = (1.0 - 0.75 * a, 1.0 - 0.2 * a);
    for px in p.data_mut().chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let grey = 0.299 * r + 0.587 * g + 0.114 * b;
        for (i, v) in [r, g, b].into_iter().enumerate() {
            px[i] = ((grey + (v - grey) * keep) * bright).clamp(0.0, px[3] as f32) as u8;
        }
    }
}
