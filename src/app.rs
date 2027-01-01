use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

use egui::{Align, Color32, CornerRadius, Layout, RichText, Stroke, Vec2};

use crate::downloader::{
    default_output_dir, find_ytdlp, is_valid_url, managed_ytdlp_path, normalize_path_input,
    normalize_playlist_range, open_folder, start_download, CookiesSource, DownloadRequest,
    FormatPreset, WorkerEvent,
};
use crate::settings::AppSettings;
use crate::updater::{self, UpdateEvent};

const BG: Color32 = Color32::from_rgb(15, 17, 21);
const SURFACE: Color32 = Color32::from_rgb(22, 25, 30);
const LOG_BG: Color32 = Color32::from_rgb(10, 12, 15);
const BORDER: Color32 = Color32::from_rgb(44, 49, 59);
const TEXT: Color32 = Color32::from_rgb(232, 235, 242);
const MUTED: Color32 = Color32::from_rgb(138, 147, 164);
const ACCENT: Color32 = Color32::from_rgb(180, 227, 86);
const ACCENT_HOVER: Color32 = Color32::from_rgb(196, 237, 112);
const ACCENT_ACTIVE: Color32 = Color32::from_rgb(164, 210, 72);
const ACCENT_TEXT: Color32 = Color32::from_rgb(16, 24, 8);
const PLACEHOLDER_HINT_COLOR: Color32 = Color32::from_rgb(163, 177, 203);
const ERROR: Color32 = Color32::from_rgb(238, 112, 112);
const SUCCESS: Color32 = Color32::from_rgb(100, 196, 137);
const WARN: Color32 = Color32::from_rgb(225, 178, 92);
const LOG_TEXT: Color32 = Color32::from_rgb(196, 204, 218);

const LABEL_WIDTH: f32 = 120.0;
const CONTROL_HEIGHT: f32 = 32.0;
const SECTION_SPACE: f32 = 12.0;
const LABEL_FONT_SIZE: f32 = 13.0;
const HINT_FONT_SIZE: f32 = 12.0;
const MAX_LOG_ENTRIES: usize = 1_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Running,
    Success,
    Error,
    Cancelled,
}

struct LogEntry {
    text: String,
    is_error: bool,
}

pub struct YtDlpApp {
    url: String,
    format: FormatPreset,
    playlist_mode: bool,
    playlist_range: String,
    cookies_source: CookiesSource,
    cookies_file: String,
    output_dir: String,
    ytdlp: Option<PathBuf>,
    phase: Phase,
    status: String,
    progress: f32,
    overall_progress: f32,
    playlist_item: Option<u32>,
    playlist_total: Option<u32>,
    speed: Option<String>,
    eta: Option<String>,
    log: VecDeque<LogEntry>,
    log_truncated: bool,
    receiver: Option<Receiver<WorkerEvent>>,
    worker: Option<JoinHandle<()>>,
    cancel: Option<Arc<AtomicBool>>,
    cancel_requested: bool,
    last_window_size: Option<[f32; 2]>,
    settings_open: bool,
    ytdlp_version: Option<String>,
    version_checking: bool,
    updating: bool,
    update_progress: Option<f32>,
    update_status: String,
    update_error: bool,
    update_rx: Option<Receiver<UpdateEvent>>,
    update_worker: Option<JoinHandle<()>>,
}

impl YtDlpApp {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: AppSettings) -> Self {
        configure_style(&cc.egui_ctx);
        let window_size = settings.window_size();
        let output_dir = settings
            .output_dir
            .clone()
            .filter(|dir| !dir.trim().is_empty())
            .unwrap_or_else(|| default_output_dir().to_string_lossy().into_owned());

