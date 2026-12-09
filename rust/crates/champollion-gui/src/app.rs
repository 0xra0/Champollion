//! Champollion GUI application.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use eframe::egui;
use egui::{Color32, Layout, RichText, ScrollArea, TextFormat, TextStyle};
use pex::ScriptType;

use decompiler::PscCoderOptions;

/// Accent colors for the modern dark look.
const ACCENT: Color32 = Color32::from_rgb(64, 168, 196);
const ACCENT_DIM: Color32 = Color32::from_rgb(38, 92, 110);
const GOOD: Color32 = Color32::from_rgb(110, 190, 120);
const BAD: Color32 = Color32::from_rgb(214, 92, 92);
const MUTED: Color32 = Color32::from_rgb(140, 146, 160);

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Pending,
    Ok,
    Failed,
}

struct FileEntry {
    path: PathBuf,
    status: Status,
}

struct HeaderSummary {
    game: String,
    version: String,
    game_id: u16,
    compile_time: String,
    source_file: String,
    user: String,
    computer: String,
    objects: usize,
}

struct DecompileResult {
    lines: Vec<String>,
    header: Option<HeaderSummary>,
}

enum WorkerMsg {
    Done {
        path: PathBuf,
        result: Result<Box<DecompileResult>, String>,
    },
    Finished,
}

pub struct ChampollionApp {
    files: Vec<FileEntry>,
    selected: Option<usize>,
    results: HashMap<PathBuf, DecompileResult>,
    options: Options,
    output_dir: PathBuf,
    log: Vec<String>,
    show_log: bool,
    worker: Option<Sender<PathBuf>>,
    rx: Option<Receiver<WorkerMsg>>,
    busy_count: usize,
    done_count: usize,
    total_count: usize,
    /// `--screenshot <path>` mode: staged demo state, then save PNG and exit.
    screenshot: Option<ScreenshotStage>,
}

/// State machine for `--screenshot` mode.
struct ScreenshotStage {
    path: PathBuf,
    frames: u32,
    requested: bool,
}

#[derive(Clone)]
struct Options {
    comment_asm: bool,
    write_header: bool,
    write_debug_funcs: bool,
    print_debug_line_no: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            comment_asm: false,
            write_header: false,
            write_debug_funcs: false,
            print_debug_line_no: true,
        }
    }
}

