//! Persistent settings: %APPDATA%\AsciiWallpaperMaker\settings.json
//! Loading is defensive: a missing or corrupt file silently yields defaults.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MIN_WIN_W: f32 = 900.0;
pub const MIN_WIN_H: f32 = 600.0;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum FpsPreset { Low, #[default] Med, High, Extreme, Custom }

impl FpsPreset {
    /// Preset fps, or None for Custom (use `Settings::fps`).
    pub fn value(self) -> Option<u32> {
        match self { Self::Low => Some(6), Self::Med => Some(12), Self::High => Some(24), Self::Extreme => Some(30), Self::Custom => None }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Resolution { P720, #[default] P1080, P1440 }

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum ColorStyle { #[default] Green, White, Grey, Color }

impl ColorStyle {
    pub const ALL: [ColorStyle; 4] = [ColorStyle::Green, ColorStyle::White, ColorStyle::Grey, ColorStyle::Color];
    pub fn label(self) -> &'static str {
        match self { Self::Green => "Green", Self::White => "White", Self::Grey => "Grey", Self::Color => "Color" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Charset { #[default] Classic, Blocks, Minimal }

impl Charset {
    pub const ALL: [Charset; 3] = [Charset::Classic, Charset::Blocks, Charset::Minimal];
    pub fn name(self) -> &'static str {
        match self { Self::Classic => "Classic", Self::Blocks => "Blocks", Self::Minimal => "Minimal" }
    }
    /// The ramp exactly as specified (Classic is dense->sparse, the others sparse->dense;
    /// convert.rs normalizes the order).
    pub fn ramp(self) -> &'static str {
        match self { Self::Classic => "@%#*+=-:. ", Self::Blocks => " ░▒▓█", Self::Minimal => ".:-=+*#" }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct WindowState { pub w: f32, pub h: f32, pub x: Option<f32>, pub y: Option<f32> }

impl Default for WindowState {
    fn default() -> Self { Self { w: 1100.0, h: 720.0, x: None, y: None } }
}

/// Picture adjustments for images and video (applied in convert.rs).
/// All values are fractions: 0.0 = unchanged for brightness/contrast/saturation.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Adjust {
    /// -1.0..1.0. Gain on every channel, so black stays black.
    pub brightness: f32,
    /// -1.0..1.0, pivoting around mid-grey.
    pub contrast: f32,
    /// -1.0..1.0 (-1 = grayscale, +1 = double saturation).
    pub saturation: f32,
    /// 0.0..1.0. Pulls dim colors toward full strength and lifts dark tones.
    pub boost: f32,
}

impl Default for Adjust {
    fn default() -> Self { Self { brightness: 0.0, contrast: 0.0, saturation: 0.0, boost: 0.7 } }
}

impl Adjust {
    fn sanitize(&mut self) {
        let fix = |v: &mut f32, lo: f32, hi: f32, d: f32| {
            if !v.is_finite() { *v = d; }
            *v = v.clamp(lo, hi);
        };
        fix(&mut self.brightness, -1.0, 1.0, 0.0);
        fix(&mut self.contrast, -1.0, 1.0, 0.0);
        fix(&mut self.saturation, -1.0, 1.0, 0.0);
        fix(&mut self.boost, 0.0, 1.0, 0.7);
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)] // missing fields (older files) fall back to defaults
pub struct Settings {
    pub fps_preset: FpsPreset,
    pub fps_manual: u32,
    pub style: ColorStyle,
    pub resolution: Resolution,
    pub boomerang: bool,
    pub width: u32,
    pub charset: Charset,
    pub invert: bool,
    pub duration: f32,
    pub text_px: f32,
    pub text_wrap: u32,
    /// Picture adjustments (images and video).
    pub adjust: Adjust,
    /// None = the user's Downloads folder.
    pub output_folder: Option<PathBuf>,
    pub window: WindowState,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps_preset: FpsPreset::Med, fps_manual: 12, style: ColorStyle::Green,
            resolution: Resolution::P1080, boomerang: false, width: 120,
            charset: Charset::Classic, invert: false, duration: 3.0,
            text_px: 64.0, text_wrap: 1200,
            adjust: Adjust::default(),
            output_folder: None, window: WindowState::default(),
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("AsciiWallpaperMaker").join("settings.json"))
    }

    pub fn load() -> Self {
        let parsed = Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok());
        let mut s = parsed.unwrap_or_default();
        s.sanitize();
        s
    }

    /// Clamp everything a hand-edited or damaged file could break.
    pub fn sanitize(&mut self) {
        self.width = self.width.clamp(40, 240);
        self.fps_manual = self.fps_manual.clamp(1, 60);
        if !self.duration.is_finite() { self.duration = 3.0; }
        self.duration = self.duration.clamp(1.0, 30.0);
        if !self.text_px.is_finite() { self.text_px = 64.0; }
        self.text_px = self.text_px.clamp(16.0, 200.0);
        self.text_wrap = self.text_wrap.clamp(400, 3000);
        self.adjust.sanitize();
        let w = &mut self.window;
        if !w.w.is_finite() { w.w = 1100.0; }
        if !w.h.is_finite() { w.h = 720.0; }
        w.w = w.w.clamp(MIN_WIN_W, 8000.0);
        w.h = w.h.clamp(MIN_WIN_H, 8000.0);
        if matches!(w.x, Some(v) if !v.is_finite()) { w.x = None; }
        if matches!(w.y, Some(v) if !v.is_finite()) { w.y = None; }
    }

    /// Effective fps for the current preset.
    #[allow(dead_code)] // used from Milestone 4
    pub fn fps(&self) -> u32 { self.fps_preset.value().unwrap_or(self.fps_manual) }

    /// Atomic-ish save: write a temp file, then rename over the real one.
    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            if std::fs::create_dir_all(dir).is_err() { return; }
        }
        let Ok(json) = serde_json::to_string_pretty(self) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}
