//! Turning a plan into a video file.
//!
//! Each shot is rendered on its own, then split into a body and short transition
//! pieces that are joined without re-encoding. Memory use stays flat however long
//! the montage is.

use crate::ffmpeg::Tools;
use crate::media::{Kind, Media};
use crate::music::{self, Beat};
use crate::plan::{self, Item, Plan, Shot, Timeline};
use crate::themes::Theme;
use anyhow::{Context, Result, bail};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const FPS: u32 = 30;
const WORKERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aspect {
    Wide,
    Tall,
    Square,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: &'static Theme,
    pub music: Option<PathBuf>,
    pub title: String,
    /// Smaller second line under the title, typically the date.
    pub subtitle: String,
    /// Put the title near the bottom instead of in the middle.
    pub title_low: bool,
    /// Title size relative to normal.
    pub title_scale: f32,
    /// Folder that keeps rendered parts, so an unchanged shot is not rendered twice.
    pub cache: Option<PathBuf>,
    pub target_secs: Option<f64>,
    /// Keep going after the music ends, rather than leaving clips out.
    pub past_music: bool,
    pub aspect: Aspect,
    /// Length of the shorter side in pixels, e.g. 1080.
    pub size: u32,
    /// Volume of the clips' own sound, 0 to 1.
    pub clip_volume: f32,
    pub output: PathBuf,
    /// Music attribution, stored in the file's metadata. Empty for none.
    pub credit: String,
    /// Also print the attribution over the last shot.
    pub show_credit: bool,
}

