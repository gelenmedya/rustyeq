//! What the window says when Equalizer APO is not there, or its config is not ours, or it could not be written.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::{ASH, ASH_DIM, CONTENT_W, EqWindow, INK, STAGE_H, YOLK};
use crate::model::Engine;
use crate::t;

const DOWNLOAD_URL: &str = "https://sourceforge.net/projects/equalizerapo/";

/// A small flat button for the strips: yellow for the thing to do, glass for the rest.
fn small(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    let el = div().id(id).px(px(14.)).py(px(6.)).rounded_full().cursor_pointer().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(label);
    if primary { el.bg(rgb(YOLK)).text_color(rgb(INK)) } else { el.bg(rgba(0xffffff24)).text_color(rgb(ASH)) }
}

/// The strip that says the tone is not heard because the device Windows plays through has no Equalizer APO, or that a
/// device change is waiting for a restart.
fn device_strip(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Option<Div> {
    use eq_win::devices::Coverage;
    if view.banner_closed || view.model.engine == Engine::Missing || !view.model.use_apo {
        return None;
    }
    let not_covered = view.outputs.coverage() == Coverage::NotCovered;
    if !not_covered && !view.restart_needed() {
        return None;
    }
    let text = view.engine_status().headline;
    let row = h_flex()
        .absolute()
        .left(px(12.))
        .right(px(12.))
        .top(px(44.))
        .px(px(16.))
        .py(px(8.))
        .gap(px(10.))
        .items_center()
        .rounded(px(22.))
        .bg(rgba(0x000000d1))
        .child(div().flex_1().min_w_0().text_size(px(13.5)).child(text));
    let row = if not_covered && !view.selector_open {
        row.child(small("device-strip", t!("Aygıtları seç"), true).on_click(cx.listener(|v, _, _, cx| v.open_device_selector(cx))))
    } else {
        row
    };
    Some(row.child(small("close-device-strip", t!("Kapat"), false).on_click(cx.listener(|v, _, _, cx| {
        v.banner_closed = true;
        cx.notify();
    }))))
}

/// The panel that stands in for the stage and cards while no engine is installed: rustyeq's own is offered first, put on
/// the device Windows plays through; Equalizer APO stays an option.
pub fn missing(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    let has_dll = crate::own_engine::dll_beside_exe().is_some();
    let mut panel = v_flex()
        .w(px(CONTENT_W))
        .h(px(STAGE_H))
        .items_center()
        .justify_center()
        .gap(px(12.))
        .rounded(px(26.))
        .bg(rgba(0x00000052))
        .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(t!("Ses motoru kurulu değil")))
        .child(div().text_size(px(14.5)).text_color(rgba(ASH_DIM)).child(t!("rustyeq tonu kendi motoruyla bütün Windows sesine uygular. Kurmak yönetici izni ister; Windows sesi bir an kesilir.")));
    panel = if view.own_busy {
        panel.child(div().mt(px(6.)).text_size(px(14.)).text_color(rgba(ASH_DIM)).child(t!("Kuruluyor: Windows izin isteyecek")))
    } else if has_dll {
        panel.child(small("install-engine", t!("rustyeq motorunu kur"), true).mt(px(6.)).on_click(cx.listener(|v, _, _, cx| v.set_up_own_engine(true, cx))))
    } else {
        panel.child(div().mt(px(6.)).text_size(px(14.)).text_color(rgba(ASH_DIM)).child(t!("Bu kopyada motor dosyası yok")))
    };
    if let Some(e) = &view.own_error {
        panel = panel.child(div().text_size(px(13.)).text_color(rgba(ASH_DIM)).child(format!("{}: {e}", t!("Olmadı"))));
    }
    // Equalizer APO as the other way: turned on here when it is installed, its download page when it is not
    if view.model.engine != Engine::Missing {
        panel.child(small("use-apo", t!("Ya da Equalizer APO'yu kullan"), false).mt(px(4.)).on_click(cx.listener(|v, _, _, cx| v.set_use_apo(true, cx))))
    } else {
        panel.child(small("download", t!("Ya da Equalizer APO'yu kullan: indirme sayfası"), false).mt(px(4.)).on_click(cx.listener(|_, _, _, cx| cx.open_url(DOWNLOAD_URL))))
    }
}

/// A strip over the top of the stage, when the engine is there but not doing what the window shows.
pub fn strip(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Option<Div> {
    if let Some(row) = device_strip(view, cx) {
        return Some(row);
    }
    if !view.model.use_apo {
        return None; // the strips below are all Equalizer APO's
    }
    let (text, action): (String, &'static str) = match &view.model.engine {
        Engine::NotOurs if view.banner_closed => return None,
        Engine::NotOurs if view.was_ours => (t!("Equalizer APO şu an başka bir ayar kullanıyor").to_owned(), t!("Devral")),
        Engine::NotOurs => (t!("rustyeq henüz devrede değil").to_owned(), t!("Tonu aç")),
        Engine::WriteFailed(e) => (format!("{}: {e}", t!("Ayar klasörüne yazılamadı")), t!("Yeniden dene")),
        Engine::Ready | Engine::Missing => return None,
    };
    let failed = matches!(view.model.engine, Engine::WriteFailed(_));
    let mut row = h_flex()
        .absolute()
        .left(px(12.))
        .right(px(12.))
        .top(px(44.))
        .px(px(16.))
        .py(px(8.))
        .gap(px(10.))
        .items_center()
        .rounded(px(22.))
        .bg(rgba(0x000000d1))
        .child(div().flex_1().min_w_0().text_size(px(13.5)).child(text))
        .child(small("take-over", action, true).on_click(cx.listener(|v, _, _, cx| v.take_over(cx))));
    if !failed {
        row = row
            .child(small("device", t!("Aygıtları seç"), false).on_click(cx.listener(|v, _, _, cx| v.open_device_selector(cx))))
            .child(small("close-banner", t!("Kapat"), false).on_click(cx.listener(|v, _, _, cx| {
                v.banner_closed = true;
                cx.notify();
            })));
    }
    Some(row)
}
