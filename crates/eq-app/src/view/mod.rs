//! The window's one view. It lays text and hit areas over layers drawn by `eq-draw`, moves the model along every frame
//! while anything is in motion, and writes the tone for Equalizer APO.

mod band_bar;
mod engine;
mod banner;
mod cards;
mod footer;
mod header;
mod listening;
mod live;
mod menus;
mod stage;

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eq_draw::{ember_origin, ember_size, render_backdrop, render_ember};
use eq_win::{Apo, Owner, output_sample_rate};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::image::to_image;
use crate::model::{Engine, Knob, Listen, Model};
use crate::settings::Settings;
use crate::tones::NamedTone;
use listening::TestUi;
use menus::Menu;

/// The window is designed at this size (docs/design/mockup.html, landscape).
pub const WINDOW_W: f32 = 1060.0;

/// How wide `text` is drawn, semibold at `size` px in the window's font. Buttons with a drawn body take their width from it:
/// a fixed one fits Turkish and English but not every language (German, Russian ran past their buttons' ends).
pub(crate) fn text_width(window: &Window, text: &str, size: f32) -> f32 {
    // the family the root sets for all its text (`fonts::text`), not the window's default
    let mut font = window.text_style().font();
    font.family = crate::fonts::text().into();
    font.weight = FontWeight::SEMIBOLD;
    let run = TextRun { len: text.len(), font, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(text.to_owned().into(), px(size), &[run], None).width)
}
pub const WINDOW_H: f32 = 660.0;
/// The margin left and right of everything.
pub const SIDE: f32 = 26.0;
pub const CONTENT_W: f32 = WINDOW_W - 2.0 * SIDE;
pub const STAGE_H: f32 = 312.0;
pub const GAP: f32 = 14.0;
/// Warm white for text, and the same at 62 % for what matters less.
pub const ASH: u32 = 0xf3e7e2;
pub const ASH_DIM: u32 = 0xf3e7e29e;
pub const YOLK: u32 = 0xffc21a;
/// The dark red-black of text on a light surface.
pub const INK: u32 = 0x1a0406;

