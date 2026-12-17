//! The bar that edits the selected band: which kind of filter it is, its three numbers, and its removal.

use eq_core::filter::Kind;
use eq_core::tone::Band;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{ASH, ASH_DIM, EqWindow, INK, YOLK};
use crate::i18n::number;
use crate::model::parse_number;
use crate::t;

const KINDS: [Kind; 5] = [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::HighPass, Kind::LowPass];
/// The fields' widths: frequency, gain, width.
const FIELD_W: [f32; 3] = [72.0, 68.0, 60.0];
const UNITS: [&str; 3] = ["Hz", "dB", "Q"];

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Peak => t!("Tepe"),
        Kind::LowShelf => t!("Alçak raf"),
        Kind::HighShelf => t!("Yüksek raf"),
        Kind::HighPass => t!("Alt kesme"),
        Kind::LowPass => t!("Üst kesme"),
    }
}

/// A band's three numbers as the fields show them: frequency, gain, width. No plus on a frequency or a width, and no
/// more decimals than say something; the gain keeps its sign and its tenth.
pub(crate) fn field_text(b: &Band) -> [String; 3] {
    let plain = |v: f32, decimals: usize| {
        let s = number(v, decimals);
        let s = s.trim_start_matches('+');
        if decimals > 0 { s.trim_end_matches('0').trim_end_matches([',', '.']).to_owned() } else { s.to_owned() }
    };
    [plain(b.freq, if b.freq < 100.0 { 1 } else { 0 }), number(b.gain_db, 1), plain(b.q, 2)]
}

impl EqWindow {
    /// The three fields, made the first time a band is selected.
    fn band_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) -> [Entity<InputState>; 3] {
        if let Some(inputs) = &self.band_inputs {
            return inputs.clone();
        }
        let inputs: [Entity<InputState>; 3] = std::array::from_fn(|_| cx.new(|cx| InputState::new(window, cx)));
        for (k, input) in inputs.iter().enumerate() {
            let sub = cx.subscribe_in(input, window, move |v: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    v.apply_field(k, cx);
                    // back to the window, so that the keys are the curve's again and the field shows what was taken
                    v.focus.focus(window, cx);
                }
                InputEvent::Blur => v.apply_field(k, cx),
                _ => {}
            });
            self._subscriptions.push(sub);
        }
        self.band_inputs = Some(inputs.clone());
        inputs
    }

    /// Takes what was typed into field `k` for the selected band. `band_synced` holds the text each field was last
    /// given or last had taken from it, so a field that was only looked at changes nothing.
    fn apply_field(&mut self, k: usize, cx: &mut Context<Self>) {
        let (Some(i), Some(inputs)) = (self.selected, self.band_inputs.clone()) else { return };
        let typed = inputs[k].read(cx).value().to_string();
        if typed == self.band_synced[k] {
            return;
        }
        // nonsense is not taken: the field goes back to what the band has, the next time it is drawn
        self.band_synced[k] = typed.clone();
        let Some(v) = parse_number(&typed) else {
            cx.notify();
            return;
        };
        match k {
            0 => self.model.set_values(i, Some(v), None, None),
            1 => self.model.set_values(i, None, Some(v), None),
            _ => self.model.set_values(i, None, None, Some(v)),
        }
        self.changed(cx);
    }

    /// Before the selection moves or goes: what is still being typed belongs to the band it was typed for.
    pub(super) fn commit_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inputs) = self.band_inputs.clone() else { return };
        for (k, input) in inputs.iter().enumerate() {
            if input.focus_handle(cx).is_focused(window) {
                self.apply_field(k, cx);
            }
        }
        self.focus.focus(window, cx);
    }

    /// Shows the band's numbers in the fields, except in one that is being typed into.
    fn sync_fields(&mut self, band: &Band, window: &mut Window, cx: &mut Context<Self>) -> [Entity<InputState>; 3] {
        let inputs = self.band_fields(window, cx);
        for (k, text) in field_text(band).into_iter().enumerate() {
            if text != self.band_synced[k] && !inputs[k].focus_handle(cx).is_focused(window) {
                inputs[k].update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                self.band_synced[k] = text;
            }
        }
        inputs
    }
}

