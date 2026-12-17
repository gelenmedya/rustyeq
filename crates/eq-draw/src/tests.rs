use eq_core::speaker::builtin;
use eq_core::tone::Tone;
use tiny_skia::Pixmap;

use crate::*;

/// Brightness of a pixel as it is stored (premultiplied), 0 to 1.
fn lum(p: &Pixmap, x: f32, y: f32) -> f32 {
    let c = p.pixel(x as u32, y as u32).unwrap();
    (c.red() as f32 + c.green() as f32 + c.blue() as f32) / 765.0
}

fn alpha(p: &Pixmap, x: f32, y: f32) -> f32 {
    p.pixel(x as u32, y as u32).unwrap().alpha() as f32 / 255.0
}

fn mean_lum(p: &Pixmap) -> f32 {
    p.pixels().iter().map(|c| (c.red() as f32 + c.green() as f32 + c.blue() as f32) / 765.0).sum::<f32>() / p.pixels().len() as f32
}

fn owners_stage(dim: f32, dots: &[(f32, f32, Dot)]) -> Pixmap {
    let sp = builtin().remove(0);
    let c = Tone::owners().chain(Some(&sp));
    render_stage(&StageModel { chain: &c, fs: 48000.0, limit_hz: Some(43.0), dots, probe_hz: None, delta: false, dim, selected: None, measured: &[], live: None }, 1000, 300, 1.0)
}

#[test]
fn a_pixmap_becomes_bgra_with_its_alpha_taken_back_out() {
    let mut p = Pixmap::new(3, 2).unwrap();
    p.pixels_mut()[4] = tiny_skia::PremultipliedColorU8::from_rgba(255, 0, 0, 255).unwrap(); // x 1, y 1: red
    p.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::from_rgba(64, 32, 0, 128).unwrap(); // half-transparent orange, premultiplied
    let (w, h, bgra) = to_bgra(p);
    assert_eq!((w, h, bgra.len()), (3, 2, 24));
    assert_eq!(&bgra[16..20], [0, 0, 255, 255], "blue, green, red, alpha");
    assert_eq!(&bgra[0..4], [0, 64, 128, 128], "alpha taken back out of the colour");
    assert_eq!(&bgra[4..8], [0, 0, 0, 0]);
}

#[test]
fn the_axes_round_trip() {
    for hz in [20.0, 60.0, 1000.0, 20000.0] {
        assert!((hz_at(x_of(hz, 993.0), 993.0) / hz - 1.0).abs() < 1e-4);
    }
    assert_eq!(x_of(20.0, 1000.0), 0.0);
    assert_eq!(x_of(20000.0, 1000.0), 1000.0);
    assert_eq!(y_of(0.0, 300.0), 150.0);
    assert!((db_at(y_of(6.0, 300.0), 300.0) - 6.0).abs() < 1e-4);
}

#[test]
fn the_curve_is_where_the_maths_says() {
    let sp = builtin().remove(0);
    let c = Tone::owners().chain(Some(&sp));
    let p = owners_stage(0.0, &[]);
    let (x, y) = (x_of(50.0, 1000.0), y_of(c.gain_db(50.0, 48000.0) as f32, 300.0));
    assert!(lum(&p, x, y) > 0.55, "the line is bright: {}", lum(&p, x, y));
    assert!(lum(&p, x, y - 40.0) < 0.2, "above it is dark");
    assert!(lum(&p, x, y + 14.0) > lum(&p, x, y - 40.0), "heat under it");
}

#[test]
fn left_of_the_limit_is_smoke() {
    let p = owners_stage(0.0, &[]);
    // smoke is black laid over the stage, so it shows in how opaque a pixel is, not in how bright
    assert!(alpha(&p, x_of(25.0, 1000.0), 280.0) > alpha(&p, x_of(400.0, 1000.0), 280.0) + 0.2);
}

#[test]
fn a_curve_off_the_scale_is_clamped_not_a_panic() {
    let mut t = Tone::owners();
    for b in &mut t.bands {
        b.gain_db = 15.0;
    }
    let c = t.chain(None);
    let m = StageModel { chain: &c, fs: 48000.0, limit_hz: None, dots: &[(5.0, 99.0, Dot::User)], probe_hz: Some(1.0e9), delta: true, dim: 0.5, selected: None, measured: &[], live: None };
    assert_eq!(render_stage(&m, 1000, 300, 1.0).width(), 1000);
    assert_eq!(render_stage(&m, 1, 1, 1.0).height(), 1);
    assert_eq!(render_stage(&m, 0, 0, 3.0).width(), 1, "a zero-sized stage still gives a pixmap");
}

