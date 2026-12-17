//! The stage: the curve, its labels, and the points on it that the pointer moves.

use std::time::{Duration, Instant};

use eq_core::filter::Kind;
use eq_core::hearing::Mark;
use eq_draw::{Dot, G_MAX, StageModel, db_at, hz_at, render_stage_front, x_of, y_of};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{ASH_DIM, CONTENT_W, Drag, EqWindow, STAGE_H, YOLK, band_bar, banner, physical};
use crate::i18n::number;
use crate::model::Listen;
use crate::t;

/// A press this close to a point takes it.
const GRAB_PX: f32 = 12.0;
/// Narrow cuts are drawn as small hollow points.
const CUT_Q: f32 = 6.0;
/// Where the room test's marks sit: a row near the bottom of the plot.
const MARK_DB: f32 = -13.0;
const GRID_HZ: [(f32, &str); 8] = [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1 k"), (2000.0, "2 k"), (5000.0, "5 k"), (10000.0, "10 k")];
const GRID_DB: [f32; 4] = [-12.0, -6.0, 6.0, 12.0];

impl EqWindow {
    fn fs(&self) -> f64 {
        self.model.device_rate().unwrap_or(48000.0)
    }

    /// The points as drawn: each band on the curve at its frequency.
    fn dots(&self) -> Vec<(f32, f32, Dot)> {
        let response = self.model.shown_chain().response(self.fs());
        self.model
            .tone
            .bands
            .iter()
            .map(|b| {
                let kind = if b.role.is_some() {
                    Dot::Knob
                } else if b.gain_db < 0.0 && b.q >= CUT_Q {
                    Dot::Cut
                } else {
                    Dot::User
                };
                (b.freq, (response.gain_db(b.freq as f64) as f32).clamp(-G_MAX, G_MAX), kind)
            })
            .collect()
    }

    /// A window position as a position on the stage.
    pub(super) fn on_stage(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.stage_bounds.get();
        (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y))
    }

    /// The point under a stage position, the nearest within reach; the later of two that sit on one another.
    fn dot_at(&self, x: f32, y: f32) -> Option<usize> {
        self.dots()
            .iter()
            .enumerate()
            .map(|(i, (hz, db, _))| (i, (x_of(*hz, CONTENT_W) - x).hypot(y_of(*db, STAGE_H) - y)))
            .filter(|(_, d)| *d <= GRAB_PX)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(i, _)| i)
    }

    fn take_point(&mut self, i: usize, x: f32, y: f32) {
        // a drag is one act: this is the state to come back to
        self.model.checkpoint();
        let b = &self.model.tone.bands[i];
        self.drag = Some(Drag::Point { index: i, start_db: b.gain_db, grab_y: y, dx: x - x_of(b.freq, CONTENT_W) });
        self.selected = Some(i);
    }

    fn stage_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.on_stage(ev.position);
        self.commit_fields(window, cx);
        if self.in_room_test() {
            // during the room test the stage moves the tone, not the curve
            self.drag = Some(Drag::Probe);
            self.scrub(hz_at(x.clamp(0.0, CONTENT_W), CONTENT_W));
            cx.notify();
            return;
        }
        if self.testing() {
            return;
        }
        if let Some(i) = self.dot_at(x, y) {
            self.take_point(i, x, y);
        } else if ev.click_count >= 2 {
            // a new point whose peak puts the curve where the pointer is
            let hz = hz_at(x, CONTENT_W);
            let here = self.model.shown_chain().gain_db(hz as f64, self.fs()) as f32;
            let Some(i) = self.model.add_point(hz, db_at(y, STAGE_H) - here) else { return };
            self.take_point(i, x, y);
        } else {
            // a press on the empty stage lets the selection go
            if self.selected.take().is_some() {
                cx.notify();
            }
            return;
        }
        self.changed(cx);
    }

    /// The held point follows the pointer. A shelf's point sits at the shelf's middle, which rises half as fast as the
    /// shelf, so the shelf is moved twice as far to keep the point under the pointer.
    pub(super) fn drag_point(&mut self, window_x: f32, window_y: f32) {
        let Some(Drag::Point { index, start_db, grab_y, dx }) = self.drag else { return };
        let b = self.stage_bounds.get();
        let (x, y) = (window_x - f32::from(b.origin.x), window_y - f32::from(b.origin.y));
        let Some(band) = self.model.tone.bands.get(index) else { return };
        let reach = if band.kind == Kind::Peak { 1.0 } else { 2.0 };
        self.model.move_point(index, hz_at((x - dx).clamp(0.0, CONTENT_W), CONTENT_W), start_db + reach * (db_at(y, STAGE_H) - db_at(grab_y, STAGE_H)));
    }

    fn stage_right(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let (x, y) = self.on_stage(ev.position);
        if let Some(i) = self.dot_at(x, y) {
            if self.model.tone.bands.get(i).is_some_and(|b| b.role.is_none()) {
                self.model.remove_point(i);
                // the bands after it have moved up one
                self.selected = match self.selected {
                    Some(s) if s == i => None,
                    Some(s) if s > i => Some(s - 1),
                    other => other,
                };
            }
            self.changed(cx);
        }
    }

    fn stage_wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let (x, y) = self.on_stage(ev.position);
        if let Some(i) = self.dot_at(x, y) {
            // the notches of one turn of the wheel are one act
            if self.wheel_at.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) {
                self.model.checkpoint();
            }
            self.wheel_at = Some(Instant::now());
            self.model.scroll_q(i, f32::from(ev.delta.pixel_delta(px(20.)).y) / 60.0); // Windows scrolls three 20 px lines a notch
            self.selected = Some(i);
            self.changed(cx);
        }
    }
}

