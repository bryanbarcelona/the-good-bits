//! Locating and running FFmpeg. This is the only module that starts processes.

use anyhow::{Context, Result, bail};
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encoder {
    Nvenc,
    X264,
}

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub encoder: Encoder,
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The file in which the GUI remembers a hand-picked FFmpeg folder.
pub fn saved_dir_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("the-good-bits").join("ffmpeg-dir.txt"))
}

fn candidate_dirs(explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    dirs.extend(explicit.map(Path::to_path_buf));
    dirs.extend(std::env::var_os("GOODBITS_FFMPEG_DIR").map(PathBuf::from));
    if let Some(saved) = saved_dir_file().and_then(|f| std::fs::read_to_string(f).ok()) {
        dirs.push(PathBuf::from(saved.trim()));
    }
    if let Some(own) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(own.join("ffmpeg"));
        dirs.push(own);
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

impl Tools {
    pub fn locate(explicit: Option<&Path>) -> Result<Self> {
        for dir in candidate_dirs(explicit) {
            let ffmpeg = dir.join(exe("ffmpeg"));
            let ffprobe = dir.join(exe("ffprobe"));
            if ffmpeg.is_file() && ffprobe.is_file() {
                let mut tools = Tools {
                    ffmpeg,
                    ffprobe,
                    encoder: Encoder::X264,
                };
                if tools.nvenc_works() {
                    tools.encoder = Encoder::Nvenc;
                }
                return Ok(tools);
            }
        }
        bail!(
            "FFmpeg was not found. Put ffmpeg and ffprobe next to The Good Bits, add them to PATH, \
             or set GOODBITS_FFMPEG_DIR."
        )
    }

    fn nvenc_works(&self) -> bool {
        command(&self.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=256x256:d=0.1"])
            .args(["-c:v", "h264_nvenc", "-f", "null", "-"])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Arguments for a high-quality H.264 encode. `quality` is CRF-like: lower is better.
    pub fn video_codec(&self, quality: u32) -> Vec<OsString> {
        let q = quality.to_string();
        let args: Vec<&str> = match self.encoder {
            Encoder::Nvenc => vec![
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p5",
                "-rc",
                "vbr",
                "-cq",
                &q,
                "-b:v",
                "0",
            ],
            Encoder::X264 => vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", &q],
        };
        args.into_iter().map(OsString::from).collect()
    }

    /// Runs ffmpeg in `cwd` and reports the tail of stderr on failure.
    pub fn run<I, S>(&self, args: I, cwd: Option<&Path>) -> Result<()>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = command(&self.ffmpeg);
        cmd.args(["-hide_banner", "-v", "error", "-y"]).args(args);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        let out = cmd.output().context("could not start ffmpeg")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let lines: Vec<&str> = err.lines().collect();
            let tail = lines[lines.len().saturating_sub(12)..].join("\n");
            bail!("ffmpeg failed:\n{tail}");
        }
        Ok(())
    }

    /// Runs ffmpeg and returns what it wrote to stdout.
    pub fn pipe<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut child = command(&self.ffmpeg)
            .args(["-hide_banner", "-v", "quiet"])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not start ffmpeg")?;
        let mut data = Vec::new();
        child
            .stdout
            .take()
            .context("no stdout from ffmpeg")?
            .read_to_end(&mut data)?;
        child.wait()?;
        Ok(data)
    }

    pub fn probe_json(&self, path: &Path) -> Result<serde_json::Value> {
        let out = command(&self.ffprobe)
            .args(["-v", "error", "-print_format", "json"])
            .args(["-show_format", "-show_streams"])
            .arg(path)
            .output()
            .context("could not start ffprobe")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let detail = err
                .lines()
                .last()
                .unwrap_or("no details")
                .replace(&path.display().to_string(), "the file");
            bail!("damaged, unfinished or not really a video ({detail})");
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    }
}
