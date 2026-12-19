//! App state + the three-zone layout. Repaints only on input/animation events (no request_repaint loop).

use crate::settings::{Settings, WindowState, MIN_WIN_H, MIN_WIN_W};
use crate::theme;
use crate::ui::preview::{self, PreviewState};
use crate::ui::bottom_bar::ExportState;
use crate::library::{self, LibraryItem, SIZE_WARN_BYTES};
use crate::ui::library_view::{self, LibraryAction, LibraryViewState};
use crate::ui::save_dialog::{self, SaveAction, SaveDialog};
use crate::ui::{bottom_bar, dropzone, settings_panel};
use crate::worker::{self, ExportMsg, PreviewParams};
use eframe::egui::{self, pos2, vec2, Rect, UiBuilder};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WATCH_EVERY: f64 = 0.5; // seconds between Rhai file-modified checks
const SWITCH_W: f32 = 240.0; // Editor / Library switch, top-left
const SWITCH_H: f32 = 36.0;

fn modified(p: &Path) -> Option<SystemTime> { std::fs::metadata(p).and_then(|m| m.modified()).ok() }

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum FileKind { Image, Video, Text, Rhai }

impl FileKind {
    pub fn label(self) -> &'static str {
        match self { Self::Image => "Image", Self::Video => "Video", Self::Text => "ASCII text", Self::Rhai => "Rhai generator" }
    }
}

/// Which screen is showing.
#[derive(Clone, Copy, PartialEq)]
pub enum View { Editor, Library }

pub struct LoadedFile { pub path: PathBuf, pub kind: FileKind }

/// Decide what a dropped/picked file is. Err = plain-language message shown under the drop zone.
/// Python is never executed; it only gets the friendly message.
fn classify(path: &Path) -> Result<FileKind, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => Ok(FileKind::Image),
        "mp4" | "mov" | "webm" | "gif" | "mkv" => Ok(FileKind::Video),
        "txt" => Ok(FileKind::Text),
        "rhai" => Ok(FileKind::Rhai),
        "py" => Err("Python generators aren't supported. Use the Copy AI Prompt button to get a .rhai generator.".into()),
        "" => Err("That file has no extension. Drop an image, video, .txt or .rhai file.".into()),
        other => Err(format!("\".{other}\" files aren't supported. Drop an image, video, .txt or .rhai file.")),
    }
}

struct VideoExport { rx: Receiver<ExportMsg>, cancel: Arc<AtomicBool>, progress: (u32, u32) }

pub struct App {
    settings: Settings,
    last_saved: Settings,
    window: WindowState, // tracked live, written into settings only on exit (avoids a save per resize frame)
    file: Option<LoadedFile>,
    error: Option<String>,
    pick_rx: Option<Receiver<Option<PathBuf>>>,
    save_rx: Option<Receiver<Option<PathBuf>>>,
    export_msg: Option<Result<PathBuf, String>>,
    exporting: bool,
    save_video: Option<PathBuf>, // source video the open save dialog is for; None = image
    video_export: Option<VideoExport>,
    preview: PreviewState,
    mtime: Option<SystemTime>, // last seen modified-time of the loaded Rhai file
    last_poll: f64,
    export_secs: u32, // length of an animated Rhai export
    animated: bool,   // loaded file is a Rhai script that changes over time
    save_dialog: Option<SaveDialog>,
    lib_rx: Option<Receiver<Result<LibraryItem, String>>>, // library save running on its own thread
    save_after: Option<(String, PathBuf)>, // (name, temp render) waiting for the "keep output" render to finish
    view: View,
    lib_items: Vec<LibraryItem>, // refreshed on entering the Library and after a save/rename/delete
    lib_total: u64,              // total library size in bytes
    lib_view: LibraryViewState,
    lib_error: Option<String>,
    lib_id: Option<String>, // library item this editor session was opened from
    save_choice: bool,      // "Update existing / Save as new" prompt is showing
    dl_rx: Option<Receiver<Result<PathBuf, String>>>, // library Download (copy of a kept output) running
    lib_job: Option<Receiver<Result<String, String>>>, // library export/import running (Ok = summary line)
    lib_notice: Option<String>, // last export/import summary, shown in the Library
}

