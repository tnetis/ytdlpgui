use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatPreset {
    Best,
    Video1080,
    Video720,
    AudioM4a,
    AudioMp3,
}

impl FormatPreset {
    pub const ALL: [Self; 5] = [
        Self::Best,
        Self::Video1080,
        Self::Video720,
        Self::AudioM4a,
        Self::AudioMp3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "Mejor calidad (video + audio)",
            Self::Video1080 => "Video hasta 1080p",
            Self::Video720 => "Video hasta 720p",
            Self::AudioM4a => "Solo audio (M4A)",
            Self::AudioMp3 => "Solo audio (MP3)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::Video1080 => "1080",
            Self::Video720 => "720",
            Self::AudioM4a => "m4a",
            Self::AudioMp3 => "mp3",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "best" => Some(Self::Best),
            "1080" => Some(Self::Video1080),
            "720" => Some(Self::Video720),
            "m4a" => Some(Self::AudioM4a),
            "mp3" => Some(Self::AudioMp3),
            _ => None,
        }
    }

    pub fn args(self) -> Vec<&'static str> {
        match self {
            Self::Best => vec!["-f", "bv*+ba/b"],
            Self::Video1080 => vec![
                "-f",
                "bv*[height<=1080]+ba/b[height<=1080]/b",
                "--merge-output-format",
                "mp4",
            ],
            Self::Video720 => vec![
                "-f",
                "bv*[height<=720]+ba/b[height<=720]/b",
                "--merge-output-format",
                "mp4",
            ],
            Self::AudioM4a => vec!["-f", "ba[ext=m4a]"],
            Self::AudioMp3 => vec!["-x", "--audio-format", "mp3", "--audio-quality", "0"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookiesSource {
    None,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
    Chromium,
    File,
}

impl CookiesSource {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Chrome,
        Self::Edge,
        Self::Firefox,
        Self::Brave,
        Self::Opera,
        Self::Vivaldi,
        Self::Chromium,
        Self::File,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No usar",
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
            Self::Opera => "Opera",
            Self::Vivaldi => "Vivaldi",
            Self::Chromium => "Chromium",
            Self::File => "Archivo cookies.txt",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Firefox => "firefox",
            Self::Brave => "brave",
            Self::Opera => "opera",
            Self::Vivaldi => "vivaldi",
            Self::Chromium => "chromium",
            Self::File => "file",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "none" => Some(Self::None),
            "chrome" => Some(Self::Chrome),
            "edge" => Some(Self::Edge),
            "firefox" => Some(Self::Firefox),
            "brave" => Some(Self::Brave),
            "opera" => Some(Self::Opera),
            "vivaldi" => Some(Self::Vivaldi),
            "chromium" => Some(Self::Chromium),
            "file" => Some(Self::File),
            _ => None,
        }
    }
}

pub fn normalize_playlist_range(input: &str) -> Result<Option<String>, ()> {
    let compact: String = input.chars().filter(|ch| !ch.is_whitespace()).collect();
    if compact.is_empty() {
        return Ok(None);
    }
    let valid_chars = compact
        .chars()
        .all(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '-' | ':'));
    if !valid_chars || !compact.chars().any(|ch| ch.is_ascii_digit()) {
        return Err(());
    }
    Ok(Some(compact))
}

#[derive(Debug)]
pub struct DownloadRequest {
    pub program: PathBuf,
    pub url: String,
    pub output_dir: PathBuf,
    pub format: FormatPreset,
    pub playlist: bool,
    pub playlist_range: Option<String>,
    pub cookies_source: CookiesSource,
    pub cookies_file: Option<PathBuf>,
}

