//! Draws every layer onto one sheet, laid out roughly as the window is, for comparing with docs/design/mockup.html by eye:
//! `cargo run -p eq-draw --example sheet` writes target/sheet.png (at 100 %) and target/sheet-150.png (at 150 %).

use eq_core::speaker::builtin;
use eq_core::tone::Tone;
use eq_draw::*;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

fn put(sheet: &mut Pixmap, x: f32, y: f32, layer: &Pixmap) {
    sheet.draw_pixmap(x.round() as i32, y.round() as i32, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

fn sheet(s: f32) -> Pixmap {
    let px = |v: f32| (v * s).round() as u32;
    let mut sheet = render_window(px(1060.0), px(660.0), 0.3);
    let sp = builtin().remove(0);
    let tone = Tone::owners();
    let chain = tone.chain(Some(&sp));
    let dots: Vec<(f32, f32, Dot)> = tone
        .bands
        .iter()
        .map(|b| {
            let kind = if b.role.is_some() { Dot::Knob } else if b.gain_db < 0.0 { Dot::Cut } else { Dot::User };
            (b.freq, chain.gain_db(b.freq as f64, 48000.0) as f32, kind)
        })
        .collect();
    let model = StageModel { chain: &chain, fs: 48000.0, limit_hz: sp.f10_hz, dots: &dots, probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: None };

    // header: two glass pills and the power button
    put(&mut sheet, 640.0 * s, 24.0 * s, &render_pill(px(170.0), px(40.0), s, Pill::Glass));
    put(&mut sheet, 820.0 * s, 24.0 * s, &render_pill(px(160.0), px(40.0), s, Pill::Glass));
    put(&mut sheet, 988.0 * s, 22.0 * s, &render_pill(px(46.0), px(46.0), s, Pill::Power));
    // the stage
    put(&mut sheet, 26.0 * s, 82.0 * s, &render_stage(&model, px(1008.0), px(312.0), s));
    // three cards with their controls
    for (i, card) in [Card::Bass, Card::Treble, Card::Width].into_iter().enumerate() {
        let x = (26.0 + 341.0 * i as f32) * s;
        put(&mut sheet, x, 408.0 * s, &render_card(card, px(326.0), px(164.0), s));
        put(&mut sheet, x + 16.0 * s, 458.0 * s, &render_pill(px(44.0), px(44.0), s, Pill::Step));
        put(&mut sheet, x + 266.0 * s, 458.0 * s, &render_pill(px(44.0), px(44.0), s, Pill::Step));
        if card == Card::Width {
            put(&mut sheet, x + 97.0 * s, 434.0 * s, &render_discs(0.67, 0.1, px(132.0), px(92.0)));
        } else {
            put(&mut sheet, x + 117.0 * s, 434.0 * s, &render_dial(if card == Card::Bass { 0.75 } else { 0.5 }, px(92.0)));
        }
    }
    // footer: delta off and on, the test button
    put(&mut sheet, 560.0 * s, 592.0 * s, &render_pill(px(118.0), px(48.0), s, Pill::Glossy));
    put(&mut sheet, 690.0 * s, 592.0 * s, &render_pill(px(118.0), px(48.0), s, Pill::GlossyOn));
    put(&mut sheet, 818.0 * s, 592.0 * s, &render_pill(px(216.0), px(48.0), s, Pill::Glossy));
    put(&mut sheet, 26.0 * s, 594.0 * s, &render_pill(px(46.0), px(46.0), s, Pill::PowerOff));
    sheet
}

fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    std::fs::create_dir_all(&dir).unwrap();
    sheet(1.0).save_png(dir.join("sheet.png")).unwrap();
    sheet(1.5).save_png(dir.join("sheet-150.png")).unwrap();
    println!("wrote sheet.png and sheet-150.png to {}", dir.display());
}
