//! One long-lived preview thread. It sleeps on a channel (zero CPU when idle), coalesces
//! bursts of jobs (e.g. slider dragging) into the newest one, and wakes the UI only when a
//! result is ready. Results are tagged with a sequence number so the UI can show a
//! "still working" state and ignore results for a file that has since been closed.

use crate::convert::{self, AsciiGrid};
use crate::export;
use crate::render::Renderer;
use crate::script;
use crate::settings::{Charset, ColorStyle, Settings};
use crate::text;
use crate::video::{self, Frame};
use eframe::egui;
use image::{Rgb, RgbImage};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

pub const BIG_W: u32 = 960; // big preview is always 16:9 (all resolutions are 16:9)
pub const BIG_H: u32 = 540;
pub const THUMB_W: u32 = 288;
pub const THUMB_H: u32 = 162;
const THUMB_COLS: u32 = 56; // thumbnails use a smaller grid so they are fast
const MAX_SOURCE_SIDE: u32 = 1600; // decoded images are downscaled once to keep RAM small
const VIDEO_COLS: usize = 240; // the widest grid the width slider allows, so resizing never re-decodes
/// Longest video accepted: 75 s at 12 fps. About 90 MB at 16:9, 260 MB for a 9:16 portrait clip.
pub const MAX_VIDEO_FRAMES: usize = 900;
const MAX_TEXT_BYTES: u64 = 200 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub struct PreviewParams { pub width: u32, pub charset: Charset, pub invert: bool, pub style: ColorStyle, pub text_px: f32, pub text_wrap: u32, pub adjust: crate::settings::Adjust }

pub enum Job {
    /// `video_fps` is Some for videos. Setting `cancel` stops an in-flight decode.
    Open { seq: u64, path: PathBuf, params: PreviewParams, video_fps: Option<u32>, cancel: Arc<AtomicBool> },
    Render { seq: u64, params: PreviewParams, frame: usize, t: f64 },
    Close { seq: u64 },
    /// Renders the loaded source to a PNG at `out`. Answered with `Msg::ExportDone`.
    ExportImage { out: PathBuf, settings: Settings },
}
impl Job {
    fn seq(&self) -> u64 {
        match self {
            Job::Open { seq, .. } | Job::Render { seq, .. } | Job::Close { seq } => *seq,
            Job::ExportImage { .. } => 0,
        }
    }
}

pub enum Msg {
    /// `thumbs` is Some only when the ASCII grid changed (the 4 thumbnails depend on it, not on the style choice).
    Frames { seq: u64, big: RgbImage, thumbs: Option<Vec<RgbImage>>, frames: usize },
    Failed { seq: u64, error: String },
    /// Video frames decoded so far.
    Progress { seq: u64, frames: usize },
    ExportDone(Result<PathBuf, String>),
}

/// Video export runs on its own thread and channel: on the preview worker it would stall the preview until done.
pub enum ExportMsg { ExportProgress(u32, u32), ExportDone(Result<PathBuf, String>) }

pub fn spawn_video_export(ctx: egui::Context, src: PathBuf, out: PathBuf, settings: Settings, cancel: Arc<AtomicBool>) -> Receiver<ExportMsg> {
    spawn_export(ctx, src, out, cancel, move |src, out, cancel, progress| export::export_video(src, out, &settings, cancel, progress))
}

/// Animated Rhai export. Same messages as video export, so the progress and cancel UI work unchanged.
pub fn spawn_script_export(ctx: egui::Context, script: PathBuf, out: PathBuf, settings: Settings, secs: u32, cancel: Arc<AtomicBool>) -> Receiver<ExportMsg> {
    spawn_export(ctx, script, out, cancel, move |script, out, cancel, progress| {
        let code = load_script(script)?;
        export::export_script(out, &settings, secs, cancel, progress, |t| script_grid(&code, settings.width, t))
    })
}