fn chip(i: usize, kind: Kind, band: &Band, cx: &mut Context<EqWindow>) -> Stateful<Div> {
    let (on, fixed) = (kind == band.kind, band.role.is_some());
    div()
        .id(("band-kind", kind as usize))
        .px(px(11.))
        .py(px(5.))
        .rounded_full()
        .text_size(px(12.5))
        .child(kind_name(kind))
        .when(on, |chip| chip.bg(rgb(YOLK)).text_color(rgb(INK)).font_weight(FontWeight::SEMIBOLD))
        .when(!on, |chip| chip.cursor_pointer().text_color(rgba(ASH_DIM)).hover(|s| s.bg(rgba(0xffffff1c)).text_color(rgb(ASH))))
        .when(!fixed, |chip| {
            chip.on_click(cx.listener(move |v, _, _, cx| {
                v.model.set_kind(i, kind);
                v.changed(cx);
            }))
        })
}

/// The bar for the selected band, laid over the top of the stage where the legend is otherwise.
pub(super) fn bar(view: &mut EqWindow, window: &mut Window, cx: &mut Context<EqWindow>) -> Option<Div> {
    if view.testing() {
        return None;
    }
    let i = view.selected?;
    let band = view.model.tone.bands.get(i)?.clone();
    let inputs = view.sync_fields(&band, window, cx);
    // a knob's band is the shelf its knob turns: it shows what it is and offers nothing else
    let kinds: Vec<Kind> = if band.role.is_some() { vec![band.kind] } else { KINDS.to_vec() };
    let field = |k: usize| {
        h_flex()
            .gap(px(5.))
            .items_center()
            .child(div().w(px(FIELD_W[k])).child(Input::new(&inputs[k]).small()))
            .child(div().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(UNITS[k]))
    };
    Some(
        h_flex()
            .absolute()
            .left(px(12.))
            .top(px(8.))
            .gap(px(12.))
            .items_center()
            .p(px(4.))
            .pr(px(10.))
            .rounded_full()
            .bg(rgba(0x140304e6))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .occlude()
            // a press on the bar is the bar's: it neither takes a point under it nor lets the selection go
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(h_flex().gap(px(2.)).children(kinds.into_iter().map(|kind| chip(i, kind, &band, cx))))
            .child(field(0))
            .when(!band.kind.is_pass(), |bar| bar.child(field(1)))
            .child(field(2))
            .when(band.role.is_none(), |bar| {
                bar.child(
                    div()
                        .id("band-remove")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgba(0xffffff1f))
                        .hover(|s| s.bg(rgb(0xff3b1f)).text_color(rgb(0xffffff)))
                        .text_size(px(12.5))
                        .child(t!("Sil"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.model.remove_point(i);
                            v.selected = None;
                            v.changed(cx);
                        })),
                )
            }),
    )
}

#[cfg(test)]
mod tests {
    use eq_core::filter::Kind;
    use eq_core::tone::Band;

    use super::field_text;
    use crate::model::parse_number;

    #[test]
    fn the_fields_show_a_band_as_one_would_write_it() {
        let cut = Band { kind: Kind::Peak, freq: 60.0, gain_db: -4.0, q: 10.0, role: None };
        let shelf = Band { kind: Kind::LowShelf, freq: 61.5, gain_db: 4.0, q: 0.71, role: None };
        {
            let _tr = crate::i18n::test_language("tr");
            assert_eq!(field_text(&cut), ["60", "\u{2212}4,0", "10"]);
            assert_eq!(field_text(&shelf), ["61,5", "+4,0", "0,71"]);
        }
        let _en = crate::i18n::test_language("en");
        assert_eq!(field_text(&shelf), ["61.5", "+4.0", "0.71"]);
        assert_eq!(field_text(&Band { freq: 1220.0, q: 1.4, ..cut.clone() })[0], "1220");
    }

    #[test]
    fn what_a_field_shows_reads_back_as_the_same_number() {
        let _tr = crate::i18n::test_language("tr");
        let band = Band { kind: Kind::Peak, freq: 61.5, gain_db: -4.3, q: 0.71, role: None };
        let read: Vec<f32> = field_text(&band).iter().map(|t| parse_number(t).unwrap()).collect();
        assert_eq!(read, [61.5, -4.3, 0.71]);
    }
}
