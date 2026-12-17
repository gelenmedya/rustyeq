//! Plays the test tones on the default output, in shared mode, so that they pass through Equalizer APO like any sound.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use eq_core::tonegen::ToneGen;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

/// The device's buffer, in 100 ns units: 100 ms, as rustyfiles' player asks for.
const BUFFER_HNS: i64 = 1_000_000;
/// How far ahead the thread fills. Short, so that a new frequency is heard at once.
const AHEAD_SECS: f32 = 0.03;
const TICK: Duration = Duration::from_millis(4);
/// On the way out: long enough for the generator's 50 ms fade to play.
const FADE_OUT: Duration = Duration::from_millis(90);
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

struct Shared {
    tone: Mutex<ToneGen>,
    stop: AtomicBool,
}

pub struct TonePlayer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl TonePlayer {
    /// Opens the default output and starts a silent stream on a thread of its own.
    pub fn start() -> Result<TonePlayer> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new().name("rustyeq-tone".into()).spawn(move || run(tx))?;
        let shared = rx.recv().map_err(|_| anyhow!("the tone thread ended before it started"))??;
        Ok(TonePlayer { shared, thread: Some(thread) })
    }

    /// A steady tone, or `None` to fade out.
    pub fn set(&self, hz: Option<f32>) {
        self.shared.tone.lock().unwrap().set(hz);
    }

    pub fn glide(&self, from_hz: f32, to_hz: f32, secs: f32) {
        self.shared.tone.lock().unwrap().glide(from_hz, to_hz, secs);
    }

    /// What is sounding now; `None` when silent.
    pub fn hz(&self) -> Option<f32> {
        self.shared.tone.lock().unwrap().hz()
    }
}

impl Drop for TonePlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Stream {
    client: IAudioClient,
    render: IAudioRenderClient,
    buffer_frames: u32,
    channels: usize,
    rate: u32,
}

unsafe fn open() -> Result<Stream> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("MMDeviceEnumerator")?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).context("no default output device")?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).context("IAudioClient")?;
        let mix = client.GetMixFormat()?;
        let (rate, channels) = ((*mix).nSamplesPerSec, (*mix).nChannels);
        CoTaskMemFree(Some(mix as *const _));
        let block = channels * 4;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * block as u32,
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, BUFFER_HNS, 0, &format, None)?;
        let buffer_frames = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        Ok(Stream { client, render, buffer_frames, channels: channels as usize, rate })
    }
}

/// Tops the device's buffer up to `AHEAD_SECS` from the generator.
unsafe fn feed(s: &Stream, tone: &Mutex<ToneGen>) -> Result<()> {
    unsafe {
        let queued = s.client.GetCurrentPadding()?;
        let ahead = (AHEAD_SECS * s.rate as f32) as u32;
        let frames = ahead.min(s.buffer_frames).saturating_sub(queued);
        if frames == 0 {
            return Ok(());
        }
        let ptr = s.render.GetBuffer(frames)?;
        let out = std::slice::from_raw_parts_mut(ptr as *mut f32, frames as usize * s.channels);
        tone.lock().unwrap().fill(out, s.channels);
        s.render.ReleaseBuffer(frames, 0)?;
        Ok(())
    }
}

fn run(ready: mpsc::Sender<Result<Arc<Shared>>>) {
    let stream = match unsafe { open() } {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let shared = Arc::new(Shared { tone: Mutex::new(ToneGen::new(stream.rate as f32)), stop: AtomicBool::new(false) });
    if ready.send(Ok(shared.clone())).is_err() {
        return;
    }
    unsafe {
        let _ = feed(&stream, &shared.tone);
        let _ = stream.client.Start();
        let mut leaving: Option<Instant> = None;
        loop {
            if leaving.is_none() && shared.stop.load(Ordering::Relaxed) {
                shared.tone.lock().unwrap().set(None);
                leaving = Some(Instant::now());
            }
            if leaving.is_some_and(|t| t.elapsed() > FADE_OUT) || feed(&stream, &shared.tone).is_err() {
                break;
            }
            std::thread::sleep(TICK);
        }
        let _ = stream.client.Stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Plays a quiet 100 Hz tone for a second on the default output: `cargo test -p eq-win --lib player -- --ignored`
    #[test]
    #[ignore]
    fn a_tone_plays_and_stops() {
        let p = TonePlayer::start().unwrap();
        assert_eq!(p.hz(), None);
        p.set(Some(100.0));
        std::thread::sleep(Duration::from_millis(900));
        assert!((p.hz().unwrap() - 100.0).abs() < 0.1);
        p.set(None);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(p.hz(), None);
    }

    /// Slides from 60 to 120 Hz in half a second: `cargo test -p eq-win --lib player -- --ignored`
    #[test]
    #[ignore]
    fn a_glide_arrives() {
        let p = TonePlayer::start().unwrap();
        p.glide(60.0, 120.0, 0.5);
        std::thread::sleep(Duration::from_millis(800));
        assert!((p.hz().unwrap() - 120.0).abs() < 0.5);
    }
}