        Self {
            url: String::new(),
            format: settings.format,
            playlist_mode: settings.playlist_mode,
            playlist_range: settings.playlist_range,
            cookies_source: settings.cookies_source,
            cookies_file: settings.cookies_file,
            output_dir,
            ytdlp: find_ytdlp(),
            phase: Phase::Idle,
            status: String::new(),
            progress: 0.0,
            overall_progress: 0.0,
            playlist_item: None,
            playlist_total: None,
            speed: None,
            eta: None,
            log: VecDeque::new(),
            log_truncated: false,
            receiver: None,
            worker: None,
            cancel: None,
            cancel_requested: false,
            last_window_size: window_size,
            settings_open: false,
            ytdlp_version: None,
            version_checking: false,
            updating: false,
            update_progress: None,
            update_status: String::new(),
            update_error: false,
            update_rx: None,
            update_worker: None,
        }
    }

    fn poll_updates(&mut self) {
        let mut events = Vec::new();
        let mut disconnected = false;

        if let Some(receiver) = &self.update_rx {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        let mut finished = false;
        for event in events {
            match event {
                UpdateEvent::Status(message) => {
                    self.update_status = message;
                }
                UpdateEvent::Progress(fraction) => {
                    self.update_progress = Some(fraction.clamp(0.0, 1.0));
                }
                UpdateEvent::Finished {
                    success,
                    changed,
                    version,
                    message,
                } => {
                    finished = true;
                    if let Some(version) = version {
                        self.ytdlp_version = Some(version);
                    }

                    if self.updating {
                        self.updating = false;
                        self.update_progress = None;
                        self.update_error = !success;
                        if !message.is_empty() {
                            self.update_status = message;
                        }
                        if success && changed {
                            self.ytdlp = None;
                            self.ytdlp = find_ytdlp();
                        }
                    } else if self.version_checking {
                        self.version_checking = false;
                        if !message.is_empty() {
                            self.update_error = !success;
                            self.update_status = message;
                        }
                    }
                }
            }
        }

        if disconnected && (self.updating || self.version_checking) && !finished {
            if self.updating {
                self.updating = false;
                self.update_progress = None;
                self.update_error = true;
                self.update_status = "El actualizador se interrumpió inesperadamente.".to_owned();
            } else {
                self.version_checking = false;
            }
            finished = true;
        }

        if finished {
            if let Some(worker) = self.update_worker.take() {
                let _ = worker.join();
            }
            self.update_rx = None;
        }
    }

    fn start_version_check(&mut self) {
        if self.version_checking || self.updating || self.update_worker.is_some() {
            return;
        }
        if self.ytdlp.is_none() {
            self.ytdlp = find_ytdlp();
        }
        let program = self.ytdlp.clone();
        let Some(program) = program else {
            self.ytdlp_version = None;
            return;
        };

        let (sender, receiver) = mpsc::channel();
        let worker = updater::spawn_version_check(Some(program), sender);
        self.version_checking = true;
        self.update_rx = Some(receiver);
        self.update_worker = Some(worker);
    }

    fn start_update(&mut self) {
        if self.updating
            || self.version_checking
            || self.phase == Phase::Running
            || self.update_worker.is_some()
        {
            return;
        }

        let Some(target) = managed_ytdlp_path() else {
            self.update_error = true;
            self.update_status =
                "No se pudo determinar la carpeta de instalación de yt-dlp.".to_owned();
            return;
        };

        if self.ytdlp.is_none() {
            self.ytdlp = find_ytdlp();
        }
        let active_program = self.ytdlp.clone();
        let (sender, receiver) = mpsc::channel();
        let worker = updater::spawn_update(target, active_program, sender);

        self.updating = true;
        self.update_progress = None;
        self.update_status = "Buscando la última versión de yt-dlp...".to_owned();
        self.update_error = false;
        self.update_rx = Some(receiver);
        self.update_worker = Some(worker);
    }

    fn save_settings(&self) {
        AppSettings {
            output_dir: Some(self.output_dir.clone()),
            format: self.format,
            playlist_mode: self.playlist_mode,
            playlist_range: self.playlist_range.clone(),
            cookies_source: self.cookies_source,
            cookies_file: self.cookies_file.clone(),
            window_width: self.last_window_size.map(|size| size[0]),
            window_height: self.last_window_size.map(|size| size[1]),
        }
        .save();
    }

    fn poll_events(&mut self) {
        let mut events = Vec::new();
        let mut disconnected = false;

        if let Some(receiver) = &self.receiver {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        let mut finished = false;

        for event in events {
            match event {
                WorkerEvent::Log { text, is_error } => self.push_log(text, is_error),
                WorkerEvent::Stage(stage) => {
                    if self.phase == Phase::Running && self.playlist_total.is_none() {
                        self.status = if stage > 1 {
                            format!("Descargando (archivo {stage})...")
                        } else {
                            "Descargando...".to_owned()
                        };
                    }
                }
                WorkerEvent::PlaylistItem { index, total } => {
                    if self.phase == Phase::Running && self.playlist_mode {
                        self.playlist_item = Some(index);
                        self.playlist_total = Some(total);
                        self.status = format!("Descargando (elemento {index} de {total})...");
                        if total > 0 {
                            let base = (index.saturating_sub(1) as f32) / (total as f32);
                            self.overall_progress = self.overall_progress.max(base);
                        }
                    }
                }
                WorkerEvent::Progress {
                    fraction,
                    speed,
                    eta,
                } => {
                    if self.phase == Phase::Running {
                        self.progress = fraction.clamp(0.0, 1.0);
                        self.speed = speed;
                        self.eta = eta;
                        if self.playlist_mode {
                            if let (Some(index), Some(total)) =
                                (self.playlist_item, self.playlist_total)
                            {
                                if total > 0 {
                                    let overall = ((index.saturating_sub(1) as f32
                                        + self.progress)
                                        / total as f32)
                                        .clamp(0.0, 1.0);
                                    self.overall_progress = self.overall_progress.max(overall);
                                }
                            }
                        }
                    }
                }
                WorkerEvent::Finished {
                    success,
                    cancelled,
                    message,
                } => {
                    finished = true;
                    self.speed = None;
                    self.eta = None;
                    if success {
                        self.phase = Phase::Success;
                        self.progress = 1.0;
                        if self.playlist_mode && self.playlist_total.is_some() {
                            self.overall_progress = 1.0;
                        }
                        self.push_log(message.clone(), false);
                    } else if cancelled {
                        self.phase = Phase::Cancelled;
                    } else {
                        self.phase = Phase::Error;
                    }
                    self.status = message;
                }
            }
        }

        if disconnected && self.phase == Phase::Running && !finished {
            self.phase = Phase::Error;
            self.status = "La descarga se interrumpió.".to_owned();
            self.push_log(self.status.clone(), true);
            finished = true;
        }

        if finished {
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            self.receiver = None;
            self.cancel = None;
            self.cancel_requested = false;
        }
    }

    fn push_log(&mut self, text: String, is_error: bool) {
        if self.log.len() >= MAX_LOG_ENTRIES {
            self.log.pop_front();
            self.log_truncated = true;
        }
        self.log.push_back(LogEntry { text, is_error });
    }

    fn start_download(&mut self) {
        let url = self.url.trim().to_owned();
        if !is_valid_url(&url) {
            self.fail_before_start(
                "Escribe una URL válida que empiece con http:// o https://.",
            );
            return;
        }

        let playlist_range = if self.playlist_mode {
            match normalize_playlist_range(&self.playlist_range) {
                Ok(range) => range,
                Err(()) => {
                    self.fail_before_start(
                        "Rango de playlist inválido. Usa por ejemplo 1-10 o 1,3,5.",
                    );
                    return;
                }
            }
        } else {
            None
        };

        let cookies_file = if self.cookies_source == CookiesSource::File {
            let path = normalize_path_input(&self.cookies_file);
            if path.as_os_str().is_empty() || !path.is_file() {
                self.fail_before_start("Elige un archivo cookies.txt válido.");
                return;
            }
            self.cookies_file = path.to_string_lossy().into_owned();
            Some(path)
        } else {
            None
        };

        let output_dir = normalize_path_input(&self.output_dir);
        if output_dir.as_os_str().is_empty() {
            self.fail_before_start("Elige una carpeta de destino.");
            return;
        }
        if output_dir.exists() && !output_dir.is_dir() {
            self.fail_before_start("La ruta de destino no es una carpeta.");
            return;
        }

        if self.ytdlp.is_none() {
            self.ytdlp = find_ytdlp();
        }

        let Some(program) = self.ytdlp.clone() else {
            self.fail_before_start(
                "No se encontró yt-dlp. Coloca yt-dlp junto a la app o instálalo en el PATH.",
            );
            return;
        };

        self.output_dir = output_dir.to_string_lossy().into_owned();
        let request = DownloadRequest {
            program,
            url,
            output_dir,
            format: self.format,
            playlist: self.playlist_mode,
            playlist_range,
            cookies_source: self.cookies_source,
            cookies_file,
        };

        self.log.clear();
        self.log_truncated = false;
        self.progress = 0.0;
        self.overall_progress = 0.0;
        self.playlist_item = None;
        self.playlist_total = None;
        self.speed = None;
        self.eta = None;
        self.phase = Phase::Running;
        self.status = "Descargando...".to_owned();
        self.cancel_requested = false;

        self.push_log(format!("Carpeta: {}", request.output_dir.display()), false);
        self.push_log(format!("Formato: {}", request.format.label()), false);
        let playlist_description = if request.playlist {
            match &request.playlist_range {
                Some(range) => format!("completa (rango {range})"),
                None => "completa".to_owned(),
            }
        } else {
            "solo un video".to_owned()
        };
        self.push_log(format!("Playlist: {playlist_description}"), false);
        if request.cookies_source != CookiesSource::None {
            self.push_log(
                format!("Cookies: {}", request.cookies_source.label()),
                false,
            );
        }
        self.push_log(format!("URL: {}", request.url), false);
        self.push_log(String::new(), false);

        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let worker = start_download(request, sender, cancel.clone());

        self.cancel = Some(cancel);
        self.receiver = Some(receiver);
        self.worker = Some(worker);
        self.save_settings();
    }

    fn fail_before_start(&mut self, message: &str) {
        self.phase = Phase::Error;
        self.progress = 0.0;
        self.overall_progress = 0.0;
        self.playlist_item = None;
        self.playlist_total = None;
        self.speed = None;
        self.eta = None;
        self.cancel_requested = false;
        self.status = message.to_owned();
        self.log.clear();
        self.log_truncated = false;
        self.push_log(message.to_owned(), true);
    }

    fn export_log(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Exportar registro")
            .set_file_name("ytdlp-gui-registro.txt")
            .add_filter("Archivo de texto", &["txt"])
            .save_file()
        else {
            return;
        };

        let mut content = String::from("ytdlp-gui - registro\n\n");
        if self.log_truncated {
            content.push_str(&format!(
                "(registro truncado a las últimas {MAX_LOG_ENTRIES} líneas)\n\n"
            ));
        }
        for entry in &self.log {
            content.push_str(&entry.text);
            content.push('\n');
        }

        match fs::write(&path, content) {
            Ok(()) => self.push_log(
                format!("Registro exportado en {}", path.display()),
                false,
            ),
            Err(err) => self.push_log(format!("No se pudo exportar el registro: {err}"), true),
        }
    }

    fn open_output_folder(&mut self) {
        let dir = normalize_path_input(&self.output_dir);
        if dir.as_os_str().is_empty() {
            return;
        }
        if dir.exists() && !dir.is_dir() {
            self.push_log("La ruta de destino no es una carpeta.".to_owned(), true);
            return;
        }

        let result = fs::create_dir_all(&dir)
            .map_err(|err| err.to_string())
            .and_then(|_| open_folder(&dir).map_err(|err| err.to_string()));

        if let Err(err) = result {
            self.push_log(format!("No se pudo abrir la carpeta: {err}"), true);
        }
    }

    fn render_header(&mut self, ui: &mut egui::Ui) {
        let mut toggle_settings = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("ytdlp-gui").font(medium_font(22.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if gear_button(ui).clicked() {
                    toggle_settings = true;
                }
                if self.ytdlp.is_none() {
                    ui.label(
                        RichText::new("yt-dlp no encontrado")
                            .size(12.0)
                            .color(WARN),
                    )
                    .on_hover_text("Coloca yt-dlp junto a la app o instálalo en el PATH.");
                }
            });
        });

        if toggle_settings {
            self.settings_open = !self.settings_open;
            if self.settings_open {
                self.start_version_check();
            }
        }
    }

    fn render_form(&mut self, ui: &mut egui::Ui, running: bool) {
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                let control_width = (ui.available_width()
                    - LABEL_WIDTH
                    - ui.spacing().item_spacing.x)
                    .max(160.0);

                ui.horizontal(|ui| {
                    form_label(ui, "URL del video");
                    text_field_with_menu(
                        ui,
                        &mut self.url,
                        "https://...",
                        control_width,
                        !running,
                    );
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    form_label(ui, "Formato");
                    ui.add_enabled_ui(!running, |ui| {
                        egui::ComboBox::from_id_salt("format_preset")
                            .selected_text(self.format.label())
                            .width(control_width)
                            .show_ui(ui, |ui| {
                                for preset in FormatPreset::ALL {
                                    ui.selectable_value(&mut self.format, preset, preset.label());
                                }
                            });
                    });
                });

                ui.horizontal(|ui| {
                    ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
                    ui.label(
                        RichText::new("Video y MP3 requieren ffmpeg.")
                            .size(HINT_FONT_SIZE)
                            .color(MUTED),
                    );
                });

                ui.horizontal(|ui| {
                    form_label(ui, "Playlist");
                    ui.add_enabled(
                        !running,
                        egui::Checkbox::new(
                            &mut self.playlist_mode,
                            RichText::new("Descargar completa").size(13.0).color(TEXT),
                        ),
                    )
                    .on_hover_text("Si la URL pertenece a una lista, descarga todos sus videos.");
                    ui.label(RichText::new("Rango").size(LABEL_FONT_SIZE).color(MUTED));
                    text_field_with_menu(
                        ui,
                        &mut self.playlist_range,
                        "1-10, 1,3,5",
                        160.0,
                        !running && self.playlist_mode,
                    )
                    .on_hover_text("Opcional. Vacío descarga toda la playlist.");
                });

                ui.horizontal(|ui| {
                    form_label(ui, "Cookies");
                    ui.add_enabled_ui(!running, |ui| {
                        egui::ComboBox::from_id_salt("cookies_source")
                            .selected_text(self.cookies_source.label())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for source in CookiesSource::ALL {
                                    ui.selectable_value(
                                        &mut self.cookies_source,
                                        source,
                                        source.label(),
                                    );
                                }
                            });
                    });

                    if self.cookies_source == CookiesSource::File {
                        let pick = ui.add_enabled(
                            !running,
                            egui::Button::new("Elegir archivo")
                                .min_size(Vec2::new(120.0, CONTROL_HEIGHT)),
                        );
                        if pick.clicked() {
                            let mut dialog = rfd::FileDialog::new()
                                .set_title("Archivo de cookies")
                                .add_filter("Cookies", &["txt"]);
                            let current = normalize_path_input(&self.cookies_file);
                            if let Some(parent) = current.parent() {
                                if parent.is_dir() {
                                    dialog = dialog.set_directory(parent);
                                }
                            }
                            if let Some(file) = dialog.pick_file() {
                                self.cookies_file = file.to_string_lossy().into_owned();
                            }
                        }
                        let file_name = if self.cookies_file.trim().is_empty() {
                            "Sin archivo".to_owned()
                        } else {
                            normalize_path_input(&self.cookies_file)
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| self.cookies_file.clone())
                        };
                        let file_color = if self.cookies_file.trim().is_empty() {
                            MUTED
                        } else {
                            TEXT
                        };
                        ui.label(RichText::new(file_name).size(12.0).color(file_color))
                            .on_hover_text(self.cookies_file.clone());
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    form_label(ui, "Carpeta de destino");

                    let button_width = 120.0;
                    let spacing = ui.spacing().item_spacing.x;
                    let field_width = (control_width
                        - spacing
                        - button_width * 2.0
                        - spacing * 2.0)
                        .max(120.0);

                    text_field_with_menu(
                        ui,
                        &mut self.output_dir,
                        "",
                        field_width,
                        !running,
                    );

                    let pick = ui.add_enabled(
                        !running,
                        egui::Button::new("Elegir carpeta")
                            .min_size(Vec2::new(button_width, CONTROL_HEIGHT)),
                    );
                    if pick.clicked() {
                        let mut dialog = rfd::FileDialog::new().set_title("Carpeta de destino");
                        let current = normalize_path_input(&self.output_dir);
                        if current.is_dir() {
                            dialog = dialog.set_directory(current);
                        }
                        if let Some(folder) = dialog.pick_folder() {
                            self.output_dir = folder.to_string_lossy().into_owned();
                        }
                    }

                    let can_open = !self.output_dir.trim().is_empty();
                    let open = ui.add_enabled(
                        can_open,
                        egui::Button::new("Abrir carpeta")
                            .min_size(Vec2::new(button_width, CONTROL_HEIGHT)),
                    );
                    if open.clicked() {
                        self.open_output_folder();
                    }
                });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), CONTROL_HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.set_min_height(CONTROL_HEIGHT);

                        if running {
                            if accent_button(ui, "Cancelar", !self.cancel_requested).clicked() {
                                if let Some(cancel) = &self.cancel {
                                    cancel.store(true, Ordering::SeqCst);
                                }
                                self.cancel_requested = true;
                                self.status = "Cancelando descarga...".to_owned();
                            }
                        } else if accent_button(ui, "Descargar", !self.updating).clicked() {
                            self.start_download();
                        }
                    },
                );
            });
    }

    fn render_progress(&self, ui: &mut egui::Ui) {
        let color = match self.phase {
            Phase::Idle => MUTED,
            Phase::Running => TEXT,
            Phase::Success => SUCCESS,
            Phase::Error => ERROR,
            Phase::Cancelled => WARN,
        };

        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 18.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(18.0);

                if !self.status.is_empty() {
                    ui.label(RichText::new(&self.status).size(13.0).color(color));
                }

                if self.phase == Phase::Running && self.progress > 0.0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", self.progress * 100.0))
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
                }
            },
        );

        if self.phase == Phase::Running {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 16.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(16.0);
                    if let Some(speed) = &self.speed {
                        ui.label(RichText::new(speed).size(12.0).color(MUTED));
                    }
                    if let Some(eta) = &self.eta {
                        ui.label(RichText::new(eta).size(12.0).color(MUTED));
                    }
                },
            );
        }

        if self.progress > 0.0 || self.phase == Phase::Running {
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(self.progress.clamp(0.0, 1.0))
                    .desired_width(ui.available_width())
                    .desired_height(12.0)
                    .fill(ACCENT)
                    .corner_radius(CornerRadius::same(0)),
            );
        }

        if self.playlist_mode && self.playlist_total.unwrap_or(0) > 1 {
            let total = self.playlist_total.unwrap_or(0);
            let overall = if self.phase == Phase::Success {
                1.0
            } else {
                self.overall_progress.clamp(0.0, 1.0)
            };
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 16.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(16.0);
                    let label = if let Some(index) = self.playlist_item {
                        format!("Total playlist ({index} de {total})")
                    } else {
                        format!("Total playlist ({total} elementos)")
                    };
                    ui.label(RichText::new(label).size(12.0).color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0}%", overall * 100.0))
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
                },
            );
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(overall)
                    .desired_width(ui.available_width())
                    .desired_height(6.0)
                    .fill(ACCENT)
                    .corner_radius(CornerRadius::same(0)),
            );
        }
    }

    fn render_log(&mut self, ui: &mut egui::Ui, running: bool) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Registro").size(13.0).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_clear = !running && !self.log.is_empty();
                if ui
                    .add_enabled(can_clear, egui::Button::new("Limpiar"))
                    .clicked()
                {
                    self.log.clear();
                    self.log_truncated = false;
                }

                let can_export = !self.log.is_empty();
                if ui
                    .add_enabled(can_export, egui::Button::new("Exportar registro"))
                    .clicked()
                {
                    self.export_log();
                }
            });
        });

        let inner_height = (ui.available_height() - 24.0).max(96.0);
        egui::Frame::NONE
            .fill(LOG_BG)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(inner_height);

                egui::ScrollArea::vertical()
                    .id_salt("log_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .max_height(inner_height)
                    .show(ui, |ui| {
                        if self.log.is_empty() {
                            ui.label(RichText::new("Sin actividad.").size(12.0).color(MUTED));
                        } else {
                            for entry in &self.log {
                                if entry.text.is_empty() {
                                    ui.add_space(4.0);
                                    continue;
                                }

                                let color = if entry.is_error { ERROR } else { LOG_TEXT };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.text)
                                            .monospace()
                                            .size(12.0)
                                            .color(color),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            }
                        }
                    });
            });
    }

    fn render_settings(&mut self, ctx: &egui::Context) {
        let download_running = self.phase == Phase::Running;
        let can_update = !download_running
            && !self.updating
            && !self.version_checking
            && self.update_worker.is_none();
        let mut request_update = false;
        let mut close_requested = false;
        let window_width = 440.0;

        egui::Window::new("Ajustes")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(window_width)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::ZERO)
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(120),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(window_width);

                egui::Frame::NONE
                    .fill(Color32::from_rgb(10, 11, 13))
                    .corner_radius(CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 32.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_min_height(32.0);
                                ui.label(RichText::new("Ajustes").size(13.0).color(TEXT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if window_close_button(ui).clicked() {
                                        close_requested = true;
                                    }
                                });
                            },
                        );
                    });

                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 14,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        ui.set_width(window_width - 32.0);
                        ui.label(RichText::new("yt-dlp").font(medium_font(15.0)).color(TEXT));
                        ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Versión instalada:").size(13.0).color(MUTED));
                let version = self.ytdlp_version.as_deref().unwrap_or("Desconocida");
                ui.label(RichText::new(version).size(13.0).color(TEXT));
            });

            if self.version_checking && !self.updating {
                ui.label(RichText::new("Comprobando versión...").size(12.0).color(MUTED));
            }

            if let Some(target) = managed_ytdlp_path() {
                ui.label(RichText::new("Copia administrada:").size(12.0).color(MUTED));
                ui.label(
                    RichText::new(target.display().to_string())
                        .size(12.0)
                        .monospace()
                        .color(MUTED),
                );
            }

            ui.add_space(10.0);

            let button_label = if self.updating {
                "Actualizando..."
            } else {
                "Actualizar yt-dlp"
            };
            if accent_button(ui, button_label, can_update).clicked() {
                request_update = true;
            }

            if download_running {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Espera a que termine la descarga actual para actualizar.")
                        .size(12.0)
                        .color(MUTED),
                );
            }

            if self.updating {
                if let Some(progress) = self.update_progress {
                    ui.add_space(8.0);
                    ui.add(
                        egui::ProgressBar::new(progress.clamp(0.0, 1.0))
                            .desired_width(ui.available_width())
                            .desired_height(12.0)
                            .fill(ACCENT)
                            .corner_radius(CornerRadius::same(0)),
                    );
                }
                if !self.update_status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.update_status).size(13.0).color(TEXT));
                }
            } else if !self.update_status.is_empty() {
                ui.add_space(8.0);
                let color = if self.update_error { ERROR } else { SUCCESS };
                ui.label(RichText::new(&self.update_status).size(13.0).color(color));
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "La actualización descarga la última versión oficial desde GitHub, verifica su SHA-256 y la instala en la copia administrada.",
                )
                .size(12.0)
                .color(MUTED),
            );
            ui.add_space(6.0);
                        ui.label(
                            RichText::new("Los ajustes de descarga se guardan automáticamente al cerrar la app.")
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
            });

        if close_requested || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.settings_open = false;
        }

        if request_update {
            self.start_update();
        }
    }
}

