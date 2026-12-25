mod gui;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use reelsmith::ffmpeg::Tools;
use reelsmith::plan::Item;
use reelsmith::render::{Aspect, Settings};
use reelsmith::{VERSION, analyze, media, render, themes};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(version = VERSION, about = "Make a music montage from your clips and photos")]
struct Cli {
    /// Run without arguments to open the window.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List the available themes.
    Themes,
    /// Make a montage from a folder.
    Make(Box<Make>),
}

#[derive(Clone, Copy, ValueEnum)]
enum AspectArg {
    Wide,
    Tall,
    Square,
}

#[derive(clap::Args)]
struct Make {
    folder: PathBuf,
    #[arg(long, default_value = "clean")]
    theme: String,
    #[arg(long)]
    music: Option<PathBuf>,
    #[arg(long, default_value = "")]
    title: String,
    /// Target length in seconds. Without it every clip is used once.
    #[arg(long)]
    duration: Option<f64>,
    #[arg(long, value_enum, default_value_t = AspectArg::Wide)]
    aspect: AspectArg,
    /// Shorter side in pixels.
    #[arg(long, default_value_t = 1080, value_parser = clap::value_parser!(u32).range(240..=2160))]
    size: u32,
    /// Volume of the clips' own sound, 0 to 1.
    #[arg(long, default_value_t = 0.0)]
    clip_volume: f32,
    #[arg(short, long, default_value = "reelsmith-montage.mp4")]
    output: PathBuf,
    /// Folder containing ffmpeg and ffprobe.
    #[arg(long)]
    ffmpeg_dir: Option<PathBuf>,
}

fn make(args: Make) -> Result<()> {
    let theme = themes::by_name(&args.theme)
        .with_context(|| format!("unknown theme '{}', see `reelsmith themes`", args.theme))?;
    let tools = Tools::locate(args.ffmpeg_dir.as_deref())?;
    let (files, mut skipped) = media::find_files(&args.folder)?;
    let mut items = Vec::new();
    for (n, path) in files.iter().enumerate() {
        eprintln!("Looking at {}/{}: {}", n + 1, files.len(), path.display());
        match media::probe(&tools, path)
            .and_then(|m| analyze::analyze(&tools, &m).map(|a| Item::new(m, a)))
        {
            Ok(item) => items.push(item),
            Err(e) => skipped.push(format!("{}: {e:#}", path.display())),
        }
    }
    for note in &skipped {
        eprintln!("Skipped {note}");
    }
    if items.is_empty() {
        bail!("no usable clips or photos in {}", args.folder.display());
    }
    items.sort_by_key(|i| i.media.taken);

    let settings = Settings {
        theme,
        music: args.music,
        title: args.title,
        target_secs: args.duration,
        aspect: match args.aspect {
            AspectArg::Wide => Aspect::Wide,
            AspectArg::Tall => Aspect::Tall,
            AspectArg::Square => Aspect::Square,
        },
        size: args.size,
        clip_volume: args.clip_volume.clamp(0.0, 1.0),
        output: args.output,
    };
    let summary = render::render(
        &tools,
        &items,
        &settings,
        &AtomicBool::new(false),
        &|p, what| eprintln!("{:3.0}% {what}", p * 100.0),
    )?;
    let tempo = summary
        .bpm
        .map_or(String::new(), |b| format!(", cut to {b:.0} BPM"));
    println!(
        "Saved {} ({:.1} s, {} shots{tempo}, encoder: {:?})",
        settings.output.display(),
        summary.seconds,
        summary.shots,
        tools.encoder
    );
    Ok(())
}

/// Double-clicking the program on Windows would otherwise leave an empty console open.
fn hide_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            safe fn FreeConsole() -> i32;
        }
        FreeConsole();
    }
}

fn main() -> Result<()> {
    match Cli::parse().command {
        None => {
            hide_console();
            gui::run()
        }
        Some(Command::Themes) => {
            for t in themes::THEMES {
                println!("{:10} {}", t.name, t.description);
            }
            Ok(())
        }
        Some(Command::Make(args)) => make(*args),
    }
}