thread_local! {
    /// Images that layers have replaced, until the window takes them out of its texture atlas (`drop_retired`).
    static RETIRED: std::cell::RefCell<Vec<Arc<RenderImage>>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn take_retired() -> Vec<Arc<RenderImage>> {
    RETIRED.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// Frees the textures of the images layers have replaced. It needs the window itself: while a window is being drawn
/// it is out of the app's list of windows, and `App::drop_image(image, None)` then frees nothing in it. That was
/// 0.1.0's leak: every redrawn layer left its old image behind.
fn drop_retired(window: &mut Window, cx: &mut App) {
    for old in take_retired() {
        cx.drop_image(old, Some(&mut *window));
    }
}

/// A drawn layer, redrawn only when what it shows changes. The image it replaces is retired, see `drop_retired`.
#[derive(Default)]
pub(crate) struct Layer {
    key: Option<u64>,
    image: Option<Arc<RenderImage>>,
}

impl Layer {
    pub fn get(&mut self, key: impl Hash, draw: impl FnOnce() -> tiny_skia::Pixmap) -> Arc<RenderImage> {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let key = hasher.finish();
        if self.key != Some(key) || self.image.is_none() {
            if let Some(old) = self.image.take() {
                RETIRED.with(|r| r.borrow_mut().push(old));
            }
            self.image = Some(to_image(draw()));
            self.key = Some(key);
        }
        self.image.clone().expect("just drawn")
    }
}

/// How many physical pixels a length in the design's units is on this display.
pub(crate) fn physical(v: f32, scale: f32) -> u32 {
    (v * scale).round().max(1.0) as u32
}

/// Every drawn layer of the window.
#[derive(Default)]
pub(crate) struct Layers {
    backdrop: Layer,
    ember: Layer,
    /// The stage's glass, the playing sound over it, and (`stage`) everything in front of the sound.
    pub stage_ground: Layer,
    pub stage_live: Layer,
    pub stage: Layer,
    pub cards: [Layer; 3],
    pub dials: [Layer; 2],
    pub discs: Layer,
    pub step: Layer,
    /// Header: speaker, tone, power. Footer: delta, test.
    /// Header: speaker, tone, power. Footer: delta, test. Header: Equalizer APO.
    pub pills: [Layer; 6],
}

/// What the pointer is holding.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Drag {
    /// A point of the curve: which band, its gain and where the pointer was when it was taken, and how far the
    /// pointer was from the point's frequency.
    Point { index: usize, start_db: f32, grab_y: f32, dx: f32 },
    /// A knob: its value and where the pointer was (y for a dial, x for the discs) when it was taken.
    Knob { knob: Knob, start: f32, origin: f32 },
    /// The room test's tone, moved along the stage by hand.
    Probe,
}

pub struct EqWindow {
    pub(crate) model: Model,
    pub(crate) apo: Option<Apo>,
    pub(crate) focus: FocusHandle,
    started: Instant,
    last_frame: Option<Instant>,
    pub(crate) layers: Layers,
    /// Where the stage is in the window, as last laid out: pointer events carry window coordinates.
    pub(crate) stage_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) drag: Option<Drag>,
    /// The point last touched: Delete removes it.
    /// The band being edited: the last point pressed. Its bar is on the stage; Delete removes it.
    pub(crate) selected: Option<usize>,
    /// The bar's three fields (made when first needed) and the text each was last given or had taken from it.
    pub(crate) band_inputs: Option<[Entity<gpui_kit::component::input::InputState>; 3]>,
    pub(crate) band_synced: [String; 3],
    /// AutoEq's list of headphones once it has been asked for, or why it could not be had.
    pub(crate) headphones: Option<Result<Vec<eq_core::autoeq::Entry>, String>>,
    headphones_loading: bool,
    pub(crate) headphone_input: Option<Entity<gpui_kit::component::input::InputState>>,
    pub(crate) headphone_query: String,
    /// The model whose correction is being fetched, and the last fetch that failed.
    pub(crate) headphone_busy: Option<String>,
    pub(crate) headphone_error: bool,
    /// The settings file as this window last wrote or read it: what is on disk and differs was changed from outside.
    settings_seen: String,
    /// The lines for an assistant were just copied (the tone menu says so until it closes).
    pub(crate) mcp_copied: bool,
    /// The chosen headphones' measured response is drawn on the stage.
    pub(crate) show_measured: bool,
    /// When the wheel last turned over a point: the notches of one turn are one step back.
    pub(crate) wheel_at: Option<Instant>,
    /// The knob last touched: the arrow keys turn it.
    pub(crate) active_knob: Option<Knob>,
    /// Whether the engine's config has been ours during this run; decides what the banner says when it is not.
    pub(crate) was_ours: bool,
    pub(crate) banner_closed: bool,
    /// The playing sound, for the landscape behind the curve; `None` when it cannot be heard or motion is off.
    pub(crate) live: Option<live::LiveSound>,
    /// The version of a downloaded update, once there is one to start into.
    pub(crate) update: Option<String>,
    update_found: std::sync::mpsc::Receiver<String>,
    pub(crate) test_ui: TestUi,
    /// A by-ear test in progress, and the player that sounds its tones.
    pub(crate) session: Option<crate::listening::Session>,
    pub(crate) player: Option<eq_win::TonePlayer>,
    pub(crate) menu: Option<Menu>,
    /// Where the speaker and tone pickers and the language button are, for hanging their menus under them.
    pub(crate) menu_anchor: [Rc<Cell<Bounds<Pixels>>>; 5],
    /// The output devices and which of them carry Equalizer APO, read now and then.
    pub(crate) outputs: eq_win::devices::Outputs,
    /// rustyeq's own engine: where it is installed and what it says it is doing.
    pub(crate) own: eq_setup::EngineStatus,
    /// Its installer is running as administrator, or failed with this.
    pub(crate) own_busy: bool,
    pub(crate) own_error: Option<String>,
    pub(crate) apo_version: Option<String>,
    /// Equalizer APO's device selector is open (the window waits for it to close), or could not be opened.
    pub(crate) selector_open: bool,
    pub(crate) selector_error: Option<String>,
    /// The user's tones as last read, while the tone menu is open.
    pub(crate) user_tones: Vec<NamedTone>,
    /// The field a new tone's name is typed into; made the first time the tone menu opens.
    pub(crate) name_input: Option<Entity<gpui_kit::component::input::InputState>>,
    /// The -3 dB figure being stepped in the speaker menu.
    pub(crate) box_hz: f32,
    reduced_motion: bool,
    ambient_scheduled: bool,
    /// A next-frame callback is waiting to see whether the sound is due another look.
    following: bool,
    /// Whether the window is the one in front, as last told. Timers and frame callbacks have no window to ask.
    active: bool,
    save_scheduled: bool,
    pub(crate) _subscriptions: Vec<Subscription>,
}

