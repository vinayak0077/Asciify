# Asciify

A fast desktop app, written in Rust, that turns images, videos, text and scripts into ASCII art, with a live preview and export to PNG or video.

Built with [egui/eframe](https://github.com/emilk/egui).

**Try the web version: [vinayak.stream/tools/asciify](https://www.vinayak.stream/tools/asciify/)** — no install, files stay on your device.

## Features

- **Drag and drop** images, videos, text files or `.rhai` scripts into the window, or browse for them.
- **Live preview** that updates as you change settings.
- **Charsets**: Classic, Blocks, Minimal.
- **Color styles**: Green, White, Grey, or full Color.
- **Image adjustments** and an invert toggle.
- **Output resolution**: 720p, 1080p, 1440p.
- **FPS presets**: Low, Med, High, Extreme, or Custom.
- **Export** to PNG (stills) or video (needs FFmpeg, see [FFmpeg is not included](#ffmpeg-is-not-included-in-this-repository)).
- **Scripted animations** with [Rhai](https://rhai.rs): write a small script and render it as ASCII video. See `examples/plasma.rhai` and `examples/checker.rhai`.
- **Library**: save your work, then rename, delete, download, and export or import the whole library.
- Remembers your settings and window size between runs.

## Download

Most people should grab the ready-made Windows build:

1. Go to the [Releases page](https://github.com/vinayak0077/Asciify/releases).
2. Download `Asciify-windows-x64.zip` from the latest release.
3. Unzip it and run `Asciify.exe`.

FFmpeg is already included in the download, so video works out of the box.

## Building from source

### Requirements

- [Rust](https://rustup.rs) (stable toolchain)
- [FFmpeg](https://ffmpeg.org/download.html), only for video input and export

### FFmpeg is not included in this repository

`ffmpeg.exe` is over 200 MB, which is above GitHub's 100 MB file limit, so it is not stored in the repo. If you build from source you need to provide it yourself:

1. Download a Windows build of FFmpeg, for example from [BtbN's builds](https://github.com/BtbN/FFmpeg-Builds/releases) (pick `ffmpeg-master-latest-win64-gpl.zip`) or [gyan.dev](https://www.gyan.dev/ffmpeg/builds/).
2. Extract it and copy `bin/ffmpeg.exe` into the project's `assets/` folder, so the path is `assets/ffmpeg.exe`.
3. Alternatively, install FFmpeg and make sure `ffmpeg` is on your `PATH`.

Images and scripts work without FFmpeg. Only video input and video export need it.

### Build and run

```bash
git clone https://github.com/vinayak0077/Asciify.git
cd Asciify
# add assets/ffmpeg.exe as described above
cargo run --release
```

The compiled binary ends up in `target/release/`.

## Releases

Pushing a tag such as `v0.1.0` triggers a GitHub Actions workflow (`.github/workflows/release.yml`) that downloads FFmpeg, builds the app, and attaches the zip to a new release.

```bash
git tag v0.1.0
git push origin v0.1.0
```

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
