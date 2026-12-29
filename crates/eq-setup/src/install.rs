//! Installing the engine on an output device, and taking it off (docs/ENGINE.md, "Installing"). All the choices are made
//! here against the `System` trait; `install`, `uninstall` and `status` run them on the real machine.

use std::path::{Path, PathBuf};

use crate::layout;
use crate::status_file::{self, StatusFile};
use crate::system::{RegValue, SetupError, System, get_dword, get_str, set_dword, set_str};
use crate::win::{WinSystem, is_elevated};

/// COM class records, HKLM\SOFTWARE\Classes.
const CLSID_KEY: &str = r"SOFTWARE\Classes\CLSID";
const APO_KEY: &str = r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects";
/// `IAudioProcessingObject`, the one interface the engine lists in its registration.
const IID_APO: &str = "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}";
/// INPLACE | SAMPLESPERFRAME_MUST_MATCH | FRAMESPERSECOND_MUST_MATCH | BITSPERSAMPLE_MUST_MATCH.
const APO_FLAGS: u32 = 1 | 2 | 4 | 8;
/// What Equalizer APO writes where a slot of its child record had nothing.
const EAPO_NO_VALUE: &str = "!VALUE";

#[derive(Clone, Debug)]
pub struct InstallOptions {
    /// `{...}`, the endpoint id Windows gives the output device (the key under MMDevices\Audio\Render).
    pub endpoint_guid: String,
    /// `SLOT_EFX` (default) or `SLOT_MFX`.
    pub slot: u32,
    /// The built `rustyeq_apo.dll`, copied to `layout::dll_root()\<version>`.
    pub dll_source: PathBuf,
    /// Restart Audiosrv so the engine is loaded now (the sound drops out for a moment).
    pub restart_audio: bool,
    /// Names the folder the DLL goes to; this crate's own version unless the caller knows the DLL's.
    pub version: String,
}

