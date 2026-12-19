//! Library screen: a grid of saved items on black. Each card is a large thumbnail (click to open) with the
//! name, date and size underneath and one row of actions: a cyan Open button and quiet icon buttons for
//! Download, Rename and Delete. Rename and delete-confirm happen inside the card, in the same space, so
//! nothing jumps. The grid is virtualized: only the rows in view are drawn, and only their thumbnails load.
//! This file only draws and reports clicks as a `LibraryAction`; the App does the actual work.

use crate::library::{self, LibraryItem};
use crate::theme::{self, Kind};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, TextStyle, TextureHandle, TextureOptions, Ui, UiBuilder, WidgetInfo, WidgetType,
};
use std::collections::{HashMap, HashSet};

const MIN_CARD_W: f32 = 260.0;
const GRID_GAP: f32 = 16.0;
const CARD_PAD: f32 = 10.0;
const CARD_R: f32 = 10.0;
const THUMB_R: f32 = 5.0;
const BODY_H: f32 = 88.0; // name + date + actions; rename and delete-confirm fit in the same height

pub enum LibraryAction {
    Open(String),
    Download(String),
    Rename(String, String),
    Delete(String),
    ExportAll,
    ImportAll,
}

#[derive(Default)]
pub struct LibraryViewState {
    textures: HashMap<String, TextureHandle>,
    failed: HashSet<String>, // ids with no/unreadable thumbnail, so we don't retry every frame
    renaming: Option<(String, String)>, // (id, text being edited)
    focus_rename: bool,
    confirm_delete: Option<String>,
}

impl LibraryViewState {
    /// Call after the item list is refreshed: drops textures and card state for items that no longer exist.
    pub fn retain(&mut self, items: &[LibraryItem]) {
        let has = |id: &str| items.iter().any(|i| i.id == id);
        self.textures.retain(|k, _| has(k));
        self.failed.retain(|k| has(k));
        if self.renaming.as_ref().is_some_and(|(id, _)| !has(id)) { self.renaming = None; }
        if self.confirm_delete.as_ref().is_some_and(|id| !has(id)) { self.confirm_delete = None; }
    }

    fn texture(&mut self, ctx: &egui::Context, item: &LibraryItem) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(&item.id) { return Some(t.clone()); }
        if self.failed.contains(&item.id) { return None; }
        let loaded = library::thumb_path(item).and_then(|p| image::open(p).ok()).map(|img| {
            let rgba = img.to_rgba8();
            egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
        });
        match loaded {
            Some(ci) => {
                let t = ctx.load_texture(format!("lib-thumb-{}", item.id), ci, TextureOptions::LINEAR);
                self.textures.insert(item.id.clone(), t.clone());
                Some(t)
            }
            None => { self.failed.insert(item.id.clone()); None }
        }
    }
}

