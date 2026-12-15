//! Cosmos 7.1 — desktop application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod tabs;
mod testlab;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 780.0]).with_min_inner_size([920.0, 620.0]).with_title("Cosmos 7.1"),
        ..Default::default()
    };
    eframe::run_native("Cosmos 7.1", options, Box::new(|cc| Ok(Box::new(app::CosmosApp::new(cc)))))
}