impl ChampollionApp {
    pub fn new(
        _cc: &eframe::CreationContext<'_>,
        initial: Vec<PathBuf>,
        screenshot: Option<PathBuf>,
    ) -> Self {
        let mut app = ChampollionApp {
            files: Vec::new(),
            selected: None,
            results: HashMap::new(),
            options: Options::default(),
            output_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            log: vec![format!(
                "[{}] Champollion ready — drop .pex files or use Add Files.",
                timestamp()
            )],
            show_log: true,
            worker: None,
            rx: None,
            busy_count: 0,
            done_count: 0,
            total_count: 0,
            screenshot: screenshot.map(|path| ScreenshotStage { path, frames: 0, requested: false }),
        };
        if !initial.is_empty() {
            app.add_paths(initial);
        }
        if app.screenshot.is_some() && !app.files.is_empty() {
            // Stage the demo state: select the first file and decompile it
            // right away, as if the user had clicked through the UI.
            let path = app.files[0].path.clone();
            app.selected = Some(0);
            app.log_line(format!("Decompiling {}…", path.display()));
            app.spawn_worker(vec![path]);
        }
        app
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        for p in paths {
            let path = if p.is_dir() {
                // Collect .pex files recursively.
                let mut found = Vec::new();
                let mut stack = vec![p.clone()];
                while let Some(dir) = stack.pop() {
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for e in entries.flatten() {
                            let ep = e.path();
                            if ep.is_dir() {
                                stack.push(ep);
                            } else if is_pex(&ep) {
                                found.push(ep);
                            }
                        }
                    }
                }
                found
            } else if is_pex(&p) {
                vec![p]
            } else {
                Vec::new()
            };
            for f in path {
                if !self.files.iter().any(|e| e.path == f) {
                    self.files.push(FileEntry { path: f, status: Status::Pending });
                    added += 1;
                }
            }
        }
        if added > 0 {
            self.log_line(format!("Added {} file(s).", added));
        } else {
            self.log_line("No new .pex files found.".to_string());
        }
    }

    fn log_line(&mut self, line: String) {
        self.log.push(format!("[{}] {}", timestamp(), line));
        if self.log.len() > 2000 {
            self.log.drain(..500);
        }
    }

    fn spawn_worker(&mut self, paths: Vec<PathBuf>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let opts = self.options.clone();
        self.total_count = paths.len();
        self.done_count = 0;
        self.busy_count = paths.len().min(1);
        std::thread::spawn(move || {
            for path in paths {
                let result = decompile_one(&path, &opts);
                let _ = tx.send(WorkerMsg::Done { path, result: result.map(Box::new) });
            }
            let _ = tx.send(WorkerMsg::Finished);
        });
        self.rx = Some(rx);
        let _ = tx; // worker keeps its own sender
    }

    fn poll_worker(&mut self) {
        let rx = match self.rx.take() {
            Some(rx) => rx,
            None => return,
        };
        let mut msgs = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            msgs.push(msg);
        }
        self.rx = Some(rx);
        for msg in msgs {
            match msg {
                WorkerMsg::Done { path, result } => {
                    self.done_count += 1;
                    match result {
                        Ok(decomp) => {
                            self.log_line(format!(
                                "Decompiled {} ({} lines)",
                                path.display(),
                                decomp.lines.len()
                            ));
                            for entry in &mut self.files {
                                if entry.path == path {
                                    entry.status = Status::Ok;
                                }
                            }
                            self.results.insert(path, *decomp);
                        }
                        Err(err) => {
                            self.log_line(format!("ERROR {}: {}", path.display(), err));
                            for entry in &mut self.files {
                                if entry.path == path {
                                    entry.status = Status::Failed;
                                }
                            }
                        }
                    }
                }
                WorkerMsg::Finished => {
                    self.busy_count = 0;
                    self.rx = None;
                    self.worker = None;
                    self.log_line(format!(
                        "Finished: {} file(s) processed.",
                        self.done_count
                    ));
                }
            }
        }
    }

    fn save_current(&mut self) {
        let Some(idx) = self.selected else { return };
        let path = self.files[idx].path.clone();
        let Some(result) = self.results.get(&path) else {
            self.log_line("Nothing to save — decompile first.".to_string());
            return;
        };
        let default_name = path.with_extension("psc");
        let Some(file) = rfd::FileDialog::new()
            .set_file_name(
                default_name
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "script.psc".to_string()),
            )
            .save_file()
        else {
            return;
        };
        let content = result.lines.join("\n") + "\n";
        match std::fs::write(&file, content) {
            Ok(_) => self.log_line(format!("Saved {}", file.display())),
            Err(ex) => self.log_line(format!("Save failed: {}", ex)),
        }
    }
}

fn decompile_one(path: &std::path::Path, opts: &Options) -> Result<DecompileResult, String> {
    let mut pex = pex::reader::read_file(path).map_err(|e| e.to_string())?;
    pex.sort();
    let header = summarize(&pex);
    let options = PscCoderOptions {
        comment_asm: opts.comment_asm,
        write_header: opts.write_header,
        trace_decompilation: false,
        dump_tree: true,
        write_debug_funcs: opts.write_debug_funcs,
        print_debug_line_no: opts.print_debug_line_no,
        trace_dir: String::new(),
    };
    let lines = decompiler::decompile_pex(&pex, options).map_err(|e| e.to_string())?;
    Ok(DecompileResult { lines, header: Some(header) })
}

fn summarize(pex: &pex::Binary) -> HeaderSummary {
    let game = match pex.game_type() {
        ScriptType::SkyrimScript => "Skyrim",
        ScriptType::Fallout4Script => "Fallout 4",
        ScriptType::Fallout76Script => "Fallout 76",
        ScriptType::StarfieldScript => "Starfield",
        ScriptType::Unknown => "Unknown",
    };
    let fmt_time = |t: i64| -> String {
        if let Some(dt) = chrono::DateTime::from_timestamp(t, 0) {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        } else {
            String::new()
        }
    };
    HeaderSummary {
        game: game.to_string(),
        version: format!("{}.{}", pex.header.major_version, pex.header.minor_version),
        game_id: pex.header.game_id,
        compile_time: fmt_time(pex.header.compilation_time),
        source_file: pex.header.source_file_name.clone(),
        user: pex.header.user_name.clone(),
        computer: pex.header.computer_name.clone(),
        objects: pex.objects.len(),
    }
}

