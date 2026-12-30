//! Windows integration helpers for the ONU MAC password vault:
//! direct-link ARP resolution, DPAPI cipher wiring, per-tab state, and display formatting.

use chrono::{Local, TimeZone};
use omnicrt_native::encoding::StreamDecoder;
use omnicrt_native::macvault::{
    Action, CipherFns, LoginSession, Record, StartupBuffer, Vault,
};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::HWND;

pub(super) const VAULT_FILE_NAME: &str = "onu-credentials.json";

pub(super) enum VaultState {
    Unloaded,
    Loaded(Vault),
    /// Decryption, format, or version error. Never overwrite the damaged file.
    Broken(String),
}

pub(super) struct ArpResult {
    pub tab_id: u64,
    pub generation: u64,
    pub lookup: MacLookup,
}

pub(super) struct PendingVaultUpdate {
    pub old: Record,
    pub new: Record,
    pub vault_path: PathBuf,
}

pub(super) struct TabVault {
    pub generation: u64,
    pub session: LoginSession,
    pub startup: Option<StartupBuffer>,
    pub mac: Option<String>,
    pub port: u16,
    pub vault_path: PathBuf,
    pub input_decoder: StreamDecoder,
    /// Last MAC lookup for this connection (success or failure).
    pub lookup: Option<MacLookup>,
    /// Why this Telnet connection is not being recorded, if it was skipped.
    pub skip: Option<String>,
    /// A lookup thread is running and its result has not arrived yet.
    pub lookup_pending: bool,
    /// Recent completed output lines, kept only for stuck diagnostics.
    pub diag_lines: std::collections::VecDeque<String>,
    pub diag_partial: String,
    /// Recently typed input lines, used only to mask echoes in the log.
    pub diag_typed: std::collections::VecDeque<String>,
    pub diag_typed_partial: String,
    /// When the login flow entered a state that waits for the device.
    pub diag_wait_since: Option<std::time::Instant>,
    pub diag_wait_state: &'static str,
    pub diag_stuck_logged: bool,
}

const DIAG_LINES: usize = 6;
const DIAG_LINE_CAP: usize = 240;


impl TabVault {
    pub fn new(encoding: &str) -> Self {
        Self {
            generation: 0,
            session: LoginSession::inactive(),
            startup: None,
            mac: None,
            port: 0,
            vault_path: PathBuf::new(),
            input_decoder: StreamDecoder::new(encoding),
            lookup: None,
            skip: None,
            lookup_pending: false,
            diag_lines: std::collections::VecDeque::new(),
            diag_partial: String::new(),
            diag_typed: std::collections::VecDeque::new(),
            diag_typed_partial: String::new(),
            diag_wait_since: None,
            diag_wait_state: "",
            diag_stuck_logged: false,
        }
    }

    /// Stop capturing/autofilling and invalidate any in-flight ARP result.
    pub fn reset(&mut self, encoding: &str) {
        self.generation = self.generation.wrapping_add(1);
        self.session.disable();
        self.startup = None;
        self.mac = None;
        self.port = 0;
        self.vault_path.clear();
        self.input_decoder = StreamDecoder::new(encoding);
        self.lookup = None;
        self.skip = None;
        self.lookup_pending = false;
    }

    /// Record why this connection is not captured, keeping the endpoints for display.
    pub fn mark_skipped(&mut self, encoding: &str, reason: String, lookup: Option<MacLookup>) {
        self.reset(encoding);
        self.skip = Some(reason);
        self.lookup = lookup;
    }

    fn remember_output(&mut self, text: &str) {
        if !omnicrt_native::applog::enabled() {
            return;
        }
        for c in text.chars() {
            if c == '\n' || c == '\r' {
                if !self.diag_partial.trim().is_empty() {
                    if self.diag_lines.len() >= DIAG_LINES {
                        self.diag_lines.pop_front();
                    }
                    self.diag_lines.push_back(std::mem::take(&mut self.diag_partial));
                } else {
                    self.diag_partial.clear();
                }
            } else if self.diag_partial.len() < DIAG_LINE_CAP {
                self.diag_partial.push(c);
            }
        }
    }

