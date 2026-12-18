//! The rustyeq engine as a Windows Audio Processing Object: a COM DLL that the audio engine (audiodg.exe) loads for an
//! output device and runs on everything the device plays. The sound path is `eq-dsp`; this crate is the COM class
//! (`apo`), the formats it speaks (`media`), the thread that follows the tone file and writes the status file
//! (`watcher`), and the registry bits (`registry`). Contract: docs/ENGINE.md.
//!
//! Every exported function and COM method runs inside `catch_unwind`. That only helps in a build that unwinds: the
//! workspace's release profile has `panic = "abort"`, under which a panic ends audiodg.exe; build the DLL with
//! `panic = "unwind"`, which needs its own profile (a package cannot override `panic`).

#![allow(linker_messages)] // LNK4104 on the four Dll* exports: they are exported by name, which is what COM needs

pub mod apo;
mod diag;
pub mod media;
mod registry;
mod watcher;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE, S_OK};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

pub use apo::FORCE_PANIC;

/// Live COM objects (the APO instances and class factories), for `DllCanUnloadNow`.
static OBJECTS: AtomicUsize = AtomicUsize::new(0);
/// `IClassFactory::LockServer` locks.
static LOCKS: AtomicUsize = AtomicUsize::new(0);

/// Counts one live object for as long as it is held.
pub(crate) struct ObjectCount;

impl ObjectCount {
    pub(crate) fn new() -> ObjectCount {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        ObjectCount
    }
}

impl Drop for ObjectCount {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How many COM objects of this DLL are alive; tests use it to see that everything was released.
pub fn live_objects() -> usize {
    OBJECTS.load(Ordering::SeqCst)
}

#[implement(IClassFactory)]
struct Factory {
    _count: ObjectCount,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: both pointers were checked.
        unsafe { *ppv = std::ptr::null_mut() };
        // The audio engine creates every effect aggregated, inside an object of its own: refusing that (as a plain COM
        // class may) makes it drop the effect without a word. Aggregated, only IUnknown may be asked for, and what is
        // handed back is the non-delegating one.
        let outer_raw = outer.as_ref().map_or(std::ptr::null_mut(), |o| o.as_raw());
        // SAFETY: `riid` was checked.
        diag::log(format!("CreateInstance aggregated={} riid={:?}", !outer_raw.is_null(), unsafe { *riid }));
        // SAFETY: `riid` was checked.
        if !outer_raw.is_null() && unsafe { *riid } != IUnknown::IID {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let hr = catch_unwind(AssertUnwindSafe(|| {
            let a = apo::Apo::create(outer_raw);
            // SAFETY: `a` is the new object, held once by us; the query takes its own reference for the caller.
            unsafe {
                if !outer_raw.is_null() {
                    *ppv = apo::inner_unknown(a); // our one reference goes to the caller
                    return S_OK;
                }
                let hr = apo::query_interface(a, riid, ppv);
                apo::release(a);
                hr
            }
        }))
        .unwrap_or(E_FAIL);
        hr.ok()
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = LOCKS.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        }
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers (or null, which is answered with `E_POINTER`).
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: checked above.
        unsafe {
            *ppv = std::ptr::null_mut();
            if *rclsid != apo::CLSID {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let factory: IClassFactory = Factory { _count: ObjectCount::new() }.into();
            factory.query(riid, ppv)
        }
    }))
    .unwrap_or(E_FAIL)
}

/// # Safety
/// Takes no arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    // a panic here cannot happen; if it did, "not now" is the safe answer
    catch_unwind(|| if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0 { S_OK } else { S_FALSE })
        .unwrap_or(S_FALSE)
}

/// Writes the COM class and the AudioEngine record under HKLM (administrator). Registers no device.
///
/// # Safety
/// Takes no arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    catch_unwind(|| match registry::register() {
        Ok(()) => S_OK,
        Err(h) => h,
    })
    .unwrap_or(E_FAIL)
}

/// Removes what `DllRegisterServer` wrote. Touches no device.
///
/// # Safety
/// Takes no arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    catch_unwind(|| match registry::unregister() {
        Ok(()) => S_OK,
        Err(h) => h,
    })
    .unwrap_or(E_FAIL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clsid_constant_is_the_layout_one() {
        assert_eq!(registry::parse_guid(eq_setup::layout::APO_CLSID), Some(apo::CLSID));
    }

    #[test]
    fn reads_a_registry_string_read_only() {
        let v = registry::read_hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName").unwrap();
        assert!(v.starts_with("Windows"), "{v}");
        assert_eq!(registry::read_hklm_string(r"SOFTWARE\rustyeq\no such key", "x"), None);
        assert_eq!(registry::read_chain("{00000000-0000-0000-0000-000000000000}"), None);
    }

    #[test]
    fn guids_parse_with_or_without_braces() {
        let g = registry::parse_guid("{62DC1A93-AE24-464C-A43E-452F824C4250}").unwrap();
        assert_eq!(g, GUID::from_u128(0x62DC1A93_AE24_464C_A43E_452F824C4250));
        assert_eq!(registry::parse_guid("62dc1a93-ae24-464c-a43e-452f824c4250"), Some(g));
        assert_eq!(registry::parse_guid(""), None);
    }
}
