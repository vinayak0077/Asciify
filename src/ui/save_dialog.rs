//! "Save to library" popup + thumbnail helper. UI only; the actual save is `library::save_item`.

use crate::app::FileKind;
use crate::theme::{self, Kind};
use crate::video;
use eframe::egui::{self, Align2, Key};
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub struct SaveDialog {
    pub name: String,
    pub keep_output: bool,
    /// Some(bytes) only for videos larger than `library::SIZE_WARN_BYTES`.
    pub warn_bytes: Option<u64>,
    focused: bool,
}

impl SaveDialog {
    pub fn new(name: String, warn_bytes: Option<u64>) -> Self {
        Self { name, keep_output: false, warn_bytes, focused: false }
    }
}

pub enum SaveAction { Open, Save, Cancel }

pub fn show(ctx: &egui::Context, d: &mut SaveDialog) -> SaveAction {
    let mut action = SaveAction::Open;
    egui::Window::new("save_to_library")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(340.0);
            theme::section_title(ui, "Save to library");
            ui.label(theme::muted("Name"));
            let te = ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY));
            if !d.focused { te.request_focus(); d.focused = true; }
            let named = !d.name.trim().is_empty();
            if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && named { action = SaveAction::Save; }
            theme::toggle(ui, "Also keep rendered output", &mut d.keep_output);
            if let Some(b) = d.warn_bytes {
                ui.label(theme::muted(&format!("Large video: {:.0} MB will be copied into the library.", b as f64 / 1_048_576.0)));
            }
            ui.horizontal(|ui| {
                if theme::button_w(ui, "Save", Kind::Primary, named, 96.0).clicked() { action = SaveAction::Save; }
                if theme::button_w(ui, "Cancel", Kind::Secondary, true, 96.0).clicked() { action = SaveAction::Cancel; }
            });
        });
    if ctx.input(|i| i.key_pressed(Key::Escape)) { action = SaveAction::Cancel; }
    action
}

/// PNG bytes of a thumbnail (max 256px). Images: the source. Videos: first frame via ffmpeg.
/// Text/Rhai: None. Call from a worker thread (decodes files).
pub fn make_thumb(path: &Path, kind: FileKind) -> Option<Vec<u8>> {
    let img = match kind {
        FileKind::Image => image::open(path).ok()?,
        FileKind::Video => {
            let ff = video::locate()?;
            let go = AtomicBool::new(false);
            let f = video::decode(&ff, path, 256, 1, 1.0, &go, |_| {}).ok()?.into_iter().next()?;
            image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(f.cols as u32, f.rows as u32, f.rgb)?)
        }
        _ => return None,
    };
    let mut buf = Vec::new();
    img.thumbnail(256, 256).write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).ok()?;
    Some(buf)
}
