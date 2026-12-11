mod app;
mod bookmarks;
mod compress;
mod config;
mod dnd_out;
mod fsx;
mod icons;
mod ipc;
mod search;
mod theme;
mod thumbs;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    // Already running? Hand the path to that instance and exit.
    if ipc::forward(arg.as_deref()) {
        return Ok(());
    }
    let start = arg.map(PathBuf::from).filter(|p| p.is_dir());
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([640.0, 420.0])
            .with_title("Edots Files")
            .with_app_id("edots-fm"),
        ..Default::default()
    };
    let r = eframe::run_native("Edots Files", opts, Box::new(move |cc| Ok(Box::new(app::App::new(cc, start)))));
    ipc::cleanup();
    r
}
