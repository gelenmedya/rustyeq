//! rustyeq's own engine (docs/ENGINE.md) from the app's side: writing the tone it plays, reading what it says it is doing,
//! and putting it on a device or taking it off, which runs this same program again as administrator
//! (`rustyeq.exe --engine install|uninstall {endpoint-guid}`).

use std::io;
use std::path::PathBuf;

use eq_dsp::Program;
use eq_setup::layout;
use eq_setup::status_file::{State, ToneState};
use eq_setup::{DeviceStatus, EngineStatus};

/// The engine's DLL ships next to rustyeq.exe; the installer copies it to Program Files.
pub fn dll_beside_exe() -> Option<PathBuf> {
    let dll = std::env::current_exe().ok()?.parent()?.join(layout::DLL_NAME);
    dll.exists().then_some(dll)
}

/// Writes the tone the engine plays: to a temporary name, then renamed over the old one, so the engine never reads half
/// a file. Only when the engine is installed (its folder exists): the app does not create the folder, the installer does,
/// with the rights audiodg needs.
pub fn write_program(p: &Program) -> io::Result<bool> {
    let dir = layout::data_dir();
    if !dir.is_dir() {
        return Ok(false);
    }
    let tmp = dir.join("tone.txt.tmp");
    std::fs::write(&tmp, p.to_text())?;
    std::fs::rename(&tmp, layout::tone_file())?;
    Ok(true)
}

/// What the engine looks like on this PC. Reads the registry and a few small files; no rights needed.
pub fn status() -> EngineStatus {
    eq_setup::status()
}

/// The engine is put on at least one device: then the app writes its tone.
pub fn in_use(s: &EngineStatus) -> bool {
    s.registered && !s.devices.is_empty()
}

/// The engine's record for an output device (`id` is the endpoint id, `{0.0.0.00000000}.{guid}`).
pub fn on_device<'a>(s: &'a EngineStatus, id: &str) -> Option<&'a DeviceStatus> {
    let guid = eq_win::devices::guid_of(id);
    s.devices.iter().find(|d| d.endpoint_guid.eq_ignore_ascii_case(&guid))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// The engine is in the device's slot, running, and plays the tone file.
    Yes { rate: u32, channels: u32 },
    /// It is in the slot but nothing has played through it since Windows' audio started (or no sound yet).
    Waiting,
    /// As `Waiting`, and Windows has the device's effects switched off: it cannot start.
    EffectsOff,
    /// As `Waiting`, on a device whose driver keeps a list of its own effects (Realtek with Waves: rustyeq issue 2). The engine
    /// was seen to stay silent there; that Windows takes the list and passes the single slot over is the likely reason, not a proven one.
    DriverList,
    /// It is in the slot but says the tone file could not be read.
    BadTone(String),
    /// Installed for the device, but the slot holds something else now (Equalizer APO's configurator, a driver update).
    Displaced,
    /// Audiodg is still protected: unsigned effects are not loaded.
    Protected,
    NotInstalled,
}

pub fn heard(s: &EngineStatus, id: &str) -> Heard {
    let Some(d) = on_device(s, id) else { return Heard::NotInstalled };
    if !d.active {
        return Heard::Displaced;
    }
    if !s.protected_audiodg_disabled {
        return Heard::Protected;
    }
    match &d.engine {
        Ok(f) if f.state == State::Running => match &f.tone {
            ToneState::Error(line) => Heard::BadTone(line.clone()),
            _ => Heard::Yes { rate: f.rate, channels: f.channels },
        },
        _ if d.effects_off => Heard::EffectsOff,
        _ if d.driver_list => Heard::DriverList,
        _ => Heard::Waiting,
    }
}

/// Puts the engine on a device or takes it off, as administrator (Windows asks). Ok when it went through.
pub fn run_setup(install: bool, endpoint_id: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let verb = if install { "install" } else { "uninstall" };
    let params = format!("--engine {verb} {}", eq_win::devices::guid_of(endpoint_id));
    match eq_win::devices::run_elevated(&exe, &params)? {
        0 => Ok(()),
        code => Err(last_setup_error().unwrap_or_else(|| format!("exit code {code}"))),
    }
}

fn setup_log() -> PathBuf {
    layout::data_dir().join("setup.log")
}

fn last_setup_error() -> Option<String> {
    let text = std::fs::read_to_string(setup_log()).ok()?;
    text.lines().last().map(str::to_owned)
}

/// `rustyeq.exe --engine install {guid} [--sfx|--mfx] [--no-restart]` and `--engine uninstall {guid} [--no-restart]`, run as
/// administrator. Exit code 0 when it went through; what went wrong is also the last line of `setup.log` in the engine's
/// folder, for the window to show.
pub fn cli(args: &[String]) -> i32 {
    let result = run_cli(args);
    let line = match &result {
        Ok(msg) => msg.clone(),
        Err(e) => format!("error: {e}"),
    };
    if layout::data_dir().is_dir() {
        let _ = std::fs::write(setup_log(), format!("{line}\r\n"));
    }
    eprintln!("{line}");
    if result.is_ok() { 0 } else { 1 }
}

fn run_cli(args: &[String]) -> Result<String, String> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let (Some(verb), Some(guid)) = (pos.first(), pos.get(1)) else {
        return Err("usage: rustyeq --engine install|uninstall {endpoint-guid} [--sfx|--mfx] [--no-restart]".into());
    };
    if !eq_setup::is_elevated() {
        return Err("needs administrator rights".into());
    }
    let restart = !flag("--no-restart");
    match verb.as_str() {
        "install" => {
            let dll = dll_beside_exe().ok_or_else(|| format!("{} is not next to rustyeq.exe", layout::DLL_NAME))?;
            let mut opts = eq_setup::InstallOptions::new(guid.as_str(), dll);
            opts.restart_audio = restart;
            opts.version = env!("CARGO_PKG_VERSION").into();
            if flag("--mfx") {
                opts.slot = layout::SLOT_MFX;
            }
            if flag("--sfx") {
                opts.slot = layout::SLOT_SFX;
            }
            let r = eq_setup::install(&opts).map_err(|e| e.to_string())?;
            Ok(format!("installed on {guid} in slot {}, chaining {}", r.slot, if r.chain.is_empty() { "nothing" } else { &r.chain }))
        }
        "uninstall" => {
            eq_setup::uninstall(guid, restart).map_err(|e| e.to_string())?;
            Ok(format!("removed from {guid}"))
        }
        other => Err(format!("unknown: {other}")),
    }
}
