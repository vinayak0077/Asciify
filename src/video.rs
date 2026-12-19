//! ffmpeg locate/extract + video decode to a character-grid-sized frame list. std only.
use std::io::{self, BufRead, BufReader, Error, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Frame {
    pub cols: usize,
    pub rows: usize,
    pub rgb: Vec<u8>, // cols * rows * 3
}

/// Dev lookup: ./assets/ffmpeg.exe, then assets/ beside the app.
pub fn locate() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()));
    [Some(PathBuf::from(".")), beside]
        .into_iter()
        .flatten()
        .map(|d| d.join("assets").join("ffmpeg.exe"))
        .find(|p| p.is_file())
}

/// For the slim build: extract(include_bytes!("assets/ffmpeg.exe"), &dir).
/// Rewrites only if the bytes differ, which is stricter than comparing hashes.
#[allow(dead_code)] // used by the slim build
pub fn extract(bytes: &[u8], dir: &Path) -> io::Result<PathBuf> {
    let path = dir.join("ffmpeg.exe");
    if std::fs::read(&path).map_or(true, |old| old != bytes) {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("ffmpeg.tmp"); // a crash mid-write must not leave a broken exe
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(path)
}

/// Decodes the first `secs` seconds at `fps`. Call from the worker thread.
/// `on_frame` receives the count so far, for progress messages.
pub fn decode(
    ffmpeg: &Path,
    input: &Path,
    cols: usize,
    fps: u32,
    secs: f32,
    cancel: &AtomicBool,
    mut on_frame: impl FnMut(usize),
) -> io::Result<Vec<Frame>> {
    // Keep the display aspect ratio; convert::image_to_grid applies the tall-character halving.
    let filter = format!("fps={fps},scale=w={cols}:h='max(1,round({cols}/dar))'");
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-t", &secs.to_string(), "-i"])
        .arg(input)
        // PPM is raw rgb24 with a size header, so no separate probe (and rotation just works).
        .args(["-vf", &filter, "-an", "-pix_fmt", "rgb24", "-c:v", "ppm", "-f", "image2pipe", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;

    // Drain stderr on the side so a chatty ffmpeg cannot fill the pipe and hang.
    let mut err = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        String::from_utf8_lossy(&s).trim().to_owned()
    });

    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut frames = Vec::new();
    let result = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(Error::new(io::ErrorKind::Interrupted, "Cancelled"));
        }
        match read_ppm(&mut out) {
            Ok(Some(f)) => {
                frames.push(f);
                on_frame(frames.len());
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let message = errors.join().unwrap_or_default();
    result?;
    if !status.success() || frames.is_empty() {
        return Err(Error::other(format!("Could not read this video. {message}")));
    }
    Ok(frames)
}

/// Reads one "P6\nW H\n255\n<pixels>" image; None at a clean end of stream.
fn read_ppm(r: &mut impl BufRead) -> io::Result<Option<Frame>> {
    if r.fill_buf()?.is_empty() {
        return Ok(None);
    }
    let mut header = String::new();
    for _ in 0..3 {
        r.read_line(&mut header)?;
    }
    let mut n = header.split_whitespace().skip(1).map_while(|s| s.parse::<usize>().ok());
    let (Some(cols), Some(rows)) = (n.next(), n.next()) else {
        return Err(Error::other("Bad frame header from ffmpeg"));
    };
    let mut rgb = vec![0; cols * rows * 3];
    r.read_exact(&mut rgb)?;
    Ok(Some(Frame { cols, rows, rgb }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_scales_cancels_and_rejects_garbage() {
        let ff = Path::new(if cfg!(windows) { "assets/ffmpeg.exe" } else { "ffmpeg" });
        let clip = std::env::temp_dir().join("ascii_test.gif");
        let ok = Command::new(ff)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:d=5"])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(ok.success());

        let go = AtomicBool::new(false);
        let f = decode(ff, &clip, 120, 8, 3.0, &go, |_| {}).unwrap();
        assert_eq!((f.len(), f[0].cols, f[0].rows), (24, 120, 68));

        let stop = AtomicBool::new(true);
        assert!(decode(ff, &clip, 120, 8, 3.0, &stop, |_| {}).is_err());
        assert!(decode(ff, Path::new("nope.mp4"), 120, 8, 3.0, &go, |_| {}).is_err());
    }
}
