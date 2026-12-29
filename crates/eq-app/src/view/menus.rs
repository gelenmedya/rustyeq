//! The menus the header opens: which speakers, which tone, the sound engine, and which language.

use eq_core::autoeq::{Entry, search};
use eq_core::speaker::builtin;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{ASH, ASH_DIM, EqWindow, INK, YOLK};
use crate::i18n::Lang;
use crate::model::SpeakerChoice;
use crate::t;
use crate::tones;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Menu {
    Speaker,
    Tone,
    Engine,
    Language,
    Settings,
}

const PANEL_W: f32 = 372.0;
/// The language list is as tall as this at most; the window is not much taller than it.
const LANGUAGE_LIST_H: f32 = 440.0;
/// The box value is stepped, not typed: 5 Hz at a time between these.
const BOX_HZ: (f32, f32, f32) = (20.0, 300.0, 5.0);

impl EqWindow {
    pub(crate) fn toggle_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu == Some(menu) {
            self.close_menu(window, cx);
            return;
        }
        self.menu = Some(menu);
        match menu {
            Menu::Tone => {
                self.mcp_copied = false;
                self.user_tones = tones::load_user();
                if self.name_input.is_none() {
                    let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Tonun adı")));
                    self._subscriptions.push(cx.subscribe_in(&input, window, |v, _, ev: &InputEvent, window, cx| {
                        if let InputEvent::PressEnter { .. } = ev {
                            v.save_tone(window, cx);
                        }
                    }));
                    self.name_input = Some(input);
                }
            }
            Menu::Language | Menu::Settings => {}
            Menu::Engine => {
                self.outputs = eq_win::devices::outputs();
                self.selector_error = None;
            }
            Menu::Speaker => {
                self.box_hz = self.model.custom_limit_hz.unwrap_or(60.0);
                self.headphone_error = false;
                if self.headphone_input.is_none() {
                    let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Kulaklık ya da hoparlör ara")));
                    self._subscriptions.push(cx.subscribe_in(&input, window, |v, input, ev: &InputEvent, _, cx| {
                        if let InputEvent::Change = ev {
                            v.headphone_query = input.read(cx).value().to_string();
                            cx.notify();
                        }
                    }));
                    self.headphone_input = Some(input);
                }
                if let Some(input) = self.headphone_input.clone() {
                    input.update(cx, |state, cx| state.set_value("", window, cx));
                }
                self.headphone_query.clear();
                self.load_headphones(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        // a menu may have put another tone in place: the band that was being edited may be gone
        self.selected = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Asks for AutoEq's list, once: from disk when it is fresh, else from GitHub, away from the window's thread.
    fn load_headphones(&mut self, cx: &mut Context<Self>) {
        if self.headphones_loading || matches!(self.headphones, Some(Ok(_))) {
            return;
        }
        self.headphones_loading = true;
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async { crate::autoeq::index() }).await;
            let _ = this.update(cx, |v, cx| {
                v.headphones_loading = false;
                if let Err(e) = &list {
                    log::warn!("the list of headphones could not be had: {e}");
                }
                v.headphones = Some(list);
                cx.notify();
            });
        })
        .detach();
    }

