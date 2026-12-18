//! A short log of what the audio engine asked and what was answered (`engine.log` in the engine's folder), for the one
//! thing nothing else shows: an effect the audio engine tried and dropped. Only from control methods, never from the
//! audio thread. Kept under 256 KB: a full file starts again.

use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const MAX_BYTES: u64 = 256 * 1024;

pub(crate) fn log(msg: impl AsRef<str>) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = eq_setup::layout::data_dir().join("engine.log");
    let full = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
    let file = std::fs::OpenOptions::new().create(true).append(!full).write(true).truncate(full).open(&path);
    if let Ok(mut f) = file {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let _ = writeln!(f, "{since} pid {} {}\r", std::process::id(), msg.as_ref());
    }
}
