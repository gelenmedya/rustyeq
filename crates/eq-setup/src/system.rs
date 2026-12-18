//! Everything the installer does to the machine, behind one trait: registry (always HKLM), files and the audio service.

use std::fmt;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
    Multi(Vec<String>),
}

#[derive(Debug)]
pub enum SetupError {
    /// The installer was started without administrator rights.
    NotElevated,
    /// Not an `{8-4-4-4-12}` hex id: refused before it can become part of a registry path.
    BadGuid(String),
    /// Only `SLOT_EFX` and `SLOT_MFX` are slots the engine takes.
    BadSlot(u32),
    /// The endpoint has no key under MMDevices\Audio\Render.
    DeviceNotFound(String),
    /// `uninstall` of a device the engine is not on.
    NotInstalled(String),
    /// The DLL to install is not there.
    DllMissing(String),
    Registry { key: String, code: u32 },
    Io(String),
    Security(String),
    Service(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotElevated => write!(f, "administrator rights are needed"),
            Self::BadGuid(g) => write!(f, "not a device id: {g}"),
            Self::BadSlot(s) => write!(f, "slot {s} is not one the engine can take"),
            Self::DeviceNotFound(g) => write!(f, "no output device {g}"),
            Self::NotInstalled(g) => write!(f, "the engine is not on device {g}"),
            Self::DllMissing(p) => write!(f, "the engine DLL is not at {p}"),
            Self::Registry { key, code } => write!(f, "registry {key} failed (error {code})"),
            Self::Io(m) => write!(f, "file operation failed: {m}"),
            Self::Security(m) => write!(f, "permissions: {m}"),
            Self::Service(m) => write!(f, "Windows Audio service: {m}"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Keys are paths under HKLM with backslashes, value names as in the registry ("" is a key's default value). Reads of a
/// missing key or value answer `None`/empty, never an error; deletes of a missing one succeed.
pub trait System {
    fn reg_get(&self, key: &str, name: &str) -> Result<Option<RegValue>, SetupError>;
    /// Creates the key (and parents) when missing.
    fn reg_set(&mut self, key: &str, name: &str, value: RegValue) -> Result<(), SetupError>;
    fn reg_delete_value(&mut self, key: &str, name: &str) -> Result<(), SetupError>;
    fn reg_delete_tree(&mut self, key: &str) -> Result<(), SetupError>;
    fn reg_subkeys(&self, key: &str) -> Result<Vec<String>, SetupError>;
    fn reg_key_exists(&self, key: &str) -> bool;
    /// Whether values can be set on the key with this process's rights.
    fn reg_writable(&self, key: &str) -> bool;
    /// Takes ownership of the key for Administrators and gives them full control (needs `SeTakeOwnershipPrivilege`).
    fn reg_take_ownership(&mut self, key: &str) -> Result<(), SetupError>;

    fn file_exists(&self, path: &Path) -> bool;
    fn create_dir_all(&mut self, path: &Path) -> Result<(), SetupError>;
    /// LOCAL SERVICE read and write, interactive users modify, on the folder and what is made in it later.
    fn grant_data_dir_access(&mut self, path: &Path) -> Result<(), SetupError>;
    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<(), SetupError>;
    fn same_contents(&self, a: &Path, b: &Path) -> bool;
    fn list_subdirs(&self, path: &Path) -> Vec<String>;
    /// Fails while a file in it is loaded by a process.
    fn remove_dir_all(&mut self, path: &Path) -> Result<(), SetupError>;
    fn read_text(&self, path: &Path) -> Option<String>;

    /// Stops Audiosrv with its dependents, waits, starts it again (and the dependents that were running).
    fn restart_audio_service(&mut self) -> Result<(), SetupError>;
}

pub fn get_str(sys: &dyn System, key: &str, name: &str) -> Option<String> {
    match sys.reg_get(key, name) {
        Ok(Some(RegValue::Str(s))) => Some(s),
        _ => None,
    }
}

pub fn get_dword(sys: &dyn System, key: &str, name: &str) -> Option<u32> {
    match sys.reg_get(key, name) {
        Ok(Some(RegValue::Dword(d))) => Some(d),
        _ => None,
    }
}

pub fn set_str(sys: &mut dyn System, key: &str, name: &str, v: &str) -> Result<(), SetupError> {
    sys.reg_set(key, name, RegValue::Str(v.to_string()))
}

pub fn set_dword(sys: &mut dyn System, key: &str, name: &str, v: u32) -> Result<(), SetupError> {
    sys.reg_set(key, name, RegValue::Dword(v))
}
