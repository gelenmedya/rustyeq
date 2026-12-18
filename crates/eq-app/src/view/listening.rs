//! The two tests by ear, in the window: a panel where the cards are, the tone played through the default output, and
//! Equalizer APO holding a flat tone for as long as a test runs.

use eq_core::config::{Mode, config_text};
use eq_core::hearing::{Answer, Mark};
use eq_core::tone::Band;
use eq_win::TonePlayer;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::cards::CARD_H;
use super::{ASH, ASH_DIM, CONTENT_W, EqWindow, INK, YOLK};
use crate::listening::{MarkKind, Outcome, Phase, Session, ToneRequest, Which};
use crate::model::Engine;
use crate::t;

/// What the panel in place of the cards is showing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TestUi {
    Closed,
    /// "Which test?"
    Choosing,
    Running,
    /// The speaker test is over: the limit it found, if it found one.
    LimitResult(Option<f32>),
    /// The room test is over: cuts offered for what booms, and where the sound vanishes.
    RoomResult { cuts: Vec<Band>, vanishes: Vec<f32> },
    /// The output device could not be opened.
    Failed(String),
}

impl EqWindow {
    pub(crate) fn testing(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn in_room_test(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.phase == Phase::Room)
    }

    fn play(&self, request: ToneRequest) {
        let Some(player) = &self.player else { return };
        match request {
            ToneRequest::Steady(hz) => player.set(Some(hz)),
            ToneRequest::Glide { from, to, secs } => player.glide(from, to, secs),
            ToneRequest::Silence => player.set(None),
        }
    }

    /// Where the test tone is now, for the cursor on the stage.
    pub(crate) fn probe_hz(&self) -> Option<f32> {
        if self.in_room_test() { self.player.as_ref().and_then(TonePlayer::hz) } else { None }
    }

    /// The room test's tone taken over by hand: it stays where the pointer puts it.
    pub(crate) fn scrub(&mut self, hz: f32) {
        if let Some(player) = &self.player {
            player.set(Some(hz.clamp(20.0, 300.0)));
        }
    }

    fn start_test(&mut self, which: Which, cx: &mut Context<Self>) {
        let player = match TonePlayer::start() {
            Ok(p) => p,
            Err(e) => {
                self.test_ui = TestUi::Failed(e.to_string());
                cx.notify();
                return;
            }
        };
        // the speakers and the room are judged without the tone: Equalizer APO holds a flat one until the test ends
        if let (Engine::Ready, Some(apo)) = (&self.model.engine, &self.apo)
            && let Err(e) = apo.begin_test(&config_text(&self.model.tone, None, Mode::Flat, None))
        {
            log::warn!("the flat tone for the test could not be written: {e}");
        }
        if self.model.own_engine
            && let Err(e) = crate::own_engine::write_program(&eq_dsp::Program::flat())
        {
            log::warn!("the flat tone for the test could not be written for the engine: {e}");
        }
        let session = Session::start(which);
        self.player = Some(player);
        self.play(session.tone());
        self.session = Some(session);
        self.test_ui = TestUi::Running;
        cx.notify();
    }

    /// Stops the sound and gives the engine the user's tone back.
    fn stop_test(&mut self) -> Option<Session> {
        let session = self.session.take();
        self.player = None;
        if session.is_some()
            && self.model.own_engine
            && let Err(e) = crate::own_engine::write_program(&self.model.program())
        {
            log::warn!("the tone could not be put back for the engine after the test: {e}");
        }
        if session.is_some()
            && let (Engine::Ready, Some(apo)) = (&self.model.engine, &self.apo)
            && let Err(e) = apo.end_test(&self.model.text())
        {
            log::warn!("the tone could not be put back after the test: {e}");
            self.model.engine = Engine::WriteFailed(e.to_string());
        }
        session
    }

    pub(crate) fn cancel_test(&mut self, cx: &mut Context<Self>) {
        self.stop_test();
        self.test_ui = TestUi::Closed;
        cx.notify();
    }

    fn finish_test(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.stop_test() else { return };
        self.test_ui = match session.finish() {
            Outcome::Limit(found) => {
                self.model.apply_outcome(Outcome::Limit(found));
                TestUi::LimitResult(found)
            }
            Outcome::Room(marks) => {
                let vanishes = marks.iter().filter_map(|m| if let Mark::Vanishes(hz) = m { Some(*hz) } else { None }).collect();
                TestUi::RoomResult { cuts: self.model.apply_outcome(Outcome::Room(marks)), vanishes }
            }
        };
        self.model.mark_dirty();
        self.changed(cx);
    }

