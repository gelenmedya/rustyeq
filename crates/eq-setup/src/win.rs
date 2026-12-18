//! The real `System`: HKLM through the registry API, files through std, permissions through the security API and the audio
//! service through the Service Control Manager. Everything here needs administrator rights except reading.

use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SERVICE_NOT_ACTIVE,
    ERROR_SUCCESS, HANDLE, HLOCAL, LUID, LocalFree, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_REGISTRY_KEY, SetEntriesInAclW, SetNamedSecurityInfoW,
    SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
    LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_PRIVILEGE_ENABLED,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
    TokenElevation, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY, KEY_WRITE, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ,
    REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, ENUM_SERVICE_STATUSW, EnumDependentServicesW, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_ACTIVE, SERVICE_CONTROL_STOP, SERVICE_ENUMERATE_DEPENDENTS,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, StartServiceW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

use crate::system::{RegValue, SetupError, System};

pub const AUDIO_SERVICE: &str = "Audiosrv";
/// BUILTIN\Administrators.
pub const ADMINISTRATORS_SID: &str = "S-1-5-32-544";
/// How long a service gets to stop or start.
const SERVICE_WAIT: Duration = Duration::from_secs(30);

/// The DACL of the data folder, in SDDL: system and administrators everything, LOCAL SERVICE (audiodg) read and write, the
/// signed-in users modify (0x1301bf: read, write, execute and delete), all inherited by what is made in it. Inheritance from
/// ProgramData stays on.
pub fn data_dir_sddl() -> String {
    "D:(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;GRGW;;;LS)(A;OICI;0x1301bf;;;IU)".to_string()
}

/// Whether this process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

pub struct WinSystem;

impl WinSystem {
    pub fn new() -> Self {
        WinSystem
    }
}

impl Default for WinSystem {
    fn default() -> Self {
        Self::new()
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn reg_err(key: &str, e: WIN32_ERROR) -> SetupError {
    SetupError::Registry { key: key.to_string(), code: e.0 }
}

fn sec_err(what: &str, e: impl std::fmt::Display) -> SetupError {
    SetupError::Security(format!("{what}: {e}"))
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// `None` when the key is not there.
fn open(key: &str, access: REG_SAM_FLAGS) -> Result<Option<Key>, SetupError> {
    let path = wide(key);
    let mut h = HKEY::default();
    let r = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), None, access | KEY_WOW64_64KEY, &mut h) };
    match r {
        ERROR_SUCCESS => Ok(Some(Key(h))),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        e => Err(reg_err(key, e)),
    }
}

fn create(key: &str) -> Result<Key, SetupError> {
    let path = wide(key);
    let mut h = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE | KEY_WOW64_64KEY,
            None,
            &mut h,
            None,
        )
    };
    if r == ERROR_SUCCESS { Ok(Key(h)) } else { Err(reg_err(key, r)) }
}

fn utf16_bytes(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn utf16_units(bytes: &[u8]) -> Vec<u16> {
    bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()
}

fn encode(v: &RegValue) -> (REG_VALUE_TYPE, Vec<u8>) {
    match v {
        RegValue::Str(s) => (REG_SZ, utf16_bytes(&wide(s))),
        RegValue::Dword(d) => (REG_DWORD, d.to_le_bytes().to_vec()),
        RegValue::Multi(list) => {
            let mut units: Vec<u16> = Vec::new();
            for s in list {
                units.extend(s.encode_utf16());
                units.push(0);
            }
            units.push(0);
            (REG_MULTI_SZ, utf16_bytes(&units))
        }
    }
}

fn decode(key: &str, ty: REG_VALUE_TYPE, data: &[u8]) -> Result<RegValue, SetupError> {
    let bad = || SetupError::Registry { key: key.to_string(), code: ERROR_MORE_DATA.0 };
    match ty {
        REG_SZ | REG_EXPAND_SZ => {
            let units = utf16_units(data);
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            Ok(RegValue::Str(String::from_utf16_lossy(&units[..end])))
        }
        REG_DWORD if data.len() >= 4 => Ok(RegValue::Dword(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))),
        REG_MULTI_SZ => {
            let units = utf16_units(data);
            let list = units.split(|&u| u == 0).map(String::from_utf16_lossy).collect::<Vec<_>>();
            // the list ends with an empty string (and often another): those are terminators
            let n = list.iter().rposition(|s| !s.is_empty()).map_or(0, |i| i + 1);
            Ok(RegValue::Multi(list[..n].to_vec()))
        }
        _ => Err(bad()),
    }
}

