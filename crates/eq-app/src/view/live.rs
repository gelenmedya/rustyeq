//! The sound that is playing, heard through Windows' loopback and turned into the levels the stage draws behind the
//! curve: what went in, what comes out, and a little of what came before.

use std::collections::VecDeque;
use std::time::Instant;

use eq_core::spectrum::{Analyzer, FLOOR_DB};
use eq_win::Loopback;

use crate::model::{Listen, Model};

/// How many bands the sound is shown in.
const BANDS: usize = 64;
/// How many looks back are kept, one every `KEEP_S`: a little over a second.
const HISTORY: usize = 12;
const KEEP_S: f32 = 0.1;
/// The sound is looked at no more often than this: every refresh of a 60 Hz display, every second of a 144 Hz one,
/// every fourth of a 240 Hz one.
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(13);
/// Below this in every band there is nothing to show.
const QUIET_DB: f32 = -84.0;

/// The levels of the sound before the tone, from the levels heard after it: the tone's gain at each band and its preamp
/// taken back out. A band at the floor stays there.
fn before_the_tone(heard: &[f32], centres: &[f32], applied: Option<&eq_core::chain::Response>, preamp_db: f32) -> Vec<f32> {
    heard
        .iter()
        .zip(centres)
        .map(|(level, hz)| if *level <= FLOOR_DB { FLOOR_DB } else { level - preamp_db - applied.map_or(0.0, |r| (r.gain_db(*hz as f64) + r.pre_gain_db(*hz as f64)) as f32) })
        .collect()
}

/// Puts the look of this moment in front and, every `KEEP_S`, keeps a copy of it behind. Returns the phase: how far
/// the kept looks are on their way one step back. A copy starts where the front is and slides back from there, so
/// the kept looks move evenly whatever the rate of looking.
fn keep(rows: &mut VecDeque<Vec<f32>>, since_keep: &mut f32, row: Vec<f32>, dt: f32) -> f32 {
    if rows.is_empty() {
        rows.push_front(row);
    } else {
        rows[0] = row;
    }
    *since_keep += dt.max(0.0);
    if *since_keep >= KEEP_S {
        *since_keep = (*since_keep - KEEP_S).min(KEEP_S * 0.99);
        rows.insert(1, rows[0].clone());
        rows.truncate(HISTORY + 1);
    }
    *since_keep / KEEP_S
}

pub(crate) struct LiveSound {
    listen: Loopback,
    analyzer: Analyzer,
    /// The look of this moment first, then the kept ones, newest first. Levels are of the sound before the tone when
    /// `has_input`, else of what comes out.
    pub rows: VecDeque<Vec<f32>>,
    /// How far the kept looks are on their way one step back, 0 to 1: time since the last keep over `KEEP_S`.
    pub phase: f32,
    since_keep: f32,
    pub has_input: bool,
    /// Counts looks; the stage redraws when it changes.
    pub tick: u32,
    last: Instant,
    pub audible: bool,
}

impl LiveSound {
    /// Starts listening to the default output. `None` when Windows will not allow it; the window then shows no sound.
    pub fn start() -> Option<LiveSound> {
        let listen = Loopback::start().map_err(|e| log::warn!("the playing sound cannot be shown: {e}")).ok()?;
        let analyzer = Analyzer::new(listen.rate().max(8000) as f32, BANDS);
        Some(LiveSound { listen, analyzer, rows: VecDeque::new(), phase: 0.0, since_keep: 0.0, has_input: true, tick: 0, last: Instant::now(), audible: false })
    }

    /// Stops and starts the listening itself; what was heard before a stop is not shown after it.
    pub fn set_listening(&self, on: bool) {
        self.listen.set_listening(on);
    }

    /// Whether enough time has passed for another look.
    pub fn due(&self) -> bool {
        self.last.elapsed() >= LOOK_EVERY
    }

    pub fn centres(&self) -> &[f32] {
        self.analyzer.centres()
    }

