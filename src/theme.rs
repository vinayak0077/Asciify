//! Design tokens + shared widgets. All colors live here; components never use raw hex.
//! Look: pure black, with one crisp cyan used sparingly. Panels are black with a hairline edge; there are
//! no grey fills. Cyan appears only where something is active or worth a glance: the selected segment,
//! the primary button, the slider, the toggle, section numbers, file-kind chips, the wordmark cursor,
//! hover outlines and the focus ring. Text is white, with one dimmer step for secondary text.
//! Error text stays red so failures remain recognizable.
//!
//! Motion language: light travels, but gently. Sheens sweep across buttons, a scan line reveals new
//! images, the drop zone is a faint field of ASCII that reacts to the pointer and to dragging.
//! Everything respects `reduced_motion()` (set from the settings panel): durations collapse to ~0 and
//! ambient loops stop.
//!
//! Want a different accent? Swap CYAN and CYAN_DEEP together and the whole UI follows.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Id, LayerId, Mesh, Order,
    Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, TextStyle, Ui, Vec2, WidgetInfo, WidgetType,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

// ---- Color tokens -------------------------------------------------------------------
const fn rgb(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }

pub const BG: Color32 = rgb(0x00, 0x00, 0x00);
/// Opaque panel color for popups and menus (they must not be see-through).
pub const CARD: Color32 = rgb(0x00, 0x00, 0x00);
pub const MUTED: Color32 = rgb(0x0A, 0x0A, 0x0A); // disabled fill, skeletons, tracks
pub const BORDER: Color32 = rgb(0x1A, 0x1A, 0x1A); // decorative edges only
pub const FG: Color32 = rgb(0xF5, 0xF5, 0xF5); // text
pub const MUTED_FG: Color32 = rgb(0x8C, 0x8C, 0x8C); // secondary text
pub const SURFACE: Color32 = rgb(0x00, 0x00, 0x00); // control at rest
pub const SURFACE_HI: Color32 = rgb(0x0E, 0x0E, 0x0E); // control hovered
pub const CYAN: Color32 = rgb(0x38, 0xD6, 0xF0); // the one accent
pub const CYAN_DEEP: Color32 = rgb(0x0F, 0x8C, 0xA0); // darker end of the cyan ramp (progress gradient)
pub const ACCENT: Color32 = CYAN; // primary action, selected, on
pub const ON_ACCENT: Color32 = rgb(0x00, 0x00, 0x00);
pub const FOCUS: Color32 = CYAN;
/// Control outlines.
pub const BORDER_STRONG: Color32 = rgb(0x33, 0x33, 0x33);
/// Panels are black: no fill of their own.
pub const GLASS: Color32 = Color32::TRANSPARENT;
/// Panel edge: a white hairline at ~9%.
pub const GLASS_EDGE: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const DESTRUCTIVE: Color32 = rgb(0xEF, 0x44, 0x44);
/// Error TEXT, tuned for 4.5:1 on black.
pub const DESTRUCTIVE_TEXT: Color32 = rgb(0xFF, 0x7A, 0x7A);

// ---- Metrics (8px base scale: 8 / 12 / 16 / 24) ------------------------------------------
pub const GAP: f32 = 8.0;
pub const PAD: f32 = 16.0;
pub const CARD_RADIUS: f32 = 6.0;
pub const BTN_RADIUS: f32 = 4.0;
pub const HIT: f32 = 32.0; // minimum hit-target height
pub const ANIM: f32 = 0.15; // hover/press fades
const SLIDE: f32 = 0.26; // segmented pill travel
const RIPPLE_SECS: f32 = 0.5;
const SWEEP_SECS: f32 = 0.55; // primary-button sheen on hover

const SEMIBOLD: &str = "plex-semibold";

pub fn heading_font(size: f32) -> FontId { FontId::new(size, FontFamily::Name(SEMIBOLD.into())) }

// ---- Motion helpers -----------------------------------------------------------------------

static REDUCED: AtomicBool = AtomicBool::new(false);
pub fn reduced_motion() -> bool { REDUCED.load(Ordering::Relaxed) }
pub fn set_reduced_motion(on: bool) { REDUCED.store(on, Ordering::Relaxed); }

