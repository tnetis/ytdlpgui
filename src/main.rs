#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod downloader;

use app::YtDlpApp;

fn main() {
    if let Err(err) = run() {
        show_startup_error(&err);
        std::process::exit(1);
    }
}

fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ytdlp-gui")
            .with_inner_size([780.0, 700.0])
            .with_min_inner_size([640.0, 560.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "ytdlp-gui",
        options,
        Box::new(|cc| Ok(Box::new(YtDlpApp::new(cc)))),
    )
}

fn show_startup_error(err: &eframe::Error) {
    let message = format!("No se pudo iniciar ytdlp-gui:\n{err}");
    eprintln!("{message}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("ytdlp-gui")
        .set_description(message)
        .show();
}
