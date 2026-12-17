//! What the window says about Equalizer APO: whether the tone is heard at all, and if not, why.

use eq_win::devices::{Coverage, Outputs};

use crate::model::Engine;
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
pub fn status(engine: &Engine, outputs: &Outputs, restart: bool) -> Status {
    let name = outputs.default_device().map(|d| d.name.clone()).unwrap_or_default();
    let (level, headline) = match (engine, outputs.coverage()) {
        (Engine::Missing, _) => (Level::Bad, t!("Equalizer APO kurulu değil").to_owned()),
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
        let s = status(&Engine::Ready, &outputs(false), true);
        assert_eq!((s.level, s.headline.as_str()), (Level::Bad, "Ton duyulmuyor: Equalizer APO Analogue 1/2 (Audient iD4) aygıtında kurulu değil"));
        assert_eq!(status(&Engine::NotOurs, &outputs(false), false).level, Level::Bad);
        assert_eq!(status(&Engine::Missing, &outputs(false), false).headline, "Equalizer APO kurulu değil");
    }

    #[test]
    fn a_device_change_waits_for_a_restart_before_anything_is_called_working() {
        let _tr = crate::i18n::test_language("tr");
        assert_eq!(status(&Engine::Ready, &outputs(true), true).level, Level::Warn);
        let fine = status(&Engine::Ready, &outputs(true), false);
        assert_eq!((fine.level, fine.headline.as_str()), (Level::Good, "Çalışıyor: Analogue 1/2 (Audient iD4)"));
    }

    #[test]
    fn the_config_comes_after_the_device() {
        let _tr = crate::i18n::test_language("tr");
        assert_eq!(status(&Engine::NotOurs, &outputs(true), false), Status { level: Level::Warn, headline: "rustyeq henüz devrede değil".into() });
        assert_eq!(status(&Engine::WriteFailed("x".into()), &outputs(true), false).level, Level::Bad);
        let nothing = Outputs::default();
        assert_eq!(status(&Engine::Ready, &nothing, false).headline, "Ses çıkışı bulunamadı");
    }
}