impl InstallOptions {
    pub fn new(endpoint_guid: impl Into<String>, dll_source: impl Into<PathBuf>) -> Self {
        Self {
            endpoint_guid: endpoint_guid.into(),
            slot: layout::SLOT_EFX,
            dll_source: dll_source.into(),
            restart_audio: true,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallReport {
    pub slot: u32,
    /// What was in the slot before (what `uninstall` puts back), "" for nothing.
    pub original: String,
    /// What the engine runs first.
    pub chain: String,
    pub dll: PathBuf,
    /// Ownership of the device's FxProperties had to be taken.
    pub took_ownership: bool,
    /// Old version folders deleted, and those still kept because a process holds the DLL.
    pub removed_versions: Vec<String>,
    pub kept_versions: Vec<String>,
    pub restarted_audio: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceStatus {
    pub endpoint_guid: String,
    pub slot: Option<u32>,
    pub original: String,
    pub chain: String,
    /// The slot holds the engine right now (it may not, if another tool wrote over it after the install).
    pub active: bool,
    /// Equalizer APO's pre-mix copy is on the device too (SFX or LFX): then the app can hand the tone to Equalizer APO
    /// instead (its `Stage: pre-mix`), with no administrator and no restart, to compare the two.
    pub eapo_pre_mix: bool,
    /// The device's effects ("Audio enhancements") are switched off in Windows, so none is loaded.
    pub effects_off: bool,
    /// The driver keeps its effects in the list slots ([`layout::LIST_SLOTS`]), beside the single slot the engine is in.
    pub driver_list: bool,
    /// What the engine says about itself on this device; `Err` is why there is nothing (no file yet, or unreadable).
    pub engine: Result<StatusFile, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineStatus {
    /// The COM class is registered.
    pub registered: bool,
    /// The DLL path recorded by the last install, and whether the file is there.
    pub dll: Option<PathBuf>,
    pub dll_present: bool,
    /// `DisableProtectedAudioDG` is 1: without it audiodg refuses an unsigned effect.
    pub protected_audiodg_disabled: bool,
    pub devices: Vec<DeviceStatus>,
}

/// The same CLSID in whatever case and with or without braces differences Windows tools write it.
fn same_clsid(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn check_guid(g: &str) -> Result<(), SetupError> {
    let ok = g.len() == 38
        && g.starts_with('{')
        && g.ends_with('}')
        && g.char_indices().all(|(i, c)| match i {
            0 => c == '{',
            37 => c == '}',
            9 | 14 | 19 | 24 => c == '-',
            _ => c.is_ascii_hexdigit(),
        });
    if ok { Ok(()) } else { Err(SetupError::BadGuid(g.to_string())) }
}

fn clsid_key(sub: &str) -> String {
    if sub.is_empty() { format!(r"{CLSID_KEY}\{}", layout::APO_CLSID) } else { format!(r"{CLSID_KEY}\{}\{sub}", layout::APO_CLSID) }
}

fn apo_key() -> String {
    format!(r"{APO_KEY}\{}", layout::APO_CLSID)
}

fn device_dir(guid: &str) -> String {
    format!(r"{}\{guid}", layout::MMDEVICES_RENDER)
}

/// What a `version` string may be: it becomes a folder name, so no separators.
fn check_version(v: &str) -> Result<(), SetupError> {
    let ok = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+') && !v.starts_with('.');
    if ok { Ok(()) } else { Err(SetupError::Io(format!("bad version `{v}`"))) }
}

/// The effect the engine runs first, from what was in the slot. A CLSID that is not Equalizer APO's is simply chained. When
/// Equalizer APO held the slot, the device's own effect is the one it was chaining, found in its `Child APOs` record: the
/// post-mix class keeps it in `PostMixChild`, the pre-mix class in the child record's value for the same slot.
fn chain_for(sys: &dyn System, guid: &str, slot: u32, original: &str) -> String {
    let child_key = format!(r"{}\{guid}", layout::EAPO_CHILD_APOS);
    let child = if same_clsid(original, layout::EAPO_POST_MIX_CLSID) {
        get_str(sys, &child_key, "PostMixChild")
    } else if same_clsid(original, layout::EAPO_PRE_MIX_CLSID) {
        get_str(sys, &child_key, &layout::fx_value(slot))
    } else {
        return original.to_string();
    };
    match child {
        Some(c) if !c.is_empty() && c != EAPO_NO_VALUE && !same_clsid(&c, layout::APO_CLSID) => c,
        _ => String::new(),
    }
}

/// Puts a slot back as recorded: the old CLSID, or no value if there was none.
fn restore_slot(sys: &mut dyn System, guid: &str, slot: u32, original: &str) -> Result<(), SetupError> {
    let key = layout::fx_key(guid);
    let name = layout::fx_value(slot);
    if original.is_empty() { sys.reg_delete_value(&key, &name) } else { set_str(sys, &key, &name, original) }
}

/// Opens the device's FxProperties for writing, taking ownership when it is not writable as it is. True if it did.
fn make_fx_writable(sys: &mut dyn System, guid: &str) -> Result<bool, SetupError> {
    let key = layout::fx_key(guid);
    if !sys.reg_key_exists(&key) || sys.reg_writable(&key) {
        return Ok(false);
    }
    sys.reg_take_ownership(&key)?;
    Ok(true)
}

fn register_com(sys: &mut dyn System, dll: &Path) -> Result<(), SetupError> {
    let dll = dll.to_string_lossy().into_owned();
    let (clsid, inproc, apo) = (clsid_key(""), clsid_key("InprocServer32"), apo_key());
    set_str(sys, &clsid, "", layout::APO_FRIENDLY_NAME)?;
    set_str(sys, &inproc, "", &dll)?;
    set_str(sys, &inproc, "ThreadingModel", "Both")?;
    set_str(sys, &apo, "FriendlyName", layout::APO_FRIENDLY_NAME)?;
    set_str(sys, &apo, "Copyright", "rustyeq")?;
    for (name, v) in [
        ("MajorVersion", 1),
        ("MinorVersion", 0),
        ("Flags", APO_FLAGS),
        ("MinInputConnections", 1),
        ("MaxInputConnections", 1),
        ("MinOutputConnections", 1),
        ("MaxOutputConnections", 1),
        ("MaxInstances", 0xffff_ffff),
        ("NumAPOInterfaces", 1),
    ] {
        set_dword(sys, &apo, name, v)?;
    }
    set_str(sys, &apo, "APOInterface0", IID_APO)?;
    set_str(sys, layout::REG_ROOT, layout::VAL_DLL, &dll)?;
    set_dword(sys, layout::AUDIO_KEY, layout::DISABLE_PROTECTED_AUDIODG, 1)
}

fn unregister_com(sys: &mut dyn System) -> Result<(), SetupError> {
    sys.reg_delete_tree(&clsid_key(""))?;
    sys.reg_delete_tree(&apo_key())?;
    sys.reg_delete_tree(layout::REG_ROOT)
}

/// Copies the DLL into its version folder. A DLL of the same version that audiodg still holds cannot be overwritten; if
/// what is there is the same file, that is as good as copying.
fn copy_dll(sys: &mut dyn System, from: &Path, dir: &Path) -> Result<PathBuf, SetupError> {
    let to = dir.join(layout::DLL_NAME);
    sys.create_dir_all(dir)?;
    if let Err(e) = sys.copy_file(from, &to)
        && !(sys.file_exists(&to) && sys.same_contents(from, &to))
    {
        return Err(e);
    }
    Ok(to)
}

/// Deletes the version folders that are not `keep`; the ones a loaded DLL pins stay for the next time.
fn clean_versions(sys: &mut dyn System, keep: Option<&str>) -> (Vec<String>, Vec<String>) {
    let root = layout::dll_root();
    let (mut removed, mut kept) = (Vec::new(), Vec::new());
    for name in sys.list_subdirs(&root) {
        if Some(name.as_str()) == keep {
            continue;
        }
        match sys.remove_dir_all(&root.join(&name)) {
            Ok(()) => removed.push(name),
            Err(_) => kept.push(name),
        }
    }
    (removed, kept)
}

/// Installs on the real machine. Needs administrator rights.
pub fn install(opts: &InstallOptions) -> Result<InstallReport, SetupError> {
    if !is_elevated() {
        return Err(SetupError::NotElevated);
    }
    install_with(&mut WinSystem::new(), opts)
}

pub fn install_with(sys: &mut dyn System, opts: &InstallOptions) -> Result<InstallReport, SetupError> {
    let guid = opts.endpoint_guid.as_str();
    check_guid(guid)?;
    check_version(&opts.version)?;
    // SFX too: on Windows 11 build 26300 a USB device's MFX and EFX slots were never instantiated from FxProperties (the
    // DLL was not even loaded), while its SFX slot was; per stream, but it is where the sound is reachable there.
    if ![layout::SLOT_SFX, layout::SLOT_MFX, layout::SLOT_EFX].contains(&opts.slot) {
        return Err(SetupError::BadSlot(opts.slot));
    }
    if !sys.file_exists(&opts.dll_source) {
        return Err(SetupError::DllMissing(opts.dll_source.display().to_string()));
    }
    if !sys.reg_key_exists(&device_dir(guid)) {
        return Err(SetupError::DeviceNotFound(guid.to_string()));
    }

    // 1. the DLL and its COM records
    let dll = copy_dll(sys, &opts.dll_source, &layout::dll_root().join(&opts.version))?;
    register_com(sys, &dll)?;

    // 2. the folders the engine and the app share
    sys.create_dir_all(&layout::data_dir())?;
    sys.create_dir_all(&layout::status_dir())?;
    sys.grant_data_dir_access(&layout::data_dir())?;

    // 3. the device
    let took_ownership = make_fx_writable(sys, guid)?;
    let (fx, dev) = (layout::fx_key(guid), layout::device_key(guid));
    // Installing over itself: put the old slot back first, so what is read below is what the device really had and our own
    // CLSID is never recorded as the original.
    if let (Some(old_slot), Some(old_original)) = (get_dword(sys, &dev, layout::VAL_SLOT), get_str(sys, &dev, layout::VAL_ORIGINAL)) {
        let held = get_str(sys, &fx, &layout::fx_value(old_slot));
        if held.is_some_and(|c| same_clsid(&c, layout::APO_CLSID)) {
            restore_slot(sys, guid, old_slot, &old_original)?;
        }
    }
    let slot_name = layout::fx_value(opts.slot);
    let mut original = get_str(sys, &fx, &slot_name).unwrap_or_default();
    if same_clsid(&original, layout::APO_CLSID) {
        // ours with no record of what was under it: nothing to put back
        original.clear();
    }
    let chain = chain_for(sys, guid, opts.slot, &original);
    // the record first: if anything below fails, uninstall still knows what to put back
    set_dword(sys, &dev, layout::VAL_SLOT, opts.slot)?;
    set_str(sys, &dev, layout::VAL_ORIGINAL, &original)?;
    set_str(sys, &dev, layout::VAL_CHAIN, &chain)?;
    set_str(sys, &fx, &slot_name, layout::APO_CLSID)?;
    if sys.reg_get(&fx, &layout::mode_value(opts.slot))?.is_none() {
        sys.reg_set(&fx, &layout::mode_value(opts.slot), RegValue::Multi(vec![layout::DEFAULT_MODE.to_string()]))?;
    }
    sys.reg_delete_value(&fx, layout::DISABLE_SYSFX)?;

    // 4. the audio service, then whatever older DLLs it was holding can go
    let restarted_audio = opts.restart_audio;
    if restarted_audio {
        sys.restart_audio_service()?;
    }
    let (removed_versions, kept_versions) = clean_versions(sys, Some(&opts.version));
    Ok(InstallReport {
        slot: opts.slot,
        original,
        chain,
        dll,
        took_ownership,
        removed_versions,
        kept_versions,
        restarted_audio,
    })
}

/// Takes the engine off a device on the real machine. Needs administrator rights.
pub fn uninstall(endpoint_guid: &str, restart_audio: bool) -> Result<(), SetupError> {
    if !is_elevated() {
        return Err(SetupError::NotElevated);
    }
    uninstall_with(&mut WinSystem::new(), endpoint_guid, restart_audio)
}

pub fn uninstall_with(sys: &mut dyn System, endpoint_guid: &str, restart_audio: bool) -> Result<(), SetupError> {
    check_guid(endpoint_guid)?;
    let dev = layout::device_key(endpoint_guid);
    let Some(slot) = get_dword(sys, &dev, layout::VAL_SLOT) else {
        return Err(SetupError::NotInstalled(endpoint_guid.to_string()));
    };
    let original = get_str(sys, &dev, layout::VAL_ORIGINAL).unwrap_or_default();
    if sys.reg_key_exists(&device_dir(endpoint_guid)) {
        // only a slot that still holds the engine is put back: if another tool wrote there since, that is theirs now
        let held = get_str(sys, &layout::fx_key(endpoint_guid), &layout::fx_value(slot));
        if held.is_some_and(|c| same_clsid(&c, layout::APO_CLSID)) {
            make_fx_writable(sys, endpoint_guid)?;
            restore_slot(sys, endpoint_guid, slot, &original)?;
        }
    }
    sys.reg_delete_tree(&dev)?;
    let last = sys.reg_subkeys(layout::REG_DEVICES)?.is_empty();
    if last {
        unregister_com(sys)?;
    }
    if restart_audio {
        sys.restart_audio_service()?;
    }
    if last {
        // nothing is registered any more, so no version folder is wanted; the ones still loaded stay
        clean_versions(sys, None);
    }
    Ok(())
}

/// What is installed, on the real machine. Needs no rights.
pub fn status() -> EngineStatus {
    status_with(&WinSystem::new())
}

pub fn status_with(sys: &dyn System) -> EngineStatus {
    let dll = get_str(sys, layout::REG_ROOT, layout::VAL_DLL).map(PathBuf::from);
    let mut devices = Vec::new();
    for guid in sys.reg_subkeys(layout::REG_DEVICES).unwrap_or_default() {
        let dev = layout::device_key(&guid);
        let slot = get_dword(sys, &dev, layout::VAL_SLOT);
        let active = slot
            .and_then(|s| get_str(sys, &layout::fx_key(&guid), &layout::fx_value(s)))
            .is_some_and(|c| same_clsid(&c, layout::APO_CLSID));
        let fx = layout::fx_key(&guid);
        let eapo_pre_mix = [layout::SLOT_SFX, layout::SLOT_LFX]
            .iter()
            .any(|&s| get_str(sys, &fx, &layout::fx_value(s)).is_some_and(|c| same_clsid(&c, layout::EAPO_PRE_MIX_CLSID)));
        let effects_off = get_dword(sys, &fx, layout::DISABLE_SYSFX) == Some(1);
        let driver_list = layout::LIST_SLOTS.iter().any(|&s| match sys.reg_get(&fx, &layout::fx_value(s)) {
            Ok(Some(RegValue::Multi(list))) => list.iter().any(|c| !c.trim().is_empty()),
            Ok(Some(RegValue::Str(c))) => !c.trim().is_empty(),
            _ => false,
        });
        let file = layout::status_dir().join(format!("{guid}.txt"));
        let engine = match sys.read_text(&file) {
            None => Err("no status file yet".to_string()),
            Some(t) => status_file::parse(&t).map_err(|e| e.to_string()),
        };
        devices.push(DeviceStatus {
            original: get_str(sys, &dev, layout::VAL_ORIGINAL).unwrap_or_default(),
            chain: get_str(sys, &dev, layout::VAL_CHAIN).unwrap_or_default(),
            endpoint_guid: guid,
            slot,
            active,
            eapo_pre_mix,
            effects_off,
            driver_list,
            engine,
        });
    }
    EngineStatus {
        registered: get_str(sys, &clsid_key("InprocServer32"), "").is_some(),
        dll_present: dll.as_deref().is_some_and(|p| sys.file_exists(p)),
        dll,
        protected_audiodg_disabled: get_dword(sys, layout::AUDIO_KEY, layout::DISABLE_PROTECTED_AUDIODG) == Some(1),
        devices,
    }
}

#[cfg(test)]
mod tests;
