//! Empty-state drop zone: a living ASCII field, dashed border, upload icon, instructions, Browse button, prompt cards.
//! Idle: the field drifts slowly (~24 fps) and lights up around the pointer; the icon floats.
//! While a file is dragged over the window the field surges, the border marches, the zone tints and glows
//! cyan, and the arrow bobs. In reduced-motion mode everything holds still except the drag response.

use crate::theme::{self, Kind};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, FontId, Id, Layout, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use std::time::Duration;

/// Prompts users paste into any AI chat, followed by their wallpaper description.
/// Final prompt = shared core + a mode section (still image or live/animated).
const PROMPT_CORE: &str = include_str!("ai_prompt_core.txt");
const PROMPT_STILL: &str = include_str!("ai_prompt_still.txt");
const PROMPT_LIVE: &str = include_str!("ai_prompt_live.txt");

pub fn show(ui: &mut Ui, drag_hover: bool, error: Option<&str>, browse: &mut bool) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());

    let ctx = ui.ctx().clone();
    let k = ctx.animate_bool_with_time(Id::new("dropzone_drag"), drag_hover, theme::mt(0.3));
    let reduced = theme::reduced_motion();
    let time = if reduced { 0.0 } else { ui.input(|i| i.time) as f32 };
    // Frames are needed while the field drifts, or while a drag is in progress / easing out.
    if !reduced { ctx.request_repaint_after(Duration::from_millis(42)); }
    if drag_hover { ctx.request_repaint(); }
    let motion = if drag_hover { ui.input(|i| i.time) as f32 } else { time };

    // Zone: tint + glow + dashed border, all driven by k so entering and leaving both ease.
    let zone = rect.shrink(2.0);
    let block_w = rect.width().min(440.0);
    let block = Rect::from_center_size(rect.center(), vec2(block_w, 420.0_f32.min(rect.height())));
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| zone.contains(*p));
    let p = ui.painter();
    p.rect_filled(zone, theme::CARD_RADIUS, theme::GLASS);
    p.rect_filled(zone, theme::CARD_RADIUS, theme::CYAN.gamma_multiply(0.05 * k));
    theme::ascii_field(p, zone.shrink(6.0), motion, k, block.expand2(vec2(50.0, 20.0)), pointer);
    theme::glow_with(p, zone, 4.0, theme::CYAN, 0.8 * k);
    let border = theme::BORDER_STRONG.lerp_to_gamma(theme::CYAN, k);
    let march = if drag_hover { time.max(ui.input(|i| i.time) as f32) * 40.0 } else { 0.0 };
    dashed_rect(p, zone, Stroke::new(1.5_f32, border), march);

    // Centered content block.
    ui.allocate_new_ui(UiBuilder::new().max_rect(block).layout(Layout::top_down(Align::Center)), |ui| {
        let (icon_rect, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        let float = if reduced { 0.0 } else { 2.0 * (time * 1.6).sin() };
        let bob = -5.0 * k * (0.5 + 0.5 * (motion * 6.0).sin());
        let icon_color = theme::CYAN;
        upload_icon(ui.painter(), icon_rect.center() + vec2(0.0, bob + float), 56.0, icon_color);
        ui.add_space(theme::GAP);
        let title = if drag_hover { "Release to open the file" } else { "Drop an image, video, .txt or .rhai file" };
        ui.label(RichText::new(title).font(theme::heading_font(18.0)).color(theme::FG));
        ui.label(theme::muted("PNG, JPG, WebP, BMP, MP4, MOV, WebM, GIF, MKV"));
        ui.add_space(theme::GAP);
        if theme::button_w(ui, "Browse files", Kind::Primary, true, 140.0).clicked() { *browse = true; }

        // The second way in: generate a script with an AI chat.
        ui.add_space(theme::GAP);
        or_divider(ui, (block_w * 0.6).floor());
        ui.add_space(theme::GAP);
        ui.label(theme::muted("Want a generated wallpaper? Copy a prompt, add your idea,\npaste it into an AI chat."));
        let card_w = ((block_w - theme::GAP) / 2.0).floor();
        ui.allocate_ui_with_layout(vec2(card_w * 2.0 + theme::GAP, 52.0), Layout::left_to_right(Align::Center), |ui| {
            if theme::prompt_card(ui, "Still image", "Copy prompt", card_w).clicked() {
                ui.ctx().copy_text(format!("{PROMPT_CORE}\n{PROMPT_STILL}"));
            }
            if theme::prompt_card(ui, "Live animation", "Copy prompt", card_w).clicked() {
                ui.ctx().copy_text(format!("{PROMPT_CORE}\n{PROMPT_LIVE}"));
            }
        });

        if let Some(e) = error {
            ui.add_space(theme::GAP);
            theme::error_text(ui, e);
        }
    });
}

/// A hairline with a centered "or": it separates two real alternatives (open a file / generate one).
fn or_divider(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let line = Stroke::new(1.0_f32, theme::BORDER_STRONG.gamma_multiply(0.6));
    p.line_segment([rect.left_center(), pos2(c.x - 16.0, c.y)], line);
    p.line_segment([pos2(c.x + 16.0, c.y), rect.right_center()], line);
    p.text(c, Align2::CENTER_CENTER, "or", FontId::proportional(13.0), theme::MUTED_FG);
}

/// One continuous dashed path around the rect so `offset` makes the dashes travel smoothly past corners.
fn dashed_rect(p: &Painter, r: Rect, stroke: Stroke, offset: f32) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(Shape::dashed_line_with_offset(&pts, stroke, &[6.0], &[8.0], offset));
}

/// Lucide-style "upload" glyph drawn with vector strokes (no image assets, no extra crates).
fn upload_icon(p: &Painter, c: Pos2, size: f32, color: Color32) {
    let u = size / 2.0;
    let s = Stroke::new(2.5_f32, color);
    p.add(Shape::line(vec![c + vec2(-u, 0.2 * u), c + vec2(-u, u), c + vec2(u, u), c + vec2(u, 0.2 * u)], s));
    p.line_segment([c + vec2(0.0, 0.45 * u), c + vec2(0.0, -u)], s);
    p.add(Shape::line(vec![c + vec2(-0.5 * u, -0.5 * u), c + vec2(0.0, -u), c + vec2(0.5 * u, -0.5 * u)], s));
}
