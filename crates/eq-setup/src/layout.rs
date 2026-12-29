//! Where the engine lives: its COM id, its folders and its registry keys. Shared by the engine DLL (which reads them inside
//! audiodg.exe, as LocalService), the installer (which writes them, as administrator) and the app (which reads them).

use std::path::PathBuf;

/// The engine's COM class, registered under HKLM\SOFTWARE\Classes\CLSID and AudioEngine\AudioProcessingObjects.
pub const APO_CLSID: &str = "{5A59A6B4-56F0-480E-B0B0-5E122F973FAE}";
pub const APO_FRIENDLY_NAME: &str = "rustyeq engine";
/// The DLL's file name; it is installed in a folder of its own version under `dll_root()`.
pub const DLL_NAME: &str = "rustyeq_apo.dll";

/// HKLM: one subkey per output device the engine is on (`Devices\{endpoint-guid}`), each with the values below.
pub const REG_ROOT: &str = r"SOFTWARE\rustyeq\Engine";
pub const REG_DEVICES: &str = r"SOFTWARE\rustyeq\Engine\Devices";
/// DWORD: the FxProperties slot the engine took on that device, `SLOT_MFX` or `SLOT_EFX`.
pub const VAL_SLOT: &str = "Slot";
/// REG_SZ: the CLSID that was in that slot before the engine (put back when it is removed), or "" if it was empty.
pub const VAL_ORIGINAL: &str = "Original";
/// REG_SZ: the CLSID the engine runs before its own processing (the device's own effect), or "" for none. It differs from
/// `Original` when Equalizer APO held the slot: then it is the device effect Equalizer APO itself was chaining.
pub const VAL_CHAIN: &str = "Chain";
/// REG_SZ under REG_ROOT: the full path of the DLL that is registered.
pub const VAL_DLL: &str = "Dll";

/// MMDevices endpoint keys: HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{endpoint-guid}\FxProperties
pub const MMDEVICES_RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
/// Effect slots in FxProperties: `"{FX_PREFIX},{slot}"` holds a CLSID (REG_SZ).
pub const FX_PREFIX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d}";
pub const SLOT_LFX: u32 = 1;
pub const SLOT_GFX: u32 = 2;
pub const SLOT_SFX: u32 = 5;
pub const SLOT_MFX: u32 = 6;
pub const SLOT_EFX: u32 = 7;
/// The slots that hold a list of effects (REG_MULTI_SZ, Windows 10 1803 and later): stream, mode, endpoint. Realtek's driver fills
/// these and leaves the single ones above empty.
pub const LIST_SLOTS: [u32; 3] = [13, 14, 15];
/// Processing modes of a slot: `"{MODE_PREFIX},{slot}"` is a REG_MULTI_SZ, normally `DEFAULT_MODE`.
pub const MODE_PREFIX: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b}";
pub const DEFAULT_MODE: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
/// DWORD in FxProperties: 1 switches the device's effects ("audio enhancements") off.
pub const DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
/// HKLM, DWORD 1: audiodg.exe loads effects that are not signed by Microsoft. Equalizer APO sets it too.
pub const AUDIO_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Audio";
pub const DISABLE_PROTECTED_AUDIODG: &str = "DisableProtectedAudioDG";
/// Equalizer APO's own records, read to chain the effect it was chaining.
pub const EAPO_CHILD_APOS: &str = r"SOFTWARE\EqualizerAPO\Child APOs";
pub const EAPO_PRE_MIX_CLSID: &str = "{EACD2258-FCAC-4FF4-B36D-419E924A6D79}";
pub const EAPO_POST_MIX_CLSID: &str = "{EC1CC9CE-FAED-4822-828A-82A81A6F018F}";

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(fallback))
}

/// %ProgramData%\rustyeq\engine: readable by audiodg (LocalService), writable by the user's app (the installer grants it).
/// `RUSTYEQ_ENGINE_DATA_DIR` points it elsewhere, for tests (audiodg never has it set).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("RUSTYEQ_ENGINE_DATA_DIR") {
        return PathBuf::from(dir);
    }
    env_dir("ProgramData", r"C:\ProgramData").join("rustyeq").join("engine")
}

/// The tone the engine plays, in eq-dsp's text format, written by the app (whole file replaced at once).
pub fn tone_file() -> PathBuf {
    data_dir().join("tone.txt")
}

/// One file per device the engine runs on, `{endpoint-guid}.txt`, written by the engine (see eq-apo's status module).
pub fn status_dir() -> PathBuf {
    data_dir().join("status")
}

/// %ProgramFiles%\rustyeq\engine: the DLL, under a folder per version (a loaded DLL cannot be replaced).
pub fn dll_root() -> PathBuf {
    env_dir("ProgramFiles", r"C:\Program Files").join("rustyeq").join("engine")
}

/// `HKLM\{REG_DEVICES}\{endpoint-guid}`.
pub fn device_key(endpoint_guid: &str) -> String {
    format!(r"{REG_DEVICES}\{endpoint_guid}")
}

/// `HKLM\...\Render\{endpoint-guid}\FxProperties`.
pub fn fx_key(endpoint_guid: &str) -> String {
    format!(r"{MMDEVICES_RENDER}\{endpoint_guid}\FxProperties")
}

/// The value name of a slot, `{d04e05a6-...},7`.
pub fn fx_value(slot: u32) -> String {
    format!("{FX_PREFIX},{slot}")
}

/// The value name of a slot's processing modes, `{d3993a3f-...},7`.
pub fn mode_value(slot: u32) -> String {
    format!("{MODE_PREFIX},{slot}")
}