fn label(text: impl Into<SharedString>, x: f32, y: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).text_size(px(11.5)).text_color(rgba(ASH_DIM)).child(text.into())
}

pub fn stage(view: &mut EqWindow, window: &mut Window, scale: f32, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    if view.selected.is_some_and(|i| i >= view.model.tone.bands.len()) {
        view.selected = None;
    }
    let bar = band_bar::bar(view, window, cx);
    let selected = view.selected.filter(|_| bar.is_some());
    let (w, h) = (physical(CONTENT_W, scale), physical(STAGE_H, scale));
    let chain = view.model.shown_chain();
    let fs = view.fs();
    let limit = view.model.limit_hz();
    let mut dots = view.dots();
    dots.extend(view.shown_marks().iter().filter_map(|m| match m {
        Mark::Booms(hz) => Some((*hz, MARK_DB, Dot::Boom)),
        Mark::Vanishes(hz) => Some((*hz, MARK_DB, Dot::Vanish)),
        Mark::Good(_) => None,
    }));
    let dim = (1.0 - view.model.shown.amount.x).clamp(0.0, 1.0);
    let delta = view.model.listen == Listen::Delta;
    let probe_hz = view.probe_hz();
    let live = view.live.as_ref().filter(|l| l.audible && !l.rows.is_empty());
    let (live_tick, live_rows) = (live.map_or(0, |l| l.tick), live.map(|l| l.rows.iter().cloned().collect::<Vec<_>>()));
    let (live_centres, live_has_input) = (live.map(|l| l.centres().to_vec()), live.is_some_and(|l| l.has_input));
    let live_phase = live.map_or(0.0, |l| l.phase);
    // Three layers, so that only the sound is drawn again while it plays: the glass, the sound, and everything in
    // front of it. The curve's layer is as expensive to draw as the sound's and changes only when the tone does.
    let chain_key: Vec<u32> = chain.pre.iter().chain(&chain.main).chain(&chain.side).flat_map(|s| [s.kind as u32, (s.freq as f32).to_bits(), (s.gain_db as f32).to_bits(), (s.q as f32).to_bits()]).collect();
    let measured: Vec<(f32, f32)> = view.model.headphone.as_ref().filter(|_| view.show_measured).map(|h| h.measured.clone()).unwrap_or_default();
    let measured_key = measured.iter().fold(measured.len() as u32, |k, (hz, db)| k.wrapping_mul(31).wrapping_add(hz.to_bits() ^ db.to_bits()));
    let front_key: Vec<u32> = [w, h, scale.to_bits(), dim.to_bits(), delta as u32, limit.unwrap_or(0.0).to_bits(), probe_hz.unwrap_or(0.0).to_bits(), selected.map_or(u32::MAX, |i| i as u32), measured_key]
        .into_iter()
        .chain(chain_key.iter().copied())
        .chain(dots.iter().flat_map(|d| [d.0.to_bits(), d.1.to_bits(), d.2 as u32]))
        .collect();
    let ground = view.layers.stage_ground.get((w, h, scale.to_bits(), dim.to_bits()), || eq_draw::render_stage_ground(w, h, scale, dim));
    let front = view.layers.stage.get(front_key, || {
        render_stage_front(&StageModel { chain: &chain, fs, limit_hz: limit, dots: &dots, probe_hz, delta, dim, selected, measured: &measured, live: None }, w, h, scale)
    });
    // the sound is drawn no finer than one pixel to a point: it moves, and at 150 % it would cost twice as much to draw
    let (live_scale, sound) = (scale.min(1.0), match (&live_centres, &live_rows) {
        (Some(centres), Some(rows)) => Some((centres, rows)),
        _ => None,
    });
    let sound = sound.map(|(centres, rows)| {
        let (lw, lh) = (physical(CONTENT_W, live_scale), physical(STAGE_H, live_scale));
        view.layers.stage_live.get((lw, lh, live_tick, dim.to_bits(), chain_key), || {
            eq_draw::render_live(&eq_draw::Live { centres, rows, has_input: live_has_input, phase: live_phase }, &chain, fs, lw, lh, live_scale, dim)
        })
    });

    let probe = view.stage_bounds.clone();
    let mut el = div()
        .id("stage")
        .relative()
        .w(px(CONTENT_W))
        .h(px(STAGE_H))
        .child(img(ground).absolute().top_0().left_0().w(px(CONTENT_W)).h(px(STAGE_H)))
        .children(sound.map(|sound| img(sound).absolute().top_0().left_0().w(px(CONTENT_W)).h(px(STAGE_H))))
        .child(img(front).absolute().top_0().left_0().w(px(CONTENT_W)).h(px(STAGE_H)))
        // the probe records where the stage is: pointer events carry window positions, not the element's own
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .on_mouse_down(MouseButton::Left, cx.listener(|v, ev: &MouseDownEvent, window, cx| v.stage_down(ev, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(|v, ev: &MouseDownEvent, _, cx| v.stage_right(ev, cx)))
        .on_scroll(cx.listener(|v, ev: &ScrollEvent, _, cx| v.stage_wheel(ev, cx)));

    for (hz, text) in GRID_HZ {
        el = el.child(label(text, x_of(hz, CONTENT_W) + 5.0, STAGE_H - 22.0));
    }
    for db in GRID_DB {
        el = el.child(label(number(db, 0), CONTENT_W - 34.0, y_of(db, STAGE_H) - 17.0));
    }
    // the bar of the band being edited takes the legend's place while there is one
    let has_bar = bar.is_some();
    if let Some(bar) = bar {
        el = el.child(bar);
    }
    el = el.when(!has_bar, |el| el.child(
        h_flex()
            .absolute()
            .left(px(18.))
            .top(px(12.))
            .gap(px(16.))
            .text_size(px(12.5))
            .text_color(rgba(ASH_DIM))
            .child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(3.)).rounded(px(2.)).bg(rgb(0xff4a1c))).child(t!("Ton")))
            .child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(2.)).bg(rgb(YOLK)).opacity(0.7)).child(t!("Yayılmış seslere eklenen")))
            .when(!measured.is_empty(), |legend| legend.child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(2.)).bg(rgb(0x7fd4ff)).opacity(0.75)).child(t!("Ölçülen yanıt (hedefe göre)"))))
            .when(!chain.pre.is_empty(), |legend| legend.child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(2.)).bg(rgb(super::ASH)).opacity(0.6)).child(t!("Çıkış düzeltmesi"))))
            .when(live_tick != 0 && live_has_input, |legend| {
                legend
                    .child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(3.)).rounded(px(2.)).bg(rgb(0xff8ad0))).child(t!("Giren ses")))
                    .child(h_flex().gap(px(6.)).items_center().child(div().w(px(18.)).h(px(8.)).rounded(px(2.)).bg(rgb(YOLK))).child(t!("Tonun yükselttiği")))
            }),
    ));
    if let Some(limit) = limit {
        let text = t!("{N} Hz altını çalamaz").replace("{N}", &format!("{limit:.0}"));
        el = el.child(div().absolute().left(px(x_of(limit, CONTENT_W) + 8.0)).top(px(STAGE_H - 76.0)).text_size(px(12.)).text_color(rgba(0xffd678e6)).child(text));
    }
    if delta {
        el = el.child(
            div().absolute().right(px(64.)).top(px(10.)).px(px(12.)).py(px(5.)).rounded_full().bg(rgba(0xffc21a29)).text_size(px(12.5)).text_color(rgb(YOLK)).child(t!("Yalnızca fark çalıyor")),
        );
    }
    if let Some(strip) = banner::strip(view, cx) {
        el = el.child(strip);
    }
    el
}
