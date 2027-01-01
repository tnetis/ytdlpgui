use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Sender,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use sha2::{Digest, Sha256};

const USER_AGENT: &str = concat!("ytdlp-gui/", env!("CARGO_PKG_VERSION"));
const API_URL: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const DOWNLOAD_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/download";
const MAX_JSON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SUMS_BYTES: u64 = 512 * 1024;
const MAX_BINARY_BYTES: u64 = 120 * 1024 * 1024;
const ALLOWED_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

#[derive(Debug)]
pub enum UpdateEvent {
    Status(String),
    Progress(f32),
    Finished {
        success: bool,
        changed: bool,
        version: Option<String>,
        message: String,
    },
}

#[derive(Debug)]
struct UpdateOutcome {
    changed: bool,
    version: Option<String>,
    message: String,
}

pub fn platform_asset() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("yt-dlp.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("yt-dlp_linux")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("yt-dlp_linux_aarch64")
    } else if cfg!(target_os = "macos") {
        Some("yt-dlp_macos")
    } else {
        None
    }
}

pub fn spawn_version_check(
    program: Option<PathBuf>,
    sender: Sender<UpdateEvent>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let version = program.as_deref().and_then(get_version);
        let _ = sender.send(UpdateEvent::Finished {
            success: version.is_some(),
            changed: false,
            version,
            message: String::new(),
        });
    })
}

pub fn spawn_update(
    target: PathBuf,
    active_program: Option<PathBuf>,
    sender: Sender<UpdateEvent>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        match run_update(&target, active_program.as_deref(), &sender) {
            Ok(outcome) => {
                let _ = sender.send(UpdateEvent::Finished {
                    success: true,
                    changed: outcome.changed,
                    version: outcome.version,
                    message: outcome.message,
                });
            }
            Err(message) => {
                let _ = sender.send(UpdateEvent::Finished {
                    success: false,
                    changed: false,
                    version: get_version(&target),
                    message,
                });
            }
        }
    })
}

fn get_version(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }

    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if version.is_empty() {
        None
    } else {
        Some(version)
    }
}

fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .timeout_write(Duration::from_secs(30))
        .redirects(0)
        .build()
}