impl Settings {
    pub fn dimensions(&self) -> (u32, u32) {
        let short = self.size & !1;
        let long = (short * 16 / 9) & !1;
        match self.aspect {
            Aspect::Wide => (long, short),
            Aspect::Tall => (short, long),
            Aspect::Square => (short, short),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub seconds: f64,
    pub shots: usize,
    pub bpm: Option<f64>,
}

/// Held locked by the process rendering in a work folder, for as long as it runs.
const LOCK: &str = "lock";

struct WorkDir(PathBuf, Option<std::fs::File>);

impl WorkDir {
    fn new() -> Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("goodbits-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let lock = std::fs::File::create(dir.join(LOCK))?;
        // Without a lock (some network drives) the folder is only removed by age.
        let lock = lock.try_lock().is_ok().then_some(lock);
        Ok(WorkDir(dir, lock))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // Closed first, so the folder is empty of open files.
        self.1.take();
        // Best effort: what stays behind is removed at a later start.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Removes work folders in `root` that a closed or crashed render left behind.
///
/// A folder whose lock is free has no owner any more. One without a lock file
/// comes from an older version and is removed once it is a day old.
pub fn remove_abandoned_work_dirs(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.strip_prefix("goodbits-").is_some_and(|rest| {
            rest.split('-').count() == 2 && rest.chars().all(|c| c.is_ascii_digit() || c == '-')
        });
        let Ok(meta) = entry.metadata() else { continue };
        if !ours || !meta.is_dir() {
            continue;
        }
        let abandoned = match std::fs::File::open(entry.path().join(LOCK)) {
            // Dropping the handle releases the lock just taken.
            Ok(lock) => lock.try_lock().is_ok(),
            Err(_) => meta
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86_400),
        };
        if abandoned {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn font_file(serif: bool) -> Option<PathBuf> {
    let names: &[&str] = if serif {
        &[
            "C:/Windows/Fonts/georgiab.ttf",
            "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
            "/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSerif-Bold.ttf",
        ]
    } else {
        &[
            "C:/Windows/Fonts/segoeuib.ttf",
            "C:/Windows/Fonts/arialbd.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        ]
    };
    names.iter().map(PathBuf::from).find(|p| p.is_file())
}

fn orientation_filter(orientation: u32) -> &'static str {
    match orientation {
        2 => "hflip,",
        3 => "hflip,vflip,",
        4 => "vflip,",
        5 => "transpose=0,",
        6 => "transpose=1,",
        7 => "transpose=3,",
        8 => "transpose=2,",
        _ => "",
    }
}

/// Filter chain that turns input `n` into stream `[v{n}]` of exactly `w`x`h`.
fn source_chain(media: &Media, n: usize, w: u32, h: u32, frames: u32) -> String {
    let mut head = format!("[{n}:v]");
    if media.kind == Kind::Photo {
        head.push_str(orientation_filter(media.orientation));
    }
    if media.hdr {
        head.push_str(
            "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
             tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,",
        );
    }
    head.push_str(&format!("fps={FPS},format=yuv420p"));

    let source = f64::from(media.width) / f64::from(media.height);
    let cell = f64::from(w) / f64::from(h);
    // Cropping more than about half the picture away looks wrong: pad with a
    // blurred copy instead.
    let fits = (source / cell).max(cell / source) < 1.9;
    // Still photos get a slow push in. They are scaled up first to avoid jitter.
    let (fw, fh) = if media.kind == Kind::Photo {
        (w * 2, h * 2)
    } else {
        (w, h)
    };
    let mut chain = if fits {
        format!("{head},scale={fw}:{fh}:force_original_aspect_ratio=increase,crop={fw}:{fh}")
    } else {
        format!(
            "{head},split[a{n}][b{n}];\
             [a{n}]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},\
             boxblur=6:2,scale={fw}:{fh},eq=brightness=-0.1[bg{n}];\
             [b{n}]scale={fw}:{fh}:force_original_aspect_ratio=decrease:force_divisible_by=2[fg{n}];\
             [bg{n}][fg{n}]overlay=(W-w)/2:(H-h)/2",
            bw = (w / 4) & !1,
            bh = (h / 4) & !1,
        )
    };
    if media.kind == Kind::Photo {
        chain.push_str(&format!(
            ",zoompan=z='1+0.09*on/{frames}':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)'\
             :d=1:s={w}x{h}:fps={FPS}"
        ));
    }
    chain.push_str(&format!(",setsar=1[v{n}]"));
    chain
}

/// A JPEG picture of the clip at `at` seconds, fitted inside `width` x `height`.
pub fn thumbnail(
    tools: &Tools,
    media: &Media,
    at: f64,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    let mut args: Vec<OsString> = Vec::new();
    let mut filter = String::new();
    if media.kind == Kind::Photo {
        args.push("-noautorotate".into());
        filter.push_str(orientation_filter(media.orientation));
    } else {
        args.push("-ss".into());
        args.push(format!("{at:.3}").into());
    }
    args.push("-i".into());
    args.push(media.path.clone().into());
    filter.push_str(&format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,format=yuvj420p"
    ));
    for a in [
        "-frames:v",
        "1",
        "-vf",
        &filter,
        "-c:v",
        "mjpeg",
        "-q:v",
        "4",
        "-f",
        "image2pipe",
        "pipe:1",
    ] {
        args.push(a.into());
    }
    let jpeg = tools.pipe(args)?;
    if jpeg.is_empty() {
        bail!("no picture at {at:.1} s in {}", media.name());
    }
    Ok(jpeg)
}

/// Breaks text between words so no line is longer than `width`, where possible.
/// The second title line, broken up so that a long trip stays readable.
fn subtitle_lines(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    wrap(text.trim(), 48).lines().map(String::from).collect()
}

fn wrap(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut length = 0;
    for word in text.split_whitespace() {
        let size = word.chars().count();
        if length > 0 && length + size + 1 > width {
            out.push('\n');
            length = 0;
        } else if length > 0 {
            out.push(' ');
            length += 1;
        }
        out.push_str(word);
        length += size;
    }
    out
}

struct Job<'a> {
    tools: &'a Tools,
    items: &'a [Item],
    settings: &'a Settings,
    plan: &'a Plan,
    dir: &'a Path,
    title_font: bool,
    credit_font: bool,
    /// Cache key of each shot's segment.
    keys: Vec<String>,
}

/// A name for a cached part, from everything that goes into it.
fn key_of(parts: &[&str]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (crate::VERSION, parts).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

impl Job<'_> {
    /// Takes `name` from the cache, or makes it with `make` and keeps a copy.
    fn cached(&self, key: &str, name: &str, make: impl FnOnce() -> Result<()>) -> Result<()> {
        let Some(cache) = &self.settings.cache else {
            return make();
        };
        let stored = cache.join(format!("{key}.mp4"));
        if stored.is_file() && std::fs::copy(&stored, self.dir.join(name)).is_ok() {
            return Ok(());
        }
        make()?;
        // Copied under a passing name first, so a half-written file is never reused.
        let passing = cache.join(format!("{key}.{}.tmp", std::process::id()));
        if std::fs::copy(self.dir.join(name), &passing).is_ok()
            && std::fs::rename(&passing, &stored).is_err()
        {
            let _ = std::fs::remove_file(&passing);
        }
        Ok(())
    }

    fn segment(&self, i: usize) -> Result<()> {
        let name = format!("seg{i}.mp4");
        self.cached(&self.keys[i], &name, || {
            let shot = &self.plan.shots[i];
            self.tools
                .run(self.segment_command(i), Some(self.dir))
                .with_context(|| {
                    let names: Vec<String> = shot
                        .sources
                        .iter()
                        .map(|s| self.items[s.item].media.name())
                        .collect();
                    format!("could not render {}", names.join(" + "))
                })
        })
    }

    /// Everything that determines what segment `i` looks like.
    fn segment_key(&self, i: usize) -> String {
        let mut parts = vec![format!("{:?}", self.segment_command(i))];
        parts.extend(self.plan.shots[i].caption.clone());
        for source in &self.plan.shots[i].sources {
            let changed = std::fs::metadata(&self.items[source.item].media.path)
                .map(|m| (m.len(), m.modified().ok()));
            parts.push(format!("{changed:?}"));
        }
        for (used, file) in [
            (i == 0 && self.title_font, "title.txt"),
            (i == 0 && self.title_font, "subtitle.txt"),
            (
                i + 1 == self.plan.shots.len() && self.credit_font,
                "credit.txt",
            ),
        ] {
            if used {
                parts.push(std::fs::read_to_string(self.dir.join(file)).unwrap_or_default());
            }
        }
        key_of(&parts.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn segment_command(&self, i: usize) -> Vec<OsString> {
        let shot: &Shot = &self.plan.shots[i];
        let theme = self.settings.theme;
        let frames = self.plan.segment_frames(i);
        let seconds = f64::from(frames) / f64::from(FPS);
        let (w, h) = self.settings.dimensions();

        let count = shot.sources.len() as u32;
        let stacked = self.settings.aspect == Aspect::Tall;
        let gap = if count > 1 { (w.min(h) / 180) & !1 } else { 0 };
        let (cw, ch) = if stacked {
            (w, ((h - gap * (count - 1)) / count) & !1)
        } else {
            (((w - gap * (count - 1)) / count) & !1, h)
        };

        let mut args: Vec<OsString> = Vec::new();
        let mut graph = Vec::new();
        for (n, source) in shot.sources.iter().enumerate() {
            let media = &self.items[source.item].media;
            let length = format!("{:.3}", seconds + 0.5);
            if media.kind == Kind::Photo {
                for a in ["-loop", "1", "-framerate", "30", "-noautorotate", "-t"] {
                    args.push(a.into());
                }
                args.push(length.into());
            } else {
                for a in ["-ss", &format!("{:.3}", source.start), "-t", &length] {
                    args.push(a.into());
                }
            }
            args.push("-i".into());
            args.push(media.path.clone().into());
            graph.push(source_chain(media, n, cw, ch, frames));
        }

        let mut last = String::new();
        for n in 0..count {
            last.push_str(&format!("[v{n}]"));
        }
        if count > 1 {
            // Pad every cell but the last with the gap, then stack.
            let mut padded = String::new();
            for n in 0..count - 1 {
                let (pw, ph) = if stacked {
                    (cw, ch + gap)
                } else {
                    (cw + gap, ch)
                };
                graph.push(format!(
                    "[v{n}]pad={pw}:{ph}:0:0:color={}[p{n}]",
                    theme.background
                ));
                padded.push_str(&format!("[p{n}]"));
            }
            padded.push_str(&format!("[v{}]", count - 1));
            let stack = if stacked { "vstack" } else { "hstack" };
            last = format!("{padded}{stack}=inputs={count},");
        }

        // Short clips hold their last frame. Rounding can leave the stack a few
        // pixels small, so scale to the exact size.
        let mut finish = format!(
            "{last}scale={w}:{h},setsar=1,tpad=stop_mode=clone:stop_duration={seconds:.3},{}",
            theme.grade
        );
        if theme.letterbox && self.settings.aspect == Aspect::Wide {
            let bar = h / 10;
            finish.push_str(&format!(
                ",drawbox=x=0:y=0:w=iw:h={bar}:color=black:t=fill,\
                 drawbox=x=0:y=ih-{bar}:w=iw:h={bar}:color=black:t=fill"
            ));
        }
        if i == 0 && self.title_font {
            // Relative file names, so nothing in the text or a path needs escaping.
            let scale = f64::from(self.settings.title_scale.clamp(0.5, 1.6));
            let size_for = |text: &str, most: u32| {
                let chars = text.trim().chars().count().max(1) as u32;
                let size = f64::from(most) * scale;
                (size as u32).min(w * 3 / 2 / chars).max(8)
            };
            let size = size_for(&self.settings.title, w.min(h) / 9);
            let lines = subtitle_lines(&self.settings.subtitle);
            let longest = lines.iter().max_by_key(|l| l.chars().count());
            let small = size_for(longest.map_or("", String::as_str), w.min(h) / 20);
            let below = small * 4 / 3 * (lines.len() as u32).saturating_sub(1);
            let end = (seconds - 0.2).max(0.5);
            let top = if self.settings.title_low {
                (h * 7 / 10).saturating_sub(below)
            } else {
                (h / 2).saturating_sub((size + small) * 2 / 3 + below / 2)
            };
            let mut texts = vec![(String::from("title.txt"), size, top)];
            if self.settings.title.trim().is_empty() {
                texts.clear();
            }
            for n in 0..lines.len() as u32 {
                let y = top + size * 5 / 4 + n * (small * 4 / 3);
                texts.push((format!("subtitle{n}.txt"), small, y));
            }
            for (file, size, y) in texts {
                finish.push_str(&format!(
                    ",drawtext=fontfile=font.ttf:textfile={file}:expansion=none:\
                     fontsize={size}:fontcolor={}:shadowcolor=black@0.6:shadowx=3:shadowy=3:\
                     x=(w-text_w)/2:y={y}:\
                     alpha='if(lt(t,0.4),t/0.4,if(lt(t,{end:.2}),1,max(0,({seconds:.2}-t)/0.2)))'",
                    theme.title_color
                ));
            }
        }
        if i + 1 == self.plan.shots.len() && self.credit_font {
            let size = (w.min(h) / 36).max(10);
            finish.push_str(&format!(
                ",drawtext=fontfile=credit.ttf:textfile=credit.txt:expansion=none:\
                 fontsize={size}:fontcolor=white:box=1:boxcolor=black@0.5:boxborderw=6:\
                 x=(w-text_w)/2:y=h-text_h-h/20"
            ));
        }
        if shot.caption.as_ref().is_some_and(|c| !c.trim().is_empty()) {
            let size = (w.min(h) / 18).max(12);
            // Out of the way of the title on the opening shot.
            let y = if i == 0 && self.title_font {
                "h/8"
            } else {
                "h-text_h-h/7"
            };
            let end = (seconds - 0.2).max(0.5);
            finish.push_str(&format!(
                ",drawtext=fontfile=caption.ttf:textfile=caption{i}.txt:expansion=none:\
                 fontsize={size}:fontcolor=white:shadowcolor=black@0.7:shadowx=2:shadowy=2:\
                 x=w/20:y={y}:\
                 alpha='if(lt(t,0.4),t/0.4,if(lt(t,{end:.2}),1,max(0,({seconds:.2}-t)/0.2)))'"
            ));
        }
        let fade = FPS / 2;
        if i == 0 {
            finish.push_str(&format!(
                ",fade=t=in:s=0:n={fade}:color={}",
                theme.background
            ));
        }
        if i + 1 == self.plan.shots.len() {
            finish.push_str(&format!(
                ",fade=t=out:s={}:n={fade}:color={}",
                frames.saturating_sub(fade),
                theme.background
            ));
        }
        finish.push_str(",format=yuv420p[out]");
        graph.push(finish);

        for a in ["-filter_complex", &graph.join(";"), "-map", "[out]", "-an"] {
            args.push(a.into());
        }
        args.push("-frames:v".into());
        args.push(frames.to_string().into());
        args.extend(self.tools.video_codec(16));
        args.push(format!("seg{i}.mp4").into());
        args
    }

    fn encode_part(&self, inputs: &[usize], graph: &str, frames: u32, name: &str) -> Result<()> {
        let mut args: Vec<OsString> = Vec::new();
        for i in inputs {
            args.push("-i".into());
            args.push(format!("seg{i}.mp4").into());
        }
        for a in ["-filter_complex", graph, "-map", "[out]", "-frames:v"] {
            args.push(a.into());
        }
        args.push(frames.to_string().into());
        args.extend(self.tools.video_codec(19));
        for a in ["-video_track_timescale", "15360", name] {
            args.push(a.into());
        }
        self.tools.run(args, Some(self.dir))
    }

    /// The part of shot `i` that no transition touches.
    fn body(&self, i: usize) -> Result<()> {
        let start = self.plan.join_before(i);
        let end = self.plan.segment_frames(i) - self.plan.join_after(i);
        let graph = format!(
            "[0:v]trim=start_frame={start}:end_frame={end},setpts=PTS-STARTPTS,fps={FPS}[out]"
        );
        let name = format!("body{i}.mp4");
        let key = key_of(&[&self.keys[i], &graph]);
        self.cached(&key, &name, || {
            self.encode_part(&[i], &graph, end - start, &name)
        })
    }

    /// The blend from shot `i` into the next. Hard cuts have none.
    fn transition(&self, i: usize) -> Result<()> {
        let join = &self.plan.joins[i];
        let t = join.frames;
        if t == 0 {
            return Ok(());
        }
        let from = self.plan.segment_frames(i) - t;
        let graph = format!(
            "[0:v]trim=start_frame={from},setpts=PTS-STARTPTS,fps={FPS}[a];\
             [1:v]trim=end_frame={t},setpts=PTS-STARTPTS,fps={FPS}[b];\
             [a][b]xfade=transition={}:duration={:.4}:offset=0,format=yuv420p[out]",
            join.name,
            f64::from(t) / f64::from(FPS),
        );
        let name = format!("join{i}.mp4");
        let key = key_of(&[&self.keys[i], &self.keys[i + 1], &graph]);
        self.cached(&key, &name, || {
            self.encode_part(&[i, i + 1], &graph, t, &name)
        })
    }
}

/// Runs `job(0..count)` on a few threads, stopping at the first error or on cancel.
fn parallel(
    count: usize,
    cancel: &AtomicBool,
    done: &(dyn Fn(usize) + Sync),
    job: &(dyn Fn(usize) -> Result<()> + Sync),
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let failure = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(count) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let failed = failure.lock().is_ok_and(|f| f.is_some());
                    if i >= count || failed || cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    match job(i) {
                        Ok(()) => done(finished.fetch_add(1, Ordering::SeqCst) + 1),
                        Err(e) => {
                            if let Ok(mut f) = failure.lock() {
                                f.get_or_insert(e);
                            }
                        }
                    }
                }
            });
        }
    });
    if cancel.load(Ordering::SeqCst) {
        bail!("cancelled");
    }
    match failure.into_inner() {
        Ok(Some(e)) => Err(e),
        _ => Ok(()),
    }
}

