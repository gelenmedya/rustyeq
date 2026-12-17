//! What is known about a loudspeaker: how low it plays, and where a published measurement says to be careful.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caution {
    pub from_hz: f32,
    pub to_hz: f32,
    pub note: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speaker {
    pub id: String,
    pub name: String,
    /// Where the response is 3 dB down.
    pub f3_hz: f32,
    /// Where it is 10 dB down, when the maker publishes it.
    pub f10_hz: Option<f32>,
    pub source: String,
    pub cautions: Vec<Caution>,
}

fn nearest_5(hz: f32) -> f32 {
    (hz / 5.0).round() * 5.0
}

impl Speaker {
    /// Where the Bas knob's shelf sits for this speaker: far enough above the limit that the boost lands on what it plays well.
    pub fn bass_centre_hz(&self) -> f32 {
        nearest_5(1.5 * self.f3_hz)
    }

    /// The corner of the high-pass that keeps the cone from working on what it cannot play.
    pub fn protection_hz(&self) -> f32 {
        nearest_5(0.7 * self.f3_hz)
    }

    /// Below this the speaker gives nothing useful: the -10 dB point when known, else the -3 dB point.
    pub fn limit_hz(&self) -> f32 {
        self.f10_hz.unwrap_or(self.f3_hz)
    }

    /// A speaker known only by a limit the user typed in or found by ear.
    pub fn custom(f3_hz: f32) -> Speaker {
        Speaker { id: "custom".into(), name: String::new(), f3_hz, f10_hz: None, source: String::new(), cautions: Vec::new() }
    }
}

/// Models whose limits their makers publish. Add one only with the published -3 dB figure and where it is published.
pub fn builtin() -> Vec<Speaker> {
    vec![Speaker {
        id: "jbl-305p-mkii".into(),
        name: "JBL 305P MkII".into(),
        f3_hz: 49.0,
        f10_hz: Some(43.0),
        source: "https://jblpro.com/en/products/305p-mkii".into(),
        cautions: vec![Caution {
            from_hz: 100.0,
            to_hz: 150.0,
            note: "Bu hoparlörde 100–150 Hz arası rezonanslı; buradaki artış bası bulandırabilir".into(),
            source: "https://www.erinsaudiocorner.com/loudspeakers/jbl_305pmk2/".into(),
        }],
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_305p_is_built_in() {
        let s = builtin().into_iter().find(|s| s.id == "jbl-305p-mkii").unwrap();
        assert_eq!((s.f3_hz, s.f10_hz), (49.0, Some(43.0)));
        assert_eq!((s.bass_centre_hz(), s.protection_hz()), (75.0, 35.0));
        assert!(s.cautions.iter().any(|c| c.from_hz == 100.0 && c.to_hz == 150.0));
        assert!(!s.source.is_empty());
    }
}