impl eframe::App for YtDlpApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        self.poll_updates();

        if let Some(rect) = ctx.input(|input| input.viewport().inner_rect) {
            if rect.width() >= 100.0 && rect.height() >= 100.0 {
                self.last_window_size = Some([rect.width(), rect.height()]);
            }
        }

        if self.phase == Phase::Running || self.updating || self.version_checking {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        let running = self.phase == Phase::Running;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(ctx, |ui| {
                self.render_header(ui);
                ui.add_space(SECTION_SPACE);
                self.render_form(ui, running);
                if self.phase != Phase::Idle {
                    ui.add_space(SECTION_SPACE);
                    self.render_progress(ui);
                }
                ui.add_space(SECTION_SPACE);
                self.render_log(ui, running);
            });

        if self.settings_open {
            self.render_settings(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings();
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

fn configure_style(ctx: &egui::Context) {
    configure_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = LOG_BG;
    visuals.faint_bg_color = Color32::from_rgb(27, 30, 36);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(43, 87, 167);
    visuals.selection.stroke = Stroke::new(1.0, TEXT);

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(34, 37, 44);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(34, 37, 44);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(45, 49, 59);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(45, 49, 59);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(81, 88, 104));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = Color32::from_rgb(55, 60, 72);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(55, 60, 72);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(99, 108, 128));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    visuals.widgets.open.bg_fill = Color32::from_rgb(45, 49, 59);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(45, 49, 59);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, Color32::from_rgb(81, 88, 104));
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(4);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(14.0),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.0));
    ctx.set_style(style);
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "inter-regular".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-medium".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Medium.ttf"
        ))),
    );

    fonts.families.insert(
        egui::FontFamily::Proportional,
        vec![
            "inter-regular".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );
    fonts.families.insert(
        egui::FontFamily::Name("Inter Medium".into()),
        vec![
            "inter-medium".to_owned(),
            "inter-regular".to_owned(),
            "NotoEmoji-Regular".to_owned(),
            "emoji-icon-font".to_owned(),
        ],
    );

    ctx.set_fonts(fonts);
}