/// Animation duration that collapses (but never hits zero, which egui dislikes) in reduced-motion mode.
pub fn mt(secs: f32) -> f32 { if reduced_motion() { 0.001 } else { secs } }

pub fn ease_out(t: f32) -> f32 { 1.0 - (1.0 - t).powi(3) }

/// Overshoots slightly before settling: for things that "pop" into place.
pub fn ease_out_back(t: f32) -> f32 {
    let (c1, c3) = (1.70158_f32, 2.70158_f32);
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + c3 * u.powi(3) + c1 * u.powi(2)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Call once at startup: fonts + egui style.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_style(build_style());
}

fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default(); // keep defaults as glyph fallback
    f.font_data.insert("plex".into(), FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")));
    f.font_data.insert(SEMIBOLD.into(), FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf")));
    f.font_data.insert("jbmono".into(), FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")));
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "plex".into());
    f.families.entry(FontFamily::Monospace).or_default().insert(0, "jbmono".into());
    f.families.insert(FontFamily::Name(SEMIBOLD.into()), vec![SEMIBOLD.into(), "plex".into()]);
    ctx.set_fonts(f);
}

fn build_style() -> egui::Style {
    let mut s = egui::Style::default();
    s.text_styles = BTreeMap::from([
        (TextStyle::Heading, heading_font(18.0)),
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.5)),
        (TextStyle::Small, FontId::proportional(13.0)),
        (TextStyle::Monospace, FontId::monospace(14.0)),
    ]);
    s.spacing.item_spacing = vec2(GAP, GAP);
    s.spacing.button_padding = vec2(12.0, 6.0);
    s.spacing.interact_size = vec2(HIT, HIT);
    s.animation_time = ANIM; // egui only repaints while an animation is running
    s.interaction.selectable_labels = false; // it's an app, not a document: no text-cursor over labels

    let v = &mut s.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = BG; // text-edit / drag-value background
    v.faint_bg_color = MUTED;
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.window_rounding = CARD_RADIUS.into();
    v.menu_rounding = BTN_RADIUS.into();
    v.window_shadow = egui::epaint::Shadow::NONE; // flat: no drop shadows
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.hyperlink_color = CYAN;
    v.error_fg_color = DESTRUCTIVE_TEXT;
    v.selection.bg_fill = CYAN; // slider fill, text selection
    v.selection.stroke = Stroke::new(1.0_f32, ON_ACCENT);
    v.slider_trailing_fill = true;

    let r = BTN_RADIUS.into();
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER); // also used by separators
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, FG);
    w.noninteractive.rounding = r;
    w.inactive.bg_fill = SURFACE_HI;
    w.inactive.weak_bg_fill = SURFACE;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, FG);
    w.inactive.rounding = r;
    w.hovered.bg_fill = SURFACE_HI;
    w.hovered.weak_bg_fill = SURFACE_HI;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, CYAN.gamma_multiply(0.8));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, FG);
    w.hovered.rounding = r;
    w.hovered.expansion = 0.0;
    // egui draws a focused widget with the "active" visuals, so this is also the focus ring.
    w.active.bg_fill = SURFACE_HI;
    w.active.weak_bg_fill = SURFACE_HI;
    w.active.bg_stroke = Stroke::new(2.0_f32, FOCUS);
    w.active.fg_stroke = Stroke::new(1.5_f32, FG);
    w.active.rounding = r;
    w.active.expansion = 0.0;
    w.open = w.hovered;
    s
}

// ---- Painting helpers ---------------------------------------------------------------------

/// Visible 2px focus ring for custom-painted widgets.
pub fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), BTN_RADIUS + 2.0, Stroke::new(2.0_f32, FOCUS));
    }
}

/// Soft accent glow around a rect.
pub fn glow(p: &Painter, rect: Rect, radius: f32) { glow_with(p, rect, radius, ACCENT, 1.0); }

/// Soft glow in any color; `k` in 0..=1 is its strength (animate it for fade in/out).
pub fn glow_with(p: &Painter, rect: Rect, radius: f32, color: Color32, k: f32) {
    if k <= 0.01 { return; }
    for i in 1..=4u8 {
        let f = i as f32;
        p.rect_stroke(rect.expand(f * 2.0), radius + f * 2.0, Stroke::new(2.0_f32, color.gamma_multiply(0.16 * k / f)));
    }
}

