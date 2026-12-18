//! Everything the window knows and every rule it follows, with no window in it: the tone being set, what is shown
//! while values swing into place, and what gets written for Equalizer APO and when.

use eq_core::chain::Chain;
use eq_core::hearing::Mark;
use eq_core::motion::Spring;
use eq_core::speaker::Speaker;
use eq_core::tone::Tone;

/// What the user hears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Listen {
    Tone,
    /// The tone off, at the tone's loudness.
    Bypass,
    /// Only what the tone adds or removes.
    Delta,
}

/// Where Equalizer APO stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Engine {
    /// Not installed.
    Missing,
    /// Installed, but its config is someone else's; nothing is written until the user takes it over.
    NotOurs,
    Ready,
    WriteFailed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Knob {
    Bass,
    Treble,
    Width,
}

/// What the user says about the speakers.
#[derive(Clone, Debug, PartialEq)]
pub enum SpeakerChoice {
    /// One of the models the app knows, by its id.
    BuiltIn(String),
    /// The -3 dB figure from the box.
    Custom { f3_hz: f32 },
    Unknown,
}

/// The values as drawn: each follows its target on a spring.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub bass: Spring,
    pub treble: Spring,
    pub width: Spring,
    /// 1 with the tone on, 0 bypassed: the curve flattens and rises with it.
    pub amount: Spring,
    pub preamp: Spring,
}

/// One line under each card and one in the footer, in the user's language.
#[derive(Clone, Debug, PartialEq)]
pub struct Hints {
    pub bass: String,
    pub treble: String,
    pub width: String,
    pub footer: String,
}

/// What a step back restores: the tone and what it is listened on.
#[derive(Clone, PartialEq)]
struct Snapshot {
    tone: Tone,
    tone_name: Option<String>,
    speaker: Option<Speaker>,
    headphone: Option<crate::settings::Headphone>,
    correction_on: bool,
}

/// No more steps back than this are kept.
const UNDO_STEPS: usize = 100;

pub struct Model {
    pub tone: Tone,
    pub speaker: Option<Speaker>,
    pub listen: Listen,
    /// Equalizer APO's state.
    pub engine: Engine,
    /// rustyeq's own engine is on at least one device: its tone file is written too (docs/ENGINE.md).
    pub own_engine: bool,
    /// With the own engine in use, Equalizer APO plays the tone instead (its pre-mix copy), and the engine plays flat.
    pub play_with_apo: bool,
    /// Equalizer APO is used too (Settings); off, its config is kept flat.
    pub use_apo: bool,
    pub matched_filters: bool,
    pub shown: Shown,
    pub marks: Vec<Mark>,
    /// The name of the tone that was picked, until the user changes anything.
    pub tone_name: Option<String>,
    pub custom_limit_hz: Option<f32>,
    pub tested_limit_hz: Option<f32>,
    pub language: Option<String>,
    /// Headphones, instead of speakers: their correction is applied under the tone while `correction_on`.
    pub headphone: Option<crate::settings::Headphone>,
    pub correction_on: bool,
    /// See `Settings::apo_changed_boot`.
    pub apo_changed_boot: Option<u64>,
    device_rate: Option<f64>,
    last_write_ms: Option<u64>,
    dirty: bool,
    /// The states to go back to, the latest last, and those gone back from.
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The preamp of the chain it was last worked out for: finding it means following the tone's response over
    /// thousands of frequencies, and it is asked for several times in every frame.
    preamp_memo: std::cell::RefCell<Option<(Chain, f32)>>,
    /// How many times the preamp was really worked out.
    pub(crate) preamp_runs: std::cell::Cell<u32>,
}

use eq_core::config::Mode;
use eq_core::speaker::builtin;
use eq_core::tone::{BASS_HZ_UNKNOWN, KNOB_DB, POINT_DB, Q_MAX, Q_MIN, Role, WIDTH_MAX};
use eq_core::warn::{Warning, warnings};

use crate::i18n::number;
use crate::settings::Settings;
use crate::t;

/// A knob step: 1 dB for Bas and Tiz, a sixth of the way for the width.
const WIDTH_STEP: f32 = 0.25;
/// Dragging a knob this many pixels takes it across its whole range.
const DRAG_PX: f32 = 160.0;
/// At most one write per this many milliseconds, so the sound follows the hand without flooding the engine.
const WRITE_EVERY_MS: u64 = 40;
/// No tone has more bands than this: it is far more than a curve needs, and Equalizer APO works every one of them out
/// for every sample.
pub const MAX_BANDS: usize = 20;
/// The width a band starts with when it becomes a shelf or a pass: the flattest knee.
const SHELF_OR_PASS_Q: f32 = 0.71;
/// A point added by a double click.
const NEW_POINT_Q: f32 = 1.4;
/// One wheel notch narrows or widens a point by this factor.
const Q_PER_NOTCH: f32 = 1.25;

/// A frequency to three significant figures and a gain to a tenth of a dB: what a hand on a pointer can mean, and what
/// reads well in the file.
fn round_hz(hz: f32) -> f32 {
    let step = 10f32.powf(hz.max(1.0).log10().floor() - 2.0);
    (hz / step).round() * step
}

