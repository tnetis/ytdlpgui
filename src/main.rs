#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod downloader;
mod settings;
mod updater;

use app::YtDlpApp;
use settings::AppSettings;

fn main() {
    if let Err(err) = run() {
        show_startup_error(&err);
        std::process::exit(1);
    }
}

fn run() -> eframe::Result {
    let settings = AppSettings::load();
    let window_size = settings.window_size().unwrap_or([780.0, 740.0]);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ytdlp-gui")
            .with_inner_size(window_size)
            .with_min_inner_size([640.0, 640.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "ytdlp-gui",
        options,
        Box::new(move |cc| Ok(Box::new(YtDlpApp::new(cc, settings)))),
    )
}

fn show_startup_error(err: &eframe::Error) {
    let message = format!("No se pudo iniciar ytdlp-gui:\n{err}");
    eprintln!("{message}");
    show_native_error(&message);
}

#[cfg(windows)]
fn show_native_error(message: &str) {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            box_type: u32,
        ) -> i32;
    }

    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;

    let text: Vec<u16> = std::ffi::OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let caption: Vec<u16> = "ytdlp-gui"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: both strings are null-terminated and live for the duration of the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_native_error(_message: &str) {}