/// Turns on a privilege the process holds but has switched off (administrators have SeTakeOwnership, off by default).
fn enable_privilege(name: &str) -> Result<(), SetupError> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)
            .map_err(|e| sec_err("open process token", e))?;
        let mut luid = LUID::default();
        let n = wide(name);
        let result = LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(n.as_ptr()), &mut luid).and_then(|_| {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None)?;
            // AdjustTokenPrivileges succeeds even when the privilege is not held: ERROR_NOT_ALL_ASSIGNED is only in last error
            if windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_NOT_ALL_ASSIGNED {
                return Err(windows::core::Error::from(windows::Win32::Foundation::ERROR_NOT_ALL_ASSIGNED));
            }
            Ok(())
        });
        let _ = CloseHandle(token);
        result.map_err(|e| sec_err(&format!("enable {name}"), e))
    }
}

fn admins_sid() -> Result<PSID, SetupError> {
    let mut sid = PSID::default();
    let s = wide(ADMINISTRATORS_SID);
    unsafe { ConvertStringSidToSidW(PCWSTR(s.as_ptr()), &mut sid) }.map_err(|e| sec_err("administrators sid", e))?;
    Ok(sid)
}

fn free<T>(p: *mut T) {
    if !p.is_null() {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(p as _)));
        }
    }
}

/// Makes Administrators the owner of the key and gives them full control, as Equalizer APO's configurator does for a
/// device's FxProperties (SYSTEM and TrustedInstaller own them, so even an administrator cannot write until then).
fn take_ownership(key: &str) -> Result<(), SetupError> {
    enable_privilege("SeTakeOwnershipPrivilege")?;
    // WRITE_OWNER = 0x80000, WRITE_DAC = 0x40000, READ_CONTROL = 0x20000
    let (write_owner, dac_access) = (REG_SAM_FLAGS(0x80000), REG_SAM_FLAGS(0x40000 | 0x20000));
    let sid = admins_sid()?;
    let result = (|| {
        let k = open(key, write_owner)?.ok_or_else(|| reg_err(key, ERROR_FILE_NOT_FOUND))?;
        let r = unsafe { SetSecurityInfo(HANDLE(k.0.0), SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION, Some(sid), None, None, None) };
        if r != ERROR_SUCCESS {
            return Err(sec_err("set owner", format!("error {}", r.0)));
        }
        drop(k);
        let k = open(key, dac_access)?.ok_or_else(|| reg_err(key, ERROR_FILE_NOT_FOUND))?;
        let mut old: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let r = unsafe {
            GetSecurityInfo(HANDLE(k.0.0), SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, None, None, Some(&mut old), None, Some(&mut sd))
        };
        if r != ERROR_SUCCESS {
            return Err(sec_err("read the key's ACL", format!("error {}", r.0)));
        }
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: 0xF003F, // KEY_ALL_ACCESS
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: PWSTR(sid.0 as *mut u16),
                ..Default::default()
            },
        };
        let mut new: *mut ACL = std::ptr::null_mut();
        let r = unsafe { SetEntriesInAclW(Some(&[entry]), Some(old), &mut new) };
        let out = if r != ERROR_SUCCESS {
            Err(sec_err("add Administrators to the ACL", format!("error {}", r.0)))
        } else {
            let r = unsafe { SetSecurityInfo(HANDLE(k.0.0), SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, None, None, Some(new), None) };
            if r == ERROR_SUCCESS { Ok(()) } else { Err(sec_err("write the key's ACL", format!("error {}", r.0))) }
        };
        free(new);
        free(sd.0);
        out
    })();
    free(sid.0);
    result
}

