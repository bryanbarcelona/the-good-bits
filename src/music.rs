//! Finding the beat so cuts can land on it.

use crate::ffmpeg::Tools;
use anyhow::{Result, bail};
use rustfft::{FftPlanner, num_complex::Complex};
use std::ffi::OsString;
use std::path::Path;

const SR: usize = 22_050;
const HOP: usize = 512;
const WINDOW: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub struct Beat {
    /// Seconds between beats.
    pub period: f64,
    /// Time of the first beat.
    pub offset: f64,
    /// Length of the track in seconds; infinite without music.
    pub duration: f64,
}

impl Beat {
    /// Grid used when there is no music.
    pub fn silent() -> Self {
        Beat {
            period: 0.6,
            offset: 0.0,
            duration: f64::INFINITY,
        }
    }

    pub fn bpm(&self) -> f64 {
        60.0 / self.period
    }
}

/// Rise in spectral energy per hop, with the local average removed.
fn onset_envelope(samples: &[f32]) -> Vec<f32> {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let hann: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos())
        .collect();
    let mut previous = vec![0.0f32; WINDOW / 2];
    let mut flux = Vec::new();
    let mut buffer = vec![Complex::new(0.0, 0.0); WINDOW];
    let mut start = 0;
    while start + WINDOW <= samples.len() {
        for (i, b) in buffer.iter_mut().enumerate() {
            *b = Complex::new(samples[start + i] * hann[i], 0.0);
        }
        fft.process(&mut buffer);
        let mut sum = 0.0;
        for (p, c) in previous.iter_mut().zip(&buffer) {
            let mag = (1.0 + c.norm()).ln();
            sum += (mag - *p).max(0.0);
            *p = mag;
        }
        flux.push(sum);
        start += HOP;
    }
    let half = 16;
    (0..flux.len())
        .map(|i| {
            let lo = i.saturating_sub(half);
            let hi = (i + half + 1).min(flux.len());
            let avg = flux[lo..hi].iter().sum::<f32>() / (hi - lo) as f32;
            (flux[i] - avg).max(0.0)
        })
        .collect()
}

fn sample(env: &[f32], at: f64) -> f32 {
    let i = at.floor() as usize;
    let frac = (at - i as f64) as f32;
    let a = env.get(i).copied().unwrap_or(0.0);
    let b = env.get(i + 1).copied().unwrap_or(0.0);
    a + (b - a) * frac
}

/// Average onset strength on a grid, and the offset that maximises it.
fn best_phase(env: &[f32], period: f64) -> (f64, f32) {
    let steps = (period * 4.0).ceil() as usize;
    (0..steps)
        .map(|s| {
            let offset = s as f64 / 4.0;
            let mut total = 0.0;
            let mut n = 0;
            let mut at = offset;
            while at < env.len() as f64 {
                total += sample(env, at);
                n += 1;
                at += period;
            }
            (offset, total / n.max(1) as f32)
        })
        .fold((0.0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a })
}

pub fn detect(samples: &[f32]) -> Result<Beat> {
    let env = onset_envelope(samples);
    let hops_per_second = SR as f64 / HOP as f64;
    if env.len() < (hops_per_second * 4.0) as usize {
        bail!("the music track is too short to find a beat (under 4 seconds)");
    }
    // Fine steps in BPM, because a small period error drifts badly over minutes.
    let mut best = (120.0, 0.0, f32::MIN);
    let mut bpm = 70.0;
    while bpm <= 180.0 {
        let period = hops_per_second * 60.0 / bpm;
        let (offset, strength) = best_phase(&env, period);
        // Mild preference for common tempos, to settle half/double ambiguity.
        let octaves = (bpm / 120.0f64).log2();
        let weighted = strength * (-0.5 * (octaves / 0.9).powi(2)).exp() as f32;
        if weighted > best.2 {
            best = (bpm, offset, weighted);
        }
        bpm += 0.1;
    }
    // A flux frame reports an onset when it enters the window, half a window early.
    let lag = (WINDOW as f64 / 2.0) / SR as f64;
    let period = 60.0 / best.0;
    let offset = (best.1 / hops_per_second + lag) % period;
    Ok(Beat {
        period,
        offset,
        duration: samples.len() as f64 / SR as f64,
    })
}

pub fn analyze(tools: &Tools, path: &Path) -> Result<Beat> {
    let mut args: Vec<OsString> = vec!["-i".into(), path.into()];
    for a in ["-vn", "-ac", "1", "-ar", "22050", "-f", "f32le", "pipe:1"] {
        args.push(a.into());
    }
    let samples: Vec<f32> = tools
        .pipe(args)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    if samples.is_empty() {
        bail!("could not read any audio from {}", path.display());
    }
    detect(&samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(bpm: f64, first: f64, seconds: f64) -> Vec<f32> {
        let mut s = vec![0.0f32; (seconds * SR as f64) as usize];
        let mut t = first;
        while t < seconds {
            let start = (t * SR as f64) as usize;
            for i in 0..400.min(s.len() - start) {
                s[start + i] = (i as f32 * 0.9).sin() * (1.0 - i as f32 / 400.0);
            }
            t += 60.0 / bpm;
        }
        s
    }

    #[test]
    fn finds_tempo_and_phase_of_a_click_track() {
        for bpm in [90.0, 120.0, 140.0] {
            let beat = detect(&clicks(bpm, 0.25, 30.0)).unwrap();
            assert!((beat.bpm() - bpm).abs() < 0.5, "{bpm} gave {}", beat.bpm());
            let error = (beat.offset - 0.25).abs();
            let error = error.min((beat.period - error).abs());
            assert!(error < 0.05, "{bpm}: phase off by {error}");
        }
    }
}
