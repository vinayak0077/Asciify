//! Fixed bottom bar: output folder | status/estimate | Export + Render. Render/estimate are inert until later milestones.
//! The center is a live status line: a light that is dim (nothing loaded), solid (ready) or pulsing (working),
//! and a check mark that fades in once a file has been saved.

use crate::settings::Settings;
use crate::theme::{self, Kind};
use eframe::egui::{pos2, vec2, Align, Direction, DragValue, Id, Layout, Rect, RichText, Stroke, Ui, UiBuilder};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
pub enum ExportState { Off, Busy, Ready }

pub fn show(ui: &mut Ui, rect: Rect, s: &Settings, export: ExportState, progress: Option<(u32, u32)>, status: Option<&Result<PathBuf, String>>, click_export: &mut bool, click_cancel: &mut bool, duration: Option<&mut u32>, can_save: bool, save: &mut bool) {
    let p = ui.painter();
    p.rect_filled(rect, 0.0, theme::GLASS);
    p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0_f32, theme::GLASS_EDGE));

    let inner = rect.shrink2(vec2(theme::PAD, theme::GAP));
    let left = Rect::from_min_size(inner.min, vec2(inner.width() * 0.38, inner.height()));
    let right = Rect::from_min_max(pos2(inner.right() - 330.0, inner.top()), inner.max);
    let center = Rect::from_min_max(pos2(left.right() + theme::PAD, inner.top()), pos2(right.left() - theme::PAD, inner.bottom()));

    // Left: folder path (middle-truncated) + Change.
    ui.allocate_new_ui(UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Center)), |ui| {
        let folder = s.output_folder.clone().or_else(dirs::download_dir);
        let full = folder.map(|p| p.display().to_string()).unwrap_or_else(|| "Downloads".into());
        let max_chars = (((left.width() - 100.0) / 8.0) as usize).max(12); // ~8px per mono glyph
        ui.label(theme::muted("Output"));
        let r = ui.label(RichText::new(truncate_middle(&full, max_chars)).monospace().size(13.0).color(theme::FG));
        r.on_hover_text(full);
        // The folder dialog is Milestone 4; disabled (not hidden) so the layout is final.
        theme::button(ui, "Change", Kind::Secondary, false).on_disabled_hover_text("Folder picker arrives in Milestone 4");
    });

    // Center: video export progress, else export result, else what the app is doing / ready for.
    if let Some((done, total)) = progress {
        ui.allocate_new_ui(UiBuilder::new().max_rect(center).layout(Layout::right_to_left(Align::Center)), |ui| {
            if theme::button(ui, "Cancel", Kind::Secondary, true).clicked() { *click_cancel = true; }
            // total is 0 while the source is still being decoded.
            let (frac, text) = if total == 0 { (None, "Preparing…".to_string()) } else { (Some(done as f32 / total as f32), format!("frame {done} / {total}")) };
            theme::progress(ui, frac, &text);
        });
    } else {
        // Fed every frame so it resets to 0 when there is no result, and fades in when one arrives.
        let a = ui.ctx().animate_bool_with_time(Id::new("status_in"), status.is_some(), theme::mt(0.4));
        ui.allocate_new_ui(UiBuilder::new().max_rect(center).layout(Layout::centered_and_justified(Direction::LeftToRight)), |ui| match status {
            Some(Ok(p)) => {
                let full = p.display().to_string();
                let max_chars = ((center.width() / 8.0) as usize).saturating_sub(12).max(12);
                let text = RichText::new(format!("Saved to {}", truncate_middle(&full, max_chars))).size(13.0).color(theme::MUTED_FG.gamma_multiply(a));
                let r = ui.label(text);
                theme::check_icon(ui.painter(), pos2(r.rect.left() - 14.0, r.rect.center().y), 9.0, theme::CYAN.gamma_multiply(a));
                r.on_hover_text(full);
            }
            Some(Err(e)) => theme::error_text(ui, e),
            None => {
                let (msg, live, busy) = match export {
                    ExportState::Off => ("Drop a file to begin", false, false),
                    ExportState::Ready => ("Ready to export", true, false),
                    ExportState::Busy => ("Working…", false, true),
                };
                let r = ui.label(theme::muted(msg));
                theme::status_dot(ui, pos2(r.rect.left() - 14.0, r.rect.center().y), live, busy);
            }
        });
    }

    // Right (right-to-left, so Render is rightmost): Render is disabled until Milestone 4.
    ui.allocate_new_ui(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
        theme::button_w(ui, "Render", Kind::Primary, false, 140.0);
        let r = theme::button(ui, "Export", Kind::Secondary, export == ExportState::Ready);
        if r.clicked() { *click_export = true; }
        if theme::button_w(ui, "Save", Kind::Secondary, can_save, 0.0).clicked() { *save = true; }
        if let Some(secs) = duration {
            let field = DragValue::new(secs).range(1..=30).suffix(" s");
            ui.add_enabled(export == ExportState::Ready, field).on_hover_text("Animation duration in seconds");
        }
    });
}

/// "C:\Users\me\Downl…\clips" style truncation, keeping the start and the end.
fn truncate_middle(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max { return s.to_owned(); }
    let keep = max.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}