/// Read the library from disk: (items newest first, total bytes).
fn load_library() -> (Vec<LibraryItem>, u64) { (library::list_items(), library::total_size_bytes()) }

/// Library save on its own thread (same pattern as `browse`). Deletes the temp render when done.
fn spawn_library_save(ctx: egui::Context, name: String, src: PathBuf, kind: FileKind, settings: Settings, output: Option<PathBuf>, ui_thumb: Option<Vec<u8>>) -> Receiver<Result<LibraryItem, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let thumb = save_dialog::make_thumb(&src, kind)
            .or_else(|| output.as_deref().and_then(|o| save_dialog::make_thumb(o, FileKind::Image)))
            .or(ui_thumb);
        let r = library::save_item(&name, &src, kind, &settings, thumb, output.as_deref());
        if let Some(o) = &output { let _ = std::fs::remove_file(o); }
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    rx
}

/// Update an existing library item on its own thread (same pattern as `spawn_library_save`).
fn spawn_library_update(ctx: egui::Context, id: String, src: PathBuf, kind: FileKind, settings: Settings, ui_thumb: Option<Vec<u8>>) -> Receiver<Result<LibraryItem, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let thumb = save_dialog::make_thumb(&src, kind).or(ui_thumb);
        let _ = tx.send(library::update_item(&id, &settings, thumb));
        ctx.request_repaint();
    });
    rx
}

/// Save dialog + copy of a kept library output, on its own thread. Cancelling sends nothing.
fn spawn_library_download(ctx: egui::Context, from: PathBuf, name: String, dir: Option<PathBuf>) -> Receiver<Result<PathBuf, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let ext = from.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let mut d = rfd::FileDialog::new().add_filter("Output", &[ext.as_str()]).set_file_name(format!("{}_ascii.{ext}", name.replace(['/', '\\'], "_")));
        if let Some(dir) = dir { d = d.set_directory(dir); }
        if let Some(mut p) = d.save_file() {
            if p.extension().is_none() { p.set_extension(&ext); }
            let _ = tx.send(std::fs::copy(&from, &p).map(|_| p).map_err(|e| format!("Couldn't save the file: {e}")));
        }
        ctx.request_repaint();
    });
    rx
}

/// Library backup on its own thread: pick a folder, copy the library into <folder>/awm_library_backup_<date>[_n].
/// Cancelling the dialog sends nothing.
fn spawn_library_export(ctx: egui::Context) -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Some(parent) = rfd::FileDialog::new().pick_folder() else { ctx.request_repaint(); return };
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let date = library_view::fmt_date(secs);
        let mut dest = parent.join(format!("awm_library_backup_{date}"));
        let mut n = 2;
        while dest.exists() { dest = parent.join(format!("awm_library_backup_{date}_{n}")); n += 1; }
        let _ = tx.send(library::export_all(&dest).map(|_| format!("Library exported to {}", dest.display())));
        ctx.request_repaint();
    });
    rx
}

/// Library restore on its own thread: pick a backup folder, import its valid items.
fn spawn_library_import(ctx: egui::Context) -> Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Some(src) = rfd::FileDialog::new().pick_folder() else { ctx.request_repaint(); return };
        let _ = tx.send(library::import_all(&src).map(|(ok, skipped)| format!("Imported {ok}, skipped {skipped}")));
        ctx.request_repaint();
    });
    rx
}

impl App {
    pub fn new(settings: Settings, ctx: egui::Context) -> Self {
        Self { window: settings.window, last_saved: settings.clone(), settings, file: None, error: None, pick_rx: None, save_rx: None, export_msg: None, exporting: false, save_video: None, video_export: None, preview: PreviewState::new(&ctx), mtime: None, last_poll: 0.0, export_secs: 5, animated: false, save_dialog: None, lib_rx: None, save_after: None, view: View::Editor, lib_items: Vec::new(), lib_total: 0, lib_view: LibraryViewState::default(), lib_error: None, lib_id: None, save_choice: false, dl_rx: None, lib_job: None, lib_notice: None }
    }

