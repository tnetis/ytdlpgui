use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc,
    },
    thread,
    time::Duration,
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
            Self::AudioM4a => vec!["-f", "ba[ext=m4a]/ba"],
            Self::AudioMp3 => vec!["-x", "--audio-format", "mp3", "--audio-quality", "0"],
        }
    }
}

#[derive(Debug)]
pub struct DownloadRequest {
    pub program: PathBuf,
    pub url: String,
    pub output_dir: PathBuf,
    pub format: FormatPreset,
}

impl DownloadRequest {
    fn args(&self) -> Vec<String> {
        let mut args: Vec<String> = vec![
            "--newline".to_owned(),
            "--progress".to_owned(),
            "--no-playlist".to_owned(),
            "--color".to_owned(),
            "never".to_owned(),
            "--paths".to_owned(),
            self.output_dir.to_string_lossy().into_owned(),
            "--output".to_owned(),
            "%(title)s [%(id)s].%(ext)s".to_owned(),
        ];
        args.extend(self.format.args().into_iter().map(str::to_owned));
        args.push(self.url.clone());
        args
    }
}

#[derive(Debug)]
pub enum WorkerEvent {
    Log { text: String, is_error: bool },
    Progress(f32),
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
        if let Err(err) = std::fs::create_dir_all(&request.output_dir) {
            let message = format!("No se pudo crear la carpeta de destino: {err}");
            let _ = sender.send(WorkerEvent::Log {
                text: message,
                is_error: true,
            });
            let _ = sender.send(WorkerEvent::Finished {
                success: false,
                cancelled: false,
                message: "No se pudo crear la carpeta de destino.".to_owned(),
            });
            return;
        }

        let args = request.args();
        let mut command = Command::new(&request.program);
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;

            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                let _ = sender.send(WorkerEvent::Log {
                    text: format!(
                        "No se pudo ejecutar yt-dlp ({}): {err}",
                        request.program.display()
                    ),
                    is_error: true,
                });
                let _ = sender.send(WorkerEvent::Finished {
                    success: false,
                    cancelled: false,
                    message: "No se pudo iniciar yt-dlp.".to_owned(),
                });
                return;
            }
        };

        let mut readers = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            readers.push(spawn_reader(stdout, sender.clone(), false));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(spawn_reader(stderr, sender.clone(), true));
        }

        let mut cancelled = false;
        let status = loop {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                let _ = child.kill();
                break child.wait().ok();
            }

            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(err) => {
                    let _ = sender.send(WorkerEvent::Log {
                        text: format!("Error al esperar a yt-dlp: {err}"),
                        is_error: true,
                    });
                    let _ = child.kill();
                    break child.wait().ok();
                }
            }
        };

        for reader in readers {
            let _ = reader.join();
        }

        if cancelled {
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
            let _ = sender.send(WorkerEvent::Progress(1.0));
            let _ = sender.send(WorkerEvent::Finished {
                success: true,
                cancelled: false,
                message: "Descarga completada.".to_owned(),
            });
        } else {
            let code = status.and_then(|value| value.code());
            let suffix = code
                .map(|value| format!(" (código {value})"))
                .unwrap_or_default();
            let _ = sender.send(WorkerEvent::Log {
                text: format!("yt-dlp terminó con errores{suffix}."),
                is_error: true,
            });
            let _ = sender.send(WorkerEvent::Finished {
                success: false,
                cancelled: false,
                message: "La descarga falló. Revisa el registro.".to_owned(),
            });
        }
    })
}

fn spawn_reader<R>(
    reader: R,
    sender: Sender<WorkerEvent>,
    is_error_stream: bool,
) -> thread::JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buffer = Vec::new();

        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => break,
            }

            let raw = String::from_utf8_lossy(&buffer);
            let line = strip_ansi(raw.trim_end_matches(&['\r', '\n'][..]));
            if line.is_empty() {
                continue;
            }

            if let Some(progress) = parse_progress(&line) {
                let _ = sender.send(WorkerEvent::Progress(progress));
                continue;
            }

            let is_error = is_error_stream || line.starts_with("ERROR:");
            let _ = sender.send(WorkerEvent::Log {
                text: line,
                is_error,
            });
        }
    })
}

fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.strip_prefix("[download]")?.trim_start();
    let percent_token = rest.split_whitespace().next()?;
    let percent: f32 = percent_token.strip_suffix('%')?.parse().ok()?;
    Some((percent / 100.0).clamp(0.0, 1.0))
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

pub fn find_ytdlp() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YTDLP_PATH") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(found) = find_in_dir(dir) {
                return Some(found);
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        if let Some(found) = find_in_dir(&cwd) {
            return Some(found);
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
        .find(|candidate| candidate.is_file())
}

pub fn default_output_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);

    if let Some(home) = home {
        let downloads = home.join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
        return home;
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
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