fn medium_font(size: f32) -> egui::FontId {
    egui::FontId::new(
        size,
        egui::FontFamily::Name("Inter Medium".into()),
    )
}

fn text_field_with_menu(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    desired_width: f32,
    enabled: bool,
) -> egui::Response {
    let output = ui
        .scope(|ui| {
            if text.is_empty() && !hint.is_empty() {
                // egui calculates weak_text_color() by blending this color halfway
                // with the background, which yields a dimmer placeholder.
                ui.visuals_mut().override_text_color = Some(PLACEHOLDER_HINT_COLOR);
            }

            ui.add_enabled_ui(enabled, |ui| {
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(desired_width)
                    .min_size(Vec2::new(0.0, CONTROL_HEIGHT))
                    .vertical_align(Align::Center)
                    .show(ui)
            })
            .inner
        })
        .inner;

    let egui::text_edit::TextEditOutput {
        response,
        state,
        cursor_range,
        ..
    } = output;

    if enabled {
        let field_id = response.id;
        let char_count = text.chars().count();
        let selected_text = cursor_range
            .filter(|range| !range.is_empty())
            .map(|range| range.slice_str(text).to_owned());
        let sorted_range = cursor_range.map(|range| range.as_sorted_char_range());
        let cursor_position = cursor_range.map(|range| range.primary.ccursor.index);

        response.context_menu(|ui| {
            let has_selection = selected_text.is_some();

            if ui
                .add_enabled(has_selection, egui::Button::new("Cortar"))
                .clicked()
            {
                if let (Some(selected), Some(range)) = (&selected_text, sorted_range.clone()) {
                    ui.ctx().copy_text(selected.clone());
                    let new_cursor = replace_char_range(text, range.start, range.end, "");
                    set_field_cursor(ui, &state, field_id, new_cursor);
                }
                ui.close_menu();
            }

            if ui
                .add_enabled(has_selection, egui::Button::new("Copiar"))
                .clicked()
            {
                if let Some(selected) = &selected_text {
                    ui.ctx().copy_text(selected.clone());
                }
                ui.close_menu();
            }

            let paste_text = read_clipboard_text()
                .map(|value| sanitize_pasted_text(&value))
                .filter(|value| !value.is_empty());

            if ui
                .add_enabled(paste_text.is_some(), egui::Button::new("Pegar"))
                .clicked()
            {
                if let Some(pasted) = &paste_text {
                    let pasted_chars = pasted.chars().count();
                    let (start, end) = match sorted_range {
                        Some(range) if !range.is_empty() => (range.start, range.end),
                        Some(range) => (range.end.min(char_count), range.end.min(char_count)),
                        None => (0, char_count),
                    };
                    let new_cursor_end = replace_char_range(text, start, end, pasted);
                    let cursor = if cursor_position.is_some() {
                        new_cursor_end
                    } else {
                        pasted_chars
                    };
                    set_field_cursor(ui, &state, field_id, cursor);
                }
                ui.close_menu();
            }

            if ui.button("Seleccionar todo").clicked() {
                let mut updated = state.clone();
                updated.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(char_count),
                )));
                updated.store(ui.ctx(), field_id);
                ui.memory_mut(|memory| memory.request_focus(field_id));
                ui.close_menu();
            }
        });
    }

    response
}