#[test]
fn dimmed_is_darker() {
    assert!(mean_lum(&owners_stage(1.0, &[])) < mean_lum(&owners_stage(0.0, &[])) * 0.9);
}

#[test]
fn a_knob_dot_is_a_white_point_on_the_plot() {
    let p = owners_stage(0.0, &[(1000.0, 0.0, Dot::Knob)]);
    assert!(lum(&p, x_of(1000.0, 1000.0), y_of(0.0, 300.0)) > 0.9);
}

#[test]
fn the_test_tone_has_a_cursor() {
    let sp = builtin().remove(0);
    let c = Tone::for_speaker(Some(&sp)).chain(Some(&sp));
    let at = |probe| render_stage(&StageModel { chain: &c, fs: 48000.0, limit_hz: None, dots: &[], probe_hz: probe, delta: false, dim: 0.0, selected: None, measured: &[], live: None }, 1000, 300, 1.0);
    let x = x_of(300.0, 1000.0);
    assert!(lum(&at(Some(300.0)), x, 40.0) > lum(&at(None), x, 40.0) + 0.3);
}

#[test]
fn the_dial_arc_grows_clockwise_from_the_top() {
    let (a, b) = (render_dial(0.25, 92), render_dial(0.75, 92));
    assert!(lum(&a, 86.0, 46.0) > 0.3 && lum(&a, 6.0, 46.0) < 0.15, "{} {}", lum(&a, 86.0, 46.0), lum(&a, 6.0, 46.0));
    assert!(lum(&b, 6.0, 46.0) > 0.3);
}

#[test]
fn the_discs_part_with_the_width() {
    let lit = |p: &Pixmap| (0..p.width()).filter(|x| lum(p, *x as f32, p.height() as f32 / 2.0) > 0.2).count();
    assert!(lit(&render_discs(1.0, 0.0, 132, 92)) > lit(&render_discs(0.0, 0.0, 132, 92)) + 20);
}

#[test]
fn the_window_has_its_ember_light_in_the_top_right() {
    let p = render_window(1060, 660, 0.0);
    assert_eq!(alpha(&p, 5.0, 5.0), 1.0, "the window is opaque to its corners");
    assert!(lum(&p, 870.0, 50.0) > lum(&p, 530.0, 400.0) + 0.05);
    let moved = render_window(1060, 660, 1.0);
    assert!(p.data() != moved.data(), "the drifting light moves");
}

#[test]
fn the_ember_light_is_soft_and_fades_to_nothing() {
    let e = render_ember(200, 100);
    assert!(alpha(&e, 100.0, 50.0) > 0.15 && alpha(&e, 100.0, 50.0) < 0.25);
    assert_eq!(alpha(&e, 2.0, 2.0), 0.0);
    assert_eq!(alpha(&render_backdrop(40, 30), 0.0, 0.0), 1.0);
    let (w, h) = ember_size(1060.0, 660.0);
    let (x0, _) = ember_origin(1060.0, 660.0, 0.0);
    let (x1, _) = ember_origin(1060.0, 660.0, 1.0);
    assert!(w > 1000.0 && h > 500.0 && x1 > x0 + 400.0, "it is as large as the window and wanders half of it");
}

#[test]
fn a_card_has_its_wedge_and_its_round_corners() {
    let p = render_card(Card::Bass, 326, 164, 1.0);
    assert!(lum(&p, 163.0, 6.0) < lum(&p, 215.0, 6.0), "the wedge at the top centre is darker than the card just beside it");
    assert_eq!(alpha(&p, 1.0, 1.0), 0.0);
    assert!(alpha(&p, 163.0, 82.0) > 0.99);
    assert!(render_card(Card::Treble, 326, 164, 1.0).data() != p.data());
}

