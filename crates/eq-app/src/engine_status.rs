//! What the window says about Equalizer APO: whether the tone is heard at all, and if not, why.

use eq_win::devices::{Coverage, Outputs};

use crate::model::Engine;
use crate::own_engine::Heard;
use crate::t;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    /// The tone is heard.
    Good,
    /// It will be, once the person does one thing.
    Warn,
    /// It is not heard.
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub level: Level,
    pub headline: String,
}

/// The one sentence that matters most, first match wins: no engine, no device to play through, the device has no
/// Equalizer APO, a device change waits for a restart, the config cannot be written, the config is someone else's.
///
/// rustyeq's own engine comes first: when it is on the device that plays, it is what is heard (`own` is its state there).
pub fn status(engine: &Engine, outputs: &Outputs, restart: bool, own: &Heard, own_in_use: bool, apo_plays: bool, use_apo: bool) -> Status {
    let name = outputs.default_device().map(|d| d.name.clone()).unwrap_or_default();
    let own_line = match own {
        Heard::Yes { .. } if apo_plays => Some((Level::Good, t!("Çalışıyor, Equalizer APO ile: {N}").replace("{N}", &name))),
        Heard::Yes { .. } => Some((Level::Good, t!("Çalışıyor, rustyeq motoruyla: {N}").replace("{N}", &name))),
        Heard::Waiting => Some((Level::Warn, t!("rustyeq motoru kurulu; bir ses çalınca başlar").to_owned())),
        Heard::EffectsOff => Some((Level::Bad, t!("Windows'ta bu çıkışın ses geliştirmeleri kapalı: rustyeq motoru başlayamaz").to_owned())),
        Heard::DriverList => Some((Level::Warn, t!("rustyeq motoru kurulu ama başlamadı: bu çıkışın sürücüsü kendi efektlerini kullanıyor").to_owned())),
        Heard::BadTone(_) => Some((Level::Bad, t!("rustyeq motoru tonu okuyamadı").to_owned())),
        Heard::Displaced => Some((Level::Bad, t!("rustyeq motorunun yerini başka bir efekt aldı: yeniden kur").to_owned())),
        Heard::Protected => Some((Level::Bad, t!("Windows rustyeq motorunu yüklemiyor: korumalı ses açık").to_owned())),
        Heard::NotInstalled => None,
    };
    if let Some((level, headline)) = own_line {
        return Status { level, headline };
    }
    // Equalizer APO not used: only the own engine counts
    if !use_apo {
        let (level, headline) = match outputs.coverage() {
            eq_win::devices::Coverage::NoDefault => (Level::Warn, t!("Ses çıkışı bulunamadı").to_owned()),
            _ if own_in_use => (Level::Bad, t!("Ton duyulmuyor: rustyeq motoru {N} aygıtında kurulu değil").replace("{N}", &name)),
            _ => (Level::Bad, t!("Ses motoru kurulu değil").to_owned()),
        };
        return Status { level, headline };
    }
    let (level, headline) = match (engine, outputs.coverage()) {
        (Engine::Missing, _) if own_in_use => (Level::Bad, t!("Ton duyulmuyor: rustyeq motoru {N} aygıtında kurulu değil").replace("{N}", &name)),
        (Engine::Missing, _) => (Level::Bad, t!("Ses motoru kurulu değil").to_owned()),
        (_, Coverage::NoDefault) => (Level::Warn, t!("Ses çıkışı bulunamadı").to_owned()),
        (_, Coverage::NotCovered) => (Level::Bad, t!("Ton duyulmuyor: Equalizer APO {N} aygıtında kurulu değil").replace("{N}", &name)),
        _ if restart => (Level::Warn, t!("Bilgisayarı yeniden başlat: aygıt değişikliği ondan sonra geçerli olur").to_owned()),
        (Engine::WriteFailed(_), _) => (Level::Bad, t!("Ayar klasörüne yazılamadı").to_owned()),
        (Engine::NotOurs, _) => (Level::Warn, t!("rustyeq henüz devrede değil").to_owned()),
        (Engine::Ready, _) => (Level::Good, t!("Çalışıyor: {N}").replace("{N}", &name)),
    };
    Status { level, headline }
}

