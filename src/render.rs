//! ASCII grid -> pixel buffer. Each glyph is rasterized ONCE (fontdue) into a cache,
//! then blitted per cell. Color styles live in `fg_color` so adding one is a one-line change.

use crate::convert::{AsciiGrid, Cell};
use crate::settings::ColorStyle;
use fontdue::{Font, FontSettings};
use image::RgbImage;
use std::collections::HashMap;
use std::sync::OnceLock;

const BG: [u8; 3] = [0, 0, 0];

pub(crate) fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(&include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")[..], FontSettings::default())
            .expect("embedded font is valid")
    })
}

// ---- Color styles -------------------------------------------------------------------------
// To add a style: add a ColorStyle variant (+ label) in settings.rs and an arm here.
fn fg_color(style: ColorStyle, cell: &Cell, cx: usize, cy: usize, cols: usize, rows: usize) -> [u8; 3] {
    match style {
        ColorStyle::Green => [0x22, 0xC5, 0x5E],
        ColorStyle::White => [0xFF, 0xFF, 0xFF],
        ColorStyle::Grey => [0x9C, 0xA3, 0xAF],
        ColorStyle::Color => cell.rgb.unwrap_or_else(|| {
            // No source color: smooth hue gradient by cell position.
            let h = cx as f32 / cols as f32 * 0.75 + cy as f32 / rows as f32 * 0.25;
            hsv(h, 0.75, 1.0)
        }),
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as i32 { 0 => (v, t, p), 1 => (q, v, p), 2 => (p, v, t), 3 => (p, q, v), 4 => (t, p, v), _ => (v, p, q) };
    [(r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8]
}

// ---- Glyph cache --------------------------------------------------------------------------
struct Glyph { xmin: i32, ymin: i32, w: usize, h: usize, coverage: Vec<u8> }

/// Keeps rasterized glyphs between frames. Rebuilt only when the pixel size changes.
pub struct Renderer { px: f32, glyphs: HashMap<char, Glyph> }

impl Renderer {
    pub fn new() -> Self { Self { px: 0.0, glyphs: HashMap::new() } }

    /// Render `grid` into an `out_w` x `out_h` frame, centered, black letterbox.
    pub fn render(&mut self, grid: &AsciiGrid, style: ColorStyle, out_w: u32, out_h: u32) -> RgbImage {
        let (cols, rows) = (grid.cols as f32, grid.rows as f32);
        // Cells are 1:2 (w:h). Fit the whole grid inside the frame.
        let cell_w = (out_w as f32 / cols).min(out_h as f32 / (rows * 2.0));
        let cell_h = cell_w * 2.0;

        // Pick the font size whose advance width equals the cell width.
        let advance_per_px = font().metrics('M', 100.0).advance_width / 100.0;
        let px = cell_w / advance_per_px;
        if (px - self.px).abs() > 0.01 { self.glyphs.clear(); self.px = px; }

        let lm = font().horizontal_line_metrics(px).expect("font has line metrics");
        // Vertically center the glyph's line box inside the cell.
        let baseline_in_cell = (cell_h - (lm.ascent - lm.descent)) / 2.0 + lm.ascent;
        let off_x = ((out_w as f32 - cols * cell_w) / 2.0).round() as i32;
        let off_y = ((out_h as f32 - rows * cell_h) / 2.0).round() as i32;

        let mut img = RgbImage::from_pixel(out_w, out_h, image::Rgb(BG));
        for (i, cell) in grid.cells.iter().enumerate() {
            if cell.ch == ' ' { continue; }
            let (cx, cy) = (i % grid.cols, i / grid.cols);
            let g = self.glyphs.entry(cell.ch).or_insert_with(|| {
                let (m, coverage) = font().rasterize(cell.ch, px);
                Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width, h: m.height, coverage }
            });
            let fg = fg_color(style, cell, cx, cy, grid.cols, grid.rows);
            let x0 = off_x + (cx as f32 * cell_w).round() as i32 + g.xmin;
            let top = off_y as f32 + cy as f32 * cell_h + baseline_in_cell;
            let y0 = top.round() as i32 - g.ymin - g.h as i32; // fontdue ymin = distance below baseline

            for gy in 0..g.h {
                let y = y0 + gy as i32;
                if y < 0 || y >= out_h as i32 { continue; }
                for gx in 0..g.w {
                    let a = g.coverage[gy * g.w + gx] as i32;
                    let x = x0 + gx as i32;
                    if a == 0 || x < 0 || x >= out_w as i32 { continue; }
                    let dst = img.get_pixel_mut(x as u32, y as u32);
                    for k in 0..3 {
                        let d = dst[k] as i32;
                        dst[k] = (d + (fg[k] as i32 - d) * a / 255) as u8; // alpha-over
                    }
                }
            }
        }
        img
    }
}