fn round_db(db: f32) -> f32 {
    let r = (db * 10.0).round() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

/// A number as a person types it into a field: a comma or a point for the decimal mark, "k" for thousands, the unit
/// after it or not ("1,2 k", "60 hz", "−3,5 dB"). Nothing for what is not one number.
pub fn parse_number(text: &str) -> Option<f32> {
    let t = text.trim().to_lowercase().replace('\u{2212}', "-");
    let t = t.trim_end_matches("hz").trim_end_matches("db").trim();
    let (t, times) = match t.strip_suffix('k') {
        Some(rest) => (rest.trim(), 1000.0),
        None => (t, 1.0),
    };
    if t.is_empty() || t.matches([',', '.']).count() > 1 {
        return None;
    }
    let v: f32 = t.replace(',', ".").parse().ok()?;
    v.is_finite().then_some(v * times)
}

fn speaker_of(s: &Settings) -> Option<Speaker> {
    match s.speaker.as_deref() {
        Some("custom") => s.custom_limit_hz.or(s.tested_limit_hz).map(Speaker::custom),
        Some(id) => builtin().into_iter().find(|sp| sp.id == id),
        None => s.tested_limit_hz.map(Speaker::custom),
    }
}

fn mark_from(kind: &str, hz: f32) -> Option<Mark> {
    match kind {
        "booms" => Some(Mark::Booms(hz)),
        "vanishes" => Some(Mark::Vanishes(hz)),
        "good" => Some(Mark::Good(hz)),
        _ => None,
    }
}

fn mark_to(m: &Mark) -> (String, f32) {
    match m {
        Mark::Booms(hz) => ("booms".into(), *hz),
        Mark::Vanishes(hz) => ("vanishes".into(), *hz),
        Mark::Good(hz) => ("good".into(), *hz),
    }
}

impl Model {
    pub fn new(settings: &Settings, engine: Engine, device_rate: Option<f64>) -> Model {
        let speaker = speaker_of(settings);
        let mut tone = settings.tone.clone().unwrap_or_else(|| Tone::for_speaker(speaker.as_ref()));
        tone.clamp();
        // a tone from a file may lack a knob's band; asking for it puts it back, flat
        tone.band_mut(Role::Bass);
        tone.band_mut(Role::Treble);
        let mut m = Model {
            shown: Shown { bass: Spring::at(0.0), treble: Spring::at(0.0), width: Spring::at(0.0), amount: Spring::at(1.0), preamp: Spring::at(0.0) },
            tone,
            speaker,
            listen: Listen::Tone,
            engine,
            own_engine: false,
            play_with_apo: settings.play_with_apo,
            use_apo: settings.use_apo,
            matched_filters: settings.matched_filters,
            marks: settings.marks.iter().filter_map(|(k, hz)| mark_from(k, *hz)).collect(),
            tone_name: settings.tone_name.clone(),
            custom_limit_hz: settings.custom_limit_hz,
            tested_limit_hz: settings.tested_limit_hz,
            language: settings.language.clone(),
            headphone: settings.headphone.clone(),
            correction_on: !settings.correction_off,
            apo_changed_boot: settings.apo_changed_boot,
            device_rate,
            last_write_ms: None,
            undo: Vec::new(),
            redo: Vec::new(),
            preamp_memo: std::cell::RefCell::new(None),
            preamp_runs: std::cell::Cell::new(0),
            dirty: true,
        };
        m.aim();
        m
    }

    pub fn settings(&self) -> Settings {
        Settings {
            headphone: self.headphone.clone(),
            correction_off: !self.correction_on,
            apo_changed_boot: self.apo_changed_boot,
            play_with_apo: self.play_with_apo,
            use_apo: self.use_apo,
            matched_filters: self.matched_filters,
            speaker: self.speaker.as_ref().map(|s| s.id.clone()),
            custom_limit_hz: self.custom_limit_hz,
            tested_limit_hz: self.tested_limit_hz,
            language: self.language.clone(),
            marks: self.marks.iter().map(mark_to).collect(),
            tone_name: self.tone_name.clone(),
            tone: Some(self.tone.clone()),
        }
    }

    /// The tone was changed by hand: it is no longer the named tone it started as, and it has to be written.
    fn changed(&mut self) {
        self.tone.clamp();
        self.tone_name = None;
        self.dirty = true;
    }

    fn knob_value(&mut self, knob: Knob) -> &mut f32 {
        match knob {
            Knob::Bass => &mut self.tone.band_mut(Role::Bass).gain_db,
            Knob::Treble => &mut self.tone.band_mut(Role::Treble).gain_db,
            Knob::Width => &mut self.tone.width,
        }
    }

    fn knob_range(knob: Knob) -> (f32, f32, f32) {
        match knob {
            Knob::Width => (0.0, WIDTH_MAX, WIDTH_STEP),
            _ => (-KNOB_DB, KNOB_DB, 1.0),
        }
    }

    pub fn knob(&self, knob: Knob) -> f32 {
        match knob {
            Knob::Bass => self.tone.band(Role::Bass).map_or(0.0, |b| b.gain_db),
            Knob::Treble => self.tone.band(Role::Treble).map_or(0.0, |b| b.gain_db),
            Knob::Width => self.tone.width,
        }
    }

    /// One click of - or +, or one press of an arrow key: whole steps, landing on a whole step.
    pub fn nudge(&mut self, knob: Knob, steps: i32) {
        self.checkpoint();
        let (lo, hi, step) = Model::knob_range(knob);
        let v = self.knob_value(knob);
        *v = (((*v / step).round() + steps as f32) * step).clamp(lo, hi);
        self.changed();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { tone: self.tone.clone(), tone_name: self.tone_name.clone(), speaker: self.speaker.clone(), headphone: self.headphone.clone(), correction_on: self.correction_on }
    }

    fn is_at(&self, s: &Snapshot) -> bool {
        s.tone == self.tone && s.tone_name == self.tone_name && s.speaker == self.speaker && s.headphone == self.headphone && s.correction_on == self.correction_on
    }

    /// Marks the state as one to come back to. Every change that is one act marks it itself; a drag or a turn of the
    /// wheel is many changes and one act, so the view marks its start.
    pub fn checkpoint(&mut self) {
        if !self.undo.last().is_some_and(|s| self.is_at(s)) {
            self.undo.push(self.snapshot());
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    fn restore(&mut self, s: Snapshot) {
        (self.tone, self.tone_name, self.speaker, self.headphone, self.correction_on) = (s.tone, s.tone_name, s.speaker, s.headphone, s.correction_on);
        self.aim();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        self.undo.iter().any(|s| !self.is_at(s))
    }

    pub fn can_redo(&self) -> bool {
        self.redo.iter().any(|s| !self.is_at(s))
    }

    /// One step back. Marks that changed nothing (a press without a move) are passed over.
    pub fn undo(&mut self) -> bool {
        while let Some(s) = self.undo.pop() {
            if !self.is_at(&s) {
                self.redo.push(self.snapshot());
                self.restore(s);
                return true;
            }
        }
        false
    }

    /// One step forward again, after a step back.
    pub fn redo(&mut self) -> bool {
        while let Some(s) = self.redo.pop() {
            if !self.is_at(&s) {
                self.undo.push(self.snapshot());
                self.restore(s);
                return true;
            }
        }
        false
    }

    /// For a model loaded from settings that were changed from outside: it takes over the steps back of the model it
    /// replaces, with that model's state as the latest, so that what an assistant did can be taken back in the window.
    /// The model for settings changed on disk (by an assistant, or by this window's own save), keeping what is not a
    /// setting but the machine's state, and the way back to what was there. Losing `own_engine` here once dropped
    /// Equalizer APO's `Stage: post-mix`, and the tone was applied twice.
    pub fn reloaded(&mut self, settings: &Settings) -> Model {
        let mut loaded = Model::new(settings, self.engine.clone(), self.device_rate());
        loaded.own_engine = self.own_engine;
        loaded.follow(self);
        loaded
    }

    pub fn follow(&mut self, old: &mut Model) {
        self.undo = std::mem::take(&mut old.undo);
        self.undo.push(old.snapshot());
        self.redo.clear();
    }

    /// A knob set to a value outright (by an assistant, not by a hand): kept inside the knob's range.
    pub fn set_knob(&mut self, knob: Knob, value: f32) {
        self.checkpoint();
        let (lo, hi, _) = Model::knob_range(knob);
        if value.is_finite() {
            *self.knob_value(knob) = value.clamp(lo, hi);
            self.changed();
        }
    }

    /// Replaces every point the user added with these; the knobs' bands stay. No more than the tone holds, and
    /// every value inside what the app allows.
    pub fn set_points(&mut self, points: Vec<eq_core::tone::Band>) {
        self.checkpoint();
        self.tone.bands.retain(|b| b.role.is_some());
        let room = MAX_BANDS.saturating_sub(self.tone.bands.len());
        self.tone.bands.extend(points.into_iter().take(room).map(|b| eq_core::tone::Band { role: None, ..b }));
        self.tone.clamp();
        self.changed();
    }

    /// The whole tone on or off. Off applies nothing at all, the preamp included.
    pub fn set_enabled(&mut self, on: bool) {
        self.checkpoint();
        self.tone.enabled = on;
        self.aim();
        self.dirty = true;
    }

    /// A drag that started with the knob at `start` and has moved `pixels` (up or right is more).
    pub fn drag(&mut self, knob: Knob, start: f32, pixels: f32) {
        let (lo, hi, _) = Model::knob_range(knob);
        let moved = if pixels.is_finite() { pixels * (hi - lo) / DRAG_PX } else { 0.0 };
        *self.knob_value(knob) = (start + moved).clamp(lo, hi);
        self.changed();
    }

    /// A new point on the curve. Returns its place among the bands, or nothing when the tone is full.
    pub fn add_point(&mut self, hz: f32, db: f32) -> Option<usize> {
        if self.tone.bands.len() >= MAX_BANDS {
            return None;
        }
        self.checkpoint();
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        self.tone.bands.push(eq_core::tone::Band { kind: eq_core::filter::Kind::Peak, freq: round_hz(finite(hz, 1000.0).clamp(20.0, 20000.0)), gain_db: round_db(finite(db, 0.0)), q: NEW_POINT_Q, role: None });
        self.changed();
        Some(self.tone.bands.len() - 1)
    }

    /// Makes a point another kind of filter. A knob's band stays the shelf its knob turns. A pass has no gain; a band
    /// that becomes one loses its own, and every band starts its new life with the width that suits the kind.
    pub fn set_kind(&mut self, i: usize, kind: eq_core::filter::Kind) {
        self.checkpoint();
        let Some(b) = self.tone.bands.get_mut(i) else { return };
        if b.role.is_some() || b.kind == kind {
            return;
        }
        b.kind = kind;
        b.q = if kind == eq_core::filter::Kind::Peak { NEW_POINT_Q } else { SHELF_OR_PASS_Q };
        if kind.is_pass() {
            b.gain_db = 0.0;
        }
        self.changed();
    }

    /// Values typed for a band: taken as typed (to 1 Hz, or 0.1 Hz below 100 Hz; 0.1 dB; 0.01 of width), kept inside
    /// what the app allows. What is not given, or is not a number, stays as it is.
    pub fn set_values(&mut self, i: usize, hz: Option<f32>, db: Option<f32>, q: Option<f32>) {
        self.checkpoint();
        let Some(b) = self.tone.bands.get_mut(i) else { return };
        if let Some(hz) = hz.filter(|v| v.is_finite()) {
            let hz = hz.clamp(20.0, 20000.0);
            b.freq = if hz < 100.0 { (hz * 10.0).round() / 10.0 } else { hz.round() };
        }
        if let Some(db) = db.filter(|v| v.is_finite() && !b.kind.is_pass()) {
            let most = if b.role.is_some() { KNOB_DB } else { POINT_DB };
            b.gain_db = round_db(db.clamp(-most, most));
        }
        if let Some(q) = q.filter(|v| v.is_finite()) {
            b.q = (q.clamp(Q_MIN, Q_MAX) * 100.0).round() / 100.0;
        }
        self.changed();
    }

    /// A point dragged on the curve. A knob's band stays a shelf and its knob follows.
    pub fn move_point(&mut self, i: usize, hz: f32, db: f32) {
        let Some(b) = self.tone.bands.get_mut(i) else { return };
        if hz.is_finite() {
            b.freq = round_hz(hz.clamp(20.0, 20000.0));
        }
        if db.is_finite() && !b.kind.is_pass() {
            let most = if b.role.is_some() { KNOB_DB } else { POINT_DB };
            b.gain_db = round_db(db.clamp(-most, most));
        }
        self.changed();
    }

    pub fn scroll_q(&mut self, i: usize, notches: f32) {
        let Some(b) = self.tone.bands.get_mut(i) else { return };
        if notches.is_finite() {
            b.q = (b.q * Q_PER_NOTCH.powf(notches)).clamp(Q_MIN, Q_MAX);
        }
        self.changed();
    }

    /// Removes a point the user added. The bands the knobs turn cannot be removed.
    pub fn remove_point(&mut self, i: usize) {
        self.checkpoint();
        if self.tone.bands.get(i).is_some_and(|b| b.role.is_none()) {
            self.tone.bands.remove(i);
            self.changed();
        }
    }

    pub fn set_listen(&mut self, l: Listen) {
        if self.listen != l {
            self.listen = l;
            self.dirty = true;
        }
    }

    /// The tone has to be written again although it did not change: the engine became ours, a test ended.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn chain(&self) -> Chain {
        self.tone.chain_with(self.speaker.as_ref(), self.correction())
    }

    /// The headphones' correction, when there are headphones and it is switched on.
    fn correction(&self) -> &[eq_core::tone::Band] {
        match &self.headphone {
            Some(h) if self.correction_on => &h.bands,
            _ => &[],
        }
    }

    /// Headphones picked: they take the speakers' place (no limit, no protection filter) and bring their correction.
    pub fn set_headphone(&mut self, headphone: crate::settings::Headphone) {
        self.checkpoint();
        self.set_speaker(SpeakerChoice::Unknown);
        self.headphone = Some(headphone);
        self.correction_on = true;
        self.dirty = true;
    }

    pub fn set_correction(&mut self, on: bool) {
        self.checkpoint();
        self.correction_on = on;
        self.dirty = true;
    }

    /// The preamp of the tone as set (not of what is drawn mid-swing).
    pub fn preamp_db(&self) -> f32 {
        let chain = self.chain();
        if let Some((known, preamp)) = &*self.preamp_memo.borrow()
            && *known == chain
        {
            return *preamp;
        }
        let preamp = chain.preamp_db(self.device_rate) as f32;
        self.preamp_runs.set(self.preamp_runs.get() + 1);
        *self.preamp_memo.borrow_mut() = Some((chain, preamp));
        preamp
    }

    /// Points the springs at what the tone now is.
    fn aim(&mut self) {
        self.shown.bass.target = self.knob(Knob::Bass);
        self.shown.treble.target = self.knob(Knob::Treble);
        self.shown.width.target = self.tone.width;
        self.shown.amount.target = if self.listen == Listen::Bypass || !self.tone.enabled { 0.0 } else { 1.0 };
        self.shown.preamp.target = self.preamp_db();
    }

    fn springs(&mut self) -> [&mut Spring; 5] {
        let s = &mut self.shown;
        [&mut s.bass, &mut s.treble, &mut s.width, &mut s.amount, &mut s.preamp]
    }

    /// Moves what is shown towards what is set. `true` while anything is still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        self.aim();
        self.springs().into_iter().fold(false, |moving, s| {
            s.step(dt);
            moving | !s.settled()
        })
    }

    /// For people who asked Windows for less motion: what is shown is what is set, at once.
    pub fn settle(&mut self) {
        self.aim();
        self.springs().into_iter().for_each(Spring::jump);
    }

    /// The chain as it is drawn now: the knobs at their springs' positions, everything faded by how far the tone is on.
    pub fn shown_chain(&self) -> Chain {
        let amount = self.shown.amount.x.clamp(0.0, 1.2);
        if amount < 0.001 {
            return Chain::default();
        }
        let mut t = self.tone.clone();
        t.enabled = true;
        for b in &mut t.bands {
            b.gain_db = amount * match b.role {
                Some(Role::Bass) => self.shown.bass.x,
                Some(Role::Treble) => self.shown.treble.x,
                None => b.gain_db,
            };
        }
        t.width = (self.shown.width.x * amount).max(0.0);
        let mut chain = t.chain_with(self.speaker.as_ref(), self.correction());
        // the protection filter has no gain to fade: it slides down out of the plot instead
        if let Some(hp) = chain.main.iter_mut().find(|s| s.kind == eq_core::filter::Kind::HighPass) {
            hp.freq = (hp.freq * amount.min(1.0) as f64).max(0.5);
        }
        chain
    }

    pub fn device_rate(&self) -> Option<f64> {
        self.device_rate
    }

    /// Below this the speaker gives nothing useful: what the user's own test found, else what is known of the speaker.
    pub fn limit_hz(&self) -> Option<f32> {
        match &self.headphone {
            Some(h) if !h.speakers => return None,
            // measured loudspeakers: what the user's own test found still holds
            Some(_) => return self.tested_limit_hz,
            None => {}
        }
        self.tested_limit_hz.or(self.speaker.as_ref().map(Speaker::limit_hz))
    }

    /// The speaker's name for the picker.
    pub fn speaker_label(&self) -> String {
        if let Some(h) = &self.headphone {
            return h.name.clone();
        }
        match &self.speaker {
            Some(s) if !s.name.is_empty() => s.name.clone(),
            Some(s) => t!("{N} Hz'e kadar").replace("{N}", &format!("{:.0}", s.f3_hz)),
            None => t!("Bilinmiyor").to_owned(),
        }
    }

    /// What is known of the speaker, the user's own test left aside.
    pub fn box_limit_hz(&self) -> Option<f32> {
        self.speaker.as_ref().map(Speaker::limit_hz)
    }

    /// The chain of the tone as set, with nothing mid-swing.
    pub fn shown_chain_at_rest(&self) -> Chain {
        self.chain()
    }

    /// A new speaker. The bass shelf moves with it if it still sits where the old speaker put it; one the user placed stays.
    pub fn set_speaker(&mut self, choice: SpeakerChoice) {
        self.checkpoint();
        let default_hz = |sp: Option<&Speaker>| sp.map_or(BASS_HZ_UNKNOWN, Speaker::bass_centre_hz);
        let old = default_hz(self.speaker.as_ref());
        self.headphone = None;
        let new = match choice {
            SpeakerChoice::BuiltIn(id) => builtin().into_iter().find(|s| s.id == id),
            SpeakerChoice::Custom { f3_hz } => {
                let f3 = if f3_hz.is_finite() { f3_hz.clamp(20.0, 300.0) } else { 60.0 };
                self.custom_limit_hz = Some(f3);
                Some(Speaker::custom(f3))
            }
            SpeakerChoice::Unknown => None,
        };
        let bass = self.tone.band_mut(Role::Bass);
        if bass.freq == old {
            bass.freq = default_hz(new.as_ref());
        }
        self.tone.protection = new.is_some();
        self.tone.speaker = new.as_ref().map(|s| s.id.clone());
        self.speaker = new;
        self.dirty = true;
    }

    /// A tone picked from the list: it becomes the tone, for the speaker that is set, under its name.
    pub fn apply_tone(&mut self, name: &str, tone: &Tone) {
        self.checkpoint();
        let mut tone = tone.clone();
        tone.speaker = self.speaker.as_ref().map(|s| s.id.clone());
        tone.protection = self.speaker.is_some();
        tone.enabled = true;
        tone.clamp();
        tone.band_mut(Role::Bass);
        tone.band_mut(Role::Treble);
        self.tone = tone;
        self.tone_name = Some(name.to_owned());
        self.dirty = true;
    }

    /// What a by-ear test found. A speaker test's limit is kept (and stands in for a speaker nobody named); a room
    /// test's marks are kept, and for every place that booms a cut is returned for the user to take or leave.
    pub fn apply_outcome(&mut self, outcome: crate::listening::Outcome) -> Vec<eq_core::tone::Band> {
        match outcome {
            crate::listening::Outcome::Limit(Some(hz)) => {
                self.tested_limit_hz = Some(hz);
                if self.speaker.is_none() {
                    self.set_speaker(SpeakerChoice::Custom { f3_hz: hz });
                }
                Vec::new()
            }
            crate::listening::Outcome::Limit(None) => Vec::new(),
            crate::listening::Outcome::Room(marks) => {
                let cuts = marks.iter().filter_map(|m| if let Mark::Booms(hz) = m { Some(eq_core::hearing::cut_for(*hz, &marks)) } else { None }).collect();
                self.marks = marks;
                cuts
            }
        }
    }

    /// A cut the room test offered, taken: from here on it is a point like any other.
    pub fn accept_cut(&mut self, cut: eq_core::tone::Band) {
        self.tone.bands.push(cut);
        self.changed();
    }

    pub fn write_pending(&self) -> bool {
        self.dirty && (self.engine == Engine::Ready || self.own_engine)
    }

    /// The text for `rustyeq.txt`, when there is something new to write and the last write is long enough ago.
    pub fn text_to_write(&mut self, now_ms: u64) -> Option<String> {
        if !self.write_pending() || self.last_write_ms.is_some_and(|last| now_ms < last.saturating_add(WRITE_EVERY_MS)) {
            return None;
        }
        self.dirty = false;
        self.last_write_ms = Some(now_ms);
        Some(self.text())
    }

    fn mode(&self) -> Mode {
        match self.listen {
            Listen::Tone => Mode::Normal,
            Listen::Bypass => Mode::Bypass,
            Listen::Delta => Mode::Delta,
        }
    }

    /// Equalizer APO plays the tone in its pre-mix copy, the own engine stays flat: chosen, and the engine is in use.
    pub fn apo_plays(&self) -> bool {
        self.use_apo && self.own_engine && self.play_with_apo
    }

    /// The tone as text for the way it is being listened to. With the own engine in use and playing, only for Equalizer
    /// APO's post-mix copy: on the engine's device it has none, and its pre-mix copy would otherwise apply the tone a
    /// second time (measured: the tone twice, bass +12 dB). With Equalizer APO playing, the plain text: its pre-mix copy
    /// takes it there by itself.
    ///
    /// Equalizer APO not used (the default): a flat config, so that an Equalizer APO that is installed adds nothing (its
    /// pre-mix copy would otherwise apply the last tone it was given, beside the engine).
    pub fn text(&self) -> String {
        if !self.use_apo {
            return eq_core::config::config_text(&self.tone, None, Mode::Flat, None);
        }
        let text = eq_core::config::config_text_with(&self.tone, self.speaker.as_ref(), self.correction(), self.mode(), self.device_rate);
        if self.own_engine && !self.play_with_apo { eq_core::config::in_stage(&text, "post-mix") } else { text }
    }

    /// The same, for rustyeq's own engine: flat while Equalizer APO plays the tone.
    pub fn program(&self) -> eq_dsp::Program {
        if self.apo_plays() {
            return eq_dsp::Program::flat();
        }
        let design = if self.matched_filters { eq_dsp::Design::Matched } else { eq_dsp::Design::Cookbook };
        eq_core::engine::program_with(&self.tone, self.speaker.as_ref(), self.correction(), self.mode(), self.device_rate, design)
    }

    pub fn hints(&self) -> Hints {
        let warned = warnings(&self.tone, self.speaker.as_ref());
        let bass_hz = self.tone.band(Role::Bass).map_or(0.0, |b| b.freq);
        let bass = warned
            .iter()
            .find_map(|w| match w {
                Warning::BelowLimit { limit_hz, .. } => {
                    Some(t!("Bu hoparlör {N} Hz altını çalamaz; buradaki artış yalnızca ses yüksekliğinden yer").replace("{N}", &format!("{limit_hz:.0}")))
                }
                Warning::Caution { note } => Some(note.clone()),
                Warning::SpeakerLimiter => Some(t!("Yüksek seste hoparlör bunu kendisi ezer").to_owned()),
            })
            .unwrap_or_else(|| {
                let text = if self.speaker.is_some() { t!("{N} Hz ve altı; hoparlörüne göre ayarlı") } else { t!("{N} Hz ve altı") };
                text.replace("{N}", &format!("{bass_hz:.0}"))
            });
        let treble_db = self.knob(Knob::Treble);
        // the card shows whole decibels: what rounds to zero there is "nothing" here too
        let treble = if treble_db >= 0.5 {
            t!("Parlaklık ekler").to_owned()
        } else if treble_db <= -0.5 {
            t!("Sertliği alır").to_owned()
        } else {
            let khz = self.tone.band(Role::Treble).map_or(8.0, |b| b.freq / 1000.0);
            t!("{N} kHz ve üstü").replace("{N}", &format!("{khz:.0}"))
        };
        let width = if self.tone.width > 1.0 { t!("Fazlası ortadaki vokali geri iter") } else { t!("Vokal ve lead bölgesine dokunmaz") }.to_owned();
        let preamp = self.preamp_db();
        let footer = match self.listen {
            Listen::Bypass => t!("Ton kapalı; ses yüksekliği aynı tutuluyor").to_owned(),
            Listen::Delta => t!("Yalnızca fark çalıyor").to_owned(),
            Listen::Tone if preamp < -3.0 => {
                t!("Ses {N} dB kısıldı, kartın ya da hoparlörün düğmesinden o kadar aç").replace("{N}", &format!("{:.0}", -preamp))
            }
            Listen::Tone => t!("Otomatik ayarlanıyor").to_owned(),
        };
        Hints { bass, treble, width, footer }
    }

    /// "Ön kazanç −7,7 dB", following its spring so the number counts instead of jumping.
    pub fn preamp_label(&self) -> String {
        t!("Ön kazanç {N} dB").replace("{N}", &number(self.shown.preamp.x.min(0.0), 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::test_language;
    use crate::settings::Settings;
    use eq_core::filter::Kind;
    use eq_core::tone::Role;

    #[test]
    fn settings_read_again_keep_the_engine_and_so_the_tone_once() {
        let mut x = m();
        x.own_engine = true;
        x.use_apo = true;
        let settings = x.settings();
        let y = x.reloaded(&settings);
        assert!(y.own_engine, "the engine is the machine's, not a setting");
        assert!(y.text().contains("\r\nStage: post-mix\r\n"), "Equalizer APO's pre-mix copy still keeps out");
    }

    #[test]
    fn equalizer_apo_not_used_gets_a_flat_config_and_the_engine_the_tone() {
        assert!(!Model::new(&Settings::default(), Engine::Ready, None).use_apo, "off by default");
        let mut x = m();
        x.own_engine = true;
        x.use_apo = false;
        let text = x.text();
        assert!(text.lines().nth(1) == Some("Preamp: 0 dB") && !text.contains("Filter:"), "Equalizer APO adds nothing: {text}");
        assert!(!x.program().main.is_empty());
        x.play_with_apo = true;
        assert!(!x.program().main.is_empty(), "the choice of Equalizer APO means nothing while it is not used");
        x.matched_filters = true;
        assert_eq!(x.program().design, eq_dsp::Design::Matched);
    }

    #[test]
    fn with_both_engines_on_a_device_exactly_one_plays_the_tone() {
        let mut x = m();
        x.own_engine = true;
        x.use_apo = true;
        assert!(x.text().contains("\r\nStage: post-mix\r\n") && !x.program().main.is_empty(), "the engine plays, Equalizer APO's pre-mix copy is told to keep out");
        x.play_with_apo = true;
        assert!(!x.text().contains("Stage:") && x.program() == eq_dsp::Program::flat(), "Equalizer APO plays (its pre-mix copy), the engine is flat");
        x.own_engine = false;
        assert!(!x.text().contains("Stage:"), "without the engine the choice means nothing: Equalizer APO as always");
        assert!(Model::new(&x.settings(), Engine::Ready, None).play_with_apo, "the choice is remembered");
    }

    /// Measured in 0.1.1: the preamp was worked out three times in every frame, 2 ms of each frame for a number that
    /// changes only when the tone does.
    #[test]
    fn the_preamp_is_worked_out_once_for_a_tone_and_not_on_every_frame() {
        let mut x = m();
        let first = x.preamp_db();
        let runs = x.preamp_runs.get();
        for _ in 0..50 {
            assert_eq!(x.preamp_db(), first);
            let _ = x.hints();
        }
        assert_eq!(x.preamp_runs.get(), runs, "nothing changed, so nothing is worked out again");
        x.nudge(Knob::Bass, 1);
        assert_ne!(x.preamp_db(), first, "a changed tone has its own preamp");
        let _ = x.hints();
        assert_eq!(x.preamp_runs.get(), runs + 1, "worked out once for the new tone");
    }

    #[test]
    fn no_more_than_twenty_bands() {
        let mut x = m();
        while x.tone.bands.len() < MAX_BANDS {
            assert!(x.add_point(1000.0, 1.0).is_some());
        }
        assert_eq!(x.add_point(1000.0, 1.0), None);
        assert_eq!(x.tone.bands.len(), MAX_BANDS);
    }

    #[test]
    fn a_point_can_be_any_kind_but_a_knobs_band_stays_what_it_is() {
        use eq_core::filter::Kind;
        let mut x = m();
        let i = x.add_point(200.0, 5.0).unwrap();
        x.set_kind(i, Kind::HighShelf);
        assert_eq!((x.tone.bands[i].kind, x.tone.bands[i].gain_db), (Kind::HighShelf, 5.0));
        x.set_kind(i, Kind::LowPass);
        assert_eq!((x.tone.bands[i].kind, x.tone.bands[i].gain_db), (Kind::LowPass, 0.0), "a pass has no gain");
        x.move_point(i, 300.0, 9.0);
        x.set_values(i, None, Some(4.0), None);
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (300.0, 0.0), "and takes none, dragged or typed");
        x.set_kind(i, Kind::Peak);
        assert_eq!(x.tone.bands[i].gain_db, 0.0);
        let bass = x.tone.bands.iter().position(|b| b.role == Some(Role::Bass)).unwrap();
        x.set_kind(bass, Kind::Peak);
        assert_eq!(x.tone.bands[bass].kind, Kind::LowShelf, "the Bas knob turns a low shelf, whatever is asked");
        x.set_kind(999, Kind::Peak);
    }

    #[test]
    fn typed_values_are_taken_as_typed_and_kept_in_range() {
        let mut x = m();
        let i = x.add_point(200.0, 5.0).unwrap();
        x.set_values(i, Some(123.4), Some(-3.26), Some(2.347));
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db, x.tone.bands[i].q), (123.0, -3.3, 2.35));
        x.set_values(i, Some(61.47), None, None);
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (61.5, -3.3), "what is not given stays");
        x.set_values(i, Some(1.0e9), Some(99.0), Some(0.0));
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db, x.tone.bands[i].q), (20000.0, 15.0, 0.3));
        x.set_values(i, Some(f32::NAN), Some(f32::INFINITY), Some(f32::NAN));
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db, x.tone.bands[i].q), (20000.0, 15.0, 0.3), "nonsense changes nothing");
        let bass = x.tone.bands.iter().position(|b| b.role == Some(Role::Bass)).unwrap();
        x.set_values(bass, None, Some(99.0), None);
        assert_eq!(x.tone.bands[bass].gain_db, 12.0, "a knob's band keeps the knob's range");
        assert!(x.tone_name.is_none() && x.write_pending(), "typing is a change like any other");
        x.set_values(999, Some(100.0), None, None);
    }

    #[test]
    fn numbers_are_read_as_people_type_them() {
        let cases = [
            ("1,5", Some(1.5)),
            ("1.5", Some(1.5)),
            ("1k", Some(1000.0)),
            ("1,2 k", Some(1200.0)),
            ("-3", Some(-3.0)),
            ("−3,5", Some(-3.5)),
            (" 60 hz ", Some(60.0)),
            ("12 dB", Some(12.0)),
            ("", None),
            ("abc", None),
            ("1,2,3", None),
            ("k", None),
            ("inf", None),
            ("nan", None),
        ];
        for (text, want) in cases {
            assert_eq!(parse_number(text), want, "{text:?}");
        }
    }

    fn hd650() -> crate::settings::Headphone {
        let shelf = eq_core::tone::Band { kind: eq_core::filter::Kind::LowShelf, freq: 105.0, gain_db: 6.4, q: 0.7, role: None };
        crate::settings::Headphone { name: "Sennheiser HD 650".into(), source: "oratory1990".into(), path: "oratory1990/over-ear/Sennheiser HD 650".into(), bands: vec![shelf], speakers: false, measured: vec![(20.0, -10.0), (1000.0, 0.5)] }
    }

    #[test]
    fn headphones_bring_a_correction_and_take_the_speaker_away() {
        let mut x = m();
        let before = x.preamp_db();
        x.set_headphone(hd650());
        assert!(x.speaker.is_none() && !x.tone.protection, "headphones are not the speakers that were set");
        assert_eq!(x.speaker_label(), "Sennheiser HD 650");
        assert_eq!(x.limit_hz(), None, "and have no speaker's limit");
        let text = x.text();
        assert!(text.contains("Filter: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.7\r\n"), "{text}");
        assert!(!text.contains("HP Fc 35"));
        assert!(x.preamp_db() < before - 3.0, "the preamp covers the correction too: {} after {before}", x.preamp_db());
        assert!(x.write_pending());
        assert!(x.shown_chain_at_rest().main.iter().all(|s| s.freq != 105.0), "the correction is not one of the tone's bands");
        x.set_correction(false);
        assert!(!x.text().contains("Fc 105 Hz"), "switched off, it is not written");
        x.set_correction(true);
        assert!(x.text().contains("Fc 105 Hz"));
        x.set_speaker(SpeakerChoice::BuiltIn("jbl-305p-mkii".into()));
        assert!(x.headphone.is_none() && !x.text().contains("Fc 105 Hz"), "speakers chosen: the headphones are gone");
    }

    #[test]
    fn the_headphones_are_remembered() {
        let mut x = m();
        x.set_headphone(hd650());
        x.set_correction(false);
        let back: Settings = toml::from_str(&toml::to_string(&x.settings()).unwrap()).unwrap();
        let y = Model::new(&back, Engine::Ready, Some(48000.0));
        assert_eq!((y.headphone, y.correction_on), (Some(hd650()), false));
        assert!(Model::new(&Settings::default(), Engine::Ready, None).correction_on, "a correction is on unless it was switched off");
    }

    #[test]
    fn changes_can_be_taken_back_and_put_back() {
        let mut x = m();
        let original = x.tone.clone();
        assert!(!x.can_undo() && !x.undo(), "nothing was changed yet");
        x.nudge(Knob::Bass, -1);
        x.nudge(Knob::Bass, -1);
        let i = x.add_point(1000.0, 3.0).unwrap();
        // a drag: the view marks its start, then the point moves many times
        x.checkpoint();
        x.move_point(i, 2000.0, 5.0);
        x.move_point(i, 2100.0, 6.0);
        assert!(x.can_undo());
        assert!(x.undo());
        assert_eq!(x.tone.bands[i].freq, 1000.0, "the whole drag is one step back");
        assert!(x.undo());
        assert_eq!(x.tone.bands.len(), original.bands.len(), "then the point is gone");
        assert!(x.undo() && x.undo());
        assert_eq!(x.tone, original);
        assert!(!x.undo() && !x.can_undo(), "and that is where it started");
        assert!(x.write_pending(), "what is taken back is written for the engine like any change");
        assert!(x.can_redo() && x.redo());
        assert_eq!(x.knob(Knob::Bass), original.band(Role::Bass).unwrap().gain_db - 1.0);
        x.nudge(Knob::Treble, 1);
        assert!(!x.can_redo() && !x.redo(), "a new change ends what could be put back");
        // a press that changed nothing leaves no empty step
        x.checkpoint();
        x.checkpoint();
        assert!(x.undo());
        assert_eq!(x.knob(Knob::Treble), 0.0);
    }

    #[test]
    fn a_picked_tone_and_headphones_can_be_taken_back_too() {
        let mut x = m();
        x.tone_name = Some("Benim tonum".into());
        let (tone, speaker) = (x.tone.clone(), x.speaker.clone());
        x.apply_tone("Düz", &Tone::for_speaker(x.speaker.as_ref()));
        x.set_headphone(hd650());
        x.set_correction(false);
        assert!(x.undo());
        assert!(x.correction_on);
        assert!(x.undo());
        assert!(x.headphone.is_none() && x.speaker == speaker && x.tone.protection, "the speakers are back with their protection");
        assert!(x.undo());
        assert_eq!((x.tone.clone(), x.tone_name.as_deref()), (tone, Some("Benim tonum")), "and the tone with its name");
    }

    #[test]
    fn a_change_from_outside_can_be_taken_back_in_the_window() {
        let mut window = m();
        window.nudge(Knob::Bass, -2);
        // an assistant changed the settings; the window loads them into a new model, which follows the old one
        let mut theirs = Settings { tone: Some(Tone::for_speaker(None)), ..Settings::default() };
        theirs.tone.as_mut().unwrap().band_mut(Role::Treble).gain_db = 7.0;
        let mut loaded = Model::new(&theirs, Engine::Ready, Some(48000.0));
        loaded.follow(&mut window);
        assert!(loaded.undo());
        assert_eq!((loaded.knob(Knob::Bass), loaded.knob(Knob::Treble), loaded.speaker.is_some()), (4.0, 0.0, true), "what the window had before");
        assert!(loaded.undo(), "and the window's own earlier steps are still there");
        assert_eq!(loaded.knob(Knob::Bass), 6.0);
    }

    /// A model writing for Equalizer APO, as most of these tests look at its config.
    fn m() -> Model {
        let s = Settings { tone: Some(Tone::owners()), speaker: Some("jbl-305p-mkii".into()), use_apo: true, ..Settings::default() };
        Model::new(&s, Engine::Ready, Some(48000.0))
    }

    #[test]
    fn a_knob_step_is_one_decibel_and_stops_at_the_end() {
        let mut x = m();
        x.nudge(Knob::Bass, 1);
        assert_eq!(x.tone.band_mut(Role::Bass).gain_db, 7.0);
        x.nudge(Knob::Bass, 99);
        assert_eq!(x.tone.band_mut(Role::Bass).gain_db, 12.0);
        x.nudge(Knob::Width, -99);
        assert_eq!(x.tone.width, 0.0);
    }

    #[test]
    fn dragging_a_knob_covers_its_range_in_160_pixels() {
        let mut x = m();
        x.drag(Knob::Treble, 0.0, 80.0);
        assert_eq!(x.tone.band_mut(Role::Treble).gain_db, 12.0);
        x.drag(Knob::Width, 1.0, -9999.0);
        assert_eq!(x.tone.width, 0.0);
    }

    #[test]
    fn dragging_the_bass_point_moves_the_knob() {
        let mut x = m();
        x.move_point(0, 90.0, 9.0);
        let b = x.tone.band_mut(Role::Bass).clone();
        assert_eq!((b.kind, b.freq, b.gain_db), (Kind::LowShelf, 90.0, 9.0));
    }

    #[test]
    fn points_come_and_go_but_the_knobs_bands_stay() {
        let mut x = m();
        let n = x.tone.bands.len();
        let i = x.add_point(250.0, -3.0).unwrap();
        assert_eq!(x.tone.bands.len(), n + 1);
        x.remove_point(i);
        x.remove_point(0);
        x.remove_point(999);
        assert_eq!(x.tone.bands.len(), n);
    }

    #[test]
    fn a_point_cannot_leave_the_plot() {
        let mut x = m();
        let i = x.add_point(5.0, 99.0).unwrap();
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (20.0, 15.0));
        x.move_point(i, f32::NAN, f32::INFINITY);
        assert!(x.tone.bands[i].freq.is_finite() && x.tone.bands[i].gain_db.is_finite());
    }

    #[test]
    fn a_point_lands_on_round_numbers() {
        let mut x = m();
        let i = x.add_point(1221.08, 5.99).unwrap();
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (1220.0, 6.0));
        x.move_point(i, 61.47, -3.26);
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (61.5, -3.3));
        x.move_point(i, 15234.0, 0.04);
        assert_eq!((x.tone.bands[i].freq, x.tone.bands[i].gain_db), (15200.0, 0.0));
    }

    #[test]
    fn the_wheel_narrows_and_widens_a_point() {
        let mut x = m();
        let q = x.tone.bands[1].q;
        x.scroll_q(1, 2.0);
        assert!((x.tone.bands[1].q / q - Q_PER_NOTCH.powi(2)).abs() < 1e-3);
        x.scroll_q(1, 999.0);
        assert_eq!(x.tone.bands[1].q, 12.0);
    }

    #[test]
    fn writes_are_held_to_one_per_forty_milliseconds() {
        let mut x = m();
        x.nudge(Knob::Bass, 1);
        assert!(x.text_to_write(1000).is_some());
        x.nudge(Knob::Bass, 1);
        assert!(x.text_to_write(1020).is_none());
        assert!(x.write_pending());
        assert!(x.text_to_write(1041).is_some());
        assert!(x.text_to_write(2000).is_none());
        assert!(!x.write_pending());
    }

    #[test]
    fn what_is_written_is_the_target_not_the_swing() {
        let mut x = m();
        x.nudge(Knob::Bass, 2);
        x.step(0.016);
        assert!(x.text_to_write(0).unwrap().contains("Gain 8 dB"));
    }

    #[test]
    fn bypass_and_delta_keep_the_loudness() {
        let mut x = m();
        let p = |t: String| t.lines().nth(1).unwrap().to_owned();
        let n = p(x.text_to_write(0).unwrap());
        x.set_listen(Listen::Bypass);
        let b = x.text_to_write(100).unwrap();
        assert_eq!(p(b.clone()), n);
        assert_eq!(b.lines().count(), 2);
        x.set_listen(Listen::Delta);
        assert!(x.text_to_write(200).unwrap().contains("Copy: DL=L DR=R"));
    }

    #[test]
    fn bypass_flattens_what_is_drawn() {
        let mut x = m();
        while x.step(1.0 / 120.0) {}
        assert!(x.shown_chain().gain_db(50.0, 48000.0) > 6.0, "drawn as set once the springs have arrived");
        x.set_listen(Listen::Bypass);
        while x.step(1.0 / 120.0) {}
        assert!(x.shown_chain().gain_db(50.0, 48000.0).abs() < 0.05);
        assert!(x.shown_chain().side_gain_db(450.0, 48000.0).abs() < 0.05);
        assert_eq!(x.tone, Tone::owners());
    }

    #[test]
    fn the_footer_says_how_much_to_turn_up() {
        let _l = test_language("tr");
        assert!(m().hints().footer.contains("8 dB"), "{}", m().hints().footer);
        let mut f = m();
        f.tone = Tone::for_speaker(None);
        assert!(!f.hints().footer.contains("dB kısıldı"));
        f.set_listen(Listen::Bypass);
        assert_eq!(f.hints().footer, "Ton kapalı; ses yüksekliği aynı tutuluyor");
    }

    #[test]
    fn too_much_width_is_explained() {
        let _l = test_language("tr");
        let mut x = m();
        assert_eq!(x.hints().width, "Vokal ve lead bölgesine dokunmaz");
        x.nudge(Knob::Width, 2);
        assert_eq!(x.hints().width, "Fazlası ortadaki vokali geri iter");
    }

    #[test]
    fn a_boost_the_speaker_cannot_play_is_said_on_the_bass_card() {
        let _l = test_language("tr");
        let mut x = m();
        x.add_point(20.0, 10.0);
        assert_eq!(x.hints().bass, "Bu hoparlör 43 Hz altını çalamaz; buradaki artış yalnızca ses yüksekliğinden yer");
    }

    #[test]
    fn nothing_is_written_while_the_engine_is_not_ours() {
        let mut x = m();
        x.engine = Engine::NotOurs;
        x.nudge(Knob::Bass, 1);
        assert!(x.text_to_write(0).is_none());
        x.engine = Engine::Ready;
        assert!(x.text_to_write(1).unwrap().contains("Gain 7 dB"), "the change made meanwhile is written once the engine is ours");
    }

    #[test]
    fn changing_anything_makes_it_your_own_tone() {
        let mut x = m();
        x.tone_name = Some("Dolgun ve geniş".into());
        x.set_listen(Listen::Delta);
        assert!(x.tone_name.is_some(), "listening differently is not a change to the tone");
        x.nudge(Knob::Treble, 1);
        assert_eq!(x.tone_name, None);
    }

    #[test]
    fn a_new_speaker_moves_what_was_set_for_the_old_one() {
        let mut x = m();
        x.set_speaker(SpeakerChoice::Custom { f3_hz: 60.0 });
        assert_eq!(x.tone.band_mut(Role::Bass).freq, 90.0, "the untouched bass shelf follows the speaker");
        assert_eq!(x.shown_chain_at_rest().main[0].freq, 40.0, "and so does the protection filter");
        assert_eq!((x.custom_limit_hz, x.speaker.as_ref().map(|s| s.id.as_str())), (Some(60.0), Some("custom")));
        x.move_point(0, 120.0, 6.0);
        x.set_speaker(SpeakerChoice::BuiltIn("jbl-305p-mkii".into()));
        assert_eq!(x.tone.band_mut(Role::Bass).freq, 120.0, "a shelf the user placed stays where it was put");
    }

    #[test]
    fn an_unknown_speaker_has_no_limit_and_no_protection() {
        let mut x = m();
        x.set_speaker(SpeakerChoice::Unknown);
        assert_eq!((x.limit_hz(), x.tone.protection, x.speaker.is_none()), (None, false, true));
        assert!(x.shown_chain_at_rest().main.iter().all(|s| s.kind != Kind::HighPass));
        assert_eq!(x.tone.band_mut(Role::Bass).freq, 80.0);
    }

    #[test]
    fn the_users_own_test_outranks_the_box() {
        let mut x = m();
        assert_eq!((x.limit_hz(), x.box_limit_hz()), (Some(43.0), Some(43.0)));
        x.tested_limit_hz = Some(50.0);
        assert_eq!((x.limit_hz(), x.box_limit_hz()), (Some(50.0), Some(43.0)));
    }

    #[test]
    fn picking_a_tone_keeps_the_speaker_and_takes_the_name() {
        let mut x = m();
        let flat = Tone::for_speaker(None);
        x.apply_tone("Düz", &flat);
        assert_eq!((x.tone_name.as_deref(), x.tone.speaker.as_deref(), x.tone.protection), (Some("Düz"), Some("jbl-305p-mkii"), true));
        assert_eq!(x.knob(Knob::Bass), 0.0);
        assert!(x.write_pending());
        while x.step(1.0 / 120.0) {}
        assert!(x.shown.bass.x.abs() < 0.01, "the curve swings to the new tone");
    }

    #[test]
    fn settings_carry_the_model_and_back() {
        let mut x = m();
        x.marks = vec![Mark::Booms(60.0), Mark::Good(55.0), Mark::Vanishes(110.0)];
        x.tested_limit_hz = Some(50.0);
        let s = x.settings();
        let y = Model::new(&s, Engine::Ready, None);
        assert_eq!((y.tone, y.marks, y.tested_limit_hz, y.speaker.map(|s| s.id)), (x.tone.clone(), x.marks.clone(), Some(50.0), Some("jbl-305p-mkii".into())));
    }

    #[test]
    fn a_first_start_is_flat() {
        let x = Model::new(&Settings::default(), Engine::Missing, None);
        assert_eq!((x.speaker.is_none(), x.preamp_db()), (true, 0.0));
    }
}
