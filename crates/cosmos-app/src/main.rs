//! Cosmos 7.1 — desktop application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod home;
mod kit;
mod system;
mod tabs;
mod testlab;
mod theme;
mod tray;
mod widgets;
mod winvol;

use std::sync::Arc;

use eframe::egui;

fn main() -> eframe::Result {
    let background = std::env::args().any(|a| a == system::BACKGROUND_FLAG);
    // one Cosmos at a time: a second launch just brings the running one to the front
    let Some(instance) = system::claim() else { return Ok(()) };
    let instance = Arc::new(instance);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 840.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("Cosmos 7.1")
            // Cosmos draws its own title bar and window controls
            .with_decorations(false)
            .with_icon(tray::window_icon())
            // log-on start: stay in the tray (needs the eframe patch in vendor/eframe)
            .with_visible(!background),
        ..Default::default()
    };
    eframe::run_native("Cosmos 7.1", options, Box::new(move |cc| Ok(Box::new(app::CosmosApp::new(cc, background, Some(instance))))))
}