fn gradient_h(p: &Painter, rect: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), left);
    m.colored_vertex(rect.right_top(), right);
    m.colored_vertex(rect.right_bottom(), right);
    m.colored_vertex(rect.left_bottom(), left);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

fn gradient_v(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// A soft white band centered on `x`, `band` px wide, clipped to `rect`.
fn sheen(p: &Painter, rect: Rect, x: f32, band: f32, alpha: u8) {
    let clear = Color32::TRANSPARENT;
    let lit = Color32::from_white_alpha(alpha);
    let mut m = Mesh::default();
    for (dx, c) in [(-0.5, clear), (0.0, lit), (0.5, clear)] {
        m.colored_vertex(pos2(x + dx * band, rect.top()), c);
    }
    for (dx, c) in [(-0.5, clear), (0.0, lit), (0.5, clear)] {
        m.colored_vertex(pos2(x + dx * band, rect.bottom()), c);
    }
    for (a, b, c) in [(0, 1, 3), (1, 4, 3), (1, 2, 4), (2, 5, 4)] { m.add_triangle(a, b, c); }
    p.with_clip_rect(rect).add(Shape::mesh(m));
}

/// Viewfinder corners around a rect. `gap` pushes them outward (animate it from large to small to "lock on").
pub fn corner_brackets(p: &Painter, rect: Rect, gap: f32, len: f32, color: Color32) {
    let r = rect.expand(gap);
    let st = Stroke::new(1.5_f32, color);
    for (corner, dx, dy) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.right_bottom(), -1.0, -1.0),
        (r.left_bottom(), 1.0, -1.0),
    ] {
        p.line_segment([corner, corner + vec2(dx * len, 0.0)], st);
        p.line_segment([corner, corner + vec2(0.0, dy * len)], st);
    }
}

/// Loading placeholder: dark fill with a slow sheen and a cyan scanner line sweeping across it.
pub fn skeleton(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    p.rect_filled(rect, BTN_RADIUS, MUTED);
    let t = ui.input(|i| i.time) as f32;
    let k = (t % 1.6) / 1.6;
    let band = (rect.width() * 0.4).max(60.0);
    let x = egui::lerp((rect.left() - band * 0.5)..=(rect.right() + band * 0.5), k);
    sheen(p, rect, x, band, 10);
    p.with_clip_rect(rect).line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.5_f32, CYAN.gamma_multiply(0.4)),
    );
    ui.ctx().request_repaint_after(Duration::from_millis(16));
}

/// Thin progress bar with a deep-to-bright cyan gradient and a moving sheen. `frac = None` is indeterminate.
pub fn progress(ui: &mut Ui, frac: Option<f32>, label: &str) {
    let h = 26.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 4.0), rect.right_bottom());
    let t = ui.input(|i| i.time) as f32;
    let f = frac.map(|f| ui.ctx().animate_value_with_time(resp.id.with("p"), f.clamp(0.0, 1.0), 0.3));
    let p = ui.painter();
    p.rect_filled(bar, 0.0, MUTED);
    let fill = match f {
        Some(f) => Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * f, bar.bottom())),
        None => {
            // A 30% segment that slides in and out of the track.
            let w = bar.width() * 0.3;
            let x = egui::lerp((bar.left() - w)..=bar.right(), (t % 1.3) / 1.3);
            Rect::from_min_max(pos2(x.max(bar.left()), bar.top()), pos2((x + w).min(bar.right()), bar.bottom()))
        }
    };
    if fill.width() > 0.5 {
        glow_strip(p, fill);
        gradient_h(p, fill, CYAN_DEEP, CYAN);
        let band = 60.0;
        let x = egui::lerp((fill.left() - band)..=(fill.right() + band), (t % 1.1) / 1.1);
        sheen(p, fill, x, band, 36);
    }
    p.text(pos2(rect.left(), rect.top() + (h - 4.0) / 2.0), Align2::LEFT_CENTER, label, FontId::monospace(12.5), MUTED_FG);
    ui.ctx().request_repaint_after(Duration::from_millis(16));
}

