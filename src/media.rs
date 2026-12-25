//! Finding clips and photos and reading their properties.

use crate::ffmpeg::Tools;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const VIDEO_EXT: &[&str] = &["mp4", "mov", "m4v", "mkv", "avi", "mts", "webm", "3gp"];
const PHOTO_EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp"];

/// A file that will not be used, and why, in words a person can act on.
#[derive(Clone, Debug, Serialize)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Photo,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    pub path: PathBuf,
    pub kind: Kind,
    /// Seconds; zero for photos.
    pub duration: f64,
    /// Size as displayed, after rotation.
    pub width: u32,
    pub height: u32,
    /// Capture time in seconds since the epoch, used for ordering.
    pub taken: i64,
    pub hdr: bool,
    pub has_audio: bool,
    /// EXIF orientation (1 to 8) of a photo.
    pub orientation: u32,
    /// Where it was taken, as latitude and longitude, if the camera recorded it.
    pub location: Option<(f64, f64)>,
}

impl Media {
    pub fn is_portrait(&self) -> bool {
        self.height > self.width
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Reads "YYYY-MM-DDTHH:MM:SS" or the EXIF form "YYYY:MM:DD HH:MM:SS".
pub fn parse_time(text: &str) -> Option<i64> {
    let n: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(6)
        .filter_map(|s| s.parse().ok())
        .collect();
    if n.len() < 6 || n[0] < 1971 {
        return None;
    }
    Some(days_from_civil(n[0], n[1], n[2]) * 86_400 + n[3] * 3600 + n[4] * 60 + n[5])
}

fn modified(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// A usable position: within range and not the "no fix yet" point at 0, 0.
fn position(lat: f64, lon: f64) -> Option<(f64, f64)> {
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0)).then_some((lat, lon))
}

/// Reads the ISO 6709 form phones put in video files, such as "+35.68+139.69+040/".
fn parse_location(text: &str) -> Option<(f64, f64)> {
    let second = text.get(1..)?.find(['+', '-'])? + 1;
    let (lat, rest) = text.split_at(second);
    let end = rest
        .get(1..)?
        .find(['+', '-', '/'])
        .map_or(rest.len(), |i| i + 1);
    position(lat.parse().ok()?, rest[..end].parse().ok()?)
}

/// One coordinate of a photo, stored as degrees, minutes, seconds and a side.
fn coordinate(data: &exif::Exif, value: exif::Tag, side: exif::Tag, negative: u8) -> Option<f64> {
    let exif::Value::Rational(parts) = &data.get_field(value, exif::In::PRIMARY)?.value else {
        return None;
    };
    let degrees: f64 = parts
        .iter()
        .zip([1.0, 60.0, 3600.0])
        .map(|(part, divisor)| part.to_f64() / divisor)
        .sum();
    let exif::Value::Ascii(letters) = &data.get_field(side, exif::In::PRIMARY)?.value else {
        return None;
    };
    let south_or_west = letters.first()?.first() == Some(&negative);
    Some(if south_or_west { -degrees } else { degrees })
}

#[derive(Default)]
struct Exif {
    orientation: u32,
    taken: Option<i64>,
    location: Option<(f64, f64)>,
}

fn exif_info(path: &Path) -> Exif {
    let plain = Exif {
        orientation: 1,
        ..Exif::default()
    };
    let Ok(file) = File::open(path) else {
        return plain;
    };
    let Ok(data) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else {
        return plain;
    };
    let orientation = data
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1);
    let taken = data
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .and_then(|f| parse_time(&f.display_value().to_string()));
    use exif::Tag;
    let location = coordinate(&data, Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')
        .zip(coordinate(
            &data,
            Tag::GPSLongitude,
            Tag::GPSLongitudeRef,
            b'W',
        ))
        .and_then(|(lat, lon)| position(lat, lon));
    Exif {
        orientation,
        taken,
        location,
    }
}

pub fn probe(tools: &Tools, path: &Path) -> Result<Media> {
    let ext = extension(path);
    let kind = if PHOTO_EXT.contains(&ext.as_str()) {
        Kind::Photo
    } else {
        Kind::Video
    };
    let json = tools.probe_json(path)?;
    let streams = json["streams"].as_array().context("no streams")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .context("no picture in file")?;
    let mut width = video["width"].as_u64().context("no width")? as u32;
    let mut height = video["height"].as_u64().context("no height")? as u32;

    let mut duration = 0.0;
    let mut orientation = 1;
    let taken;
    let location;
    if kind == Kind::Photo {
        Exif {
            orientation,
            taken,
            location,
        } = exif_info(path);
        if orientation >= 5 {
            std::mem::swap(&mut width, &mut height);
        }
    } else {
        duration = json["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .context("unknown duration")?;
        let rotation = video["side_data_list"]
            .as_array()
            .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()))
            .or_else(|| {
                video["tags"]["rotate"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
            })
            .unwrap_or(0.0);
        if (rotation.abs() as i64) % 180 == 90 {
            std::mem::swap(&mut width, &mut height);
        }
        taken = json["format"]["tags"]["creation_time"]
            .as_str()
            .and_then(parse_time);
        let tags = &json["format"]["tags"];
        location = ["com.apple.quicktime.location.ISO6709", "location"]
            .iter()
            .find_map(|key| tags[key].as_str().and_then(parse_location));
    }

    let transfer = video["color_transfer"].as_str().unwrap_or("");
    Ok(Media {
        path: path.to_path_buf(),
        kind,
        duration,
        width,
        height,
        taken: taken.unwrap_or_else(|| modified(path)),
        hdr: matches!(transfer, "arib-std-b67" | "smpte2084"),
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
        orientation,
        location,
    })
}

fn unsupported_reason(ext: &str) -> String {
    match ext {
        "heic" | "heif" => {
            "iPhone HEIC photo, which is not readable yet. Export it as JPEG.".into()
        }
        "" => "Not a video or photo (no file extension).".into(),
        _ => format!("Not a supported video or photo type (.{ext})."),
    }
}

pub fn is_media(path: &Path) -> bool {
    let ext = extension(path);
    VIDEO_EXT.contains(&ext.as_str()) || PHOTO_EXT.contains(&ext.as_str())
}

pub fn skip(path: PathBuf) -> Skipped {
    let reason = unsupported_reason(&extension(&path));
    Skipped { path, reason }
}

/// Media files in `folder` (including subfolders), plus everything left aside.
pub fn find_files(folder: &Path) -> Result<(Vec<PathBuf>, Vec<Skipped>)> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries =
            std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "Thumbs.db" | "desktop.ini") {
                continue;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                pending.push(path);
                continue;
            }
            // Earlier results must not end up inside the next montage.
            if name.starts_with("goodbits-") {
                continue;
            }
            if is_media(&path) {
                files.push(path);
            } else {
                skipped.push(skip(path));
            }
        }
    }
    files.sort();
    Ok((files, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_position_phones_write() {
        assert_eq!(
            parse_location("+35.6895+139.6917+040.000/"),
            Some((35.6895, 139.6917))
        );
        assert_eq!(
            parse_location("-33.8688+151.2093/"),
            Some((-33.8688, 151.2093))
        );
        assert_eq!(parse_location("+00.0000+000.0000/"), None);
        assert_eq!(parse_location("nowhere"), None);
    }

    #[test]
    fn parses_both_time_formats() {
        assert_eq!(parse_time("1971-01-01T00:00:00.000000Z"), Some(31_536_000));
        assert_eq!(
            parse_time("2026:12:25 10:00:00"),
            parse_time("2026-12-25 10:00:00")
        );
        assert_eq!(parse_time("garbage"), None);
    }
}
