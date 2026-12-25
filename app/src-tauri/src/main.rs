//! The window's back end. The interface in `app/ui` calls these commands.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};
use the_good_bits::ffmpeg::{self, Tools};
use the_good_bits::library;
use the_good_bits::media::{Kind, Skipped};
use the_good_bits::plan::{Item, TRANSITIONS, Timeline};
use the_good_bits::render::{self, Aspect, Settings};
use the_good_bits::{VERSION, analyze, places, stock, themes};

#[derive(Default)]
struct Library {
    tools: Option<Tools>,
    /// Indices are what timelines refer to, so items are only ever appended.
    items: Vec<Item>,
}

#[derive(Default, Clone)]
struct Shared {
    library: Arc<Mutex<Library>>,
    cancel: Arc<AtomicBool>,
}

impl Shared {
    fn library(&self) -> MutexGuard<'_, Library> {
        // A panic elsewhere leaves the list intact, so keep using it.
        self.library.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tools(&self) -> Result<Tools, String> {
        self.library()
            .tools
            .clone()
            .ok_or_else(|| "FFmpeg was not found. Use \"Locate FFmpeg\".".to_string())
    }
}

#[derive(Serialize)]
struct ThemeInfo {
    name: &'static str,
    description: &'static str,
}

#[derive(Serialize)]
struct Info {
    version: &'static str,
    ffmpeg: bool,
    encoder: Option<String>,
    themes: Vec<ThemeInfo>,
    transitions: &'static [&'static str],
}

#[derive(Serialize)]
struct Clip {
    id: usize,
    name: String,
    photo: bool,
    portrait: bool,
    duration: f64,
    taken: i64,
    place: Option<&'static str>,
    thumb: Option<String>,
}

#[derive(Serialize, Clone)]
struct Found {
    name: String,
    thumb: String,
}

#[derive(Serialize)]
struct Aside {
    name: String,
    path: String,
    reason: String,
}

#[derive(Serialize)]
struct Imported {
    clips: Vec<Clip>,
    skipped: Vec<Aside>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Request {
    theme: String,
    music: Option<PathBuf>,
    title: String,
    subtitle: String,
    title_low: bool,
    title_scale: f32,
    length: Option<f64>,
    past_music: bool,
    aspect: String,
    size: u32,
    clip_volume: f32,
    credit: String,
    show_credit: bool,
}

impl Request {
    fn settings(&self, output: PathBuf) -> Result<Settings, String> {
        Ok(Settings {
            theme: themes::by_name(&self.theme).ok_or("unknown style")?,
            music: self.music.clone(),
            title: self.title.chars().take(80).collect(),
            subtitle: self.subtitle.chars().take(240).collect(),
            title_low: self.title_low,
            title_scale: self.title_scale,
            cache: None,
            target_secs: self.length,
            past_music: self.past_music,
            aspect: match self.aspect.as_str() {
                "tall" => Aspect::Tall,
                "square" => Aspect::Square,
                _ => Aspect::Wide,
            },
            size: self.size.clamp(240, 2160),
            clip_volume: self.clip_volume.clamp(0.0, 1.0),
            output,
            credit: self.credit.chars().take(300).collect(),
            show_credit: self.show_credit,
        })
    }
}

#[derive(Serialize)]
struct Unused {
    id: usize,
    reason: &'static str,
}

#[derive(Serialize)]
struct Edit {
    timeline: Timeline,
    unused: Vec<Unused>,
    music_seconds: Option<f64>,
}

#[derive(Serialize)]
struct Tempo {
    period: f64,
    offset: f64,
    music_seconds: Option<f64>,
}

#[derive(Serialize)]
struct Rendered {
    path: String,
    seconds: f64,
    shots: usize,
}

#[derive(Serialize, Clone)]
struct Progress {
    fraction: f32,
    text: String,
}

fn report(app: &AppHandle, fraction: f32, text: impl Into<String>) {
    let progress = Progress {
        fraction,
        text: text.into(),
    };
    // The window may be closing; progress has nowhere else to go.
    let _ = app.emit("progress", progress);
}

fn data_url(jpeg: &[u8]) -> String {
    let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
    format!("data:image/jpeg;base64,{data}")
}

/// Runs slow work away from the window thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("the task stopped unexpectedly: {e}"))?
}