    /// Headphones picked from the list: their correction is fetched (or read from disk), then they are what is listened on.
    fn choose_headphone(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        self.headphone_busy = Some(entry.name.clone());
        self.headphone_error = false;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let wanted = entry.clone();
            let fetched = cx.background_executor().spawn(async move { crate::autoeq::correction(&wanted).map(|c| (c, crate::autoeq::measurement_at(&crate::autoeq::dir(), &wanted))) }).await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.headphone_busy = None;
                match fetched {
                    Ok((correction, measured)) => {
                        let source = if entry.speakers { correction.measured_by.unwrap_or_else(|| "spinorama.org".into()) } else { entry.source };
                        v.model.set_headphone(crate::settings::Headphone { name: entry.name, source, path: entry.path, bands: correction.bands, speakers: entry.speakers, measured });
                        v.close_menu(window, cx);
                        v.changed(cx);
                    }
                    Err(e) => {
                        log::warn!("the correction could not be had: {e}");
                        v.headphone_error = true;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Switches the interface language now and keeps it in the settings ("system" follows Windows again).
    fn choose_language(&mut self, lang: Lang, window: &mut Window, cx: &mut Context<Self>) {
        let code = lang.code();
        self.model.language = (lang != Lang::System).then(|| code.to_owned());
        crate::i18n::set_language(crate::i18n::pick_language(self.model.language.as_deref(), &crate::i18n::windows_locale()));
        self.close_menu(window, cx);
        self.changed(cx);
    }

    fn choose_speaker(&mut self, choice: SpeakerChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.model.set_speaker(choice);
        self.close_menu(window, cx);
        self.changed(cx);
    }

    fn save_tone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.name_input.clone() else { return };
        let name = input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        match tones::save_user(&name, &self.model.tone) {
            Ok(_) => {
                self.model.tone_name = Some(name);
                input.update(cx, |s, cx| s.set_value("", window, cx));
                self.close_menu(window, cx);
                self.changed(cx);
            }
            Err(e) => log::warn!("the tone could not be saved: {e}"),
        }
    }
}

/// One line of a menu.
fn row(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .px(px(12.))
        .py(px(9.))
        .gap(px(10.))
        .items_center()
        .rounded(px(12.))
        .cursor_pointer()
        .text_size(px(15.))
        .when(chosen, |row| row.bg(rgba(0xffffff0f)))
        .hover(|s| s.bg(rgba(0xffffff1c)))
        .child(mark(chosen))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}

fn small(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    let el = div().id(id).px(px(12.)).py(px(5.)).rounded_full().cursor_pointer().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(label.into());
    if primary { el.bg(rgb(YOLK)).text_color(rgb(INK)) } else { el.bg(rgba(0xffffff24)).text_color(rgb(ASH)) }
}

/// The mark in front of a line: lit for the one that is chosen.
fn mark(chosen: bool) -> Div {
    div().flex_shrink_0().w(px(7.)).h(px(7.)).rounded_full().bg(if chosen { rgb(YOLK) } else { rgba(0xffffff1f) })
}

/// A round glass button with one sign on it: the − and + of the stepper.
fn round(id: impl Into<ElementId>, sign: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(px(30.))
        .h(px(30.))
        .rounded_full()
        .cursor_pointer()
        .bg(rgba(0xffffff1c))
        .hover(|s| s.bg(rgba(0xffffff38)))
        .active(|s| s.bg(rgba(0xffffff14)))
        .text_size(px(17.))
        .child(sign)
}

/// A line of a menu that does something instead of choosing something: quieter, and without a mark.
fn action(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    h_flex()
        .id(id)
        .pl(px(29.))
        .pr(px(12.))
        .py(px(9.))
        .items_center()
        .rounded(px(12.))
        .cursor_pointer()
        .text_size(px(15.))
        .text_color(rgba(ASH_DIM))
        .hover(|s| s.bg(rgba(0xffffff1c)).text_color(rgb(ASH)))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}

/// The Equalizer APO menu: what is wrong, if anything; the output devices and which carry it; its device selector;
/// whose its config is; and the way back to what it had before rustyeq.
fn engine_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    use crate::engine_status::Level;
    let status = view.engine_status();
    let note = |text: String| div().px(px(12.)).text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text);
    let not_covered = view.outputs.coverage() == eq_win::devices::Coverage::NotCovered;
    let mut list = v_flex().child(
        h_flex()
            .px(px(12.))
            .pt(px(8.))
            .pb(px(4.))
            .gap(px(10.))
            .items_start()
            .child(div().mt(px(6.)).flex_shrink_0().w(px(9.)).h(px(9.)).rounded_full().bg(rgb(super::engine::dot_colour(status.level))))
            .child(div().flex_1().min_w_0().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(status.headline.clone())),
    );
    let use_apo = view.model.use_apo;
    if use_apo && not_covered && view.own_heard() == crate::own_engine::Heard::NotInstalled {
        list = list.child(note(t!("Windows sesi bu aygıttan çalıyor. Equalizer APO'yu ona da kur, sonra bilgisayarı yeniden başlat.").to_owned()).pb(px(6.)));
    }
    list = own_engine_rows(view, list, cx);
    // Equalizer APO's part only when it is used (Settings)
    if !use_apo || view.model.engine == crate::model::Engine::Missing {
        return list;
    }
    list = list.child(rule()).child(note("Equalizer APO".to_owned()).pt(px(4.)).pb(px(2.)));
    let default = view.outputs.default_id.clone();
    for (n, d) in view.outputs.devices.iter().filter(|d| d.present).enumerate() {
        list = list.child(
            h_flex()
                .id(("output-device", n))
                .px(px(12.))
                .py(px(7.))
                .gap(px(10.))
                .items_center()
                .text_size(px(15.))
                .child(mark(d.apo))
                .child(div().flex_1().min_w_0().truncate().when(!d.apo, |t| t.text_color(rgba(ASH_DIM))).child(d.name.clone()))
                .when(default.as_deref() == Some(d.id.as_str()), |row| row.child(div().flex_shrink_0().text_size(px(12.5)).text_color(rgb(YOLK)).child(t!("şu an çalan")))),
        );
    }
    let absent = view.outputs.absent_with_apo();
    if absent > 0 {
        list = list.child(note(t!("Bağlı olmayan {N} aygıtta da kurulu").replace("{N}", &absent.to_string())).pb(px(4.)));
    }
    list = list.child(note(t!("Yanan nokta: Equalizer APO o aygıtta kurulu").to_owned()).pb(px(6.)));
    let selector = h_flex().px(px(12.)).py(px(6.)).gap(px(10.)).items_center();
    let selector = if view.selector_open {
        selector.child(note(t!("Aygıt seçici açık: seçimi yapıp kapat").to_owned()).px(px(0.)))
    } else {
        selector
            .child(small("device-selector", t!("Aygıtları seç"), not_covered || status.level == Level::Bad).px(px(16.)).py(px(8.)).on_click(cx.listener(|v, _, _, cx| v.open_device_selector(cx))))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(t!("Yönetici izni ister. Değişiklik yeniden başlatınca geçerli olur.")))
    };
    list = list.child(selector);
    if let Some(e) = &view.selector_error {
        list = list.child(note(t!("Aygıt seçici açılamadı: {N}").replace("{N}", e)).pb(px(4.)));
    }
    let whose = match &view.model.engine {
        crate::model::Engine::Ready => t!("Ayarını rustyeq yazıyor").to_owned(),
        crate::model::Engine::NotOurs => t!("Ayarını şu an başka bir şey yazıyor (Peace ya da elle yazılmış bir ayar)").to_owned(),
        crate::model::Engine::WriteFailed(e) => format!("{}: {e}", t!("Ayar klasörüne yazılamadı")),
        crate::model::Engine::Missing => String::new(),
    };
    list = list.child(rule()).child(note(view.apo_version.as_ref().map_or_else(|| "Equalizer APO".to_owned(), |v| format!("Equalizer APO {v}"))).pt(px(4.))).child(note(whose).pb(px(4.)));
    if view.model.engine == crate::model::Engine::NotOurs {
        list = list.child(action("take-over-menu", t!("Tonu aç")).on_click(cx.listener(|v, _, window, cx| {
            v.take_over(cx);
            v.close_menu(window, cx);
        })));
    }
    let can_go_back = view.apo.as_ref().is_some_and(|a| a.config.join(eq_win::apo::BACKUP_FILE).exists());
    list.when(can_go_back, |list| {
        // gives Equalizer APO back what it had before the app first took it over (Peace, a hand-written setup)
        list.child(action("previous-setup", t!("Önceki kuruluma dön")).on_click(cx.listener(|v, _, window, cx| {
            if let Some(apo) = &v.apo
                && let Err(e) = apo.restore_previous()
            {
                log::warn!("the previous setup could not be put back: {e}");
            }
            v.refresh_engine();
            v.close_menu(window, cx);
        })))
    })
}

