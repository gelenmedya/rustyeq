//! What the by-ear tests conclude from the user's answers and marks.

use serde::{Deserialize, Serialize};

use crate::filter::Kind;
use crate::tone::Band;

/// The tones of the speaker test, from the easy end down.
pub const LIMIT_STEPS_HZ: [f32; 8] = [100.0, 80.0, 63.0, 50.0, 40.0, 31.5, 25.0, 20.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    /// "Temiz duyuyorum."
    Clean,
    /// "Bozuk ya da tıkırtılı": a cone that cannot play a tone still makes overtones of it.
    Rough,
    /// "Duymuyorum."
    Silent,
}

/// What the user said about one frequency at the listening seat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mark {
    Booms(f32),
    Vanishes(f32),
    Good(f32),
}

/// How low the speaker plays cleanly by the user's ear: the lowest tone answered "clean" with every tone above it clean too.
pub fn limit_from(answers: &[(f32, Answer)]) -> Option<f32> {
    let mut sorted = answers.to_vec();
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));
    sorted.iter().take_while(|(_, a)| *a == Answer::Clean).last().map(|(hz, _)| *hz)
}

const CUT_DB: f32 = -3.0;
const CUT_Q: f32 = 8.0;
/// Used when a frequency close by was marked good, so that the cut does not take it along.
const CUT_Q_NARROW: f32 = 12.0;
const NEIGHBOUR_OCTAVES: f32 = 0.2;

/// The cut the app offers where the room booms. It never offers a boost where the sound vanishes: that cannot be filled.
pub fn cut_for(boom_hz: f32, marks: &[Mark]) -> Band {
    let near_good = marks.iter().any(|m| matches!(m, Mark::Good(g) if (g / boom_hz).log2().abs() < NEIGHBOUR_OCTAVES));
    Band { kind: Kind::Peak, freq: boom_hz, gain_db: CUT_DB, q: if near_good { CUT_Q_NARROW } else { CUT_Q }, role: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_the_lowest_clean_step() {
        use Answer::*;
        assert_eq!(limit_from(&[(100.0, Clean), (80.0, Clean), (63.0, Clean), (50.0, Clean), (40.0, Rough), (31.5, Silent)]), Some(50.0));
    }

    #[test]
    fn a_rough_answer_is_not_a_limit() {
        assert_eq!(limit_from(&[(100.0, Answer::Rough)]), None);
    }

    #[test]
    fn a_clean_answer_under_a_rough_one_does_not_count() {
        use Answer::*;
        assert_eq!(limit_from(&[(100.0, Clean), (80.0, Rough), (63.0, Clean)]), Some(100.0));
    }

    #[test]
    fn the_order_of_the_answers_does_not_matter() {
        use Answer::*;
        assert_eq!(limit_from(&[(63.0, Clean), (100.0, Clean), (50.0, Silent), (80.0, Clean)]), Some(63.0));
        assert_eq!(limit_from(&[]), None);
    }

    #[test]
    fn a_boom_gets_a_cut() {
        let b = cut_for(60.0, &[Mark::Booms(60.0)]);
        assert_eq!((b.kind, b.freq, b.gain_db, b.q, b.role), (Kind::Peak, 60.0, -3.0, 8.0, None));
    }

    #[test]
    fn a_good_neighbour_narrows_the_cut() {
        assert_eq!(cut_for(60.0, &[Mark::Booms(60.0), Mark::Good(55.0)]).q, 12.0);
        assert_eq!(cut_for(60.0, &[Mark::Good(120.0)]).q, 8.0);
    }
}