fn set_field_cursor(
    ui: &egui::Ui,
    state: &egui::text_edit::TextEditState,
    field_id: egui::Id,
    cursor: usize,
) {
    let mut updated = state.clone();
    updated
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(cursor),
        )));
    updated.store(ui.ctx(), field_id);
    ui.memory_mut(|memory| memory.request_focus(field_id));
}

fn read_clipboard_text() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

fn sanitize_pasted_text(input: &str) -> String {
    input
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn replace_char_range(text: &mut String, start: usize, end: usize, replacement: &str) -> usize {
    let start_byte = byte_index_for_char(text, start);
    let end_byte = byte_index_for_char(text, end);
    text.replace_range(start_byte..end_byte, replacement);
    start + replacement.chars().count()
}

fn byte_index_for_char(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len())
}

fn window_close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(42.0, 32.0), egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let fill = if response.is_pointer_button_down_on() {
            Color32::from_rgb(160, 36, 24)
        } else if hovered {
            Color32::from_rgb(196, 43, 28)
        } else {
            Color32::TRANSPARENT
        };

        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(
                rect,
                CornerRadius {
                    nw: 0,
                    ne: 8,
                    sw: 0,
                    se: 0,
                },
                fill,
            );
        }

        let color = if hovered {
            Color32::WHITE
        } else {
            Color32::from_rgb(210, 214, 222)
        };
        let center = rect.center();
        let half = 5.0;
        let stroke = Stroke::new(1.5, color);
        painter.line_segment(
            [
                center + Vec2::new(-half, -half),
                center + Vec2::new(half, half),
            ],
            stroke,
        );
        painter.line_segment(
            [
                center + Vec2::new(half, -half),
                center + Vec2::new(-half, half),
            ],
            stroke,
        );
    }

    response.on_hover_text("Cerrar")
}