/// rustyeq's own engine on the device that plays: what it is doing there, and putting it on or taking it off.
fn own_engine_rows(view: &mut EqWindow, list: Div, cx: &mut Context<EqWindow>) -> Div {
    use crate::own_engine::Heard;
    let note = |text: String| div().px(px(12.)).text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text);
    let heard = view.own_heard();
    let mut list = list.child(rule()).child(note(t!("rustyeq motoru").to_owned()).pt(px(4.)).pb(px(2.)));
    let says = match &heard {
        Heard::Yes { rate, channels } => t!("Bu aygıtta çalışıyor: {R} Hz, {C} kanal").replace("{R}", &rate.to_string()).replace("{C}", &channels.to_string()),
        Heard::Waiting => t!("Bu aygıtta kurulu; bir ses çalınca başlar").to_owned(),
        Heard::EffectsOff => t!("Windows Ayarları › Sistem › Ses › bu çıkış › Ses geliştirmeleri kapalı; açılınca motor başlar").to_owned(),
        Heard::DriverList => t!("Bir ses çalarken de başlamıyorsa, sürücünün kendi efektleri (Waves, Realtek, Dolby) motorun önünde olabilir").to_owned(),
        Heard::BadTone(line) => format!("{}: {line}", t!("Ton dosyasında okunamayan satır")),
        Heard::Displaced => t!("Kurulmuştu, ama yerinde artık başka bir efekt var").to_owned(),
        Heard::Protected => t!("Windows'un korumalı sesi açık: imzasız efektler yüklenmiyor").to_owned(),
        Heard::NotInstalled => t!("Equalizer APO'nun yerine rustyeq'nun kendi motoru: gecikme eklemez, ton değişirken tık yapmaz").to_owned(),
    };
    list = list.child(note(says).pb(px(4.)));
    // both engines on this device: either can play the tone, switched at once, to hear the difference
    let both = view.outputs.default_id.as_deref().and_then(|id| crate::own_engine::on_device(&view.own, id)).is_some_and(|d| d.active && d.eapo_pre_mix);
    if both && view.model.use_apo && view.model.engine == crate::model::Engine::Ready {
        let apo = view.model.play_with_apo;
        list = list
            .child(note(t!("Tonu çalan").to_owned()).pt(px(2.)))
            .child(row("play-with-own", t!("rustyeq motoru"), !apo).on_click(cx.listener(|v, _, _, cx| v.play_with_apo(false, cx))))
            .child(row("play-with-apo", "Equalizer APO", apo).on_click(cx.listener(|v, _, _, cx| v.play_with_apo(true, cx))));
    }
    // every output plugged in, with the engine's state on it and a button to put it on or take it off
    let has_dll = crate::own_engine::dll_beside_exe().is_some();
    let default = view.outputs.default_id.clone();
    let devices: Vec<(String, String)> = view.outputs.devices.iter().filter(|d| d.present).map(|d| (d.id.clone(), d.name.clone())).collect();
    for (n, (id, name)) in devices.into_iter().enumerate() {
        let here = crate::own_engine::heard(&view.own, &id);
        let playing = default.as_deref() == Some(id.as_str());
        let state = match &here {
            Heard::Yes { .. } => t!("çalışıyor"),
            Heard::Waiting => t!("kurulu, ses bekliyor"),
            Heard::EffectsOff => t!("ses geliştirmeleri kapalı"),
            Heard::DriverList => t!("kurulu, başlamadı"),
            Heard::BadTone(_) => t!("tonu okuyamadı"),
            Heard::Displaced => t!("yerini başka efekt aldı"),
            Heard::Protected => t!("korumalı ses açık"),
            Heard::NotInstalled => t!("kurulu değil"),
        };
        let installed = here != Heard::NotInstalled;
        let mut line = h_flex()
            .id(("own-device", n))
            .px(px(12.))
            .py(px(5.))
            .gap(px(10.))
            .items_center()
            .child(mark(installed && here != Heard::Displaced))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(14.5)).when(!installed, |t| t.text_color(rgba(ASH_DIM))).child(name))
                    .child(div().text_size(px(12.)).text_color(if playing { rgb(YOLK) } else { rgba(ASH_DIM) }).child(if playing { format!("{} · {state}", t!("şu an çalan")) } else { state.to_owned() })),
            );
        if !view.own_busy && (installed || has_dll) {
            if here == Heard::Displaced {
                let id = id.clone();
                line = line.child(small(("own-reinstall", n), t!("Yeniden kur"), true).on_click(cx.listener(move |v, _, _, cx| v.set_up_own_engine_on(id.clone(), true, cx))));
            }
            let (label, primary) = if installed { (t!("Kaldır"), false) } else { (t!("Kur"), playing) };
            line = line.child(small(("own-setup", n), label, primary).on_click(cx.listener(move |v, _, _, cx| v.set_up_own_engine_on(id.clone(), !installed, cx))));
        }
        list = list.child(line);
    }
    list = list.child(note(if view.own_busy {
        t!("Kuruluyor: Windows izin isteyecek").to_owned()
    } else if has_dll {
        t!("Yönetici izni ister. Windows sesi bir an kesilir.").to_owned()
    } else {
        t!("Bu kopyada motor dosyası yok").to_owned()
    })
    .pt(px(2.))
    .pb(px(4.)));
    if let Some(e) = &view.own_error {
        list = list.child(note(format!("{}: {e}", t!("Olmadı"))).pb(px(4.)));
    }
    list
}