#[test]
fn every_pill_draws_at_its_size() {
    for kind in [Pill::Glass, Pill::Glossy, Pill::GlossyOn, Pill::Power, Pill::PowerOff, Pill::Step] {
        let p = render_pill(120, 46, 1.0, kind);
        assert_eq!((p.width(), p.height()), (120, 46));
        assert!(alpha(&p, 60.0, 23.0) > 0.05, "{kind:?} has a body");
        assert_eq!(alpha(&p, 0.0, 0.0), 0.0, "{kind:?} has round ends");
    }
    assert!(lum(&render_pill(120, 46, 1.0, Pill::GlossyOn), 60.0, 23.0) > lum(&render_pill(120, 46, 1.0, Pill::Glossy), 60.0, 23.0) + 0.3);
}

fn live_stage(rows: &[Vec<f32>], centres: &[f32], has_input: bool) -> Pixmap {
    let sp = builtin().remove(0);
    let c = Tone::owners().chain(Some(&sp));
    render_stage(&StageModel { chain: &c, fs: 48000.0, limit_hz: None, dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: Some(Live { centres, rows, has_input, phase: 0.0 }) }, 1000, 300, 1.0)
}

fn centres() -> Vec<f32> {
    (0..64).map(|i| 20.0 * 1000f32.powf((i as f32 + 0.5) / 64.0)).collect()
}

#[test]
fn what_is_playing_is_drawn_behind_the_curve() {
    let c = centres();
    let quiet = live_stage(&[vec![-96.0; 64]], &c, true);
    let mut level = vec![-96.0; 64];
    let at_1k = c.iter().position(|hz| *hz > 1000.0).unwrap();
    for l in &mut level[at_1k - 2..at_1k + 3] {
        *l = -12.0;
    }
    let loud = live_stage(&[level], &c, true);
    let column = |p: &Pixmap, x: f32| (150..270).map(|y| lum(p, x, y as f32)).sum::<f32>();
    assert!(column(&loud, x_of(1000.0, 1000.0)) > column(&quiet, x_of(1000.0, 1000.0)) + 5.0, "a loud band stands up where it is");
    assert!((column(&loud, x_of(8000.0, 1000.0)) - column(&quiet, x_of(8000.0, 1000.0))).abs() < 1.0, "and nowhere else");
}

#[test]
fn what_the_tone_raises_by_three_decibels_is_set_apart() {
    let c = centres();
    let (p, bare) = (live_stage(&[vec![-30.0; 64]], &c, true), owners_stage(0.0, &[]));
    // yellow where the tone lifts the sound well above what went in (the bass), not where it leaves it alone (1 kHz);
    // the curve itself is yellow at the bass end, so the count is against the same stage with no sound on it
    let yellow = |p: &Pixmap, x: f32| (0..300).filter(|y| { let px = p.pixel(x as u32, *y as u32).unwrap(); px.red() > 200 && px.green() > 150 && px.blue() < 90 }).count();
    let (bass, mid) = (x_of(55.0, 1000.0), x_of(1000.0, 1000.0));
    assert!(yellow(&p, bass) >= yellow(&bare, bass) + 4, "{} yellow pixels at 55 Hz, {} without sound", yellow(&p, bass), yellow(&bare, bass));
    assert_eq!(yellow(&p, mid), yellow(&bare, mid));
}

#[test]
fn older_looks_recede_behind_the_newest() {
    let c = centres();
    let row = vec![-20.0; 64];
    let one = live_stage(&[row.clone()], &c, true);
    let many = live_stage(&vec![row; 10], &c, true);
    let lit = |p: &Pixmap| (60..300).filter(|y| lum(p, 500.0, *y as f32) > 0.06).count();
    assert!(lit(&many) > lit(&one) + 20, "ten looks reach higher up the stage than one: {} vs {}", lit(&many), lit(&one));
}

#[test]
fn odd_live_data_is_drawn_or_left_out_but_never_a_panic() {
    let c = centres();
    live_stage(&[], &c, true);
    live_stage(&[vec![]], &c, true);
    live_stage(&[vec![f32::NAN; 64], vec![0.0; 3]], &c, false);
    live_stage(&[vec![-20.0; 64]], &[], true);
    live_stage(&[vec![900.0; 64]], &c, false);
}

