//! Which output devices Equalizer APO is installed on, which one Windows plays through, and opening Equalizer APO's own
//! device selector. Only read here: choosing the devices is left to that selector, which runs as administrator and is
//! the one tool that knows how to put Equalizer APO on a device and take it off again.

use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_MULTI_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Equalizer APO's two effect classes: the one before Windows mixes the streams, and the one after.
const APO_CLASSES: [&str; 2] = ["{eacd2258-fcac-4ff4-b36d-419e924a6d79}", "{ec1cc9ce-faed-4822-828a-82a81a6f018f}"];
const RENDER: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render";
/// A device's description ("Analogue 1/2") and the name of what it belongs to ("Audient iD4").
const DESCRIPTION: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},2";
const INTERFACE: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},6";
const UNINSTALL: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\EqualizerAPO";
/// A change of devices counts as waiting for a restart while Windows is still the one that started this close to the
/// boot it was made in.
const SAME_BOOT_S: u64 = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct OutputDevice {
    /// The device's key in the registry, lower case with its braces.
    pub id: String,
    /// "Analogue 1/2 (Audient iD4)".
    pub name: String,
    /// Plugged in and switched on.
    pub present: bool,
    /// Equalizer APO is installed on it.
    pub apo: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outputs {
    pub devices: Vec<OutputDevice>,
    /// The device Windows plays through, as `id` spells it.
    pub default_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Coverage {
    /// Windows plays through a device that has Equalizer APO: the tone is heard.
    Covered,
    /// It plays through one that has not: nothing rustyeq writes is heard.
    NotCovered,
    /// There is no output device to play through.
    NoDefault,
}

impl Outputs {
    pub fn default_device(&self) -> Option<&OutputDevice> {
        let id = self.default_id.as_deref()?;
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn coverage(&self) -> Coverage {
        match self.default_device() {
            None => Coverage::NoDefault,
            Some(d) if d.apo => Coverage::Covered,
            Some(_) => Coverage::NotCovered,
        }
    }

    /// Devices that are not plugged in now but have Equalizer APO: often the same device under an old registration.
    pub fn absent_with_apo(&self) -> usize {
        self.devices.iter().filter(|d| !d.present && d.apo).count()
    }

    /// The devices that have Equalizer APO, in a fixed order, to tell whether the selector changed anything.
    pub fn apo_set(&self) -> Vec<String> {
        let mut set: Vec<String> = self.devices.iter().filter(|d| d.apo).map(|d| d.id.clone()).collect();
        set.sort();
        set
    }
}

/// Whether one of a device's effect settings is Equalizer APO.
pub fn carries_apo(values: &[String]) -> bool {
    values.iter().any(|v| {
        let v = v.to_lowercase();
        APO_CLASSES.iter().any(|class| v.contains(class))
    })
}

/// "{0.0.0.00000000}.{guid}" as Windows names an endpoint, or a bare "{guid}", as the registry key it is.
pub fn guid_of(endpoint_id: &str) -> String {
    endpoint_id.rsplit('.').next().unwrap_or(endpoint_id).to_lowercase()
}

/// When this start of Windows began, in seconds since 1970.
pub fn boot_time() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    now.saturating_sub(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000)
}

/// A change of devices made at `changed_at_boot` is still waiting for Windows to restart.
pub fn restart_pending(changed_at_boot: Option<u64>, boot_now: u64) -> bool {
    changed_at_boot.is_some_and(|b| b.abs_diff(boot_now) < SAME_BOOT_S)
}

/// An open registry key, closed when dropped.
struct Key(HKEY);

impl Key {
    fn open(path: &str) -> Option<Key> {
        let mut key = HKEY::default();
        let path = HSTRING::from(path);
        (unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &path, None, KEY_READ | KEY_WOW64_64KEY, &mut key) } == ERROR_SUCCESS).then_some(Key(key))
    }

    fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for i in 0.. {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            if unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) } != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        names
    }

    /// Every text value of the key, by name; a list of texts comes as one text, a line each.
    fn texts(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = [0u16; 260];
            let mut name_len = name.len() as u32;
            let mut kind = 0u32;
            let mut data = vec![0u8; 4096];
            let mut data_len = data.len() as u32;
            let status = unsafe { RegEnumValueW(self.0, i, Some(PWSTR(name.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut data_len)) };
            if status != ERROR_SUCCESS {
                // a value too long for the buffer is not one of ours: go on to the next
                if status == windows::Win32::Foundation::ERROR_MORE_DATA {
                    continue;
                }
                break;
            }
            if kind == REG_SZ.0 || kind == REG_MULTI_SZ.0 {
                out.push((String::from_utf16_lossy(&name[..name_len as usize]), text_of(&data[..data_len as usize])));
            }
        }
        out
    }

    fn text(&self, name: &str) -> Option<String> {
        let name = HSTRING::from(name);
        let mut data = vec![0u8; 1024];
        let mut len = data.len() as u32;
        (unsafe { RegQueryValueExW(self.0, &name, None, None, Some(data.as_mut_ptr()), Some(&mut len)) } == ERROR_SUCCESS).then(|| text_of(&data[..len as usize]))
    }

    fn dword(&self, name: &str) -> Option<u32> {
        let name = HSTRING::from(name);
        let mut value = 0u32;
        let mut len = 4u32;
        (unsafe { RegQueryValueExW(self.0, &name, None, None, Some(&mut value as *mut u32 as *mut u8), Some(&mut len)) } == ERROR_SUCCESS).then_some(value)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// UTF-16 registry text: up to its first nul, or for a list, its entries a line each.
fn text_of(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    units.split(|u| *u == 0).filter(|part| !part.is_empty()).map(String::from_utf16_lossy).collect::<Vec<_>>().join("\n")
}

/// The device Windows plays through by default, as its registry key.
fn default_id() -> Option<String> {
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        text.map(|t| guid_of(&t))
    }
}