/// The clips' own sound as one track, shot by shot. Each piece is exactly as long
/// as its shot, silent where the clip has none.
fn clip_track(ctx: &Job, cancel: &AtomicBool) -> Result<()> {
    let mut list = String::new();
    for (i, shot) in ctx.plan.shots.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            bail!("cancelled");
        }
        let source = shot.sources[0];
        let media = &ctx.items[source.item].media;
        let length = f64::from(ctx.plan.frames[i]) / f64::from(FPS);
        let samples = u64::from(ctx.plan.frames[i]) * u64::from(48_000 / FPS);
        let mut args: Vec<OsString> = Vec::new();
        if media.has_audio {
            for a in ["-ss", &format!("{:.3}", source.start), "-vn", "-i"] {
                args.push(a.into());
            }
            args.push(media.path.clone().into());
        } else {
            for a in ["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"] {
                args.push(a.into());
            }
        }
        let filter = format!(
            "aresample=48000,aformat=channel_layouts=stereo,apad,atrim=end_sample={samples},\
             afade=t=in:d=0.1,afade=t=out:st={:.3}:d=0.1",
            (length - 0.1).max(0.0)
        );
        for a in [
            "-af",
            &filter,
            "-c:a",
            "pcm_s16le",
            &format!("sound{i}.wav"),
        ] {
            args.push(a.into());
        }
        ctx.tools.run(args, Some(ctx.dir))?;
        list.push_str(&format!("file sound{i}.wav\n"));
    }
    std::fs::write(ctx.dir.join("sounds.txt"), list)?;
    ctx.tools.run(
        [
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            "sounds.txt",
            "-c",
            "copy",
            "clips.wav",
        ],
        Some(ctx.dir),
    )
}

