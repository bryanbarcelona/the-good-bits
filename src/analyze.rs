//! Scoring every moment of a clip so the best part can be cut out.

use crate::ffmpeg::Tools;
use crate::media::{Kind, Media};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;

/// Analysis samples per second.
pub const RATE: f64 = 4.0;
const W: usize = 160;
const H: usize = 90;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    /// One score per sample, roughly 0 to 1. Empty for photos.
    pub scores: Vec<f32>,
    /// How much the picture changed at each sample, 0 to 1.
    #[serde(default)]
    pub motion: Vec<f32>,
}

/// A change between two samples that a person would see as movement.
const MOVING: f32 = 0.015;

impl Analysis {
    /// Whether the picture keeps moving from start to end, as in a time-lapse,
    /// a ride or a slow pan.
    pub fn keeps_moving(&self) -> bool {
        let moving = self.motion.iter().skip(1).filter(|&&m| m > MOVING).count();
        self.motion.len() > 1 && moving * 5 >= (self.motion.len() - 1) * 4
    }
}

fn sharpness(frame: &[u8]) -> f32 {
    let mut sum = 0.0f64;
    let mut sq = 0.0f64;
    for y in 1..H - 1 {
        for x in 1..W - 1 {
            let i = y * W + x;
            let lap = 4.0 * f64::from(frame[i])
                - f64::from(frame[i - 1])
                - f64::from(frame[i + 1])
                - f64::from(frame[i - W])
                - f64::from(frame[i + W]);
            sum += lap;
            sq += lap * lap;
        }
    }
    let n = ((W - 2) * (H - 2)) as f64;
    (sq / n - (sum / n).powi(2)).max(0.0).sqrt() as f32
}

fn mean(values: impl ExactSizeIterator<Item = f32>) -> f32 {
    let n = values.len().max(1);
    values.sum::<f32>() / n as f32
}

fn normalise(values: &mut [f32]) {
    let max = values.iter().copied().fold(0.0f32, f32::max);
    if max > 0.0 {
        values.iter_mut().for_each(|v| *v /= max);
    }
}

/// Combines sharpness, movement, exposure and loudness into one score per frame.
fn score(frames: &[&[u8]], motion: &[f32], loudness: &[f32]) -> Vec<f32> {
    let mut sharp: Vec<f32> = frames.iter().map(|f| sharpness(f)).collect();
    normalise(&mut sharp);
    let mut loud: Vec<f32> = (0..frames.len())
        .map(|i| loudness.get(i).copied().unwrap_or(0.0))
        .collect();
    normalise(&mut loud);

    (0..frames.len())
        .map(|i| {
            let f = frames[i];
            let motion = motion[i];
            // Some movement is interesting; violent shake and whip pans are not.
            let movement = if motion < 0.08 {
                motion / 0.08
            } else {
                (1.0 - (motion - 0.08) / 0.15).max(0.0)
            };
            let bright = mean(f.iter().map(|&p| f32::from(p))) / 255.0;
            let exposure = (1.0 - (bright - 0.5).abs() * 2.0).max(0.0);
            0.35 * sharp[i] + 0.25 * movement + 0.25 * exposure + 0.15 * loud[i]
        })
        .collect()
}

/// The average difference of each frame from the one before it.
fn movement(frames: &[&[u8]]) -> Vec<f32> {
    (0..frames.len())
        .map(|i| {
            if i == 0 {
                return 0.0;
            }
            let pairs = frames[i].iter().zip(frames[i - 1]);
            mean(pairs.map(|(a, b)| f32::from(a.abs_diff(*b)))) / 255.0
        })
        .collect()
}

fn loudness(tools: &Tools, media: &Media) -> Result<Vec<f32>> {
    const SR: usize = 8000;
    let mut args: Vec<OsString> = vec!["-i".into(), media.path.clone().into()];
    for a in ["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"] {
        args.push(a.into());
    }
    let data = tools.pipe(args)?;
    Ok(data
        .as_chunks::<{ 2 * SR / RATE as usize }>()
        .0
        .iter()
        .map(|c| {
            let sq = c
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| f32::from(i16::from_le_bytes(*s)).powi(2));
            mean(sq).sqrt()
        })
        .collect())
}

