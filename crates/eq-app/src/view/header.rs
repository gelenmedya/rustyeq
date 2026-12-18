//! The top of the window, which is also its title bar: the wordmark, the speaker and tone pickers, the power button.

use std::sync::Arc;

use eq_draw::{Pill, render_pill};
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex};
use gpui_kit::*;

use super::menus::Menu;
use super::{ASH, ASH_DIM, EqWindow, SIDE, YOLK, physical};
use crate::model::Listen;
use crate::t;

pub const HEADER_H: f32 = 68.0;
pub(super) const PILL_H: f32 = 40.0;
const POWER: f32 = 46.0;
/// The window's own buttons: small glass discs, like the pills beside them.
const WINDOW_BUTTON: f32 = 30.0;

/// One of the window's buttons. Windows itself acts on the press (and offers its snap layouts over the middle one):
/// the button only says which of the three it is, and looks the part.
fn window_button(id: &'static str, icon: IconName, area: WindowControlArea) -> Stateful<Div> {
    let close = area == WindowControlArea::Close;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(px(WINDOW_BUTTON))
        .h(px(WINDOW_BUTTON))
        .rounded_full()
        .bg(rgba(0xffffff0f))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .text_color(rgba(ASH_DIM))
        .hover(move |style| if close { style.bg(rgb(0xff3b1f)).border_color(rgb(0xff6a4a)).text_color(rgb(0xffffff)) } else { style.bg(rgba(0xffffff2b)).text_color(rgb(ASH)) })
        .active(move |style| if close { style.bg(rgb(0xd92a12)) } else { style.bg(rgba(0xffffff1a)) })
        .window_control_area(area)
        .child(Icon::new(icon).small())
}

/// The settings button, beside the language's: a small glass pill with the word.
fn settings_chip(view: &EqWindow, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let probe = view.menu_anchor[Menu::Settings as usize].clone();
    div()
        .id("settings")
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(px(WINDOW_BUTTON))
        .px(px(10.))
        .rounded_full()
        .cursor_pointer()
        .bg(rgba(0xffffff0f))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .text_color(rgba(ASH_DIM))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.bg(rgba(0xffffff2b)).text_color(rgb(ASH)))
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .child(t!("Ayarlar"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, window, cx| {
                v.toggle_menu(Menu::Settings, window, cx);
                cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
            }),
        )
}

/// The language button: the language's short code on a small glass pill; pressing it opens the language menu.
fn language_chip(view: &EqWindow, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let probe = view.menu_anchor[Menu::Language as usize].clone();
    let code = crate::i18n::active().code();
    let short = code.split('-').next().unwrap_or(code).to_uppercase();
    div()
        .id("language")
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(px(WINDOW_BUTTON))
        .min_w(px(WINDOW_BUTTON + 6.0))
        .px(px(8.))
        .rounded_full()
        .cursor_pointer()
        .bg(rgba(0xffffff0f))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .text_color(rgba(ASH_DIM))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.bg(rgba(0xffffff2b)).text_color(rgb(ASH)))
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .child(short)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, window, cx| {
                v.toggle_menu(Menu::Language, window, cx);
                cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
            }),
        )
}

fn window_buttons(window: &Window) -> Div {
    let (middle, icon) = if window.is_maximized() { ("restore", IconName::WindowRestore) } else { ("maximize", IconName::WindowMaximize) };
    h_flex()
        .flex_shrink_0()
        .h_full()
        .items_center()
        .gap(px(8.))
        .pl(px(8.))
        .pr(px(SIDE - 6.0))
        .child(window_button("minimize", IconName::WindowMinimize, WindowControlArea::Min))
        .child(window_button(middle, icon, WindowControlArea::Max))
        .child(window_button("close", IconName::WindowClose, WindowControlArea::Close))
}

