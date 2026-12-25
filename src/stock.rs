//! Stock music: a catalog of CC BY 4.0 tracks, fetched from the composers' own
//! sites when someone asks for one. `scripts/update_catalog.py` builds the catalog.
//!
//! The files are deliberately not shipped with the program: composers do not all
//! allow them to be passed on by themselves, only as part of a video or the like.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Deserialize, Serialize)]
pub struct Track {
    /// Also the file name in the cache.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub url: String,
    pub seconds: u32,
    pub moods: Vec<String>,
}

/// No track is near this size; anything bigger is not what we asked for.
const LIMIT: u64 = 60 * 1024 * 1024;

/// Every track on offer, in title order.
pub fn tracks() -> &'static [Track] {
    static TRACKS: OnceLock<Vec<Track>> = OnceLock::new();
    // The catalog is compiled in and a test reads it, so it cannot fail later.
    TRACKS.get_or_init(|| serde_json::from_str(include_str!("catalog.json")).unwrap_or_default())
}

impl Track {
    /// The attribution in the form each composer asks for, noting that we edit
    /// the music, as the licence requires.
    pub fn credit(&self) -> String {
        let title = &self.title;
        if self.artist == "Scott Buckley" {
            format!(
                "'{title}' by Scott Buckley - released under CC-BY 4.0. \
                 www.scottbuckley.com.au (edited to fit)"
            )
        } else if self.artist == "Jason Shaw" {
            format!(
                "\"{title}\" by Jason Shaw (audionautix.com). Licensed under Creative Commons: \
                 By Attribution 4.0 http://creativecommons.org/licenses/by/4.0/ (edited to fit)"
            )
        } else {
            format!(
                "\"{title}\" {} (incompetech.com) Licensed under Creative Commons: \
                 By Attribution 4.0 http://creativecommons.org/licenses/by/4.0/ (edited to fit)",
                self.artist
            )
        }
    }

    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.mp3", self.id))
    }
}

pub fn by_id(id: &str) -> Option<&'static Track> {
    tracks().iter().find(|t| t.id == id)
}

#[derive(Serialize)]
pub struct Listing {
    #[serde(flatten)]
    pub track: &'static Track,
    pub credit: String,
    /// Whether the composer's site lets a player outside it stream the track.
    pub stream: bool,
    /// Where the downloaded file is, if it has been fetched.
    pub path: Option<PathBuf>,
}

pub fn listing(dir: &Path) -> Vec<Listing> {
    tracks()
        .iter()
        .map(|track| Listing {
            track,
            credit: track.credit(),
            stream: track.artist != "Jason Shaw",
            path: Some(track.path(dir)).filter(|p| p.is_file()),
        })
        .collect()
}

/// Whether the data starts like an MP3 file, and not like an error page.
fn is_mp3(head: &[u8]) -> bool {
    head.starts_with(b"ID3") || matches!(head, [0xFF, b, ..] if b & 0xE0 == 0xE0)
}

/// Copies `source` into `target` by way of a partial file, so an interrupted
/// download is never mistaken for a track.
fn save(
    mut source: impl Read,
    total: Option<u64>,
    target: &Path,
    progress: &dyn Fn(f32),
) -> Result<()> {
    let partial = target.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&partial)?;
        let mut buffer = vec![0; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = source
                .read(&mut buffer)
                .context("the download was interrupted")?;
            if n == 0 {
                break;
            }
            if done == 0 && !is_mp3(&buffer[..n]) {
                bail!("the site did not send a music file");
            }
            done += n as u64;
            if done > LIMIT {
                bail!("the file is far larger than a music track");
            }
            file.write_all(&buffer[..n])?;
            if let Some(total) = total.filter(|t| *t > 0) {
                progress(done as f32 / total as f32);
            }
        }
        if done == 0 || total.is_some_and(|t| t != done) {
            bail!("the download is incomplete");
        }
        file.flush()?;
        drop(file);
        std::fs::rename(&partial, target)?;
        Ok(())
    })();
    if result.is_err() {
        // There may be nothing to remove.
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// Returns the local file of `track`, downloading it first if needed.
pub fn fetch(track: &Track, dir: &Path, progress: &dyn Fn(f32)) -> Result<PathBuf> {
    let target = track.path(dir);
    if target.is_file() {
        return Ok(target);
    }
    std::fs::create_dir_all(dir)?;
    if !track.url.starts_with("https://") {
        bail!(
            "refusing to download '{}' over an insecure link",
            track.title
        );
    }
    let response = ureq::get(&track.url)
        .header(
            "User-Agent",
            concat!("the-good-bits/", env!("GOODBITS_VERSION")),
        )
        .call()
        .with_context(|| format!("could not download '{}' by {}", track.title, track.artist))?;
    let total = response.body().content_length();
    save(response.into_body().into_reader(), total, &target, progress)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("goodbits-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_complete_download_is_kept_and_others_are_not() {
        let dir = temp("save");
        let whole = dir.join("a.mp3");
        save(&b"ID345"[..], Some(5), &whole, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&whole).unwrap(), b"ID345");

        for (data, total) in [(&b"ID3"[..], Some(5)), (&b"<html>"[..], Some(6))] {
            let bad = dir.join("b.mp3");
            assert!(save(data, total, &bad, &|_| {}).is_err());
            assert!(!bad.exists() && !bad.with_extension("part").exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_catalog_track_is_unique_safe_and_credited() {
        assert!(tracks().len() > 1000);
        let mut ids = std::collections::HashSet::new();
        for track in tracks() {
            assert!(ids.insert(&track.id), "{} twice", track.id);
            assert!(
                track
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
            );
            assert!(track.url.starts_with("https://"), "{}", track.url);
            assert!(track.credit().contains(&track.title));
            assert!(track.credit().chars().count() <= 300, "{}", track.title);
            assert!(!track.moods.is_empty());
        }
    }
}
