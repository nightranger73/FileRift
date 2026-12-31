#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editor;
mod icons;
mod props_ui;
mod rename_ui;
mod search_ui;
mod settings;
mod theme;
mod viewer;

use app::FileRiftApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FileRift")
            .with_app_id("filerift")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([880.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "FileRift",
        options,
        Box::new(|cc| Ok(Box::new(FileRiftApp::new(cc)))),
    )
}
