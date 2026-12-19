# Asciify

A fast desktop app, written in Rust, that turns images, videos, text and scripts into ASCII art, with a live preview and export to PNG or video.

Built with [egui/eframe](https://github.com/emilk/egui).

## Features

- **Drag and drop** images, videos, text files or `.rhai` scripts into the window, or browse for them.
- **Live preview** that updates as you change settings.
- **Charsets**: Classic, Blocks, Minimal.
- **Color styles**: Green, White, Grey, or full Color.
- **Image adjustments** and an invert toggle.
- **Output resolution**: 720p, 1080p, 1440p.
- **FPS presets**: Low, Med, High, Extreme, or Custom.
- **Export** to PNG (stills) or video (needs FFmpeg, see below).
- **Scripted animations** with [Rhai](https://rhai.rs): write a small script and render it as ASCII video. See `examples/plasma.rhai` and `examples/checker.rhai`.
- **Library**: save your work, then rename, delete, download, and export or import the whole library.
- Remembers your settings and window size between runs.

## Requirements

- [Rust](https://rustup.rs) (stable toolchain)
- [FFmpeg](https://ffmpeg.org/download.html) on your `PATH`, only for video input and export

## Build and run

```bash
git clone https://github.com/vinayak0077/Asciify.git
cd Asciify
cargo run --release
```

The compiled binary ends up in `target/release/`.

## Usage

1. Launch the app and drop a file onto the window.
2. Tune the charset, color style, resolution and adjustments in the settings panel.
3. Click export in the bottom bar, or save the result to your library.

### Rhai scripts

Scripts in `examples/` show how to generate animated ASCII frames without a source file. Drop one into the app, pick a duration, and export.

## Project layout

```
src/
  main.rs       entry point
  app.rs        app state and main update loop
  convert.rs    image -> ASCII grid
  render.rs     grid -> pixels (font rendering)
  export.rs     PNG and video export
  video.rs      video frame loading
  script.rs     Rhai scripting
  library.rs    saved-items library
  settings.rs   persisted settings
  worker.rs     background worker thread
  theme.rs      UI theme
  ui/           panels: preview, settings, library, drop zone, bottom bar
examples/       sample Rhai scripts
```

## Dependencies

`eframe`, `rfd`, `serde`, `serde_json`, `dirs`, `image`, `fontdue`, `rhai`.

## License

Add a license of your choice (for example MIT) as a `LICENSE` file.