fn is_pex(path: &std::path::Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pex"))
        .unwrap_or(false)
}

fn timestamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

impl eframe::App for ChampollionApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();

        // Screenshot mode: keep repainting while staging, request the window
        // size we want for docs, then capture the framebuffer and exit.
        if self.screenshot.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if let Some(stage) = self.screenshot.as_mut() {
            stage.frames = stage.frames.saturating_add(1);
            if !stage.requested {
                // Keep asking: tiling window managers may clamp/override it
                // once; a floating window honors the request.
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1180.0, 760.0)));
            }
            if stage.frames >= 40 && !stage.requested {
                stage.requested = true;
                // egui 0.32 API: request via ViewportCommand, the reply arrives
                // as an Event::Screenshot in the input state of a later frame.
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
        if self.screenshot.as_ref().is_some_and(|s| s.requested) {
            let image = ctx.input(|i| {
                i.raw.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(std::sync::Arc::clone(image)),
                    _ => None,
                })
            });
            if let Some(image) = image {
                if let Some(stage) = self.screenshot.take() {
                    match image::save_buffer(
                        &stage.path,
                        image.as_raw(),
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    ) {
                        Ok(()) => println!("Screenshot saved to {}", stage.path.display()),
                        Err(err) => eprintln!("Failed to save screenshot: {}", err),
                    }
                }
                std::process::exit(0);
            }
        }

        // Drag and drop of .pex files / folders.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }

        self.top_panel(ctx);
        self.side_panel(ctx);
        self.central_panel(ctx);
        self.bottom_panel(ctx);

        if self.busy_count > 0 {
            ctx.request_repaint();
        }
    }
}