pub fn show(ui: &mut Ui, st: &mut LibraryViewState, items: &[LibraryItem], total_bytes: u64, error: Option<&str>, notice: Option<&str>) -> Option<LibraryAction> {
    let mut action = None;

    // Header: title and totals on the left, library import/export on the right.
    ui.horizontal(|ui| {
        theme::section_title(ui, "Library");
        ui.add_space(4.0);
        let n = items.len();
        ui.label(theme::muted(&format!("{n} item{} · {}", if n == 1 { "" } else { "s" }, fmt_bytes(total_bytes))));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::button_w(ui, "Import library", Kind::Secondary, true, 0.0).clicked() { action = Some(LibraryAction::ImportAll); }
            if theme::button_w(ui, "Export library", Kind::Secondary, true, 0.0).clicked() { action = Some(LibraryAction::ExportAll); }
        });
    });
    if let Some(e) = error { theme::error_text(ui, e); }
    if let Some(n) = notice { ui.label(theme::muted(n)); }
    ui.add_space(theme::GAP);

    if items.is_empty() {
        empty_state(ui);
        return action; // the header buttons still work on an empty library (Import needs this)
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        let avail = ui.available_width();
        let cols = (((avail + GRID_GAP) / (MIN_CARD_W + GRID_GAP)).floor() as usize).max(1);
        let w = ((avail - GRID_GAP * (cols - 1) as f32) / cols as f32).floor();
        let thumb_h = ((w - 2.0 * CARD_PAD) * 9.0 / 16.0).round();
        let h = CARD_PAD + thumb_h + CARD_PAD + BODY_H + CARD_PAD;
        let rows = items.len().div_ceil(cols);
        let row_h = h + GRID_GAP;

        // Reserve the full height so the scrollbar is right, then draw only the rows that are in view.
        let (area, _) = ui.allocate_exact_size(vec2(avail, rows as f32 * row_h), Sense::hover());
        let first = (viewport.min.y / row_h).floor().max(0.0) as usize;
        let last = ((viewport.max.y / row_h).ceil().max(0.0) as usize).min(rows);
        for row in first..last {
            for col in 0..cols {
                let Some(item) = items.get(row * cols + col) else { break };
                let min = area.min + vec2(col as f32 * (w + GRID_GAP), row as f32 * row_h);
                let rect = Rect::from_min_size(min, vec2(w, h));
                ui.push_id(item.id.as_str(), |ui| item_card(ui, st, item, rect, thumb_h, &mut action));
            }
        }
    });
    action
}

fn empty_state(ui: &mut Ui) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let block = Rect::from_center_size(area.center() - vec2(0.0, 24.0), vec2(380.0, 170.0));
    ui.allocate_new_ui(UiBuilder::new().max_rect(block).layout(Layout::top_down(Align::Center)), |ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        film_icon(ui.painter(), icon.center(), 56.0);
        ui.add_space(theme::PAD);
        theme::section_title(ui, "Nothing saved yet");
        ui.label(theme::muted("Open a file in the Editor and click Save to keep it here."));
    });
}

fn item_card(ui: &mut Ui, st: &mut LibraryViewState, item: &LibraryItem, rect: Rect, thumb_h: f32, action: &mut Option<LibraryAction>) {
    let ctx = ui.ctx().clone();
    let hov = ctx.animate_bool_with_time(ui.id().with("hov"), ui.rect_contains_pointer(rect), theme::mt(theme::ANIM));
    let thumb = Rect::from_min_size(rect.min + vec2(CARD_PAD, CARD_PAD), vec2(rect.width() - 2.0 * CARD_PAD, thumb_h));
    let tex = st.texture(&ctx, item);

    // Card: black, hairline edge that turns cyan under the pointer.
    {
        let p = ui.painter();
        p.rect_filled(rect, CARD_R, theme::BG);
        p.rect_stroke(rect, CARD_R, Stroke::new(1.0_f32, theme::GLASS_EDGE.lerp_to_gamma(theme::CYAN, hov)));
    }

    // Thumbnail: fills the frame (center-cropped) and eases in a little on hover.
    match &tex {
        Some(t) => {
            let ts = t.size_vec2();
            let (ra, ta) = (thumb.width() / thumb.height(), ts.x / ts.y);
            let (uw, uh) = if ta > ra { (ra / ta, 1.0) } else { (1.0, ta / ra) };
            let zoom = 1.0 - 0.05 * hov;
            let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(uw * zoom, uh * zoom));
            egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), ts)).uv(uv).rounding(THUMB_R).paint_at(ui, thumb);
        }
        None => {
            let p = ui.painter();
            p.rect_filled(thumb, THUMB_R, theme::MUTED);
            p.text(thumb.center(), Align2::CENTER_CENTER, "No preview", FontId::proportional(13.0), theme::MUTED_FG);
        }
    }
    {
        let p = ui.painter();
        p.rect_stroke(thumb, THUMB_R, Stroke::new(1.0_f32, theme::BORDER));
        // Kind badge, readable on any image.
        let galley = p.layout_no_wrap(item.kind.label().to_uppercase(), FontId::monospace(11.0), theme::CYAN);
        let badge = Rect::from_min_size(thumb.min + vec2(8.0, 8.0), galley.size() + vec2(12.0, 6.0));
        p.rect_filled(badge, 3.0, Color32::from_black_alpha(190));
        p.galley(badge.center() - galley.size() / 2.0, galley, theme::CYAN);
    }
    // The whole thumbnail opens the item (the Open button below is the explicit, keyboard-friendly way).
    let open = ui.interact(thumb, ui.id().with("open"), Sense::click());
    open.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Open {}", item.name)));
    theme::focus_ring(ui, &open);
    if open.clicked() { *action = Some(LibraryAction::Open(item.id.clone())); }
    open.on_hover_cursor(CursorIcon::PointingHand);

    // Body: fixed height, so rename and delete-confirm swap in without moving anything.
    let body = Rect::from_min_max(
        pos2(rect.left() + CARD_PAD, thumb.bottom() + CARD_PAD),
        pos2(rect.right() - CARD_PAD, rect.bottom() - CARD_PAD),
    );
    ui.allocate_new_ui(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        body_ui(ui, st, item, action);
    });
}