/// Settings: the language, Equalizer APO used or not, the engine's filter design, the engine's log folder.
fn settings_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    let note = |text: String| div().px(px(12.)).text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text);
    let heading = |text: &str| div().px(px(12.)).pt(px(8.)).pb(px(2.)).text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text.to_owned());
    let lang = crate::i18n::active();
    let (use_apo, matched) = (view.model.use_apo, view.model.matched_filters);
    v_flex()
        .child(heading(t!("Dil")))
        .child(
            row("settings-language", lang.native_name(), false)
                .on_click(cx.listener(|v, _, window, cx| v.toggle_menu(Menu::Language, window, cx))),
        )
        .child(rule())
        .child(heading(t!("Ses motoru")))
        .child(row("settings-apo", t!("Equalizer APO'yu da kullan"), use_apo).on_click(cx.listener(move |v, _, _, cx| v.set_use_apo(!use_apo, cx))))
        .child(note(t!("Kapalıyken ton yalnızca rustyeq motoruyla çalar; Equalizer APO kuruluysa ona düz ayar yazılır, sese bir şey katmaz.").to_owned()).pb(px(4.)))
        .child(rule())
        .child(heading(t!("Filtre tasarımı")))
        .child(row("settings-cookbook", t!("Klasik: Equalizer APO ile aynı"), !matched).on_click(cx.listener(|v, _, _, cx| v.set_matched_filters(false, cx))))
        .child(row("settings-matched", t!("Eşlenmiş: tizlerde analog eğriye sadık"), matched).on_click(cx.listener(|v, _, _, cx| v.set_matched_filters(true, cx))))
        .child(note(t!("Eşlenmiş tasarım 10 kHz üstündeki tepe ve rafları çizildikleri biçimde tutar; yalnızca rustyeq motorunda.").to_owned()).pb(px(4.)))
        .child(rule())
        .child(action("settings-engine-log", t!("Motorun kayıt klasörünü aç")).on_click(cx.listener(|v, _, window, cx| {
            let _ = std::process::Command::new("explorer").arg(eq_setup::layout::data_dir()).spawn();
            v.close_menu(window, cx);
        })))
}