fn spawn_export(ctx: egui::Context, src: PathBuf, out: PathBuf, cancel: Arc<AtomicBool>,
    run: impl FnOnce(&Path, &Path, &AtomicBool, &mut dyn FnMut(u32, u32)) -> Result<(), String> + Send + 'static) -> Receiver<ExportMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // Overwriting the source would destroy it (and a failed export deletes `out`).
        let same = matches!((src.canonicalize(), out.canonicalize()), (Ok(a), Ok(b)) if a == b);
        let r = if same {
            Err("Can't overwrite the source file. Choose another name.".to_string())
        } else {
            run(&src, &out, &cancel, &mut |done, total| {
                let _ = tx.send(ExportMsg::ExportProgress(done, total));
                ctx.request_repaint();
            })
        };
        // A cancel is reported in plain words, not as a raw error.
        let r = r.map(|_| out).map_err(|e| if cancel.load(Ordering::Relaxed) { "Export cancelled".into() } else { e });
        let _ = tx.send(ExportMsg::ExportDone(r));
        ctx.request_repaint();
    });
    rx
}

pub struct Worker { tx: Sender<Job>, pub rx: Receiver<Msg> }

impl Worker {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (jtx, jrx) = mpsc::channel();
        let (mtx, mrx) = mpsc::channel();
        std::thread::Builder::new()
            .name("preview-worker".into())
            .spawn(move || run(jrx, mtx, ctx))
            .expect("failed to start preview worker");
        Self { tx: jtx, rx: mrx }
    }
    pub fn send(&self, job: Job) { let _ = self.tx.send(job); }
}

#[derive(PartialEq, Clone, Copy)]
struct GridKey { width: u32, charset: Charset, invert: bool, adjust: crate::settings::Adjust }

struct State {
    source: Option<RgbImage>, // for a video: its first frame
    text: Option<(PathBuf, f32, u32)>, // text files only: path, and the px/wrap `source` was drawn with
    script: Option<String>, // .rhai files only: the script source (`source` is then a 1x1 placeholder)
    frames: Vec<Frame>, // empty for images
    frame: usize, // which frame `grid` was built from
    grid_t: f64, // script time `grid` was built at
    key: Option<GridKey>,
    grid: Option<AsciiGrid>,
    thumb_grid: Option<AsciiGrid>,
    big: Renderer,
    thumb: Renderer,
}

fn run(rx: Receiver<Job>, tx: Sender<Msg>, ctx: egui::Context) {
    let mut st = State { source: None, text: None, script: None, frames: Vec::new(), frame: 0, grid_t: 0.0, key: None, grid: None, thumb_grid: None, big: Renderer::new(), thumb: Renderer::new() };
    while let Ok(first) = rx.recv() {
        // Coalesce: take everything queued, keep only the newest render request.
        let mut jobs = vec![first];
        while let Ok(j) = rx.try_recv() { jobs.push(j); }
        let batch_seq = jobs.iter().map(Job::seq).max().unwrap_or(0);

        let mut render: Option<(PreviewParams, usize, f64)> = None;
        let mut failed: Option<String> = None;
        for job in jobs {
            match job {
                Job::Close { .. } => {
                    st.source = None; st.text = None; st.script = None; st.frames = Vec::new(); st.key = None; st.grid = None; st.thumb_grid = None; // free memory
                    render = None;
                    failed = None;
                }
                Job::Open { seq, path, params, video_fps, cancel } => {
                    render = None;
                    failed = None;
                    st.key = None; // force new thumbnails for the new file
                    st.source = None; st.frames = Vec::new(); st.grid = None; st.thumb_grid = None; // free the old file before decoding
                    st.script = None;
                    st.text = is_txt(&path).then(|| (path.clone(), params.text_px, params.text_wrap));
                    let loaded = match video_fps {
                        None if is_rhai(&path) => load_script(&path).map(|s| { st.script = Some(s); RgbImage::new(1, 1) }),
                        None => load_source(&path, params),
                        Some(fps) => load_video(video::locate().as_deref(), &path, fps, &cancel, |frames| {
                            let _ = tx.send(Msg::Progress { seq, frames });
                            ctx.request_repaint();
                        })
                        .map(|f| {
                            st.frames = f;
                            frame_image(&st.frames[0])
                        }),
                    };
                    match loaded {
                        Ok(img) => { st.source = Some(img); render = Some((params, 0, 0.0)); }
                        Err(e) => failed = Some(e),
                    }
                }
                Job::Render { params, frame, t, .. } => { if st.source.is_some() { render = Some((params, frame, t)); } }
                Job::ExportImage { out, settings } => {
                    // Text sources: the queued Render may not have redrawn yet, so draw with the settings being exported.
                    let stale_text = match &st.text {
                        Some((path, px, wrap)) if (*px, *wrap) != (settings.text_px, settings.text_wrap) => Some(load_text(path, settings.text_px, settings.text_wrap)),
                        _ => None,
                    };
                    let r = match (stale_text, &st.source) {
                        (Some(Err(e)), _) => Err(e),
                        (Some(Ok(img)), _) => export::render_image_png(&img, &settings, &out).map(|_| out.clone()),
                        (None, Some(_)) if st.script.is_some() => script_grid(st.script.as_deref().unwrap_or_default(), settings.width, 0.0)
                            .and_then(|g| export::render_grid_png(&g, &settings, 16, 9, &out))
                            .map(|_| out.clone()),
                        (None, Some(img)) => export::render_image_png(img, &settings, &out).map(|_| out.clone()),
                        (None, None) => Err("No image is loaded.".to_string()),
                    };
                    let _ = tx.send(Msg::ExportDone(r));
                    ctx.request_repaint();
                }
            }
        }

        let msg = match (failed, render) {
            (Some(error), _) => Some(Msg::Failed { seq: batch_seq, error }),
            (None, Some((p, frame, t))) => Some(st.render(batch_seq, p, frame, t)),
            _ => None,
        };
        if let Some(m) = msg { let _ = tx.send(m); ctx.request_repaint(); }
    }
}