fn body_ui(ui: &mut Ui, st: &mut LibraryViewState, item: &LibraryItem, action: &mut Option<LibraryAction>) {
    if st.renaming.as_ref().is_some_and(|(id, _)| *id == item.id) {
        rename_ui(ui, st, action);
        return;
    }
    if st.confirm_delete.as_deref() == Some(item.id.as_str()) {
        theme::error_text(ui, "Delete this item permanently?");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if danger_button(ui, "Delete").clicked() {
                st.confirm_delete = None;
                *action = Some(LibraryAction::Delete(item.id.clone()));
            }
            if theme::button_w(ui, "Cancel", Kind::Secondary, true, 0.0).clicked() { st.confirm_delete = None; }
        });
        return;
    }

    ui.add(egui::Label::new(RichText::new(&item.name).font(theme::heading_font(15.0)).color(theme::FG)).truncate())
        .on_hover_text(&item.name);
    ui.label(theme::muted(&format!("{} · {}", fmt_date(item.created), fmt_bytes(item.source_bytes))).size(12.5));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if theme::button_w(ui, "Open", Kind::Primary, true, 72.0).clicked() { *action = Some(LibraryAction::Open(item.id.clone())); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, Icon::Delete, "Delete").clicked() {
                st.confirm_delete = Some(item.id.clone());
                st.renaming = None;
            }
            if icon_button(ui, Icon::Rename, "Rename").clicked() {
                st.renaming = Some((item.id.clone(), item.name.clone()));
                st.focus_rename = true;
                st.confirm_delete = None;
            }
            if icon_button(ui, Icon::Download, "Download").clicked() { *action = Some(LibraryAction::Download(item.id.clone())); }
        });
    });
}

fn rename_ui(ui: &mut Ui, st: &mut LibraryViewState, action: &mut Option<LibraryAction>) {
    let (mut commit, mut cancel) = (false, false);
    if let Some((_, buf)) = st.renaming.as_mut() {
        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(ui.available_width()));
        if st.focus_rename { r.request_focus(); st.focus_rename = false; }
        let ok = !buf.trim().is_empty();
        if ok && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { commit = true; }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) { cancel = true; }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if theme::button_w(ui, "Save", Kind::Primary, ok, 0.0).clicked() { commit = true; }
            if theme::button_w(ui, "Cancel", Kind::Secondary, true, 0.0).clicked() { cancel = true; }
        });
    }
    if commit {
        if let Some((id, name)) = st.renaming.take() { *action = Some(LibraryAction::Rename(id, name)); }
    } else if cancel {
        st.renaming = None;
    }
}

// ---- small widgets (local to this screen) ----------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Icon { Download, Rename, Delete }