/// Faint cyan haze rising above a progress fill.
fn glow_strip(p: &Painter, fill: Rect) {
    let haze = Rect::from_min_max(pos2(fill.left(), fill.top() - 10.0), fill.right_top());
    gradient_v(p, haze, Color32::TRANSPARENT, CYAN.gamma_multiply(0.08));
}

/// One-time startup reveal: a black veil over `rect` that fades out after `delay` seconds.
/// Call it for several rects with growing delays for a staggered entrance.
pub fn reveal(ctx: &egui::Context, rect: Rect, delay: f64, dur: f64) {
    if reduced_motion() { return; }
    let now = ctx.input(|i| i.time);
    let t0: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::new("reveal_t0"), || now));
    let k = (((now - t0) - delay) / dur).clamp(0.0, 1.0) as f32;
    if k >= 1.0 { return; }
    let veil = Color32::from_black_alpha((255.0 * (1.0 - ease_out(k))) as u8);
    let layer = LayerId::new(Order::Foreground, Id::new(("reveal", (delay * 100.0) as i32)));
    ctx.layer_painter(layer).rect_filled(rect, 0.0, veil);
    ctx.request_repaint();
}

/// The drop zone's backdrop: a drifting field of ASCII glyphs that thins out around `hole` (where the
/// content sits), lights up near the pointer, and surges while a file is dragged over (`energy` 0..=1).
/// Glyph and alpha are both quantized so egui's galley cache stays tiny (~80 entries) and it stays cheap.
pub fn ascii_field(p: &Painter, rect: Rect, time: f32, energy: f32, hole: Rect, pointer: Option<Pos2>) {
    const CW: f32 = 12.0;
    const CH: f32 = 18.0;
    const RAMP: [&str; 8] = [" ", ".", ":", "-", "=", "+", "*", "#"];
    let font = FontId::monospace(12.0);
    let p = p.with_clip_rect(rect);
    let (cols, rows) = ((rect.width() / CW) as usize, (rect.height() / CH) as usize);
    let c = hole.center();
    let (hw, hh) = ((hole.width() * 0.5).max(1.0), (hole.height() * 0.5).max(1.0));
    let t = time * (1.0 + 2.5 * energy);
    for r in 0..rows {
        for cx in 0..cols {
            let pos = pos2(rect.left() + (cx as f32 + 0.5) * CW, rect.top() + (r as f32 + 0.5) * CH);
            let (x, y) = (cx as f32, r as f32);
            let (dx, dy) = ((pos.x - c.x) / hw, (pos.y - c.y) / hh);
            let d = (dx * dx + dy * dy).sqrt();
            let wave = 0.5 + 0.25 * (x * 0.32 + t * 0.7).sin() + 0.25 * (y * 0.27 - t * 0.5 + x * 0.11).sin();
            let ring = 0.5 + 0.5 * (d * 7.0 - t * 1.6).sin();
            let mask = smoothstep(0.55, 1.25, d);
            let mask = mask + energy * (1.0 - mask) * 0.6;
            let near = pointer.map_or(0.0, |m| (-((pos - m).length_sq()) / (140.0 * 140.0)).exp());
            let level = ((wave * 0.7 + ring * 0.3) * mask + near * 0.8).clamp(0.0, 1.0);
            let idx = (level * 7.99) as usize;
            if idx == 0 { continue; }
            let a = (0.03 + 0.20 * level.powf(1.3)) * (1.0 + 0.9 * energy);
            let a = ((a * 20.0).round() / 20.0).min(0.5);
            p.text(pos, Align2::CENTER_CENTER, RAMP[idx], font.clone(), CYAN.gamma_multiply(a));
        }
    }
}

