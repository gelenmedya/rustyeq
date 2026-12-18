//! The DLL's COM object, exercised in-process through the exports a real audio engine would use, with no registration and
//! no device: class factory, format negotiation, LockForProcess with connection descriptors, the tone watcher and its
//! status file, APOProcess on real samples, silence, the panic path, and the built DLL's headers.

use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eq_setup::status_file::{self, ChainState, State, StatusFile, ToneState};
use rustyeq_apo::media::{Fmt, media_type};
use rustyeq_apo::{DllCanUnloadNow, DllGetClassObject, FORCE_PANIC, live_objects};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOINTERFACE, S_FALSE, S_OK};
use windows::Win32::Media::Audio::Apo::*;
use windows::Win32::System::Com::{CoTaskMemFree, IClassFactory};
use windows::Win32::Foundation::{E_NOTIMPL, PROPERTYKEY};
use windows::Win32::Media::Audio::PKEY_AudioEndpoint_GUID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, IPropertyStore_Impl};
use windows::core::{GUID, HRESULT, IUnknown, Interface, implement};

const CLSID: GUID = GUID::from_u128(0x5A59A6B4_56F0_480E_B0B0_5E122F973FAE);
const RATE: u32 = 48000;
const FRAMES: usize = 480; // 10 ms, which is also the crossfade

/// The tests share the process's environment (the data dir) and the panic switch: one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

struct Env {
    _lock: MutexGuard<'static, ()>,
    dir: PathBuf,
}

