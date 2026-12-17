//! The two tests by ear as a sequence of steps, with no sound and no window in them: which tone to play next, what the
//! answers add up to.

use eq_core::hearing::{Answer, LIMIT_STEPS_HZ, Mark, limit_from};
use eq_win::Apo;

use crate::model::Model;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// How low the speakers play cleanly.
    Limit,
    /// Where the room booms and where it swallows the sound, at the listening seat.
    Room,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// A 100 Hz tone to set a comfortable level on, before either test.
    Level,
    /// The speaker test, at this step of `LIMIT_STEPS_HZ`.
    Limit { step: usize },
    Room,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToneRequest {
    Steady(f32),
    Glide { from: f32, to: f32, secs: f32 },
    Silence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkKind {
    Booms,
    Vanishes,
    Good,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The lowest tone heard cleanly, if any was.
    Limit(Option<f32>),
    Room(Vec<Mark>),
}

pub struct Session {
    pub phase: Phase,
    pub which: Which,
    pub answers: Vec<(f32, Answer)>,
    pub marks: Vec<Mark>,
}

pub const LEVEL_HZ: f32 = 100.0;
/// The room test's tone slides across the bass, slowly enough to mark what is heard.
pub const ROOM_GLIDE: ToneRequest = ToneRequest::Glide { from: 30.0, to: 200.0, secs: 40.0 };

impl Session {
    pub fn start(which: Which) -> Session {
        Session { phase: Phase::Level, which, answers: Vec::new(), marks: Vec::new() }
    }

    /// What should be sounding now.
    pub fn tone(&self) -> ToneRequest {
        match self.phase {
            Phase::Level => ToneRequest::Steady(LEVEL_HZ),
            Phase::Limit { step } => ToneRequest::Steady(LIMIT_STEPS_HZ[step]),
            Phase::Room => ROOM_GLIDE,
            Phase::Done => ToneRequest::Silence,
        }
    }

    /// The same tone once more, from its start.
    pub fn repeat(&self) -> ToneRequest {
        self.tone()
    }

    /// The level is set: the test itself begins.
    pub fn level_ok(&mut self) {
        if self.phase == Phase::Level {
            self.phase = if self.which == Which::Limit { Phase::Limit { step: 0 } } else { Phase::Room };
        }
    }

    /// The answer to the speaker test's current tone. Two "I hear nothing" in a row end it: lower tones will not be heard either.
    pub fn answer(&mut self, a: Answer) {
        let Phase::Limit { step } = self.phase else { return };
        let twice_silent = a == Answer::Silent && self.answers.last().is_some_and(|(_, last)| *last == Answer::Silent);
        self.answers.push((LIMIT_STEPS_HZ[step], a));
        self.phase = if twice_silent || step + 1 == LIMIT_STEPS_HZ.len() { Phase::Done } else { Phase::Limit { step: step + 1 } };
    }

    /// What the user says about the frequency sounding now, in the room test.
    pub fn mark(&mut self, hz: f32, kind: MarkKind) {
        if self.phase != Phase::Room || !hz.is_finite() {
            return;
        }
        self.marks.push(match kind {
            MarkKind::Booms => Mark::Booms(hz),
            MarkKind::Vanishes => Mark::Vanishes(hz),
            MarkKind::Good => Mark::Good(hz),
        });
    }

    pub fn end_room(&mut self) {
        if self.phase == Phase::Room {
            self.phase = Phase::Done;
        }
    }

    pub fn finish(self) -> Outcome {
        match self.which {
            Which::Limit => Outcome::Limit(limit_from(&self.answers)),
            Which::Room => Outcome::Room(self.marks),
        }
    }
}

/// At start: a by-ear test that never ended (the app was killed, the machine lost power) left the flat tone in place.
/// Puts the user's tone back. `true` when there was something to undo.
pub fn recover(apo: &Apo, model: &Model) -> bool {
    if !apo.interrupted_test() {
        return false;
    }
    if let Err(e) = apo.end_test(&model.text()) {
        log::warn!("the tone could not be put back after an interrupted test: {e}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Engine;
    use crate::settings::Settings;
    use eq_core::filter::Kind;
    use eq_core::tone::Tone;

    fn model() -> Model {
        let s = Settings { tone: Some(Tone::owners()), speaker: Some("jbl-305p-mkii".into()), ..Settings::default() };
        Model::new(&s, Engine::Ready, Some(48000.0))
    }

    #[test]
    fn both_tests_open_on_the_level_tone() {
        for which in [Which::Limit, Which::Room] {
            let s = Session::start(which);
            assert_eq!((s.phase, s.tone()), (Phase::Level, ToneRequest::Steady(100.0)));
        }
    }

    #[test]
    fn the_speaker_test_steps_down_and_ends_on_two_silences() {
        use Answer::*;
        let mut s = Session::start(Which::Limit);
        s.level_ok();
        let mut asked = Vec::new();
        for a in [Clean, Clean, Clean, Clean, Rough, Silent, Silent] {
            let ToneRequest::Steady(hz) = s.tone() else { panic!("a steady tone at every step") };
            assert_eq!(s.repeat(), ToneRequest::Steady(hz));
            asked.push(hz);
            s.answer(a);
        }
        assert_eq!(asked, [100.0, 80.0, 63.0, 50.0, 40.0, 31.5, 25.0]);
        assert_eq!((s.phase, s.tone()), (Phase::Done, ToneRequest::Silence));
        assert_eq!(s.finish(), Outcome::Limit(Some(50.0)));
    }

    #[test]
    fn the_speaker_test_ends_after_its_last_tone() {
        let mut s = Session::start(Which::Limit);
        s.level_ok();
        for _ in 0..LIMIT_STEPS_HZ.len() {
            s.answer(Answer::Clean);
        }
        assert_eq!(s.phase, Phase::Done);
        s.answer(Answer::Clean); // a press that arrives late changes nothing
        assert_eq!(s.finish(), Outcome::Limit(Some(20.0)));
    }

    #[test]
    fn the_room_test_glides_and_collects_marks() {
        let mut s = Session::start(Which::Room);
        s.mark(60.0, MarkKind::Booms); // not yet: the level tone is still playing
        s.level_ok();
        assert_eq!(s.tone(), ToneRequest::Glide { from: 30.0, to: 200.0, secs: 40.0 });
        s.mark(60.0, MarkKind::Booms);
        s.mark(55.0, MarkKind::Good);
        s.mark(110.0, MarkKind::Vanishes);
        s.end_room();
        assert_eq!(s.phase, Phase::Done);
        assert_eq!(s.finish(), Outcome::Room(vec![Mark::Booms(60.0), Mark::Good(55.0), Mark::Vanishes(110.0)]));
    }

    #[test]
    fn a_boom_becomes_one_offered_cut_and_a_vanishing_becomes_none() {
        let mut m = model();
        let n = m.tone.bands.len();
        let cuts = m.apply_outcome(Outcome::Room(vec![Mark::Booms(60.0), Mark::Good(55.0), Mark::Vanishes(110.0)]));
        assert_eq!(cuts.len(), 1);
        assert_eq!((cuts[0].kind, cuts[0].freq, cuts[0].gain_db, cuts[0].q, cuts[0].role), (Kind::Peak, 60.0, -3.0, 12.0, None));
        assert_eq!(m.tone.bands.len(), n, "offered, not yet taken");
        assert_eq!(m.marks.len(), 3);
        m.accept_cut(cuts[0].clone());
        assert_eq!(m.tone.bands.len(), n + 1);
        assert!(m.tone.bands.iter().all(|b| (b.freq - 110.0).abs() > 20.0), "nothing is put where the sound vanishes");
        assert!(m.write_pending());
    }

    #[test]
    fn the_tested_limit_is_kept_and_a_silent_test_changes_nothing() {
        let mut m = model();
        assert!(m.apply_outcome(Outcome::Limit(Some(50.0))).is_empty());
        assert_eq!(m.limit_hz(), Some(50.0));
        m.apply_outcome(Outcome::Limit(None));
        assert_eq!(m.limit_hz(), Some(50.0));
    }

    #[test]
    fn a_tested_limit_stands_in_for_an_unknown_speaker() {
        let mut m = Model::new(&Settings::default(), Engine::Ready, None);
        m.apply_outcome(Outcome::Limit(Some(63.0)));
        assert_eq!((m.speaker.as_ref().map(|s| s.f3_hz), m.tone.protection), (Some(63.0), true));
    }

    const FLAT: &str = "# t\r\nPreamp: 0 dB\r\n";

    #[test]
    fn a_test_cut_short_by_a_crash_is_undone_at_the_next_start() {
        let d = tempfile::tempdir().unwrap();
        let m = model();
        Apo::at(d.path().into(), d.path().into()).begin_test(FLAT).unwrap();
        // the app died here; this is it starting again
        let apo = Apo::at(d.path().into(), d.path().into());
        assert!(recover(&apo, &m));
        assert_eq!(std::fs::read_to_string(d.path().join("rustyeq.txt")).unwrap(), m.text());
        assert!(!apo.interrupted_test());
        assert!(!recover(&apo, &m), "nothing to undo the second time");
    }
}