impl ChampollionApp {
    fn top_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("◓ Champollion").color(ACCENT).size(20.0));
                ui.separator();
                if ui.button("＋ Add Files").clicked() {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter("Papyrus compiled", &["pex", "PEX"])
                        .pick_files()
                    {
                        self.add_paths(files);
                    }
                }
                if ui.button("＋ Add Folder").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.add_paths(vec![dir]);
                    }
                }
                ui.separator();
                let can_decompile = self.busy_count == 0
                    && self.files.iter().any(|f| f.status != Status::Ok);
                if ui
                    .add_enabled(
                        can_decompile,
                        egui::Button::new(RichText::new("▶ Decompile All").color(Color32::WHITE))
                            .fill(ACCENT_DIM)
                            .corner_radius(6),
                    )
                    .clicked()
                {
                    let paths: Vec<PathBuf> = self
                        .files
                        .iter()
                        .filter(|f| f.status != Status::Ok)
                        .map(|f| f.path.clone())
                        .collect();
                    self.log_line(format!("Decompiling {} file(s)…", paths.len()));
                    self.spawn_worker(paths);
                }
                let can_save = self
                    .selected
                    .map(|i| self.results.contains_key(&self.files[i].path))
                    .unwrap_or(false);
                if ui
                    .add_enabled(can_save, egui::Button::new("💾 Save PSC…"))
                    .clicked()
                {
                    self.save_current();
                }
                if ui.button("🗑 Clear").clicked() {
                    self.files.clear();
                    self.results.clear();
                    self.selected = None;
                }

                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy_count > 0 {
                        ui.spinner();
                        ui.label(format!(
                            "{}/{}",
                            self.done_count, self.total_count
                        ));
                    }
                    if ui
                        .selectable_label(self.show_log, RichText::new("Log").color(MUTED))
                        .clicked()
                    {
                        self.show_log = !self.show_log;
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn side_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("files").resizable(true).default_width(300.0).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("FILES").color(MUTED).small());
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{}", self.files.len()))
                            .color(ACCENT)
                            .small(),
                    );
                });
            });
            ui.separator();

            ScrollArea::vertical().id_salt("file_list").show(ui, |ui| {
                let mut click: Option<usize> = None;
                for (i, entry) in self.files.iter().enumerate() {
                    let name = entry
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| entry.path.display().to_string());
                    let (icon, _color) = match entry.status {
                        Status::Pending => ("○", MUTED),
                        Status::Ok => ("●", GOOD),
                        Status::Failed => ("✕", BAD),
                    };
                    let selected = self.selected == Some(i);
                    let label = RichText::new(format!("{} {}", icon, name)).color(if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(200, 205, 215)
                    });
                    if ui
                        .selectable_label(selected, label)
                        .clicked()
                    {
                        click = Some(i);
                    }
                    ui.label(RichText::new(entry.path.display().to_string()).color(MUTED).small());
                }
                if let Some(i) = click {
                    self.selected = Some(i);
                }
                if self.files.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Drop .pex files here").color(MUTED));
                        ui.label(RichText::new("or use ＋ Add Files").color(MUTED).small());
                    });
                }
            });

            ui.separator();
            ui.label(RichText::new("OPTIONS").color(MUTED).small());
            ui.checkbox(&mut self.options.comment_asm, "Assembly comments");
            ui.checkbox(&mut self.options.write_header, "Write header");
            ui.checkbox(&mut self.options.write_debug_funcs, "Debug functions");
            ui.checkbox(&mut self.options.print_debug_line_no, "Debug line numbers");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Output:").color(MUTED).small());
                if ui
                    .add(egui::Label::new(
                        RichText::new(self.output_dir.display().to_string())
                            .color(ACCENT)
                            .small(),
                    ))
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.output_dir = dir;
                    }
                }
            });
            if ui.button("Export all to output dir").clicked() {
                self.export_all();
            }
        });
    }

    fn central_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(idx) = self.selected else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.label(RichText::new("◓").size(64.0).color(ACCENT_DIM));
                    ui.label(
                        RichText::new("Select a script to view its decompiled source")
                            .color(MUTED)
                            .size(16.0),
                    );
                });
                return;
            };
            let path = self.files[idx].path.clone();

            if let Some(result) = self.results.get(&path) {
                if let Some(header) = &result.header {
                    egui::CollapsingHeader::new(
                        RichText::new(format!("ℹ {} — header info", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
                            .color(ACCENT),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Grid::new("header_grid").num_columns(2).show(ui, |ui| {
                            kv(ui, "Game", &header.game);
                            kv(ui, "PEX version", &header.version);
                            kv(ui, "GameID", &header.game_id.to_string());
                            kv(ui, "Compiled", &header.compile_time);
                            kv(ui, "Source", &header.source_file);
                            kv(ui, "User", &header.user);
                            kv(ui, "Computer", &header.computer);
                            kv(ui, "Objects", &header.objects.to_string());
                        });
                    });
                }
                ui.separator();
                ScrollArea::vertical().id_salt("source").show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let job = highlight_papyrus(&result.lines, ctx);
                    ui.add(egui::Label::new(job).wrap());
                });
            } else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    match self.files[idx].status {
                        Status::Pending => {
                            ui.label(RichText::new("Not decompiled yet.").color(MUTED));
                            ui.add_space(8.0);
                            if ui.button("▶ Decompile this file").clicked() {
                                let paths = vec![path.clone()];
                                self.log_line(format!("Decompiling {}…", path.display()));
                                self.spawn_worker(paths);
                            }
                        }
                        Status::Failed => {
                            ui.label(RichText::new("Decompilation failed — see log.").color(BAD));
                        }
                        Status::Ok => {
                            ui.label(RichText::new("Loading…").color(MUTED));
                        }
                    }
                });
            }
        });
    }

    fn bottom_panel(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }
        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .default_height(160.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("LOG").color(MUTED).small());
                    if ui.small_button("Clear").clicked() {
                        self.log.clear();
                    }
                });
                ScrollArea::vertical().id_salt("log_scroll").stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.log {
                        let color = if line.contains("ERROR") { BAD } else { MUTED };
                        ui.label(RichText::new(line).color(color).small().monospace());
                    }
                });
            });
    }

    fn export_all(&mut self) {
        let mut count = 0;
        for (path, result) in &self.results {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "script.psc".to_string())
                .replace(".pex", ".psc");
            let out = self.output_dir.join(name);
            if std::fs::write(&out, result.lines.join("\n") + "\n").is_ok() {
                count += 1;
            }
        }
        self.log_line(format!("Exported {} file(s) to {}", count, self.output_dir.display()));
    }
}

