//! Deciding which moments go in, in what order, and for how long.

use crate::analyze::{Analysis, best_windows, good_stretch};
use crate::media::{Kind, Media};
use crate::music::Beat;
use crate::themes::Theme;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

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

/// Transitions a shot may use. These names end up inside an FFmpeg filter graph,
/// so anything else is rejected.
pub const TRANSITIONS: &[&str] = &[
    "cut",
    "fade",
    "fadeblack",
    "fadewhite",
    "fadegrays",
    "dissolve",
    "slideleft",
    "slideright",
    "slideup",
    "slidedown",
    "smoothleft",
    "smoothright",
    "smoothup",
    "wipeleft",
    "wipetl",
    "coverleft",
    "coverup",
    "revealleft",
    "circleopen",
    "circleclose",
    "horzopen",
    "vertopen",
    "diagtl",
    "hlslice",
    "vuslice",
    "hlwind",
    "squeezeh",
    "radial",
    "zoomin",
    "hblur",
    "distance",
    "pixelize",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// Index into the item list.
    pub item: usize,
    /// Seconds into the clip; zero for photos.
    pub start: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// One source fills the frame; two or three are shown side by side.
    pub sources: Vec<Source>,
    /// Length in beats, so edits keep every cut on the beat.
    pub beats: u32,
    /// Transition into the next shot. `None` follows the theme.
    #[serde(default)]
    pub transition: Option<String>,
    /// Words shown in a corner during this shot, such as where it was.
    #[serde(default)]
    pub caption: Option<String>,
}

/// The editable montage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub shots: Vec<Shot>,
    /// Seconds between beats.
    pub period: f64,
    /// Time of the first beat.
    pub offset: f64,
}

/// The blend between two neighbouring shots; `frames` is zero for a hard cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub frames: u32,
    pub name: String,
}

/// A timeline measured out in frames.
#[derive(Clone, Debug)]
pub struct Plan {
    pub shots: Vec<Shot>,
    /// Frames between each shot's cut points.
    pub frames: Vec<u32>,
    /// One fewer than the shots.
    pub joins: Vec<Join>,
}

impl Plan {
    pub fn total_frames(&self) -> u32 {
        self.frames.iter().sum()
    }

    pub fn join_before(&self, i: usize) -> u32 {
        i.checked_sub(1)
            .and_then(|i| self.joins.get(i))
            .map_or(0, |j| j.frames)
    }

    pub fn join_after(&self, i: usize) -> u32 {
        self.joins.get(i).map_or(0, |j| j.frames)
    }

    /// Frames to render for shot `i`, including its share of the neighbouring transitions.
    pub fn segment_frames(&self, i: usize) -> u32 {
        self.frames[i] + self.join_before(i) / 2 + self.join_after(i) / 2
    }
}

impl Timeline {
    /// Rejects timelines that could not be rendered. `items` is the library size.
    pub fn validate(&self, items: usize) -> Result<()> {
        if self.shots.is_empty() {
            bail!("the timeline is empty");
        }
        if !(self.period > 0.1 && self.period < 5.0 && self.offset >= 0.0 && self.offset < 60.0) {
            bail!("the timeline has an impossible tempo");
        }
        for (n, shot) in self.shots.iter().enumerate() {
            let ok_sources = (1..=3).contains(&shot.sources.len())
                && shot
                    .sources
                    .iter()
                    .all(|s| s.item < items && s.start.is_finite() && s.start >= 0.0);
            if !ok_sources || !(1..=64).contains(&shot.beats) {
                bail!("shot {} of the timeline is invalid", n + 1);
            }
            if shot
                .caption
                .as_ref()
                .is_some_and(|c| c.chars().count() > 80)
            {
                bail!("the caption of shot {} is too long", n + 1);
            }
            if let Some(name) = &shot.transition
                && !TRANSITIONS.contains(&name.as_str())
            {
                bail!("unknown transition '{name}'");
            }
        }
        Ok(())
    }

    pub fn plan(&self, theme: &Theme, fps: u32) -> Plan {
        let mut frames = Vec::new();
        let mut beats = 0;
        let mut previous = 0;
        for shot in &self.shots {
            beats += shot.beats;
            // Cut points are rounded from the running time so error never accumulates.
            let at = self.offset + f64::from(beats) * self.period;
            let cut = (at * f64::from(fps)).round() as u32;
            frames.push(cut - previous);
            previous = cut;
        }
        let wanted = ((theme.transition_secs * f64::from(fps)).round() as u32) & !1;
        let joins = (0..self.shots.len().saturating_sub(1))
            .map(|i| {
                let chosen = self.shots[i].transition.as_deref();
                let name = chosen.unwrap_or(theme.transitions[i % theme.transitions.len()]);
                let room = frames[i].min(frames[i + 1]).saturating_sub(2) & !1;
                Join {
                    frames: if name == "cut" { 0 } else { wanted.min(room) },
                    name: name.to_string(),
                }
            })
            .collect();
        Plan {
            shots: self.shots.clone(),
            frames,
            joins,
        }
    }
}