/// Every output device Windows knows, with whether Equalizer APO is on it, and the one it plays through.
pub fn outputs() -> Outputs {
    let mut devices = Vec::new();
    if let Some(render) = Key::open(RENDER) {
        for id in render.subkeys() {
            let path = format!("{RENDER}\\{id}");
            let Some(key) = Key::open(&path) else { continue };
            let present = key.dword("DeviceState").is_some_and(|s| s & 0xF == 1);
            let props = Key::open(&format!("{path}\\Properties"));
            let description = props.as_ref().and_then(|p| p.text(DESCRIPTION)).unwrap_or_default();
            let interface = props.as_ref().and_then(|p| p.text(INTERFACE)).unwrap_or_default();
            let name = match (description.is_empty(), interface.is_empty()) {
                (false, false) => format!("{description} ({interface})"),
                (false, true) => description,
                (true, false) => interface,
                (true, true) => id.clone(),
            };
            let effects: Vec<String> = Key::open(&format!("{path}\\FxProperties")).map(|fx| fx.texts().into_iter().map(|(_, v)| v).collect()).unwrap_or_default();
            devices.push(OutputDevice { id: id.to_lowercase(), name, present, apo: carries_apo(&effects) });
        }
    }
    // the plugged-in ones first, then by name
    devices.sort_by(|a, b| b.present.cmp(&a.present).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Outputs { devices, default_id: default_id() }
}

/// Equalizer APO's version as its installer recorded it.
pub fn apo_version() -> Option<String> {
    Key::open(UNINSTALL)?.text("DisplayVersion").filter(|v| !v.is_empty())
}

/// Opens Equalizer APO's device selector as administrator (Windows asks the person first) and waits until it is
/// closed. An error when it could not be opened, or the person said no.
pub fn run_device_selector(exe: &Path) -> Result<(), String> {
    run_elevated(exe, "").map(|_| ())
}

/// Runs `exe` with `params` as administrator (Windows asks the user first) and waits for it. Returns its exit code.
pub fn run_elevated(exe: &Path, params: &str) -> Result<u32, String> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = HSTRING::from(exe.as_os_str());
    let verb = HSTRING::from("runas");
    let params = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteExW(&mut info).map_err(|e| e.message())?;
        let mut code = 0u32;
        if !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, INFINITE);
            let _ = windows::Win32::System::Threading::GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, present: bool, apo: bool) -> OutputDevice {
        OutputDevice { id: id.into(), name: format!("Device {id}"), present, apo }
    }

    #[test]
    fn equalizer_apo_is_found_among_a_devices_effects_whatever_the_case() {
        let windows_own = ["{62dc1a93-ae24-464c-a43e-452f824c4250}".to_owned(), "Microsoft Audio Home Theater Effects".to_owned()];
        assert!(!carries_apo(&windows_own));
        assert!(carries_apo(&["{EACD2258-FCAC-4FF4-B36D-419E924A6D79}".to_owned()]), "the pre-mix class");
        assert!(carries_apo(&["{ec1cc9ce-faed-4822-828a-82a81a6f018f}".to_owned()]), "the post-mix class, lower case");
        assert!(carries_apo(&["{aaaa}\n{EACD2258-FCAC-4FF4-B36D-419E924A6D79}".to_owned()]), "inside a list of several");
        assert!(!carries_apo(&[]));
    }

    #[test]
    fn an_endpoint_id_is_reduced_to_its_registry_key() {
        assert_eq!(guid_of("{0.0.0.00000000}.{EBD687FD-fe35-4044-892e-a148b4a87a4f}"), "{ebd687fd-fe35-4044-892e-a148b4a87a4f}");
        assert_eq!(guid_of("{ebd687fd-fe35-4044-892e-a148b4a87a4f}"), "{ebd687fd-fe35-4044-892e-a148b4a87a4f}");
    }

    #[test]
    fn the_default_output_is_covered_or_not() {
        // what was found on the owner's machine: the iD4 got a new endpoint, the old one kept Equalizer APO
        let mut o = Outputs { devices: vec![device("{old}", false, true), device("{new}", true, false), device("{hdmi}", true, false)], default_id: Some("{new}".into()) };
        assert_eq!(o.coverage(), Coverage::NotCovered);
        assert_eq!(o.default_device().unwrap().id, "{new}");
        assert_eq!(o.absent_with_apo(), 1);
        o.devices[1].apo = true;
        assert_eq!(o.coverage(), Coverage::Covered);
        o.default_id = None;
        assert_eq!(o.coverage(), Coverage::NoDefault);
        o.default_id = Some("{gone}".into());
        assert_eq!(o.coverage(), Coverage::NoDefault, "a default that is not in the list is no default");
        assert_eq!(o.apo_set(), ["{new}".to_owned(), "{old}".to_owned()]);
    }

    #[test]
    fn a_change_made_since_this_start_of_windows_waits_for_a_restart() {
        assert!(restart_pending(Some(1_000_000), 1_000_030), "the same boot, a little later read");
        assert!(!restart_pending(Some(1_000_000), 1_090_000), "a later boot");
        assert!(!restart_pending(None, 1_000_000));
    }

    #[test]
    fn the_boot_time_holds_still() {
        let (a, b) = (boot_time(), boot_time());
        assert!(a.abs_diff(b) <= 1 && a > 1_600_000_000);
    }

    #[test]
    fn the_outputs_can_be_read_on_any_machine() {
        let o = outputs();
        // a build machine may have no sound device at all; this one has a default that is in the list
        if let Some(d) = o.default_device() {
            assert!(d.present && !d.name.is_empty(), "{d:?}");
        }
        assert!(o.devices.iter().all(|d| d.id.starts_with('{') && d.id == d.id.to_lowercase()));
    }
}

/// Prints what this machine has: `cargo test -p eq-win --lib devices::print -- --ignored --nocapture`
#[cfg(test)]
mod print {
    #[test]
    #[ignore]
    fn print_this_machines_outputs() {
        let o = super::outputs();
        for d in o.devices.iter().filter(|d| d.present || d.apo) {
            println!("{} {} {}{}", if d.apo { "APO" } else { "   " }, if d.present { "present" } else { "absent " }, d.name, if o.default_id.as_deref() == Some(d.id.as_str()) { "  <- default" } else { "" });
        }
        println!("coverage {:?}, version {:?}, boot {}", o.coverage(), super::apo_version(), super::boot_time());
    }
}