fn live_alone(rows: &[Vec<f32>], centres: &[f32], phase: f32) -> Pixmap {
    let sp = builtin().remove(0);
    let c = Tone::owners().chain(Some(&sp));
    render_live(&Live { centres, rows, has_input: true, phase }, &c, 48000.0, 1000, 300, 1.0, 0.0)
}

#[test]
fn the_sound_alone_is_a_picture_with_nothing_else_on_it() {
    let c = centres();
    let p = live_alone(&[vec![-20.0; 64]], &c, 0.0);
    assert!(alpha(&p, 500.0, 250.0) > 0.8, "the ridge's body is solid: it has to hide what is behind it");
    assert_eq!(alpha(&p, 500.0, 20.0), 0.0, "above the sound the picture is clear, the window shows through");
    assert_eq!(alpha(&p, 500.0, 290.0), 0.0, "and under its floor too: no glass, no grid, no curve");
}

#[test]
fn older_looks_slide_back_between_keeps_instead_of_jumping() {
    let c = centres();
    let rows = vec![vec![-20.0; 64]; 6];
    let top = |phase: f32| {
        let p = live_alone(&rows, &c, phase);
        (0..300).find(|y| alpha(&p, 500.0, *y as f32) > 0.05).unwrap() as i32
    };
    let (start, half, end) = (top(0.0), top(0.5), top(0.99));
    assert!(start > half && half > end, "the stack's top rises as the phase runs: {start}, {half}, {end}");
    assert!((6..=10).contains(&(start - end)), "by one step (9 px) over a whole phase: {}", start - end);
}

#[test]
fn the_stage_with_sound_is_its_three_layers_laid_over_one_another() {
    // the app draws ground, sound and front as separate layers; together they must be what `render_stage` draws in one
    let c = centres();
    let rows = [vec![-20.0; 64]];
    let whole = live_stage(&rows, &c, true);
    let sound = live_alone(&rows, &c, 0.0);
    let sp = builtin().remove(0);
    let chain = Tone::owners().chain(Some(&sp));
    let ground = render_stage_ground(1000, 300, 1.0, 0.0);
    let front = render_stage_front(&StageModel { chain: &chain, fs: 48000.0, limit_hz: None, dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: None }, 1000, 300, 1.0);
    for (x, y) in [(500u32, 250u32), (300, 200), (800, 265), (500, 40), (120, 150)] {
        // source-over of premultiplied colours, one channel at a time
        let px = |p: &Pixmap| { let c = p.pixel(x, y).unwrap(); [c.red() as f32, c.green() as f32, c.blue() as f32, c.alpha() as f32] };
        let lay = |top: [f32; 4], under: [f32; 4]| [0, 1, 2, 3].map(|i| top[i] + under[i] * (1.0 - top[3] / 255.0));
        let (expect, got) = (lay(px(&front), lay(px(&sound), px(&ground))), px(&whole));
        for i in 0..4 {
            assert!((expect[i] - got[i]).abs() <= 3.0, "channel {i} at {x},{y}: layered {} against {} in one", expect[i], got[i]);
        }
    }
}

/// How long the pictures take, for a window at 100 % and at 150 %:
/// `cargo test -p eq-draw --lib how_long -- --ignored --nocapture`
#[test]
#[ignore]
fn how_long_the_pictures_take() {
    let c = centres();
    let rows: Vec<Vec<f32>> = (0..13).map(|back| c.iter().enumerate().map(|(i, hz)| -18.0 - 5.0 * (hz / 60.0).log2().max(0.0) + 9.0 * (i as f32 * 0.55 + back as f32 * 0.9).sin()).collect()).collect();
    let sp = builtin().remove(0);
    let chain = Tone::owners().chain(Some(&sp));
    for (w, h, s) in [(1008u32, 312u32, 1.0f32), (1512, 468, 1.5), (504, 156, 0.5), (756, 234, 0.75)] {
        let time = |f: &dyn Fn() -> Pixmap| {
            let t = std::time::Instant::now();
            for _ in 0..40 {
                std::hint::black_box(f());
            }
            t.elapsed().as_secs_f64() * 1000.0 / 40.0
        };
        let sound = time(&|| render_live(&Live { centres: &c, rows: &rows, has_input: true, phase: 0.4 }, &chain, 48000.0, w, h, s, 0.0));
        let stage = time(&|| render_stage(&StageModel { chain: &chain, fs: 48000.0, limit_hz: Some(43.0), dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: None }, w, h, s));
        println!("{w}x{h} @{s}: the sound {sound:.2} ms, the stage without it {stage:.2} ms");
    }
}