fn gear_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(CONTROL_HEIGHT), egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if response.is_pointer_button_down_on() {
            Color32::from_rgb(55, 60, 72)
        } else if response.hovered() {
            Color32::from_rgb(45, 49, 59)
        } else {
            Color32::from_rgb(34, 37, 44)
        };
        let border = if response.hovered() {
            Color32::from_rgb(81, 88, 104)
        } else {
            BORDER
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(4),
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );

        let center = rect.center();
        for index in 0..8 {
            let angle = index as f32 * std::f32::consts::TAU / 8.0;
            let direction = Vec2::new(angle.cos(), angle.sin());
            painter.line_segment(
                [center + direction * 5.0, center + direction * 8.2],
                Stroke::new(2.2, TEXT),
            );
        }
        painter.circle_stroke(center, 4.7, Stroke::new(1.7, TEXT));
        painter.circle_filled(center, 1.5, TEXT);
    }

    response.on_hover_text("Ajustes")
}

fn form_label(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        Vec2::new(LABEL_WIDTH, CONTROL_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(LABEL_WIDTH);
            ui.set_min_height(CONTROL_HEIGHT);
            ui.label(RichText::new(text).size(LABEL_FONT_SIZE).color(MUTED));
        },
    );
}

fn accent_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();

        visuals.widgets.inactive.bg_fill = ACCENT;
        visuals.widgets.inactive.weak_bg_fill = ACCENT;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, ACCENT_TEXT);

        visuals.widgets.hovered.bg_fill = ACCENT_HOVER;
        visuals.widgets.hovered.weak_bg_fill = ACCENT_HOVER;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, ACCENT_TEXT);

        visuals.widgets.active.bg_fill = ACCENT_ACTIVE;
        visuals.widgets.active.weak_bg_fill = ACCENT_ACTIVE;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, ACCENT_TEXT);

        ui.add_enabled(
            enabled,
            egui::Button::new(
                RichText::new(label)
                    .font(medium_font(14.0))
                    .color(ACCENT_TEXT),
            )
            .min_size(Vec2::new(112.0, CONTROL_HEIGHT)),
        )
    })
    .inner
}
