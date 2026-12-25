//! Deciding which moments go in, in what order, and for how long.

use crate::analyze::{Analysis, best_windows};
use crate::media::{Kind, Media};
use crate::music::Beat;
use crate::themes::Theme;
use anyhow::{Result, bail};

#[derive(Clone, Debug)]
pub struct Item {
    pub media: Media,
    pub analysis: Analysis,
    pub include: bool,
    /// Favourites are never dropped and stay on screen twice as long.
    pub favorite: bool,
    /// Hand-picked start time, overriding the automatic choice.
    pub start: Option<f64>,
}

impl Item {
    pub fn new(media: Media, analysis: Analysis) -> Self {
        Item {
            media,
            analysis,
            include: true,
            favorite: false,
            start: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Source {
    /// Index into the item list.
    pub item: usize,
    /// Seconds into the clip; zero for photos.
    pub start: f64,
}

#[derive(Clone, Debug)]
pub struct Shot {
    /// One source fills the frame; two or three are shown side by side.
    pub sources: Vec<Source>,
    /// Frames between this shot's cut points.
    pub frames: u32,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub shots: Vec<Shot>,
    /// Frames each transition lasts.
    pub transition: u32,
}

impl Plan {
    pub fn total_frames(&self) -> u32 {
        self.shots.iter().map(|s| s.frames).sum()
    }

    /// Frames to render for shot `i`, including its share of the neighbouring transitions.
    pub fn segment_frames(&self, i: usize) -> u32 {
        let half = self.transition / 2;
        let before = if i > 0 { half } else { 0 };
        let after = if i + 1 < self.shots.len() { half } else { 0 };
        self.shots[i].frames + before + after
    }
}

struct Candidate {
    items: Vec<usize>,
    /// Which of the best windows of its clips to use (0 is the best).
    take: usize,
    favorite: bool,
    score: f32,
}

/// Groups neighbouring clips whose orientation does not match the output, so they
/// share the screen instead of each leaving most of it empty.
fn group(items: &[Item], portrait_output: bool) -> Vec<Vec<usize>> {
    let mismatched = |i: usize| items[i].media.is_portrait() != portrait_output;
    let included: Vec<usize> = (0..items.len()).filter(|&i| items[i].include).collect();
    let mut groups = Vec::new();
    let mut at = 0;
    while at < included.len() {
        let first = included[at];
        if !mismatched(first) {
            groups.push(vec![first]);
            at += 1;
            continue;
        }
        let run = included[at..]
            .iter()
            .take_while(|&&i| mismatched(i))
            .count();
        // Portraits sit three across at most; stacked landscapes two high.
        let size = match run {
            1 => 1,
            3 if !portrait_output => 3,
            _ => 2,
        };
        groups.push(included[at..at + size].to_vec());
        at += size;
    }
    groups
}

fn window_score(item: &Item, take: usize, length: f64) -> Option<(f64, f32)> {
    if item.media.kind == Kind::Photo {
        return (take == 0).then_some((0.0, 0.6));
    }
    if let Some(start) = item.start {
        let latest = (item.media.duration - 0.2).max(0.0);
        return (take == 0).then_some((start.clamp(0.0, latest), 1.0));
    }
    best_windows(&item.analysis.scores, item.media.duration, length, take + 1)
        .get(take)
        .copied()
}

pub fn build(
    items: &[Item],
    theme: &Theme,
    beat: &Beat,
    target_secs: Option<f64>,
    fps: u32,
    portrait_output: bool,
) -> Result<Plan> {
    let groups = group(items, portrait_output);
    if groups.is_empty() {
        bail!("nothing to use: add clips or photos and keep at least one selected");
    }
    let beats_per_shot = (theme.shot_secs / beat.period).round().max(1.0);
    let base = beats_per_shot * beat.period;

    let limit = beat.duration - beat.offset;
    let wanted = target_secs.unwrap_or(f64::INFINITY).min(limit);
    if wanted < base {
        bail!("the music or the requested length is shorter than a single shot");
    }

    let length_of = |favorite: bool| if favorite { base * 2.0 } else { base };
    let make = |items_of: &Vec<usize>, take: usize| -> Option<Candidate> {
        let favorite = items_of.iter().any(|&i| items[i].favorite);
        let mut score = 0.0;
        for &i in items_of {
            score += window_score(&items[i], take, length_of(favorite))?.1;
        }
        Some(Candidate {
            items: items_of.clone(),
            take,
            favorite,
            score: score / items_of.len() as f32,
        })
    };
    let mut chosen: Vec<Candidate> = groups.iter().filter_map(|g| make(g, 0)).collect();
    let total = |c: &[Candidate]| c.iter().map(|c| length_of(c.favorite)).sum::<f64>();

    // A requested length longer than one moment per clip: take further moments
    // from clips long enough to have them.
    if target_secs.is_some() {
        let mut take = 1;
        while total(&chosen) + base <= wanted && take < 8 {
            let mut extra: Vec<Candidate> = groups.iter().filter_map(|g| make(g, take)).collect();
            if extra.is_empty() {
                break;
            }
            extra.sort_by(|a, b| b.score.total_cmp(&a.score));
            for c in extra {
                if total(&chosen) + length_of(c.favorite) > wanted {
                    break;
                }
                chosen.push(c);
            }
            take += 1;
        }
    }

    // Too long: drop the weakest moments, favourites last.
    while total(&chosen) > wanted && chosen.len() > 1 {
        let weakest = chosen
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (a.favorite, a.score)
                    .partial_cmp(&(b.favorite, b.score))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        chosen.remove(weakest);
    }

    // Back into the user's order; further moments of a clip follow the first.
    chosen.sort_by_key(|c| (c.items[0], c.take));

    let mut transition = ((theme.transition_secs * f64::from(fps)).round() as u32) & !1;
    let mut shots = Vec::new();
    let mut elapsed = 0.0;
    let mut previous_cut = 0;
    for c in &chosen {
        let length = length_of(c.favorite);
        elapsed += length;
        // Cut points are rounded from the running time so error never accumulates.
        let cut = ((beat.offset + elapsed) * f64::from(fps)).round() as u32;
        let sources = c
            .items
            .iter()
            .map(|&i| Source {
                item: i,
                start: window_score(&items[i], c.take, length).map_or(0.0, |w| w.0),
            })
            .collect();
        shots.push(Shot {
            sources,
            frames: cut - previous_cut,
        });
        previous_cut = cut;
    }
    let shortest = shots.iter().map(|s| s.frames).min().unwrap_or(1);
    transition = transition.min(shortest.saturating_sub(2) & !1);
    Ok(Plan { shots, transition })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::THEMES;

    fn item(portrait: bool, secs: f64) -> Item {
        let (width, height) = if portrait { (1080, 1920) } else { (1920, 1080) };
        Item::new(
            Media {
                path: "x.mp4".into(),
                kind: Kind::Video,
                duration: secs,
                width,
                height,
                taken: 0,
                hdr: false,
                has_audio: false,
                orientation: 1,
            },
            Analysis {
                scores: vec![0.5; (secs * 4.0) as usize],
            },
        )
    }

    #[test]
    fn portraits_share_the_screen() {
        let items = [
            item(true, 5.0),
            item(true, 5.0),
            item(false, 5.0),
            item(true, 5.0),
        ];
        let sizes: Vec<usize> = group(&items, false).iter().map(Vec::len).collect();
        assert_eq!(sizes, [2, 1, 1]);
    }

    #[test]
    fn respects_the_requested_length() {
        let items: Vec<Item> = (0..20).map(|_| item(false, 30.0)).collect();
        let beat = Beat::silent();
        for target in [15.0, 40.0, 120.0] {
            let plan = build(&items, &THEMES[0], &beat, Some(target), 30, false).unwrap();
            let secs = f64::from(plan.total_frames()) / 30.0;
            assert!(
                secs <= target + 0.1 && secs > target - 5.0,
                "{target}: {secs}"
            );
        }
    }

    #[test]
    fn favourites_survive_trimming() {
        let mut items: Vec<Item> = (0..20).map(|_| item(false, 10.0)).collect();
        items[13].favorite = true;
        let plan = build(&items, &THEMES[0], &Beat::silent(), Some(10.0), 30, false).unwrap();
        assert!(plan.shots.iter().any(|s| s.sources[0].item == 13));
    }
}
