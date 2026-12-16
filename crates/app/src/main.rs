//! RocketCraft: design a solid motor, put it in a rocket, fly it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod chrome;
mod doc;
mod icons;
mod render;
mod scene;
#[cfg(test)]
mod tests;
mod theme;
mod ui_flight;
mod ui_motor;
mod ui_rocket;
mod update;
mod view;

use eframe::egui;

/// Rendered from `assets/icon.svg`.
pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("the embedded icon is a valid PNG")
}

fn main() -> eframe::Result {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RocketCraft")
        .with_app_id("rocketcraft")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1080.0, 680.0])
        .with_icon(icon());
    if cfg!(target_os = "macos") {
        // The title bar belongs to the app; the traffic lights stay native.
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "RocketCraft",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let mut app = app::App::new(&files);
            app.watch_releases();
            Ok(Box::new(app))
        }),
    )
}
