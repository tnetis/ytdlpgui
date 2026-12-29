#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod downloader;

use app::YtDlpApp;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ytdlpgui")
            .with_inner_size([780.0, 700.0])
            .with_min_inner_size([640.0, 560.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "ytdlpgui",
        options,
        Box::new(|cc| Ok(Box::new(YtDlpApp::new(cc)))),
    )
}