    /// One more look at the sound. On this machine loopback hears the sound after Equalizer APO (measured: a tone played
    /// at 0.100 is heard at 0.0417 with a -7.6 dB preamp), so what went in is what is heard with the tone's gain and
    /// preamp taken back out. `flat` says the engine holds a flat tone (a by-ear test is running).
    pub fn look(&mut self, model: &Model, flat: bool) {
        let now = Instant::now();
        // after a pause (the window was behind others) the history does not leap
        let dt = (now - self.last).as_secs_f32().min(0.25);
        self.last = now;
        let heard = self.analyzer.feed(&self.listen.latest(Analyzer::SIZE), dt).to_vec();
        self.audible = heard.iter().any(|l| *l > QUIET_DB);
        let rate = self.analyzer.rate() as f64;
        let (applied, preamp) = match (flat, model.listen) {
            (true, _) => (None, 0.0),
            (_, Listen::Tone) => (Some(model.shown_chain_at_rest().response(rate)), model.preamp_db()),
            (_, Listen::Bypass | Listen::Delta) => (None, model.preamp_db()),
        };
        // with the engine flat for a test, or playing only the difference, there is no "before and after" to draw
        self.has_input = !flat && model.listen != Listen::Delta;
        let row = before_the_tone(&heard, self.analyzer.centres(), applied.as_ref(), preamp);
        self.tick = self.tick.wrapping_add(1);
        self.phase = keep(&mut self.rows, &mut self.since_keep, row, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eq_core::speaker::builtin;
    use eq_core::tone::Tone;

    #[test]
    fn what_went_in_is_what_is_heard_with_the_tone_taken_back_out() {
        let sp = builtin().remove(0);
        let chain = Tone::owners().chain(Some(&sp));
        let (response, preamp) = (chain.response(48000.0), chain.preamp_db(Some(48000.0)) as f32);
        let centres = [55.0, 1000.0, 5000.0];
        let went_in = before_the_tone(&[-20.0, -30.0, FLOOR_DB], &centres, Some(&response), preamp);
        let bass_gain = response.gain_db(55.0) as f32;
        assert!((went_in[0] - (-20.0 - preamp - bass_gain)).abs() < 1e-4);
        assert!((went_in[1] - (-30.0 - preamp)).abs() < 0.05, "at 1 kHz the tone does nothing, only the preamp is undone");
        assert_eq!(went_in[2], FLOOR_DB, "silence stays silence");
        assert_eq!(before_the_tone(&[-20.0], &[55.0], None, 0.0), [-20.0], "a flat engine changes nothing");
    }

    #[test]
    fn kept_looks_slide_back_evenly_whatever_the_rate_of_looking() {
        for rate in [60.0f32, 20.0, 144.0 / 3.0] {
            let (mut rows, mut since) = (VecDeque::new(), 0.0f32);
            let (mut watched, mut was_at): (Option<f32>, Option<f32>) = (None, None);
            for i in 0..(rate as usize) {
                let phase = keep(&mut rows, &mut since, vec![i as f32], 1.0 / rate);
                assert!((0.0..1.0).contains(&phase), "phase {phase}");
                assert_eq!(rows[0], [i as f32], "the look of this moment is in front");
                if watched.is_none() && rows.len() > 1 {
                    watched = Some(rows[1][0]);
                }
                // a kept look's place is its index less one, plus the phase: it must move back by the same step every time
                if let Some(at) = watched.and_then(|w| rows.iter().skip(1).position(|r| r[0] == w)) {
                    let place = at as f32 + phase;
                    if let Some(before) = was_at {
                        assert!(((place - before) - 1.0 / rate / KEEP_S).abs() < 0.02, "at {rate}/s a kept look moved {} of a step", place - before);
                    }
                    was_at = Some(place);
                }
            }
            assert!((9..=10).contains(&(rows.len() - 1)), "one look is kept every tenth of a second at {rate}/s: {}", rows.len() - 1);
        }
        let (mut rows, mut since) = (VecDeque::new(), 0.0f32);
        for i in 0..600 {
            keep(&mut rows, &mut since, vec![i as f32], 1.0 / 60.0);
        }
        assert_eq!(rows.len(), HISTORY + 1, "no more than the history is held");
    }
}
