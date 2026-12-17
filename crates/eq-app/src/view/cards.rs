//! The three cards: Bas, Tiz, Genişlik. Each has a - and a +, a dial (or the two discs) that can be dragged, and a line
//! that says what the knob is doing.

use std::sync::Arc;

use eq_core::tone::{KNOB_DB, WIDTH_MAX};
use eq_draw::{Card, Pill, render_card, render_dial, render_discs, render_pill};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::{CONTENT_W, Drag, EqWindow, GAP, INK, physical};
use crate::i18n::number;
use crate::model::Knob;
use crate::t;

pub const CARD_H: f32 = 164.0;
const CARD_W: f32 = (CONTENT_W - 2.0 * GAP) / 3.0;
const DIAL: f32 = 92.0;
const DISCS_W: f32 = 132.0;
const STEP: f32 = 44.0;

fn step_button(image: Arc<RenderImage>, sign: &'static str, knob: Knob, steps: i32, cx: &mut Context<EqWindow>) -> impl IntoElement {
    div()
        .id((sign, knob as usize))
        .relative()
        .w(px(STEP))
        .h(px(STEP))
        .cursor_pointer()
        .child(img(image).absolute().top_0().left_0().w(px(STEP)).h(px(STEP)))
        .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().text_size(px(24.)).child(sign))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                v.model.nudge(knob, steps);
                v.active_knob = Some(knob);
                v.changed(cx);
            }),
        )
}

pub fn cards(view: &mut EqWindow, scale: f32, turn: f32, dim: bool, cx: &mut Context<EqWindow>) -> Div {
    let hints = view.model.hints();
    let step = view.layers.step.get((physical(STEP, scale), 0u8), || render_pill(physical(STEP, scale), physical(STEP, scale), scale, Pill::Step));
    let mut row = h_flex().w(px(CONTENT_W)).gap(px(GAP));

    for (i, (knob, card, name, hint)) in
        [(Knob::Bass, Card::Bass, t!("Bas"), hints.bass), (Knob::Treble, Card::Treble, t!("Tiz"), hints.treble), (Knob::Width, Card::Width, t!("Genişlik"), hints.width)].into_iter().enumerate()
    {
        let body = view.layers.cards[i].get((physical(CARD_W, scale), physical(CARD_H, scale), dim), || {
            let mut p = render_card(card, physical(CARD_W, scale), physical(CARD_H, scale), scale);
            if dim {
                eq_draw::dim(&mut p, 1.0);
            }
            p
        });

        let control = if knob == Knob::Width {
            let shown = view.model.shown.width.x;
            let fraction = (shown / WIDTH_MAX).clamp(0.0, 1.0);
            // the discs turn slowly; a twelfth of a turn at a time is as fine as the eye follows
            let discs = view.layers.discs.get((physical(DISCS_W, scale), fraction.to_bits(), (turn * 360.0) as u32, dim), || {
                let mut p = render_discs(fraction, turn, physical(DISCS_W, scale), physical(DIAL, scale));
                if dim {
                    eq_draw::dim(&mut p, 1.0);
                }
                p
            });
            let text = if view.model.tone.width <= 0.0 { t!("Kapalı").to_owned() } else { format!("{:.0}%", fraction * 100.0) };
            div()
                .id("discs")
                .relative()
                .w(px(DISCS_W))
                .h(px(DIAL))
                .cursor_pointer()
                .child(img(discs).absolute().top_0().left_0().w(px(DISCS_W)).h(px(DIAL)))
                // the discs are bright and busy: the number sits on a small dark plate so it can be read
                .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(div().px(px(8.)).py(px(1.)).rounded_full().bg(rgba(0x1a0406b3)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(text)))
        } else {
            let shown = if knob == Knob::Bass { view.model.shown.bass.x } else { view.model.shown.treble.x };
            let fraction = ((shown + KNOB_DB) / (2.0 * KNOB_DB)).clamp(0.0, 1.0);
            let dial = view.layers.dials[i].get((physical(DIAL, scale), fraction.to_bits(), dim), || {
                let mut p = render_dial(fraction, physical(DIAL, scale));
                if dim {
                    eq_draw::dim(&mut p, 1.0);
                }
                p
            });
            let text = format!("{} dB", number(shown.round(), 0));
            div()
                .id(("dial", i))
                .relative()
                .w(px(DIAL))
                .h(px(DIAL))
                .cursor_pointer()
                .child(img(dial).absolute().top_0().left_0().w(px(DIAL)).h(px(DIAL)))
                .child(
                    div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(INK)).child(text),
                )
        }
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                let origin = f32::from(if knob == Knob::Width { ev.position.x } else { ev.position.y });
                v.model.checkpoint();
                v.drag = Some(Drag::Knob { knob, start: v.model.knob(knob), origin });
                v.active_knob = Some(knob);
                cx.notify();
            }),
        );

        row = row.child(
            div()
                .relative()
                .w(px(CARD_W))
                .h(px(CARD_H))
                .child(img(body).absolute().top_0().left_0().w(px(CARD_W)).h(px(CARD_H)))
                .child(
                    v_flex()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .px(px(16.))
                        .pt(px(13.))
                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(
                            h_flex()
                                .w_full()
                                .mt(px(2.))
                                .items_center()
                                .justify_between()
                                .child(step_button(step.clone(), "\u{2212}", knob, -1, cx))
                                .child(control)
                                .child(step_button(step.clone(), "+", knob, 1, cx)),
                        )
                        .child(div().mt(px(8.)).w_full().text_center().text_size(px(12.5)).text_color(rgba(0xfff0ebc7)).child(hint)),
                ),
        );
    }
    row
}
