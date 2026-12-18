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
use crate::t;

/// The chip's width at least; wider when the engine's name is longer in the language shown.
pub(super) const CHIP_W: f32 = 158.0;

/// The chip's width for the name it shows: the dot, the gaps and the padding around the measured name.
pub(super) fn chip_width(view: &EqWindow, window: &Window) -> f32 {
    (32.0 + 9.0 + 9.0 + super::text_width(window, engine_name(view), 15.0).ceil()).max(CHIP_W)
}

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
        status(&self.model.engine, &self.outputs, self.restart_needed(), &self.own_heard(), crate::own_engine::in_use(&self.own), self.model.apo_plays(), self.model.use_apo)
    }

    /// rustyeq's own engine on the device Windows plays through.
    pub(crate) fn own_heard(&self) -> crate::own_engine::Heard {
        match &self.outputs.default_id {
            Some(id) => crate::own_engine::heard(&self.own, id),
            None => crate::own_engine::Heard::NotInstalled,
        }
    }

    /// The own engine's state read in the background: taken in, and the window drawn again, only when it changed. While
    /// it is on a device the app writes its tone too.
    pub(super) fn take_own(&mut self, own: eq_setup::EngineStatus, cx: &mut Context<Self>) {
        if own != self.own {
            let was = self.model.own_engine;
            self.model.own_engine = crate::own_engine::in_use(&own);
            if self.model.own_engine && !was {
                self.model.mark_dirty(); // just put on a device: it gets the tone at once
            }
            self.own = own;
            cx.notify();
        }
    }

    /// Hands the tone to rustyeq's engine or to Equalizer APO's pre-mix copy on the same device: two files rewritten, no
    /// administrator, no gap in the sound (both crossfade).
    pub(crate) fn play_with_apo(&mut self, apo: bool, cx: &mut Context<Self>) {
        if self.model.play_with_apo == apo {
            return;
        }
        self.model.play_with_apo = apo;
        self.model.mark_dirty();
        self.changed(cx);
    }

    /// Uses Equalizer APO too, or not (Settings). Not used, its config is written flat at the next write.
    pub(crate) fn set_use_apo(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.model.use_apo == on {
            return;
        }
        self.model.use_apo = on;
        self.model.mark_dirty();
        self.changed(cx);
    }

    /// The engine's filters matched to the analog curve, or the cookbook's (Settings).
    pub(crate) fn set_matched_filters(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.model.matched_filters == on {
            return;
        }
        self.model.matched_filters = on;
        self.model.mark_dirty();
        self.changed(cx);
    }

    /// Puts rustyeq's own engine on the device Windows plays through, or takes it off.
    pub(crate) fn set_up_own_engine(&mut self, install: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.outputs.default_id.clone() {
            self.set_up_own_engine_on(id, install, cx);
        }
    }

    /// Puts rustyeq's own engine on an output device (its endpoint id), or takes it off. Windows asks for administrator
    /// rights; its audio restarts, a second of silence.
    pub(crate) fn set_up_own_engine_on(&mut self, id: String, install: bool, cx: &mut Context<Self>) {
        if self.own_busy {
            return;
        }
        self.own_busy = true;
        self.own_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ran = cx.background_executor().spawn(async move { crate::own_engine::run_setup(install, &id) }).await;
            let own = cx.background_executor().spawn(async { crate::own_engine::status() }).await;
            let _ = this.update(cx, |v, cx| {
                v.own_busy = false;
                v.own_error = ran.err();
                v.take_own(own, cx);
                cx.notify();
            });
        })
        .detach();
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

/// The name on the chip: the engine that plays the tone on the device Windows plays through. rustyeq's engine unless
/// Equalizer APO does (it alone is there, or it was chosen), and rustyeq's engine too when neither is installed yet: that
/// is the one the window offers.
pub(crate) fn engine_name(view: &EqWindow) -> &'static str {
    if !view.model.use_apo {
        return t!("rustyeq motoru");
    }
    let own_here = view.own_heard() != crate::own_engine::Heard::NotInstalled;
    let apo_plays = if own_here { view.model.play_with_apo } else { view.model.engine != crate::model::Engine::Missing };
    if apo_plays { "Equalizer APO" } else { t!("rustyeq motoru") }
}

/// The chip: a dot in the colour of how things stand, and the engine's name. It opens the engine menu.
pub(super) fn chip(view: &mut EqWindow, image: Arc<RenderImage>, width: f32, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let level = view.engine_status().level;
    let name = engine_name(view);
    let probe = view.menu_anchor[Menu::Engine as usize].clone();
    div()
        .id("engine-chip")
        .relative()
        .flex_shrink_0()
        .cursor_pointer()
        .w(px(width))
        .h(px(PILL_H))
        .child(canvas(move |b, _, _| probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, window, cx| {
                v.toggle_menu(Menu::Engine, window, cx);
                cx.stop_propagation(); // the header is the title bar: a press here must not start dragging the window
            }),
        )
        .child(img(image).absolute().top_0().left_0().w(px(width)).h(px(PILL_H)))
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
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).truncate().child(name)),
        )
}
