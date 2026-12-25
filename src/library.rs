//! Importing many files at once, remembering what was already analyzed.

use crate::analyze::{self, Analysis};
use crate::ffmpeg::Tools;
use crate::media::{self, Media, Skipped};
use crate::plan::Item;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

/// Raise when the analysis changes, so old cache entries are not reused.
const CACHE_FORMAT: u32 = 3;

pub struct Import {
    /// Usable files, in capture order.
    pub items: Vec<Item>,
    pub skipped: Vec<Skipped>,
}

#[derive(Serialize, Deserialize)]
struct Cached {
    media: Media,
    analysis: Analysis,
}

/// A file name that changes whenever the source file does.
fn cache_file(dir: &Path, path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut hash = DefaultHasher::new();
    (CACHE_FORMAT, path, meta.len(), modified.as_nanos()).hash(&mut hash);
    Some(dir.join(format!("{:016x}.json", hash.finish())))
}

fn load_one(tools: &Tools, path: &Path, cache: Option<&Path>) -> Result<Item> {
    let entry = cache.and_then(|dir| cache_file(dir, path));
    if let Some(cached) = entry
        .as_ref()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice::<Cached>(&b).ok())
    {
        return Ok(Item::new(cached.media, cached.analysis));
    }
    let media = media::probe(tools, path)?;
    let analysis = analyze::analyze(tools, &media)?;
    let cached = Cached { media, analysis };
    if let Some(file) = entry {
        // A cache that cannot be written only costs time on the next import.
        let _ = serde_json::to_vec(&cached).map(|b| std::fs::write(file, b));
    }
    Ok(Item::new(cached.media, cached.analysis))
}

/// Told about each finished file: how many of how many, which one, and what was
/// read from it if it could be used.
pub type Progress<'a> = &'a (dyn Fn(usize, usize, &Path, Option<&Item>) + Sync);

/// Expands folders into files and analyzes them on several threads.
pub fn import(
    tools: &Tools,
    paths: &[PathBuf],
    cache: Option<&Path>,
    cancel: &AtomicBool,
    progress: Progress,
) -> Result<Import> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        if path.is_dir() {
            let (found, aside) = media::find_files(path)?;
            files.extend(found);
            skipped.extend(aside);
        } else if media::is_media(path) {
            files.push(path.clone());
        } else {
            skipped.push(media::skip(path.clone()));
        }
    }
    if let Some(dir) = cache {
        std::fs::create_dir_all(dir)?;
    }

    let total = files.len();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, |n| (n.get() / 4).clamp(2, 6));
    std::thread::scope(|scope| {
        for _ in 0..workers.min(total) {
            scope.spawn(|| {
                while !cancel.load(Ordering::SeqCst) {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(path) = files.get(i) else { break };
                    let result = load_one(tools, path, cache);
                    let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                    progress(n, total, path, result.as_ref().ok());
                    if let Ok(mut all) = results.lock() {
                        all.push((i, result));
                    }
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap_or_default();
    results.sort_by_key(|r| r.0);
    let mut items = Vec::new();
    for (i, result) in results {
        match result {
            Ok(item) => items.push(item),
            Err(e) => skipped.push(Skipped {
                path: files[i].clone(),
                reason: format!("{e:#}"),
            }),
        }
    }
    items.sort_by_key(|i| i.media.taken);
    Ok(Import { items, skipped })
}