#[test]
fn the_power_button_carries_the_sign_that_says_what_it_is() {
    for kind in [Pill::Power, Pill::PowerOff] {
        let p = render_pill(46, 46, 1.0, kind);
        // the bar of the power sign stands at the top of the middle, lighter than the disc beside it at the same height
        assert!(lum(&p, 23.0, 16.0) > lum(&p, 14.0, 16.0) + 0.15, "{kind:?}: {} at the bar, {} beside it", lum(&p, 23.0, 16.0), lum(&p, 14.0, 16.0));
        // and its ring is open at the top: left of the bar, at the ring's height, nothing is drawn
        assert!((lum(&p, 19.0, 14.5) - lum(&p, 14.0, 16.0)).abs() < 0.12, "{kind:?}: the ring is closed at the top");
    }
    let glass = render_pill(46, 46, 1.0, Pill::Glass);
    assert!((lum(&glass, 23.0, 16.0) - lum(&glass, 14.0, 16.0)).abs() < 0.05, "other pills carry no sign");
}

#[test]
fn the_selected_point_wears_a_ring() {
    let c = Tone::for_speaker(None).chain(None);
    let dots = [(1000.0, 6.0, Dot::User)];
    let at = |selected: Option<usize>| render_stage(&StageModel { chain: &c, fs: 48000.0, limit_hz: None, dots: &dots, probe_hz: None, delta: false, dim: 0.0, selected, measured: &[], live: None }, 1000, 300, 1.0);
    let (x, y) = (x_of(1000.0, 1000.0), y_of(6.0, 300.0));
    assert!(lum(&at(Some(0)), x + 12.0, y) > lum(&at(None), x + 12.0, y) + 0.2, "twelve pixels out from the point the ring is drawn");
    assert_eq!(at(Some(7)).data(), at(None).data(), "a selection that is not there draws nothing");
}

#[test]
fn a_headphones_correction_is_drawn_as_a_line_of_its_own() {
    let shelf = [eq_core::tone::Band { kind: eq_core::filter::Kind::LowShelf, freq: 105.0, gain_db: 6.4, q: 0.7, role: None }];
    let (with, without) = (Tone::for_speaker(None).chain_with(None, &shelf), Tone::for_speaker(None).chain(None));
    let at = |c: &eq_core::chain::Chain| render_stage(&StageModel { chain: c, fs: 48000.0, limit_hz: None, dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured: &[], live: None }, 1000, 300, 1.0);
    // well below the shelf the correction is 6.4 dB up: its line is there, and the tone's own curve stays on zero
    let column = |p: &Pixmap, x: f32, db: f32| (-8..=8).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))).map(|(dx, dy)| lum(p, x + dx as f32, y_of(db, 300.0) + dy as f32)).fold(0.0, f32::max);
    let x = x_of(30.0, 1000.0);
    assert!(column(&at(&with), x, 6.4) > column(&at(&without), x, 6.4) + 0.15, "the correction's line at +6.4 dB");
    assert!((column(&at(&with), x, 0.0) - column(&at(&without), x, 0.0)).abs() < 0.05, "the tone's curve has not moved");
}

#[test]
fn the_measured_response_is_a_line_through_its_points() {
    let c = Tone::for_speaker(None).chain(None);
    let points = [(20.0, 9.0), (1000.0, 9.0), (20000.0, 9.0)];
    let at = |measured: &[(f32, f32)]| render_stage(&StageModel { chain: &c, fs: 48000.0, limit_hz: None, dots: &[], probe_hz: None, delta: false, dim: 0.0, selected: None, measured, live: None }, 1000, 300, 1.0);
    let (x, y) = (x_of(300.0, 1000.0), y_of(9.0, 300.0));
    assert!(lum(&at(&points), x, y) > lum(&at(&[]), x, y) + 0.2, "the line passes between its points at their level");
    assert_eq!(at(&[(f32::NAN, 1.0), (5.0, 2.0), (1000.0, f32::INFINITY)]).data(), at(&[]).data(), "points that are no points draw nothing");
}