fn kv(ui: &mut egui::Ui, k: &str, v: &str) {
    ui.label(RichText::new(k).color(MUTED));
    ui.label(v);
    ui.end_row();
}

/// Papyrus syntax highlighting as an egui `LayoutJob`.
fn highlight_papyrus(lines: &[String], ctx: &egui::Context) -> egui::text::LayoutJob {
    const KEYWORDS: &[&str] = &[
        "If", "ElseIf", "Else", "EndIf", "While", "EndWhile", "Function", "EndFunction",
        "Event", "EndEvent", "Return", "Struct", "EndStruct", "Property", "EndProperty",
        "Guard", "EndGuard", "TryGuard", "Auto", "AutoReadOnly", "Global", "Native",
        "Const", "Extends", "ScriptName", "State", "EndState", "Group", "EndGroup",
        "new", "as", "And", "Or", "Not", "Parent", "Self", "True", "False", "import",
    ];
    const TYPES: &[&str] = &[
        "Int", "Float", "Bool", "String", "Var", "ScriptObject", "Form", "ObjectReference",
        "Actor", "Quest", "Alias", "ActiveMagicEffect", "None",
    ];

    let mut job = egui::text::LayoutJob::default();
    let style = ctx.style();
    let mono = style.text_styles.get(&TextStyle::Monospace).map(|f| f.size).unwrap_or(13.0);
    for (li, line) in lines.iter().enumerate() {
        if li > 0 {
            job.append("\n", 0.0, TextFormat::simple(egui::FontId::monospace(mono), Color32::WHITE));
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        // Fast path: whole-line comment or blank.
        let trimmed = line.trim_start();
        if trimmed.starts_with(';') {
            job.append(
                line,
                0.0,
                TextFormat::simple(egui::FontId::monospace(mono), Color32::from_rgb(110, 130, 120)),
            );
            continue;
        }
        while i < bytes.len() {
            let b = bytes[i];
            if b == b';' {
                job.append(
                    &line[i..],
                    0.0,
                    TextFormat::simple(egui::FontId::monospace(mono), Color32::from_rgb(110, 130, 120)),
                );
                break;
            } else if b == b'"' {
                // string literal
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
                job.append(
                    &line[start..i],
                    0.0,
                    TextFormat::simple(egui::FontId::monospace(mono), Color32::from_rgb(214, 160, 100)),
                );
            } else if b.is_ascii_digit() {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                job.append(
                    &line[start..i],
                    0.0,
                    TextFormat::simple(egui::FontId::monospace(mono), Color32::from_rgb(180, 150, 220)),
                );
            } else if b.is_ascii_alphabetic() || b == b'_' || b == b':' {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b':')
                {
                    i += 1;
                }
                let word = &line[start..i];
                let color = if KEYWORDS.contains(&word) {
                    ACCENT
                } else if TYPES.contains(&word) {
                    Color32::from_rgb(120, 200, 160)
                } else if word.starts_with("::") {
                    Color32::from_rgb(160, 140, 190)
                } else {
                    Color32::from_rgb(214, 219, 229)
                };
                job.append(
                    word,
                    0.0,
                    TextFormat::simple(egui::FontId::monospace(mono), color),
                );
            } else {
                let start = i;
                while i < bytes.len()
                    && !(bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'_'
                        || bytes[i] == b':'
                        || bytes[i] == b'"'
                        || bytes[i] == b';'
                        || bytes[i].is_ascii_digit())
                {
                    i += 1;
                }
                job.append(
                    &line[start..i],
                    0.0,
                    TextFormat::simple(egui::FontId::monospace(mono), Color32::from_rgb(150, 156, 172)),
                );
            }
        }
    }
    job
}