    fn remember_input(&mut self, text: &str) {
        if !omnicrt_native::applog::enabled() {
            return;
        }
        for c in text.chars() {
            if c == '\r' || c == '\n' {
                let line = std::mem::take(&mut self.diag_typed_partial);
                if line.chars().count() >= 2 {
                    if self.diag_typed.len() >= 4 {
                        self.diag_typed.pop_front();
                    }
                    self.diag_typed.push_back(line);
                }
            } else if !c.is_control() && self.diag_typed_partial.len() < 128 {
                self.diag_typed_partial.push(c);
            }
        }
    }

    /// Known credentials of the stored record plus recently typed input.
    pub fn diag_secrets(&self) -> Vec<String> {
        let mut out: Vec<String> = self.diag_typed.iter().cloned().collect();
        if self.diag_typed_partial.chars().count() >= 2 {
            out.push(self.diag_typed_partial.clone());
        }
        out
    }

    pub fn feed_output(&mut self, text: &str) -> Vec<Action> {
        self.remember_output(text);
        if let Some(buf) = self.startup.as_mut() {
            buf.feed_output(text);
            Vec::new()
        } else {
            self.session.feed_output(text)
        }
    }

    pub fn feed_input_bytes(&mut self, data: &[u8]) -> Vec<Action> {
        if self.startup.is_none() && !self.session.is_active() {
            return Vec::new();
        }
        let text = self.input_decoder.decode(data, false);
        if text.is_empty() {
            return Vec::new();
        }
        self.remember_input(&text);
        if let Some(buf) = self.startup.as_mut() {
            buf.feed_input(&text);
            Vec::new()
        } else {
            self.session.feed_input(&text)
        }
    }
}

pub(super) fn onu_cipher() -> CipherFns<fn(&[u8]) -> Option<Vec<u8>>, fn(&[u8]) -> Option<Vec<u8>>> {
    CipherFns::new(
        super::ai_net::protect_onu_vault,
        super::ai_net::unprotect_onu_vault,
    )
}

pub(super) fn to_ipv4(ip: IpAddr) -> Option<Ipv4Addr> {
    match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    }
}

/// Same lookup code the standalone `macprobe` example runs.
pub(super) use omnicrt_native::maclookup::{resolve_on_link, MacLookup};

/// Build a Yes/No confirmation prompt that never discloses passwords in clear text.
pub(super) fn format_update_prompt(old: &Record, new: &Record) -> String {
    let zh = omnicrt_native::i18n::is_zh();
    let mut parts = Vec::new();
    if old.username != new.username {
        parts.push(if zh { "用户名" } else { "username" });
    }
    if old.password != new.password {
        parts.push(if zh { "一级登录密码" } else { "login password" });
    }
    if old.enable_password != new.enable_password {
        parts.push(if zh { "二级密码 (enable)" } else { "enable password" });
    }
    if zh {
        let what = if parts.is_empty() { "凭据".to_string() } else { parts.join("、") };
        format!("设备 {}（端口 {}）的{}已变化，是否更新已保存的记录？", new.mac, new.port, what)
    } else {
        let what = if parts.is_empty() { "credentials".to_string() } else { parts.join(", ") };
        format!("The {} for device {} (port {}) changed. Update the saved record?", what, new.mac, new.port)
    }
}

pub(super) fn format_unix_time(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "-".to_string())
}