pub fn analyze(tools: &Tools, media: &Media) -> Result<Analysis> {
    if media.kind == Kind::Photo {
        return Ok(Analysis::default());
    }
    let mut args: Vec<OsString> = vec![
        "-hwaccel".into(),
        "auto".into(),
        "-i".into(),
        media.path.clone().into(),
    ];
    let filter = format!("fps={RATE},scale={W}:{H},format=gray");
    for a in [
        "-an", "-sn", "-dn", "-vf", &filter, "-f", "rawvideo", "pipe:1",
    ] {
        args.push(a.into());
    }
    let raw = tools.pipe(args)?;
    let frames: Vec<&[u8]> = raw
        .as_chunks::<{ W * H }>()
        .0
        .iter()
        .map(<[u8; W * H]>::as_slice)
        .collect();
    if frames.is_empty() {
        bail!("could not decode {}", media.path.display());
    }
    let loud = if media.has_audio {
        loudness(tools, media)?
    } else {
        Vec::new()
    };
    let motion = movement(&frames);
    Ok(Analysis {
        scores: score(&frames, &motion, &loud),
        motion,
    })
}

/// Start times and scores of up to `count` non-overlapping windows of `length` seconds,
/// best first.
pub fn best_windows(scores: &[f32], duration: f64, length: f64, count: usize) -> Vec<(f64, f32)> {
    let win = ((length * RATE).round() as usize).max(1);
    if scores.len() <= win {
        return vec![(0.0, mean(scores.iter().copied()))];
    }
    // The first and last half second usually contain the hand reaching for the button.
    let skip = if scores.len() > win + 4 { 2 } else { 0 };
    let mut candidates: Vec<(usize, f32)> = (skip..=scores.len() - win - skip)
        .map(|s| (s, mean(scores[s..s + win].iter().copied())))
        .collect();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picked: Vec<(usize, f32)> = Vec::new();
    for (start, value) in candidates {
        if picked.len() == count {
            break;
        }
        if picked.iter().all(|(p, _)| start.abs_diff(*p) >= win) {
            picked.push((start, value));
        }
    }
    let latest = (duration - length).max(0.0);
    picked
        .into_iter()
        .map(|(s, v)| ((s as f64 / RATE).min(latest), v))
        .collect()
}

/// The best moment of at least `base` seconds, widened while the footage around
/// it stays nearly as good, up to `most` seconds. Returns start, length and score.
pub fn good_stretch(scores: &[f32], duration: f64, base: f64, most: f64) -> (f64, f64, f32) {
    let (start, score) = best_windows(scores, duration, base, 1)
        .first()
        .copied()
        .unwrap_or((0.0, 0.0));
    let floor = score * 0.85;
    let mut from = (start * RATE).round() as usize;
    let mut to = (from + (base * RATE).round() as usize).min(scores.len());
    let most = (most * RATE).round() as usize;
    // Judged a second at a time, so one odd sample does not end a good run.
    let good = |a: usize, b: usize| mean(scores[a..b].iter().copied()) >= floor;
    let step = RATE as usize;
    while to - from + step <= most {
        if to + step <= scores.len() && good(to, to + step) {
            to += step;
        } else if from >= step && good(from - step, from) {
            from -= step;
        } else {
            break;
        }
    }
    let start = from as f64 / RATE;
    let length = ((to - from) as f64 / RATE).min(duration - start);
    (start, length.max(0.0), score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_high_scoring_part() {
        let mut scores = vec![0.1; 40];
        scores[20..28].fill(0.9);
        let best = best_windows(&scores, 10.0, 2.0, 1);
        assert_eq!(best[0].0, 5.0);
    }

    #[test]
    fn a_long_good_run_is_kept_longer_than_a_short_one() {
        let mut long = vec![0.1; 80];
        long[20..52].fill(0.9);
        let (start, length, _) = good_stretch(&long, 20.0, 2.0, 7.0);
        assert!(
            start >= 5.0 && start + length <= 13.0 && length >= 6.0,
            "{start} {length}"
        );

        let mut short = vec![0.1; 80];
        short[20..28].fill(0.9);
        assert_eq!(good_stretch(&short, 20.0, 2.0, 7.0).1, 2.0);
    }

    #[test]
    fn windows_do_not_overlap() {
        let scores = vec![0.5; 40];
        let w = best_windows(&scores, 10.0, 2.0, 3);
        assert_eq!(w.len(), 3);
        for (i, a) in w.iter().enumerate() {
            assert!(w.iter().skip(i + 1).all(|b| (a.0 - b.0).abs() >= 2.0));
        }
    }
}