impl State {
    fn render(&mut self, seq: u64, p: PreviewParams, frame: usize, t: f64) -> Msg {
        if let Some((path, px, wrap)) = &mut self.text {
            if (*px, *wrap) != (p.text_px, p.text_wrap) {
                match load_source(path, p) {
                    Ok(img) => { self.source = Some(img); self.key = None; } // redraw grid and thumbnails
                    Err(error) => return Msg::Failed { seq, error },
                }
                (*px, *wrap) = (p.text_px, p.text_wrap);
            }
        }
        let key = GridKey { width: p.width, charset: p.charset, invert: p.invert, adjust: p.adjust };
        let mut thumbs = None;
        let new_key = self.key != Some(key);
        let src = self.source.as_ref().expect("checked by caller");
        if new_key || self.frame != frame || (self.script.is_some() && self.grid_t != t) {
            let decoded = self.frames.get(frame).map(frame_image);
            let grid = match &self.script {
                Some(s) => match script_grid(s, p.width, t) { Ok(g) => g, Err(error) => return Msg::Failed { seq, error } },
                None => convert::image_to_grid_adj(decoded.as_ref().unwrap_or(src), p.width, p.charset, p.invert, &p.adjust),
            };
            self.grid = Some(grid);
            self.frame = frame;
            self.grid_t = t;
        }
        // Thumbnails always show the first frame, so playback doesn't re-render all four.
        if new_key {
            let tg = match &self.script {
                Some(s) => match script_grid(s, p.width.min(THUMB_COLS), 0.0) { Ok(g) => g, Err(error) => return Msg::Failed { seq, error } },
                None => convert::image_to_grid_adj(src, p.width.min(THUMB_COLS), p.charset, p.invert, &p.adjust),
            };
            thumbs = Some(ColorStyle::ALL.iter().map(|&s| self.thumb.render(&tg, s, THUMB_W, THUMB_H)).collect());
            self.thumb_grid = Some(tg);
            self.key = Some(key);
        }
        let big = self.big.render(self.grid.as_ref().expect("grid built above"), p.style, BIG_W, BIG_H);
        // Debug builds only: dump the frame so the render pipeline can be inspected as a PNG.
        #[cfg(debug_assertions)]
        if frame == 0 && self.script.is_none() { let _ = big.save(std::env::temp_dir().join("awm_preview.png")); } // a PNG per frame would stall playback
        Msg::Frames { seq, big, thumbs, frames: self.frames.len() }
    }
}