/// Whether Windows is set to animate. People who switched that off get no springs, no drift, no turning discs.
fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on: i32 = 1;
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut i32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_err() || on != 0
}

fn engine_of(apo: Option<&Apo>) -> Engine {
    match apo.map(Apo::owner) {
        None => Engine::Missing,
        Some(Ok(Owner::Ours)) => Engine::Ready,
        Some(Ok(_)) => Engine::NotOurs,
        Some(Err(e)) => Engine::WriteFailed(e.to_string()),
    }
}

impl EqWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // RUSTYEQ_APO_DIR stands in for Equalizer APO's folder, so the app can be tried without touching the real one;
        // "none" stands for a machine without Equalizer APO
        let apo = match std::env::var_os("RUSTYEQ_APO_DIR") {
            Some(dir) if dir == "none" => None,
            Some(dir) => Some(Apo::at(dir.clone().into(), dir.into())),
            None => Apo::find(),
        };
        let engine = engine_of(apo.as_ref());
        let mut model = Model::new(cx.global::<Settings>(), engine.clone(), output_sample_rate());
        let own = crate::own_engine::status();
        model.own_engine = crate::own_engine::in_use(&own);
        if model.own_engine {
            model.mark_dirty(); // a test the last run never finished may have left the engine flat
        }
        // a test the last run never finished left the engine flat: the tone goes back before anything else
        if let (Engine::Ready, Some(apo)) = (&engine, &apo) {
            crate::listening::recover(apo, &model);
        }
        // settings changed from outside the window (an assistant through `--mcp`) are taken in within a second
        // and the devices are looked at every few seconds: the default output can change at any time, and Windows gives a
        // device a new registration when it is plugged in elsewhere (one without Equalizer APO)
        cx.spawn(async move |this, cx| {
            for tick in 0u64.. {
                cx.background_executor().timer(Duration::from_millis(700)).await;
                let fresh = if tick % 4 == 3 {
                    Some(cx.background_executor().spawn(async { (eq_win::devices::outputs(), crate::own_engine::status()) }).await)
                } else {
                    None
                };
                let alive = this.update(cx, |v: &mut Self, cx| {
                    v.reread_settings(cx);
                    if let Some((outputs, own)) = fresh {
                        v.take_outputs(outputs, cx);
                        v.take_own(own, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let (found, update_found) = std::sync::mpsc::channel();
        crate::installer::check_in_background(found);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let activation = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            this.active = window.is_window_active();
            if this.active {
                this.refresh_engine();
                this.outputs = eq_win::devices::outputs();
            }
            // nothing is drawn of the sound while the window is behind others, so it is not listened to either
            if let Some(live) = &this.live {
                live.set_listening(this.wanted());
            }
            // A window that has stopped being the one in front is not asked to draw: nothing on it changes, and it may be
            // on its way to being minimized. Asked then, it can never draw, and with this GPUI fork the request turned
            // into paint messages without end (measured: over a hundred a second, 2 % of a core, for as long as the
            // window stayed minimized).
            if this.wanted() {
                cx.notify();
            }
        });
        EqWindow {
            was_ours: engine == Engine::Ready,
            model,
            apo,
            focus,
            started: Instant::now(),
            last_frame: None,
            layers: Layers::default(),
            stage_bounds: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            selected: None,
            band_inputs: None,
            band_synced: Default::default(),
            headphones: None,
            headphones_loading: false,
            headphone_input: None,
            headphone_query: String::new(),
            headphone_busy: None,
            headphone_error: false,
            settings_seen: toml::to_string(cx.global::<Settings>()).unwrap_or_default(),
            mcp_copied: false,
            show_measured: false,
            wheel_at: None,
            active_knob: None,
            banner_closed: false,
            outputs: eq_win::devices::outputs(),
            own,
            own_busy: false,
            own_error: None,
            apo_version: eq_win::devices::apo_version(),
            selector_open: false,
            selector_error: None,
            live: if animations_enabled() { live::LiveSound::start() } else { None },
            update: None,
            update_found,
            test_ui: TestUi::Closed,
            session: None,
            player: None,
            menu: None,
            menu_anchor: Default::default(),
            user_tones: Vec::new(),
            name_input: None,
            box_hz: 60.0,
            reduced_motion: !animations_enabled(),
            ambient_scheduled: false,
            following: false,
            active: window.is_window_active(),
            save_scheduled: false,
            _subscriptions: vec![activation],
        }
    }

    /// Looks again at whose Equalizer APO's config is: Peace may have been started, the user may have edited it.
    pub(crate) fn refresh_engine(&mut self) {
        let now = engine_of(self.apo.as_ref());
        if now == self.model.engine || (matches!(self.model.engine, Engine::WriteFailed(_)) && now == Engine::Ready) {
            return;
        }
        if now == Engine::Ready {
            self.was_ours = true;
            self.model.mark_dirty();
        } else {
            self.banner_closed = false;
        }
        self.model.engine = now;
    }

    /// Makes Equalizer APO's config ours: the tone goes in first, so the include line never points at nothing.
    pub(crate) fn take_over(&mut self, cx: &mut Context<Self>) {
        let Some(apo) = &self.apo else { return };
        let done = apo.write_tone(&self.model.text()).map_err(|e| e.to_string()).and_then(|_| apo.take_over().map_err(|e| e.to_string()));
        self.model.engine = match done {
            Ok(()) => Engine::Ready,
            Err(e) => Engine::WriteFailed(e),
        };
        self.was_ours |= self.model.engine == Engine::Ready;
        self.changed(cx);
    }

    /// Something the user did changed the model: draw again, and remember it on disk shortly.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.save_scheduled {
            return;
        }
        self.save_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |v, _| {
                v.save_scheduled = false;
                v.model.settings().save();
            });
        })
        .detach();
    }

    /// Writes the tone when there is something new and the last write is long enough ago.
    fn flush(&mut self) {
        if self.testing() {
            return; // the engine holds a flat tone for the test; the user's tone goes back when it ends
        }
        let now_ms = self.started.elapsed().as_millis() as u64;
        let Some(text) = self.model.text_to_write(now_ms) else { return };
        if self.model.engine == Engine::Ready
            && let Some(apo) = &self.apo
            && let Err(e) = apo.write_tone(&text)
        {
            log::warn!("the tone could not be written: {e}");
            self.model.engine = Engine::WriteFailed(e.to_string());
        }
        if self.model.own_engine
            && let Err(e) = crate::own_engine::write_program(&self.model.program())
        {
            log::warn!("the engine's tone could not be written: {e}");
        }
        self.save_settings();
    }

    /// Keeps the settings file what the window shows, so that whatever else reads it (an assistant through `--mcp`,
    /// the next start after a crash) starts from the same tone.
    pub(super) fn save_settings(&mut self) {
        let settings = self.model.settings();
        if let Ok(text) = toml::to_string(&settings)
            && text != self.settings_seen
        {
            settings.save();
            self.settings_seen = text;
        }
    }

    /// Takes in a settings file that something else wrote. Not in the middle of a drag, a test or a write of our own.
    fn reread_settings(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_some() || self.testing() || self.model.write_pending() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(crate::settings::dir().join(crate::settings::FILE)) else { return };
        if text == self.settings_seen {
            return;
        }
        self.settings_seen = text;
        self.model = self.model.reloaded(&Settings::load());
        self.selected = None;
        cx.notify();
    }

    /// One step back (Ctrl+Z, or the button): the band that was being edited may be another or gone.
    pub(crate) fn step_back(&mut self) {
        if self.model.undo() {
            self.selected = None;
        }
    }

    pub(crate) fn step_forward(&mut self) {
        if self.model.redo() {
            self.selected = None;
        }
    }

    /// Whether anything on the window moves: it is the one in front, or a by-ear test is running (its cursor moves
    /// whether or not the window is in front).
    fn wanted(&self) -> bool {
        self.active || self.testing()
    }

    /// The slow things (the ember light's drift, the discs' turn) tick thirty times a second while the window is active.
    fn schedule_ambient(&mut self, cx: &mut Context<Self>) {
        if self.ambient_scheduled {
            return;
        }
        self.ambient_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(33)).await;
            let _ = this.update(cx, |v, cx| {
                v.ambient_scheduled = false;
                if v.wanted() {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Draws the window again on the first refresh of the display at which the sound is due another look. The
    /// refreshes in between cost a callback, not a drawing of the window: asking for an animation frame every time
    /// drew the whole window 227 times a second on a fast display (measured), nine tenths of a core.
    fn follow_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.following {
            return;
        }
        self.following = true;
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = view.update(cx, |v, cx| {
                v.following = false;
                if !v.wanted() {
                    return;
                }
                if v.live.as_ref().is_none_or(|l| l.due()) {
                    cx.notify();
                } else {
                    v.follow_display(window, cx);
                }
            });
        });
    }

    fn pointer_moved(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None; // the button was let go outside the window
            cx.notify();
            return;
        }
        let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
        match drag {
            Drag::Knob { knob, start, origin } => {
                let pixels = if knob == Knob::Width { x - origin } else { origin - y };
                self.model.drag(knob, start, pixels);
            }
            Drag::Point { .. } => self.drag_point(x, y),
            Drag::Probe => {
                let (sx, _) = self.on_stage(ev.position);
                self.scrub(eq_draw::hz_at(sx.clamp(0.0, CONTENT_W), CONTENT_W));
            }
        }
        self.changed(cx);
    }

    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // keys typed into a field (a band's number, a tone's name) are the field's: Backspace there removes a letter,
        // not a point of the curve
        if !self.focus.is_focused(window) {
            return;
        }
        if self.in_room_test() {
            let kind = match ev.keystroke.key.as_str() {
                "g" => Some(crate::listening::MarkKind::Booms),
                "k" => Some(crate::listening::MarkKind::Vanishes),
                "i" | "ı" => Some(crate::listening::MarkKind::Good),
                _ => None,
            };
            if let Some(kind) = kind {
                self.mark_now(kind, cx);
                return;
            }
        }
        let (ctrl, shift) = (ev.keystroke.modifiers.control, ev.keystroke.modifiers.shift);
        match ev.keystroke.key.as_str() {
            "z" if ctrl && !shift => self.step_back(),
            "y" if ctrl => self.step_forward(),
            "z" if ctrl && shift => self.step_forward(),
            "delete" | "backspace" => {
                if let Some(i) = self.selected.take() {
                    self.model.remove_point(i);
                }
            }
            "left" | "down" => self.model.nudge(self.active_knob.unwrap_or(Knob::Bass), -1),
            "right" | "up" => self.model.nudge(self.active_knob.unwrap_or(Knob::Bass), 1),
            "escape" => {
                self.drag = None;
                self.menu = None;
                self.selected = None;
            }
            _ => return,
        }
        self.changed(cx);
    }
}

