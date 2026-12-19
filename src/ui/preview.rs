//! Left card, loaded state: big preview, 4 style thumbnails, clear button.
//! `PreviewState` owns the worker connection and the GPU textures.
//! Videos also get a transport row: play/pause, scrub, time, loop.
//! Rhai scripts get play/pause and the elapsed time.

use crate::app::{FileKind, LoadedFile};
use crate::settings::{ColorStyle, Settings};
use crate::theme::{self, Kind};
use crate::worker::{Job, Msg, PreviewParams, Worker};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ColorImage, Context, Key, Layout, Modifiers, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Ui, UiBuilder, WidgetInfo, WidgetType,
};
use image::RgbImage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const TEX: TextureOptions = TextureOptions::LINEAR;

struct Playback {
    frames: usize, // 0 for images and while a video is still decoding
    index: usize,
    playing: bool,
    looping: bool,
    anchor: Option<(f64, f64)>, // (time, frame) the clock counts from; None = restart it on the next tick
    live: bool, // Rhai script: no frames, time is the clock
    t: f64,     // seconds, live mode only
}

impl Default for Playback {
    fn default() -> Self { Self { frames: 0, index: 0, playing: false, looping: true, anchor: None, live: false, t: 0.0 } }
}

impl Playback {
    fn toggle(&mut self) {
        if self.frames < 2 && !self.live { return; }
        if !self.live && !self.playing && !self.looping && self.index + 1 == self.frames { self.index = 0; }
        self.playing = !self.playing;
        self.anchor = None;
    }

    fn seek(&mut self, index: usize) {
        self.index = index.min(self.frames.saturating_sub(1));
        self.anchor = None;
    }

    /// Sets `index` from elapsed time. Returns seconds until the next frame is due, None if not playing.
    fn tick(&mut self, now: f64, fps: f64) -> Option<f64> {
        if !self.playing { return None; }
        if self.live {
            let (t0, s0) = *self.anchor.get_or_insert((now, self.t));
            self.t = s0 + (now - t0);
            return Some(1.0 / 30.0); // repaint cap while playing
        }
        let (t0, f0) = *self.anchor.get_or_insert((now, self.index as f64));
        let pos = f0 + (now - t0) * fps;
        if !self.looping && pos >= self.frames as f64 {
            self.index = self.frames - 1;
            self.playing = false;
            self.anchor = None;
            return None;
        }
        self.index = pos as usize % self.frames;
        Some((pos.floor() + 1.0 - pos) / fps)
    }
}