/// Quiet square icon button: no outline at rest, lights up on hover (red for Delete). Always has a label
/// for screen readers and a tooltip for everyone else.
fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(theme::HIT, theme::HIT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), theme::mt(theme::ANIM));
    let hot = if icon == Icon::Delete { theme::DESTRUCTIVE_TEXT } else { theme::CYAN };
    let col = theme::MUTED_FG.lerp_to_gamma(hot, hv);
    let p = ui.painter();
    p.rect_filled(rect, theme::BTN_RADIUS, theme::SURFACE_HI.gamma_multiply(hv));
    if hv > 0.01 { p.rect_stroke(rect, theme::BTN_RADIUS, Stroke::new(1.0_f32, theme::BORDER_STRONG.lerp_to_gamma(hot, hv))); }
    let (c, s) = (rect.center(), Stroke::new(1.6_f32, col));
    match icon {
        Icon::Download => {
            p.line_segment([c + vec2(0.0, -6.0), c + vec2(0.0, 3.0)], s);
            p.add(Shape::line(vec![c + vec2(-4.0, -1.0), c + vec2(0.0, 3.0), c + vec2(4.0, -1.0)], s));
            p.add(Shape::line(vec![c + vec2(-6.0, 3.0), c + vec2(-6.0, 7.0), c + vec2(6.0, 7.0), c + vec2(6.0, 3.0)], s));
        }
        Icon::Rename => {
            p.line_segment([c + vec2(-5.0, 4.0), c + vec2(4.0, -5.0)], Stroke::new(3.0_f32, col));
            p.line_segment([c + vec2(-6.0, 7.5), c + vec2(6.0, 7.5)], s);
        }
        Icon::Delete => {
            p.line_segment([c + vec2(-6.0, -4.0), c + vec2(6.0, -4.0)], s);
            p.add(Shape::line(vec![c + vec2(-2.0, -4.0), c + vec2(-2.0, -6.5), c + vec2(2.0, -6.5), c + vec2(2.0, -4.0)], s));
            p.add(Shape::line(vec![c + vec2(-4.5, -4.0), c + vec2(-3.5, 6.5), c + vec2(3.5, 6.5), c + vec2(4.5, -4.0)], s));
        }
    }
    theme::focus_ring(ui, &resp);
    resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

/// Red-outlined button for the final "yes, delete" step.
fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, theme::HIT), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), theme::mt(theme::ANIM));
    let p = ui.painter();
    p.rect_filled(rect, theme::BTN_RADIUS, theme::DESTRUCTIVE.gamma_multiply(0.12 + 0.20 * hv));
    p.rect_stroke(rect, theme::BTN_RADIUS, Stroke::new(1.0_f32, theme::DESTRUCTIVE_TEXT));
    p.galley(rect.center() - galley.size() / 2.0, galley, theme::DESTRUCTIVE_TEXT);
    theme::focus_ring(ui, &resp);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A film-frame outline with a cyan play mark: the empty-state picture.
fn film_icon(p: &Painter, c: Pos2, size: f32) {
    p.rect_stroke(Rect::from_center_size(c, vec2(size, size * 0.72)), 8.0, Stroke::new(1.5_f32, theme::BORDER_STRONG));
    let s = size * 0.14;
    p.add(Shape::convex_polygon(
        vec![c + vec2(-s * 0.7, -s), c + vec2(-s * 0.7, s), c + vec2(s * 1.1, 0.0)],
        theme::CYAN,
        Stroke::NONE,
    ));
}

/// Unix seconds -> "YYYY-MM-DD" (UTC), no date crate (civil-from-days algorithm).
pub fn fmt_date(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}")
}

fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    let f = b as f64;
    if f < KB { format!("{b} B") }
    else if f < KB * KB { format!("{:.0} KB", f / KB) }
    else if f < KB * KB * KB { format!("{:.1} MB", f / (KB * KB)) }
    else { format!("{:.2} GB", f / (KB * KB * KB)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(fmt_date(0), "1970-01-01");
        assert_eq!(fmt_date(951_782_400), "2000-02-29");
        assert_eq!(fmt_date(1_798_156_800), "2026-12-25");
    }

    #[test]
    fn sizes() {
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}