/// One part of the window rising into place as it opens: 18 px up and into view over 800 ms, each part 80 ms after
/// the one before.
fn rise(el: impl IntoElement + Styled + 'static, name: &'static str, order: u32, still: bool) -> AnyElement {
    if still {
        return el.into_any_element();
    }
    let (delay, total) = (80.0 * order as f32, 800.0 + 80.0 * order as f32);
    el.with_animation(name, Animation::new(Duration::from_millis(total as u64)), move |el, t| {
        let local = ((t * total - delay) / 800.0).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - local).powi(5);
        el.opacity(eased).relative().top(px(18.0 * (1.0 - eased)))
    })
    .into_any_element()
}

impl Render for EqWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drop_retired(window, cx);
        if let Ok(version) = self.update_found.try_recv() {
            self.update = Some(version);
        }
        let now = Instant::now();
        let dt = self.last_frame.map_or(0.0, |t| (now - t).as_secs_f32());
        let moving = if self.reduced_motion {
            self.model.settle();
            false
        } else {
            self.model.step(dt)
        };
        self.flush();
        // nothing asks for a frame once everything has arrived (rustyfiles' dock does the same)
        if moving || self.model.write_pending() || self.drag.is_some() {
            self.last_frame = Some(now);
            window.request_animation_frame();
        } else {
            self.last_frame = None;
        }
        let still = self.reduced_motion;
        // The playing sound is looked at on whatever frame comes once it is due, and while there is sound to show
        // a frame is asked for at every refresh of the display, so that the picture moves with the display instead
        // of with a timer (0.1.1 managed eleven looks a second, measured, and looked it).
        let flat = self.testing();
        // (a running test moves its cursor whether or not the window is in front)
        let shown = (!still && window.is_window_active()) || self.testing();
        if let Some(live) = &mut self.live {
            if live.due() {
                live.look(&self.model, flat);
            }
        }
        if shown {
            // with sound to show the display sets the pace; without, the slow things tick thirty times a second
            if self.live.as_ref().is_some_and(|l| l.audible) {
                self.follow_display(window, cx);
            } else {
                self.schedule_ambient(cx);
            }
        }
        let age = self.started.elapsed().as_secs_f32();
        let drift = if still { 0.3 } else { 0.5 - 0.5 * (std::f32::consts::PI * age / 16.0).cos() };
        let turn = if still { 0.0 } else { age / 14.0 };

        let scale = window.scale_factor();
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let backdrop = self.layers.backdrop.get((physical(vw, scale), physical(vh, scale)), || render_backdrop(physical(vw, scale), physical(vh, scale)));
        // the ember light is a soft oval drawn once, small, and moved about: the background itself is never redrawn
        let (ew, eh) = ember_size(vw, vh);
        let ember = self.layers.ember.get((physical(ew / 4.0, 1.0), physical(eh / 4.0, 1.0)), || render_ember(physical(ew / 4.0, 1.0), physical(eh / 4.0, 1.0)));
        let (ex, ey) = ember_origin(vw, vh, drift);

        // no engine at all (neither ours nor Equalizer APO): the panel that offers ours
        let missing = !self.model.own_engine && (self.model.engine == Engine::Missing || !self.model.use_apo);
        let dim = self.model.listen == Listen::Bypass;
        let body = if missing {
            v_flex().w(px(CONTENT_W)).child(rise(banner::missing(self, cx), "rise-missing", 1, still))
        } else {
            v_flex()
                .w(px(CONTENT_W))
                .gap(px(GAP))
                .child(rise(stage::stage(self, window, scale, cx), "rise-stage", 1, still))
                .child(if self.test_ui == TestUi::Closed {
                    rise(cards::cards(self, scale, turn, dim, cx), "rise-cards", 2, still)
                } else {
                    listening::panel(self, cx).into_any_element()
                })
                .child(rise(footer::footer(self, window, scale, cx), "rise-footer", 3, still))
        };

        div()
            .id("rustyeq")
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| v.key_down(ev, window, cx)))
            .on_mouse_move(cx.listener(|v, ev: &MouseMoveEvent, _, cx| v.pointer_moved(ev, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|v, _: &MouseUpEvent, _, cx| {
                    if v.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .text_color(rgb(ASH))
            .font_family(crate::fonts::text())
            .child(img(backdrop).absolute().top_0().left_0().w(px(vw)).h(px(vh)))
            .child(img(ember).absolute().left(px(ex)).top(px(ey)).w(px(ew)).h(px(eh)))
            .child(
                v_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(rise(header::header(self, window, cx), "rise-header", 0, still))
                    // the content keeps the design's width; a larger window centres it on the backdrop
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .children(menus::overlay(self, cx))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Layer, take_retired};

    fn blank() -> tiny_skia::Pixmap {
        tiny_skia::Pixmap::new(2, 2).unwrap()
    }

    /// The leak this guards against: a layer redrawn thirty times a second left every one of its images in the
    /// window's texture atlas (measured in 0.1.0: 16 MB more held every second while the playing sound was shown).
    #[test]
    fn an_image_a_layer_replaces_waits_for_the_window_to_drop_it() {
        let mut layer = Layer::default();
        let first = layer.get(1u8, blank);
        assert!(take_retired().is_empty(), "the first image replaces nothing");
        let again = layer.get(1u8, || unreachable!("the same key is not drawn again"));
        assert!(Arc::ptr_eq(&first, &again));
        assert!(take_retired().is_empty());
        let second = layer.get(2u8, blank);
        let retired = take_retired();
        assert_eq!(retired.len(), 1);
        assert!(Arc::ptr_eq(&retired[0], &first), "the replaced image is the one handed over");
        assert!(!Arc::ptr_eq(&retired[0], &second));
        assert!(take_retired().is_empty(), "and it is handed over once");
    }
}