fn mmss(frames: usize, fps: u32) -> String {
    let s = frames / fps as usize;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub struct PreviewState {
    worker: Worker,
    sent_seq: u64,
    done_seq: u64,
    file_seq: u64, // results older than the current file are ignored
    sent: Option<(usize, PreviewParams)>, // frame + params of the newest request
    sent_t: f64, // script time of the newest request
    play: Playback,
    pub fps: Option<u32>, // the fps the open video was decoded at; None for images
    slider_id: Option<egui::Id>,
    big: Option<TextureHandle>,
    last_big: Option<RgbImage>, // CPU copy of the newest preview frame, for library thumbnails
    thumbs: Vec<TextureHandle>,
    error: Option<String>,
    progress: Option<usize>, // video frames decoded; Some only while decoding
    cancel: Arc<AtomicBool>, // belongs to the newest Open job
    export_done: Option<Result<PathBuf, String>>, // newest finished export, taken by the app
}

impl PreviewState {
    pub fn new(ctx: &Context) -> Self {
        Self { worker: Worker::spawn(ctx.clone()), sent_seq: 0, done_seq: 0, file_seq: 0, sent: None, sent_t: 0.0, play: Playback::default(), fps: None, slider_id: None, big: None, last_big: None, thumbs: Vec::new(), error: None, progress: None, cancel: Arc::default(), export_done: None }
    }

    pub fn busy(&self) -> bool { self.sent_seq > self.done_seq }

    /// Queue a PNG export of the open image on the worker. The answer arrives via `take_export`.
    pub fn export_image(&self, out: PathBuf, settings: Settings) { self.worker.send(Job::ExportImage { out, settings }); }

    /// PNG bytes (max 256px) of the current preview frame, None if nothing is rendered yet. Call on the UI thread.
    pub fn thumb_png(&self) -> Option<Vec<u8>> {
        let img = image::DynamicImage::ImageRgb8(self.last_big.clone()?);
        let mut buf = Vec::new();
        img.thumbnail(256, 256).write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).ok()?;
        Some(buf)
    }

    pub fn take_export(&mut self) -> Option<Result<PathBuf, String>> { self.export_done.take() }

    pub fn open(&mut self, path: PathBuf, params: PreviewParams, video_fps: Option<u32>) {
        let live = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rhai"));
        self.reset();
        self.play.live = live;
        self.sent_seq += 1;
        self.file_seq = self.sent_seq;
        self.sent = Some((0, params));
        self.fps = video_fps;
        self.worker.send(Job::Open { seq: self.sent_seq, path, params, video_fps, cancel: self.cancel.clone() });
    }

    /// Re-run the same file without clearing the textures, so a failed run leaves the last good image.
    pub fn reload(&mut self, path: PathBuf, params: PreviewParams) {
        self.sent_seq += 1;
        self.file_seq = self.sent_seq;
        self.sent = Some((0, params));
        self.sent_t = 0.0;
        self.worker.send(Job::Open { seq: self.sent_seq, path, params, video_fps: None, cancel: self.cancel.clone() });
    }

    pub fn close(&mut self) {
        self.reset();
        self.sent_seq += 1;
        self.file_seq = self.sent_seq;
        self.done_seq = self.sent_seq; // nothing to wait for
        self.worker.send(Job::Close { seq: self.sent_seq });
    }

    /// Drops the textures and stops any decode still running for the old file.
    fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.big = None;
        self.last_big = None;
        self.thumbs.clear();
        self.error = None;
        self.progress = None;
        self.sent = None;
        self.sent_t = 0.0;
        self.play = Playback::default();
        self.fps = None;
        self.slider_id = None;
    }

    /// Ask for a new frame when the frame or script time changed, or a setting did (for videos, only while paused).
    /// Nothing is queued while the worker is busy: the next update asks for whatever is current by then.
    pub fn sync(&mut self, params: PreviewParams) {
        if self.busy() || self.big.is_none() { return; }
        let t = self.play.t;
        let want = (self.play.index, params);
        let same = matches!(self.sent, Some(s) if s == want) && self.sent_t == t;
        let video_playing = self.play.playing && !self.play.live && matches!(self.sent, Some(s) if s.0 == want.0);
        if same || video_playing { return; }
        self.sent = Some(want);
        self.sent_t = t;
        self.sent_seq += 1;
        self.worker.send(Job::Render { seq: self.sent_seq, params, frame: want.0, t });
    }

    /// Advance the clock. Schedules a repaint only while playing.
    pub fn tick(&mut self, ctx: &Context, fps: u32) {
        if let Some(wait) = self.play.tick(ctx.input(|i| i.time), fps as f64) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }
    }

    /// Space / Left / Right. Ignored while another widget has focus, so typing and Tab navigation keep working.
    pub fn keys(&mut self, ctx: &Context) {
        if self.play.frames < 2 && !self.play.live { return; }
        let focused = ctx.memory(|m| m.focused());
        if focused.is_some() && focused != self.slider_id { return; }
        ctx.input_mut(|i| {
            let fresh_space = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Space, pressed: true, repeat: false, .. }));
            if i.consume_key(Modifiers::NONE, Key::Space) && fresh_space { self.play.toggle(); }
            // A focused slider handles the arrows itself.
            if focused.is_none() && !self.play.playing && !self.play.live {
                if i.consume_key(Modifiers::NONE, Key::ArrowLeft) { self.play.seek(self.play.index.saturating_sub(1)); }
                if i.consume_key(Modifiers::NONE, Key::ArrowRight) { self.play.seek(self.play.index + 1); }
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui, fps: u32) {
        ui.horizontal(|ui| {
            let ready = self.play.frames > 1;
            let label = if self.play.playing { "Pause" } else { "Play" };
            if theme::button_w(ui, label, Kind::Secondary, ready, 72.0).clicked() { self.play.toggle(); }

            let (time_w, loop_w) = (104.0, 96.0);
            ui.spacing_mut().slider_width = (ui.available_width() - time_w - loop_w - 2.0 * theme::GAP).max(40.0);
            let mut i = self.play.index;
            let max = self.play.frames.saturating_sub(1).max(1);
            let r = ui.add_enabled(ready, egui::Slider::new(&mut i, 0..=max).show_value(false).step_by(1.0));
            r.widget_info(|| WidgetInfo::slider(ready, i as f64, "Scrub video"));
            theme::focus_ring(ui, &r);
            self.slider_id = Some(r.id);
            if r.changed() { self.play.seek(i); }
            if r.dragged() { self.play.anchor = None; } // hold the clock while scrubbing

            let time = format!("{} / {}", mmss(self.play.index, fps), mmss(self.play.frames, fps));
            ui.allocate_ui_with_layout(vec2(time_w, theme::HIT), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(time_w);
                ui.label(RichText::new(time).monospace().size(12.0).color(theme::MUTED_FG));
            });
            ui.allocate_ui(vec2(loop_w, theme::HIT), |ui| {
                if theme::toggle(ui, "Loop", &mut self.play.looping).changed() { self.play.anchor = None; }
            });
        });
    }

    fn script_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let label = if self.play.playing { "Pause" } else { "Play" };
            if theme::button_w(ui, label, Kind::Secondary, true, 72.0).clicked() { self.play.toggle(); }
            ui.label(RichText::new(format!("t = {:.1}s", self.play.t)).monospace().size(12.0).color(theme::MUTED_FG));
        });
    }

    /// Collect finished frames from the worker (non-blocking).
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(msg) = self.worker.rx.try_recv() {
            match msg {
                Msg::Frames { seq, big, thumbs, frames } => {
                    if seq < self.file_seq { continue; }
                    self.play.frames = frames;
                    self.done_seq = self.done_seq.max(seq);
                    self.error = None;
                    self.progress = None;
                    match &mut self.big {
                        Some(t) => t.set(to_color(&big), TEX),
                        None => self.big = Some(ctx.load_texture("preview-big", to_color(&big), TEX)),
                    }
                    self.last_big = Some(big);
                    if let Some(list) = thumbs {
                        self.thumbs = list.iter().enumerate().map(|(i, im)| ctx.load_texture(format!("thumb-{i}"), to_color(im), TEX)).collect();
                    }
                }
                Msg::Failed { seq, error } => {
                    if seq < self.file_seq { continue; }
                    self.done_seq = self.done_seq.max(seq);
                    self.error = Some(error);
                    self.progress = None;
                }
                Msg::Progress { seq, frames } => {
                    if seq >= self.file_seq { self.progress = Some(frames); }
                }
                Msg::ExportDone(r) => self.export_done = Some(r),
            }
        }
    }
}