    /// The settings that change the ASCII frame (and so need a new preview).
    fn params(&self) -> PreviewParams {
        let s = &self.settings;
        PreviewParams { width: s.width, charset: s.charset, invert: s.invert, style: s.style, text_px: s.text_px, text_wrap: s.text_wrap, adjust: s.adjust }
    }

    fn load(&mut self, path: PathBuf) {
        match classify(&path) {
            Ok(kind) => {
                let params = self.params();
                let video_fps = (kind == FileKind::Video).then(|| self.settings.fps());
                self.preview.open(path.clone(), params, video_fps);
                self.mtime = modified(&path);
                self.animated = kind == FileKind::Rhai && worker::script_is_animated(&path);
                self.file = Some(LoadedFile { path, kind });
                self.error = None;
                self.export_msg = None;
            }
            Err(msg) => self.error = Some(msg),
        }
    }

    /// Native file dialog on its own thread so the UI never blocks.
    fn browse(&mut self, ctx: &egui::Context) {
        if self.pick_rx.is_some() { return; }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("Supported files", &["png", "jpg", "jpeg", "webp", "bmp", "mp4", "mov", "webm", "gif", "mkv", "txt", "rhai"])
                .add_filter("All files", &["*"])
                .pick_file();
            let _ = tx.send(picked);
            ctx.request_repaint(); // wake the UI once, only when the dialog closes
        });
        self.pick_rx = Some(rx);
    }

    fn poll_dialog(&mut self) {
        let Some(rx) = &self.pick_rx else { return };
        match rx.try_recv() {
            Ok(picked) => { self.pick_rx = None; if let Some(p) = picked { self.lib_id = None; self.load(p); } }
            Err(TryRecvError::Disconnected) => self.pick_rx = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Save dialog on its own thread (same pattern as `browse`). Default name: "<source>_ascii.png" / ".mp4".
    fn export(&mut self, ctx: &egui::Context) {
        if self.save_rx.is_some() { return; }
        let Some(f) = &self.file else { return };
        let stem = f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
        self.save_video = (f.kind == FileKind::Video || (f.kind == FileKind::Rhai && self.animated)).then(|| f.path.clone());
        let (label, ext) = if self.save_video.is_some() { ("MP4 video", "mp4") } else { ("PNG image", "png") };
        let dir = self.settings.output_folder.clone().or_else(dirs::download_dir);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut d = rfd::FileDialog::new().add_filter(label, &[ext]).set_file_name(format!("{stem}_ascii.{ext}"));
            if let Some(dir) = dir { d = d.set_directory(dir); }
            let _ = tx.send(d.save_file());
            ctx.request_repaint();
        });
        self.save_rx = Some(rx);
    }

    fn poll_save(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.save_rx else { return };
        match rx.try_recv() {
            Ok(picked) => {
                self.save_rx = None;
                if let Some(mut p) = picked {
                    let src = self.save_video.take();
                    if p.extension().is_none() { p.set_extension(if src.is_some() { "mp4" } else { "png" }); }
                    match src {
                        Some(src) => {
                            let cancel = Arc::new(AtomicBool::new(false));
                            let rx = if classify(&src) == Ok(FileKind::Rhai) {
                                worker::spawn_script_export(ctx.clone(), src, p, self.settings.clone(), self.export_secs, cancel.clone())
                            } else {
                                worker::spawn_video_export(ctx.clone(), src, p, self.settings.clone(), cancel.clone())
                            };
                            self.video_export = Some(VideoExport { rx, cancel, progress: (0, 0) });
                        }
                        None => {
                            self.preview.export_image(p, self.settings.clone());
                            self.exporting = true;
                        }
                    }
                    self.export_msg = None;
                }
            }
            Err(TryRecvError::Disconnected) => self.save_rx = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Text/Rhai have no file-based thumbnail, so use the rendered preview (taken here, on the UI thread).
    fn ui_thumb(&self, kind: FileKind) -> Option<Vec<u8>> {
        matches!(kind, FileKind::Text | FileKind::Rhai).then(|| self.preview.thumb_png()).flatten()
    }

    /// `as_new` skips the "Update existing / Save as new" prompt shown for sessions opened from the Library.
    fn open_save_dialog(&mut self, as_new: bool) {
        if !as_new && self.lib_id.as_deref().is_some_and(|id| library::get_item(id).is_ok()) { self.save_choice = true; return; }
        let Some(f) = &self.file else { return };
        let stem = self.lib_id.as_ref().and_then(|id| self.lib_items.iter().find(|i| &i.id == id)).map(|i| i.name.clone())
            .or_else(|| f.path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Untitled".into());
        let warn = (f.kind == FileKind::Video)
            .then(|| std::fs::metadata(&f.path).map(|m| m.len()).unwrap_or(0))
            .filter(|b| *b > SIZE_WARN_BYTES);
        self.save_dialog = Some(SaveDialog::new(stem, warn));
    }

    /// Overwrite the settings/thumbnail of the library item this session was opened from.
    fn update_library_item(&mut self, ctx: &egui::Context) {
        let (Some(id), Some(f)) = (self.lib_id.clone(), &self.file) else { return };
        let (src, kind) = (f.path.clone(), f.kind);
        self.export_msg = None;
        self.lib_rx = Some(spawn_library_update(ctx.clone(), id, src, kind, self.settings.clone(), self.ui_thumb(kind)));
    }

    fn confirm_save(&mut self, ctx: &egui::Context) {
        let Some(d) = self.save_dialog.take() else { return };
        self.lib_id = None; // a new entry: later Saves are not "update" of the old one
        let (src, kind) = match &self.file { Some(f) => (f.path.clone(), f.kind), None => return };
        self.export_msg = None;
        if !d.keep_output {
            self.lib_rx = Some(spawn_library_save(ctx.clone(), d.name, src, kind, self.settings.clone(), None, self.ui_thumb(kind)));
            return;
        }
        // Render to a temp file first; `finish_export` then saves it into the library.
        let animated = kind == FileKind::Video || (kind == FileKind::Rhai && self.animated);
        let tmp = std::env::temp_dir().join(format!("awm_keep_{}.{}", std::process::id(), if animated { "mp4" } else { "png" }));
        if animated {
            let cancel = Arc::new(AtomicBool::new(false));
            let rx = if kind == FileKind::Rhai {
                worker::spawn_script_export(ctx.clone(), src, tmp.clone(), self.settings.clone(), self.export_secs, cancel.clone())
            } else {
                worker::spawn_video_export(ctx.clone(), src, tmp.clone(), self.settings.clone(), cancel.clone())
            };
            self.video_export = Some(VideoExport { rx, cancel, progress: (0, 0) });
        } else {
            self.preview.export_image(tmp.clone(), self.settings.clone());
            self.exporting = true;
        }
        self.save_after = Some((d.name, tmp));
    }

    /// An export finished: either report it, or (if it was the "keep output" render) continue the library save.
    fn finish_export(&mut self, ctx: &egui::Context, result: Result<PathBuf, String>) {
        let Some((name, tmp)) = self.save_after.take() else { self.export_msg = Some(result); return };
        match (result, &self.file) {
            (Ok(_), Some(f)) => {
                self.lib_rx = Some(spawn_library_save(ctx.clone(), name, f.path.clone(), f.kind, self.settings.clone(), Some(tmp), self.ui_thumb(f.kind)));
            }
            (r, _) => {
                let _ = std::fs::remove_file(&tmp);
                self.export_msg = Some(r.and(Err("Save cancelled.".into())));
            }
        }
    }

    fn poll_lib(&mut self) {
        let Some(rx) = &self.lib_rx else { return };
        match rx.try_recv() {
            Ok(r) => {
                self.lib_rx = None;
                self.export_msg = Some(r.map(|i| library::item_dir(&i.id).unwrap_or_default()));
                self.refresh_library();
            }
            Err(TryRecvError::Disconnected) => { self.lib_rx = None; self.export_msg = Some(Err("Save stopped unexpectedly.".into())); }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn refresh_library(&mut self) {
        (self.lib_items, self.lib_total) = load_library();
        self.lib_view.retain(&self.lib_items);
    }

    /// Restore an item's source + saved Settings into the editor. On failure sets `lib_error`, stays in the Library.
    fn open_item(&mut self, id: &str) -> bool {
        if self.video_export.is_some() || self.save_after.is_some() || self.lib_rx.is_some() {
            self.lib_error = Some("Wait for the current export or save to finish.".into());
            return false;
        }
        let item = match library::get_item(id) { Ok(i) => i, Err(e) => { self.lib_error = Some(e); return false; } };
        let Some(path) = library::source_path(&item).filter(|p| p.is_file()) else {
            self.lib_error = Some("The saved source file is missing.".into());
            return false;
        };
        // shortcut: only images are decode-checked here; a bad video/script shows its error in the editor.
        let check = classify(&path).map_err(|_| "The saved source file has an unsupported type.".to_string()).and_then(|k| {
            if k == FileKind::Image { image::image_dimensions(&path).map_err(|e| format!("The saved image can't be read: {e}"))?; }
            Ok(())
        });
        if let Err(e) = check { self.lib_error = Some(e); return false; }
        let mut s = item.settings;
        s.window = self.settings.window; // window size and output folder belong to this machine, not the item
        s.output_folder = self.settings.output_folder.clone();
        s.sanitize();
        self.settings = s; // persist_if_changed writes it on this frame
        self.save_dialog = None;
        self.load(path);
        self.lib_id = Some(item.id);
        self.lib_error = None;
        self.view = View::Editor;
        true
    }

    fn handle_library_action(&mut self, ctx: &egui::Context, action: LibraryAction) {
        match action {
            LibraryAction::Open(id) => { self.open_item(&id); }
            LibraryAction::Download(id) => {
                if self.dl_rx.is_some() { return; }
                let item = match library::get_item(&id) { Ok(i) => i, Err(e) => { self.lib_error = Some(e); return; } };
                match library::output_path(&item).filter(|p| p.is_file()) {
                    // a kept render exists: just copy it
                    Some(out) => {
                        let dir = self.settings.output_folder.clone().or_else(dirs::download_dir);
                        self.dl_rx = Some(spawn_library_download(ctx.clone(), out, item.name, dir));
                    }
                    // none kept: open it and run the normal export (save dialog + render)
                    None => { if self.open_item(&id) { self.export(ctx); } }
                }
            }
            LibraryAction::ExportAll => {
                if self.lib_job.is_none() { self.lib_error = None; self.lib_notice = None; self.lib_job = Some(spawn_library_export(ctx.clone())); }
            }
            LibraryAction::ImportAll => {
                if self.lib_job.is_none() { self.lib_error = None; self.lib_notice = None; self.lib_job = Some(spawn_library_import(ctx.clone())); }
            }
            LibraryAction::Rename(id, name) => {
                self.lib_error = library::rename_item(&id, &name).err();
                self.refresh_library();
            }
            LibraryAction::Delete(id) => {
                if self.lib_id.as_deref() == Some(id.as_str()) { self.lib_id = None; }
                self.lib_error = library::delete_item(&id).err();
                self.refresh_library();
            }
        }
    }

    fn poll_lib_job(&mut self) {
        let Some(rx) = &self.lib_job else { return };
        match rx.try_recv() {
            Ok(r) => {
                self.lib_job = None;
                (self.lib_notice, self.lib_error) = match r { Ok(m) => (Some(m), None), Err(e) => (None, Some(e)) };
                self.refresh_library();
            }
            Err(TryRecvError::Disconnected) => self.lib_job = None, // dialog cancelled
            Err(TryRecvError::Empty) => {}
        }
    }

    fn poll_dl(&mut self) {
        let Some(rx) = &self.dl_rx else { return };
        match rx.try_recv() {
            Ok(r) => { self.dl_rx = None; self.lib_error = r.err(); }
            Err(TryRecvError::Disconnected) => self.dl_rx = None, // dialog cancelled
            Err(TryRecvError::Empty) => {}
        }
    }

    fn poll_video(&mut self, ctx: &egui::Context) {
        let Some(v) = &mut self.video_export else { return };
        let result = loop {
            match v.rx.try_recv() {
                Ok(ExportMsg::ExportProgress(done, total)) => v.progress = (done, total),
                Ok(ExportMsg::ExportDone(r)) => break r,
                Err(TryRecvError::Disconnected) => break Err("Export stopped unexpectedly.".into()),
                Err(TryRecvError::Empty) => return,
            }
        };
        self.video_export = None;
        self.finish_export(ctx, result);
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().find_map(|f| f.path) { self.view = View::Editor; self.lib_id = None; self.load(path); }
    }

    fn track_window(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) || v.maximized == Some(true) { return; }
            if let Some(r) = v.inner_rect { self.window.w = r.width(); self.window.h = r.height(); }
            if let Some(r) = v.outer_rect { self.window.x = Some(r.min.x); self.window.y = Some(r.min.y); }
        });
    }

    /// Save when a setting changed, but not mid-drag (slider) so we don't write on every frame.
    fn persist_if_changed(&mut self, ctx: &egui::Context) {
        if self.settings != self.last_saved && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.save();
            self.last_saved = self.settings.clone();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_dialog();
        self.poll_save(ctx);
        self.poll_video(ctx);
        self.poll_lib();
        self.poll_dl();
        self.poll_lib_job();
        self.preview.poll(ctx);
        if let Some(r) = self.preview.take_export() { self.exporting = false; self.finish_export(ctx, r); }
        self.handle_drops(ctx);
        self.track_window(ctx);
        // Frames are sampled at decode time, so a new FPS needs a new decode (once the slider is released).
        if let Some(f) = self.file.as_ref().filter(|f| f.kind == FileKind::Video) {
            if self.preview.fps != Some(self.settings.fps()) && !ctx.input(|i| i.pointer.any_down()) {
                self.load(f.path.clone());
            }
        }
        // Rhai auto-reload: poll the file's modified-time ~every 500 ms; keep the last good image on error.
        if let Some(path) = self.file.as_ref().filter(|f| f.kind == FileKind::Rhai).map(|f| f.path.clone()) {
            let now = ctx.input(|i| i.time);
            if now - self.last_poll >= WATCH_EVERY {
                self.last_poll = now;
                let m = modified(&path);
                if m.is_some() && m != self.mtime {
                    self.mtime = m;
                    self.animated = worker::script_is_animated(&path);
                    let params = self.params();
                    self.preview.reload(path, params);
                }
            }
            ctx.request_repaint_after(Duration::from_secs_f64(WATCH_EVERY));
        }
        self.preview.keys(ctx);
        let fps = self.settings.fps();
        self.preview.tick(ctx, fps);
        let drag_hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let kind = self.file.as_ref().map(|f| f.kind);
        let (mut browse, mut clear, mut export, mut cancel, mut save) = (false, false, false, false, false);
        let mut lib_action: Option<LibraryAction> = None;
        let export_state = match kind {
            Some(_) if self.exporting || self.video_export.is_some() || self.save_rx.is_some() || self.lib_rx.is_some() => ExportState::Busy,
            Some(_) => ExportState::Ready,
            None => ExportState::Off,
        };
        let can_save = matches!(export_state, ExportState::Ready);

        egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::BG)).show(ctx, |ui| {
            // One manual layout (instead of side/bottom panels) so Tab order follows
            // visual order: switch -> preview -> settings -> bottom bar.
            let full = ui.max_rect();
            let bar_h = 64.0;
            let bar = Rect::from_min_max(pos2(full.left(), full.bottom() - bar_h), full.max);

            // Editor / Library switch, top-left.
            let switch = Rect::from_min_size(full.min + vec2(theme::PAD, theme::PAD), vec2(SWITCH_W, SWITCH_H));
            let mut changed = false;
            ui.allocate_new_ui(UiBuilder::new().max_rect(switch), |ui| {
                changed = theme::segmented(ui, &[(View::Editor, "Editor", None), (View::Library, "Library", None)], &mut self.view);
            });
            if changed && self.view == View::Library {
                (self.lib_items, self.lib_total) = load_library(); // fresh list every time the Library opens
                self.lib_view.retain(&self.lib_items);
                self.lib_error = None;
                self.lib_notice = None;
            }

            let top = full.top() + theme::PAD + SWITCH_H;
            let bottom = if self.view == View::Editor { bar.top() } else { full.bottom() };
            let body = Rect::from_min_max(pos2(full.left(), top), pos2(full.right(), bottom)).shrink(theme::PAD);

            if self.view == View::Library {
                ui.allocate_new_ui(UiBuilder::new().max_rect(body), |ui| {
                    lib_action = library_view::show(ui, &mut self.lib_view, &self.lib_items, self.lib_total, self.lib_error.as_deref(), self.lib_notice.as_deref());
                });
                return;
            }

            let left_w = ((body.width() - theme::PAD) * 0.62).floor();
            let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
            let right = Rect::from_min_max(pos2(left.right() + theme::PAD, body.top()), body.max);

            ui.allocate_new_ui(UiBuilder::new().max_rect(left), |ui| {
                theme::card(ui, |ui| match &self.file {
                    None => dropzone::show(ui, drag_hover, self.error.as_deref(), &mut browse),
                    Some(f) => preview::show(ui, f, &mut self.preview, fps, &mut self.settings.style, self.error.as_deref(), &mut clear),
                });
            });
            ui.allocate_new_ui(UiBuilder::new().max_rect(right), |ui| {
                theme::card(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        settings_panel::show(ui, &mut self.settings, kind);
                    });
                });
            });
            let duration = (kind == Some(FileKind::Rhai) && self.animated).then_some(&mut self.export_secs);
            bottom_bar::show(ui, bar, &self.settings, export_state, self.video_export.as_ref().map(|v| v.progress), self.export_msg.as_ref(), &mut export, &mut cancel, duration, can_save, &mut save);

            // Staggered startup reveal: left card, settings card, then the bottom bar.
            theme::reveal(ctx, left, 0.00, 0.55);
            theme::reveal(ctx, right, 0.12, 0.55);
            theme::reveal(ctx, bar, 0.24, 0.55);
        });

        if let Some(a) = lib_action { self.handle_library_action(ctx, a); }
        if browse { self.browse(ctx); }
        if export { self.export(ctx); }
        if save { self.open_save_dialog(false); }
        match self.save_dialog.as_mut().map(|d| save_dialog::show(ctx, d)) {
            Some(SaveAction::Save) => self.confirm_save(ctx),
            Some(SaveAction::Cancel) => self.save_dialog = None,
            _ => {}
        }
        if self.save_choice {
            let (mut open, mut update, mut new) = (true, false, false);
            egui::Window::new("Save to Library").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                ui.label("This was opened from your Library.");
                ui.horizontal(|ui| {
                    update = ui.button("Update existing").clicked();
                    new = ui.button("Save as new").clicked();
                });
            });
            if update { self.save_choice = false; self.update_library_item(ctx); }
            else if new { self.save_choice = false; self.open_save_dialog(true); }
            else if !open { self.save_choice = false; }
        }
        if cancel { if let Some(v) = &self.video_export { v.cancel.store(true, Ordering::Relaxed); } }
        if clear { self.lib_id = None; self.save_dialog = None; self.file = None; self.error = None; self.export_msg = None; self.preview.close(); }
        if matches!(self.file.as_ref().map(|f| f.kind), Some(FileKind::Image | FileKind::Video | FileKind::Text | FileKind::Rhai)) {
            let params = self.params();
            self.preview.sync(params);
        }
        self.persist_if_changed(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.window = WindowState {
            w: self.window.w.max(MIN_WIN_W),
            h: self.window.h.max(MIN_WIN_H),
            ..self.window
        };
        self.settings.save();
    }
}
