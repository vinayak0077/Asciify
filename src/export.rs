//! Pure export helpers (no UI, no threads).

use crate::convert::{image_to_grid_adj, AsciiGrid};
use crate::render::Renderer;
use crate::settings::{Resolution, Settings};
use crate::video;
use image::{ImageFormat, RgbImage};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// Output frame size: the preset sets the height, width follows the source aspect
/// ratio. Both are rounded up to even numbers.
pub fn output_size(res: Resolution, src_w: u32, src_h: u32) -> (u32, u32) {
    let h = match res {
        Resolution::P720 => 720u64,
        Resolution::P1080 => 1080,
        Resolution::P1440 => 1440,
    };
    let (sw, sh) = (src_w.max(1) as u64, src_h.max(1) as u64);
    let w = (h * sw).div_ceil(sh);
    let even = |v: u64| ((v + 1) & !1) as u32;
    (even(w), even(h))
}

/// Convert `src` to ASCII with the settings' width/charset/invert, draw it, save as PNG.
pub fn render_image_png(src: &RgbImage, s: &Settings, path: &Path) -> Result<(), String> {
    let grid = image_to_grid_adj(src, s.width, s.charset, s.invert, &s.adjust);
    render_grid_png(&grid, s, src.width(), src.height(), path)
}

/// Draw a ready grid at the chosen resolution (aspect from `src_w:src_h`) and save as PNG.
pub fn render_grid_png(grid: &AsciiGrid, s: &Settings, src_w: u32, src_h: u32, path: &Path) -> Result<(), String> {
    let (w, h) = output_size(s.resolution, src_w, src_h);
    let img = Renderer::new().render(grid, s.style, w, h);
    img.save_with_format(path, ImageFormat::Png).map_err(|e| e.to_string())
}

/// ffmpeg args for encoding raw rgb24 frames from stdin, with the audio of `audio` if it has any.
fn encode_args(w: u32, h: u32, fps: u32, audio: Option<&Path>, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-"]
        .map(String::from).into();
    if let Some(src) = audio {
        a.extend(["-i".into(), src.to_string_lossy().into_owned()]);
        a.extend(["-map", "0:v", "-map", "1:a?"].map(String::from));
    }
    a.extend(["-c:v", "libx264", "-pix_fmt", "yuv420p"].map(String::from));
    if audio.is_some() {
        a.extend(["-c:a", "aac", "-af", "apad", "-shortest"].map(String::from));
    }
    a.extend(["-y".into(), out.to_string_lossy().into_owned()]);
    a
}

/// Decode `src`, render every frame as ASCII, encode to `out` with its audio.
pub fn export_video(src: &Path, out: &Path, s: &Settings, cancel: &AtomicBool, progress: impl FnMut(u32, u32)) -> Result<(), String> {
    let ffmpeg = video::locate().ok_or("ffmpeg not found. Put ffmpeg.exe in the assets folder next to the app.")?;
    let fps = s.fps();
    // shortcut: decode buffers all frames in RAM, stream them if long exports matter
    let frames = video::decode(&ffmpeg, src, s.width as usize, fps, 1e6, cancel, |_| {})
        .map_err(|e| if e.kind() == ErrorKind::Interrupted { "cancelled".to_string() } else { e.to_string() })?;
    let (w, h) = output_size(s.resolution, frames[0].cols as u32, frames[0].rows as u32); // decode never returns empty
    let total = frames.len() as u32;
    let mut frames = frames.into_iter();
    encode(&ffmpeg, Some(src), out, s, (w, h), total, cancel, progress, |_| {
        let f = frames.next().expect("called once per frame");
        let img = RgbImage::from_raw(f.cols as u32, f.rows as u32, f.rgb).expect("decode returns cols * rows * 3 bytes");
        Ok(image_to_grid_adj(&img, s.width, s.charset, s.invert, &s.adjust))
    })
}