fn to_color(img: &RgbImage) -> ColorImage {
    ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw())
}

pub fn show(ui: &mut Ui, file: &LoadedFile, pv: &mut PreviewState, fps: u32, style: &mut ColorStyle, drop_error: Option<&str>, clear: &mut bool) {
    // Header: title + file name.
    let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    ui.horizontal(|ui| {
        theme::section_title(ui, "Preview");
        theme::chip(ui, file.kind.label());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(name).monospace().size(13.0).color(theme::MUTED_FG)).truncate());
        });
    });

    if !matches!(file.kind, FileKind::Image | FileKind::Video | FileKind::Rhai) {
        ui.label(theme::muted(&format!("{} preview arrives in Milestone 6.", file.kind.label())));
        if let Some(e) = drop_error { theme::error_text(ui, e); }
        ui.add_space(theme::PAD);
        if theme::button(ui, "Clear / choose another file", Kind::Secondary, true).clicked() { *clear = true; }
        return;
    }

    // ---- sizes: thumbnails are 16:9 and take a quarter of the width each ----
    let avail = ui.available_size();
    let thumb_w = ((avail.x - 3.0 * theme::GAP) / 4.0).floor();
    let thumb_h = (thumb_w * 9.0 / 16.0).round();
    let label_h = 22.0;
    let is_video = file.kind == FileKind::Video;
    let is_rhai = file.kind == FileKind::Rhai;
    let transport_h = if is_video || is_rhai { theme::HIT + theme::GAP } else { 0.0 };
    let err_h = if pv.big.is_some() && pv.error.is_some() { 48.0 } else { 0.0 }; // script error shown under the kept image
    let below = transport_h + theme::GAP + thumb_h + label_h + theme::GAP + theme::HIT + theme::GAP + err_h;
    let big_h = (avail.y - below).max(120.0);
    let big_w = avail.x.min(big_h * 16.0 / 9.0);

    // ---- big preview (space is always reserved, so nothing jumps while loading) ----
    let (slot, _) = ui.allocate_exact_size(vec2(avail.x, big_w * 9.0 / 16.0), Sense::hover());
    let big_rect = Rect::from_center_size(slot.center(), vec2(big_w, big_w * 9.0 / 16.0));
    // When a new file's first frame lands, a cyan scan line sweeps down and reveals it while it settles in
    // (Rhai live reloads keep the old image, so they skip it).
    let fade = ui.ctx().animate_bool_with_time(egui::Id::new(("preview_in", pv.file_seq)), pv.big.is_some(), theme::mt(0.8));
    match (&pv.big, &pv.error) {
        (Some(tex), _) => {
            let shown = Rect::from_center_size(big_rect.center(), big_rect.size() * (0.97 + 0.03 * theme::ease_out(fade)));
            let scan_y = shown.top() + shown.height() * theme::ease_out(fade);
            let clip = Rect::from_min_max(shown.min, pos2(shown.max.x, scan_y));
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().with_clip_rect(clip).image(tex.id(), shown, uv, Color32::WHITE);
            if fade < 0.999 {
                let p = ui.painter();
                let line = [pos2(shown.left(), scan_y), pos2(shown.right(), scan_y)];
                p.line_segment(line, Stroke::new(7.0_f32, theme::CYAN.gamma_multiply(0.12)));
                p.line_segment(line, Stroke::new(1.5_f32, theme::CYAN));
            }
        }
        (None, err) => {
            if err.is_none() { theme::skeleton(ui, big_rect); } else { ui.painter().rect_filled(big_rect, theme::BTN_RADIUS, theme::MUTED); }
            ui.allocate_new_ui(UiBuilder::new().max_rect(big_rect.shrink(theme::PAD)), |ui| match err {
                Some(e) => theme::error_text(ui, e),
                None => {
                    let status = match pv.progress {
                        Some(n) => format!("Decoding video… {n} frames"),
                        None => "Rendering preview…".to_owned(),
                    };
                    ui.label(theme::muted(&status));
                }
            });
        }
    }
    ui.painter().rect_stroke(big_rect, 0.0, Stroke::new(1.0_f32, theme::BORDER));
    // Viewfinder corners: wide and dim while loading, then they lock onto the image.
    let lock = theme::ease_out(fade);
    theme::corner_brackets(ui.painter(), big_rect, 6.0 - 3.0 * lock, 14.0, theme::CYAN.gamma_multiply(0.35 + 0.65 * lock));
    if let (Some(_), Some(e)) = (&pv.big, &pv.error) { theme::error_text(ui, e); }
    if is_video { pv.controls(ui, fps); } else if is_rhai { pv.script_controls(ui); }
    ui.add_space(theme::GAP);

    // ---- 4 style thumbnails (they rise in one after another when the first set arrives) ----
    let tin = ui.ctx().animate_bool_with_time(egui::Id::new(("thumbs_in", pv.file_seq)), !pv.thumbs.is_empty(), theme::mt(0.8));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        for (i, s) in ColorStyle::ALL.into_iter().enumerate() {
            let selected = *style == s;
            let (rect, resp) = ui.allocate_exact_size(vec2(thumb_w, thumb_h + label_h), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, s.label()));
            let base = Rect::from_min_size(rect.min, vec2(thumb_w, thumb_h));
            let sel_t = ui.ctx().animate_bool_with_time(resp.id.with("sel"), selected, theme::mt(0.22));
            let hov_t = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), theme::mt(theme::ANIM));
            let k_in = theme::ease_out(((tin - i as f32 * 0.12) / 0.64).clamp(0.0, 1.0));
            // hover lifts the thumbnail slightly; arrival slides it up from 8px below
            let img_rect = base.expand(2.0 * hov_t).translate(vec2(0.0, (1.0 - k_in) * 8.0));
            match pv.thumbs.get(i) {
                Some(tex) => paint_tex(ui, tex, img_rect, Color32::WHITE.gamma_multiply(k_in)),
                None => theme::skeleton(ui, img_rect),
            }
            let p = ui.painter();
            theme::glow_with(p, img_rect, theme::BTN_RADIUS, theme::ACCENT, sel_t * k_in);
            let edge = theme::BORDER_STRONG.lerp_to_gamma(theme::CYAN, hov_t).lerp_to_gamma(theme::ACCENT, sel_t).gamma_multiply(k_in.max(0.2));
            p.rect_stroke(img_rect, theme::BTN_RADIUS, Stroke::new(1.0 + sel_t, edge));
            let col = theme::MUTED_FG.lerp_to_gamma(theme::FG, hov_t).lerp_to_gamma(theme::ACCENT, sel_t).gamma_multiply(k_in.max(0.2));
            p.text(pos2(rect.center().x, base.bottom() + label_h / 2.0 + 2.0), Align2::CENTER_CENTER, s.label(), egui::FontId::proportional(13.5), col);
            // The underline grows out from the center when a style is selected.
            let half = 14.0 * sel_t;
            let y = rect.bottom() - 1.0;
            p.line_segment([pos2(rect.center().x - half, y), pos2(rect.center().x + half, y)], Stroke::new(2.0_f32, theme::ACCENT));
            theme::focus_ring(ui, &resp);
            if resp.clicked() { *style = s; }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    });

    ui.add_space(theme::GAP);
    if theme::button(ui, "Clear / choose another file", Kind::Secondary, true).clicked() { *clear = true; }
    if let Some(e) = drop_error { theme::error_text(ui, e); }
}