impl DownloadRequest {
    fn args(&self, paths_dir: &Path) -> Vec<String> {
        let mut args: Vec<String> = vec![
            "--newline".to_owned(),
            "--progress".to_owned(),
            "--color".to_owned(),
            "never".to_owned(),
        ];

        if self.playlist {
            args.push("--yes-playlist".to_owned());
            if let Some(range) = &self.playlist_range {
                args.push("--playlist-items".to_owned());
                args.push(range.clone());
            }
        } else {
            args.push("--no-playlist".to_owned());
            args.push("--playlist-items".to_owned());
            args.push("1".to_owned());
        }

        match self.cookies_source {
            CookiesSource::None => {}
            CookiesSource::File => {
                if let Some(file) = &self.cookies_file {
                    args.push("--cookies".to_owned());
                    args.push(file.to_string_lossy().into_owned());
                }
            }
            browser => {
                args.push("--cookies-from-browser".to_owned());
                args.push(browser.id().to_owned());
            }
        }

        args.extend([
            "--paths".to_owned(),
            paths_dir.to_string_lossy().into_owned(),
            "--output".to_owned(),
            "%(title)s.%(ext)s".to_owned(),
            "--print".to_owned(),
            "before_dl:__YTDLP_ITEM__%(playlist_index)s|%(playlist_count)s".to_owned(),
        ]);
        args.extend(self.format.args().into_iter().map(str::to_owned));
        args.push(self.url.clone());
        args
    }
}

#[derive(Debug)]
pub enum WorkerEvent {
    Log { text: String, is_error: bool },
    Stage(u32),
    PlaylistItem { index: u32, total: u32 },
    Progress {
        fraction: f32,
        speed: Option<String>,
        eta: Option<String>,
    },
    Finished {
        success: bool,
        cancelled: bool,
        message: String,
    },
}

pub fn start_download(
    request: DownloadRequest,
    sender: Sender<WorkerEvent>,
    cancel: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Err(err) = fs::create_dir_all(&request.output_dir) {
            send_failure(
                &sender,
                format!("No se pudo crear la carpeta de destino: {err}"),
                "No se pudo crear la carpeta de destino.",
            );
            return;
        }

        let staging_dir = match create_staging_dir(&request.output_dir) {
            Ok(dir) => dir,
            Err(err) => {
                send_failure(
                    &sender,
                    format!("No se pudo crear la carpeta temporal: {err}"),
                    "No se pudo preparar la descarga.",
                );
                return;
            }
        };

        let args = request.args(&staging_dir);
        let mut command = Command::new(&request.program);
        command
            .args(&args)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;

            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;

            command.process_group(0);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                cleanup_staging(&staging_dir, &sender);
                send_failure(
                    &sender,
                    format!(
                        "No se pudo ejecutar yt-dlp ({}): {err}",
                        request.program.display()
                    ),
                    "No se pudo iniciar yt-dlp.",
                );
                return;
            }
        };

        let staging_display = staging_dir.to_string_lossy().into_owned();
        let final_display = request.output_dir.to_string_lossy().into_owned();
        let mut readers = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            readers.push(spawn_reader(
                stdout,
                sender.clone(),
                staging_display.clone(),
                final_display.clone(),
            ));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(spawn_reader(
                stderr,
                sender.clone(),
                staging_display,
                final_display,
            ));
        }

        let mut cancelled = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {
                    if cancel.load(Ordering::SeqCst) {
                        cancelled = true;
                        terminate_process_tree(&mut child);
                        break None;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                Err(err) => {
                    let _ = sender.send(WorkerEvent::Log {
                        text: format!("Error al esperar a yt-dlp: {err}"),
                        is_error: true,
                    });
                    terminate_process_tree(&mut child);
                    break None;
                }
            }
        };

        for reader in readers {
            let _ = reader.join();
        }

        if cancelled {
            cleanup_staging(&staging_dir, &sender);
            let _ = sender.send(WorkerEvent::Finished {
                success: false,
                cancelled: true,
                message: "Descarga cancelada.".to_owned(),
            });
            return;
        }

        let success = status
            .as_ref()
            .map(|value| value.success())
            .unwrap_or(false);

        if success {
            match move_staged_files(&staging_dir, &request.output_dir, &sender) {
                Ok(()) => {
                    cleanup_staging(&staging_dir, &sender);
                    let _ = sender.send(WorkerEvent::Progress {
                        fraction: 1.0,
                        speed: None,
                        eta: None,
                    });
                    let _ = sender.send(WorkerEvent::Finished {
                        success: true,
                        cancelled: false,
                        message: "Descarga completada.".to_owned(),
                    });
                }
                Err(err) => {
                    let _ = sender.send(WorkerEvent::Log {
                        text: format!(
                            "No se pudieron mover los archivos descargados: {err}. Quedaron en {}",
                            staging_dir.display()
                        ),
                        is_error: true,
                    });
                    let _ = sender.send(WorkerEvent::Finished {
                        success: false,
                        cancelled: false,
                        message: "No se pudo guardar el archivo en la carpeta de destino.".to_owned(),
                    });
                }
            }
            return;
        }

        cleanup_staging(&staging_dir, &sender);
        let code = status.and_then(|value| value.code());
        let suffix = code
            .map(|value| format!(" (código {value})"))
            .unwrap_or_default();
        send_failure(
            &sender,
            format!("yt-dlp terminó con errores{suffix}."),
            "La descarga falló. Revisa el registro.",
        );
    })
}

