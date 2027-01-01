use std::{fs, path::PathBuf};

use crate::downloader::{CookiesSource, FormatPreset};

#[derive(Debug, Clone)]
pub struct AppSettings {
    pub output_dir: Option<String>,
    pub format: FormatPreset,
    pub playlist_mode: bool,
    pub playlist_range: String,
    pub cookies_source: CookiesSource,
    pub cookies_file: String,
    pub window_width: Option<f32>,
    pub window_height: Option<f32>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            output_dir: None,
            format: FormatPreset::Best,
            playlist_mode: false,
            playlist_range: String::new(),
            cookies_source: CookiesSource::None,
            cookies_file: String::new(),
            window_width: None,
            window_height: None,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = settings_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, self.to_text());
    }

    pub fn window_size(&self) -> Option<[f32; 2]> {
        let width = self.window_width?;
        let height = self.window_height?;
        if !width.is_finite() || !height.is_finite() {
            return None;
        }
        Some([
            width.clamp(640.0, 4096.0),
            height.clamp(640.0, 4096.0),
        ])
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();

        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };

            match key.trim() {
                "output_dir" => {
                    settings.output_dir = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_owned())
                    };
                }
                "format" => {
                    if let Some(format) = FormatPreset::from_id(value.trim()) {
                        settings.format = format;
                    }
                }
                "playlist_mode" => {
                    settings.playlist_mode = value.trim() == "true";
                }
                "playlist_range" => {
                    settings.playlist_range = value.to_owned();
                }
                "cookies_source" => {
                    if let Some(source) = CookiesSource::from_id(value.trim()) {
                        settings.cookies_source = source;
                    }
                }
                "cookies_file" => {
                    settings.cookies_file = value.to_owned();
                }
                "window_width" => {
                    settings.window_width = value.trim().parse::<f32>().ok();
                }
                "window_height" => {
                    settings.window_height = value.trim().parse::<f32>().ok();
                }
                _ => {}
            }
        }

        settings
    }

    fn to_text(&self) -> String {
        let mut text = String::from("# ytdlp-gui settings\n");
        text.push_str(&format!("format={}\n", self.format.id()));
        text.push_str(&format!(
            "output_dir={}\n",
            single_line(self.output_dir.as_deref().unwrap_or(""))
        ));
        text.push_str(&format!("playlist_mode={}\n", self.playlist_mode));
        text.push_str(&format!(
            "playlist_range={}\n",
            single_line(&self.playlist_range)
        ));
        text.push_str(&format!(
            "cookies_source={}\n",
            self.cookies_source.id()
        ));
        text.push_str(&format!(
            "cookies_file={}\n",
            single_line(&self.cookies_file)
        ));
        text.push_str(&format!(
            "window_width={}\n",
            self.window_width
                .filter(|value| value.is_finite())
                .map(|value| value.to_string())
                .unwrap_or_default()
        ));
        text.push_str(&format!(
            "window_height={}\n",
            self.window_height
                .filter(|value| value.is_finite())
                .map(|value| value.to_string())
                .unwrap_or_default()
        ));
        text
    }
}

fn single_line(value: &str) -> String {
    value.replace(['\r', '\n'], " ")
}

fn settings_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("ytdlp-gui").join("settings.ini"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library/Application Support/ytdlp-gui")
                    .join("settings.ini"),
            );
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(config_home) = std::env::var_os("XDG_CONFIG_HOME") {
            if !config_home.is_empty() {
                return Some(
                    PathBuf::from(config_home)
                        .join("ytdlp-gui")
                        .join("settings.ini"),
                );
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join(".config")
                    .join("ytdlp-gui")
                    .join("settings.ini"),
            );
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let settings = AppSettings {
            output_dir: Some("C:\\Descargas".to_owned()),
            format: FormatPreset::AudioMp3,
            playlist_mode: true,
            playlist_range: "1-10".to_owned(),
            cookies_source: CookiesSource::Chrome,
            cookies_file: "C:\\cookies.txt".to_owned(),
            window_width: Some(900.0),
            window_height: Some(700.0),
        };

        let parsed = AppSettings::parse(&settings.to_text());

        assert_eq!(parsed.output_dir.as_deref(), Some("C:\\Descargas"));
        assert_eq!(parsed.format, FormatPreset::AudioMp3);
        assert!(parsed.playlist_mode);
        assert_eq!(parsed.playlist_range, "1-10");
        assert_eq!(parsed.cookies_source, CookiesSource::Chrome);
        assert_eq!(parsed.cookies_file, "C:\\cookies.txt");
        assert_eq!(parsed.window_size(), Some([900.0, 700.0]));
    }

    #[test]
    fn ignores_unknown_values_and_clamps_window() {
        let parsed = AppSettings::parse(
            "format=unknown\nplaylist_mode=nope\nwindow_width=100\nwindow_height=99999\n",
        );
        assert_eq!(parsed.format, FormatPreset::Best);
        assert!(!parsed.playlist_mode);
        assert_eq!(parsed.window_size(), Some([640.0, 4096.0]));
    }
}