/// Why a file in the library does not appear in the montage.
#[derive(Clone, Debug, Serialize)]
pub struct LeftOut {
    pub item: usize,
    pub reason: &'static str,
}

struct Candidate {
    items: Vec<usize>,
    /// Seconds on screen, before rounding to beats.
    length: f64,
    /// Which of the best windows of its clips to use (0 is the best).
    take: usize,
    favorite: bool,
    showpiece: bool,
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

/// No shot chosen automatically is shorter than this, unless its clip is.
const SHORTEST: f64 = 1.4;
/// How much of a time-lapse is shown, at the least, when the clip has it.
const SHOWPIECE: f64 = 6.0;

/// A silent clip that never stops moving was almost certainly made to be watched
/// through: phones record time-lapses without sound.
fn showpiece(item: &Item) -> bool {
    item.media.kind == Kind::Video && !item.media.has_audio && item.analysis.keeps_moving()
}

/// How long a moment deserves: more for a long run of good footage, a long clip
/// or a time-lapse, less for dull or very short clips.
fn natural_length(item: &Item, base: f64, typical: f32) -> f64 {
    let base = base.max(SHORTEST);
    if item.media.kind == Kind::Photo {
        return base;
    }
    let usable = item.media.duration;
    if usable < base {
        return usable;
    }
    if showpiece(item) {
        return usable.min((base * 3.0).max(SHOWPIECE));
    }
    let most = (base * 3.0).max(4.0);
    let (_, stretch, score) = good_stretch(&item.analysis.scores, usable, base, most);
    if score < typical * 0.7 {
        return (base * 0.7).max(SHORTEST);
    }
    // Someone who kept filming meant to: a long clip gets a little more.
    let lingering = base * (1.0 + 0.2 * (usable / 8.0).log2().clamp(0.0, 3.0));
    stretch.max(lingering).min(usable)
}

/// Clips shorter than this are almost always an accidental press of the button.
const TOO_SHORT: f64 = 1.0;

fn accidental(item: &Item) -> bool {
    item.media.kind == Kind::Video && item.media.duration < TOO_SHORT && !item.favorite
}

pub fn build(
    items: &[Item],
    theme: &Theme,
    beat: &Beat,
    target_secs: Option<f64>,
    portrait_output: bool,
) -> Result<(Timeline, Vec<LeftOut>)> {
    let mut usable = items.to_vec();
    for item in &mut usable {
        item.include &= !accidental(item);
    }
    let groups = group(&usable, portrait_output);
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

    // The middle score of all clips, to tell which ones are dull for this trip.
    let mut scores: Vec<f32> = usable
        .iter()
        .filter(|i| i.include && i.media.kind == Kind::Video)
        .map(|i| good_stretch(&i.analysis.scores, i.media.duration, base, base).2)
        .collect();
    scores.sort_by(f32::total_cmp);
    let typical = scores.get(scores.len() / 2).copied().unwrap_or(0.0);

    let whole_beats = |secs: f64| (secs / beat.period).round().max(1.0) * beat.period;
    let make = |items_of: &Vec<usize>, take: usize| -> Option<Candidate> {
        let favorite = items_of.iter().any(|&i| usable[i].favorite);
        // Side by side, the shot lasts as long as its most deserving clip.
        let mut length = items_of
            .iter()
            .map(|&i| natural_length(&usable[i], base, typical))
            .fold(0.0, f64::max);
        if favorite {
            length = length.max(base * 2.0);
        }
        let mut length = whole_beats(length);
        let shortest = items_of
            .iter()
            .all(|&i| usable[i].media.kind == Kind::Photo || usable[i].media.duration >= SHORTEST);
        if shortest && length < SHORTEST {
            length = (SHORTEST / beat.period).ceil() * beat.period;
        }
        let mut score = 0.0;
        for &i in items_of {
            score += window_score(&usable[i], take, length)?.1;
        }
        Some(Candidate {
            items: items_of.clone(),
            length,
            take,
            favorite,
            showpiece: items_of.iter().any(|&i| showpiece(&usable[i])),
            score: score / items_of.len() as f32,
        })
    };
    let mut chosen: Vec<Candidate> = groups.iter().filter_map(|g| make(g, 0)).collect();
    let total = |c: &[Candidate]| c.iter().map(|c| c.length).sum::<f64>();
    let standard = |longer: bool| {
        let secs = if longer { base * 2.0 } else { base };
        (secs.max(SHORTEST) / beat.period).ceil() * beat.period
    };

    // Too long: first cut the long shots back to the style's pace.
    if total(&chosen) > wanted {
        for c in &mut chosen {
            c.length = c.length.min(standard(c.favorite || c.showpiece));
        }
    }

    // A requested length longer than one moment per clip: take further moments
    // from clips long enough to have them.
    if target_secs.is_some() {
        let mut take = 1;
        while total(&chosen) + base <= wanted && take < 8 {
            let mut extra: Vec<Candidate> = groups.iter().filter_map(|g| make(g, take)).collect();
            // Filling up goes at the style's pace, so the total lands close.
            for c in &mut extra {
                c.length = c.length.min(standard(c.favorite));
            }
            if extra.is_empty() {
                break;
            }
            extra.sort_by(|a, b| b.score.total_cmp(&a.score));
            for c in extra {
                if total(&chosen) + c.length > wanted {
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

    let shots: Vec<Shot> = chosen
        .iter()
        .map(|c| Shot {
            sources: c
                .items
                .iter()
                .map(|&i| Source {
                    item: i,
                    start: window_score(&usable[i], c.take, c.length).map_or(0.0, |w| w.0),
                })
                .collect(),
            beats: (c.length / beat.period).round().clamp(1.0, 64.0) as u32,
            transition: None,
            caption: None,
        })
        .collect();

    let too_short = limit < target_secs.unwrap_or(f64::INFINITY);
    let left_out = (0..items.len())
        .filter(|i| !shots.iter().any(|s| s.sources.iter().any(|x| x.item == *i)))
        .map(|item| LeftOut {
            item,
            reason: if !items[item].include {
                "You excluded it"
            } else if accidental(&items[item]) {
                "Shorter than a second"
            } else if too_short {
                "The music is too short to fit every clip"
            } else {
                "Did not fit the length limit; stronger moments were chosen"
            },
        })
        .collect();
    let timeline = Timeline {
        shots,
        period: beat.period,
        offset: beat.offset,
    };
    Ok((timeline, left_out))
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
                location: None,
            },
            Analysis {
                scores: vec![0.5; (secs * 4.0) as usize],
                motion: Vec::new(),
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
            let (timeline, _) = build(&items, &THEMES[0], &beat, Some(target), false).unwrap();
            let plan = timeline.plan(&THEMES[0], 30);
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
        let (timeline, left_out) =
            build(&items, &THEMES[0], &Beat::silent(), Some(10.0), false).unwrap();
        assert!(timeline.shots.iter().any(|s| s.sources[0].item == 13));
        assert_eq!(timeline.shots.len() + left_out.len(), items.len());
    }

    #[test]
    fn without_a_limit_every_clip_is_used() {
        let items: Vec<Item> = (0..107).map(|_| item(false, 5.0)).collect();
        let (timeline, left_out) = build(&items, &THEMES[0], &Beat::silent(), None, false).unwrap();
        assert_eq!(timeline.shots.len(), 107);
        assert!(left_out.is_empty());
    }

    #[test]
    fn shot_lengths_follow_the_footage() {
        let items = [item(false, 30.0), item(false, 1.5), item(false, 0.5)];
        let (timeline, left_out) = build(&items, &THEMES[0], &Beat::silent(), None, false).unwrap();
        assert_eq!(timeline.shots.len(), 2);
        assert!(timeline.shots[0].beats > timeline.shots[1].beats);
        assert_eq!(left_out[0].reason, "Shorter than a second");
    }

    #[test]
    fn a_time_lapse_is_watched_and_nothing_flashes_past() {
        let energetic = THEMES.iter().find(|t| t.name == "energetic").unwrap();
        let mut lapse = item(false, 12.0);
        lapse.analysis.motion = vec![0.1; 48];
        let mut dull = item(false, 5.0);
        dull.analysis.scores.fill(0.1);
        let items = [lapse, item(false, 5.0), dull, item(false, 5.0)];
        let beat = Beat::silent();
        let (timeline, _) = build(&items, energetic, &beat, None, false).unwrap();
        let secs: Vec<f64> = timeline
            .shots
            .iter()
            .map(|s| f64::from(s.beats) * beat.period)
            .collect();
        assert!(secs[0] >= 5.9, "{secs:?}");
        assert!(secs.iter().all(|&s| s >= SHORTEST), "{secs:?}");
    }

    #[test]
    fn a_hard_cut_takes_no_transition_frames() {
        let items: Vec<Item> = (0..3).map(|_| item(false, 10.0)).collect();
        let (mut timeline, _) = build(&items, &THEMES[0], &Beat::silent(), None, false).unwrap();
        timeline.shots[0].transition = Some("cut".into());
        let plan = timeline.plan(&THEMES[0], 30);
        assert_eq!(plan.joins[0].frames, 0);
        assert!(plan.joins[1].frames > 0);
    }

    #[test]
    fn rejects_text_that_is_not_a_transition() {
        let items = [item(false, 10.0)];
        let (mut timeline, _) = build(&items, &THEMES[0], &Beat::silent(), None, false).unwrap();
        timeline.shots[0].transition = Some("fade[out];movie=x".into());
        assert!(timeline.validate(1).is_err());
    }
}
