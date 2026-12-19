// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod convert;
mod render;
mod settings;
mod theme;
mod ui;
mod video;
mod worker;
mod export;
mod text;
mod script;
mod library;


use eframe::egui;

fn main() -> eframe::Result {
    let settings = settings::Settings::load();
    let w = settings.window;

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ASCII Wallpaper Maker")
        .with_inner_size([w.w, w.h])
        .with_min_inner_size([settings::MIN_WIN_W, settings::MIN_WIN_H]);

    // Only restore the position if it looks sane (a minimized Windows window
    // reports x/y around -32000, which would open the app off-screen).
    if let (Some(x), Some(y)) = (w.x, w.y) {
        if x > -200.0 && y > -50.0 && x < 8000.0 && y < 5000.0 {
            viewport = viewport.with_position([x, y]);
        }
    }

    eframe::run_native(
        "ASCII Wallpaper Maker",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::App::new(settings, cc.egui_ctx.clone())))
        }),
    )
}