#[cfg(test)]
mod tests {
    use eq_win::devices::OutputDevice;

    use super::*;

    fn outputs(apo_on_default: bool) -> Outputs {
        let d = |id: &str, name: &str, present, apo| OutputDevice { id: id.into(), name: name.into(), present, apo };
        Outputs { devices: vec![d("{a}", "Analogue 1/2 (Audient iD4)", true, apo_on_default), d("{b}", "Analogue 1/2 (Audient iD4)", false, true)], default_id: Some("{a}".into()) }
    }

    #[test]
    fn the_tone_not_being_heard_outranks_everything_but_a_missing_engine() {
        let _tr = crate::i18n::test_language("tr");
        let s = status(&Engine::Ready, &outputs(false), true, &Heard::NotInstalled, false, false, true);
        assert_eq!((s.level, s.headline.as_str()), (Level::Bad, "Ton duyulmuyor: Equalizer APO Analogue 1/2 (Audient iD4) aygıtında kurulu değil"));
        assert_eq!(status(&Engine::NotOurs, &outputs(false), false, &Heard::NotInstalled, false, false, true).level, Level::Bad);
        assert_eq!(status(&Engine::Missing, &outputs(false), false, &Heard::NotInstalled, false, false, true).headline, "Ses motoru kurulu değil");
    }

    #[test]
    fn a_device_change_waits_for_a_restart_before_anything_is_called_working() {
        let _tr = crate::i18n::test_language("tr");
        assert_eq!(status(&Engine::Ready, &outputs(true), true, &Heard::NotInstalled, false, false, true).level, Level::Warn);
        let fine = status(&Engine::Ready, &outputs(true), false, &Heard::NotInstalled, false, false, true);
        assert_eq!((fine.level, fine.headline.as_str()), (Level::Good, "Çalışıyor: Analogue 1/2 (Audient iD4)"));
    }

    #[test]
    fn the_own_engine_on_the_playing_device_is_what_is_heard() {
        let _tr = crate::i18n::test_language("tr");
        let yes = Heard::Yes { rate: 48000, channels: 2 };
        // Equalizer APO missing and not on the device: neither matters when the own engine plays
        let s = status(&Engine::Missing, &outputs(false), false, &yes, true, false, true);
        assert_eq!((s.level, s.headline.as_str()), (Level::Good, "Çalışıyor, rustyeq motoruyla: Analogue 1/2 (Audient iD4)"));
        assert_eq!(status(&Engine::Ready, &outputs(true), false, &Heard::Displaced, true, false, true).level, Level::Bad);
        let elsewhere = status(&Engine::Missing, &outputs(false), false, &Heard::NotInstalled, true, false, true);
        assert_eq!(elsewhere.headline, "Ton duyulmuyor: rustyeq motoru Analogue 1/2 (Audient iD4) aygıtında kurulu değil");
    }

    #[test]
    fn without_equalizer_apo_in_use_only_the_own_engine_counts() {
        let _tr = crate::i18n::test_language("tr");
        let s = status(&Engine::Ready, &outputs(true), false, &Heard::NotInstalled, false, false, false);
        assert_eq!((s.level, s.headline.as_str()), (Level::Bad, "Ses motoru kurulu değil"), "Equalizer APO on the device does not count");
        let yes = Heard::Yes { rate: 48000, channels: 2 };
        assert_eq!(status(&Engine::Missing, &outputs(false), false, &yes, true, false, false).level, Level::Good);
    }

    #[test]
    fn the_config_comes_after_the_device() {
        let _tr = crate::i18n::test_language("tr");
        assert_eq!(status(&Engine::NotOurs, &outputs(true), false, &Heard::NotInstalled, false, false, true), Status { level: Level::Warn, headline: "rustyeq henüz devrede değil".into() });
        assert_eq!(status(&Engine::WriteFailed("x".into()), &outputs(true), false, &Heard::NotInstalled, false, false, true).level, Level::Bad);
        let nothing = Outputs::default();
        assert_eq!(status(&Engine::Ready, &nothing, false, &Heard::NotInstalled, false, false, true).headline, "Ses çıkışı bulunamadı");
    }
}