/// Sets the DACL described by `sddl` on a folder.
fn apply_sddl(path: &Path, sddl: &str) -> Result<(), SetupError> {
    let s = wide(sddl);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(s.as_ptr()), SDDL_REVISION_1, &mut sd, None) }
        .map_err(|e| sec_err("read the ACL text", e))?;
    let result = (|| {
        let (mut present, mut defaulted) = (Default::default(), Default::default());
        let mut dacl: *mut ACL = std::ptr::null_mut();
        unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) }
            .map_err(|e| sec_err("read the ACL", e))?;
        let p = wide(&path.to_string_lossy());
        let r = unsafe {
            SetNamedSecurityInfoW(
                PCWSTR(p.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(dacl),
                None,
            )
        };
        if r == ERROR_SUCCESS { Ok(()) } else { Err(sec_err(&format!("set the ACL of {}", path.display()), format!("error {}", r.0))) }
    })();
    free(sd.0);
    result
}

struct Sc(SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn svc_err(what: &str, e: impl std::fmt::Display) -> SetupError {
    SetupError::Service(format!("{what}: {e}"))
}

fn wait_for(svc: &Sc, want: windows::Win32::System::Services::SERVICE_STATUS_CURRENT_STATE) -> Result<(), SetupError> {
    let start = Instant::now();
    loop {
        let mut st = SERVICE_STATUS::default();
        unsafe { QueryServiceStatus(svc.0, &mut st) }.map_err(|e| svc_err("query", e))?;
        if st.dwCurrentState == want {
            return Ok(());
        }
        if start.elapsed() > SERVICE_WAIT {
            return Err(svc_err("timed out waiting for", format!("state {}", want.0)));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn stop(svc: &Sc) -> Result<(), SetupError> {
    let mut st = SERVICE_STATUS::default();
    if let Err(e) = unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st) } {
        if e.code() != ERROR_SERVICE_NOT_ACTIVE.to_hresult() {
            return Err(svc_err("stop", e));
        }
        return Ok(());
    }
    wait_for(svc, SERVICE_STOPPED)
}

fn start(svc: &Sc) -> Result<(), SetupError> {
    unsafe { StartServiceW(svc.0, None) }.map_err(|e| svc_err("start", e))?;
    wait_for(svc, SERVICE_RUNNING)
}

fn open_service(scm: &Sc, name: &str) -> Result<Sc, SetupError> {
    let n = wide(name);
    let access = SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS | SERVICE_ENUMERATE_DEPENDENTS;
    unsafe { OpenServiceW(scm.0, PCWSTR(n.as_ptr()), access) }.map(Sc).map_err(|e| svc_err(&format!("open {name}"), e))
}

/// Names of the running services that depend on `svc`.
fn running_dependents(svc: &Sc) -> Result<Vec<String>, SetupError> {
    let (mut needed, mut count) = (0u32, 0u32);
    // the first call only says how much room the list needs (it fails with ERROR_MORE_DATA); none running succeeds
    if unsafe { EnumDependentServicesW(svc.0, SERVICE_ACTIVE, None, 0, &mut needed, &mut count) }.is_ok() || needed == 0 {
        return Ok(Vec::new());
    }
    // u64 elements so the buffer is aligned for the pointers the entries hold
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    let first = buf.as_mut_ptr() as *mut ENUM_SERVICE_STATUSW;
    unsafe { EnumDependentServicesW(svc.0, SERVICE_ACTIVE, Some(first), (buf.len() * 8) as u32, &mut needed, &mut count) }
        .map_err(|e| svc_err("list dependents", e))?;
    let entries = unsafe { std::slice::from_raw_parts(first, count as usize) };
    Ok(entries.iter().map(|e| unsafe { e.lpServiceName.to_string() }.unwrap_or_default()).collect())
}

fn restart_service(name: &str) -> Result<(), SetupError> {
    unsafe {
        let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map(Sc).map_err(|e| svc_err("open the service manager", e))?;
        let svc = open_service(&scm, name)?;
        let dependents = running_dependents(&svc)?;
        let mut stopped = Vec::new();
        for d in &dependents {
            let s = open_service(&scm, d)?;
            stop(&s)?;
            stopped.push(s);
        }
        stop(&svc)?;
        start(&svc)?;
        for s in &stopped {
            // a dependent that does not come back is not the install's failure
            let _ = start(s);
        }
    }
    Ok(())
}

impl System for WinSystem {
    fn reg_get(&self, key: &str, name: &str) -> Result<Option<RegValue>, SetupError> {
        let Some(k) = open(key, KEY_READ)? else { return Ok(None) };
        let n = wide(name);
        let (mut ty, mut size) = (REG_VALUE_TYPE(0), 0u32);
        match unsafe { RegQueryValueExW(k.0, PCWSTR(n.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) } {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return Err(reg_err(key, e)),
        }
        let mut buf = vec![0u8; size as usize];
        let r = unsafe { RegQueryValueExW(k.0, PCWSTR(n.as_ptr()), None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut size)) };
        if r != ERROR_SUCCESS {
            return Err(reg_err(key, r));
        }
        buf.truncate(size as usize);
        decode(key, ty, &buf).map(Some)
    }

    fn reg_set(&mut self, key: &str, name: &str, value: RegValue) -> Result<(), SetupError> {
        // An existing key is opened for setting values only: a device's FxProperties grants Administrators SetValue and no
        // more, so asking for KEY_WRITE (which includes creating subkeys) is refused there (error 5) though the value could
        // be written. Only a key that is not there yet is created.
        let k = match open(key, KEY_SET_VALUE)? {
            Some(k) => k,
            None => create(key)?,
        };
        let (ty, data) = encode(&value);
        let n = wide(name);
        let r = unsafe { RegSetValueExW(k.0, PCWSTR(n.as_ptr()), None, ty, Some(&data)) };
        if r == ERROR_SUCCESS { Ok(()) } else { Err(reg_err(key, r)) }
    }

    fn reg_delete_value(&mut self, key: &str, name: &str) -> Result<(), SetupError> {
        let Some(k) = open(key, KEY_SET_VALUE)? else { return Ok(()) };
        let n = wide(name);
        match unsafe { RegDeleteValueW(k.0, PCWSTR(n.as_ptr())) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(reg_err(key, e)),
        }
    }

    fn reg_delete_tree(&mut self, key: &str) -> Result<(), SetupError> {
        let path = wide(key);
        match unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr())) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            e => Err(reg_err(key, e)),
        }
    }

    fn reg_subkeys(&self, key: &str) -> Result<Vec<String>, SetupError> {
        let Some(k) = open(key, KEY_READ)? else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            match unsafe { RegEnumKeyExW(k.0, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) } {
                ERROR_SUCCESS => out.push(String::from_utf16_lossy(&name[..len as usize])),
                ERROR_NO_MORE_ITEMS => break,
                e => return Err(reg_err(key, e)),
            }
        }
        Ok(out)
    }

    fn reg_key_exists(&self, key: &str) -> bool {
        matches!(open(key, KEY_READ), Ok(Some(_)))
    }

    fn reg_writable(&self, key: &str) -> bool {
        matches!(open(key, KEY_SET_VALUE), Ok(Some(_)))
    }

    fn reg_take_ownership(&mut self, key: &str) -> Result<(), SetupError> {
        take_ownership(key)
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn create_dir_all(&mut self, path: &Path) -> Result<(), SetupError> {
        std::fs::create_dir_all(path).map_err(|e| SetupError::Io(format!("{}: {e}", path.display())))
    }

    fn grant_data_dir_access(&mut self, path: &Path) -> Result<(), SetupError> {
        apply_sddl(path, &data_dir_sddl())
    }

    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<(), SetupError> {
        std::fs::copy(from, to).map(|_| ()).map_err(|e| SetupError::Io(format!("{}: {e}", to.display())))
    }

    fn same_contents(&self, a: &Path, b: &Path) -> bool {
        matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
    }

    fn list_subdirs(&self, path: &Path) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(path) else { return Vec::new() };
        rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }

    fn remove_dir_all(&mut self, path: &Path) -> Result<(), SetupError> {
        std::fs::remove_dir_all(path).map_err(|e| SetupError::Io(format!("{}: {e}", path.display())))
    }

    fn read_text(&self, path: &Path) -> Option<String> {
        std::fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    fn restart_audio_service(&mut self) -> Result<(), SetupError> {
        restart_service(AUDIO_SERVICE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_acl_names_who_may_do_what() {
        let s = data_dir_sddl();
        assert!(s.starts_with("D:"));
        assert!(s.contains("(A;OICI;FA;;;SY)") && s.contains("(A;OICI;FA;;;BA)"));
        assert!(s.contains("(A;OICI;GRGW;;;LS)"), "LOCAL SERVICE reads and writes");
        assert!(s.contains("(A;OICI;0x1301bf;;;IU)"), "interactive users modify");
        assert!(!s.contains("P"), "inheritance from ProgramData stays on");
    }

    #[test]
    fn the_acl_text_is_valid_sddl() {
        let s = wide(&data_dir_sddl());
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(s.as_ptr()), SDDL_REVISION_1, &mut sd, None) }.unwrap();
        let (mut present, mut defaulted) = (Default::default(), Default::default());
        let mut dacl: *mut ACL = std::ptr::null_mut();
        unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) }.unwrap();
        assert!(present.as_bool() && !dacl.is_null());
        free(sd.0);
    }

    #[test]
    fn the_administrators_sid_converts() {
        let sid = admins_sid().unwrap();
        assert!(!sid.0.is_null());
        free(sid.0);
    }

    #[test]
    fn registry_values_survive_encoding() {
        for v in [
            RegValue::Str("{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}".into()),
            RegValue::Str(String::new()),
            RegValue::Dword(0xffff_ffff),
            RegValue::Multi(vec!["a".into(), "bc".into()]),
            RegValue::Multi(vec![]),
        ] {
            let (ty, data) = encode(&v);
            assert_eq!(decode("k", ty, &data).unwrap(), v);
        }
    }

    #[test]
    fn reads_the_real_machine_without_rights() {
        // read-only: the Windows version key exists on every PC, a made-up one does not
        let sys = WinSystem::new();
        assert!(sys.reg_key_exists(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"));
        assert!(!sys.reg_key_exists(r"SOFTWARE\rustyeq-test-no-such-key"));
        assert!(matches!(sys.reg_get(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName"), Ok(Some(RegValue::Str(_)))));
        assert!(sys.reg_subkeys(r"SOFTWARE\rustyeq-test-no-such-key").unwrap().is_empty());
        let _ = is_elevated();
    }

    // The tests below change the machine (HKLM ownership, folder ACLs, Audiosrv): run them by hand, elevated.
    #[test]
    #[ignore = "needs administrator rights and changes the system: takes ownership of a device key"]
    fn takes_ownership_of_a_key() {
        let key = std::env::var("RUSTYEQ_TEST_FX_KEY").expect("set RUSTYEQ_TEST_FX_KEY to a key under HKLM");
        take_ownership(&key).unwrap();
        assert!(WinSystem::new().reg_writable(&key));
    }

    #[test]
    #[ignore = "needs administrator rights: sets the ACL of a folder"]
    fn sets_the_folder_acl() {
        let dir = std::env::temp_dir().join("rustyeq-setup-acl-test");
        std::fs::create_dir_all(&dir).unwrap();
        apply_sddl(&dir, &data_dir_sddl()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "restarts the Windows Audio service: the sound drops out for a moment"]
    fn restarts_the_audio_service() {
        restart_service(AUDIO_SERVICE).unwrap();
    }
}