/// The language menu: "same as Windows", then every language there is a file for, by its own name. Many lines, so it scrolls.
fn language_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    let chosen = view.model.language.as_deref().map_or(Lang::System, Lang::from_code);
    let mut list = v_flex().child(row("language-system", t!("Windows ile aynı"), chosen == Lang::System).on_click(cx.listener(|v, _, window, cx| v.choose_language(Lang::System, window, cx))));
    list = list.child(rule());
    for (n, lang) in Lang::all().into_iter().enumerate() {
        list = list.child(row(("language", n), lang.native_name(), chosen == lang).on_click(cx.listener(move |v, _, window, cx| v.choose_language(lang, window, cx))));
    }
    v_flex().child(div().id("language-list").max_h(px(LANGUAGE_LIST_H)).overflow_y_scroll().child(list))
}

fn rule() -> Div {
    div().mx(px(10.)).my(px(4.)).h(px(1.)).bg(rgba(0xffffff1f))
}

/// The top of the output menu: the search for headphones and what it finds, or the headphones that are chosen.
/// The second value says whether a search is under way: then the rest of the menu makes room for what was found.
fn headphone_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> (Div, bool) {
    let mut list = v_flex();
    if let Some(input) = view.headphone_input.clone() {
        list = list.child(div().px(px(4.)).pt(px(2.)).pb(px(6.)).child(Input::new(&input)));
    }
    let note = |text: String| div().px(px(12.)).py(px(8.)).text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(text);
    if let Some(name) = &view.headphone_busy {
        list = list.child(note(t!("{N} indiriliyor…").replace("{N}", name)));
    }
    if view.headphone_error {
        list = list.child(note(t!("Düzeltme alınamadı. İnternet bağlantısını kontrol et").to_owned()));
    }
    let query = view.headphone_query.trim().to_owned();
    if !query.is_empty() {
        match &view.headphones {
            None => list = list.child(note(t!("Liste indiriliyor…").to_owned())),
            Some(Err(_)) => list = list.child(note(t!("Liste alınamadı. İnternet bağlantısını kontrol et").to_owned())),
            Some(Ok(all)) => {
                let found: Vec<Entry> = search(all, &query, 7).into_iter().cloned().collect();
                if found.is_empty() {
                    list = list.child(note(t!("Bulunamadı").to_owned()));
                }
                for (n, entry) in found.into_iter().enumerate() {
                    let chosen = view.model.headphone.as_ref().is_some_and(|h| h.path == entry.path);
                    let source = if entry.speakers { t!("hoparlör").to_owned() } else { entry.source.clone() };
                    list = list.child(
                        row(("headphone", n), entry.name.clone(), chosen)
                            .child(div().flex_shrink_0().max_w(px(112.)).truncate().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(source))
                            .on_click(cx.listener(move |v, _, window, cx| v.choose_headphone(entry.clone(), window, cx))),
                    );
                }
            }
        }
        return (list, true);
    }
    if let Some(h) = view.model.headphone.clone() {
        let on = view.model.correction_on;
        list = list.child(row("headphone-chosen", h.name.clone(), true)).child(
            h_flex()
                .pl(px(29.))
                .pr(px(12.))
                .pt(px(2.))
                .pb(px(8.))
                .gap(px(10.))
                .items_center()
                // whose work the correction is, where it is used
                .child(v_flex().flex_1().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(if h.speakers { t!("spinorama.org (CC BY-NC-SA 4.0)") } else { t!("AutoEq (Jaakko Pasanen)") }).child(t!("Ölçüm: {N}").replace("{N}", &h.source)))
                .child(small("correction-switch", if on { t!("Düzeltme açık") } else { t!("Düzeltme kapalı") }, on).on_click(cx.listener(|v, _, _, cx| {
                    let on = !v.model.correction_on;
                    v.model.set_correction(on);
                    v.changed(cx);
                }))),
        );
        if !h.measured.is_empty() {
            let shown = view.show_measured;
            list = list.child(action("measured-switch", if shown { t!("Ölçülen yanıtı gizle") } else { t!("Ölçülen yanıtı göster") }).on_click(cx.listener(|v, _, _, cx| {
                v.show_measured = !v.show_measured;
                cx.notify();
            })));
        }
    }
    (list.child(rule()), false)
}