/// A small status light. Idle: dim. Live: solid cyan. Busy: solid cyan with a ring that pulses outward.
pub fn status_dot(ui: &Ui, c: Pos2, live: bool, busy: bool) {
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter();
    if busy && !reduced_motion() {
        let k = (t % 1.2) / 1.2;
        p.circle_stroke(c, 4.0 + 8.0 * ease_out(k), Stroke::new(1.5_f32, CYAN.gamma_multiply(0.6 * (1.0 - k))));
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    p.circle_filled(c, 4.0, if live || busy { CYAN } else { BORDER_STRONG });
}

/// Check mark centered on `c`, `size` px wide.
pub fn check_icon(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let u = size / 2.0;
    p.add(Shape::line(
        vec![c + vec2(-u, 0.0), c + vec2(-u * 0.33, u * 0.67), c + vec2(u, -u * 0.67)],
        Stroke::new(2.0_f32, color),
    ));
}

// ---- Text + containers -------------------------------------------------------------------

pub fn muted(text: &str) -> RichText { RichText::new(text).color(MUTED_FG).size(13.0) }
pub fn section_title(ui: &mut Ui, text: &str) { ui.label(RichText::new(text).font(heading_font(18.0)).color(FG)); }
pub fn error_text(ui: &mut Ui, text: &str) { ui.label(RichText::new(text).color(DESTRUCTIVE_TEXT)); }

/// Numbered section header, terminal style: `01  Frame rate`.
pub fn section(ui: &mut Ui, index: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(index).monospace().size(12.0).color(CYAN));
        ui.label(RichText::new(text).font(heading_font(18.0)).color(FG));
    });
}

/// Small outlined label (file kind, format). Display only.
pub fn chip(ui: &mut Ui, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_uppercase(), FontId::monospace(11.5), CYAN);
    let size = galley.size() + vec2(14.0, 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, CYAN.gamma_multiply(0.08));
    p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, CYAN_DEEP));
    p.galley(rect.center() - galley.size() / 2.0, galley, CYAN);
    resp
}

/// App wordmark with a blinking block cursor. The cursor blinks like a terminal and holds still in reduced motion.
pub fn brand(ui: &mut Ui) {
    let t = ui.input(|i| i.time);
    let galley = ui.painter().layout_no_wrap("Asciify".to_owned(), heading_font(24.0), FG);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let (w, h) = (galley.size().x, galley.size().y);
    let pos = pos2(rect.left(), rect.center().y - h / 2.0);
    let period = 1.1;
    let phase = if reduced_motion() { 0.0 } else { t % period };
    let on = phase < period * 0.55;
    let p = ui.painter();
    p.galley(pos, galley, FG);
    if on {
        p.rect_filled(Rect::from_min_size(pos2(pos.x + w + 5.0, pos.y + h * 0.2), vec2(10.0, h * 0.6)), 1.0, CYAN);
    }
    p.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, "ASCII WALLPAPER MAKER", FontId::monospace(10.5), MUTED_FG);
    if !reduced_motion() {
        let edge = period * 0.55;
        let next = if phase < edge { edge - phase } else { period - phase };
        ui.ctx().request_repaint_after(Duration::from_secs_f64(next + 0.01));
    }
}

/// A card that fills the space the parent gives it (the child ui's max_rect).
/// A black panel with a hairline edge.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let outer = ui.available_size();
    let frame = egui::Frame::none()
        .fill(GLASS)
        .stroke(Stroke::new(1.0_f32, GLASS_EDGE))
        .rounding(CARD_RADIUS)
        .inner_margin(egui::Margin::same(PAD));
    let chrome: Vec2 = frame.total_margin().sum();
    let out = frame.show(ui, |ui| { ui.set_min_size(outer - chrome); add(ui) });
    out.inner
}

// ---- Widgets -------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Primary, Secondary }

pub fn button(ui: &mut Ui, label: &str, kind: Kind, enabled: bool) -> Response {
    button_w(ui, label, kind, enabled, 0.0)
}

/// 0..1 progress of the one-shot sheen that sweeps across a button when the pointer enters it.
fn hover_sweep(ui: &Ui, resp: &Response, enabled: bool) -> Option<f32> {
    if reduced_motion() { return None; }
    let (stamp, was_id) = (resp.id.with("sweep"), resp.id.with("sweep_was"));
    let now = ui.input(|i| i.time);
    let hovered = enabled && resp.hovered();
    let was: bool = ui.data(|d| d.get_temp::<bool>(was_id)).unwrap_or(false);
    if hovered && !was { ui.data_mut(|d| d.insert_temp(stamp, now)); }
    if hovered != was { ui.data_mut(|d| d.insert_temp(was_id, hovered)); }
    let t0: Option<f64> = ui.data(|d| d.get_temp::<f64>(stamp));
    t0.map(|t| ((now - t) / SWEEP_SECS as f64) as f32).filter(|k| (0.0..1.0).contains(k))
}