impl Env {
    fn new(name: &str) -> Env {
        let lock = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rustyeq-apo-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("status")).unwrap();
        // SAFETY: tests that read or write the environment hold SERIAL.
        unsafe { std::env::set_var("RUSTYEQ_ENGINE_DATA_DIR", &dir) };
        FORCE_PANIC.store(false, std::sync::atomic::Ordering::SeqCst);
        Env { _lock: lock, dir }
    }

    fn write_tone(&self, text: &str) {
        let (tmp, dest) = (self.dir.join("tone.tmp"), self.dir.join("tone.txt"));
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, &dest).unwrap();
    }

    fn status(&self) -> Option<StatusFile> {
        // the bare Initialize of the tests gives no endpoint id, so the file is `unknown.txt`
        status_file::parse(&std::fs::read_to_string(self.dir.join("status").join("unknown.txt")).ok()?).ok()
    }

    fn wait_status(&self, what: &str, ok: impl Fn(&StatusFile) -> bool) -> StatusFile {
        let t = Instant::now();
        loop {
            if let Some(s) = self.status()
                && ok(&s)
            {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "status never said: {what}; it says {:?}", self.status());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        FORCE_PANIC.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn factory() -> IClassFactory {
    let mut p = std::ptr::null_mut();
    // SAFETY: valid pointers to a GUID and an out pointer.
    let hr = unsafe { DllGetClassObject(&CLSID, &IClassFactory::IID, &mut p) };
    assert_eq!(hr, S_OK);
    // SAFETY: the export handed over one reference.
    unsafe { IClassFactory::from_raw(p) }
}

fn create() -> IAudioProcessingObject {
    let apo: IAudioProcessingObject = unsafe { factory().CreateInstance(None::<&IUnknown>) }.unwrap();
    let init = APOInitBaseStruct { cbSize: std::mem::size_of::<APOInitBaseStruct>() as u32, clsid: CLSID };
    // SAFETY: a plain struct viewed as bytes.
    let bytes = unsafe { std::slice::from_raw_parts(&init as *const _ as *const u8, std::mem::size_of_val(&init)) };
    unsafe { apo.Initialize(bytes) }.unwrap();
    apo
}

fn stereo() -> Fmt {
    Fmt { rate: RATE, channels: 2, bits: 32, float: true, mask: 3 }
}

/// What a format question answered: the HRESULT (S_OK or S_FALSE, which the Rust wrapper would hide) and the format.
fn ask(apo: &IAudioProcessingObject, input: bool, f: Fmt) -> (HRESULT, Option<Fmt>) {
    let req = media_type(f);
    let opp = media_type(f);
    let mut out = std::ptr::null_mut();
    // SAFETY: the vtable call with valid interface pointers and an out pointer.
    let hr = unsafe {
        let vt = Interface::vtable(apo);
        let call = if input { vt.IsInputFormatSupported } else { vt.IsOutputFormatSupported };
        call(apo.as_raw(), opp.as_raw(), req.as_raw(), &mut out)
    };
    let got = (!out.is_null()).then(|| {
        // SAFETY: a returned interface pointer is ours to own.
        let t = unsafe { IAudioMediaType::from_raw(out) };
        rustyeq_apo::media::read(&t).unwrap()
    });
    (hr, got)
}

struct Conn {
    desc_in: Box<APO_CONNECTION_DESCRIPTOR>,
    desc_out: Box<APO_CONNECTION_DESCRIPTOR>,
}

fn lock(apo: &IAudioProcessingObject, f: Fmt) -> windows::core::Result<Conn> {
    let d = |t: Fmt| {
        Box::new(APO_CONNECTION_DESCRIPTOR {
            Type: APO_CONNECTION_BUFFER_TYPE_EXTERNAL,
            pBuffer: 0,
            u32MaxFrameCount: FRAMES as u32,
            pFormat: ManuallyDrop::new(Some(media_type(t))),
            u32Signature: 0x4150_4F43,
        })
    };
    let c = Conn { desc_in: d(f), desc_out: d(f) };
    let cfg = apo.cast::<IAudioProcessingObjectConfiguration>()?;
    unsafe { cfg.LockForProcess(&[&*c.desc_in as *const _], &[&*c.desc_out as *const _]) }?;
    Ok(c)
}

impl Drop for Conn {
    fn drop(&mut self) {
        // SAFETY: the formats are ours, taken out of their ManuallyDrop once.
        unsafe {
            ManuallyDrop::drop(&mut self.desc_in.pFormat);
            ManuallyDrop::drop(&mut self.desc_out.pFormat);
        }
    }
}

/// One APOProcess call, the way the audio engine does it: one property in, one out.
fn process(rt: &IAudioProcessingObjectRT, inp: &mut [f32], out: Option<&mut [f32]>, flags: APO_BUFFER_FLAGS) -> APO_CONNECTION_PROPERTY {
    let frames = inp.len() / 2;
    let pin = APO_CONNECTION_PROPERTY { pBuffer: inp.as_ptr() as usize, u32ValidFrameCount: frames as u32, u32BufferFlags: flags, u32Signature: 0x4150_4F43 };
    let out_buf = out.map_or(inp.as_ptr() as usize, |o| o.as_ptr() as usize);
    let mut pout = APO_CONNECTION_PROPERTY { pBuffer: out_buf, u32ValidFrameCount: 0, u32BufferFlags: APO_BUFFER_FLAGS(0), u32Signature: 0x4150_4F43 };
    // SAFETY: both properties and buffers outlive the call.
    let (pins, mut pouts) = ([&pin as *const APO_CONNECTION_PROPERTY], [&mut pout as *mut APO_CONNECTION_PROPERTY]);
    unsafe { rt.APOProcess(1, pins.as_ptr(), 1, pouts.as_mut_ptr()) };
    pout
}

struct Sine {
    n: u64,
    amp: f32,
}

impl Sine {
    fn fill(&mut self, buf: &mut [f32]) {
        for fr in buf.chunks_mut(2) {
            let v = self.amp * (2.0 * std::f64::consts::PI * 1000.0 * self.n as f64 / RATE as f64).sin() as f32;
            fr[0] = v;
            fr[1] = v;
            self.n += 1;
        }
    }
}

fn rms(buf: &[f32]) -> f64 {
    (buf.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / buf.len() as f64).sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

const PLUS6: &str = "rustyeq-engine 1\r\nmode normal\r\npreamp 0\r\ndesign cookbook\r\nmain PK 1000 6 1\r\n";

#[test]
fn a_class_factory_that_says_no_to_what_it_should() {
    let _env = Env::new("factory");
    let mut p = std::ptr::null_mut();
    let other = GUID::from_u128(0x12345678_1234_1234_1234_123456789abc);
    // SAFETY: valid pointers.
    unsafe {
        assert_eq!(DllGetClassObject(&other, &IClassFactory::IID, &mut p), CLASS_E_CLASSNOTAVAILABLE);
        assert!(p.is_null());
        assert!(DllGetClassObject(std::ptr::null(), &IClassFactory::IID, &mut p).is_err());
    }
    let f = factory();
    let outer: IUnknown = factory().cast().unwrap();
    let r: windows::core::Result<IAudioProcessingObject> = unsafe { f.CreateInstance(&outer) };
    assert_eq!(r.unwrap_err().code(), CLASS_E_NOAGGREGATION);
    drop((f, outer));
    assert_eq!(live_objects(), 0);
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
}

/// A controlling object as the audio engine makes one: it holds our non-delegating IUnknown and answers every other
/// interface through it, with one reference count for the whole.
#[repr(C)]
struct Outer {
    vtbl: *const windows::core::IUnknown_Vtbl,
    refs: std::sync::atomic::AtomicU32,
    inner: *mut std::ffi::c_void,
}

unsafe extern "system" fn outer_qi(this: *mut std::ffi::c_void, iid: *const GUID, out: *mut *mut std::ffi::c_void) -> HRESULT {
    // SAFETY: `this` is an `Outer`; the inner pointer is a COM IUnknown.
    unsafe {
        let o = &*(this as *const Outer);
        if *iid == IUnknown::IID {
            o.refs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *out = this;
            return S_OK;
        }
        let vt = &**(o.inner as *const *const windows::core::IUnknown_Vtbl);
        (vt.QueryInterface)(o.inner, iid, out)
    }
}

unsafe extern "system" fn outer_add_ref(this: *mut std::ffi::c_void) -> u32 {
    // SAFETY: `this` is an `Outer`.
    unsafe { (*(this as *const Outer)).refs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 }
}

unsafe extern "system" fn outer_release(this: *mut std::ffi::c_void) -> u32 {
    // SAFETY: `this` is an `Outer`; the test frees it itself, so the count only goes down here.
    unsafe { (*(this as *const Outer)).refs.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) - 1 }
}

static OUTER_VT: windows::core::IUnknown_Vtbl = windows::core::IUnknown_Vtbl { QueryInterface: outer_qi, AddRef: outer_add_ref, Release: outer_release };

/// Measured on Windows 11 (build 26300): audiodg creates effects aggregated; a factory that refused it was never loaded.
#[test]
fn the_audio_engine_can_create_it_aggregated() {
    let _env = Env::new("aggregated");
    let mut outer = Box::new(Outer { vtbl: &OUTER_VT, refs: std::sync::atomic::AtomicU32::new(1), inner: std::ptr::null_mut() });
    let outer_ptr = &mut *outer as *mut Outer as *mut std::ffi::c_void;
    // SAFETY: the outer object lives until the end of the test, longer than every pointer made from it.
    unsafe {
        let outer_unk = ManuallyDrop::new(IUnknown::from_raw(outer_ptr));
        let f = factory();
        let mut inner = std::ptr::null_mut();
        (Interface::vtable(&f).CreateInstance)(Interface::as_raw(&f), outer_unk.as_raw(), &IUnknown::IID, &mut inner).ok().unwrap();
        assert!(!inner.is_null());
        outer.inner = inner;
        // asked through the outer, an interface is ours, and its IUnknown is the outer's (COM identity)
        let apo: IAudioProcessingObject = outer_unk.cast().unwrap();
        let before = outer.refs.load(std::sync::atomic::Ordering::SeqCst);
        let rt: IAudioProcessingObjectRT = apo.cast().unwrap();
        assert_eq!(outer.refs.load(std::sync::atomic::Ordering::SeqCst), before + 1, "references are the outer's");
        let unk: IUnknown = rt.cast().unwrap();
        assert_eq!(unk.as_raw(), outer_ptr, "IUnknown from an inner interface is the controlling object");
        drop((unk, rt));
        // it works as an effect
        apo.Initialize(std::slice::from_raw_parts(
            &APOInitBaseStruct { cbSize: size_of::<APOInitBaseStruct>() as u32, clsid: GUID::zeroed() } as *const _ as *const u8,
            size_of::<APOInitBaseStruct>(),
        ))
        .unwrap();
        assert_eq!(ask(&apo, true, stereo()).0, S_OK);
        drop(apo);
        assert_eq!(outer.refs.load(std::sync::atomic::Ordering::SeqCst), 1, "every interface reference went back to the outer");
        // the outer lets go of the inner object: it is gone
        let vt = &**(inner as *const *const windows::core::IUnknown_Vtbl);
        assert_eq!((vt.Release)(inner), 0);
        drop(f);
    }
    assert_eq!(live_objects(), 0);
}

#[test]
fn the_object_answers_its_interfaces_and_counts_itself() {
    let _env = Env::new("com");
    let apo = create();
    assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE, "an object is alive");
    apo.cast::<IAudioProcessingObjectRT>().unwrap();
    apo.cast::<IAudioProcessingObjectConfiguration>().unwrap();
    apo.cast::<IAudioSystemEffects>().unwrap();
    apo.cast::<IAudioSystemEffects2>().unwrap();
    assert_eq!(apo.cast::<IAudioProcessingObjectVBR>().unwrap_err().code(), E_NOINTERFACE);
    // the same object whichever interface it is asked through
    let a: IUnknown = apo.cast().unwrap();
    let b: IUnknown = apo.cast::<IAudioProcessingObjectRT>().unwrap().cast().unwrap();
    assert_eq!(a.as_raw(), b.as_raw());

    // registration properties, as the engine reads them
    let p = unsafe { apo.GetRegistrationProperties() }.unwrap();
    let r = unsafe { *p };
    assert_eq!(r.clsid, CLSID);
    assert_eq!(r.Flags.0, 1 | 2 | 4 | 8);
    assert_eq!((r.u32MinInputConnections, r.u32MaxInputConnections, r.u32MinOutputConnections, r.u32MaxOutputConnections), (1, 1, 1, 1));
    assert_eq!((r.u32NumAPOInterfaces, r.iidAPOInterfaceList[0]), (1, IAudioProcessingObject::IID));
    let name = String::from_utf16_lossy(&r.szFriendlyName[..14]);
    assert_eq!(name, "rustyeq engine");
    unsafe { CoTaskMemFree(Some(p as *const _)) };
    assert_eq!(unsafe { apo.GetLatency() }.unwrap(), 0);

    // a second Initialize is refused
    let init = APOInitBaseStruct { cbSize: 20, clsid: CLSID };
    let bytes = unsafe { std::slice::from_raw_parts(&init as *const _ as *const u8, 20) };
    assert_eq!(unsafe { apo.Initialize(bytes) }.unwrap_err().code(), APOERR_ALREADY_INITIALIZED);
    drop((a, b, apo));
    assert_eq!(live_objects(), 0);
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
}

#[test]
fn formats_float32_is_taken_and_anything_else_gets_a_float32_suggestion() {
    let _env = Env::new("formats");
    let apo = create();
    for input in [true, false] {
        let (hr, got) = ask(&apo, input, stereo());
        assert_eq!(hr, S_OK);
        assert_eq!(got, Some(stereo()));

        let int16 = Fmt { bits: 16, float: false, ..stereo() };
        let (hr, got) = ask(&apo, input, int16);
        assert_eq!(hr, S_FALSE);
        assert_eq!(got, Some(stereo()), "float32, same rate and channels");

        let six = Fmt { rate: 44100, channels: 6, bits: 24, float: false, mask: 0x3F };
        let (hr, got) = ask(&apo, input, six);
        assert_eq!(hr, S_FALSE);
        assert_eq!(got, Some(Fmt { rate: 44100, channels: 6, bits: 32, float: true, mask: 0x3F }));

        // 64-bit float is not float32 either
        let f64fmt = Fmt { bits: 64, ..stereo() };
        assert_eq!(ask(&apo, input, f64fmt).0, S_FALSE);

        // more channels than the engine runs: no suggestion to make
        let many = Fmt { channels: 33, ..stereo() };
        let (hr, got) = ask(&apo, input, many);
        assert_eq!((hr, got), (APOERR_FORMAT_NOT_SUPPORTED, None));
    }
}

#[test]
fn lock_refuses_what_it_cannot_process() {
    let _env = Env::new("lockbad");
    let apo = create();
    let int16 = Fmt { bits: 16, float: false, ..stereo() };
    assert_eq!(lock(&apo, int16).err().map(|e| e.code()), Some(APOERR_FORMAT_NOT_SUPPORTED));
    let cfg = apo.cast::<IAudioProcessingObjectConfiguration>().unwrap();
    assert_eq!(unsafe { cfg.LockForProcess(&[], &[]) }.unwrap_err().code(), APOERR_NUM_CONNECTIONS_INVALID);
    // unlocking what was never locked is harmless
    unsafe { cfg.UnlockForProcess() }.unwrap();
}

#[test]
fn a_tone_written_to_the_folder_is_applied_and_heard() {
    let env = Env::new("tone");
    let apo = create();
    let rt = apo.cast::<IAudioProcessingObjectRT>().unwrap();
    let cfg = apo.cast::<IAudioProcessingObjectConfiguration>().unwrap();
    let conn = lock(&apo, stereo()).unwrap();
    assert_eq!(unsafe { apo.GetInputChannelCount() }.unwrap(), 2);

    // no tone.txt yet: the status says so, and the sound is untouched, bit for bit
    let s = env.wait_status("running, tone missing", |s| s.state == State::Running && s.tone == ToneState::Missing);
    assert_eq!((s.rate, s.channels, s.chain), (RATE, 2, ChainState::None));
    assert_eq!(s.version, env!("CARGO_PKG_VERSION"));
    let mut sine = Sine { n: 0, amp: 0.25 };
    let mut buf = vec![0.0f32; FRAMES * 2];
    sine.fill(&mut buf);
    let orig = buf.clone();
    let out = process(&rt, &mut buf, None, BUFFER_VALID);
    assert_eq!((out.u32ValidFrameCount, out.u32BufferFlags), (FRAMES as u32, BUFFER_VALID));
    assert_eq!(buf, orig);

    // a tone with a +6 dB peak at 1 kHz
    env.write_tone(PLUS6);
    let s = env.wait_status("tone ok", |s| matches!(s.tone, ToneState::Ok(_)));
    assert_eq!(s.tone, ToneState::Ok(PLUS6.len() as u64));
    // the first buffers carry the 10 ms crossfade; measure well after it
    let (mut src, mut got) = (vec![], vec![]);
    for _ in 0..12 {
        let mut b = vec![0.0f32; FRAMES * 2];
        sine.fill(&mut b);
        src = b.clone();
        let o = process(&rt, &mut b, None, BUFFER_VALID);
        assert_eq!((o.u32ValidFrameCount, o.u32BufferFlags), (FRAMES as u32, BUFFER_VALID));
        got = b;
    }
    let gain = db(rms(&got) / rms(&src));
    assert!((gain - 6.0).abs() < 0.05, "gain at 1 kHz {gain:.3} dB, wanted 6.0");
    // and in a separate output buffer, with the same result (the audio engine may not run us in place)
    let mut src2 = vec![0.0f32; FRAMES * 2];
    sine.fill(&mut src2);
    let keep = src2.clone();
    let mut dst = vec![0.0f32; FRAMES * 2];
    let o = process(&rt, &mut src2, Some(&mut dst), BUFFER_VALID);
    assert_eq!(o.u32ValidFrameCount, FRAMES as u32);
    assert_eq!(src2, keep, "the input is left alone");
    let gain = db(rms(&dst) / rms(&keep));
    assert!((gain - 6.0).abs() < 0.05, "separate buffers: {gain:.3} dB");

    // silence: passed on silent, and left alone (the buffer holds a marker that must survive)
    let mut quiet = vec![0.123f32; FRAMES * 2];
    let o = process(&rt, &mut quiet, None, BUFFER_SILENT);
    assert_eq!((o.u32ValidFrameCount, o.u32BufferFlags), (FRAMES as u32, BUFFER_SILENT));
    assert!(quiet.iter().all(|&v| v == 0.123));
    // a change of tone arriving during silence is still faded in: that buffer is made real zeros and marked valid
    let minus3 = "rustyeq-engine 1\nmode normal\npreamp -3\n";
    env.write_tone(minus3);
    env.wait_status("second tone", |s| s.tone == ToneState::Ok(minus3.len() as u64));
    let mut quiet = vec![0.5f32; FRAMES * 2];
    let o = process(&rt, &mut quiet, None, BUFFER_SILENT);
    assert_eq!(o.u32BufferFlags, BUFFER_VALID);
    assert!(quiet.iter().all(|&v| v == 0.0), "silence in, silence out");
    let mut quiet = vec![0.5f32; FRAMES * 2];
    let o = process(&rt, &mut quiet, None, BUFFER_SILENT);
    assert_eq!(o.u32BufferFlags, BUFFER_SILENT, "settled again");

    // a tone that cannot be read is named in the status, and the sound goes on as it was
    env.write_tone("rustyeq-engine 1\nmain PK 1000 oops 1\n");
    let s = env.wait_status("tone error", |s| matches!(s.tone, ToneState::Error(_)));
    let ToneState::Error(msg) = s.tone else { unreachable!() };
    assert!(msg.contains("oops"), "{msg}");
    let mut b = vec![0.0f32; FRAMES * 2];
    for _ in 0..4 {
        sine.fill(&mut b);
        process(&rt, &mut b, None, BUFFER_VALID);
    }
    sine.fill(&mut b);
    let src = b.clone();
    process(&rt, &mut b, None, BUFFER_VALID);
    let gain = db(rms(&b) / rms(&src));
    assert!((gain + 3.0).abs() < 0.05, "still the -3 dB preamp tone: {gain:.3} dB");

    // unlock stops the thread: the status says stopped, and later changes are not followed
    unsafe { cfg.UnlockForProcess() }.unwrap();
    let s = env.status().unwrap();
    assert_eq!(s.state, State::Stopped);
    assert!(matches!(s.tone, ToneState::Error(_)));
    env.write_tone(PLUS6);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(env.status().unwrap(), s, "nothing is watching any more");
    drop(conn);

    // it can be locked again, and then it follows the folder again
    let conn = lock(&apo, stereo()).unwrap();
    env.wait_status("running again with the plus 6 tone", |s| s.state == State::Running && s.tone == ToneState::Ok(PLUS6.len() as u64));
    unsafe { cfg.UnlockForProcess() }.unwrap();
    drop(conn);
}

#[test]
fn a_panic_in_the_sound_path_becomes_a_pass_through() {
    let env = Env::new("panic");
    let apo = create();
    let rt = apo.cast::<IAudioProcessingObjectRT>().unwrap();
    let cfg = apo.cast::<IAudioProcessingObjectConfiguration>().unwrap();
    let _conn = lock(&apo, stereo()).unwrap();
    env.write_tone(PLUS6);
    env.wait_status("tone ok", |s| matches!(s.tone, ToneState::Ok(_)));
    let mut sine = Sine { n: 0, amp: 0.25 };
    let mut b = vec![0.0f32; FRAMES * 2];
    for _ in 0..4 {
        sine.fill(&mut b);
        process(&rt, &mut b, None, BUFFER_VALID);
    }

    FORCE_PANIC.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut src = vec![0.0f32; FRAMES * 2];
    sine.fill(&mut src);
    let mut dst = vec![9.0f32; FRAMES * 2];
    let o = process(&rt, &mut src, Some(&mut dst), BUFFER_VALID);
    assert_eq!((o.u32ValidFrameCount, o.u32BufferFlags), (FRAMES as u32, BUFFER_VALID));
    assert_eq!(dst, src, "the input came out as it went in");

    // and it stays that way for the life of the instance, even with the cause gone
    FORCE_PANIC.store(false, std::sync::atomic::Ordering::SeqCst);
    sine.fill(&mut src);
    let mut dst = vec![9.0f32; FRAMES * 2];
    process(&rt, &mut src, Some(&mut dst), BUFFER_VALID);
    assert_eq!(dst, src);
    // in place it is simply left alone
    let keep = src.clone();
    process(&rt, &mut src, None, BUFFER_VALID);
    assert_eq!(src, keep);
    unsafe { cfg.UnlockForProcess() }.unwrap();
}

/// A PROPVARIANT of type VT_LPWSTR, made the way Windows makes one: the string in CoTaskMem, freed by PropVariantClear.
fn lpwstr(s: &str) -> PROPVARIANT {
    let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: a fresh block of the right size, filled from `w`; the PROPVARIANT owns it from then on.
    unsafe {
        let p = windows::Win32::System::Com::CoTaskMemAlloc(w.len() * 2) as *mut u16;
        std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
        let mut pv = PROPVARIANT::default();
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = windows::Win32::System::Variant::VT_LPWSTR;
        inner.Anonymous.pwszVal = windows::core::PWSTR(p);
        pv
    }
}

/// The endpoint's property store as the audio engine gives it to Initialize: it holds the endpoint's id.
#[implement(IPropertyStore)]
struct FakeStore(&'static str);

impl IPropertyStore_Impl for FakeStore_Impl {
    fn GetCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
    fn GetAt(&self, _: u32, _: *mut PROPERTYKEY) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetValue(&self, key: *const PROPERTYKEY) -> windows::core::Result<PROPVARIANT> {
        let k = unsafe { *key };
        if k.fmtid == PKEY_AudioEndpoint_GUID.fmtid && k.pid == PKEY_AudioEndpoint_GUID.pid { Ok(lpwstr(self.0)) } else { Ok(PROPVARIANT::default()) }
    }
    fn SetValue(&self, _: *const PROPERTYKEY, _: *const PROPVARIANT) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

#[test]
fn the_endpoint_id_from_the_property_store_names_the_status_file() {
    let env = Env::new("endpoint");
    let guid = "{11111111-2222-3333-4444-555555555555}";
    let store: IPropertyStore = FakeStore(guid).into();
    let mut init = APOInitSystemEffects {
        APOInit: APOInitBaseStruct { cbSize: std::mem::size_of::<APOInitSystemEffects>() as u32, clsid: CLSID },
        pAPOEndpointProperties: ManuallyDrop::new(Some(store)),
        ..Default::default()
    };
    // SAFETY: a plain struct viewed as bytes, as the audio engine hands it over.
    let bytes = unsafe { std::slice::from_raw_parts(&init as *const _ as *const u8, std::mem::size_of_val(&init)) };
    let apo: IAudioProcessingObject = unsafe { factory().CreateInstance(None::<&IUnknown>) }.unwrap();
    unsafe { apo.Initialize(bytes) }.unwrap();
    let conn = lock(&apo, stereo()).unwrap();
    let file = env.dir.join("status").join(format!("{guid}.txt"));
    let t = Instant::now();
    while !file.exists() {
        assert!(t.elapsed() < Duration::from_secs(5), "no {}", file.display());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!env.dir.join("status").join("unknown.txt").exists());
    let cfg = apo.cast::<IAudioProcessingObjectConfiguration>().unwrap();
    unsafe { cfg.UnlockForProcess() }.unwrap();
    let s = status_file::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((s.state, s.chain), (State::Stopped, ChainState::None), "no Chain recorded for that device in HKLM");
    // no leftovers from the write-and-rename
    let names: Vec<_> = std::fs::read_dir(env.dir.join("status")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    drop(conn);
    unsafe { ManuallyDrop::drop(&mut init.pAPOEndpointProperties) };
}

// ---- the built DLL -------------------------------------------------------------------------------------------------

/// The most recently built DLL of the workspace's target folder (cargo may keep test executables elsewhere, so the test
/// exe's own location says nothing).
fn dll_path() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("target"));
    ["debug", "release"]
        .iter()
        .map(|p| target.join(p).join("rustyeq_apo.dll"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max()
        .map(|(_, p)| p)
        .expect("no rustyeq_apo.dll in the target folder: build the crate first")
}

struct Pe<'a> {
    b: &'a [u8],
    sections: Vec<(u32, u32, u32)>, // virtual address, virtual size, raw offset
    dirs: Vec<(u32, u32)>,
}

fn u16_at(b: &[u8], o: usize) -> u32 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) as u32
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

impl<'a> Pe<'a> {
    fn parse(b: &'a [u8]) -> Pe<'a> {
        assert_eq!(&b[..2], b"MZ");
        let pe = u32_at(b, 0x3c) as usize;
        assert_eq!(&b[pe..pe + 4], b"PE\0\0");
        let nsec = u16_at(b, pe + 6) as usize;
        let opt_size = u16_at(b, pe + 20) as usize;
        let opt = pe + 24;
        assert_eq!(u16_at(b, opt), 0x20b, "PE32+");
        let ndirs = u32_at(b, opt + 108) as usize;
        let dirs = (0..ndirs.min(16)).map(|i| (u32_at(b, opt + 112 + i * 8), u32_at(b, opt + 116 + i * 8))).collect();
        let sec0 = opt + opt_size;
        let sections = (0..nsec)
            .map(|i| {
                let s = sec0 + i * 40;
                (u32_at(b, s + 12), u32_at(b, s + 8).max(u32_at(b, s + 16)), u32_at(b, s + 20))
            })
            .collect();
        Pe { b, sections, dirs }
    }

    fn off(&self, rva: u32) -> usize {
        let (va, _, raw) = *self.sections.iter().find(|(va, size, _)| rva >= *va && rva < va + size).expect("rva in a section");
        (rva - va + raw) as usize
    }

    fn cstr(&self, rva: u32) -> String {
        let o = self.off(rva);
        let end = self.b[o..].iter().position(|&c| c == 0).unwrap();
        String::from_utf8_lossy(&self.b[o..o + end]).into_owned()
    }

    fn imports(&self) -> Vec<String> {
        let (rva, _) = self.dirs[1];
        let mut v = vec![];
        if rva == 0 {
            return v;
        }
        let mut o = self.off(rva);
        while u32_at(self.b, o + 12) != 0 {
            v.push(self.cstr(u32_at(self.b, o + 12)).to_lowercase());
            o += 20;
        }
        v
    }

    fn exports(&self) -> Vec<String> {
        let (rva, _) = self.dirs[0];
        let o = self.off(rva);
        let (n, names) = (u32_at(self.b, o + 24) as usize, self.off(u32_at(self.b, o + 32)));
        (0..n).map(|i| self.cstr(u32_at(self.b, names + i * 4))).collect()
    }

    /// The ids of the resource types in the top level of the resource directory (24 is RT_MANIFEST).
    fn resource_types(&self) -> Vec<u32> {
        let (rva, size) = self.dirs[2];
        if rva == 0 || size == 0 {
            return vec![];
        }
        let o = self.off(rva);
        let (named, ids) = (u16_at(self.b, o + 12) as usize, u16_at(self.b, o + 14) as usize);
        (0..named + ids).filter(|&i| i >= named).map(|i| u32_at(self.b, o + 16 + i * 8)).collect()
    }
}

#[test]
fn the_built_dll_has_no_manifest_and_only_expected_imports() {
    let path = dll_path();
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let pe = Pe::parse(&bytes);
    let imports = pe.imports();
    println!("{} imports: {imports:?}", path.display());
    let res = pe.resource_types();
    println!("resource types: {res:?}");
    assert!(!res.contains(&24), "an embedded manifest: audiodg would apply it to the whole process's activation context");
    let exports = pe.exports();
    println!("exports: {exports:?}");
    for name in ["DllGetClassObject", "DllCanUnloadNow", "DllRegisterServer", "DllUnregisterServer"] {
        assert!(exports.iter().any(|e| e == name), "{name} is not exported");
    }
    // the system DLLs every Windows has; nothing from a runtime that is not part of the OS (the C runtime is linked in)
    let allowed = |m: &str| {
        m.starts_with("api-ms-win-") || ["kernel32.dll", "advapi32.dll", "ole32.dll", "ntdll.dll", "combase.dll", "bcryptprimitives.dll", "oleaut32.dll", "propsys.dll"].contains(&m)
    };
    let bad: Vec<_> = imports.iter().filter(|m| !allowed(m)).collect();
    assert!(bad.is_empty(), "unexpected imports: {bad:?}");
    assert!(!imports.iter().any(|m| m.contains("vcruntime") || m.contains("msvcp") || m.starts_with("api-ms-win-crt")), "the C runtime must be static");
}
