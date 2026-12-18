//! The registry, the little the DLL needs: reading the device's `Chain` (read-only), and the COM and AudioEngine records
//! that `DllRegisterServer` writes and `DllUnregisterServer` removes. Nothing here ever touches a device.

use eq_setup::layout;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{GUID, HRESULT, PCWSTR};

/// `IAudioProcessingObject`'s id, listed in the AudioEngine record so the engine knows what the class implements.
const IID_APO: &str = "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}";
const APO_FLAGS: u32 = 1 | 2 | 4 | 8;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads a REG_SZ under HKLM, read-only. None if the key or value is missing or is not a string.
pub fn read_hklm_string(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut h = HKEY::default();
    // SAFETY: plain registry calls on buffers that live through them; the key is closed on every path.
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), None, KEY_QUERY_VALUE, &mut h) != ERROR_SUCCESS {
            return None;
        }
        let mut ty = REG_VALUE_TYPE(0);
        let mut len = 0u32;
        let probe = RegQueryValueExW(h, PCWSTR(name.as_ptr()), None, Some(&mut ty), None, Some(&mut len));
        let mut out = None;
        if probe == ERROR_SUCCESS && ty == REG_SZ && len >= 2 {
            let mut buf = vec![0u16; (len as usize).div_ceil(2)];
            let mut got = (buf.len() * 2) as u32;
            if RegQueryValueExW(h, PCWSTR(name.as_ptr()), None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut got))
                == ERROR_SUCCESS
            {
                let n = (got as usize / 2).min(buf.len());
                let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
                out = Some(String::from_utf16_lossy(&buf[..end]));
            }
        }
        let _ = RegCloseKey(h);
        out
    }
}

/// The `Chain` the installer recorded for an endpoint: the CLSID to run first, if any.
pub fn read_chain(endpoint_guid: &str) -> Option<String> {
    let s = read_hklm_string(&layout::device_key(endpoint_guid), layout::VAL_CHAIN)?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` (braces optional, any case) as a GUID.
pub fn parse_guid(s: &str) -> Option<GUID> {
    GUID::try_from(s.trim().trim_start_matches('{').trim_end_matches('}')).ok()
}

fn set_value(h: HKEY, name: &str, ty: REG_VALUE_TYPE, data: &[u8]) -> Result<(), HRESULT> {
    let name = wide(name);
    // SAFETY: `name` and `data` outlive the call.
    let r = unsafe { RegSetValueExW(h, PCWSTR(name.as_ptr()), None, ty, Some(data)) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(HRESULT::from_win32(r.0)) }
}

fn set_str(h: HKEY, name: &str, v: &str) -> Result<(), HRESULT> {
    let bytes: Vec<u8> = wide(v).iter().flat_map(|c| c.to_le_bytes()).collect();
    set_value(h, name, REG_SZ, &bytes)
}

fn set_dword(h: HKEY, name: &str, v: u32) -> Result<(), HRESULT> {
    set_value(h, name, REG_DWORD, &v.to_le_bytes())
}

/// Creates (or opens) `HKLM\{key}` for writing and runs `f` on it.
fn with_key(key: &str, f: impl FnOnce(HKEY) -> Result<(), HRESULT>) -> Result<(), HRESULT> {
    let key = wide(key);
    let mut h = HKEY::default();
    // SAFETY: `key` outlives the call; the handle is closed after `f`.
    unsafe {
        let r = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h,
            None,
        );
        if r != ERROR_SUCCESS {
            return Err(HRESULT::from_win32(r.0));
        }
        let out = f(h);
        let _ = RegCloseKey(h);
        out
    }
}

fn clsid_key(sub: &str) -> String {
    let base = format!(r"SOFTWARE\Classes\CLSID\{}", layout::APO_CLSID);
    if sub.is_empty() { base } else { format!(r"{base}\{sub}") }
}

fn apo_key() -> String {
    format!(r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{}", layout::APO_CLSID)
}

/// The path of this DLL.
fn own_path() -> Option<String> {
    let mut module = Default::default();
    // SAFETY: the address is one of our own functions; the flags make no reference count change and take no path.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_path as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        let mut buf = [0u16; 1024];
        let n = GetModuleFileNameW(Some(module), &mut buf) as usize;
        (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
    }
}

/// Writes the COM class and the AudioEngine record, HKLM only. Needs administrator rights.
pub fn register() -> Result<(), HRESULT> {
    let dll = own_path().ok_or(HRESULT(0x80004005_u32 as i32))?;
    with_key(&clsid_key(""), |h| set_str(h, "", layout::APO_FRIENDLY_NAME))?;
    with_key(&clsid_key("InprocServer32"), |h| {
        set_str(h, "", &dll)?;
        set_str(h, "ThreadingModel", "Both")
    })?;
    with_key(&apo_key(), |h| {
        set_str(h, "FriendlyName", layout::APO_FRIENDLY_NAME)?;
        set_str(h, "Copyright", "rustyeq")?;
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
            set_dword(h, name, v)?;
        }
        set_str(h, "APOInterface0", IID_APO)
    })
}

/// Removes what `register` wrote. A key that is not there is fine.
pub fn unregister() -> Result<(), HRESULT> {
    for key in [clsid_key(""), apo_key()] {
        let k = wide(&key);
        // SAFETY: `k` outlives the call.
        let r = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr())) };
        if r != ERROR_SUCCESS && r.0 != 2 {
            return Err(HRESULT::from_win32(r.0));
        }
    }
    Ok(())
}