/// Encode `secs` seconds of generated grids (t = i / fps) to `out`, without audio.
pub fn export_script(out: &Path, s: &Settings, secs: u32, cancel: &AtomicBool, progress: impl FnMut(u32, u32), mut grid_at: impl FnMut(f64) -> Result<AsciiGrid, String>) -> Result<(), String> {
    let ffmpeg = video::locate().ok_or("ffmpeg not found. Put ffmpeg.exe in the assets folder next to the app.")?;
    grid_at(0.0)?; // a broken script fails here, before an existing `out` is touched
    let fps = s.fps();
    let size = output_size(s.resolution, 16, 9);
    encode(&ffmpeg, None, out, s, size, secs.clamp(1, 30) * fps, cancel, progress, |i| grid_at(i as f64 / fps as f64))
}

/// Pipe `total` rendered grids into ffmpeg. Removes `out` on failure or cancel.
#[allow(clippy::too_many_arguments)]
fn encode(ffmpeg: &Path, audio: Option<&Path>, out: &Path, s: &Settings, (w, h): (u32, u32), total: u32, cancel: &AtomicBool,
    mut progress: impl FnMut(u32, u32), mut grid: impl FnMut(u32) -> Result<AsciiGrid, String>) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(encode_args(w, h, s.fps(), audio, out)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || { // drained on the side so a full pipe can't hang ffmpeg
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        let s = String::from_utf8_lossy(&b);
        let lines: Vec<&str> = s.lines().collect();
        lines[lines.len().saturating_sub(5)..].join("\n")
    });

    let mut renderer = Renderer::new();
    let mut result: Result<(), String> = Ok(());
    let mut bad_frame = None;
    for i in 0..total {
        if cancel.load(Ordering::Relaxed) { result = Err("cancelled".into()); break; }
        let g = match grid(i) { Ok(g) => g, Err(e) => { bad_frame = Some(e); break; } };
        if let Err(e) = stdin.write_all(renderer.render(&g, s.style, w, h).as_raw()) { result = Err(e.to_string()); break; }
        progress(i + 1, total);
    }
    drop(stdin); // EOF lets ffmpeg finalize the file
    if result.is_err() || bad_frame.is_some() { let _ = child.kill(); }
    let status = child.wait().map_err(|e| e.to_string())?;
    let stderr = errors.join().unwrap_or_default();

    let failure = match result {
        _ if bad_frame.is_some() => bad_frame,
        Err(e) if e == "cancelled" => Some(e),
        Err(e) => Some(format!("{e}. ffmpeg {status}: {stderr}")),
        Ok(()) if !status.success() => Some(format!("ffmpeg {status}: {stderr}")),
        Ok(()) => None,
    };
    match failure {
        Some(e) => { let _ = std::fs::remove_file(out); Err(e) }
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_16_9() {
        assert_eq!(output_size(Resolution::P1080, 1920, 1080), (1920, 1080));
        assert_eq!(output_size(Resolution::P720, 1920, 1080), (1280, 720));
    }

    #[test]
    fn size_portrait() {
        // 1080 * 1080 / 1920 = 607.5 -> 608
        assert_eq!(output_size(Resolution::P1080, 1080, 1920), (608, 1080));
    }

    #[test]
    fn size_odd_source() {
        // 720 * 1001 / 777 = 927.5.. -> 928
        assert_eq!(output_size(Resolution::P720, 1001, 777), (928, 720));
    }

    #[test]
    fn encode_args_pipe_raw_rgb_to_h264() {
        let a = encode_args(1280, 720, 12, Some(Path::new("in.mp4")), Path::new("o.mp4")).join(" ");
        assert_eq!(a, "-v error -f rawvideo -pix_fmt rgb24 -s 1280x720 -r 12 -i - -i in.mp4 -map 0:v -map 1:a? -c:v libx264 -pix_fmt yuv420p -c:a aac -af apad -shortest -y o.mp4");
    }

    #[test]
    fn encode_args_without_audio() {
        let a = encode_args(1280, 720, 12, None, Path::new("o.mp4")).join(" ");
        assert_eq!(a, "-v error -f rawvideo -pix_fmt rgb24 -s 1280x720 -r 12 -i - -c:v libx264 -pix_fmt yuv420p -y o.mp4");
    }
}
