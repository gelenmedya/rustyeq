//! Compares rustyeq's engine and Equalizer APO on whatever music is playing: switches the tone between the two every 1.5 s
//! (the engine's tone file and Equalizer APO's include, as the app writes them), listens to the output through loopback,
//! and averages each engine's spectrum over its own stretches, in third-octave bands, for the mid (L+R) and the side
//! (L-R, the width). The music differs from stretch to stretch but falls evenly on both sides, so what remains in the
//! average difference is the engines'. Puts the engine's state back at the end.
//!
//! Run while music plays and the engine plays the tone (the app's choice "rustyeq's engine"):
//! `cargo run --release -p eq-win --example compare -- 40`   (seconds)

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

const TONE: &str = r"C:\ProgramData\rustyeq\engine\tone.txt";
const APO: &str = r"C:\Program Files\EqualizerAPO\config\rustyeq.txt";
const STRETCH: f64 = 1.5;
/// After a switch: the files are read, the fades run, the loopback buffer still holds the old sound.
const SKIP: f64 = 0.3;
const N: usize = 4096;

fn main() -> windows::core::Result<()> {
    let secs: f64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(40.0);
    // the engine's tone: the file, or (when Equalizer APO plays and the file is flat) the one named second on the line
    let (was_tone, was_apo) = (std::fs::read_to_string(TONE).expect("the engine's tone file"), std::fs::read_to_string(APO).expect("Equalizer APO's rustyeq.txt"));
    let own_tone = match std::env::args().nth(2) {
        Some(p) => std::fs::read_to_string(p).expect("the engine tone file named"),
        None => was_tone.clone(),
    };
    assert!(own_tone.contains("mode normal"), "the engine's tone is flat here: name a tone file second");
    let apo_apo = was_apo.replace("Stage: post-mix\r\n", "");
    let own_apo = {
        let (h, r) = apo_apo.split_once("\r\n").unwrap();
        format!("{h}\r\nStage: post-mix\r\n{r}")
    };
    let flat = "rustyeq-engine 1\r\nmode flat\r\n";
    // `COMPARE_AA=1`: both halves are the engine, to see how far apart the method puts two identical sides
    let aa = std::env::var_os("COMPARE_AA").is_some();
    let set = |own: bool| {
        let own = own || aa;
        let _ = std::fs::write(TONE, if own { &own_tone } else { flat });
        let _ = std::fs::write(APO, if own { &own_apo } else { &apo_apo });
    };
    let result = unsafe { run(secs, &set) };
    // as it was
    let _ = std::fs::write(TONE, &was_tone);
    let _ = std::fs::write(APO, &was_apo);
    let (rate, bands) = result?;
    let centres: Vec<f64> = (0..31).map(|i| 20.0 * 2f64.powf(i as f64 / 3.0)).collect();
    println!("{:>8}  {:>22}  {:>22}", "", "mid (L+R): own  apo  diff", "side (L-R): own  apo  diff");
    for (b, c) in centres.iter().enumerate() {
        let db = |p: f64| 10.0 * p.max(1e-20).log10();
        let (om, am, os, as_) = (db(bands[0][0][b]), db(bands[1][0][b]), db(bands[0][1][b]), db(bands[1][1][b]));
        println!("{c:>6.0} Hz  {om:>7.1} {am:>6.1} {:>+6.2}   {os:>7.1} {as_:>6.1} {:>+6.2}", om - am, os - as_);
    }
    println!("rate {rate}; positive diff: rustyeq's engine louder in that band");
    Ok(())
}

/// [mode own/apo][mid/side][band] mean power.
type Bands = [[Vec<f64>; 2]; 2];

unsafe fn run(secs: f64, set: &dyn Fn(bool)) -> windows::core::Result<(u32, Bands)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let mix = client.GetMixFormat()?;
        let (rate, ch) = ((*mix).nSamplesPerSec, (*mix).nChannels as usize);
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, mix, None)?;
        CoTaskMemFree(Some(mix as *const _));
        let capture: IAudioCaptureClient = client.GetService()?;
        let mut sums: Bands = Default::default();
        let mut counts = [0usize; 2];
        for m in &mut sums {
            for v in m.iter_mut() {
                *v = vec![0.0; 31];
            }
        }
        let window: Vec<f32> = (0..N).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos()) as f32).collect();
        let (mut mid, mut side) = (Vec::new(), Vec::new());
        let mut own = true;
        let (mut packets, mut silent_packets, mut peak) = (0usize, 0usize, 0f32);
        set(own);
        let mut stretch_start = Instant::now();
        client.Start()?;
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < secs {
            if stretch_start.elapsed().as_secs_f64() >= STRETCH {
                own = !own;
                set(own);
                stretch_start = Instant::now();
                mid.clear();
                side.clear();
            }
            while capture.GetNextPacketSize()? > 0 {
                let (mut d, mut got, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                capture.GetBuffer(&mut d, &mut got, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                packets += 1;
                silent_packets += silent as usize;
                if !silent {
                    let data = std::slice::from_raw_parts(d as *const f32, got as usize * ch);
                    peak = data.iter().fold(peak, |p, v| p.max(v.abs()));
                }
                if !silent && stretch_start.elapsed().as_secs_f64() > SKIP {
                    let data = std::slice::from_raw_parts(d as *const f32, got as usize * ch);
                    for fr in data.chunks_exact(ch) {
                        mid.push(0.5 * (fr[0] + fr[1]));
                        side.push(0.5 * (fr[0] - fr[1]));
                    }
                }
                capture.ReleaseBuffer(got)?;
                while mid.len() >= N {
                    let k = own as usize ^ 1; // 0: own, 1: apo
                    for (j, sig) in [&mid, &side].into_iter().enumerate() {
                        let mut re: Vec<f32> = sig[..N].iter().zip(&window).map(|(a, w)| a * w).collect();
                        let mut im = vec![0.0f32; N];
                        eq_core::spectrum::fft(&mut re, &mut im);
                        for (bin, (r, i)) in re.iter().zip(&im).enumerate().take(N / 2).skip(1) {
                            let f = bin as f64 * rate as f64 / N as f64;
                            let b = (3.0 * (f / 20.0).log2()).round();
                            if (0.0..31.0).contains(&b) {
                                sums[k][j][b as usize] += (*r as f64).powi(2) + (*i as f64).powi(2);
                            }
                        }
                    }
                    counts[k] += 1;
                    mid.drain(..N / 2);
                    side.drain(..N / 2);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        client.Stop()?;
        for k in 0..2 {
            for j in 0..2 {
                for v in sums[k][j].iter_mut() {
                    *v /= counts[k].max(1) as f64;
                }
            }
        }
        eprintln!("packets {packets}, silent {silent_packets}, peak {peak:.3}; windows: own {} apo {}", counts[0], counts[1]);
        Ok((rate, sums))
    }
}