/// Lays the music, and optionally the clips' own sound, under the picture.
fn mix_audio(ctx: &Job, seconds: f64, output: &Path, cancel: &AtomicBool) -> Result<()> {
    let settings = ctx.settings;
    let mut args: Vec<OsString> = vec!["-i".into(), "picture.mp4".into()];
    let mut graph = Vec::new();
    let mut labels = String::new();
    let mut inputs = 0;

    if let Some(music) = &settings.music {
        inputs += 1;
        args.push("-i".into());
        args.push(music.clone().into());
        graph.push(format!(
            "[{inputs}:a]aresample=48000,aformat=channel_layouts=stereo[a{inputs}]"
        ));
        labels.push_str(&format!("[a{inputs}]"));
    }
    if settings.clip_volume > 0.0 {
        clip_track(ctx, cancel)?;
        inputs += 1;
        args.push("-i".into());
        args.push("clips.wav".into());
        graph.push(format!(
            "[{inputs}:a]volume={}[a{inputs}]",
            settings.clip_volume
        ));
        labels.push_str(&format!("[a{inputs}]"));
    }

    if inputs > 0 {
        let fade = (seconds - 2.0).max(0.0);
        graph.push(format!(
            "{labels}amix=inputs={inputs}:normalize=0:duration=longest,alimiter=limit=0.95,\
             apad,atrim=0:{seconds:.3},afade=t=out:st={fade:.3}:d=2[a]"
        ));
        let graph = graph.join(";");
        for a in [
            "-filter_complex",
            &graph,
            "-map",
            "0:v",
            "-map",
            "[a]",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
        ] {
            args.push(a.into());
        }
    } else {
        for a in ["-map", "0:v"] {
            args.push(a.into());
        }
    }
    if !settings.credit.trim().is_empty() {
        args.push("-metadata".into());
        args.push(format!("comment=Music: {}", settings.credit.trim()).into());
    }
    for a in ["-c:v", "copy", "-movflags", "+faststart"] {
        args.push(a.into());
    }
    args.push(output.into());
    ctx.tools.run(args, Some(ctx.dir))
}