#[tauri::command]
async fn app_info(shared: State<'_, Shared>) -> Result<Info, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let known = shared.library().tools.clone();
        let tools = known.or_else(|| Tools::locate(None).ok());
        shared.library().tools = tools.clone();
        Ok(Info {
            version: VERSION,
            ffmpeg: tools.is_some(),
            encoder: tools.map(|t| format!("{:?}", t.encoder)),
            themes: themes::THEMES
                .iter()
                .map(|t| ThemeInfo {
                    name: t.name,
                    description: t.description,
                })
                .collect(),
            transitions: TRANSITIONS,
        })
    })
    .await
}

#[tauri::command]
async fn locate_ffmpeg(shared: State<'_, Shared>, dir: PathBuf) -> Result<(), String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = Tools::locate(Some(&dir)).map_err(|e| e.to_string())?;
        shared.library().tools = Some(tools);
        if let Some(file) = ffmpeg::saved_dir_file()
            && let Some(parent) = file.parent()
        {
            std::fs::create_dir_all(parent)
                .and_then(|()| std::fs::write(&file, dir.to_string_lossy().as_bytes()))
                .map_err(|e| format!("FFmpeg works, but the folder was not saved: {e}"))?;
        }
        Ok(())
    })
    .await
}

fn aside(skipped: Skipped) -> Aside {
    Aside {
        name: skipped
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: skipped.path.to_string_lossy().into_owned(),
        reason: skipped.reason,
    }
}

/// A small picture of the clip's best moment.
fn thumb(tools: &Tools, item: &Item) -> Option<String> {
    let media = &item.media;
    let at = analyze::best_windows(&item.analysis.scores, media.duration, 2.0, 1)
        .first()
        .map_or(0.0, |w| w.0);
    render::thumbnail(tools, media, at, 240, 240)
        .ok()
        .map(|j| data_url(&j))
}

fn clip(id: usize, item: &Item, thumb: Option<String>) -> Clip {
    let media = &item.media;
    Clip {
        id,
        name: media.name(),
        photo: media.kind == Kind::Photo,
        portrait: media.is_portrait(),
        duration: media.duration,
        taken: media.taken,
        place: media.location.and_then(places::city),
        thumb,
    }
}

#[tauri::command]
async fn import_paths(
    app: AppHandle,
    shared: State<'_, Shared>,
    paths: Vec<PathBuf>,
) -> Result<Imported, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = shared.tools()?;
        shared.cancel.store(false, Ordering::SeqCst);
        let cache = app.path().app_cache_dir().ok().map(|d| d.join("analysis"));
        report(&app, 0.0, "Looking for clips");
        let thumbs = Mutex::new(HashMap::new());
        let found = library::import(
            &tools,
            &paths,
            cache.as_deref(),
            &shared.cancel,
            &|n, total, path, item| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if let Some(thumb) = item.and_then(|item| thumb(&tools, item)) {
                    let found = Found {
                        name: name.to_string(),
                        thumb: thumb.clone(),
                    };
                    // The window may be closing; the picture is only for show.
                    let _ = app.emit("found", found);
                    if let Ok(mut all) = thumbs.lock() {
                        all.insert(path.to_path_buf(), thumb);
                    }
                }
                report(
                    &app,
                    n as f32 / total.max(1) as f32,
                    format!("Analyzing {n} of {total}: {name}"),
                );
            },
        )
        .map_err(|e| format!("{e:#}"))?;

        let added: Vec<(usize, Item)> = {
            let mut library = shared.library();
            let mut added = Vec::new();
            for item in found.items {
                if library
                    .items
                    .iter()
                    .all(|i| i.media.path != item.media.path)
                {
                    added.push((library.items.len(), item.clone()));
                    library.items.push(item);
                }
            }
            added
        };
        let mut thumbs = thumbs.into_inner().unwrap_or_default();
        Ok(Imported {
            clips: added
                .iter()
                .map(|(id, i)| clip(*id, i, thumbs.remove(&i.media.path)))
                .collect(),
            skipped: found.skipped.into_iter().map(aside).collect(),
        })
    })
    .await
}

#[tauri::command]
fn clear_library(shared: State<'_, Shared>) {
    shared.library().items.clear();
}