fn is_rhai(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rhai"))
}

fn load_script(path: &Path) -> Result<String, String> {
    let friendly = |e: std::io::Error| format!("Couldn't open this script: {e}");
    if std::fs::metadata(path).map_err(friendly)?.len() > MAX_TEXT_BYTES {
        return Err("This script is too big. The limit is 200 KB.".into());
    }
    let s = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read this script as UTF-8 text: {e}"))?;
    Ok(s.trim_start_matches('\u{feff}').to_owned())
}

/// Runs the script at time `t` (seconds). Errors keep Rhai's "(line N, position M)"; a panic becomes an error too.
fn script_grid(src: &str, cols: u32, t: f64) -> Result<AsciiGrid, String> {
    let rows = convert::rows_for(cols, 16, 9); // scripts have no source image; output is 16:9
    std::panic::catch_unwind(|| script::run_script(src, cols, rows, t))
        .unwrap_or_else(|_| Err("The script crashed. Check it for mistakes.".into()))
}

/// True if the script's output changes with `t`. Call once when the file is opened.
/// shortcut: samples a few times on a small grid; let the user choose if a script is ever misjudged.
pub fn script_is_animated(path: &Path) -> bool {
    let Ok(code) = load_script(path) else { return false };
    let look = |t| script_grid(&code, 48, t).ok().map(|g| g.cells.iter().map(|c| (c.ch, c.rgb)).collect::<Vec<_>>());
    let first = look(0.0);
    [0.1, 0.7, 2.3, 11.9].into_iter().any(|t| look(t) != first)
}

fn is_txt(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
}

/// Decode, shrink once, and flatten transparency onto black. Text files are drawn instead.
fn load_source(path: &Path, p: PreviewParams) -> Result<RgbImage, String> {
    if is_txt(path) {
        return load_text(path, p.text_px, p.text_wrap);
    }
    let friendly = |e: &dyn std::fmt::Display| format!("Couldn't open this image: {e}");
    let img = image::ImageReader::open(path)
        .map_err(|e| friendly(&e))?
        .with_guessed_format() // trust the file's bytes over its extension
        .map_err(|e| friendly(&e))?
        .decode()
        .map_err(|e| friendly(&e))?;
    let img = if img.width().max(img.height()) > MAX_SOURCE_SIDE { img.thumbnail(MAX_SOURCE_SIDE, MAX_SOURCE_SIDE) } else { img };
    let rgba = img.to_rgba8();
    Ok(RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let a = p[3] as u16;
        Rgb([(p[0] as u16 * a / 255) as u8, (p[1] as u16 * a / 255) as u8, (p[2] as u16 * a / 255) as u8])
    }))
}

fn load_text(path: &Path, px: f32, max_width: u32) -> Result<RgbImage, String> {
    let friendly = |e: std::io::Error| format!("Couldn't open this text file: {e}");
    if std::fs::metadata(path).map_err(friendly)?.len() > MAX_TEXT_BYTES {
        return Err("This text file is too big. The limit is 200 KB.".into());
    }
    let bytes = std::fs::read(path).map_err(friendly)?;
    let s = String::from_utf8(bytes).map_err(|_| "This text file isn't valid UTF-8. Save it as UTF-8 and try again.".to_string())?;
    Ok(text::text_to_image(s.trim_start_matches('\u{feff}'), px, max_width)) // strip Notepad's BOM
}

/// Decode a whole video at preview size. Stops just past the cap, so a long file costs bounded memory.
fn load_video(ffmpeg: Option<&Path>, path: &Path, fps: u32, cancel: &AtomicBool, on_frame: impl FnMut(usize)) -> Result<Vec<Frame>, String> {
    let ffmpeg = ffmpeg.ok_or("ffmpeg not found. Put ffmpeg.exe in the assets folder next to the app.")?;
    let secs = (MAX_VIDEO_FRAMES + 2) as f32 / fps as f32;
    let frames = video::decode(ffmpeg, path, VIDEO_COLS, fps, secs, cancel, on_frame).map_err(|e| e.to_string())?;
    if frames.len() > MAX_VIDEO_FRAMES {
        let limit = MAX_VIDEO_FRAMES as u32 / fps;
        return Err(format!("This video is too long. The limit is {limit} seconds at {fps} fps. Trim it or lower the FPS."));
    }
    Ok(frames)
}