    /// One step of a running test, then the tone that step calls for; the test ends itself when it is done.
    fn advance(&mut self, step: impl FnOnce(&mut Session), cx: &mut Context<Self>) {
        let Some(session) = &mut self.session else { return };
        step(session);
        let (done, tone) = (session.phase == Phase::Done, session.tone());
        if done {
            self.finish_test(cx);
        } else {
            self.play(tone);
            cx.notify();
        }
    }

    /// G, K and I mark what is heard at the frequency sounding now.
    pub(crate) fn mark_now(&mut self, kind: MarkKind, cx: &mut Context<Self>) {
        let Some(hz) = self.probe_hz() else { return };
        if let Some(session) = &mut self.session {
            session.mark((hz * 2.0).round() / 2.0, kind);
            cx.notify();
        }
    }

    /// The marks to draw: the running test's while it runs, the kept ones otherwise.
    pub(crate) fn shown_marks(&self) -> &[Mark] {
        self.session.as_ref().map_or(&self.model.marks, |s| &s.marks)
    }
}

impl Drop for EqWindow {
    /// A window closed in the middle of a test must not leave the engine flat; and what was set in the last half
    /// second before closing is remembered too.
    fn drop(&mut self) {
        self.stop_test();
        self.model.settings().save();
    }
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let el = div().id(id).px(px(16.)).py(px(8.)).rounded_full().cursor_pointer().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(label.into());
    if primary { el.bg(rgb(YOLK)).text_color(rgb(INK)) } else { el.bg(rgba(0xffffff24)).text_color(rgb(ASH)) }
}

fn big(text: impl Into<SharedString>) -> Div {
    div().text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text.into())
}

