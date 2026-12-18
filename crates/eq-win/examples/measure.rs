//! Measures what the default output really does to a tone: plays a sine on the left channel only (amplitude 0.1) and
//! listens to the output through Windows' loopback, in stereo. Prints each channel's level at that frequency in dB
//! relative to what was played. A tone that is applied shows in the left level (the preamp, the filters); width (the
//! side filters) shows as sound on the right, which the dry signal does not have.
//!
//! `cargo run -p eq-win --example measure -- 450 1000 7000`

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// `MEASURE_AMP` plays louder, even above full scale (shared-mode float may exceed 1.0), to see what limits it.
fn amp() -> f64 {
    std::env::var("MEASURE_AMP").ok().and_then(|v| v.parse().ok()).unwrap_or(0.1)
}

fn main() -> windows::core::Result<()> {
    let freqs: Vec<f64> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let freqs = if freqs.is_empty() { vec![450.0, 1000.0, 7000.0] } else { freqs };
    for f in freqs {
        let (l, r) = unsafe { measure(f)? };
        let db = |a: f64| if a > 1e-7 { format!("{:+6.1} dB", 20.0 * (a / amp()).log10()) } else { "  silent".into() };
        println!("{f:>6} Hz   left {}   right {}", db(l), db(r));
    }
    Ok(())
}

unsafe fn measure(f: f64) -> windows::core::Result<(f64, f64)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let play: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let listen: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let mix = play.GetMixFormat()?;
        let (rate, ch) = ((*mix).nSamplesPerSec, (*mix).nChannels as usize);
        play.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, mix, None)?;
        listen.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, mix, None)?;
        CoTaskMemFree(Some(mix as *const _));
        let render: IAudioRenderClient = play.GetService()?;
        let capture: IAudioCaptureClient = listen.GetService()?;
        let size = play.GetBufferSize()?;
        let mut n: u64 = 0;
        let mut feed = || -> windows::core::Result<()> {
            let frames = size - play.GetCurrentPadding()?;
            if frames == 0 {
                return Ok(());
            }
            let p = render.GetBuffer(frames)? as *mut f32;
            let out = std::slice::from_raw_parts_mut(p, frames as usize * ch);
            for fr in out.chunks_exact_mut(ch) {
                let s = (amp() * (std::f64::consts::TAU * f * n as f64 / rate as f64).sin()) as f32;
                fr.fill(0.0);
                fr[0] = s; // left only
                n += 1;
            }
            render.ReleaseBuffer(frames, 0)
        };
        feed()?;
        play.Start()?;
        listen.Start()?;
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1800) {
            feed()?;
            while capture.GetNextPacketSize()? > 0 {
                let (mut d, mut got, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                capture.GetBuffer(&mut d, &mut got, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let data = std::slice::from_raw_parts(d as *const f32, got as usize * ch);
                // the first second settles the fades and the filters
                if start.elapsed() > Duration::from_millis(1000) {
                    for fr in data.chunks_exact(ch) {
                        left.push(if silent { 0.0 } else { fr[0] as f64 });
                        right.push(if silent { 0.0 } else { fr[1.min(ch - 1)] as f64 });
                    }
                }
                capture.ReleaseBuffer(got)?;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        play.Stop()?;
        listen.Stop()?;
        let amp = |x: &[f64]| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let ph = std::f64::consts::TAU * f * i as f64 / rate as f64;
                re += v * ph.sin();
                im += v * ph.cos();
            }
            2.0 * f64::hypot(re, im) / x.len().max(1) as f64
        };
        Ok((amp(&left), amp(&right)))
    }
}