fn send_failure(sender: &Sender<WorkerEvent>, log_text: String, message: &str) {
    let _ = sender.send(WorkerEvent::Log {
        text: log_text,
        is_error: true,
    });
    let _ = sender.send(WorkerEvent::Finished {
        success: false,
        cancelled: false,
        message: message.to_owned(),
    });
}

fn create_staging_dir(base: &Path) -> std::io::Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!(".ytdlp-gui-tmp-{}-{nanos}", std::process::id()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

fn cleanup_staging(dir: &Path, sender: &Sender<WorkerEvent>) {
    if let Err(err) = fs::remove_dir_all(dir) {
        if err.kind() != std::io::ErrorKind::NotFound {
            let _ = sender.send(WorkerEvent::Log {
                text: format!("No se pudo limpiar la carpeta temporal {}: {err}", dir.display()),
                is_error: false,
            });
        }
    }
}

fn move_staged_files(
    staging: &Path,
    target: &Path,
    sender: &Sender<WorkerEvent>,
) -> std::io::Result<()> {
    let mut files: Vec<PathBuf> = fs::read_dir(staging)?
        .filter_map(|entry| entry.ok().map(|item| item.path()))
        .filter(|path| path.is_file())
        .collect();
    files.sort();

    for source in files {
        let Some(file_name) = source.file_name() else {
            continue;
        };
        let mut destination = target.join(file_name);
        if destination.exists() {
            destination = next_available_path(target, &source)?;
        }
        move_with_retry(&source, &destination)?;
        let _ = sender.send(WorkerEvent::Log {
            text: format!("Archivo guardado en {}", destination.display()),
            is_error: false,
        });
    }

    Ok(())
}

fn next_available_path(target: &Path, source: &Path) -> std::io::Result<PathBuf> {
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("archivo");
    let extension = source.extension().and_then(|value| value.to_str());

    for index in 2..10_000u32 {
        let name = match extension {
            Some(extension) => format!("{stem} ({index}).{extension}"),
            None => format!("{stem} ({index})"),
        };
        let candidate = target.join(name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "No hay un nombre libre para el archivo",
    ))
}

fn move_with_retry(source: &Path, destination: &Path) -> std::io::Result<()> {
    let mut last_error = None;
    for attempt in 0..10 {
        match fs::rename(source, destination) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_error = Some(err);
                if attempt < 9 {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Other, "No se pudo mover el archivo")
    }))
}

fn terminate_process_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let pid = child.id().to_string();
        let mut command = Command::new("taskkill");
        command
            .args(["/PID", pid.as_str(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = command.status();
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(unix)]
    {
        let pid = child.id() as libc::pid_t;
        // SAFETY: the child was started in its own process group, so the
        // negative pid targets only that group.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn spawn_reader<R>(
    reader: R,
    sender: Sender<WorkerEvent>,
    staging_prefix: String,
    final_prefix: String,
) -> thread::JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buffer = Vec::new();
        let mut stage = 0u32;

        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => break,
            }

            let raw = String::from_utf8_lossy(&buffer);
            let mut line = strip_ansi(raw.trim_end_matches(&['\r', '\n'][..]));
            if line.is_empty() {
                continue;
            }
            if !staging_prefix.is_empty() {
                line = line.replace(&staging_prefix, &final_prefix);
            }

            let trimmed = line.trim_start();
            if trimmed.starts_with("[download] Destination:") {
                stage += 1;
                let _ = sender.send(WorkerEvent::Stage(stage));
            }

            if let Some(rest) = line.strip_prefix("__YTDLP_ITEM__") {
                if let Some((index, total)) = parse_playlist_item_marker(rest) {
                    let _ = sender.send(WorkerEvent::PlaylistItem { index, total });
                }
                continue;
            }

            if let Some(progress) = parse_progress(&line) {
                let _ = sender.send(WorkerEvent::Progress {
                    fraction: progress.fraction,
                    speed: progress.speed,
                    eta: progress.eta,
                });
                continue;
            }
            if is_progress_without_percentage(&line) {
                continue;
            }

            let is_error = trimmed.starts_with("ERROR:")
                || trimmed.starts_with("yt-dlp: error:")
                || trimmed.starts_with("Traceback");
            let _ = sender.send(WorkerEvent::Log {
                text: line,
                is_error,
            });
        }
    })
}