/// The panel that takes the cards' place while a test is chosen, run or summed up.
pub fn panel(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    let help = t!("Bu testler ani değişiklikleri ve sınırı bulur, mutlak düzeyi değil; kulak alçak tonlara daha az duyarlıdır.");
    let cancel = |cx: &mut Context<EqWindow>| button("test-cancel", t!("Vazgeç"), false).on_click(cx.listener(|v, _, _, cx| v.cancel_test(cx)));
    let close = |cx: &mut Context<EqWindow>| {
        button("test-close", t!("Tamam"), true).on_click(cx.listener(|v, _, _, cx| {
            v.test_ui = TestUi::Closed;
            cx.notify();
        }))
    };
    let frame = v_flex().w(px(CONTENT_W)).h(px(CARD_H)).px(px(24.)).py(px(16.)).gap(px(10.)).justify_center().rounded(px(28.)).bg(rgba(0x00000066));
    let phase = view.session.as_ref().map(|s| s.phase);

    match (view.test_ui.clone(), phase) {
        (TestUi::Choosing, _) => frame
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(t!("Neyi test edelim?")))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(button("test-limit", t!("Hoparlörün alt sınırı"), true).on_click(cx.listener(|v, _, _, cx| v.start_test(Which::Limit, cx))))
                    .child(button("test-room", t!("Oda (oturduğun yer)"), true).on_click(cx.listener(|v, _, _, cx| v.start_test(Which::Room, cx))))
                    .child(cancel(cx)),
            )
            .child(note(help)),
        (TestUi::Running, Some(Phase::Level)) => frame
            .child(div().text_size(px(16.)).child(t!("Bu tonu rahat bir düzeye getir. Sonraki tonlarda sesi yükseltme.")))
            .child(h_flex().gap(px(10.)).child(button("test-ready", t!("Hazırım"), true).on_click(cx.listener(|v, _, _, cx| v.advance(Session::level_ok, cx)))).child(cancel(cx))),
        (TestUi::Running, Some(Phase::Limit { .. })) => {
            let hz = match view.session.as_ref().map(Session::tone) {
                Some(ToneRequest::Steady(hz)) => hz,
                _ => 0.0,
            };
            let answer = |id: &'static str, label: &'static str, a: Answer, cx: &mut Context<EqWindow>| {
                button(id, label, a == Answer::Clean).on_click(cx.listener(move |v, _, _, cx| v.advance(|s| s.answer(a), cx)))
            };
            frame
                .child(h_flex().gap(px(16.)).items_center().child(big(format!("{hz} Hz"))).child(note(help)))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .child(answer("test-clean", t!("Temiz duyuyorum"), Answer::Clean, cx))
                        .child(answer("test-rough", t!("Bozuk ya da tıkırtılı"), Answer::Rough, cx))
                        .child(answer("test-silent", t!("Duymuyorum"), Answer::Silent, cx))
                        .child(button("test-again", t!("Yeniden çal"), false).on_click(cx.listener(|v, _, _, cx| {
                            if let Some(tone) = v.session.as_ref().map(Session::repeat) {
                                v.play(ToneRequest::Silence);
                                v.play(tone);
                            }
                            cx.notify();
                        })))
                        .child(cancel(cx)),
                )
        }
        (TestUi::Running, Some(Phase::Room)) => {
            let hz = view.probe_hz().unwrap_or(0.0);
            let mark = |id: &'static str, label: &'static str, kind: MarkKind, cx: &mut Context<EqWindow>| {
                button(id, label, false).on_click(cx.listener(move |v, _, _, cx| v.mark_now(kind, cx)))
            };
            frame
                .child(h_flex().gap(px(16.)).items_center().child(big(format!("{hz:.0} Hz"))).child(note(t!("Ton kayarken duyduğunu işaretle; eğrinin üstünde sürükleyerek tonu kendin de gezdirebilirsin."))))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .child(mark("mark-boom", t!("Gürlüyor (G)"), MarkKind::Booms, cx))
                        .child(mark("mark-vanish", t!("Kayboluyor (K)"), MarkKind::Vanishes, cx))
                        .child(mark("mark-good", t!("İyi (I)"), MarkKind::Good, cx))
                        .child(button("test-end", t!("Bitir"), true).on_click(cx.listener(|v, _, _, cx| v.advance(Session::end_room, cx))))
                        .child(cancel(cx)),
                )
        }
        (TestUi::LimitResult(found), _) => {
            let text = match found {
                Some(hz) => t!("Bu hoparlör senin kulağınla {N} Hz'e kadar temiz iniyor").replace("{N}", &format!("{hz}")),
                None => t!("Temiz duyulan bir ton çıkmadı; ses düzeyini biraz açıp yeniden dene.").to_owned(),
            };
            let boxed = view.model.box_limit_hz().filter(|_| found.is_some() && view.model.speaker.as_ref().is_some_and(|s| !s.name.is_empty()));
            frame
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(text))
                .children(boxed.map(|hz| note(t!("Üreticinin verdiği sınır: {N} Hz").replace("{N}", &format!("{hz:.0}")))))
                .child(h_flex().child(close(cx)))
        }
        (TestUi::RoomResult { cuts, vanishes }, _) => {
            let mut list = h_flex().gap(px(16.)).flex_wrap();
            for (i, cut) in cuts.iter().enumerate() {
                let (taken, hz) = (cut.clone(), cut.freq);
                let drop_offer = move |v: &mut EqWindow| {
                    if let TestUi::RoomResult { cuts, .. } = &mut v.test_ui {
                        cuts.retain(|c| c.freq != hz);
                    }
                };
                list = list.child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(15.))
                        .child(t!("{N} Hz'de 3 dB kes").replace("{N}", &format!("{hz}")))
                        .child(button(("cut-add", i), t!("Ekle"), true).on_click(cx.listener(move |v, _, _, cx| {
                            v.model.accept_cut(taken.clone());
                            drop_offer(v);
                            v.changed(cx);
                        })))
                        .child(button(("cut-skip", i), t!("Geç"), false).on_click(cx.listener(move |v, _, _, cx| {
                            drop_offer(v);
                            cx.notify();
                        }))),
                );
            }
            let nothing = cuts.is_empty() && vanishes.is_empty();
            frame
                .children(nothing.then(|| div().text_size(px(16.)).child(t!("İşaretlenen bir yer yok."))))
                .child(list)
                .children(vanishes.iter().map(|hz| note(t!("{N} Hz civarı ekolayzırla doldurulamaz; hoparlörleri ya da oturduğun yeri oynatmak işe yarar").replace("{N}", &format!("{hz:.0}")))))
                .child(h_flex().child(close(cx)))
        }
        (TestUi::Failed(e), _) => frame.child(div().text_size(px(16.)).child(format!("{}: {e}", t!("Ses çıkışı açılamadı")))).child(h_flex().child(close(cx))),
        _ => frame,
    }
}