/// A glass pill with a small dim label and a value: "Hoparlör  JBL 305P MkII". Pressing it opens its menu.
pub(super) fn picker(menu: Menu, image: Arc<RenderImage>, width: f32, label: &'static str, value: SharedString, view: &EqWindow, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let probe = view.menu_anchor[menu as usize].clone();
    div()
        .id(("picker", menu as usize))
        .relative()
        .cursor_pointer()
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, window, cx| {
                v.toggle_menu(menu, window, cx);
                cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
            }),
        )
        .w(px(width))
        .h(px(PILL_H))
        .child(img(image).absolute().top_0().left_0().w(px(width)).h(px(PILL_H)))
        .child(
            h_flex()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .px(px(16.))
                .gap(px(6.))
                .items_center()
                .text_size(px(15.))
                .child(div().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(label))
                .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(value)),
        )
}

pub fn header(view: &mut EqWindow, window: &mut Window, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let scale = window.scale_factor();
    let (speaker_w, tone_w) = (206.0, 200.0);
    let chip_w = super::engine::chip_width(view, window);
    let on = view.model.listen != Listen::Bypass && view.model.tone.enabled;
    let mut pill = |i: usize, w: f32, h: f32, kind: Pill| {
        view.layers.pills[i].get((physical(w, scale), physical(h, scale), kind as u8), || render_pill(physical(w, scale), physical(h, scale), scale, kind))
    };
    let speaker = pill(0, speaker_w, PILL_H, Pill::Glass);
    let tone = pill(1, tone_w, PILL_H, Pill::Glass);
    let power = pill(2, POWER, POWER, if on { Pill::Power } else { Pill::PowerOff });
    let engine_pill = pill(5, chip_w, PILL_H, Pill::Glass);
    let speaker_name: SharedString = view.model.speaker_label().into();
    let tone_name: SharedString = view.model.tone_name.clone().unwrap_or_else(|| t!("Kendi ayarın").to_owned()).into();

    // the header is the title bar: Windows moves the window by it and maximizes it on a double click
    let bar = h_flex()
        .id("bar")
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .child(
        h_flex()
            .flex_1()
            .h_full()
            .pl(px(SIDE))
            .pr(px(4.))
            .gap(px(12.))
            .items_center()
            .child(
                h_flex()
                    .font_family(crate::fonts::logo())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(27.))
                    .child("rusty")
                    .child(div().text_color(rgb(YOLK)).child("eq")),
            )
            .child(div().flex_1())
            .children(view.update.clone().map(|version| {
                div()
                    .id("update")
                    .px(px(14.))
                    .py(px(7.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb(YOLK))
                    .text_color(rgb(super::INK))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("Yeni sürüm hazır ({N}): yeniden başlat").replace("{N}", &version))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _: &MouseDownEvent, _, cx| {
                            v.model.settings().save();
                            crate::installer::restart_into_update();
                            cx.stop_propagation();
                        }),
                    )
            }))
            .child(super::engine::chip(view, engine_pill, chip_w, cx))
            .child(picker(Menu::Speaker, speaker, speaker_w, t!("Çıkış"), speaker_name, view, cx))
            .child(picker(Menu::Tone, tone, tone_w, t!("Ton"), tone_name, view, cx))
            .child(
                div()
                    .id("power")
                    .relative()
                    .w(px(POWER))
                    .h(px(POWER))
                    .cursor_pointer()
                    .child(img(power).w(px(POWER)).h(px(POWER)))
                    // a veil of light under the pointer: the disc answers before it is pressed
                    .child(div().absolute().top_0().left_0().size_full().rounded_full().hover(|style| style.bg(rgba(0xffffff26))))
                    .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _: &MouseDownEvent, _, cx| {
                        if !v.model.tone.enabled {
                            // switched off from outside the window (an assistant): on again, fully
                            v.model.set_enabled(true);
                            v.model.set_listen(Listen::Tone);
                        } else {
                            v.model.set_listen(if v.model.listen == Listen::Bypass { Listen::Tone } else { Listen::Bypass });
                        }
                        v.changed(cx);
                        cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
                    }),
                ),
            )
            .child(settings_chip(view, cx))
            .child(language_chip(view, cx)),
    );
    h_flex().id("header").w_full().h(px(HEADER_H)).flex_shrink_0().child(bar).child(window_buttons(window))
}
