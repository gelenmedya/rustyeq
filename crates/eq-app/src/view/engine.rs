//! Equalizer APO's state on the window: the chip in the header that says at a glance whether the tone is heard, and
//! opening Equalizer APO's own device selector.

use std::sync::Arc;

use eq_win::devices::{Outputs, boot_time, restart_pending, run_device_selector};
use gpui_kit::component::h_flex;
use gpui_kit::*;

use super::header::PILL_H;
use super::menus::Menu;
use super::EqWindow;
use crate::engine_status::{Level, Status, status};

pub(super) const CHIP_W: f32 = 158.0;

pub(super) fn dot_colour(level: Level) -> u32 {
    match level {
        Level::Good => 0x5fd38a,
        Level::Warn => 0xffc21a,
        Level::Bad => 0xff3b1f,
    }
}

impl EqWindow {
    pub(crate) fn restart_needed(&self) -> bool {
        restart_pending(self.model.apo_changed_boot, boot_time())
    }

    pub(crate) fn engine_status(&self) -> Status {
        status(&self.model.engine, &self.outputs, self.restart_needed())
    }

    /// Devices read in the background: taken in, and the window drawn again, only when something changed.
    pub(super) fn take_outputs(&mut self, outputs: Outputs, cx: &mut Context<Self>) {
        if outputs != self.outputs {
            // a strip that was closed comes back when the devices change: what it says may be new
            self.banner_closed = false;
            self.outputs = outputs;
            cx.notify();
        }
    }

    /// Opens Equalizer APO's device selector (Windows asks for administrator rights) and waits for it to close. If it
    /// changed which devices carry Equalizer APO, the change waits for a restart, and the window says so until then.
    pub(crate) fn open_device_selector(&mut self, cx: &mut Context<Self>) {
        let Some(exe) = self.apo.as_ref().map(|a| a.device_selector()) else { return };
        if self.selector_open {
            return;
        }
        self.selector_open = true;
        self.selector_error = None;
        let before = self.outputs.apo_set();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ran = cx.background_executor().spawn(async move { run_device_selector(&exe) }).await;
            let after = cx.background_executor().spawn(async { eq_win::devices::outputs() }).await;
            let _ = this.update(cx, |v, cx| {
                v.selector_open = false;
                match ran {
                    Err(e) => {
                        log::warn!("the device selector could not be opened: {e}");
                        v.selector_error = Some(e);
                    }
                    Ok(()) if after.apo_set() != before => {
                        v.model.apo_changed_boot = Some(boot_time());
                        v.save_settings();
                    }
                    Ok(()) => {}
                }
                v.banner_closed = false;
                v.outputs = after;
                cx.notify();
            });
        })
        .detach();
    }
}

/// The chip: a dot in the colour of how things stand, and the engine's name. It opens the Equalizer APO menu.
pub(super) fn chip(view: &mut EqWindow, image: Arc<RenderImage>, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let level = view.engine_status().level;
    let probe = view.menu_anchor[Menu::Engine as usize].clone();
    div()
        .id("engine-chip")
        .relative()
        .flex_shrink_0()
        .cursor_pointer()
        .w(px(CHIP_W))
        .h(px(PILL_H))
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, window, cx| {
                v.toggle_menu(Menu::Engine, window, cx);
                cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
            }),
        )
        .child(img(image).absolute().top_0().left_0().w(px(CHIP_W)).h(px(PILL_H)))
        .child(
            h_flex()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .px(px(16.))
                .gap(px(9.))
                .items_center()
                .child(div().flex_shrink_0().w(px(9.)).h(px(9.)).rounded_full().bg(rgb(dot_colour(level))))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Equalizer APO")),
        )
}
