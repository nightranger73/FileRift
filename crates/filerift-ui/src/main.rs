#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editor;
mod icons;
mod props_ui;
mod rename_ui;
mod search_ui;
mod settings;
mod single_instance;
mod theme;
mod viewer;

use app::FileRiftApp;
use settings::AppSettings;
use single_instance::SingleInstanceGuard;

fn main() -> eframe::Result<()> {
    let initial_settings = AppSettings::load();
    let instance_guard = if initial_settings.single_instance {
        match SingleInstanceGuard::try_acquire() {
            Some(guard) => Some(guard),
            None => return Ok(()),
        }
    } else {
        None
    };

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
        Box::new(move |cc| Ok(Box::new(FileRiftApp::new(cc, instance_guard)))),
    )
}
