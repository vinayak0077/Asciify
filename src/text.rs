//! Plain text -> white-on-black image, word wrapped.

use crate::render::font;
use image::{Rgb, RgbImage};

/// Greedy word wrap to `cols` characters per line. Keeps indentation and repeated
/// spaces (ASCII art); words longer than a line are split.
fn wrap(text: &str, cols: usize) -> Vec<String> {
    let mut out = Vec::new();
    // CRLF and lone CR become LF; control and zero-width chars (ZWJ, variation selectors) are dropped.
    for line in text.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let mut rest: Vec<char> = line.replace('\t', "    ").chars().filter(|&c| !c.is_control() && !is_zero_width(c)).collect();
        while rest.len() > cols {
            let space = rest[..=cols].iter().rposition(|&c| c == ' ');
            let cut = space.unwrap_or(cols);
            let head: String = rest[..cut].iter().collect();
            if !head.trim().is_empty() {
                out.push(head.trim_end().to_string());
            }
            rest.drain(..cut);
            if space.is_some() {
                let spaces = rest.iter().take_while(|&&c| c == ' ').count();
                rest.drain(..spaces);
            }
        }
        out.push(rest.into_iter().collect());
    }
    out
}

fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{fe00}'..='\u{fe0f}')
}

/// Image is as wide as the longest wrapped line (never more than `max_width`).
pub fn text_to_image(text: &str, px: f32, max_width: u32) -> RgbImage {
    // Nothing visible: whitespace, control chars and zero-width chars only.
    if text.chars().all(|ch| ch.is_whitespace() || ch.is_control() || is_zero_width(ch)) {
        return RgbImage::new(1, 1);
    }
    let font = font();
    // Monospace font: every character has the same advance.
    let advance = font.metrics('M', px).advance_width;
    let lm = font.horizontal_line_metrics(px).expect("font has line metrics");
    let line_h = lm.new_line_size.ceil().max(1.0);

    let mut lines = wrap(text, ((max_width as f32 / advance) as usize).max(1));
    lines.truncate(((8000.0 / line_h) as usize).max(1)); // rows past the height cap are never drawn
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let width = ((longest as f32 * advance).ceil() as u32).clamp(1, max_width.max(1));
    let height = ((lines.len() as f32 * line_h) as u32).min(8000);
    let mut img = RgbImage::new(width, height.max(1));

    for (row, line) in lines.iter().enumerate() {
        let baseline = (row as f32 * line_h + lm.ascent).round() as i32;
        for (col, ch) in line.chars().enumerate() {
            if font.lookup_glyph_index(ch) == 0 { continue; } // missing glyph (emoji etc.): skip, keep the column
            let (m, coverage) = font.rasterize(ch, px);
            let x0 = (col as f32 * advance).round() as i32 + m.xmin;
            let y0 = baseline - m.ymin - m.height as i32;
            for (i, &a) in coverage.iter().enumerate() {
                let x = x0 + (i % m.width) as i32;
                let y = y0 + (i / m.width) as i32;
                if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
                    continue;
                }
                let dst = img.get_pixel_mut(x as u32, y as u32);
                let v = a.max(dst[0]);
                *dst = Rgb([v, v, v]);
            }
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_1x1() {
        assert_eq!(text_to_image("", 16.0, 200).dimensions(), (1, 1));
    }

    #[test]
    fn wraps_at_max_width() {
        assert_eq!(wrap("hello big world", 9), ["hello big", "world"]);
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
        let long = "word ".repeat(20);
        let img = text_to_image(&long, 16.0, 100);
        assert!(img.width() <= 100);
        assert!(img.height() > text_to_image("word", 16.0, 100).height());
    }

    #[test]
    fn tabs_become_four_spaces() {
        assert_eq!(wrap("a\tb", 20), ["a    b"]);
        assert_eq!(wrap("\tx", 20), ["    x"]);
        assert!(text_to_image("\tx", 16.0, 400).width() > text_to_image("x", 16.0, 400).width());
    }

    #[test]
    fn crlf_matches_lf() {
        assert_eq!(wrap("a\r\nb\r\n\r\nc", 20), ["a", "b", "", "c"]);
        assert_eq!(wrap("a\rb", 20), ["a", "b"]);
        let (crlf, lf) = (text_to_image("ab\r\ncd\r\n", 16.0, 200), text_to_image("ab\ncd\n", 16.0, 200));
        assert_eq!(crlf.dimensions(), lf.dimensions());
        assert_eq!(crlf.as_raw(), lf.as_raw());
    }

    #[test]
    fn emoji_and_long_lines_do_not_panic() {
        assert_eq!(text_to_image("a\u{1F600}b", 16.0, 200).dimensions(), text_to_image("a b", 16.0, 200).dimensions());
        assert_eq!(text_to_image("\u{feff}\n  \n", 16.0, 200).dimensions(), (1, 1));
        let img = text_to_image(&"x".repeat(100_000), 16.0, 200);
        assert!(img.width() <= 200 && img.height() <= 8000);
    }

    #[test]
    fn height_grows_with_lines() {
        let h = |t| text_to_image(t, 16.0, 200).height();
        assert!(h("a") < h("a\nb"));
        assert!(h("a\nb") < h("a\nb\nc"));
    }
}
