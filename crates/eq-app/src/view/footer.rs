//! The bottom row: what the tone costs in loudness, and the two buttons.

use std::sync::Arc;

use eq_draw::{Pill, render_pill};
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{ASH, ASH_DIM, CONTENT_W, EqWindow, INK, physical};
use crate::model::Listen;
use crate::t;

pub const BUTTON_H: f32 = 48.0;

/// A glossy button: its drawn body with a label over it.
pub(super) fn button(id: &'static str, image: Arc<RenderImage>, width: f32, label: &'static str, ink: u32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w(px(width))
        .h(px(BUTTON_H))
        .cursor_pointer()
        .child(img(image).absolute().top_0().left_0().w(px(width)).h(px(BUTTON_H)))
        .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).text_color(rgb(ink)).child(label))
}

/// A round glass button for a step back or forward; dim when there is none to take.
fn step(id: &'static str, icon: IconName, possible: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(px(BUTTON_H))
        .h(px(BUTTON_H))
        .rounded_full()
        .bg(rgba(0xffffff12))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .text_color(rgba(if possible { 0xf3e7e2ff } else { 0xf3e7e24d }))
        .when(possible, |b| b.cursor_pointer().hover(|s| s.bg(rgba(0xffffff2b))).active(|s| s.bg(rgba(0xffffff1a))))
        .child(Icon::new(icon))
}

pub fn footer(view: &mut EqWindow, window: &Window, scale: f32, cx: &mut Context<EqWindow>) -> Div {
    let delta_on = view.model.listen == Listen::Delta;
    // as wide as the label needs, never narrower than the Turkish one was drawn for
    let (delta_label, test_label) = (t!("Farkı dinle"), t!("Hoparlörü ve odayı test et"));
    let fit = |label: &str, least: f32| (super::text_width(window, label, 15.0).ceil() + 44.0).max(least);
    let (delta_w, test_w) = (fit(delta_label, 140.0), fit(test_label, 252.0));
    let mut pill = |i: usize, w: f32, kind: Pill| {
        view.layers.pills[i].get((physical(w, scale), physical(BUTTON_H, scale), kind as u8), || render_pill(physical(w, scale), physical(BUTTON_H, scale), scale, kind))
    };
    let delta = pill(3, delta_w, if delta_on { Pill::GlossyOn } else { Pill::Glossy });
    let test = pill(4, test_w, Pill::Glossy);
    let hints = view.model.hints();

    h_flex()
        .w(px(CONTENT_W))
        .gap(px(12.))
        .items_center()
        .child(
            v_flex()
                .flex_1()
                .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(view.model.preamp_label()))
                .child(div().text_size(px(13.)).text_color(rgba(ASH_DIM)).child(hints.footer)),
        )
        .child(step("undo", IconName::Undo2, view.model.can_undo()).on_click(cx.listener(|v, _, _, cx| {
            v.step_back();
            v.changed(cx);
        })))
        .child(step("redo", IconName::Redo2, view.model.can_redo()).on_click(cx.listener(|v, _, _, cx| {
            v.step_forward();
            v.changed(cx);
        })))
        .child(button("delta", delta, delta_w, delta_label, if delta_on { INK } else { ASH }).on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, _, cx| {
                v.model.set_listen(if v.model.listen == Listen::Delta { Listen::Tone } else { Listen::Delta });
                v.changed(cx);
            }),
        ))
        .child(button("test", test, test_w, test_label, ASH).on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, _, cx| {
                if v.test_ui == super::listening::TestUi::Closed {
                    v.test_ui = super::listening::TestUi::Choosing;
                } else if !v.testing() {
                    v.test_ui = super::listening::TestUi::Closed;
                }
                cx.notify();
            }),
        ))
}