fn frame_image(f: &Frame) -> RgbImage {
    RgbImage::from_raw(f.cols as u32, f.rows as u32, f.rgb.clone()).expect("decode returns cols * rows * 3 bytes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn video_export_never_overwrites_its_source() {
        let p = std::env::temp_dir().join("awm_same.mp4");
        std::fs::write(&p, b"keep").unwrap();
        let rx = spawn_video_export(egui::Context::default(), p.clone(), p.clone(), Settings::default(), Default::default());
        assert!(matches!(rx.recv(), Ok(ExportMsg::ExportDone(Err(_)))));
        assert_eq!(std::fs::read(&p).unwrap(), b"keep");
    }

    #[test]
    fn detects_animated_scripts() {
        let check = |name: &str, body: &str| {
            let p = std::env::temp_dir().join(name);
            std::fs::write(&p, format!("fn cell(x, y, cols, rows, t) {{ {body} }}")).unwrap();
            script_is_animated(&p)
        };
        assert!(!check("awm_still.rhai", r##""#""##));
        assert!(check("awm_moving.rhai", r#"if t > 0.5 { "a" } else { "b" }"#));
    }

    #[test]
    fn missing_ffmpeg_is_a_readable_error() {
        let go = AtomicBool::new(false);
        let e = load_video(None, Path::new("a.mp4"), 12, &go, |_| {}).err().unwrap();
        assert!(e.starts_with("ffmpeg not found"));
    }

    #[test]
    fn render_uses_the_requested_frame_and_keeps_thumbnails() {
        let f = |v: u8| Frame { cols: 16, rows: 9, rgb: vec![v; 16 * 9 * 3] };
        let frames = vec![f(0), f(255)];
        let mut st = State { source: Some(frame_image(&frames[0])), text: None, script: None, frames, frame: 0, grid_t: 0.0, key: None, grid: None, thumb_grid: None, big: Renderer::new(), thumb: Renderer::new() };
        let p = PreviewParams { width: 40, charset: Charset::Classic, invert: false, style: ColorStyle::White, text_px: 64.0, text_wrap: 1200, adjust: crate::settings::Adjust::default() };
        let ch = |st: &State| st.grid.as_ref().unwrap().cells[0].ch;
        assert!(matches!(st.render(1, p, 0, 0.0), Msg::Frames { thumbs: Some(_), frames: 2, .. }));
        assert_eq!(ch(&st), ' ');
        assert!(matches!(st.render(2, p, 1, 0.0), Msg::Frames { thumbs: None, .. }));
        assert_eq!(ch(&st), '@');
        st.render(3, PreviewParams { invert: true, ..p }, 1, 0.0);
        assert_eq!(ch(&st), ' ');
    }

    #[test]
    fn video_loads_up_to_the_cap_and_is_rejected_past_it() {
        let ff = Path::new(if cfg!(windows) { "assets/ffmpeg.exe" } else { "ffmpeg" });
        let go = AtomicBool::new(false);
        for (n, fits) in [(MAX_VIDEO_FRAMES, true), (MAX_VIDEO_FRAMES + 30, false)] {
            let clip = std::env::temp_dir().join(format!("awm_cap_{n}.gif"));
            let secs = n as f32 / 10.0;
            let src = format!("testsrc=s=32x18:r=10:d={secs}");
            let ok = Command::new(ff).args(["-v", "error", "-y", "-f", "lavfi", "-i", &src]).arg(&clip).status().unwrap();
            assert!(ok.success());
            let r = load_video(Some(ff), &clip, 10, &go, |_| {});
            match r {
                Ok(f) => assert!(fits && f.len() == n && frame_image(&f[0]).width() as usize == VIDEO_COLS),
                Err(e) => assert!(!fits && e.contains("too long"), "{e}"),
            }
        }
    }
}
