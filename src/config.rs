use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Application-level settings stored in `config.json` next to the executable
/// (or the current working directory when running via `cargo run`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    /// Directory that holds `sessions.json`, `folders.json`, `buttons.json`, and `logs/`.
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_button_group")]
    pub quick_button_group: String,
    #[serde(default = "default_tftp_bind")]
    pub tftp_bind: String,
    #[serde(default = "default_tftp_port")]
    pub tftp_port: u16,
    #[serde(default)]
    pub tftp_root: String,
    #[serde(default = "default_on")]
    pub tftp_allow_upload: bool,
    #[serde(default = "default_on")]
    pub tftp_allow_download: bool,
    #[serde(default = "default_on")]
    pub tftp_overwrite: bool,
    /// Empty means `<dataDir>/logs`.
    #[serde(default)]
    pub log_dir: String,
    #[serde(default = "default_log_mode")]
    pub log_mode: String,
    #[serde(default)]
    pub log_timestamps: bool,
    #[serde(default = "default_scrollback")]
    pub scrollback_lines: usize,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_data_dir() -> String {
    "data".into()
}
fn default_theme() -> String {
    "dark".into()
}
fn default_language() -> String {
    "auto".into()
}
fn default_font_size() -> f32 {
    14.0
}
fn default_button_group() -> String {
    "All".into()
}
fn default_tftp_bind() -> String {
    "0.0.0.0".into()
}
fn default_tftp_port() -> u16 {
    69
}
fn default_on() -> bool {
    true
}
fn default_log_mode() -> String {
    "clean".into()
}
fn default_scrollback() -> usize {
    1500
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            theme: default_theme(),
            language: default_language(),
            font_size: default_font_size(),
            sidebar_collapsed: false,
            quick_button_group: default_button_group(),
            tftp_bind: default_tftp_bind(),
            tftp_port: default_tftp_port(),
            tftp_root: String::new(),
            tftp_allow_upload: true,
            tftp_allow_download: true,
            tftp_overwrite: true,
            log_dir: String::new(),
            log_mode: default_log_mode(),
            log_timestamps: false,
            scrollback_lines: default_scrollback(),
            extra: serde_json::Map::new(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let result = self.save_inner(path);
        if let Err(e) = &result {
            crate::applog::error(&format!("config.json save failed: {e}"));
        }
        result
    }

    fn save_inner(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into());
        atomic_write(path, text.as_bytes())
    }

    /// Scrollback stored in `config.json`, clamped to a usable range.
    pub fn clamped_scrollback(&self) -> usize {
        self.scrollback_lines.clamp(100, 50_000)
    }

    /// Resolve `data_dir` against the directory that contains `config.json`.
    pub fn resolved_data_dir(&self, config_path: &Path) -> PathBuf {
        let raw = PathBuf::from(&self.data_dir);
        if raw.is_absolute() {
            raw
        } else {
            config_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(raw)
        }
    }
}

/// Directory that holds the running executable, falling back to `.`.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Locate `config.json`: prefer the executable directory (portable layout),
/// then the current working directory (convenient for `cargo run`).
pub fn find_config_path() -> PathBuf {
    let exe = exe_dir().join("config.json");
    if exe.exists() {
        return exe;
    }
    let cwd = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("config.json");
    if cwd.exists() {
        return cwd;
    }
    // Portable default: write next to the binary when possible.
    if exe_dir().join("omnicrt-native").exists()
        || exe_dir().join("omnicrt-native.exe").exists()
        || cfg!(not(debug_assertions))
    {
        exe
    } else {
        cwd
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_camel_case() {
        let mut cfg = AppConfig::default();
        cfg.data_dir = "D:/omni/data".into();
        cfg.theme = "crt-green".into();
        cfg.font_size = 16.0;
        cfg.sidebar_collapsed = true;
        cfg.quick_button_group = "Cisco".into();
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("dataDir"));
        assert!(json.contains("fontSize"));
        assert!(json.contains("sidebarCollapsed"));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.data_dir, "D:/omni/data");
        assert_eq!(back.theme, "crt-green");
        assert!(back.sidebar_collapsed);
        assert_eq!(back.clamped_scrollback(), 1500);
    }

    #[test]
    fn scrollback_is_clamped() {
        let mut cfg = AppConfig::default();
        cfg.scrollback_lines = 10;
        assert_eq!(cfg.clamped_scrollback(), 100);
        cfg.scrollback_lines = 80_000;
        assert_eq!(cfg.clamped_scrollback(), 50_000);
        cfg.scrollback_lines = 2000;
        assert_eq!(cfg.clamped_scrollback(), 2000);
    }

    #[test]
    fn config_preserves_unknown_fields() {
        let raw = r#"{"dataDir":"data","legacyFlag":true,"theme":"amber"}"#;
        let cfg: AppConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(cfg.theme, "amber");
        assert_eq!(
            cfg.extra.get("legacyFlag").and_then(|v| v.as_bool()),
            Some(true)
        );
        let out = serde_json::to_value(&cfg).unwrap();
        assert_eq!(out["legacyFlag"], true);
    }
}