fn speaker_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    // with headphones chosen no speaker is: none of these lines is lit
    let headphones = view.model.headphone.is_some();
    let current = view.model.speaker.as_ref().map(|s| s.id.clone());
    let mut list = v_flex();
    for sp in builtin() {
        let id = sp.id.clone();
        list = list.child(row(SharedString::from(format!("speaker-{id}")), sp.name.clone(), current.as_deref() == Some(id.as_str())).on_click(cx.listener(
            move |v, _, window, cx| v.choose_speaker(SpeakerChoice::BuiltIn(id.clone()), window, cx),
        )));
    }
    let hz = view.box_hz;
    let step = |by: f32| {
        cx.listener(move |v: &mut EqWindow, _: &ClickEvent, _, cx| {
            v.box_hz = (v.box_hz + by).clamp(BOX_HZ.0, BOX_HZ.1);
            cx.notify();
        })
    };
    // what can be picked comes first, together; then the one thing that is set rather than picked, on lines of its own
    let custom = current.as_deref() == Some("custom");
    list.child(row("speaker-unknown", t!("Bilmiyorum"), current.is_none() && !headphones).on_click(cx.listener(|v, _, window, cx| v.choose_speaker(SpeakerChoice::Unknown, window, cx))))
        .child(rule())
        .child(
            v_flex()
                .px(px(12.))
                .pt(px(9.))
                .pb(px(11.))
                .gap(px(10.))
                .rounded(px(12.))
                .when(custom, |block| block.bg(rgba(0xffffff0f)))
                .child(
                    h_flex()
                        .gap(px(10.))
                        .items_center()
                        .text_size(px(15.))
                        .child(mark(custom))
                        .child(t!("Kutudaki değer"))
                        .child(div().flex_1())
                        .child(div().text_size(px(12.5)).text_color(rgba(ASH_DIM)).child(t!("−3 dB frekansı"))),
                )
                .child(
                    h_flex()
                        .pl(px(17.))
                        .gap(px(10.))
                        .items_center()
                        .child(
                            // the stepper is one piece: its two buttons and the value they change, in one well
                            h_flex()
                                .p(px(3.))
                                .gap(px(2.))
                                .items_center()
                                .rounded_full()
                                .bg(rgba(0x00000052))
                                .border_1()
                                .border_color(rgba(0xffffff17))
                                .child(round("box-less", "\u{2212}").on_click(step(-BOX_HZ.2)))
                                .child(div().w(px(74.)).text_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("{hz:.0} Hz")))
                                .child(round("box-more", "+").on_click(step(BOX_HZ.2))),
                        )
                        .child(div().flex_1())
                        .child(small("box-use", t!("Kullan"), true).px(px(16.)).py(px(8.)).on_click(cx.listener(move |v, _, window, cx| v.choose_speaker(SpeakerChoice::Custom { f3_hz: v.box_hz }, window, cx)))),
                ),
        )
}