/// Beat grid of the chosen music, or a steady default without it.
pub fn beat_of(tools: &Tools, settings: &Settings) -> Result<Beat> {
    Ok(match &settings.music {
        Some(path) => music::analyze(tools, path)?,
        None => Beat::silent(),
    })
}

/// The automatic edit: which moments, in what order, for how many beats.
pub fn auto_edit(
    items: &[Item],
    settings: &Settings,
    beat: &Beat,
) -> Result<(Timeline, Vec<plan::LeftOut>)> {
    let mut beat = *beat;
    if settings.past_music {
        beat.duration = f64::INFINITY;
    }
    let (mut timeline, left_out) = plan::build(
        items,
        settings.theme,
        &beat,
        settings.target_secs,
        settings.aspect == Aspect::Tall,
    )?;
    // An opening title needs long enough on screen to be read.
    if !(settings.title.trim().is_empty() && settings.subtitle.trim().is_empty())
        && let Some(first) = timeline.shots.first_mut()
    {
        let readable = (3.0 / beat.period).ceil() as u32;
        first.beats = first.beats.max(readable.min(64));
    }
    Ok((timeline, left_out))
}

/// Makes the automatic edit and renders it.
pub fn render(
    tools: &Tools,
    items: &[Item],
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &(dyn Fn(f32, &str) + Sync),
) -> Result<Summary> {
    progress(0.0, "Listening to the music");
    let beat = beat_of(tools, settings)?;
    let (timeline, _) = auto_edit(items, settings, &beat)?;
    render_timeline(tools, items, &timeline, settings, cancel, progress)
}

