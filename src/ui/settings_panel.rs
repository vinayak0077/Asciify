//! Right-hand settings card. Controls here bind directly to `Settings`, which persists them.
//! (The Generator section for .rhai arrives in Milestone 6.)
//! Sections are numbered like a terminal menu (01, 02, ...); the numbers follow whatever is visible.

use crate::app::FileKind;
use crate::settings::{Adjust, Charset, FpsPreset, Resolution, Settings};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Ui};

pub fn show(ui: &mut Ui, s: &mut Settings, kind: Option<FileKind>) {
    theme::brand(ui);
    ui.add_space(theme::GAP / 2.0);
    ui.separator();

    let mut n = 0;
    let mut next = || { n += 1; format!("{n:02}") };

    // ---- Frame rate ----
    theme::section(ui, &next(), "Frame rate");
    let fps_opts = [
        (FpsPreset::Low, "Low", Some("6".to_string())),
        (FpsPreset::Med, "Med", Some("12".to_string())),
        (FpsPreset::High, "High", Some("24".to_string())),
        (FpsPreset::Extreme, "Extreme", Some("30".to_string())),
        (FpsPreset::Custom, "Custom", Some("1-60".to_string())),
    ];
    theme::segmented(ui, &fps_opts, &mut s.fps_preset);
    if s.fps_preset == FpsPreset::Custom {
        row(ui, "Frames per second", |ui| {
            let r = ui.add(egui::DragValue::new(&mut s.fps_manual).range(1..=60).suffix(" fps"));
            theme::focus_ring(ui, &r);
        });
    }
    ui.separator();

    // ---- Resolution ----
    theme::section(ui, &next(), "Resolution");
    let res_opts = [
        (Resolution::P720, "720p", None),
        (Resolution::P1080, "1080p", None),
        (Resolution::P1440, "1440p", None),
    ];
    theme::segmented(ui, &res_opts, &mut s.resolution);
    ui.separator();

    // ---- ASCII (images and video only) ----
    if !matches!(kind, Some(FileKind::Text) | Some(FileKind::Rhai)) {
        theme::section(ui, &next(), "ASCII");
        row(ui, "Width", |ui| { ui.label(RichText::new(format!("{} cols", s.width)).monospace().color(theme::MUTED_FG)); });
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 16.0).max(120.0);
            let r = ui.add(egui::Slider::new(&mut s.width, 40..=240).show_value(false));
            theme::focus_ring(ui, &r);
        });
        ui.label(RichText::new("Charset").color(theme::FG));
        let current = format!("{}  {}", s.charset.name(), s.charset.ramp().trim());
        egui::ComboBox::from_id_salt("charset")
            .width(ui.available_width())
            .selected_text(RichText::new(current).monospace())
            .show_ui(ui, |ui| {
                for c in Charset::ALL {
                    let text = RichText::new(format!("{}  {}", c.name(), c.ramp().trim())).monospace();
                    ui.selectable_value(&mut s.charset, c, text);
                }
            });
        theme::toggle(ui, "Invert", &mut s.invert);
        ui.separator();

        // ---- Adjust (images and video only) ----
        theme::section(ui, &next(), "Adjust");
        pct_slider(ui, "Brightness", &mut s.adjust.brightness, -1.0, 1.0, true);
        pct_slider(ui, "Contrast", &mut s.adjust.contrast, -1.0, 1.0, true);
        pct_slider(ui, "Saturation", &mut s.adjust.saturation, -1.0, 1.0, true);
        pct_slider(ui, "Color boost", &mut s.adjust.boost, 0.0, 1.0, false);
        ui.label(theme::muted("Color boost keeps dim colors vivid on black."));
        let changed = s.adjust != Adjust::default();
        if theme::button_w(ui, "Reset adjustments", theme::Kind::Secondary, changed, 170.0).clicked() {
            s.adjust = Adjust::default();
        }
        ui.separator();
    }

    // ---- Text (text files only) ----
    if matches!(kind, Some(FileKind::Text)) {
        theme::section(ui, &next(), "Text");
        row(ui, "Size", |ui| {
            let r = ui.add(egui::Slider::new(&mut s.text_px, 16.0..=200.0).step_by(1.0).suffix(" px"));
            theme::focus_ring(ui, &r);
        });
        row(ui, "Wrap width", |ui| {
            let r = ui.add(egui::Slider::new(&mut s.text_wrap, 400..=3000).suffix(" px"));
            theme::focus_ring(ui, &r);
        });
        ui.separator();
    }

    // ---- Loop ----
    theme::section(ui, &next(), "Loop");
    row(ui, "Duration", |ui| {
        let r = ui.add(egui::DragValue::new(&mut s.duration).range(1.0..=30.0).speed(0.1).fixed_decimals(1).suffix(" s"));
        theme::focus_ring(ui, &r);
    });
    theme::toggle(ui, "Boomerang", &mut s.boomerang);
    ui.label(theme::muted("Plays forward then backward for a seamless loop"));
    ui.separator();

    // ---- Interface (not saved with the wallpaper settings) ----
    theme::section(ui, &next(), "Interface");
    let mut calm = theme::reduced_motion();
    if theme::toggle(ui, "Reduce motion", &mut calm).changed() { theme::set_reduced_motion(calm); }
    ui.label(theme::muted("Stops ambient animation. Resets when the app restarts."));
}

/// "Label ........ control" row. The closure's return value is ignored (kept generic for labels).
fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(theme::FG));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| { add(ui); });
    });
}

/// Slider shown as a percentage (-100..100, or 0..100 when `signed` is false).
fn pct_slider(ui: &mut Ui, label: &str, v: &mut f32, lo: f32, hi: f32, signed: bool) {
    row(ui, label, |ui| {
        let r = ui.add(
            egui::Slider::new(v, lo..=hi)
                .custom_formatter(move |x, _| if signed { format!("{:+.0}", x * 100.0) } else { format!("{:.0}", x * 100.0) })
                .custom_parser(|t| t.trim().parse::<f64>().ok().map(|p| p / 100.0)),
        );
        theme::focus_ring(ui, &r);
    });
}
