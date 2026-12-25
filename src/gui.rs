//! The window: pick clips, a theme and music, then create the video.

use anyhow::{Result, anyhow};
use eframe::egui;
use reelsmith::ffmpeg::{self, Tools};
use reelsmith::media::{self, Kind};
use reelsmith::plan::Item;
use reelsmith::render::{self, Aspect, Settings};
use reelsmith::themes::THEMES;
use reelsmith::{VERSION, analyze};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

const THUMB: [usize; 2] = [160, 90];

enum Message {
    Found(Box<Item>, Vec<u8>),
    Note(String),
    Progress(f32, String),
    Loaded,
    Rendered(Result<(PathBuf, String), String>),
}

struct Row {
    item: Item,
    thumb: Option<egui::TextureHandle>,
}

struct App {
    tools: Option<Tools>,
    rows: Vec<Row>,
    /// How many rows were there before the current import.
    loaded: usize,
    theme: usize,
    music: Option<PathBuf>,
    title: String,
    limit_length: bool,
    length: f64,
    aspect: Aspect,
    size: u32,
    clip_volume: f32,
    busy: bool,
    rendering: bool,
    progress: f32,
    status: String,
    notes: Vec<String>,
    last_output: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    tx: Sender<Message>,
    rx: Receiver<Message>,
}

pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([800.0, 500.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Reelsmith", options, Box::new(|_| Ok(Box::new(App::new()))))
        .map_err(|e| anyhow!("could not open the window: {e}"))
}

/// Hands a file to the system's default player.
fn open(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(drop)
}

fn load(tools: Tools, paths: Vec<PathBuf>, tx: Sender<Message>, ctx: egui::Context) {
    let send = |m| {
        // The window may already be closed; there is nobody left to tell.
        let _ = tx.send(m);
        ctx.request_repaint();
    };
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            match media::find_files(&path) {
                Ok((found, skipped)) => {
                    files.extend(found);
                    skipped.into_iter().for_each(|s| send(Message::Note(s)));
                }
                Err(e) => send(Message::Note(format!("{e:#}"))),
            }
        } else {
            files.push(path);
        }
    }
    let total = files.len();
    for (n, path) in files.into_iter().enumerate() {
        send(Message::Progress(
            n as f32 / total as f32,
            format!("Looking at clip {} of {total}", n + 1),
        ));
        let found = media::probe(&tools, &path).and_then(|m| {
            let analysis = analyze::analyze(&tools, &m)?;
            Ok(Item::new(m, analysis))
        });
        match found {
            Ok(item) => {
                let at = analyze::best_windows(&item.analysis.scores, item.media.duration, 2.0, 1)
                    .first()
                    .map_or(0.0, |w| w.0);
                let thumb = render::thumbnail(&tools, &item.media, at, THUMB).unwrap_or_default();
                send(Message::Found(Box::new(item), thumb));
            }
            Err(e) => send(Message::Note(format!("{}: {e:#}", path.display()))),
        }
    }
    send(Message::Loaded);
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        let tools = Tools::locate(None);
        let status = match &tools {
            Ok(_) => "Add a folder of clips, or drop files onto the window.".to_string(),
            Err(e) => e.to_string(),
        };
        App {
            tools: tools.ok(),
            rows: Vec::new(),
            loaded: 0,
            theme: 0,
            music: None,
            title: String::new(),
            limit_length: true,
            length: 150.0,
            aspect: Aspect::Wide,
            size: 1080,
            clip_volume: 0.0,
            busy: false,
            rendering: false,
            progress: 0.0,
            status,
            notes: Vec::new(),
            last_output: None,
            cancel: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
        }
    }

    fn add(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.busy || paths.is_empty() {
            return;
        }
        self.busy = true;
        self.loaded = self.rows.len();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || load(tools, paths, tx, ctx));
    }

    fn create(&mut self, preview: bool, ctx: &egui::Context) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let output = if preview {
            let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
            std::env::temp_dir().join(format!("reelsmith-preview-{stamp}.mp4"))
        } else {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name("reelsmith-montage.mp4")
                .add_filter("MP4 video", &["mp4"])
                .save_file()
            else {
                return;
            };
            path
        };
        let settings = Settings {
            theme: &THEMES[self.theme],
            music: self.music.clone(),
            title: self.title.clone(),
            target_secs: self.limit_length.then_some(self.length),
            aspect: self.aspect,
            size: if preview { 360 } else { self.size },
            clip_volume: self.clip_volume,
            output,
        };
        let items: Vec<Item> = self.rows.iter().map(|r| r.item.clone()).collect();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.busy = true;
        self.rendering = true;
        self.progress = 0.0;
        let (tx, ctx, cancel) = (self.tx.clone(), ctx.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let report = |p: f32, what: &str| {
                let _ = tx.send(Message::Progress(p, what.to_string()));
                ctx.request_repaint();
            };
            let result = render::render(&tools, &items, &settings, &cancel, &report)
                .map(|s| {
                    let tempo = s
                        .bpm
                        .map_or(String::new(), |b| format!(", cut to {b:.0} BPM"));
                    let text = format!("{:.0} s, {} shots{tempo}", s.seconds, s.shots);
                    (settings.output.clone(), text)
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Message::Rendered(result));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Found(item, rgba) => {
                    if self
                        .rows
                        .iter()
                        .any(|r| r.item.media.path == item.media.path)
                    {
                        continue;
                    }
                    let thumb = (rgba.len() == THUMB[0] * THUMB[1] * 4).then(|| {
                        ctx.load_texture(
                            item.media.name(),
                            egui::ColorImage::from_rgba_unmultiplied(THUMB, &rgba),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    self.rows.push(Row { item: *item, thumb });
                }
                Message::Note(note) => self.notes.push(note),
                Message::Progress(p, what) => {
                    self.progress = p;
                    self.status = what;
                }
                Message::Loaded => {
                    self.busy = false;
                    // Only the new ones: the order of earlier clips may be hand-made.
                    let from = self.loaded.min(self.rows.len());
                    self.rows[from..].sort_by_key(|r| r.item.media.taken);
                    self.loaded = self.rows.len();
                    self.status = format!("{} clips and photos ready.", self.rows.len());
                }
                Message::Rendered(result) => {
                    self.busy = false;
                    self.rendering = false;
                    match result {
                        Ok((path, text)) => {
                            self.status = format!("Saved {} ({text})", path.display());
                            if let Err(e) = open(&path) {
                                self.notes.push(format!("Could not open the video: {e}"));
                            }
                            self.last_output = Some(path);
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
        }
    }

    fn settings_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Style");
        for (i, theme) in THEMES.iter().enumerate() {
            ui.radio_value(&mut self.theme, i, theme.name)
                .on_hover_text(theme.description);
        }
        ui.label(egui::RichText::new(THEMES[self.theme].description).weak());

        ui.separator();
        ui.heading("Music");
        if ui.button("Choose a track...").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio", &["mp3", "m4a", "wav", "flac", "ogg", "aac"])
                .pick_file()
        {
            self.music = Some(path);
        }
        match self.music.clone() {
            Some(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(name);
                if ui.small_button("Remove").clicked() {
                    self.music = None;
                }
            }
            None => {
                ui.label(egui::RichText::new("No music").weak());
            }
        }
        ui.add(egui::Slider::new(&mut self.clip_volume, 0.0..=1.0).text("clip sound"));

        ui.separator();
        ui.heading("Video");
        ui.label("Title");
        ui.text_edit_singleline(&mut self.title);
        ui.checkbox(&mut self.limit_length, "Limit the length");
        ui.add_enabled(
            self.limit_length,
            egui::Slider::new(&mut self.length, 15.0..=600.0)
                .step_by(5.0)
                .suffix(" s"),
        );
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.aspect, Aspect::Wide, "16:9");
            ui.radio_value(&mut self.aspect, Aspect::Tall, "9:16");
            ui.radio_value(&mut self.aspect, Aspect::Square, "1:1");
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.size, 720, "720p");
            ui.radio_value(&mut self.size, 1080, "1080p");
            ui.radio_value(&mut self.size, 2160, "4K");
        });
    }

    fn clip_list(&mut self, ui: &mut egui::Ui) {
        let mut swap = None;
        let mut remove = None;
        let count = self.rows.len();
        for (i, row) in self.rows.iter_mut().enumerate() {
            let item = &mut row.item;
            ui.horizontal(|ui| {
                if let Some(thumb) = &row.thumb {
                    ui.image((thumb.id(), egui::vec2(128.0, 72.0)));
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut item.include, item.media.name());
                        ui.toggle_value(&mut item.favorite, "★ favorite")
                            .on_hover_text("Always included, and shown twice as long");
                    });
                    if item.media.kind == Kind::Video {
                        let mut manual = item.start.is_some();
                        ui.horizontal(|ui| {
                            ui.label(format!("{:.0} s clip", item.media.duration));
                            if ui.checkbox(&mut manual, "choose the moment").changed() {
                                item.start = manual.then_some(0.0);
                            }
                            if let Some(start) = &mut item.start {
                                let end = (item.media.duration - 1.0).max(0.0);
                                ui.add(egui::Slider::new(start, 0.0..=end).suffix(" s"));
                            }
                        });
                    } else {
                        ui.label("photo");
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                            swap = Some((i, i - 1));
                        }
                        if ui
                            .add_enabled(i + 1 < count, egui::Button::new("Down"))
                            .clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                        if ui.button("Play").clicked()
                            && let Err(e) = open(&item.media.path)
                        {
                            self.notes.push(format!("Could not play the clip: {e}"));
                        }
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
            ui.separator();
        }
        if let Some((a, b)) = swap {
            self.rows.swap(a, b);
        }
        if let Some(i) = remove {
            self.rows.remove(i);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        self.add(dropped, &ctx);

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!self.busy && self.tools.is_some(), |ui| {
                    if ui.button("Add folder...").clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.add(vec![dir], &ctx);
                    }
                    if ui.button("Add files...").clicked()
                        && let Some(files) = rfd::FileDialog::new().pick_files()
                    {
                        self.add(files, &ctx);
                    }
                    if ui.button("Clear").clicked() {
                        self.rows.clear();
                        self.notes.clear();
                    }
                });
                if self.tools.is_none()
                    && ui.button("Locate FFmpeg...").clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    match Tools::locate(Some(&dir)) {
                        Ok(tools) => {
                            self.tools = Some(tools);
                            self.status = "FFmpeg found.".to_string();
                            if let Some(file) = ffmpeg::saved_dir_file()
                                && let Some(parent) = file.parent()
                                && let Err(e) = std::fs::create_dir_all(parent).and_then(|()| {
                                    std::fs::write(&file, dir.to_string_lossy().as_bytes())
                                })
                            {
                                self.notes
                                    .push(format!("Could not remember the folder: {e}"));
                            }
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
                ui.label(egui::RichText::new(VERSION).weak());
            });
        });

        egui::Panel::bottom("actions").show(ui, |ui| {
            ui.horizontal(|ui| {
                let ready = !self.busy && self.tools.is_some() && !self.rows.is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new("Quick preview"))
                    .clicked()
                {
                    self.create(true, &ctx);
                }
                if ui
                    .add_enabled(ready, egui::Button::new("Create video..."))
                    .clicked()
                {
                    self.create(false, &ctx);
                }
                if self.rendering && ui.button("Cancel").clicked() {
                    self.cancel.store(true, Ordering::SeqCst);
                }
                if let Some(path) = self.last_output.clone()
                    && ui.button("Play last video").clicked()
                    && let Err(e) = open(&path)
                {
                    self.notes.push(format!("Could not open the video: {e}"));
                }
            });
            if self.busy {
                ui.add(egui::ProgressBar::new(self.progress).show_percentage());
            }
            ui.label(&self.status);
            if !self.notes.is_empty() {
                ui.collapsing(format!("{} notes", self.notes.len()), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(100.0)
                        .show(ui, |ui| {
                            for note in &self.notes {
                                ui.label(note);
                            }
                        });
                });
            }
        });

        egui::Panel::left("settings")
            .default_size(230.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.settings_panel(ui));
            });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    if self.rows.is_empty() {
                        ui.label("Drop a folder of holiday clips and photos here.");
                    } else {
                        self.clip_list(ui);
                    }
                });
        });
    }
}
