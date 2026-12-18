//! The thread that follows `tone.txt`: it loads the tone when processing starts and again whenever the folder changes,
//! hands it to the engine, and says what it did in the device's status file. The audio thread never waits for it.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use eq_dsp::{Control, Program};
use eq_setup::status_file::{self, ChainState, State, StatusFile, ToneState};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
    FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use windows::core::PCWSTR;

/// Wait this long after a change before reading: an editor or the app may still be writing.
const DEBOUNCE_MS: u32 = 20;
/// Look anyway this often, whether or not the folder said anything (it may not exist yet, or a notification be lost).
const POLL_MS: u32 = 2000;

/// What the thread needs to know, fixed when processing starts.
pub struct Params {
    /// The endpoint's id, which names the status file; None where the audio engine gave none (tests).
    pub endpoint_guid: Option<String>,
    pub rate: u32,
    pub channels: u32,
    pub chain: ChainState,
    pub data_dir: PathBuf,
    pub tone_file: PathBuf,
    pub status_dir: PathBuf,
}

struct SendHandle(HANDLE);
// SAFETY: a kernel handle is just an id, usable from any thread.
unsafe impl Send for SendHandle {}

pub struct Watcher {
    stop: HANDLE,
    thread: Option<JoinHandle<()>>,
}

// SAFETY: the event handle is a kernel object id; the join handle is only used by whoever stops the watcher.
unsafe impl Send for Watcher {}

impl Watcher {
    pub fn start(params: Params, control: Control) -> std::io::Result<Watcher> {
        // SAFETY: a manual-reset event, unnamed; closed in `stop`.
        let stop = unsafe { CreateEventW(None, true, false, None) }.map_err(std::io::Error::other)?;
        let sh = SendHandle(stop);
        let thread = std::thread::Builder::new().name("rustyeq-tone".into()).spawn(move || {
            let sh = sh;
            run(params, control, sh.0);
        });
        match thread {
            Ok(t) => Ok(Watcher { stop, thread: Some(t) }),
            Err(e) => {
                // SAFETY: the event is ours and nothing else has it.
                unsafe {
                    let _ = CloseHandle(stop);
                }
                Err(e)
            }
        }
    }

    /// Stops the thread and waits for it, which writes the `stopped` status on its way out.
    pub fn stop(&mut self) {
        if let Some(t) = self.thread.take() {
            // SAFETY: the event is open until the thread is gone.
            unsafe {
                let _ = SetEvent(self.stop);
            }
            let _ = t.join();
            // SAFETY: the thread that waited on it has ended.
            unsafe {
                let _ = CloseHandle(self.stop);
            }
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the last look at the tone file found, to tell a change from a repeat.
#[derive(PartialEq)]
enum Seen {
    Nothing,
    Missing,
    Unreadable(String),
    Bytes(Vec<u8>),
}

struct State_ {
    seen: Seen,
    tone: ToneState,
}

fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// A change notification for the folder, or None if it does not exist (yet).
fn open_notification(dir: &Path) -> Option<HANDLE> {
    let w = wide(dir);
    // SAFETY: `w` is a NUL-terminated path that outlives the call.
    unsafe {
        FindFirstChangeNotificationW(
            PCWSTR(w.as_ptr()),
            false,
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
        )
        .ok()
    }
}

/// True if the stop event was set within `ms`.
fn stopped_within(stop: HANDLE, ms: u32) -> bool {
    // SAFETY: `stop` is open for the life of the thread.
    unsafe { WaitForSingleObject(stop, ms) == WAIT_OBJECT_0 }
}

fn run(p: Params, mut control: Control, stop: HANDLE) {
    let mut st = State_ { seen: Seen::Nothing, tone: ToneState::Missing };
    let mut notif = open_notification(&p.data_dir);
    reload(&p, &mut control, &mut st);
    write_status(&p, State::Running, &st.tone);
    loop {
        let mut handles = vec![stop];
        handles.extend(notif);
        // SAFETY: the handles are open; `notif` is closed only below, by this thread.
        let r = unsafe { WaitForMultipleObjects(&handles, false, POLL_MS) };
        if r == WAIT_OBJECT_0 {
            break;
        }
        if r.0 == WAIT_OBJECT_0.0 + 1 {
            if let Some(n) = notif {
                // SAFETY: re-arms the notification we hold.
                unsafe {
                    let _ = FindNextChangeNotification(n);
                }
            }
            if stopped_within(stop, DEBOUNCE_MS) {
                break;
            }
        } else {
            // a timeout, or the wait failed (then do not spin): look anyway, and try again for the folder if it was missing
            if r != WAIT_TIMEOUT && stopped_within(stop, POLL_MS) {
                break;
            }
            if notif.is_none() {
                notif = open_notification(&p.data_dir);
            }
        }
        if reload(&p, &mut control, &mut st) {
            write_status(&p, State::Running, &st.tone);
        }
        control.collect();
    }
    if let Some(n) = notif {
        // SAFETY: ours, and not used again.
        unsafe {
            let _ = FindCloseChangeNotification(n);
        }
    }
    write_status(&p, State::Stopped, &st.tone);
}

/// Reads the tone file and, if it differs from the last look, applies it. True if the status changed.
fn reload(p: &Params, control: &mut Control, st: &mut State_) -> bool {
    let (seen, tone) = match std::fs::read(&p.tone_file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Seen::Missing, ToneState::Missing),
        Err(e) => (Seen::Unreadable(e.to_string()), ToneState::Error(e.to_string())),
        Ok(bytes) => {
            if st.seen == Seen::Bytes(bytes.clone()) {
                return false;
            }
            let tone = apply(&bytes, control);
            (Seen::Bytes(bytes), tone)
        }
    };
    if seen == st.seen {
        return false;
    }
    st.seen = seen;
    st.tone = tone;
    true
}

fn apply(bytes: &[u8], control: &mut Control) -> ToneState {
    let Ok(text) = std::str::from_utf8(bytes) else { return ToneState::Error("the tone file is not text".into()) };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match Program::parse(text) {
        Ok(program) => {
            control.set(&program);
            ToneState::Ok(bytes.len() as u64)
        }
        Err(e) => ToneState::Error(e.to_string()),
    }
}

/// `{endpoint-guid}.txt`, with anything that is not part of a GUID dropped: the name comes from the audio engine, but it
/// ends up in a path.
fn status_name(guid: &Option<String>) -> String {
    let g = guid.as_deref().unwrap_or("unknown");
    let g: String = g.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '{' | '}')).collect();
    format!("{}.txt", if g.is_empty() { "unknown" } else { &g })
}

/// Writes the status to a temporary name and renames it over the old one, so a reader never sees half of it.
fn write_status(p: &Params, state: State, tone: &ToneState) {
    let s = StatusFile {
        version: env!("CARGO_PKG_VERSION").to_string(),
        state,
        rate: p.rate,
        channels: p.channels,
        chain: p.chain.clone(),
        tone: tone.clone(),
    };
    let name = status_name(&p.endpoint_guid);
    let (tmp, dest) = (p.status_dir.join(format!("{name}.tmp")), p.status_dir.join(&name));
    if std::fs::write(&tmp, status_file::to_text(&s)).is_ok() && std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