#[derive(Debug, PartialEq)]
struct ProgressInfo {
    fraction: f32,
    speed: Option<String>,
    eta: Option<String>,
}

fn parse_progress(line: &str) -> Option<ProgressInfo> {
    let rest = line.strip_prefix("[download]")?.trim_start();
    let mut tokens = rest.split_whitespace();
    let percent_token = tokens.next()?;
    let percent: f32 = percent_token.strip_suffix('%')?.parse().ok()?;
    let tokens: Vec<&str> = tokens.collect();
    let mut speed = None;
    let mut eta = None;

    for (index, token) in tokens.iter().enumerate() {
        if *token == "at" {
            if let Some(value) = tokens.get(index + 1) {
                if *value != "Unknown" && value.ends_with("/s") {
                    speed = Some((*value).to_owned());
                }
            }
        } else if *token == "ETA" {
            if let Some(value) = tokens.get(index + 1) {
                if *value != "Unknown" && !value.contains("Unknown") {
                    eta = Some(format!("ETA {value}"));
                }
            }
        }
    }

    Some(ProgressInfo {
        fraction: (percent / 100.0).clamp(0.0, 1.0),
        speed,
        eta,
    })
}

fn parse_playlist_item_marker(rest: &str) -> Option<(u32, u32)> {
    let (index, total) = rest.trim().split_once('|')?;
    let index = index.trim().parse::<u32>().ok()?;
    let total = total.trim().parse::<u32>().ok()?;
    if index > 0 && total > 0 {
        Some((index, total))
    } else {
        None
    }
}

fn is_progress_without_percentage(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("[download]") else {
        return false;
    };
    let rest = rest.trim_start();
    if rest.starts_with("Destination:") || rest.starts_with("has already been downloaded") {
        return false;
    }
    let first = rest.split_whitespace().next().unwrap_or_default();
    if first.ends_with('%') {
        return false;
    }
    let starts_with_size = first
        .chars()
        .next()
        .map(|ch| ch.is_ascii_digit() || ch == '~')
        .unwrap_or(false);
    starts_with_size && rest.contains(" at ")
}

fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            output.push(ch);
        }
    }

    output
}

#[cfg(windows)]
const PROGRAM_NAMES: &[&str] = &["yt-dlp.exe", "yt-dlp"];

#[cfg(not(windows))]
const PROGRAM_NAMES: &[&str] = &["yt-dlp"];

#[cfg(windows)]
pub const YTDLP_FILENAME: &str = "yt-dlp.exe";

#[cfg(not(windows))]
pub const YTDLP_FILENAME: &str = "yt-dlp";

pub fn managed_ytdlp_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(
                PathBuf::from(appdata)
                    .join("ytdlp-gui")
                    .join("bin")
                    .join(YTDLP_FILENAME),
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library/Application Support/ytdlp-gui/bin")
                    .join(YTDLP_FILENAME),
            );
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
            if !data_home.is_empty() {
                return Some(
                    PathBuf::from(data_home)
                        .join("ytdlp-gui/bin")
                        .join(YTDLP_FILENAME),
                );
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join(".local/share/ytdlp-gui/bin")
                    .join(YTDLP_FILENAME),
            );
        }
    }

    None
}

