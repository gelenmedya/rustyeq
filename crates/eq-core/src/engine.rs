//! The tone for rustyeq's own engine (docs/ENGINE.md): the same filters `config` writes for Equalizer APO, as an
//! `eq_dsp::Program`. The two must sound the same, so they are built from one `Chain` and one preamp.

use eq_dsp::{Design, Program};

use crate::chain::{Chain, Stage};
use crate::config::Mode;
use crate::filter::Kind;
use crate::speaker::Speaker;
use crate::tone::{Band, Tone};

fn kind(k: Kind) -> eq_dsp::Kind {
    match k {
        Kind::Peak => eq_dsp::Kind::Peak,
        Kind::LowShelf => eq_dsp::Kind::LowShelf,
        Kind::HighShelf => eq_dsp::Kind::HighShelf,
        Kind::HighPass => eq_dsp::Kind::HighPass,
        Kind::LowPass => eq_dsp::Kind::LowPass,
    }
}

fn stages(l: &[Stage]) -> Vec<eq_dsp::Stage> {
    l.iter().map(|s| eq_dsp::Stage { kind: kind(s.kind), freq: s.freq, gain_db: if s.kind.is_pass() { 0.0 } else { s.gain_db }, q: s.q }).collect()
}

/// The program for a tone over a correction for the output device, listened to in `mode`. `Cookbook` filters, so that the
/// sound is the curve the window draws (eq-core's response uses the same formulas).
pub fn program(tone: &Tone, sp: Option<&Speaker>, correction: &[Band], mode: Mode, device_rate: Option<f64>) -> Program {
    program_with(tone, sp, correction, mode, device_rate, Design::Cookbook)
}

/// The same, with the filter design chosen (`Matched` keeps peaks and shelves near Nyquist the analog shape).
pub fn program_with(tone: &Tone, sp: Option<&Speaker>, correction: &[Band], mode: Mode, device_rate: Option<f64>, design: Design) -> Program {
    let chain: Chain = tone.chain_with(sp, correction);
    let (mode, preamp_db) = match mode {
        Mode::Flat => (eq_dsp::Mode::Flat, 0.0),
        Mode::Normal => (eq_dsp::Mode::Normal, chain.preamp_db(device_rate).min(0.0)),
        Mode::Bypass => (eq_dsp::Mode::Bypass, chain.preamp_db(device_rate).min(0.0)),
        Mode::Delta => (eq_dsp::Mode::Delta, chain.preamp_db(device_rate).min(0.0)),
    };
    let runs = matches!(mode, eq_dsp::Mode::Normal | eq_dsp::Mode::Delta);
    let take = |l: &[Stage]| if runs { stages(l) } else { Vec::new() };
    Program { mode, preamp_db, design, pre: take(&chain.pre), main: take(&chain.main), side: take(&chain.side) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker::builtin;

    #[test]
    fn the_engine_gets_the_filters_and_preamp_equalizer_apo_gets() {
        let sp = builtin().remove(0);
        let tone = Tone::owners();
        let p = program(&tone, Some(&sp), &[], Mode::Normal, Some(48000.0));
        let chain = tone.chain(Some(&sp));
        assert_eq!(p.preamp_db, chain.preamp_db(Some(48000.0)));
        assert_eq!((p.pre.len(), p.main.len(), p.side.len()), (chain.pre.len(), chain.main.len(), chain.side.len()));
        assert_eq!(p.main[0].kind, eq_dsp::Kind::HighPass);
        // the same text the engine will read back
        assert_eq!(Program::parse(&p.to_text()).unwrap(), p);
    }

    #[test]
    fn the_engine_hears_what_the_window_draws() {
        let sp = builtin().remove(0);
        let tone = Tone::owners();
        let p = program(&tone, Some(&sp), &[], Mode::Normal, Some(48000.0));
        let chain = tone.chain(Some(&sp));
        for f in [30.0, 60.0, 200.0, 1000.0, 7000.0, 15000.0] {
            let engine: f64 = p.pre.iter().chain(&p.main).map(|s| eq_dsp::Coeffs::design(s, 48000.0, Design::Cookbook).gain_db(f, 48000.0)).sum();
            assert!((engine - chain.gain_db(f, 48000.0)).abs() < 1e-6, "{f} Hz: engine {engine}, drawn {}", chain.gain_db(f, 48000.0));
        }
    }

    #[test]
    fn listening_modes_carry_what_they_need() {
        let tone = Tone::owners();
        assert_eq!(program(&tone, None, &[], Mode::Flat, None), Program::flat());
        let bypass = program(&tone, None, &[], Mode::Bypass, None);
        assert!(bypass.main.is_empty() && bypass.preamp_db < 0.0, "the tone's loudness without the tone");
        assert!(!program(&tone, None, &[], Mode::Delta, None).main.is_empty());
    }
}
