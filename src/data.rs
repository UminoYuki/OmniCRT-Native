use crate::cmdmgr::CommandStore;
use crate::config::atomic_write;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn default_protocol() -> String {
    "ssh".into()
}
fn default_port() -> u16 {
    22
}
fn default_auth() -> String {
    "password".into()
}
fn default_baud() -> u32 {
    9600
}
fn default_databits() -> u8 {
    8
}
fn default_stopbits() -> u8 {
    1
}
fn default_parity() -> String {
    "none".into()
}
fn default_flow() -> String {
    "none".into()
}
fn default_encoding() -> String {
    "utf-8".into()
}
fn default_term() -> String {
    "xterm".into()
}
fn default_keepalive() -> u32 {
    30
}
fn default_anti_idle_interval() -> u32 {
    60
}
fn default_anti_idle_string() -> String {
    "\\r\\n".into()
}
fn default_log_mode() -> String {
    "clean".into()
}
fn default_log_ts_format() -> String {
    "YYYY-MM-DD HH:mm:ss.SSS".into()
}
fn default_theme() -> String {
    "dark".into()
}
fn default_font_size() -> f32 {
    14.0
}
fn default_cursor() -> String {
    "bar".into()
}
fn default_true() -> bool {
    true
}

/// Bookmark / session record. Field names match legacy OmniCRT JSON exactly.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub parent_id: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_auth")]
    pub auth_type: String,
    #[serde(default)]
    pub private_key: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub serial_port: String,
    #[serde(default = "default_baud")]
    pub baud_rate: u32,
    #[serde(default = "default_databits")]
    pub data_bits: u8,
    #[serde(default = "default_stopbits")]
    pub stop_bits: u8,
    #[serde(default = "default_parity")]
    pub parity: String,
    #[serde(default = "default_flow")]
    pub flow_control: String,
    #[serde(default = "default_encoding")]
    pub encoding: String,
    #[serde(default = "default_term")]
    pub terminal_type: String,
    #[serde(default = "default_keepalive")]
    pub keep_alive_interval: u32,
    #[serde(default)]
    pub anti_idle_enabled: bool,
    #[serde(default = "default_anti_idle_interval")]
    pub anti_idle_interval: u32,
    #[serde(default = "new_note_id")]
    pub anti_idle_string: String,
    #[serde(default)]
    pub auto_log: bool,
    #[serde(default)]
    pub log_directory: String,
    #[serde(default = "default_log_mode")]
    pub log_mode: String,
    #[serde(default)]
    pub log_timestamp_enabled: bool,
    #[serde(default = "default_log_ts_format")]
    pub log_timestamp_format: String,
    #[serde(default)]
    pub timestamp_enabled: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_cursor")]
    pub cursor_style: String,
    #[serde(default = "default_true")]
    pub cursor_blink: bool,
    /// Unknown legacy fields are preserved on round-trip.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            protocol: default_protocol(),
            group: String::new(),
            parent_id: String::new(),
            host: String::new(),
            port: default_port(),
            username: String::new(),
            password: String::new(),
            auth_type: default_auth(),
            private_key: String::new(),
            passphrase: String::new(),
            serial_port: String::new(),
            baud_rate: default_baud(),
            data_bits: default_databits(),
            stop_bits: default_stopbits(),
            parity: default_parity(),
            flow_control: default_flow(),
            encoding: default_encoding(),
            terminal_type: default_term(),
            keep_alive_interval: default_keepalive(),
            anti_idle_enabled: false,
            anti_idle_interval: default_anti_idle_interval(),
            anti_idle_string: default_anti_idle_string(),
            auto_log: false,
            log_directory: String::new(),
            log_mode: default_log_mode(),
            log_timestamp_enabled: false,
            log_timestamp_format: default_log_ts_format(),
            timestamp_enabled: false,
            theme: default_theme(),
            font_size: default_font_size(),
            cursor_style: default_cursor(),
            cursor_blink: true,
            extra: serde_json::Map::new(),
        }
    }
}

impl SessionConfig {
    pub fn new_named(name: impl Into<String>) -> Self {
        let mut s = Self::default();
        s.id = Uuid::new_v4().to_string();
        s.name = name.into();
        s
    }