pub fn find_ytdlp() -> Option<PathBuf> {
    if let Some(managed) = managed_ytdlp_path() {
        if is_executable_file(&managed) {
            return Some(managed);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(found) = find_in_dir(dir) {
                return Some(found);
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = find_in_dir(&dir) {
                return Some(found);
            }
        }
    }

    None
}

fn find_in_dir(dir: &Path) -> Option<PathBuf> {
    PROGRAM_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(candidate: &Path) -> bool {
    let Ok(metadata) = candidate.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

pub fn default_output_dir() -> PathBuf {
    if let Some(home) = home_dir() {
        #[cfg(target_os = "linux")]
        if let Some(downloads) = xdg_download_dir(&home) {
            return downloads;
        }

        let downloads = home.join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
        return home;
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(target_os = "linux")]
fn xdg_download_dir(home: &Path) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("XDG_DOWNLOAD_DIR") {
        let candidate = PathBuf::from(value);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let contents = fs::read_to_string(config_home.join("user-dirs.dirs")).ok()?;

    for line in contents.lines() {
        let line = line.trim();
        let Some(value) = line.strip_prefix("XDG_DOWNLOAD_DIR=") else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        let candidate = if value == "$HOME" {
            home.to_path_buf()
        } else if let Some(relative) = value.strip_prefix("$HOME/") {
            home.join(relative)
        } else {
            PathBuf::from(value)
        };
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    None
}

pub fn normalize_path_input(input: &str) -> PathBuf {
    let mut text = input.trim();
    if text.len() >= 2 {
        let bytes = text.as_bytes();
        let quoted_double = bytes.first() == Some(&b'"') && bytes.last() == Some(&b'"');
        let quoted_single = bytes.first() == Some(&b'\'') && bytes.last() == Some(&b'\'');
        if quoted_double || quoted_single {
            text = &text[1..text.len() - 1];
        }
    }

    if text == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    }
    if let Some(relative) = text
        .strip_prefix("~/")
        .or_else(|| text.strip_prefix("~\\"))
    {
        if let Some(home) = home_dir() {
            return home.join(relative);
        }
    }

    #[cfg(windows)]
    {
        return PathBuf::from(expand_windows_env(text));
    }

    #[cfg(not(windows))]
    {
        PathBuf::from(text)
    }
}

#[cfg(windows)]
fn expand_windows_env(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            output.push('%');
            rest = after;
            continue;
        };
        let name = &after[..end];
        if !name.is_empty() {
            if let Some(value) = std::env::var_os(name) {
                output.push_str(&value.to_string_lossy());
                rest = &after[end + 1..];
                continue;
            }
        }
        output.push('%');
        rest = after;
    }

    output.push_str(rest);
    output
}

pub fn is_valid_url(url: &str) -> bool {
    let url = url.trim();
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() > 8
        && !url.chars().any(char::is_whitespace)
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("explorer");
        command.arg(path);
        command
    };

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(path);
        command
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(path);
        command
    };

    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn parses_download_progress() {
        let value = parse_progress("[download]  42.5% of 10.00MiB at 1.00MiB/s ETA 00:10").unwrap();
        assert!((value.fraction - 0.425).abs() < 0.001);
        assert_eq!(value.speed.as_deref(), Some("1.00MiB/s"));
        assert_eq!(value.eta.as_deref(), Some("ETA 00:10"));
        assert_eq!(parse_progress("[download] Destination: file.webm"), None);
        assert_eq!(parse_progress("random"), None);
    }

    #[test]
    fn parses_playlist_item_marker() {
        assert_eq!(parse_playlist_item_marker("2|15"), Some((2, 15)));
        assert_eq!(parse_playlist_item_marker("NA|NA"), None);
        assert_eq!(parse_playlist_item_marker("0|10"), None);
    }

    #[test]
    fn validates_playlist_range() {
        assert_eq!(normalize_playlist_range("  ").unwrap(), None);
        assert_eq!(
            normalize_playlist_range(" 1 - 10 ").unwrap(),
            Some("1-10".to_owned())
        );
        assert_eq!(
            normalize_playlist_range("1,3,5").unwrap(),
            Some("1,3,5".to_owned())
        );
        assert!(normalize_playlist_range("1;rm -rf").is_err());
        assert!(normalize_playlist_range("abc").is_err());
    }

    #[test]
    fn strips_ansi_sequences() {
        assert_eq!(strip_ansi("\u{1b}[31mERROR\u{1b}[0m"), "ERROR");
    }

    #[test]
    fn detects_progress_without_percentage() {
        assert!(is_progress_without_percentage(
            "[download]  12.34MiB at  1.23MiB/s ETA 00:10"
        ));
        assert!(!is_progress_without_percentage(
            "[download] Destination: file.webm"
        ));
        assert!(!is_progress_without_percentage(
            "[download]  42.5% of 10MiB at 1MiB/s"
        ));
    }

    #[test]
    fn normalizes_quoted_paths() {
        assert_eq!(
            normalize_path_input("  \"C:\\Descargas\"  "),
            PathBuf::from("C:\\Descargas")
        );
        assert_eq!(
            normalize_path_input("'C:\\Mis Videos'"),
            PathBuf::from("C:\\Mis Videos")
        );
        assert_eq!(
            normalize_path_input("C:\\Descargas"),
            PathBuf::from("C:\\Descargas")
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_requires_executable_permission() {
        use std::os::unix::fs::PermissionsExt;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ytdlp-gui-perm-test-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("yt-dlp");
        fs::write(&file, b"").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_executable_file(&file));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_executable_file(&file));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validates_http_urls() {
        assert!(is_valid_url("https://example.com/video"));
        assert!(is_valid_url("http://example.com"));
        assert!(!is_valid_url("ftp://example.com/video"));
        assert!(!is_valid_url("https://example.com/a b"));
        assert!(!is_valid_url("https://"));
    }

    #[test]
    fn uses_strict_m4a_format() {
        assert_eq!(FormatPreset::AudioM4a.args(), vec!["-f", "ba[ext=m4a]"]);
    }

    #[test]
    fn limits_playlist_by_default_and_uses_staging_path() {
        let request = DownloadRequest {
            program: PathBuf::from("yt-dlp"),
            url: "https://example.com/video".to_owned(),
            output_dir: PathBuf::from("out"),
            format: FormatPreset::Best,
            playlist: false,
            playlist_range: None,
            cookies_source: CookiesSource::None,
            cookies_file: None,
        };
        let args = request.args(Path::new("staging"));
        assert!(args.iter().any(|arg| arg == "--no-playlist"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "--playlist-items" && pair[1] == "1"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "--paths" && pair[1] == "staging"));
    }

    #[test]
    fn playlist_mode_enables_full_playlist() {
        let request = DownloadRequest {
            program: PathBuf::from("yt-dlp"),
            url: "https://example.com/playlist".to_owned(),
            output_dir: PathBuf::from("out"),
            format: FormatPreset::Best,
            playlist: true,
            playlist_range: Some("2-5".to_owned()),
            cookies_source: CookiesSource::Chrome,
            cookies_file: None,
        };
        let args = request.args(Path::new("staging"));
        assert!(args.iter().any(|arg| arg == "--yes-playlist"));
        assert!(!args.iter().any(|arg| arg == "--no-playlist"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "--playlist-items" && pair[1] == "2-5"));
        assert!(args.windows(2).any(|pair| {
            pair[0] == "--cookies-from-browser" && pair[1] == "chrome"
        }));
    }

    #[test]
    fn file_cookies_use_cookie_file_argument() {
        let request = DownloadRequest {
            program: PathBuf::from("yt-dlp"),
            url: "https://example.com/video".to_owned(),
            output_dir: PathBuf::from("out"),
            format: FormatPreset::Best,
            playlist: false,
            playlist_range: None,
            cookies_source: CookiesSource::File,
            cookies_file: Some(PathBuf::from("cookies.txt")),
        };
        let args = request.args(Path::new("staging"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "--cookies" && pair[1] == "cookies.txt"));
    }

    #[test]
    fn moves_staged_files_without_overwriting() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "ytdlp-gui-test-{}-{nanos}",
            std::process::id()
        ));
        let staging = base.join("staging");
        let target = base.join("target");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("Video.webm"), b"existing").unwrap();
        fs::write(staging.join("Video.webm"), b"new").unwrap();

        let (sender, _receiver) = mpsc::channel();
        move_staged_files(&staging, &target, &sender).unwrap();

        assert_eq!(fs::read(target.join("Video.webm")).unwrap(), b"existing");
        assert_eq!(fs::read(target.join("Video (2).webm")).unwrap(), b"new");
        assert!(!staging.join("Video.webm").exists());
        fs::remove_dir_all(&base).unwrap();
    }
}