#[tauri::command]
async fn auto_edit(
    app: AppHandle,
    shared: State<'_, Shared>,
    request: Request,
    favorites: Vec<usize>,
    excluded: Vec<usize>,
) -> Result<Edit, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = shared.tools()?;
        let settings = request.settings(PathBuf::from("unused.mp4"))?;
        report(&app, 0.2, "Listening to the music");
        let beat = render::beat_of(&tools, &settings).map_err(|e| format!("{e:#}"))?;

        // The edit runs in capture order; ids in the result refer to the library.
        let mut items: Vec<(usize, Item)> =
            shared.library().items.iter().cloned().enumerate().collect();
        items.sort_by_key(|(_, i)| i.media.taken);
        let ids: Vec<usize> = items.iter().map(|(id, _)| *id).collect();
        let items: Vec<Item> = items
            .into_iter()
            .map(|(id, mut item)| {
                item.favorite = favorites.contains(&id);
                item.include = !excluded.contains(&id);
                item
            })
            .collect();

        report(&app, 0.8, "Choosing the good bits");
        let (mut timeline, left_out) =
            render::auto_edit(&items, &settings, &beat).map_err(|e| format!("{e:#}"))?;
        for shot in &mut timeline.shots {
            for source in &mut shot.sources {
                source.item = ids[source.item];
            }
        }
        Ok(Edit {
            timeline,
            unused: left_out
                .into_iter()
                .map(|l| Unused {
                    id: ids[l.item],
                    reason: l.reason,
                })
                .collect(),
            music_seconds: settings.music.is_some().then_some(beat.duration),
        })
    })
    .await
}

/// The beat grid for new music, so an edited timeline can keep its shots.
#[tauri::command]
async fn tempo(shared: State<'_, Shared>, request: Request) -> Result<Tempo, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = shared.tools()?;
        let settings = request.settings(PathBuf::from("unused.mp4"))?;
        let beat = render::beat_of(&tools, &settings).map_err(|e| format!("{e:#}"))?;
        Ok(Tempo {
            period: beat.period,
            offset: beat.offset,
            music_seconds: settings.music.is_some().then_some(beat.duration),
        })
    })
    .await
}

#[tauri::command]
async fn frame(shared: State<'_, Shared>, id: usize, time: f64) -> Result<String, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = shared.tools()?;
        let media = shared
            .library()
            .items
            .get(id)
            .map(|i| i.media.clone())
            .ok_or("that clip is no longer loaded")?;
        render::thumbnail(&tools, &media, time.max(0.0), 480, 480)
            .map(|j| data_url(&j))
            .map_err(|e| format!("{e:#}"))
    })
    .await
}

#[tauri::command]
async fn export(
    app: AppHandle,
    shared: State<'_, Shared>,
    request: Request,
    timeline: Timeline,
    output: Option<PathBuf>,
) -> Result<Rendered, String> {
    let shared = shared.inner().clone();
    blocking(move || {
        let tools = shared.tools()?;
        shared.cancel.store(false, Ordering::SeqCst);
        let preview = output.is_none();
        let output = match output {
            Some(path) => path,
            None => {
                let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                remove_old_previews(&dir);
                let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
                dir.join(format!("goodbits-preview-{stamp}.mp4"))
            }
        };
        let mut settings = request.settings(output.clone())?;
        if preview {
            settings.size = 360;
            // Kept, so changing music or one shot does not redo the whole preview.
            settings.cache = app.path().app_cache_dir().ok().map(|d| d.join("parts"));
        }
        let items = shared.library().items.clone();
        let summary = render::render_timeline(
            &tools,
            &items,
            &timeline,
            &settings,
            &shared.cancel,
            &|fraction, text| report(&app, fraction, text),
        )
        .map_err(|e| format!("{e:#}"))?;
        // Video sites want the credit in the description, so put it beside the file.
        if !preview && !settings.credit.trim().is_empty() {
            let note = format!("Music: {}\n", settings.credit.trim());
            std::fs::write(output.with_extension("credits.txt"), note)
                .map_err(|e| format!("the video was saved, but not its credits file: {e}"))?;
        }
        if let Some(cache) = preview.then(|| app.path().app_cache_dir().ok()).flatten() {
            trim_parts(&cache);
        }
        app.asset_protocol_scope()
            .allow_file(&output)
            .map_err(|e| format!("the video was saved, but cannot be shown here: {e}"))?;
        Ok(Rendered {
            path: output.to_string_lossy().into_owned(),
            seconds: summary.seconds,
            shots: summary.shots,
        })
    })
    .await
}