pub fn render_timeline(
    tools: &Tools,
    items: &[Item],
    timeline: &Timeline,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &(dyn Fn(f32, &str) + Sync),
) -> Result<Summary> {
    // The work folder is the process directory for ffmpeg, so user paths must be absolute.
    let output = std::path::absolute(&settings.output)?;
    let music_path = settings
        .music
        .as_ref()
        .map(std::path::absolute)
        .transpose()?;
    let mut items = items.to_vec();
    for item in &mut items {
        item.media.path = std::path::absolute(&item.media.path)?;
        if item.media.path == output {
            bail!("the output would overwrite one of the source files");
        }
    }
    if music_path.as_ref() == Some(&output) {
        bail!("the output would overwrite the music file");
    }
    let settings = Settings {
        output: output.clone(),
        music: music_path,
        ..settings.clone()
    };

    timeline.validate(items.len())?;
    let plan = timeline.plan(settings.theme, FPS);
    let work = WorkDir::new()?;
    let mut title_font = false;
    if !(settings.title.trim().is_empty() && settings.subtitle.trim().is_empty()) {
        let font = font_file(settings.theme.serif_title)
            .context("no suitable font found for the title; clear the title to continue")?;
        std::fs::copy(font, work.0.join("font.ttf"))?;
        let text = if settings.theme.uppercase_title {
            settings.title.to_uppercase()
        } else {
            settings.title.clone()
        };
        std::fs::write(work.0.join("title.txt"), text.trim())?;
        for (n, line) in subtitle_lines(&settings.subtitle).iter().enumerate() {
            std::fs::write(work.0.join(format!("subtitle{n}.txt")), line)?;
        }
        title_font = true;
    }
    let mut credit_font = false;
    let credit = settings.credit.trim();
    if settings.show_credit && !credit.is_empty() {
        let font = font_file(false)
            .context("no suitable font found for the credit; turn it off to continue")?;
        std::fs::copy(font, work.0.join("credit.ttf"))?;
        std::fs::write(work.0.join("credit.txt"), wrap(credit, 58))?;
        credit_font = true;
    }
    for (i, shot) in plan.shots.iter().enumerate() {
        let Some(caption) = shot.caption.as_ref().filter(|c| !c.trim().is_empty()) else {
            continue;
        };
        let font = font_file(false)
            .context("no suitable font found for captions; clear them to continue")?;
        std::fs::copy(font, work.0.join("caption.ttf"))?;
        std::fs::write(work.0.join(format!("caption{i}.txt")), caption.trim())?;
    }
    if let Some(cache) = &settings.cache {
        std::fs::create_dir_all(cache)?;
    }
    let mut ctx = Job {
        tools,
        items: &items,
        settings: &settings,
        plan: &plan,
        dir: &work.0,
        title_font,
        credit_font,
        keys: Vec::new(),
    };
    ctx.keys = (0..plan.shots.len()).map(|i| ctx.segment_key(i)).collect();
    let ctx = ctx;

    let shots = plan.shots.len();
    let joins = shots - 1;
    parallel(
        shots,
        cancel,
        &|n| progress(0.7 * n as f32 / shots as f32, "Rendering shots"),
        &|i| ctx.segment(i),
    )?;
    parallel(
        shots + joins,
        cancel,
        &|n| {
            progress(
                0.7 + 0.25 * n as f32 / (shots + joins) as f32,
                "Adding transitions",
            );
        },
        &|i| {
            if i < shots {
                ctx.body(i)
            } else {
                ctx.transition(i - shots)
            }
        },
    )?;

    progress(0.95, "Adding the soundtrack");
    let mut list = String::new();
    for i in 0..shots {
        list.push_str(&format!("file body{i}.mp4\n"));
        if plan.join_after(i) > 0 {
            list.push_str(&format!("file join{i}.mp4\n"));
        }
    }
    std::fs::write(work.0.join("parts.txt"), list)?;
    tools.run(
        [
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            "parts.txt",
            "-c",
            "copy",
            "picture.mp4",
        ],
        Some(&work.0),
    )?;

    // A part that came out short would silently push the cuts off the beat.
    let found = tools.probe_json(&work.0.join("picture.mp4"))?["streams"][0]["nb_frames"]
        .as_str()
        .and_then(|n| n.parse::<u32>().ok());
    if found != Some(plan.total_frames()) {
        bail!(
            "the joined picture has {found:?} frames, expected {}",
            plan.total_frames()
        );
    }

    let seconds = f64::from(plan.total_frames()) / f64::from(FPS);
    // Written beside the target first, so a failure never leaves half a video there.
    let partial = output.with_extension("partial.mp4");
    if let Err(e) = mix_audio(&ctx, seconds, &partial, cancel) {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, &output)
        .with_context(|| format!("could not save {}", output.display()))?;
    progress(1.0, "Done");
    Ok(Summary {
        seconds,
        shots,
        bpm: settings.music.is_some().then_some(60.0 / timeline.period),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_abandoned_work_folders() {
        let root = WorkDir::new().unwrap();
        let running = root.0.join("goodbits-1-1");
        let crashed = root.0.join("goodbits-2-2");
        let other = root.0.join("goodbits-montage");
        for dir in [&running, &crashed, &other] {
            std::fs::create_dir(dir).unwrap();
            std::fs::File::create(dir.join(LOCK)).unwrap();
        }
        let owner = std::fs::File::open(running.join(LOCK)).unwrap();
        owner.try_lock().unwrap();
        remove_abandoned_work_dirs(&root.0);
        assert!(running.exists() && other.exists());
        assert!(!crashed.exists());
    }
}