/// Format a list row without ever including plaintext passwords.
pub(super) fn format_record_row(r: &Record) -> String {
    let zh = omnicrt_native::i18n::is_zh();
    let en = match (r.enable_password.is_some(), zh) {
        (true, true) => "二级:有",
        (false, true) => "二级:无",
        (true, false) => "Enable:Yes",
        (false, false) => "Enable:No",
    };
    let note = r
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let ts = format_unix_time(r.updated);
    let auto = if zh {
        let on_off = |on: bool| if on { "开" } else { "关" };
        format!("自动:{} / 提权:{}", on_off(r.auto_login), on_off(r.auto_enable))
    } else {
        let on_off = |on: bool| if on { "On" } else { "Off" };
        format!("Auto:{} / En:{}", on_off(r.auto_login), on_off(r.auto_enable))
    };
    if note.is_empty() {
        format!(
            "{}  |  :{}  |  {}  |  {}  |  {}  |  {}",
            r.mac, r.port, r.username, en, auto, ts
        )
    } else {
        format!(
            "{}  |  :{}  |  {}  |  {}  |  {}  |  {}  |  {}",
            r.mac, r.port, r.username, en, auto, note, ts
        )
    }
}

/// What the password manager shows about the active tab, plus the device it
/// should preselect (MAC, port) when that tab has a known MAC.
pub(super) struct TabVaultStatus {
    pub text: String,
    pub device: Option<(String, u16)>,
}

