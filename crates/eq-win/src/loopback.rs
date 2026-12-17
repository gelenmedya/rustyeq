//! Listens to what the default output is playing (Windows' loopback capture), for showing the sound behind the curve.
//! Nothing is recorded or kept: only the last third of a second, mixed to one channel, is held in memory.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};

/// How much is kept: a little more than the spectrum looks at.
const KEEP: usize = 16384;
const BUFFER_HNS: i64 = 2_000_000;
const TICK: Duration = Duration::from_millis(8);
/// How often a paused listener looks whether it is wanted again.
const IDLE_TICK: Duration = Duration::from_millis(100);
/// With nothing playing Windows delivers no packets; after this long the last sound heard counts as gone.
const STALE: Duration = Duration::from_millis(250);

struct Heard {
    samples: VecDeque<f32>,
    last: Option<Instant>,
}

struct Shared {
    heard: Mutex<Heard>,
    rate: AtomicU32,
    stop: AtomicBool,
    paused: AtomicBool,
}

pub struct Loopback {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Loopback {
    pub fn start() -> Result<Loopback> {
        let shared = Arc::new(Shared { heard: Mutex::new(Heard { samples: VecDeque::with_capacity(KEEP), last: None }), rate: AtomicU32::new(0), stop: AtomicBool::new(false), paused: AtomicBool::new(false) });
        let (tx, rx) = mpsc::channel();
        let for_thread = shared.clone();
        let thread = std::thread::Builder::new().name("rustyeq-listen".into()).spawn(move || run(for_thread, tx))?;
        rx.recv().map_err(|_| anyhow!("the listening thread ended before it started"))??;
        Ok(Loopback { shared, thread: Some(thread) })
    }

    /// Pauses and resumes the capture. Paused, the thread wakes ten times a second and reads nothing.
    pub fn set_listening(&self, on: bool) {
        self.shared.paused.store(!on, Ordering::Relaxed);
    }

    /// The sample rate of what is heard.
    pub fn rate(&self) -> u32 {
        self.shared.rate.load(Ordering::Relaxed)
    }

    /// The newest `n` samples (fewer just after starting), or nothing when no sound has played for a moment.
    pub fn latest(&self, n: usize) -> Vec<f32> {
        let heard = self.shared.heard.lock().unwrap();
        if heard.last.is_none_or(|t| t.elapsed() > STALE) {
            return Vec::new();
        }
        heard.samples.iter().skip(heard.samples.len().saturating_sub(n)).copied().collect()
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(shared: Arc<Shared>, ready: mpsc::Sender<Result<()>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let opened = (|| -> Result<(IAudioClient, IAudioCaptureClient, usize, bool)> {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("MMDeviceEnumerator")?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).context("no default output device")?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).context("IAudioClient")?;
            // loopback listens in the format Windows mixes in; that format is 32-bit float on every current system
            let mix = client.GetMixFormat()?;
            let (rate, channels, bits) = ((*mix).nSamplesPerSec, (*mix).nChannels as usize, (*mix).wBitsPerSample);
            let started = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, BUFFER_HNS, 0, mix, None);
            CoTaskMemFree(Some(mix as *const _));
            started?;
            let capture: IAudioCaptureClient = client.GetService()?;
            shared.rate.store(rate, Ordering::Relaxed);
            Ok((client, capture, channels.max(1), bits == 32))
        })();
        let (client, capture, channels, float) = match opened {
            Ok(o) => o,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        if ready.send(Ok(())).is_err() || client.Start().is_err() {
            return;
        }
        let mut running = true;
        while !shared.stop.load(Ordering::Relaxed) {
            let wanted = !shared.paused.load(Ordering::Relaxed);
            if wanted != running {
                let _ = if wanted { client.Start() } else { client.Stop() };
                running = wanted;
            }
            if !running {
                std::thread::sleep(IDLE_TICK);
                continue;
            }
            while let Ok(frames) = capture.GetNextPacketSize()
                && frames > 0
            {
                let (mut data, mut got, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if capture.GetBuffer(&mut data, &mut got, &mut flags, None, None).is_err() {
                    break;
                }
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                {
                    let mut heard = shared.heard.lock().unwrap();
                    for f in 0..got as usize {
                        let mono = if silent {
                            0.0
                        } else if float {
                            let frame = std::slice::from_raw_parts((data as *const f32).add(f * channels), channels);
                            frame.iter().sum::<f32>() / channels as f32
                        } else {
                            let frame = std::slice::from_raw_parts((data as *const i16).add(f * channels), channels);
                            frame.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / channels as f32
                        };
                        if heard.samples.len() == KEEP {
                            heard.samples.pop_front();
                        }
                        heard.samples.push_back(mono);
                    }
                    heard.last = Some(Instant::now());
                }
                let _ = capture.ReleaseBuffer(got);
            }
            std::thread::sleep(TICK);
        }
        let _ = client.Stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::TonePlayer;

    /// Plays a quiet 1 kHz tone for a second and listens to it. Prints how strong the tone is in what was heard:
    /// 0.1 means loopback hears the sound before Equalizer APO, less (the preamp) means after.
    /// `cargo test -p eq-win --lib loopback -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_output_is_heard() {
        let listen = Loopback::start().unwrap();
        let player = TonePlayer::start().unwrap();
        player.set(Some(1000.0));
        std::thread::sleep(Duration::from_millis(1300));
        let (rate, heard) = (listen.rate() as f64, listen.latest(8192));
        assert!(heard.len() >= 4096, "only {} samples were heard", heard.len());
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in heard.iter().enumerate() {
            let ph = std::f64::consts::TAU * 1000.0 * i as f64 / rate;
            re += *v as f64 * ph.sin();
            im += *v as f64 * ph.cos();
        }
        let amp = 2.0 * re.hypot(im) / heard.len() as f64;
        println!("rate {rate}, 1 kHz tone played at 0.100, heard at {amp:.4}");
        assert!(amp > 0.01, "the tone was not heard at all");
        drop(player);
        std::thread::sleep(Duration::from_millis(600));
        assert!(listen.latest(1024).iter().all(|s| s.abs() < 0.2));
    }
}