/// Custom-painted button: hover fade, 1.5px press-in, a ripple from the click point, focus ring.
/// Primary glows on hover and a sheen sweeps across it; Secondary outlines in cyan.
pub fn button_w(ui: &mut Ui, label: &str, kind: Kind, enabled: bool, min_w: f32) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2((galley.size().x + 28.0).max(min_w), HIT);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));

    let ctx = ui.ctx().clone();
    let hover = ctx.animate_bool_with_time(resp.id.with("hover"), enabled && resp.hovered(), mt(ANIM));
    let down = ctx.animate_bool_with_time(resp.id.with("down"), enabled && resp.is_pointer_button_down_on(), mt(0.08));
    let now = ui.input(|i| i.time);
    let ripple_id = resp.id.with("ripple");
    if enabled && resp.clicked() {
        let pos = resp.interact_pointer_pos().unwrap_or(rect.center());
        ui.data_mut(|d| d.insert_temp(ripple_id, (now, pos)));
    }
    let ripple: Option<(f64, Pos2)> = ui.data(|d| d.get_temp(ripple_id));
    let sweep = if kind == Kind::Primary { hover_sweep(ui, &resp, enabled) } else { None };

    let body = rect.shrink(1.5 * down);
    let (fill, text, stroke, ripple_color) = match (kind, enabled) {
        (_, false) => (MUTED, MUTED_FG, Stroke::new(1.0_f32, BORDER), Color32::TRANSPARENT),
        (Kind::Primary, true) => (
            CYAN.lerp_to_gamma(Color32::WHITE, 0.14 * hover),
            ON_ACCENT,
            Stroke::NONE,
            Color32::WHITE,
        ),
        (Kind::Secondary, true) => (
            SURFACE.lerp_to_gamma(SURFACE_HI, hover),
            FG.lerp_to_gamma(CYAN, hover),
            Stroke::new(1.0_f32, BORDER_STRONG.lerp_to_gamma(CYAN, hover)),
            CYAN,
        ),
    };

    let p = ui.painter();
    if kind == Kind::Primary && enabled { glow_with(p, body, BTN_RADIUS, ACCENT, 0.35 * hover); }
    p.rect_filled(body, BTN_RADIUS, fill);
    if stroke != Stroke::NONE { p.rect_stroke(body, BTN_RADIUS, stroke); }
    if kind == Kind::Primary && enabled {
        // Top-edge highlight: a touch of glass.
        let y = body.top() + 1.0;
        p.line_segment([pos2(body.left() + 4.0, y), pos2(body.right() - 4.0, y)], Stroke::new(1.0_f32, Color32::from_white_alpha(22)));
    }
    if let Some(k) = sweep {
        let x = egui::lerp((body.left() - 30.0)..=(body.right() + 30.0), ease_out(k));
        sheen(p, body.shrink(0.5), x, 44.0, 36);
        ctx.request_repaint();
    }
    if let Some((t0, pos)) = ripple {
        let k = (now - t0) as f32 / RIPPLE_SECS;
        if (0.0..1.0).contains(&k) {
            let radius = ease_out(k) * body.width().max(body.height()) * 1.1;
            p.with_clip_rect(body).circle_filled(pos, radius, ripple_color.gamma_multiply(0.32 * (1.0 - k)));
            ctx.request_repaint();
        }
    }
    p.galley(body.center() - galley.size() / 2.0, galley, text);
    focus_ring(ui, &resp);
    if enabled { resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Segmented control with an outlined cyan pill that slides between options.
/// Each option: (value, name, optional second line shown in mono). Returns true when the selection changed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, options: &[(T, &str, Option<String>)], value: &mut T) -> bool {
    if options.is_empty() { return false; }
    let gap = 4.0;
    let n = options.len();
    let w = ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).floor();
    let h = if options.iter().any(|o| o.2.is_some()) { 48.0 } else { 36.0 };
    let seg_id = ui.make_persistent_id(("segmented", options[0].1, n));
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        // Pass 1: cells (background, hover, click).
        let mut cells: Vec<(Rect, Response)> = Vec::with_capacity(n);
        for (v, name, _) in options.iter() {
            let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
            let selected = *value == *v;
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, *name));
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), mt(ANIM));
            let p = ui.painter();
            p.rect_filled(rect, BTN_RADIUS, SURFACE.lerp_to_gamma(SURFACE_HI, hv));
            p.rect_stroke(rect, BTN_RADIUS, Stroke::new(1.0_f32, BORDER_STRONG.lerp_to_gamma(CYAN, hv)));
            if resp.clicked() && !selected { *value = *v; changed = true; }
            cells.push((rect, resp));
        }
        // Pass 2: the pill glides to the selected cell, then labels are drawn on top and recolor as it passes.
        let sel = options.iter().position(|o| o.0 == *value).unwrap_or(0) as f32;
        let pos = ui.ctx().animate_value_with_time(seg_id, sel, mt(SLIDE));
        let first = cells[0].0;
        let pill = Rect::from_min_size(pos2(first.left() + pos * (w + gap), first.top()), vec2(w, h));
        let p = ui.painter();
        glow_with(p, pill, BTN_RADIUS, ACCENT, 0.3);
        p.rect_filled(pill, BTN_RADIUS, SURFACE.lerp_to_gamma(CYAN, 0.10));
        p.rect_stroke(pill, BTN_RADIUS, Stroke::new(1.5_f32, CYAN));
        p.line_segment(
            [pos2(pill.left() + 4.0, pill.top() + 1.0), pos2(pill.right() - 4.0, pill.top() + 1.0)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
        );
        for (i, ((rect, resp), (_, name, sub))) in cells.iter().zip(options.iter()).enumerate() {
            let near = (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0);
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), mt(ANIM));
            let col = FG.lerp_to_gamma(MUTED_FG, 0.4 * (1.0 - near.max(hv))).lerp_to_gamma(CYAN, near);
            let name_font = FontId::proportional(13.5);
            match sub {
                Some(s) => {
                    p.text(rect.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, *name, name_font, col);
                    p.text(rect.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, s, FontId::monospace(12.5), col);
                }
                None => { p.text(rect.center(), Align2::CENTER_CENTER, *name, name_font, col); }
            }
            focus_ring(ui, resp);
            resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    });
    changed
}