impl TabVault {
    /// Multi-line status for the password manager.
    pub fn describe(&self, enabled: bool, connected: bool, protocol: &str) -> TabVaultStatus {
        let zh = omnicrt_native::i18n::is_zh();
        let mut lines = Vec::new();
        if zh {
            lines.push(format!(
                "自动保存并填充：{}",
                if enabled { "已开启（按各记录的自动登录、自动提权设置执行）" } else { "已关闭" }
            ));
            if !connected {
                lines.push("当前标签未连接".to_string());
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            if !protocol.eq_ignore_ascii_case("telnet") {
                lines.push(format!("当前标签是 {protocol} 连接，只有 Telnet 23/26 会按 MAC 记录密码"));
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            if let Some(skip) = &self.skip {
                if let Some(l) = &self.lookup {
                    lines.push(format!("当前连接：{} → {}（端口 {}）", l.local, l.peer, self.port));
                } else if self.port != 0 {
                    lines.push(format!("当前连接：Telnet 端口 {}", self.port));
                }
                lines.push(skip.clone());
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            match &self.lookup {
                Some(l) => lines.push(format!("当前连接：{}", l.describe_ui())),
                None if self.lookup_pending => {
                    lines.push(format!("当前连接：Telnet 端口 {}，正在识别设备 MAC…", self.port))
                }
                None => lines.push("当前连接：尚未取得连接地址".to_string()),
            }
            if self.lookup_pending {
                lines.push("记录状态：等待 MAC 识别结果".to_string());
            } else if self.mac.is_none() && self.lookup.as_ref().is_some_and(|l| l.mac.is_none()) {
                lines.push("记录状态：没有识别到设备 MAC，本次连接不记录".to_string());
            } else {
                lines.push(format!("记录状态：{}", self.session.status_text()));
            }
        } else {
            lines.push(format!(
                "Auto-save and autofill: {}",
                if enabled { "Enabled (per-record auto-login and auto-enable apply)" } else { "Disabled" }
            ));
            if !connected {
                lines.push("Active tab is not connected".to_string());
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            if !protocol.eq_ignore_ascii_case("telnet") {
                lines.push(format!("Active tab uses {protocol}; only Telnet port 23/26 tracks passwords by MAC"));
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            if let Some(skip) = &self.skip {
                if let Some(l) = &self.lookup {
                    lines.push(format!("Connection: {} -> {} (port {})", l.local, l.peer, self.port));
                } else if self.port != 0 {
                    lines.push(format!("Connection: Telnet port {}", self.port));
                }
                lines.push(skip.clone());
                return TabVaultStatus { text: lines.join("\r\n"), device: None };
            }
            match &self.lookup {
                Some(l) => lines.push(format!("Connection: {}", l.describe_ui())),
                None if self.lookup_pending => {
                    lines.push(format!("Connection: Telnet port {}, resolving device MAC...", self.port))
                }
                None => lines.push("Connection: peer address not available yet".to_string()),
            }
            if self.lookup_pending {
                lines.push("Status: waiting for MAC lookup".to_string());
            } else if self.mac.is_none() && self.lookup.as_ref().is_some_and(|l| l.mac.is_none()) {
                lines.push("Status: device MAC not resolved; not tracking".to_string());
            } else {
                lines.push(format!("Status: {}", self.session.status_text()));
            }
        }
        let device = self.mac.clone().map(|m| (m, self.port));
        TabVaultStatus { text: lines.join("\r\n"), device }
    }
}

// ---------------------------------------------------------------------------
// Import / export for the password manager dialog.
// ---------------------------------------------------------------------------

/// File picker for CSV / JSON export files. Returns the chosen path.
pub(super) fn pick_transfer_file(owner: HWND, save: bool) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut filter: Vec<u16> = Vec::new();
    let p = omnicrt_native::i18n::pick;
    for part in [
        p("CSV 文件 (*.csv)", "CSV Files (*.csv)"),
        "*.csv",
        p("JSON 文件 (*.json)", "JSON Files (*.json)"),
        "*.json",
        p("所有文件 (*.*)", "All Files (*.*)"),
        "*.*",
    ] {
        filter.extend(part.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    let mut buf: Vec<u16> = vec![0u16; 1024];
    if save {
        for (i, ch) in "onu-passwords.csv".encode_utf16().enumerate() {
            buf[i] = ch;
        }
    }
    let title = super::wide_z(if save {
        p("导出 ONU 密码", "Export ONU Passwords")
    } else {
        p("导入 ONU 密码", "Import ONU Passwords")
    });
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
        | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let mut path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
    if path.as_os_str().is_empty() {
        return None;
    }
    if path.extension().is_none() {
        path.set_extension(if ofn.nFilterIndex == 2 { "json" } else { "csv" });
    }
    Some(path)
}

fn is_json_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

fn yes_no(owner: HWND, text: &str, title: &str) -> bool {
    let t = super::wide_z(text);
    let c = super::wide_z(title);
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            owner,
            t.as_ptr(),
            c.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNO
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_DEFBUTTON2,
        ) == windows_sys::Win32::UI::WindowsAndMessaging::IDYES
    }
}

fn info(owner: HWND, text: &str, title: &str, warn: bool) {
    let t = super::wide_z(text);
    let c = super::wide_z(title);
    let icon = if warn {
        windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING
    } else {
        windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION
    };
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            owner,
            t.as_ptr(),
            c.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK | icon,
        )
    };
}

/// Export the vault in clear text after a warning. Returns a status line, or
/// None when the user cancelled.
pub(super) fn export_vault(app: &mut super::App, owner: HWND) -> Option<String> {
    omnicrt_native::applog::usage("onu vault export");
    app.ensure_vault_loaded();
    let vault = match &app.vault_state {
        VaultState::Loaded(v) => v.clone(),
        VaultState::Broken(e) => return Some(if omnicrt_native::i18n::is_zh() { format!("密码库损坏或无法解密，无法导出：{e}") } else { format!("Vault is corrupted or cannot be decrypted; export failed: {e}") }),
        VaultState::Unloaded => Vault::new(),
    };
    let path = pick_transfer_file(owner, true)?;
    let zh = omnicrt_native::i18n::is_zh();
    let warn = if zh {
        format!("导出的文件包含明文密码，请妥善保管，不要发给别人。\n\n将导出 {} 条记录到：\n{}", vault.len(), path.display())
    } else {
        format!("The exported file contains PLAINTEXT passwords. Keep it safe and do not share it.\n\nExport {} record(s) to:\n{}", vault.len(), path.display())
    };
    let title = if zh { "导出 ONU 密码" } else { "Export ONU Passwords" };
    if !yes_no(owner, &warn, title) {
        return Some(if zh { "已取消导出" } else { "Export canceled" }.to_string());
    }
    let json = is_json_path(&path);
    let text = if json { vault.export_json() } else { vault.export_csv() };
    match std::fs::write(&path, text.as_bytes()) {
        Ok(()) => Some(if zh {
            format!("已导出 {} 条记录到 {}（{}，明文）", vault.len(), path.display(), if json { "JSON" } else { "CSV" })
        } else {
            format!("Exported {} record(s) to {} ({}, plaintext)", vault.len(), path.display(), if json { "JSON" } else { "CSV" })
        }),
        Err(e) => Some(if zh { format!("导出失败：{e}") } else { format!("Export failed: {e}") }),
    }
}

/// Import a CSV/JSON export, merging by MAC + port. Works on a fresh copy of
/// the on-disk vault and only replaces memory after the save succeeds.
pub(super) fn import_vault(app: &mut super::App, owner: HWND) -> Option<String> {
    omnicrt_native::applog::usage("onu vault import");
    let path = pick_transfer_file(owner, false)?;
    app.ensure_vault_loaded();
    let zh = omnicrt_native::i18n::is_zh();
    let title = if zh { "导入 ONU 密码" } else { "Import ONU Passwords" };
    if let VaultState::Broken(e) = &app.vault_state {
        return Some(if zh {
            format!("密码库损坏或无法解密，无法导入（原文件已保留）：{e}")
        } else {
            format!("Vault is corrupted or cannot be decrypted; import aborted (original file kept): {e}")
        });
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => return Some(if zh { format!("读取文件失败：{e}") } else { format!("Failed to read file: {e}") }),
    };
    let text = match omnicrt_native::macvault::decode_import_bytes(&bytes) {
        Ok(t) => t,
        Err(e) => {
            info(owner, &e, title, true);
            return Some(if zh { format!("导入失败：{e}") } else { format!("Import failed: {e}") });
        }
    };
    let vault_path = app.vault_path();
    let cipher = onu_cipher();
    let mut next = match Vault::load(&vault_path, &cipher) {
        Ok(v) => v,
        Err(e) => {
            return Some(if zh {
                format!("密码库文件无法重新读取，未导入（原文件已保留）：{e}")
            } else {
                format!("Could not reload vault file; import aborted (original file kept): {e}")
            });
        }
    };
    let report = match next.import_auto(&text) {
        Ok(r) => r,
        Err(e) => {
            let err_msg = if zh { format!("导入失败：{e}") } else { format!("Import failed: {e}") };
            info(owner, &err_msg, title, true);
            return Some(err_msg);
        }
    };
    if report.added + report.updated > 0 {
        if let Err(e) = next.save(&vault_path, &cipher) {
            return Some(if zh {
                format!("导入后保存失败，未做任何修改：{e}")
            } else {
                format!("Failed to save after import; no changes made: {e}")
            });
        }
        app.vault_state = VaultState::Loaded(next);
        app.sync_all_vault_sessions();
    }
    let mut msg = report.summary();
    if !report.issues.is_empty() {
        msg.push_str("\n");
        for issue in report.issues.iter().take(10) {
            if issue.line == 0 {
                msg.push_str(&format!("\n{}", issue.reason));
            } else if zh {
                msg.push_str(&format!("\n第 {} 行：{}", issue.line, issue.reason));
            } else {
                msg.push_str(&format!("\nLine {}: {}", issue.line, issue.reason));
            }
        }
        if report.issues.len() > 10 {
            if zh {
                msg.push_str(&format!("\n…共 {} 条问题", report.issues.len()));
            } else {
                msg.push_str(&format!("\n... {} issues total", report.issues.len()));
            }
        }
    }
    info(owner, &msg, title, report.skipped > 0);
    Some(if zh {
        format!("导入完成：{}", report.summary())
    } else {
        format!("Import complete: {}", report.summary())
    })
}