fn run_update(
    target: &Path,
    active_program: Option<&Path>,
    sender: &Sender<UpdateEvent>,
) -> Result<UpdateOutcome, String> {
    let asset = platform_asset().ok_or("No hay actualizador disponible para esta plataforma.")?;
    let agent = build_agent();

    send_status(sender, "Buscando la última versión de yt-dlp...");
    let body = fetch_string(&agent, API_URL, "application/vnd.github+json", MAX_JSON_BYTES)?;
    let json: Value =
        serde_json::from_str(&body).map_err(|err| format!("Respuesta de GitHub inválida: {err}"))?;
    let tag = json
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tag| is_valid_tag(tag))
        .ok_or("No se pudo leer la última versión de yt-dlp.")?
        .to_owned();
    let latest = tag.trim_start_matches('v').to_owned();

    let current = active_program
        .and_then(get_version)
        .or_else(|| get_version(target));
    if current
        .as_deref()
        .map(|version| version.trim_start_matches('v') == latest)
        .unwrap_or(false)
    {
        return Ok(UpdateOutcome {
            changed: false,
            version: Some(latest.clone()),
            message: format!("yt-dlp ya está actualizado ({latest})."),
        });
    }

    send_status(sender, "Descargando lista de checksums...");
    let sums_url = format!("{DOWNLOAD_BASE}/{tag}/SHA2-256SUMS");
    let sums = fetch_string(&agent, &sums_url, "application/octet-stream", MAX_SUMS_BYTES)?;
    let expected = parse_expected_sha256(&sums, asset)
        .ok_or_else(|| format!("No se encontró un SHA-256 válido para {asset}."))?;

    let parent = target
        .parent()
        .ok_or("La ruta de instalación de yt-dlp no es válida.")?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("No se pudo crear la carpeta del actualizador: {err}"))?;
    cleanup_old_downloads(parent, target);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let target_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("yt-dlp");
    let temp = parent.join(format!(
        ".{target_name}.download-{}-{nanos}",
        std::process::id()
    ));

    let asset_url = format!("{DOWNLOAD_BASE}/{tag}/{asset}");
    send_status(sender, &format!("Descargando yt-dlp {latest}..."));
    let result = (|| -> Result<UpdateOutcome, String> {
        let actual = download_to_file(&agent, &asset_url, &temp, sender)?;
        if actual != expected {
            return Err(
                "El SHA-256 no coincide con el checksum oficial; se descartó la descarga."
                    .to_owned(),
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, fs::Permissions::from_mode(0o755))
                .map_err(|err| format!("No se pudo marcar el binario como ejecutable: {err}"))?;
        }

        send_status(sender, "Verificando el ejecutable descargado...");
        match get_version(&temp) {
            Some(version) if version.trim_start_matches('v') == latest => {}
            Some(version) => {
                return Err(format!(
                    "El binario descargado informó la versión {version}, pero se esperaba {latest}."
                ));
            }
            None => {
                return Err("El binario descargado no pudo ejecutarse correctamente.".to_owned());
            }
        }

        send_status(sender, "Instalando la actualización...");
        replace_atomically(target, &temp)?;
        Ok(UpdateOutcome {
            changed: true,
            version: Some(latest.clone()),
            message: format!("yt-dlp se actualizó a {latest}."),
        })
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn send_status(sender: &Sender<UpdateEvent>, message: &str) {
    let _ = sender.send(UpdateEvent::Status(message.to_owned()));
}

fn fetch_string(
    agent: &ureq::Agent,
    url: &str,
    accept: &str,
    max_bytes: u64,
) -> Result<String, String> {
    let response = open_url(agent, url, accept)?;
    if let Some(length) = content_length(&response) {
        if length > max_bytes {
            return Err("La respuesta de GitHub es demasiado grande.".to_owned());
        }
    }

    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("No se pudo leer la respuesta de GitHub: {err}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("La respuesta de GitHub es demasiado grande.".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "La respuesta de GitHub no es UTF-8 válida.".to_owned())
}

fn download_to_file(
    agent: &ureq::Agent,
    url: &str,
    destination: &Path,
    sender: &Sender<UpdateEvent>,
) -> Result<String, String> {
    let response = open_url(agent, url, "application/octet-stream")?;
    let total = content_length(&response);
    if let Some(length) = total {
        if length > MAX_BINARY_BYTES {
            return Err("El archivo de yt-dlp excede el tamaño máximo permitido.".to_owned());
        }
    }

    let mut reader = response.into_reader();
    let mut file = fs::File::create(destination)
        .map_err(|err| format!("No se pudo crear el archivo temporal: {err}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_reported = 0u64;

    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|err| format!("Error al descargar yt-dlp: {err}"))?;
        if read == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(read as u64);
        if downloaded > MAX_BINARY_BYTES {
            return Err("El archivo de yt-dlp excede el tamaño máximo permitido.".to_owned());
        }
        file.write_all(&buffer[..read])
            .map_err(|err| format!("No se pudo escribir el archivo temporal: {err}"))?;
        hasher.update(&buffer[..read]);

        if downloaded.saturating_sub(last_reported) >= 256 * 1024 {
            last_reported = downloaded;
            if let Some(total) = total.filter(|total| *total > 0) {
                let fraction = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                let _ = sender.send(UpdateEvent::Progress(fraction));
            }
        }
    }

    file.flush()
        .map_err(|err| format!("No se pudo finalizar el archivo temporal: {err}"))?;
    let _ = sender.send(UpdateEvent::Progress(1.0));
    Ok(hex::encode(hasher.finalize()))
}

fn open_url(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, String> {
    let mut current = url.to_owned();

    for _ in 0..=6 {
        if !is_allowed_url(&current) {
            return Err("La URL de descarga no pertenece a un dominio permitido.".to_owned());
        }

        match agent
            .get(&current)
            .set("User-Agent", USER_AGENT)
            .set("Accept", accept)
            .call()
        {
            Ok(response) => {
                let status = response.status();
                if (300..400).contains(&status) {
                    let location = response
                        .header("location")
                        .ok_or("GitHub devolvió una redirección sin destino.")?;
                    let next = resolve_redirect(&current, location)?;
                    if !is_allowed_url(&next) {
                        return Err("GitHub redirigió a un dominio no permitido.".to_owned());
                    }
                    current = next;
                    continue;
                }
                if status == 200 {
                    return Ok(response);
                }
                return Err(format!("GitHub respondió con HTTP {status}."));
            }
            Err(ureq::Error::Status(code, _)) => {
                return Err(match code {
                    404 => "No se encontró la release de yt-dlp en GitHub.".to_owned(),
                    403 | 429 => {
                        "GitHub limitó temporalmente las solicitudes; intenta más tarde.".to_owned()
                    }
                    _ => format!("GitHub respondió con HTTP {code}."),
                });
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(format!("No se pudo conectar con GitHub: {err}"));
            }
        }
    }

    Err("Demasiadas redirecciones al descargar la actualización.".to_owned())
}

fn content_length(response: &ureq::Response) -> Option<u64> {
    response
        .header("content-length")
        .and_then(|value| value.trim().parse::<u64>().ok())
}

fn resolve_redirect(current: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.starts_with("https://") {
        return Ok(location.to_owned());
    }
    if location.starts_with("http://") {
        return Err("GitHub redirigió a una URL sin HTTPS.".to_owned());
    }
    if let Some(path) = location.strip_prefix('/') {
        let host = current
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .ok_or("No se pudo resolver la redirección.")?;
        return Ok(format!("https://{host}/{path}"));
    }
    Err("GitHub devolvió una redirección con formato inválido.".to_owned())
}

fn is_allowed_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty()
        || url
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let mut parts = authority.split(':');
    let host = parts.next().unwrap_or_default().to_ascii_lowercase();
    if let Some(port) = parts.next() {
        if port != "443" || parts.next().is_some() {
            return false;
        }
    }
    ALLOWED_HOSTS.contains(&host.as_str())
}

fn is_valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        && !tag.contains("..")
}

fn parse_expected_sha256(sums: &str, asset: &str) -> Option<String> {
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let name = name.trim_start_matches('*');
        if name == asset
            && hash.len() == 64
            && hash.chars().all(|ch| ch.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn cleanup_old_downloads(parent: &Path, target: &Path) {
    let target_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("yt-dlp");
    let prefix = format!(".{target_name}.download-");
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn replace_atomically(target: &Path, temp: &Path) -> Result<(), String> {
    let target_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("yt-dlp");
    let backup = target.with_file_name(format!(".{target_name}.prev"));
    let had_existing = target.exists();

    if had_existing {
        let _ = fs::remove_file(&backup);
        fs::rename(target, &backup)
            .map_err(|err| format!("No se pudo respaldar el yt-dlp actual: {err}"))?;
    }

    match fs::rename(temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(&backup);
            Ok(())
        }
        Err(err) => {
            if had_existing {
                let _ = fs::rename(&backup, target);
            }
            Err(format!("No se pudo instalar el nuevo yt-dlp: {err}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_checksum_for_requested_asset() {
        let sums = "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6  yt-dlp.exe\n\
                    57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a  yt-dlp_linux\n";
        assert_eq!(
            parse_expected_sha256(sums, "yt-dlp.exe").as_deref(),
            Some("4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6")
        );
        assert_eq!(
            parse_expected_sha256(sums, "yt-dlp_linux").as_deref(),
            Some("57fb976d662123be366065e364f0f4a8924007c2988c7b1ca3b309201333cc7a")
        );
        assert_eq!(parse_expected_sha256(sums, "otro"), None);
        assert_eq!(parse_expected_sha256("no-es-hash  yt-dlp.exe", "yt-dlp.exe"), None);
    }

    #[test]
    fn validates_allowed_urls() {
        assert!(is_allowed_url(
            "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe"
        ));
        assert!(is_allowed_url(
            "https://release-assets.githubusercontent.com/path?token=abc"
        ));
        assert!(!is_allowed_url("http://github.com/yt-dlp/yt-dlp"));
        assert!(!is_allowed_url("https://example.com/yt-dlp.exe"));
        assert!(!is_allowed_url("https://github.com@example.com/yt-dlp.exe"));
        assert!(!is_allowed_url("https://github.com:8443/yt-dlp.exe"));
    }

    #[test]
    fn resolves_redirects() {
        assert_eq!(
            resolve_redirect(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe",
                "/releases/assets/123"
            )
            .unwrap(),
            "https://github.com/releases/assets/123"
        );
        assert_eq!(
            resolve_redirect(
                "https://github.com/",
                "https://release-assets.githubusercontent.com/abc"
            )
            .unwrap(),
            "https://release-assets.githubusercontent.com/abc"
        );
        assert!(resolve_redirect("https://github.com/", "http://github.com/x").is_err());
    }

    #[test]
    fn validates_release_tags() {
        assert!(is_valid_tag("2026.12.12"));
        assert!(is_valid_tag("v2026.12.12"));
        assert!(!is_valid_tag("../otro"));
        assert!(!is_valid_tag("tag/con/barra"));
        assert!(!is_valid_tag(""));
    }

    #[test]
    fn hashes_sha256_correctly() {
        let digest = Sha256::digest(b"abc");
        assert_eq!(
            hex::encode(digest),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