    pub fn display_target(&self) -> String {
        match self.protocol.as_str() {
            "serial" => format!("{} @ {}", self.serial_port, self.baud_rate),
            "telnet" => format!(
                "{}:{}",
                self.host,
                if self.port == 0 { 23 } else { self.port }
            ),
            _ => format!(
                "{}:{}",
                self.host,
                if self.port == 0 { 22 } else { self.port }
            ),
        }
    }

    pub fn effective_port(&self) -> u16 {
        if self.port != 0 {
            self.port
        } else if self.protocol == "telnet" {
            23
        } else {
            22
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub parent_id: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl FolderConfig {
    pub fn new_named(name: impl Into<String>, parent_id: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            parent_id: parent_id.into(),
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickButton {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_action")]
    pub action: String,
    #[serde(default)]
    pub content: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub group: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_action() -> String {
    "send".into()
}
fn default_color() -> String {
    "#3b82f6".into()
}

impl Default for QuickButton {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            action: default_action(),
            content: String::new(),
            color: default_color(),
            group: String::new(),
            extra: serde_json::Map::new(),
        }
    }
}

impl QuickButton {
    pub fn new(
        label: impl Into<String>,
        action: impl Into<String>,
        content: impl Into<String>,
        group: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            label: label.into(),
            action: action.into(),
            content: content.into(),
            color: default_color(),
            group: group.into(),
            extra: serde_json::Map::new(),
        }
    }
}

pub fn default_buttons() -> Vec<QuickButton> {
    vec![
        QuickButton::new("show run", "send", "show running-config\\r", "Cisco"),
        QuickButton::new("show ver", "send", "show version\\r", "Cisco"),
        QuickButton::new("conf t", "send", "configure terminal\\r", "Cisco"),
        QuickButton::new("wr", "send", "write memory\\r", "Cisco"),
        QuickButton::new(
            "display cur",
            "send",
            "display current-configuration\\r",
            "Huawei",
        ),
        QuickButton::new("display ver", "send", "display version\\r", "Huawei"),
        QuickButton::new("sys", "send", "system-view\\r", "Huawei"),
        QuickButton::new("save", "send", "save\\rY\\r", "Huawei"),
        QuickButton::new("Enter", "send", "\\r", "Common"),
        QuickButton::new("Ctrl+C", "hex", "03", "Common"),
        QuickButton::new("Space", "send", " ", "Common"),
        QuickButton::new("q", "send", "q", "Common"),
    ]
}

/// In-memory view of the portable `data/` directory.
fn new_note_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("note-{ms}-{n}")
}
pub const DEFAULT_NOTE_CATEGORIES: &[&str] = &["OLT", "ONT", "Switch", "Other"];

pub fn parse_tags(raw: &str) -> Vec<String> {
    let items: Vec<String> = raw
        .split(|c| matches!(c, ',' | '，' | ';' | '；'))
        .map(|s| s.trim().trim_start_matches('#').trim().to_string())
        .collect();
    normalize_tags(&items)
}

pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in tags {
        let t = raw.trim().trim_start_matches('#').trim();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

pub fn format_tags(tags: &[String]) -> String {
    tags.join(", ")
}

fn default_note_category() -> String {
    "Other".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteEntry {
    #[serde(default = "new_note_id")]
    pub id: String,
    #[serde(default = "default_note_category")]
    pub category: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl NoteEntry {
    pub fn new(
        category: impl Into<String>,
        title: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        let cat = category.into().trim().to_string();
        Self {
            id: new_note_id(),
            category: if cat.is_empty() {
                default_note_category()
            } else {
                cat
            },
            title: title.into(),
            content: content.into(),
            tags: Vec::new(),
            updated_at: String::new(),
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTool {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub args: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesExportBundle {
    #[serde(default = "default_notes_export_version")]
    pub version: u32,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub notes: Vec<NoteEntry>,
}

fn default_notes_export_version() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct Store {
    pub data_dir: PathBuf,
    pub sessions: Vec<SessionConfig>,
    pub folders: Vec<FolderConfig>,
    pub buttons: Vec<QuickButton>,
    pub notes: Vec<NoteEntry>,
    pub tools: Vec<ExternalTool>,
    pub commands: CommandStore,
}

impl Store {
    pub fn load(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        let _ = fs::create_dir_all(&data_dir);
        let sessions = read_json_vec(&data_dir.join("sessions.json"))
            .or_else(|| read_json_vec(&data_dir.join("sessions.backup.json")))
            .unwrap_or_default();
        let folders = read_json_vec(&data_dir.join("folders.json")).unwrap_or_default();
        let buttons = read_json_vec(&data_dir.join("buttons.json")).unwrap_or_else(default_buttons);
        let notes = read_json_vec(&data_dir.join("notes.json")).unwrap_or_default();
        let tools = read_json_vec(&data_dir.join("tools.json")).unwrap_or_default();
        let commands = fs::read_to_string(data_dir.join("commands.json"))
            .ok()
            .and_then(|raw| CommandStore::parse_json(&raw))
            .unwrap_or_default();
        Self {
            data_dir,
            sessions,
            folders,
            buttons,
            notes,
            tools,
            commands,
        }
    }

    pub fn save_sessions(&self) -> std::io::Result<()> {
        write_json_vec(&self.data_dir.join("sessions.json"), &self.sessions)?;
        // Dual-write for crash safety, matching legacy OmniCRT.
        write_json_vec(&self.data_dir.join("sessions.backup.json"), &self.sessions)?;
        Ok(())
    }

    pub fn save_folders(&self) -> std::io::Result<()> {
        write_json_vec(&self.data_dir.join("folders.json"), &self.folders)
    }

    pub fn save_buttons(&self) -> std::io::Result<()> {
        write_json_vec(&self.data_dir.join("buttons.json"), &self.buttons)
    }

    pub fn save_notes(&self) -> std::io::Result<()> {
        write_json_vec(&self.data_dir.join("notes.json"), &self.notes)
    }

    pub fn save_tools(&self) -> std::io::Result<()> {
        write_json_vec(&self.data_dir.join("tools.json"), &self.tools)
    }

    pub fn save_commands(&self) -> std::io::Result<()> {
        let text = self.commands.to_json_pretty();
        let result = atomic_write(&self.data_dir.join("commands.json"), text.as_bytes());
        if let Err(e) = &result {
            crate::applog::error(&format!("commands.json save failed: {e}"));
        }
        result
    }

    pub fn note_tags(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for note in &self.notes {
            for t in &note.tags {
                let c = t.trim();
                if !c.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                    out.push(c.to_string());
                }
            }
        }
        out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        out
    }

    pub fn note_categories(&self) -> Vec<String> {
        let mut out: Vec<String> = DEFAULT_NOTE_CATEGORIES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for note in &self.notes {
            let c = note.category.trim();
            if !c.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                out.push(c.to_string());
            }
        }
        out
    }

    pub fn export_notes_json(&self, extra_categories: &[String]) -> Result<String, serde_json::Error> {
        let mut categories = self.note_categories();
        for c in extra_categories {
            let trimmed = c.trim();
            if !trimmed.is_empty() && !categories.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
                categories.push(trimmed.to_string());
            }
        }
        let bundle = NotesExportBundle {
            version: 1,
            categories,
            notes: self.notes.clone(),
        };
        serde_json::to_string_pretty(&bundle)
    }

    /// Merge imported JSON (either `NotesExportBundle` or a raw `Vec<NoteEntry>`) into `self.notes`.
    /// Returns `(added, updated, imported_categories)`.
    pub fn import_notes_json(&mut self, raw: &str) -> Result<(usize, usize, Vec<String>), String> {
        let trimmed = raw.trim_start_matches('\u{feff}').trim();
        let (incoming_notes, mut incoming_cats) =
            if let Ok(bundle) = serde_json::from_str::<NotesExportBundle>(trimmed) {
                (bundle.notes, bundle.categories)
            } else if let Ok(list) = serde_json::from_str::<Vec<NoteEntry>>(trimmed) {
                (list, Vec::new())
            } else {
                return Err(crate::i18n::pick("JSON 格式无效，需为 OmniCRT 笔记导出文件或笔记数组", "Invalid JSON; expected an OmniCRT notes export or JSON array").into());
            };

        let mut added = 0usize;
        let mut updated = 0usize;
        for mut entry in incoming_notes {
            entry.category = entry.category.trim().to_string();
            if entry.category.is_empty() {
                entry.category = default_note_category();
            }
            if !incoming_cats
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&entry.category))
            {
                incoming_cats.push(entry.category.clone());
            }
            let title_trim = entry.title.trim().to_string();
            let content_trim = entry.content.trim().to_string();
            if title_trim.is_empty() && content_trim.is_empty() {
                continue;
            }
            entry.title = title_trim;

            let existing_idx = self.notes.iter().position(|n| {
                (!entry.id.trim().is_empty() && n.id == entry.id)
                    || (n.category.eq_ignore_ascii_case(&entry.category)
                        && n.title.eq_ignore_ascii_case(&entry.title))
            });
            entry.tags = normalize_tags(&entry.tags);
            if let Some(idx) = existing_idx {
                let target = &mut self.notes[idx];
                if target.category != entry.category
                    || target.title != entry.title
                    || target.content != entry.content
                    || target.tags != entry.tags
                {
                    target.category = entry.category;
                    target.title = entry.title;
                    target.content = entry.content;
                    target.tags = entry.tags;
                    if !entry.updated_at.is_empty() {
                        target.updated_at = entry.updated_at;
                    }
                    updated += 1;
                }
            } else {
                if entry.id.trim().is_empty() || self.notes.iter().any(|n| n.id == entry.id) {
                    entry.id = new_note_id();
                }
                self.notes.push(entry);
                added += 1;
            }
        }
        Ok((added, updated, incoming_cats))
    }

    pub fn save_all(&self) -> std::io::Result<()> {
        self.save_sessions()?;
        self.save_folders()?;
        self.save_buttons()?;
        self.save_notes()?;
        self.save_commands()?;
        Ok(())
    }

    pub fn session_by_id(&self, id: &str) -> Option<&SessionConfig> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn session_by_id_mut(&mut self, id: &str) -> Option<&mut SessionConfig> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }
}

fn read_json_vec<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<Vec<T>> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json_vec<T: Serialize>(path: &Path, value: &Vec<T>) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "[]".into());
    let result = atomic_write(path, text.as_bytes());
    if let Err(e) = &result {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::applog::error(&format!("{name} save failed: {e}"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY_SESSION: &str = r#"[
      {
        "id": "sess-1",
        "name": "Core-SW1",
        "protocol": "ssh",
        "group": "DC",
        "parentId": "folder-1",
        "host": "10.0.0.1",
        "port": 22,
        "username": "admin",
        "password": "secret",
        "authType": "password",
        "privateKey": "",
        "passphrase": "",
        "serialPort": "",
        "baudRate": 9600,
        "dataBits": 8,
        "stopBits": 1,
        "parity": "none",
        "flowControl": "none",
        "encoding": "gbk",
        "terminalType": "vt100",
        "keepAliveInterval": 30,
        "antiIdleEnabled": true,
        "antiIdleInterval": 45,
        "antiIdleString": "\\x00",
        "autoLog": true,
        "logDirectory": "",
        "logMode": "clean",
        "logTimestampEnabled": true,
        "logTimestampFormat": "YYYY-MM-DD HH:mm:ss.SSS",
        "timestampEnabled": true,
        "theme": "crt-green",
        "fontSize": 15,
        "cursorStyle": "underline",
        "cursorBlink": false,
        "legacyNote": "keep-me",
        "customTag": 7
      }
    ]"#;

    const LEGACY_FOLDER: &str = r#"[
      {"id":"folder-1","name":"DC","parentId":"","color":"blue"}
    ]"#;

    const LEGACY_BUTTON: &str = r##"[
      {"id":"btn-1","label":"show run","action":"send","content":"show running-config\\r","color":"#22c55e","group":"Cisco","hotkey":"F2"}
    ]"##;

    #[test]
    fn sessions_round_trip_preserves_unknown_fields() {
        let sessions: Vec<SessionConfig> = serde_json::from_str(LEGACY_SESSION).unwrap();
        assert_eq!(sessions.len(), 1);
        let s = &sessions[0];
        assert_eq!(s.id, "sess-1");
        assert_eq!(s.parent_id, "folder-1");
        assert_eq!(s.auth_type, "password");
        assert_eq!(s.encoding, "gbk");
        assert_eq!(s.terminal_type, "vt100");
        assert!(s.anti_idle_enabled);
        assert_eq!(s.anti_idle_string, "\\x00");
        assert_eq!(s.cursor_style, "underline");
        assert!(!s.cursor_blink);
        assert_eq!(
            s.extra.get("legacyNote").and_then(|v| v.as_str()),
            Some("keep-me")
        );
        assert_eq!(s.extra.get("customTag").and_then(|v| v.as_i64()), Some(7));

        let out = serde_json::to_value(&sessions).unwrap();
        assert_eq!(out[0]["parentId"], "folder-1");
        assert_eq!(out[0]["authType"], "password");
        assert_eq!(out[0]["keepAliveInterval"], 30);
        assert_eq!(out[0]["antiIdleEnabled"], true);
        assert_eq!(out[0]["logTimestampEnabled"], true);
        assert_eq!(out[0]["legacyNote"], "keep-me");
        assert_eq!(out[0]["customTag"], 7);
        // camelCase, never snake_case
        assert!(out[0].get("parent_id").is_none());
        assert!(out[0].get("auth_type").is_none());
    }

    #[test]
    fn folders_round_trip_preserves_unknown_fields() {
        let folders: Vec<FolderConfig> = serde_json::from_str(LEGACY_FOLDER).unwrap();
        assert_eq!(folders[0].id, "folder-1");
        assert_eq!(folders[0].name, "DC");
        assert_eq!(
            folders[0].extra.get("color").and_then(|v| v.as_str()),
            Some("blue")
        );
        let out = serde_json::to_value(&folders).unwrap();
        assert_eq!(out[0]["parentId"], "");
        assert_eq!(out[0]["color"], "blue");
    }

    #[test]
    fn tools_round_trip_preserves_unknown_fields() {
        let dir = std::env::temp_dir().join(format!("omnicrt-tools-test-{}", uuid::Uuid::new_v4()));
        let mut store = Store::load(&dir);
        let mut extra = serde_json::Map::new();
        extra.insert("icon".into(), serde_json::Value::String("key.ico".into()));
        store.tools.push(ExternalTool {
            id: "tool-1".into(),
            name: "Telnet 密码工具".into(),
            path: r"D:\Tools\telnet_pwd.exe".into(),
            args: "--mode=fast".into(),
            extra,
        });
        store.save_tools().unwrap();
        let loaded = Store::load(&dir);
        assert_eq!(loaded.tools.len(), 1);
        assert_eq!(loaded.tools[0].name, "Telnet 密码工具");
        assert_eq!(loaded.tools[0].path, r"D:\Tools\telnet_pwd.exe");
        assert_eq!(loaded.tools[0].args, "--mode=fast");
        assert_eq!(
            loaded.tools[0].extra.get("icon").and_then(|v| v.as_str()),
            Some("key.ico")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notes_round_trip_preserves_unknown_fields() {
        let raw = r#"[{"id":"n1","category":"OLT","title":"光衰查询","content":"display ont optical-info 0 all","customTag":"huawei"}]"#;
        let notes: Vec<NoteEntry> = serde_json::from_str(raw).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].category, "OLT");
        assert_eq!(notes[0].title, "光衰查询");
        let encoded = serde_json::to_string(&notes).unwrap();
        assert!(encoded.contains("customTag"));
    }

    #[test]
    fn store_note_categories_include_defaults_and_custom() {
        let dir = std::env::temp_dir().join(format!("omnicrt-notes-test-{}", new_note_id()));
        let mut store = Store::load(&dir);
        store.notes.push(NoteEntry::new("Router", "BGP状态", "display bgp peer"));
        store.save_notes().unwrap();
        let reloaded = Store::load(&dir);
        assert_eq!(reloaded.notes.len(), 1);
        assert_eq!(reloaded.notes[0].category, "Router");
        let cats = reloaded.note_categories();
        assert!(cats.iter().any(|c| c == "OLT"));
        assert!(cats.iter().any(|c| c == "ONT"));
        assert!(cats.iter().any(|c| c == "Switch"));
        assert!(cats.iter().any(|c| c == "Router"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn notes_export_and_import_bundle_and_raw_array() {
        let dir = std::env::temp_dir().join(format!("omnicrt-notes-imp-{}", new_note_id()));
        let mut src = Store::load(&dir);
        src.notes.push(NoteEntry::new("OLT", "查光衰", "display ont optical-info 0 all"));
        src.notes.push(NoteEntry::new("ONT", "抓TR069日志", "tail -f /var/tr.log &"));
        let json = src.export_notes_json(&["华为OLT".into()]).unwrap();
        assert!(json.contains("华为OLT"));
        assert!(json.contains("抓TR069日志"));

        let mut dst = Store::load(&dir);
        let (added, updated, cats) = dst.import_notes_json(&json).unwrap();
        assert_eq!(added, 2);
        assert_eq!(updated, 0);
        assert!(cats.iter().any(|c| c == "华为OLT"));

        // Re-importing identical data is a no-op; modified content updates in place.
        let (added2, updated2, _) = dst.import_notes_json(&json).unwrap();
        assert_eq!((added2, updated2), (0, 0));

        let raw_arr = r#"[{"category":"ONT","title":"抓TR069日志","content":"tail -f /var/tr.log"},{"category":"Switch","title":"看MAC","content":"display mac-address"}]"#;
        let (added3, updated3, _) = dst.import_notes_json(raw_arr).unwrap();
        assert_eq!((added3, updated3), (1, 1));
        assert_eq!(dst.notes.len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn note_tags_parse_dedupe_and_round_trip() {
        let parsed = parse_tags("#博通, 海思，AN5516; 博通,  ");
        assert_eq!(parsed, vec!["博通", "海思", "AN5516"]);
        assert_eq!(format_tags(&parsed), "博通, 海思, AN5516");

        let dir = std::env::temp_dir().join(format!("omnicrt-tags-test-{}", new_note_id()));
        let mut store = Store::load(&dir);
        let mut n = NoteEntry::new("ONT", "抓log", "tail -f /var/tr.log");
        n.tags = parsed;
        store.notes.push(n);
        store.save_notes().unwrap();

        let reloaded = Store::load(&dir);
        assert_eq!(reloaded.notes[0].tags, vec!["博通", "海思", "AN5516"]);
        let all_tags = reloaded.note_tags();
        assert_eq!(all_tags.len(), 3);
        assert!(all_tags.iter().any(|t| t == "AN5516"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn buttons_round_trip_preserves_unknown_fields() {
        let buttons: Vec<QuickButton> = serde_json::from_str(LEGACY_BUTTON).unwrap();
        assert_eq!(buttons[0].label, "show run");
        assert_eq!(buttons[0].action, "send");
        assert_eq!(buttons[0].group, "Cisco");
        assert_eq!(
            buttons[0].extra.get("hotkey").and_then(|v| v.as_str()),
            Some("F2")
        );
        let out = serde_json::to_value(&buttons).unwrap();
        assert_eq!(out[0]["hotkey"], "F2");
        assert!(out[0].get("hot_key").is_none());
    }

    #[test]
    fn store_dual_writes_sessions_backup() {
        let dir = std::env::temp_dir().join(format!("omnicrt-store-{}", Uuid::new_v4()));
        let mut store = Store::load(&dir);
        store.sessions.push(SessionConfig::new_named("lab"));
        store.save_all().unwrap();
        assert!(dir.join("sessions.json").exists());
        assert!(dir.join("sessions.backup.json").exists());
        let reloaded = Store::load(&dir);
        assert_eq!(reloaded.sessions.len(), 1);
        assert_eq!(reloaded.sessions[0].name, "lab");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: SessionConfig = serde_json::from_str(r#"{"name":"x"}"#).unwrap();
        assert_eq!(s.protocol, "ssh");
        assert_eq!(s.port, 22);
        assert_eq!(s.encoding, "utf-8");
        assert_eq!(s.baud_rate, 9600);
        assert!(s.cursor_blink);
    }
}
