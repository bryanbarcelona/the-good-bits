//! End-to-end renders of generated footage. Skipped when FFmpeg is not installed,
//! unless GOODBITS_REQUIRE_FFMPEG is set.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use the_good_bits::ffmpeg::Tools;
use the_good_bits::plan::Item;
use the_good_bits::render::{self, Aspect, Settings};
use the_good_bits::{library, media, themes};

fn tools() -> Option<Tools> {
    match Tools::locate(None) {
        Ok(tools) => Some(tools),
        Err(e) => {
            assert!(std::env::var_os("GOODBITS_REQUIRE_FFMPEG").is_none(), "{e}");
            eprintln!("skipped: {e}");
            None
        }
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        // A space and a quote, because real folder names have them.
        let dir = std::env::temp_dir().join(format!("rs test's {name} {}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("test step failed");
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn generate(tools: &Tools, source: &str, extra: &[&str], out: &Path) {
    let mut args: Vec<std::ffi::OsString> = vec!["-f".into(), "lavfi".into(), "-i".into()];
    args.push(source.into());
    args.extend(extra.iter().map(Into::into));
    args.push(out.into());
    tools.run(args, None).expect("test step failed");
}

fn load(tools: &Tools, folder: &Path) -> Vec<Item> {
    let cancel = AtomicBool::new(false);
    library::import(
        tools,
        &[folder.to_path_buf()],
        None,
        &cancel,
        &|_, _, _, _| {},
    )
    .expect("test step failed")
    .items
}

fn frames(tools: &Tools, file: &Path) -> u64 {
    tools.probe_json(file).expect("test step failed")["streams"][0]["nb_frames"]
        .as_str()
        .expect("test step failed")
        .parse()
        .expect("test step failed")
}

#[test]
fn renders_the_expected_number_of_frames() {
    let Some(tools) = tools() else { return };
    let dir = Dir::new("frames");
    generate(
        &tools,
        "testsrc2=s=640x360:r=30:d=8",
        &["-pix_fmt", "yuv420p"],
        &dir.0.join("wide.mp4"),
    );
    generate(
        &tools,
        "testsrc=s=360x640:r=60:d=4",
        &["-pix_fmt", "yuv420p"],
        &dir.0.join("tall.mp4"),
    );
    generate(
        &tools,
        "smptebars=s=800x600",
        &["-frames:v", "1"],
        &dir.0.join("photo.jpg"),
    );
    let music = dir.0.join("beat.wav");
    generate(
        &tools,
        "aevalsrc='if(lt(mod(t,0.5),0.03),sin(2*PI*900*t),0)':d=20",
        &[],
        &music,
    );
    let items = load(&tools, &dir.0);
    assert_eq!(items.len(), 3);

    let output = dir.0.join("goodbits-out.mp4");
    let settings = Settings {
        theme: themes::by_name("modern").expect("test step failed"),
        music: Some(music),
        title: "Test: 100% 'quoted'".into(),
        target_secs: None,
        past_music: false,
        aspect: Aspect::Wide,
        size: 240,
        clip_volume: 0.5,
        output: output.clone(),
        credit: "'Test' by Someone - released under CC-BY 4.0. example.org".into(),
        show_credit: true,
        subtitle: String::new(),
        title_low: false,
        title_scale: 1.0,
        cache: None,
    };
    let summary = render::render(
        &tools,
        &items,
        &settings,
        &AtomicBool::new(false),
        &|_, _| {},
    )
    .expect("test step failed");
    assert_eq!(summary.shots, 3);
    assert_eq!(
        frames(&tools, &output),
        (summary.seconds * 30.0).round() as u64
    );
    assert!((summary.bpm.expect("test step failed") - 120.0).abs() < 0.5);
    let tags = tools.probe_json(&output).expect("test step failed");
    let comment = tags["format"]["tags"]["comment"].as_str().unwrap_or("");
    assert!(comment.contains("CC-BY 4.0"), "{comment}");
}

#[test]
fn reads_rotation_flags_as_portrait() {
    let Some(tools) = tools() else { return };
    let dir = Dir::new("rotation");
    let flat = dir.0.join("flat.mkv");
    generate(&tools, "testsrc2=s=640x360:d=1", &[], &flat);
    let turned = dir.0.join("turned.mp4");
    let args: [&std::ffi::OsStr; 7] = [
        "-display_rotation".as_ref(),
        "90".as_ref(),
        "-i".as_ref(),
        flat.as_os_str(),
        "-c".as_ref(),
        "copy".as_ref(),
        turned.as_os_str(),
    ];
    tools.run(args, None).expect("test step failed");
    assert!(
        media::probe(&tools, &turned)
            .expect("test step failed")
            .is_portrait()
    );
}

#[test]
fn refuses_to_overwrite_a_source_and_honours_cancel() {
    let Some(tools) = tools() else { return };
    let dir = Dir::new("guards");
    let clip = dir.0.join("clip.mp4");
    generate(&tools, "testsrc2=s=320x240:d=4", &[], &clip);
    let items = load(&tools, &dir.0);
    let mut settings = Settings {
        theme: themes::by_name("clean").expect("test step failed"),
        music: None,
        title: String::new(),
        target_secs: None,
        past_music: false,
        aspect: Aspect::Square,
        size: 240,
        clip_volume: 0.0,
        output: clip.clone(),
        credit: String::new(),
        show_credit: false,
        subtitle: String::new(),
        title_low: false,
        title_scale: 1.0,
        cache: None,
    };
    let go = AtomicBool::new(false);
    assert!(render::render(&tools, &items, &settings, &go, &|_, _| {}).is_err());

    settings.output = dir.0.join("out.mp4");
    let stop = AtomicBool::new(true);
    assert!(render::render(&tools, &items, &settings, &stop, &|_, _| {}).is_err());
    assert!(!settings.output.exists());
}

#[test]
fn reports_every_file_it_leaves_out_and_reuses_the_cache() {
    let Some(tools) = tools() else { return };
    let dir = Dir::new("report");
    generate(
        &tools,
        "testsrc2=s=320x240:d=2",
        &[],
        &dir.0.join("good.mp4"),
    );
    for name in ["broken.mp4", "photo.heic", "notes.txt"] {
        std::fs::write(dir.0.join(name), "nonsense").expect("test step failed");
    }
    let cache = dir.0.join(".cache");
    let cancel = AtomicBool::new(false);
    for _ in 0..2 {
        let found = library::import(
            &tools,
            std::slice::from_ref(&dir.0),
            Some(&cache),
            &cancel,
            &|_, _, _, _| {},
        )
        .expect("test step failed");
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.skipped.len(), 3);
        assert!(found.skipped.iter().all(|s| !s.reason.is_empty()));
    }
    assert_eq!(
        std::fs::read_dir(cache).expect("test step failed").count(),
        1
    );
}

#[test]
fn an_edited_timeline_renders_to_its_own_length() {
    let Some(tools) = tools() else { return };
    let dir = Dir::new("timeline");
    for (n, source) in ["testsrc2", "testsrc", "smptebars"].iter().enumerate() {
        generate(
            &tools,
            &format!("{source}=s=320x240:r=30:d=6"),
            &["-pix_fmt", "yuv420p"],
            &dir.0.join(format!("{n}.mp4")),
        );
    }
    let items = load(&tools, &dir.0);
    let output = dir.0.join("goodbits-edit.mp4");
    let settings = Settings {
        theme: themes::by_name("clean").expect("test step failed"),
        music: None,
        title: String::new(),
        target_secs: None,
        past_music: false,
        aspect: Aspect::Square,
        size: 240,
        clip_volume: 0.0,
        output: output.clone(),
        credit: String::new(),
        show_credit: false,
        subtitle: String::new(),
        title_low: false,
        title_scale: 1.0,
        cache: None,
    };
    let beat = render::beat_of(&tools, &settings).expect("test step failed");
    let (mut timeline, _) = render::auto_edit(&items, &settings, &beat).expect("test step failed");
    // What a person does in the window: reorder, lengthen, cut hard, pick a blend.
    timeline.shots.reverse();
    timeline.shots[0].beats += 3;
    timeline.shots[0].transition = Some("cut".into());
    timeline.shots[0].caption = Some("Tokyo: 100% 'fun'".into());
    timeline.shots[1].transition = Some("circleopen".into());
    let go = AtomicBool::new(false);
    render::render_timeline(&tools, &items, &timeline, &settings, &go, &|_, _| {})
        .expect("test step failed");
    let plan = timeline.plan(settings.theme, render::FPS);
    assert_eq!(frames(&tools, &output), u64::from(plan.total_frames()));
}
