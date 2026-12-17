//! Measuring what Equalizer APO really does, with the `Benchmark.exe` it ships: only for tests on a machine that has it.
//! `Benchmark.exe` reads the live `config.txt` and has no option for another one, so a test swaps the live config for a
//! few seconds under a guard that puts everything back.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::apo::{Apo, BACKUP_FILE, TONE_FILE};

const RATE: u32 = 48000;
const TONE_SECS: u32 = 2;

fn run(apo: &Apo, args: &[&str]) -> Result<String> {
    let out = Command::new(apo.install.join("Benchmark.exe")).args(args).arg("--nopause").output().context("Benchmark.exe")?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The dB figure in `Max output level: 0.917894 (-0.744150 dB)`.
fn max_output_db(stdout: &str) -> Result<f64> {
    let line = stdout.lines().find(|l| l.contains("Max output level")).context("no 'Max output level' line")?;
    let db = line.rsplit('(').next().and_then(|s| s.split(" dB").next()).context("no dB figure")?.trim();
    if db.starts_with("-inf") { Ok(f64::NEG_INFINITY) } else { db.parse().with_context(|| format!("not a number: {db}")) }
}

/// The level, in dB relative to full scale, that a full-scale sweep from 10 Hz to 20 kHz reaches after the live config.
pub fn sweep_peak_db(apo: &Apo) -> Result<f64> {
    max_output_db(&run(apo, &["-f", "10", "-t", "20000", "-l", "30", "-r", "48000"])?)
}

fn write_tone_wav(path: &Path, hz: f64, left: f32, right: f32) -> Result<()> {
    let frames = RATE * TONE_SECS;
    let mut data = Vec::with_capacity(frames as usize * 8);
    for i in 0..frames {
        let s = (std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin() as f32;
        data.extend_from_slice(&(left * s).to_le_bytes());
        data.extend_from_slice(&(right * s).to_le_bytes());
    }
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 8).to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(&32u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    Ok(std::fs::write(path, wav)?)
}

/// Each channel's samples from a 16-bit PCM or 32-bit float WAV.
fn read_wav(path: &Path) -> Result<(u32, Vec<Vec<f32>>)> {
    let b = std::fs::read(path)?;
    let u16_at = |p: usize| u16::from_le_bytes([b[p], b[p + 1]]);
    let u32_at = |p: usize| u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
    let (mut p, mut fmt) = (12, None);
    while p + 8 <= b.len() {
        let (id, len) = (&b[p..p + 4], u32_at(p + 4) as usize);
        if id == b"fmt " {
            fmt = Some((u16_at(p + 8), u16_at(p + 10) as usize, u32_at(p + 12), u16_at(p + 22) as usize));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = fmt.context("data before fmt")?;
            let bytes = &b[p + 8..(p + 8 + len).min(b.len())];
            let mut out = vec![Vec::new(); channels];
            for (i, s) in bytes.chunks_exact(bits / 8).enumerate() {
                out[i % channels].push(match (tag, bits) {
                    (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                    (3, 32) | (0xFFFE, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                    _ => bail!("unsupported WAV: tag {tag}, {bits} bits"),
                });
            }
            return Ok((rate, out));
        }
        p += 8 + len + (len & 1);
    }
    bail!("no data chunk")
}

/// How strong a tone of `hz` is in the second half of the samples (the first half is left to the filters to settle).
fn amplitude(samples: &[f32], hz: f64, rate: u32) -> f32 {
    let (mut re, mut im, mut n) = (0.0f64, 0.0f64, 0u32);
    for (i, v) in samples.iter().enumerate().skip(samples.len() / 2) {
        let ph = std::f64::consts::TAU * hz * i as f64 / rate as f64;
        re += *v as f64 * ph.sin();
        im += *v as f64 * ph.cos();
        n += 1;
    }
    (2.0 * re.hypot(im) / n.max(1) as f64) as f32
}

/// The amplitudes (left, right) of a two-second tone after the live config. A negative input amplitude is opposite phase.
pub fn tone_out(apo: &Apo, hz: f64, left: f32, right: f32) -> Result<(f32, f32)> {
    let dir = tempfile::tempdir()?;
    let (input, output) = (dir.path().join("in.wav"), dir.path().join("out.wav"));
    write_tone_wav(&input, hz, left, right)?;
    run(apo, &["-i", &input.to_string_lossy(), "-o", &output.to_string_lossy()])?;
    let (rate, ch) = read_wav(&output).context("Benchmark.exe wrote no output")?;
    Ok((amplitude(&ch[0], hz, rate), amplitude(ch.get(1).unwrap_or(&ch[0]), hz, rate)))
}

/// Puts a text into the live `config.txt` and, when dropped, puts back the config, our tone file and the absence of a
/// backup exactly as they were: a test must not leave the machine believing the app had taken over.
pub struct LiveConfigGuard {
    files: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl LiveConfigGuard {
    pub fn swap(apo: &Apo, text: &str) -> Result<LiveConfigGuard> {
        let files = ["config.txt", TONE_FILE, BACKUP_FILE]
            .iter()
            .map(|n| {
                let p = apo.config.join(n);
                let was = std::fs::read(&p).ok();
                (p, was)
            })
            .collect();
        let guard = LiveConfigGuard { files };
        std::fs::write(apo.config.join("config.txt"), text)?;
        Ok(guard)
    }
}

impl Drop for LiveConfigGuard {
    fn drop(&mut self) {
        for (path, was) in &self.files {
            let _ = match was {
                Some(bytes) => std::fs::write(path, bytes),
                None => std::fs::remove_file(path),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_benchmark_line_is_read() {
        assert_eq!(max_output_db("x\nMax output level: 0.917894 (-0.744150 dB)\n").unwrap(), -0.744150);
        assert_eq!(max_output_db("Max output level: 2.204831 (6.867508 dB) (39234 samples clipped!)").unwrap_err().to_string().is_empty(), false);
        assert_eq!(max_output_db("Max output level: 0.000000 (-inf dB)").unwrap(), f64::NEG_INFINITY);
    }

    #[test]
    fn a_tone_written_is_a_tone_read() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.wav");
        write_tone_wav(&p, 1000.0, 0.2, -0.1).unwrap();
        let (rate, ch) = read_wav(&p).unwrap();
        assert_eq!((rate, ch.len(), ch[0].len()), (48000, 2, 96000));
        assert!((amplitude(&ch[0], 1000.0, rate) - 0.2).abs() < 1e-4 && (amplitude(&ch[1], 1000.0, rate) - 0.1).abs() < 1e-4);
    }

    #[test]
    fn the_guard_puts_everything_back() {
        let d = tempfile::tempdir().unwrap();
        let apo = Apo::at(d.path().into(), d.path().into());
        std::fs::write(d.path().join("config.txt"), "Include: peace.txt\r\n").unwrap();
        {
            let _g = LiveConfigGuard::swap(&apo, "Preamp: -1 dB\r\n").unwrap();
            apo.write_tone("Preamp: -2 dB\r\n").unwrap();
            apo.take_over().unwrap();
            assert!(d.path().join(BACKUP_FILE).exists());
        }
        assert_eq!(std::fs::read_to_string(d.path().join("config.txt")).unwrap(), "Include: peace.txt\r\n");
        assert!(!d.path().join(TONE_FILE).exists() && !d.path().join(BACKUP_FILE).exists());
    }
}