/// Labeled switch: whole row is the hit target. The knob stretches while it travels, and the track glows when on.
pub fn toggle(ui: &mut Ui, label: &str, value: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), HIT), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));
    if resp.clicked() { *value = !*value; resp.mark_changed(); }

    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), *value, mt(0.22));
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), mt(ANIM));
    let track = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(42.0, 24.0));
    let stretch = (4.0 * t * (1.0 - t)).clamp(0.0, 1.0); // 0 at rest, 1 mid-travel
    let (knob_w, knob_h) = (16.0 + 9.0 * stretch, 16.0 - 2.0 * stretch);
    let cx = egui::lerp((track.left() + 11.0)..=(track.right() - 11.0), t);

    let p = ui.painter();
    p.text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, TextStyle::Body.resolve(ui.style()), FG.lerp_to_gamma(CYAN, 0.25 * hv));
    glow_with(p, track, 12.0, ACCENT, 0.25 * t);
    p.rect_filled(track, 12.0, SURFACE_HI.lerp_to_gamma(CYAN, t));
    let off_edge = BORDER_STRONG.lerp_to_gamma(CYAN, hv);
    p.rect_stroke(track, 12.0, Stroke::new(1.0_f32, off_edge.lerp_to_gamma(CYAN, t)));
    let knob = Rect::from_center_size(pos2(cx, track.center().y), vec2(knob_w, knob_h));
    p.rect_filled(knob, knob_h / 2.0, FG.lerp_to_gamma(ON_ACCENT, t));
    focus_ring(ui, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Two-line card button for copy-to-clipboard actions (the caller does the copying on `.clicked()`).
/// Hover grows a cyan bar down the left edge. Clicking sweeps a cyan fill across the card, which settles
/// into a "Copied" state with a drawn check mark, then eases back after two seconds.
pub fn prompt_card(ui: &mut Ui, title: &str, hint: &str, w: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    let hover = ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered(), mt(ANIM));
    let down = ctx.animate_bool_with_time(resp.id.with("down"), resp.is_pointer_button_down_on(), mt(0.08));
    let stamp = resp.id.with("copied");
    if resp.clicked() { ui.data_mut(|d| d.insert_temp(stamp, now)); }
    let age: Option<f32> = ui.data(|d| d.get_temp::<f64>(stamp)).map(|t| (now - t) as f32).filter(|a| *a < 2.0);

    let body = rect.shrink(1.5 * down);
    let rest = SURFACE.lerp_to_gamma(SURFACE_HI, hover);
    let p = ui.painter();
    p.rect_filled(body, BTN_RADIUS, rest);
    p.rect_stroke(body, BTN_RADIUS, Stroke::new(1.0_f32, BORDER_STRONG.lerp_to_gamma(CYAN, hover)));
    let bar_h = body.height() * hover;
    p.rect_filled(Rect::from_min_size(pos2(body.left(), body.center().y - bar_h / 2.0), vec2(3.0, bar_h)), 0.0, CYAN);

    let mut title_col = FG.lerp_to_gamma(CYAN, hover);
    let mut shown = (title, hint);
    let mut icon_col = MUTED_FG.lerp_to_gamma(CYAN, hover);
    if let Some(age) = age {
        let sweep = ease_out((age / 0.35).clamp(0.0, 1.0));
        let settle = ((age - 0.35) / 0.4).clamp(0.0, 1.0);
        let fade = 1.0 - ((age - 1.7) / 0.3).clamp(0.0, 1.0); // 1 -> 0 over the last 0.3s
        let fill = Rect::from_min_max(body.min, pos2(body.left() + body.width() * sweep, body.bottom()));
        p.rect_filled(fill, BTN_RADIUS, CYAN.gamma_multiply(0.7 * (1.0 - 0.85 * settle) * fade));
        title_col = ON_ACCENT.lerp_to_gamma(CYAN, settle).lerp_to_gamma(title_col, 1.0 - fade);
        icon_col = title_col;
        shown = ("Copied", "Paste it into your AI chat");
        // Check mark, drawn in as the sweep finishes.
        let c = pos2(body.right() - 24.0, body.center().y);
        let pts = [c + vec2(-6.0, 0.0), c + vec2(-2.0, 4.0), c + vec2(6.0, -4.0)];
        let upto = if sweep < 0.5 { 0.0 } else { (sweep - 0.5) * 2.0 };
        if upto > 0.0 {
            let mid = pts[0].lerp(pts[1], (upto * 2.0).min(1.0));
            p.line_segment([pts[0], mid], Stroke::new(2.0_f32, icon_col));
            if upto > 0.5 {
                let end = pts[1].lerp(pts[2], ((upto - 0.5) * 2.0).min(1.0));
                p.line_segment([pts[1], end], Stroke::new(2.0_f32, icon_col));
            }
        }
        ctx.request_repaint();
    } else {
        // Copy glyph: a back sheet and a front sheet.
        let c = pos2(body.right() - 24.0, body.center().y);
        let st = Stroke::new(1.5_f32, icon_col);
        p.rect_stroke(Rect::from_center_size(c + vec2(2.0, -2.0), vec2(10.0, 12.0)), 2.0, st);
        let front = Rect::from_center_size(c + vec2(-2.0, 2.0), vec2(10.0, 12.0));
        p.rect_filled(front, 2.0, rest);
        p.rect_stroke(front, 2.0, st);
    }
    p.text(pos2(body.left() + 16.0, body.center().y - 9.0), Align2::LEFT_CENTER, shown.0, FontId::proportional(14.5), title_col);
    p.text(pos2(body.left() + 16.0, body.center().y + 10.0), Align2::LEFT_CENTER, shown.1, FontId::monospace(12.0), if age.is_some() { title_col } else { MUTED_FG });
    focus_ring(ui, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
