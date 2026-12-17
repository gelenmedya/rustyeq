//! Draws the stage with a made-up sound on it, for looking at the live landscape: `cargo run -p eq-draw --example live`
//! writes target/live.png.

use eq_core::speaker::builtin;
use eq_core::tone::Tone;
use eq_draw::*;

fn main() {
    let sp = builtin().remove(0);
    let chain = Tone::owners().chain(Some(&sp));
    let centres: Vec<f32> = (0..64).map(|i| 20.0 * 1000f32.powf((i as f32 + 0.5) / 64.0)).collect();
    // something like music: strong bass falling away to the top, with a few peaks that move from look to look
    let rows: Vec<Vec<f32>> = (0..12)
        .map(|back| {
            centres
                .iter()
                .enumerate()
                .map(|(i, hz)| {
                    let tilt = -18.0 - 9.0 * (hz / 60.0).log2().max(0.0) * 0.55;
                    let beat = 9.0 * ((i as f32 * 0.55 + back as f32 * 0.9).sin() * (i as f32 * 0.17 - back as f32 * 0.4).cos());
                    let kick = if (45.0..75.0).contains(hz) { 8.0 * ((back as f32) * 1.3).cos() } else { 0.0 };
                    tilt + beat + kick
                })
                .collect()
        })
        .collect();
    let model = StageModel { chain: &chain, fs: 48000.0, limit_hz: sp.f10_hz, dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: Some(Live { centres: &centres, rows: &rows, has_input: true, phase: 0.4 }) };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    render_stage(&model, 1008, 312, 1.0).save_png(dir.join("live.png")).unwrap();
    println!("wrote live.png");
}