fn tone_rows(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Div {
    let current = view.model.tone_name.clone();
    let mut list = v_flex();
    for (i, named) in tones::built_in(view.model.speaker.as_ref()).into_iter().chain(view.user_tones.clone()).enumerate() {
        let chosen = current.as_deref() == Some(named.name.as_str());
        let (name, tone, own) = (named.name.clone(), named.tone.clone(), !named.built_in);
        let mut line = row(("tone", i), name.clone(), chosen).on_click(cx.listener(move |v, _, window, cx| {
            v.model.apply_tone(&name, &tone);
            v.close_menu(window, cx);
            v.changed(cx);
        }));
        if own {
            let name = named.name.clone();
            line = line.child(small(("tone-remove", i), t!("Sil"), false).on_click(cx.listener(move |v, _, _, cx| {
                if let Err(e) = tones::delete_user(&name) {
                    log::warn!("the tone could not be removed: {e}");
                }
                v.user_tones = tones::load_user();
                cx.stop_propagation(); // or the row under the button would be chosen
                cx.notify();
            })));
        }
        list = list.child(line);
    }
    let Some(input) = view.name_input.clone() else { return list };
    // the few lines an AI assistant's settings need to use this app as its tool (`rustyeq.exe --mcp`), onto the clipboard
    let copied = view.mcp_copied;
    let list = list.child(rule()).child(action("mcp-config", if copied { t!("Kopyalandı: yapay zekâ uygulamanın MCP ayarına yapıştır") } else { t!("Yapay zekâ bağlantısını kopyala") }).on_click(cx.listener(|v, _, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(crate::mcp::client_config()));
        v.mcp_copied = true;
        cx.notify();
    })));
    list.child(rule())
    .child(
        h_flex()
            .px(px(8.))
            .py(px(6.))
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().min_w_0().child(Input::new(&input)))
            .child(small("tone-save", t!("Kaydet"), true).on_click(cx.listener(|v, _, window, cx| v.save_tone(window, cx)))),
    )
}

/// The open menu, over everything: a sheet that takes every press outside the panel and closes it.
pub fn overlay(view: &mut EqWindow, cx: &mut Context<EqWindow>) -> Option<Stateful<Div>> {
    let menu = view.menu?;
    // the language menu opens from Settings (it has no button of its own in the header): under the gear
    let anchor = view.menu_anchor[if menu == Menu::Language { Menu::Settings } else { menu } as usize].get();
    let rows = match menu {
        Menu::Speaker => {
            let (top, searching) = headphone_rows(view, cx);
            if searching { top } else { top.child(speaker_rows(view, cx)) }
        }
        Menu::Tone => tone_rows(view, cx),
        Menu::Engine => engine_rows(view, cx),
        Menu::Language => language_rows(view, cx),
        Menu::Settings => settings_rows(view, cx),
    };
    Some(
        div()
            .id("menu-sheet")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, window, cx| v.close_menu(window, cx)))
            .child(
                div()
                    .id("menu")
                    .absolute()
                    // the language chip is at the window's right edge: its menu hangs to the left of it
                    .left(if matches!(menu, Menu::Language | Menu::Settings) { anchor.right() - px(PANEL_W) } else { anchor.left() })
                    .top(anchor.bottom() + px(6.))
                    .w(px(PANEL_W))
                    .p(px(8.))
                    .rounded(px(20.))
                    .bg(rgba(0x160405fa))
                    .border_1()
                    .border_color(rgba(0xffffff24))
                    .shadow_lg()
                    .text_color(rgb(ASH))
                    // a press inside the panel is the panel's own
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(rows),
            ),
    )
}