fn remove_old_previews(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("goodbits-preview-")
        {
            // One still open in a player stays until next time.
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Most space the cached preview parts may take.
const PARTS_LIMIT: u64 = 1024 * 1024 * 1024;

fn files_in(dir: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
        .filter(|(_, m)| m.is_file())
        .collect()
}

fn older_than(meta: &std::fs::Metadata, days: u64) -> bool {
    meta.modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() > days * 86_400)
}

/// Keeps the newest cached parts that fit the limit and were used this week.
fn trim_parts(cache: &Path) {
    let mut parts = files_in(&cache.join("parts"));
    parts.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));
    let mut size = 0;
    for (path, meta) in parts {
        size += meta.len();
        if size > PARTS_LIMIT || older_than(&meta, 7) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Removes what earlier runs left behind. Nothing here is needed to make a video
/// again, so a file that cannot be removed is simply left for next time.
fn tidy(app: &AppHandle) {
    if let Ok(cache) = app.path().app_cache_dir() {
        remove_old_previews(&cache);
        trim_parts(&cache);
        for (path, meta) in files_in(&cache.join("analysis")) {
            if older_than(&meta, 90) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    // Work folders of a run that was closed or crashed while rendering. A day's
    // grace leaves alone one that another window is still using.
    for entry in std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.strip_prefix("goodbits-").is_some_and(|rest| {
            rest.split('-').count() == 2 && rest.chars().all(|c| c.is_ascii_digit() || c == '-')
        });
        if ours
            && entry
                .metadata()
                .is_ok_and(|m| m.is_dir() && older_than(&m, 1))
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[derive(Serialize)]
struct Storage {
    temporary: u64,
    music: u64,
}

fn size_of(dir: &Path) -> u64 {
    files_in(dir).iter().map(|(_, m)| m.len()).sum()
}

#[tauri::command]
fn storage(app: AppHandle) -> Result<Storage, String> {
    let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    Ok(Storage {
        temporary: size_of(&cache)
            + size_of(&cache.join("parts"))
            + size_of(&cache.join("analysis")),
        music: size_of(&music_dir(&app)?),
    })
}

/// Deletes previews and analysis, and downloaded music if asked.
#[tauri::command]
fn clear_storage(app: AppHandle, music: bool) -> Result<(), String> {
    let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    remove_old_previews(&cache);
    let mut files = files_in(&cache.join("parts"));
    files.extend(files_in(&cache.join("analysis")));
    if music {
        files.extend(files_in(&music_dir(&app)?));
    }
    for (path, _) in files {
        // A file in use stays; the size shown afterwards says so.
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

#[tauri::command]
fn cancel(shared: State<'_, Shared>) {
    shared.cancel.store(true, Ordering::SeqCst);
}

fn music_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("music"))
        .map_err(|e| e.to_string())
}

/// Lets the window play a music file.
fn allow(app: &AppHandle, path: &Path) -> Result<(), String> {
    app.asset_protocol_scope()
        .allow_file(path)
        .map_err(|e| format!("this file cannot be played here: {e}"))
}

#[tauri::command]
fn stock_music(app: AppHandle) -> Result<Vec<stock::Listing>, String> {
    let list = stock::listing(&music_dir(&app)?);
    for path in list.iter().filter_map(|t| t.path.as_deref()) {
        allow(&app, path)?;
    }
    Ok(list)
}

#[tauri::command]
async fn fetch_track(app: AppHandle, id: String) -> Result<PathBuf, String> {
    let track = stock::by_id(&id).ok_or("unknown track")?;
    let dir = music_dir(&app)?;
    blocking(move || {
        report(&app, 0.0, format!("Downloading {}", track.title));
        let last = std::cell::Cell::new(0.0f32);
        let path = stock::fetch(track, &dir, &|fraction| {
            if fraction - last.get() >= 0.01 {
                last.set(fraction);
                report(&app, fraction, format!("Downloading {}", track.title));
            }
        })
        .map_err(|e| format!("{e:#}"))?;
        allow(&app, &path)?;
        Ok(path)
    })
    .await
}

/// Lets the window play a track the person picked from their own files.
#[tauri::command]
fn allow_music(app: AppHandle, path: PathBuf) -> Result<(), String> {
    allow(&app, &path)
}

/// Shows a saved video in the file manager.
#[tauri::command]
fn reveal(path: PathBuf) -> Result<(), String> {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("explorer");
        c.arg("/select,").arg(&path);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(&path);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(&path));
        c
    };
    // A windowed program has no console handles to hand down.
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("could not open the folder: {e}"))
}

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || tidy(&handle));
            Ok(())
        })
        .manage(Shared::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            locate_ffmpeg,
            import_paths,
            clear_library,
            auto_edit,
            tempo,
            frame,
            export,
            cancel,
            reveal,
            stock_music,
            fetch_track,
            allow_music,
            storage,
            clear_storage
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|handle, event| {
            // The preview is only for this session; cached parts stay for the next.
            if matches!(event, tauri::RunEvent::Exit)
                && let Ok(cache) = handle.path().app_cache_dir()
            {
                remove_old_previews(&cache);
            }
        }),
        Err(e) => {
            eprintln!("The Good Bits could not start: {e}");
            std::process::exit(1);
        }
    }
}
