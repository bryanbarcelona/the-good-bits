//! Command line. The window is a separate program in `app/`.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use the_good_bits::ffmpeg::Tools;
use the_good_bits::render::{Aspect, Settings};
use the_good_bits::{VERSION, library, render, themes};

#[derive(Parser)]
#[command(name = "goodbits", version = VERSION, about = "Make a music montage from your clips and photos")]
struct Cli {
    #[command(subcommand)]
    command: Command,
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
    /// Music attribution to print on the last shot and store in the file.
    #[arg(long, default_value = "")]
    credit: String,
    /// Smaller line under the title, such as the date.
    #[arg(long, default_value = "")]
    subtitle: String,
    #[arg(short, long, default_value = "goodbits-montage.mp4")]
    output: PathBuf,
    /// Folder containing ffmpeg and ffprobe.
    #[arg(long)]
    ffmpeg_dir: Option<PathBuf>,
}

fn make(args: Make) -> Result<()> {
    let theme = themes::by_name(&args.theme)
        .with_context(|| format!("unknown theme '{}', see `goodbits themes`", args.theme))?;
    let tools = Tools::locate(args.ffmpeg_dir.as_deref())?;
    let cancel = AtomicBool::new(false);
    let found = library::import(
        &tools,
        std::slice::from_ref(&args.folder),
        None,
        &cancel,
        &|n, total, path, _| eprintln!("Looking at {n}/{total}: {}", path.display()),
    )?;
    for note in &found.skipped {
        eprintln!("Skipped {}: {}", note.path.display(), note.reason);
    }
    let items = found.items;
    eprintln!("{} usable, {} skipped", items.len(), found.skipped.len());
    if items.is_empty() {
        bail!("no usable clips or photos in {}", args.folder.display());
    }

    let settings = Settings {
        theme,
        music: args.music,
        title: args.title,
        target_secs: args.duration,
        past_music: false,
        aspect: match args.aspect {
            AspectArg::Wide => Aspect::Wide,
            AspectArg::Tall => Aspect::Tall,
            AspectArg::Square => Aspect::Square,
        },
        size: args.size,
        clip_volume: args.clip_volume.clamp(0.0, 1.0),
        output: args.output,
        subtitle: args.subtitle,
        title_low: false,
        title_scale: 1.0,
        cache: None,
        show_credit: !args.credit.is_empty(),
        credit: args.credit,
    };
    let summary = render::render(&tools, &items, &settings, &cancel, &|p, what| {
        eprintln!("{:3.0}% {what}", p * 100.0)
    })?;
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

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Themes => {
            for t in themes::THEMES {
                println!("{:10} {}", t.name, t.description);
            }
            Ok(())
        }
        Command::Make(args) => make(*args),
    }
}
