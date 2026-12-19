//! Pixels -> ASCII grid. Each cell keeps its character AND a display color
//! (used by the "Color" style). Picture adjustments (brightness, contrast,
//! saturation, color boost) are applied here, per cell.

use crate::settings::{Adjust, Charset};
use image::{imageops::FilterType, RgbImage};

#[derive(Clone, Copy)]
pub struct Cell {
    pub ch: char,
    /// Display color. None for sources without color (.txt, generators): the
    /// Color style then falls back to a hue gradient by position.
    pub rgb: Option<[u8; 3]>,
}

pub struct AsciiGrid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>, // row-major
}

/// Ramp ordered sparse -> dense, so a bright pixel gets a dense character
/// (all styles draw light glyphs on a black background).
fn dense_ramp(c: Charset) -> Vec<char> {
    let mut r: Vec<char> = c.ramp().chars().collect();
    if c == Charset::Classic { r.reverse(); } // spec lists Classic dense->sparse
    r
}

/// Rows from the aspect ratio with the 0.5 correction (characters are ~2x taller than wide).
pub fn rows_for(cols: u32, src_w: u32, src_h: u32) -> u32 {
    ((cols as f32 * src_h as f32 / src_w as f32) * 0.5).round().max(1.0) as u32
}

/// Rec. 709 luminance of a 0..1 color.
fn luma(c: [f32; 3]) -> f32 { 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] }

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Brightness (gain), contrast (around mid-grey) and saturation on a 0..1 color.
/// With all three at 0 the color is returned unchanged.
fn adjust_pixel(c: [f32; 3], a: &Adjust) -> [f32; 3] {
    let gain = (a.brightness * 1.5).exp2(); // -1..1 -> x0.35 .. x2.83
    let k = (a.contrast * 1.5).exp2();
    let c = c.map(|v| ((v * gain - 0.5) * k + 0.5).clamp(0.0, 1.0));
    let gray = luma(c);
    let sat = 1.0 + a.saturation; // 0 = grayscale, 2 = double
    c.map(|v| (gray + (v - gray) * sat).clamp(0.0, 1.0))
}

/// Pull a dim color toward full strength while keeping its hue. Near-black
/// pixels are left alone so the background stays black.
fn boost_color(c: [f32; 3], boost: f32) -> [f32; 3] {
    let m = c[0].max(c[1]).max(c[2]);
    if boost <= 0.0 || m <= 0.0 { return c; }
    let w = smoothstep(0.02, 0.25, m) * boost;
    let s = (m + (1.0 - m) * w) / m;
    c.map(|v| (v * s).min(1.0))
}

/// Same as `image_to_grid_adj` with the default adjustments.
pub fn image_to_grid(src: &RgbImage, cols: u32, charset: Charset, invert: bool) -> AsciiGrid {
    image_to_grid_adj(src, cols, charset, invert, &Adjust::default())
}

pub fn image_to_grid_adj(src: &RgbImage, cols: u32, charset: Charset, invert: bool, adj: &Adjust) -> AsciiGrid {
    let rows = rows_for(cols, src.width(), src.height());
    // Triangle filter averages the source pixels that fall in each cell (good for big -> small).
    let small = image::imageops::resize(src, cols, rows, FilterType::Triangle);
    let ramp = dense_ramp(charset);
    let last = (ramp.len() - 1) as f32;

    let cells = small
        .pixels()
        .map(|p| {
            let c = adjust_pixel(p.0.map(|v| v as f32 / 255.0), adj);
            // Character from luminance; the boost also lifts dark tones so dark but
            // colored areas get denser glyphs instead of faint dots.
            let mut v = luma(c).powf(1.0 - 0.5 * adj.boost);
            if invert { v = 1.0 - v; }
            let idx = (v.clamp(0.0, 1.0) * last).round() as usize;
            let rgb = boost_color(c, adj.boost).map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8);
            Cell { ch: ramp[idx], rgb: Some(rgb) }
        })
        .collect();
    AsciiGrid { cols: cols as usize, rows: rows as usize, cells }
}