fn paint_tex(ui: &Ui, tex: &TextureHandle, rect: Rect, tint: Color32) {
    ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(looping: bool) -> Playback {
        let mut p = Playback { frames: 24, looping, ..Default::default() };
        p.toggle();
        p.tick(10.0, 12.0); // starts the clock at t = 10
        p
    }

    #[test]
    fn index_follows_elapsed_time_not_tick_count() {
        let mut p = playing(true);
        p.tick(11.01, 12.0); // one slow tick, a second later
        assert_eq!(p.index, 12);
        p.tick(12.26, 12.0); // past the end: wraps
        assert_eq!(p.index, 3);
    }

    #[test]
    fn without_loop_it_stops_on_the_last_frame_and_play_restarts() {
        let mut p = playing(false);
        assert_eq!(p.tick(15.0, 12.0), None);
        assert!(!p.playing && p.index == 23);
        p.toggle();
        assert!(p.playing && p.index == 0);
    }

    #[test]
    fn paused_schedules_nothing() {
        let mut p = playing(true);
        p.toggle();
        assert_eq!(p.tick(20.0, 12.0), None);
    }

    #[test]
    fn script_clock_pauses_and_resumes() {
        let mut p = Playback { live: true, ..Default::default() };
        p.toggle();
        p.tick(10.0, 12.0);
        p.tick(12.0, 12.0);
        p.toggle(); // pause
        p.tick(50.0, 12.0);
        p.toggle(); // resume: the pause doesn't count
        p.tick(60.0, 12.0);
        p.tick(61.0, 12.0);
        assert_eq!(p.t, 3.0);
    }

    #[test]
    fn time_format() {
        assert_eq!(mmss(900, 12), "01:15");
        assert_eq!(mmss(11, 12), "00:00");
    }
}
