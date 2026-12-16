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
mod view;

use eframe::egui;

fn icon() -> egui::IconData {
    // A rocket silhouette over its flame, drawn pixel by pixel.
    const N: usize = 128;
    let mut rgba = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (u, v) = ((x as f32 + 0.5) / N as f32 * 2.0 - 1.0, (y as f32 + 0.5) / N as f32 * 2.0 - 1.0);
            let corner = (u.abs() - 0.62).max(0.0).hypot((v.abs() - 0.62).max(0.0));
            let body = if v < -0.25 { 0.24 * (1.0 - ((-0.25 - v) / 0.5).powi(2)).max(0.0).sqrt() } else { 0.24 };
            let fin = (0.0..0.42).contains(&v) && u.abs() < 0.24 + (v * 0.7).max(0.0);
            let c = if corner > 0.36 {
                [0, 0, 0, 0]
            } else if v > -0.75 && v < 0.42 && u.abs() < body {
                [232, 234, 236, 255]
            } else if fin {
                [240, 124, 62, 255]
            } else if (0.46..0.8).contains(&v) && u.abs() < 0.17 * (1.0 - (v - 0.46) / 0.34) {
                [250, 190, 90, 255]
            } else {
                [30, 33, 37, 255]
            };
            rgba.extend(c);
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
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
            Ok(Box::new(app::App::new(&files)))
        }),
    )
}
