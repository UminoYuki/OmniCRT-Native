//! Local ONU credentials keyed by device MAC and Telnet port.
//! Platform-independent: encryption, networking and UI are supplied by the host.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::fs;
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LINE: usize = 1024;
const MAX_QUEUE: usize = 64;
const MAX_STARTUP: usize = 64 * 1024;

fn wipe(s: &mut String) {
    // Best effort: remove credentials from buffers we own.
    unsafe {
        for b in s.as_mut_vec().iter_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    s.clear();
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}
impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn take_secret(s: &mut Secret) -> Secret {
    Secret(std::mem::take(&mut s.0))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidMac,
    InvalidRecord,
    Encryption,
    Decryption,
    Format,
    UnsupportedVersion,
    Conflict,
    NotFound,
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let zh = crate::i18n::is_zh();
        f.write_str(match (self, zh) {
            (Error::InvalidMac, true) => "无效的设备 MAC 地址",
            (Error::InvalidMac, false) => "Invalid device MAC address",
            (Error::InvalidRecord, true) => "无效的密码记录",
            (Error::InvalidRecord, false) => "Invalid credential record",
            (Error::Encryption, true) => "密码加密失败，未保存",
            (Error::Encryption, false) => "Password encryption failed; not saved",
            (Error::Decryption, true) => "密码解密失败",
            (Error::Decryption, false) => "Password decryption failed",
            (Error::Format, true) => "密码库格式错误",
            (Error::Format, false) => "Invalid password vault format",
            (Error::UnsupportedVersion, true) => "不支持的密码库版本",
            (Error::UnsupportedVersion, false) => "Unsupported password vault version",
            (Error::Conflict, true) => "密码记录已被修改",
            (Error::Conflict, false) => "Credential record was modified",
            (Error::NotFound, true) => "密码记录不存在",
            (Error::NotFound, false) => "Credential record not found",
            (Error::Io(_), true) => "密码库读写失败",
            (Error::Io(_), false) => "Password vault read/write failed",
        })
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e.kind())
    }
}
pub type Result<T> = std::result::Result<T, Error>;

pub fn format_mac(bytes: [u8; 6]) -> Result<String> {
    if bytes == [0; 6] || bytes[0] & 1 != 0 {
        return Err(Error::InvalidMac);
    }
    Ok(bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(":"))
}

/// Accepts colon, hyphen, Cisco dotted and compact forms.
pub fn normalize_mac(input: &str) -> Result<String> {
    let s = input.trim();
    if !s.is_ascii() {
        return Err(Error::InvalidMac);
    }
    let compact = if s.len() == 17 && (s.contains(':') || s.contains('-')) {
        let sep = if s.contains(':') { ':' } else { '-' };
        let parts: Vec<_> = s.split(sep).collect();
        if parts.len() != 6 || parts.iter().any(|p| p.len() != 2) {
            return Err(Error::InvalidMac);
        }
        parts.concat()
    } else if s.len() == 14 && s.contains('.') {
        let parts: Vec<_> = s.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|p| p.len() != 4) {
            return Err(Error::InvalidMac);
        }
        parts.concat()
    } else if s.len() == 12 {
        s.to_string()
    } else {
        return Err(Error::InvalidMac);
    };
    if compact.len() != 12 || !compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::InvalidMac);
    }
    let mut bytes = [0u8; 6];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&compact[i * 2..i * 2 + 2], 16).map_err(|_| Error::InvalidMac)?;
    }
    format_mac(bytes)
}

pub fn same_subnet(local: Ipv4Addr, peer: Ipv4Addr, prefix_len: u8) -> bool {
    if prefix_len == 0 || prefix_len > 32 {
        return false;
    }
    if peer.is_unspecified()
        || peer.is_loopback()
        || peer.is_multicast()
        || peer.is_broadcast()
        || local == peer
    {
        return false;
    }
    let mask = u32::MAX << (32 - prefix_len);
    (u32::from(local) & mask) == (u32::from(peer) & mask)
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// In-memory credential. Intentionally does not implement Serialize:
/// persist through Vault::to_json so passwords are always encrypted.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    pub mac: String,
    pub port: u16,
    pub username: String,
    pub password: Secret,
    pub enable_password: Option<Secret>,
    pub note: Option<String>,
    /// Unix timestamp in seconds.
    pub updated: i64,
    pub auto_login: bool,
    pub auto_enable: bool,
}

impl Record {
    pub fn new(
        mac: &str,
        port: u16,
        username: impl Into<String>,
        password: impl Into<Secret>,
    ) -> Result<Self> {
        let mut r = Self {
            mac: normalize_mac(mac)?,
            port,
            username: username.into(),
            password: password.into(),
            enable_password: None,
            note: None,
            updated: now(),
            auto_login: true,
            auto_enable: true,
        };
        r.validate()?;
        Ok(r)
    }

    fn validate(&mut self) -> Result<()> {
        self.mac = normalize_mac(&self.mac)?;
        let bad = |s: &str| s.chars().any(|c| c.is_control()) || s.len() > MAX_LINE;
        if self.port == 0
            || self.username.is_empty()
            || self.password.is_empty()
            || bad(&self.username)
            || bad(self.password.expose())
            || self
                .enable_password
                .as_ref()
                .is_some_and(|p| p.is_empty() || bad(p.expose()))
        {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }

    fn key(&self) -> (String, u16) {
        (self.mac.clone(), self.port)
    }
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record")
            .field("mac", &self.mac)
            .field("port", &self.port)
            .field("username", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .field(
                "enable_password",
                &self.enable_password.as_ref().map(|_| "[REDACTED]"),
            )
            .field("updated", &self.updated)
            .finish()
    }
}

pub trait Cipher {
    fn encrypt(&self, plain: &[u8]) -> Option<Vec<u8>>;
    fn decrypt(&self, encrypted: &[u8]) -> Option<Vec<u8>>;
}

pub struct CipherFns<E, D> {
    encrypt: E,
    decrypt: D,
}

impl<E, D> CipherFns<E, D> {
    pub fn new(encrypt: E, decrypt: D) -> Self {
        Self { encrypt, decrypt }
    }
}

impl<E, D> Cipher for CipherFns<E, D>
where
    E: Fn(&[u8]) -> Option<Vec<u8>>,
    D: Fn(&[u8]) -> Option<Vec<u8>>,
{
    fn encrypt(&self, plain: &[u8]) -> Option<Vec<u8>> {
        (self.encrypt)(plain)
    }
    fn decrypt(&self, encrypted: &[u8]) -> Option<Vec<u8>> {
        (self.decrypt)(encrypted)
    }
}

fn hex_encode(data: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for &b in data {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

fn hex_decode(s: &str) -> Result<Vec<u8>> {
    if s.is_empty() || s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Format);
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| Error::Format))
        .collect()
}

fn default_auto() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DiskRecord {
    mac: String,
    port: u16,
    username: String,
    password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enable_password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    updated: i64,
    #[serde(default = "default_auto")]
    auto_login: bool,
    #[serde(default = "default_auto")]
    auto_enable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DiskVault {
    version: u32,
    records: Vec<DiskRecord>,
}

// Bind each ciphertext to its record and field.
#[derive(Serialize)]
struct Seal<'a> {
    mac: &'a str,
    port: u16,
    field: &'a str,
    value: &'a str,
}

#[derive(Deserialize)]
struct Unseal {
    mac: String,
    port: u16,
    field: String,
    value: SecretString,
}

struct SecretString(String);
impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d).map(SecretString)
    }
}
impl Drop for SecretString {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn seal(c: &dyn Cipher, r: &Record, field: &str, value: &Secret) -> Result<String> {
    let mut plain = serde_json::to_vec(&Seal {
        mac: &r.mac,
        port: r.port,
        field,
        value: value.expose(),
    })
    .map_err(|_| Error::Encryption)?;
    let encrypted = c.encrypt(&plain);
    wipe_bytes(&mut plain);
    match encrypted {
        Some(data) if !data.is_empty() => Ok(hex_encode(&data)),
        _ => Err(Error::Encryption),
    }
}

fn unseal(
    c: &dyn Cipher,
    mac: &str,
    port: u16,
    field: &str,
    encrypted: &str,
) -> Result<Secret> {
    let data = hex_decode(encrypted)?;
    let mut plain = c.decrypt(&data).ok_or(Error::Decryption)?;
    let parsed: std::result::Result<Unseal, _> = serde_json::from_slice(&plain);
    wipe_bytes(&mut plain);
    let mut p = parsed.map_err(|_| Error::Decryption)?;
    if p.mac != mac || p.port != port || p.field != field {
        return Err(Error::Decryption);
    }
    Ok(Secret(std::mem::take(&mut p.value.0)))
}

fn wipe_bytes(v: &mut [u8]) {
    for b in v {
        unsafe { std::ptr::write_volatile(b, 0) };
    }
}

#[derive(Debug, Clone, Default)]
pub struct Vault {
    records: BTreeMap<(String, u16), Record>,
}

fn merge_field<T: Clone + PartialEq>(current: &mut T, old: &T, new: &T) -> Result<()> {
    if old == new {
        return Ok(());
    }
    if current == old || current == new {
        *current = new.clone();
        Ok(())
    } else {
        Err(Error::Conflict)
    }
}

impl Vault {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Record> {
        self.records.values()
    }

    pub fn get(&self, mac: &str, port: u16) -> Option<&Record> {
        let mac = normalize_mac(mac).ok()?;
        self.records.get(&(mac, port))
    }

    /// Explicit add/edit from the management UI. Replaces the whole record.
    pub fn upsert(&mut self, mut record: Record) -> Result<Option<Record>> {
        record.validate()?;
        Ok(self.records.insert(record.key(), record))
    }

    pub fn remove(&mut self, mac: &str, port: u16) -> Option<Record> {
        let mac = normalize_mac(mac).ok()?;
        self.records.remove(&(mac, port))
    }

    /// Search MAC fragments in any notation, plus username, note and exact port.
    /// Passwords are never searched.
    pub fn search(&self, query: &str) -> Vec<&Record> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.iter().collect();
        }
        let compact: String = q
            .chars()
            .filter(|c| !matches!(c, ':' | '-' | '.' | ' '))
            .collect();
        let mac_query = !compact.is_empty() && compact.chars().all(|c| c.is_ascii_hexdigit());
        self.iter()
            .filter(|r| {
                (mac_query && r.mac.replace(':', "").to_lowercase().contains(&compact))
                    || r.username.to_lowercase().contains(&q)
                    || r.note
                        .as_ref()
                        .is_some_and(|n| n.to_lowercase().contains(&q))
                    || r.port.to_string() == q
            })
            .collect()
    }

    /// Apply an automatic Save without overwriting existing credentials.
    pub fn save_captured(&mut self, mut record: Record) -> Result<()> {
        record.validate()?;
        match self.records.get_mut(&record.key()) {
            None => {
                self.records.insert(record.key(), record);
                Ok(())
            }
            Some(existing) => {
                if existing.username != record.username || existing.password != record.password {
                    return Err(Error::Conflict);
                }
                match (&existing.enable_password, &record.enable_password) {
                    (None, Some(p)) => {
                        existing.enable_password = Some(p.clone());
                        existing.updated = record.updated;
                        Ok(())
                    }
                    (Some(a), Some(b)) if a != b => Err(Error::Conflict),
                    _ => Ok(()),
                }
            }
        }
    }

    /// Apply only after the user approves. Changes only fields that differ
    /// between old and new, preserving independent edits to other fields.
    pub fn apply_update(&mut self, old: &Record, new: &Record) -> Result<Record> {
        let mac = normalize_mac(&old.mac)?;
        if mac != normalize_mac(&new.mac)? || old.port != new.port {
            return Err(Error::Conflict);
        }
        let key = (mac, old.port);
        let current = self.records.get(&key).ok_or(Error::NotFound)?;
        let mut next = current.clone();
        // Username and level-1 password form one credential pair.
        let mut pair = (next.username.clone(), next.password.clone());
        merge_field(
            &mut pair,
            &(old.username.clone(), old.password.clone()),
            &(new.username.clone(), new.password.clone()),
        )?;
        next.username = pair.0;
        next.password = pair.1;
        merge_field(
            &mut next.enable_password,
            &old.enable_password,
            &new.enable_password,
        )?;
        merge_field(&mut next.note, &old.note, &new.note)?;
        next.updated = new.updated.max(current.updated);
        next.validate()?;
        self.records.insert(key, next.clone());
        Ok(next)
    }

    pub fn to_json(&self, cipher: &dyn Cipher) -> Result<String> {
        let mut records = Vec::with_capacity(self.records.len());
        for r in self.records.values() {
            records.push(DiskRecord {
                mac: r.mac.clone(),
                port: r.port,
                username: r.username.clone(),
                password: seal(cipher, r, "password", &r.password)?,
                enable_password: match &r.enable_password {
                    Some(p) => Some(seal(cipher, r, "enablePassword", p)?),
                    None => None,
                },
                note: r.note.clone(),
                updated: r.updated,
                auto_login: r.auto_login,
                auto_enable: r.auto_enable,
            });
        }
        serde_json::to_string_pretty(&DiskVault {
            version: 1,
            records,
        })
        .map_err(|_| Error::Format)
    }

    pub fn from_json(json: &str, cipher: &dyn Cipher) -> Result<Self> {
        let disk: DiskVault = serde_json::from_str(json).map_err(|_| Error::Format)?;
        if disk.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        let mut vault = Vault::new();
        for d in disk.records {
            let mac = normalize_mac(&d.mac)?;
            let password = unseal(cipher, &mac, d.port, "password", &d.password)?;
            let enable_password = match d.enable_password {
                Some(p) => Some(unseal(cipher, &mac, d.port, "enablePassword", &p)?),
                None => None,
            };
            let mut r = Record {
                mac,
                port: d.port,
                username: d.username,
                password,
                enable_password,
                note: d.note,
                updated: d.updated,
                auto_login: d.auto_login,
                auto_enable: d.auto_enable,
            };
            r.validate()?;
            if vault.records.contains_key(&r.key()) {
                return Err(Error::Format);
            }
            vault.records.insert(r.key(), r);
        }
        Ok(vault)
    }

    /// Missing file is an empty vault. Any other error must leave the file untouched.
    pub fn load(path: &Path, cipher: &dyn Cipher) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => Self::from_json(&s, cipher),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path, cipher: &dyn Cipher) -> Result<()> {
        let json = self.to_json(cipher)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let result = self.save_inner(path, json);
        if let Err(e) = &result {
            crate::applog::onu_error(&format!("onu-credentials.json save failed: {e}"));
        }
        result
    }

    fn save_inner(&self, path: &Path, json: String) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        let result = (|| -> io::Result<()> {
            use io::Write;
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, path)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    /// Send directly to this connection. Do not feed this back into feed_input.
    Send(String),
    /// First successful capture; use Vault::save_captured.
    Save(Record),
    /// Existing credentials differ. Apply only with user approval.
    AskUpdate { old: Record, new: Record },
    Notify(String),
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Send(_) => f.write_str("Send([REDACTED])"),
            Action::Save(r) => f.debug_tuple("Save").field(r).finish(),
            Action::AskUpdate { old, new } => f
                .debug_struct("AskUpdate")
                .field("old", old)
                .field("new", new)
                .finish(),
            Action::Notify(m) => f.debug_tuple("Notify").field(m).finish(),
        }
    }
}

/// Diagnostic event for the application log. Carries only kinds and states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagEvent {
    Prompt { kind: &'static str, from: &'static str, to: &'static str },
    State { from: &'static str, to: &'static str },
    AutoSent(&'static str),
    Stopped(&'static str),
}

const MAX_DIAG: usize = 64;

fn state_name(s: State) -> &'static str {
    match s {
        State::Inactive => "inactive",
        State::Initial => "initial",
        State::Username => "username",
        State::AwaitPassword => "await-password",
        State::Password => "password",
        State::VerifyLogin => "verify-login",
        State::LoginFailed => "login-failed",
        State::Shell => "shell",
        State::CommandResult => "command-result",
        State::EnableWait => "enable-wait",
        State::EnablePassword => "enable-password",
        State::VerifyEnable => "verify-enable",
        State::EnableFailed => "enable-failed",
        State::IgnoredInput => "ignored-input",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Inactive,
    Initial,
    Username,
    AwaitPassword,
    Password,
    VerifyLogin,
    LoginFailed,
    Shell,
    CommandResult,
    EnableWait,
    EnablePassword,
    VerifyEnable,
    EnableFailed,
    IgnoredInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutEsc {
    None,
    Start,
    Intermediate,
    Csi,
    Str,
    StrEsc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InEsc {
    None,
    Start,
    Csi,
    Ss3,
}

struct InputLine {
    text: Secret,
    valid: bool,
}

impl Default for InputLine {
    fn default() -> Self {
        Self {
            text: Secret::default(),
            valid: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Username,
    Password,
    OtherPassword,
    Shell { privileged: bool },
}

fn classify(line: &str) -> Option<Prompt> {
    let s = line.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_lowercase();
    let normalized = lower.replace('：', ":");
    if let Some(label) = normalized.strip_suffix(':') {
        let label = label.trim();
        if matches!(label, "login" | "username" | "user name" | "用户名" | "用户") {
            return Some(Prompt::Username);
        }
        if let Some(host) = label.strip_suffix(" login") {
            if !host.is_empty() && !host.contains(char::is_whitespace) && host != "last" {
                return Some(Prompt::Username);
            }
        }
        if matches!(
            label,
            "password" | "enter password" | "enable password" | "密码" | "请输入密码"
        ) {
            return Some(Prompt::Password);
        }
        let change_prompt = [
            "old password", "new password", "current password", "confirm password",
            "confirm new password", "retype password", "retype new password",
            "re-enter password", "re-enter new password", "reenter password",
            "enter old password", "enter new password", "enter current password",
            "repeat password", "repeat new password", "verify password",
            "enter your old password", "enter your new password",
            "旧密码", "新密码", "确认密码", "确认新密码", "原密码", "当前密码",
            "请输入旧密码", "请输入新密码", "请再次输入新密码",
        ];
        if change_prompt.contains(&label) {
            return Some(Prompt::OtherPassword);
        }
        return None;
    }
    shell_prompt(s)
}

fn shell_prompt(s: &str) -> Option<Prompt> {
    let last = s.chars().last()?;
    if !matches!(last, '>' | '#' | '$') {
        return None;
    }
    let raw_prefix = &s[..s.len() - last.len_utf8()];
    // Allow a space before #/$ only for path-style BusyBox/Linux prompts like "/ #" or "~ $".
    let trimmed = raw_prefix.trim_end();
    let prefix = if (last == '#' || last == '$')
        && raw_prefix.len() != trimmed.len()
        && (trimmed.starts_with('/') || trimmed.starts_with('~'))
    {
        trimmed
    } else {
        raw_prefix
    };
    let first = prefix.chars().next()?;
    if !first.is_alphanumeric() && !matches!(first, '[' | '(' | '/' | '~') {
        return None;
    }
    if prefix.ends_with(':') {
        return None;
    }
    let bracketed = prefix.starts_with('[') && prefix.ends_with(']');
    if prefix.len() > 80
        || !prefix.chars().all(|c| {
            c.is_alphanumeric() || "_-.@:/~()[]".contains(c) || (bracketed && c == ' ')
        })
    {
        return None;
    }
    Some(Prompt::Shell {
        privileged: last == '#',
    })
}

/// Password prompt with other text glued in front, e.g.
/// "factorymode, root login!Password: ". Only consulted while a password is
/// expected (right after the username, or right after enable), and never for
/// prompts that ask to change, confirm or repeat a password.
fn glued_password_prompt(line: &str) -> bool {
    let lower = line.trim().to_lowercase().replace('：', ":");
    let Some(label) = lower.strip_suffix(':') else {
        return false;
    };
    let label = label.trim_end();
    let Some(prefix) = label
        .strip_suffix("password")
        .or_else(|| label.strip_suffix("密码"))
    else {
        return false;
    };
    if prefix.trim().is_empty() {
        return false;
    }
    const CHANGE_WORDS: [&str; 18] = [
        "new", "old", "confirm", "retype", "re-enter", "reenter", "repeat", "verify",
        "current", "again", "change", "changing", "新", "旧", "确认", "再次", "原密码",
        "当前",
    ];
    !CHANGE_WORDS.iter().any(|w| label.contains(w))
}

fn is_failure(line: &str) -> bool {
    let s = line.trim().to_lowercase();
    [
        "bad username",
        "bad user name",
        "bad password",
        "login failed",
        "login failure",
        "login incorrect",
        "login error",
        "authentication failed",
        "authentication failure",
        "authentication error",
        "incorrect password",
        "invalid password",
        "invalid username",
        "invalid login",
        "wrong password",
        "access denied",
        "password error",
        "password incorrect",
        "please retry",
        "登录失败",
        "登陆失败",
        "密码错误",
        "认证失败",
        "用户名或密码",
    ]
    .iter()
    .any(|p| s.contains(p))
}

/// Whether the rest of the current output line contains anything besides
/// whitespace and control sequences.
fn has_line_content(rest: &str) -> bool {
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' | '\n' => return false,
            '\x1b' => {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for x in chars.by_ref() {
                        if ('@'..='~').contains(&x) {
                            break;
                        }
                    }
                }
            }
            c if c == ' ' || c.is_control() => {}
            _ => return true,
        }
    }
    false
}

fn is_enable(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "en" | "enable")
}

struct Attempt {
    password: Secret,
    valid: bool,
    automatic: bool,
}

pub struct LoginSession {
    mac: Option<String>,
    port: u16,
    base: Option<Record>,
    state: State,
    out_line: String,
    out_consumed: bool,
    out_overflow: bool,
    out_cr: bool,
    out_esc: OutEsc,
    csi: String,
    input: InputLine,
    input_cr: bool,
    in_esc: InEsc,
    in_csi: String,
    queue: VecDeque<InputLine>,
    username: Option<InputLine>,
    attempt: Option<Attempt>,
    auto_login: bool,
    login_auto_blocked: bool,
    enable_auto_blocked: bool,
    suppress_auto: bool,
    auto_enable_sent: bool,
    auto_enable_waiting: bool,
    auto_enable_redrawn: bool,
    proposed_login: Option<(String, Secret)>,
    proposed_enable: Option<Secret>,
    verified_login: Option<(String, Secret)>,
    /// Why capture stopped, kept across `disable` so the UI can explain it.
    stop_reason: Option<&'static str>,
    /// Diagnostic events since the last drain (never contains secrets).
    diag: Vec<DiagEvent>,
    diag_overflow: bool,
    saved_login: bool,
    saved_enable: bool,
}

impl fmt::Debug for LoginSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginSession")
            .field("mac", &self.mac)
            .field("port", &self.port)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Default for LoginSession {
    fn default() -> Self {
        Self::inactive()
    }
}

impl Drop for LoginSession {
    fn drop(&mut self) {
        wipe(&mut self.out_line);
    }
}

impl LoginSession {
    pub fn inactive() -> Self {
        Self {
            mac: None,
            port: 0,
            base: None,
            state: State::Inactive,
            out_line: String::new(),
            out_consumed: false,
            out_overflow: false,
            out_cr: false,
            out_esc: OutEsc::None,
            csi: String::new(),
            input: InputLine::default(),
            input_cr: false,
            in_esc: InEsc::None,
            in_csi: String::new(),
            queue: VecDeque::new(),
            username: None,
            attempt: None,
            auto_login: false,
            login_auto_blocked: false,
            enable_auto_blocked: false,
            suppress_auto: false,
            auto_enable_sent: false,
            auto_enable_waiting: false,
            auto_enable_redrawn: false,
            proposed_login: None,
            proposed_enable: None,
            verified_login: None,
            stop_reason: None,
            saved_login: false,
            saved_enable: false,
            diag: Vec::new(),
            diag_overflow: false,
        }
    }

    /// None or invalid MAC leaves this connection inactive.
    pub fn new(mac: Option<&str>, port: u16, stored: Option<Record>) -> Self {
        let mut s = Self::inactive();
        s.reconnect(mac, port, stored);
        s
    }

    pub fn is_active(&self) -> bool {
        self.state != State::Inactive
    }

    /// Stop capturing and discard all transient and stored credentials in this session.
    pub fn disable(&mut self) {
        self.stop("本次连接已停止自动保存和填充密码");
    }

    fn stop(&mut self, reason: &'static str) {
        let (saved_login, saved_enable) = (self.saved_login, self.saved_enable);
        let was_active = self.is_active();
        let mut diag = std::mem::take(&mut self.diag);
        let overflow = self.diag_overflow;
        wipe(&mut self.out_line);
        *self = Self::inactive();
        if was_active {
            push_diag(&mut diag, &mut self.diag_overflow, DiagEvent::Stopped(reason));
        }
        self.diag_overflow |= overflow;
        self.diag = diag;
        self.stop_reason = Some(reason);
        self.saved_login = saved_login;
        self.saved_enable = saved_enable;
    }

    pub fn mac(&self) -> Option<&str> {
        self.mac.as_deref()
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Human-readable capture status for the password manager (never includes secrets).
    pub fn status_text(&self) -> String {
        let zh = crate::i18n::is_zh();
        if !self.is_active() {
            return match self.stop_reason {
                Some(r) => translate_stop_reason(r, zh).to_string(),
                None => if zh {
                    "未开始记录（没有识别到设备 MAC，或本次连接不适用）"
                } else {
                    "Not tracking (device MAC not resolved or connection not eligible)"
                }
                .to_string(),
            };
        }
        if zh {
            let stage = match self.state {
                State::Initial => "等待登录提示",
                State::Username => "等待输入用户名",
                State::AwaitPassword | State::Password => "等待输入登录密码",
                State::VerifyLogin => "等待登录结果",
                State::LoginFailed => "登录失败，等待重新登录",
                State::Shell | State::CommandResult => "已登录",
                State::EnableWait if self.auto_enable_waiting => "已自动发送 enable，等待二级密码提示",
                State::EnableWait | State::EnablePassword => "等待输入二级密码",
                State::VerifyEnable => "等待二级密码结果",
                State::EnableFailed => "二级密码错误",
                State::IgnoredInput => "已登录（忽略当前密码提示）",
                State::Inactive => "未开始记录",
            };
            let saved = match (self.saved_login, self.saved_enable) {
                (true, true) => "，本次已保存登录密码和二级密码",
                (true, false) => "，本次已保存登录密码",
                (false, true) => "，本次已保存二级密码",
                (false, false) => "",
            };
            format!("记录中：{stage}{saved}")
        } else {
            let stage = match self.state {
                State::Initial => "waiting for login prompt",
                State::Username => "waiting for username",
                State::AwaitPassword | State::Password => "waiting for login password",
                State::VerifyLogin => "verifying login",
                State::LoginFailed => "login failed, waiting to retry",
                State::Shell | State::CommandResult => "logged in",
                State::EnableWait if self.auto_enable_waiting => "sent enable, waiting for enable password prompt",
                State::EnableWait | State::EnablePassword => "waiting for enable password",
                State::VerifyEnable => "verifying enable password",
                State::EnableFailed => "enable password rejected",
                State::IgnoredInput => "logged in (ignoring password prompt)",
                State::Inactive => "inactive",
            };
            let saved = match (self.saved_login, self.saved_enable) {
                (true, true) => ", saved login & enable passwords",
                (true, false) => ", saved login password",
                (false, true) => ", saved enable password",
                (false, false) => "",
            };
            format!("Tracking: {stage}{saved}")
        }
    }

    /// Start a new connection. Resolve the MAC again; the same IP may be another ONU.
    pub fn reconnect(&mut self, mac: Option<&str>, port: u16, stored: Option<Record>) {
        self.disable();
        self.stop_reason = None;
        self.saved_login = false;
        self.saved_enable = false;
        let Some(mac) = mac.and_then(|m| normalize_mac(m).ok()) else {
            self.stop_reason = Some("没有识别到设备 MAC，本次连接不记录密码");
            return;
        };
        if port == 0 {
            self.stop_reason = Some("端口无效，本次连接不记录密码");
            return;
        }
        if let Some(mut r) = stored {
            if r.validate().is_err() || r.mac != mac || r.port != port {
                // A mismatched record must never be sent to this device.
                self.stop_reason = Some("已保存记录与当前设备不匹配，本次连接不记录密码");
                return;
            }
            self.base = Some(r);
        }
        self.mac = Some(mac);
        self.state = State::Initial;
        self.port = port;
    }

    /// Reset the current connection state while retaining its stored record.
    pub fn reset(&mut self) {
        let mac = self.mac.clone();
        let base = self.base.clone();
        self.reconnect(mac.as_deref(), self.port, base);
    }

    /// Synchronize after the management UI or an approved update changes the vault.
    /// Unsaved edits never enable sending a credential that the user rejected.
    pub fn sync_record(&mut self, current: Option<Record>) {
        if !self.is_active() {
            return;
        }
        match current {
            Some(mut r) => {
                if r.validate().is_ok()
                    && Some(&r.mac) == self.mac.as_ref()
                    && r.port == self.port
                {
                    self.base = Some(r);
                } else {
                    self.disable();
                    self.stop_reason = Some("已保存记录与当前设备不匹配，本次连接停止记录");
                }
            }
            None => {
                // The user deleted the record: don't recreate it automatically.
                self.disable();
                self.stop_reason = Some("记录已在密码管理中删除，本次连接不再自动保存");
            }
        }
    }

    /// Persist an automatic Save produced by this session.
    /// Also handles a level-1 update approved while waiting to capture level 2.
    pub fn commit_save(&self, vault: &mut Vault, record: Record) -> Result<()> {
        let mac = normalize_mac(&record.mac)?;
        if Some(&mac) != self.mac.as_ref() || record.port != self.port {
            return Err(Error::Conflict);
        }
        if let Some(existing) = vault.get(&mac, record.port) {
            let changed = existing.username != record.username || existing.password != record.password;
            if changed {
                let approved = self.verified_login.as_ref().is_some_and(|(u, p)| {
                    &existing.username == u && &existing.password == p
                }) && self.proposed_login.is_some();
                if !approved {
                    return Err(Error::Conflict);
                }
                let mut merged = existing.clone();
                merged.enable_password = record.enable_password;
                merged.updated = record.updated;
                return vault.save_captured(merged);
            }
        }
        vault.save_captured(record)
    }

    fn input_empty(&self) -> bool {
        self.queue.is_empty() && self.input.text.is_empty() && self.input.valid
    }

    pub fn feed_input(&mut self, text: &str) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.is_active() {
            return out;
        }
        let before = self.state;
        for c in text.chars() {
            if !self.is_active() {
                break;
            }
            self.input_char(c, &mut out);
        }
        self.note_state_change(before);
        out
    }

    pub fn feed_output(&mut self, text: &str) -> Vec<Action> {
        let mut out = Vec::new();
        let before = self.state;
        for (i, c) in text.char_indices() {
            if !self.is_active() {
                break;
            }
            // Look ahead within the chunk to distinguish bare prompts from
            // banner separators and comments.
            if self.bare_prompt_pending() {
                let echo = self.is_user_echo(c);
                let accept = match c {
                    '\r' | '\n' => true,
                    ' ' | '\t' => {
                        echo || self.state != State::VerifyLogin
                            || !has_line_content(&text[i..])
                    }
                    '#' | '$' => echo,
                    c if c.is_control() => false,
                    _ => echo,
                };
                if accept {
                    self.accept_bare_prompt(&mut out);
                    if !self.is_active() {
                        break;
                    }
                }
            }
            self.output_char(c, &mut out);
        }
        // BusyBox prompts often have no trailing space or newline.
        if self.is_active() && self.bare_prompt_pending() {
            self.accept_bare_prompt(&mut out);
        }
        self.note_state_change(before);
        out
    }

    fn note(&mut self, ev: DiagEvent) {
        let mut diag = std::mem::take(&mut self.diag);
        push_diag(&mut diag, &mut self.diag_overflow, ev);
        self.diag = diag;
    }

    fn note_state_change(&mut self, before: State) {
        if before != self.state {
            self.note(DiagEvent::State {
                from: state_name(before),
                to: state_name(self.state),
            });
        }
    }

    /// Take diagnostic events collected since the last call.
    pub fn take_diag(&mut self) -> Vec<DiagEvent> {
        self.diag_overflow = false;
        std::mem::take(&mut self.diag)
    }

    pub fn diag_state(&self) -> &'static str {
        state_name(self.state)
    }

    /// Waiting for the device while a login or enable step is in progress.
    pub fn diag_waiting_on_device(&self) -> bool {
        matches!(
            self.state,
            State::AwaitPassword | State::VerifyLogin | State::EnableWait | State::VerifyEnable
        )
    }

    /// Login or enable flow still in progress (used when the connection drops).
    pub fn diag_in_login_flow(&self) -> bool {
        matches!(
            self.state,
            State::Initial
                | State::Username
                | State::AwaitPassword
                | State::Password
                | State::VerifyLogin
                | State::LoginFailed
                | State::EnableWait
                | State::EnablePassword
                | State::VerifyEnable
                | State::EnableFailed
        )
    }

    /// Current unfinished output line (may contain echoed input; scrub before logging).
    pub fn diag_pending_line(&self) -> &str {
        &self.out_line
    }

    pub fn diag_stop_reason(&self) -> Option<&'static str> {
        self.stop_reason
    }

    /// (auto login, auto enable) of the stored record, if any.
    pub fn diag_record(&self) -> Option<(bool, bool)> {
        self.base.as_ref().map(|r| (r.auto_login, r.auto_enable))
    }

    fn bare_prompt_pending(&self) -> bool {
        !self.out_consumed
            && !self.out_overflow
            && !self.out_cr
            && self.out_esc == OutEsc::None
            && matches!(self.out_line.as_str(), "#" | "$")
            && matches!(
                self.state,
                State::VerifyLogin
                    | State::Shell
                    | State::CommandResult
                    | State::EnableWait
                    | State::EnablePassword
                    | State::VerifyEnable
                    | State::EnableFailed
                    | State::IgnoredInput
            )
    }

    fn is_user_echo(&self, c: char) -> bool {
        !c.is_control()
            && (self.input.text.expose().chars().next() == Some(c)
                || self
                    .queue
                    .iter()
                    .any(|line| line.text.expose().chars().next() == Some(c)))
    }

    fn accept_bare_prompt(&mut self, out: &mut Vec<Action>) {
        let privileged = self.out_line == "#";
        self.out_consumed = true;
        let from = state_name(self.state);
        self.on_prompt(Prompt::Shell { privileged }, out);
        self.note(DiagEvent::Prompt {
            kind: if privileged { "shell #" } else { "shell $" },
            from,
            to: state_name(self.state),
        });
    }

    fn abort(&mut self, out: &mut Vec<Action>, message: &str) {
        self.disable();
        self.stop_reason = Some(match message {
            "输入过多，本次连接已停止自动保存和填充密码" => "输入过多，本次连接已停止自动保存和填充密码",
            "输入已中断，本次连接已停止自动保存和填充密码" => "输入已中断（Ctrl+C），本次连接已停止自动保存和填充密码",
            "输入过长，本次连接已停止自动保存和填充密码" => "输入过长，本次连接已停止自动保存和填充密码",
            "设备要求修改密码或出现未知密码提示，本次连接不保存密码" => "设备要求修改密码或出现未知密码提示，本次连接不保存密码",
            _ => "无法准确记录本次登录输入，本次连接不保存密码",
        });
        out.push(Action::Notify(translate_stop_reason(message, crate::i18n::is_zh()).to_string()));
    }

    fn input_char(&mut self, c: char, out: &mut Vec<Action>) {
        if self.input_cr {
            self.input_cr = false;
            if c == '\n' || c == '\0' {
                return;
            }
        }

        match self.in_esc {
            InEsc::Start => {
                match c {
                    '[' => {
                        self.in_esc = InEsc::Csi;
                        self.in_csi.clear();
                        return;
                    }
                    'O' => {
                        self.in_esc = InEsc::Ss3;
                        return;
                    }
                    '\r' | '\n' | '\x03' => self.in_esc = InEsc::None,
                    _ => {
                        self.in_esc = InEsc::None;
                        self.input.valid = false;
                        return;
                    }
                }
            }
            InEsc::Ss3 => {
                self.in_esc = InEsc::None;
                if c != '\r' && c != '\n' && c != '\x03' {
                    self.input.valid = false;
                    return;
                }
                self.input.valid = false;
            }
            InEsc::Csi => {
                if c == '\r' || c == '\n' || c == '\x03' {
                    self.in_esc = InEsc::None;
                    self.input.valid = false;
                } else {
                    if ('@'..='~').contains(&c) {
                        self.in_esc = InEsc::None;
                        let bracket = c == '~' && (self.in_csi == "200" || self.in_csi == "201");
                        if !bracket {
                            self.input.valid = false;
                        }
                        self.in_csi.clear();
                    } else if self.in_csi.len() < 16 {
                        self.in_csi.push(c);
                    } else {
                        self.input.valid = false;
                    }
                    return;
                }
            }
            InEsc::None => {}
        }

        match c {
            '\r' | '\n' => {
                self.input_cr = c == '\r';
                let line = std::mem::take(&mut self.input);
                // Pressing Enter before the banner often just requests the login prompt.
                if self.state == State::Initial
                    && line.text.is_empty()
                    && line.valid
                    && self.queue.is_empty()
                {
                    return;
                }
                if self.queue.len() >= MAX_QUEUE {
                    self.abort(out, "输入过多，本次连接已停止自动保存和填充密码");
                    return;
                }
                self.queue.push_back(line);
                if self.state == State::EnableWait && self.auto_enable_redrawn {
                    // The device returned to (or redrew) the shell and the user
                    // submitted a command there. Treat it as a manual command.
                    self.enter_shell();
                } else {
                    self.pump();
                }
            }
            '\x08' | '\x7f' => {
                self.input.text.0.pop();
            }
            '\x15' => {
                self.input = InputLine::default();
            }
            '\x03' => {
                // Interrupting obscures which prompt consumes subsequent input.
                self.abort(out, "输入已中断，本次连接已停止自动保存和填充密码");
            }
            '\x1b' => self.in_esc = InEsc::Start,
            '\0' => {}
            c if c.is_control() => {
                // Tabs and other editing controls make the resulting text uncertain.
                self.input.valid = false;
            }
            c => {
                if self.input.text.0.len() + c.len_utf8() > MAX_LINE {
                    self.abort(out, "输入过长，本次连接已停止自动保存和填充密码");
                    return;
                }
                self.input.text.0.push(c);
            }
        }
    }

    fn clear_out_line(&mut self) {
        wipe(&mut self.out_line);
        self.out_consumed = false;
        self.out_overflow = false;
    }

    fn output_char(&mut self, c: char, out: &mut Vec<Action>) {
        match self.out_esc {
            OutEsc::Start => {
                self.out_esc = match c {
                    '[' => {
                        self.csi.clear();
                        OutEsc::Csi
                    }
                    ']' | 'P' | 'X' | '^' | '_' => OutEsc::Str,
                    '\x20'..='\x2f' => OutEsc::Intermediate,
                    '\x1b' => OutEsc::Start,
                    _ => OutEsc::None,
                };
                return;
            }
            OutEsc::Intermediate => {
                if !('\x20'..='\x2f').contains(&c) {
                    self.out_esc = OutEsc::None;
                }
                return;
            }
            OutEsc::Csi => {
                if ('@'..='~').contains(&c) {
                    self.out_esc = OutEsc::None;
                    let clear_screen = c == 'J' && (self.csi == "2" || self.csi == "3");
                    if clear_screen {
                        self.clear_out_line();
                    } else if c == 'K' && self.csi == "2" && !self.out_consumed {
                        self.clear_out_line();
                    }
                    self.csi.clear();
                } else if c == '\x1b' {
                    self.out_esc = OutEsc::Start;
                } else if self.csi.len() < 32 {
                    self.csi.push(c);
                }
                return;
            }
            OutEsc::Str => {
                match c {
                    '\x07' | '\u{009c}' => self.out_esc = OutEsc::None,
                    '\x1b' => self.out_esc = OutEsc::StrEsc,
                    _ => {}
                }
                return;
            }
            OutEsc::StrEsc => {
                self.out_esc = if c == '\\' {
                    OutEsc::None
                } else if c == '\x1b' {
                    OutEsc::StrEsc
                } else {
                    OutEsc::Str
                };
                return;
            }
            OutEsc::None => {}
        }

        match c {
            '\x1b' => {
                self.out_esc = OutEsc::Start;
                return;
            }
            '\u{009b}' => {
                self.csi.clear();
                self.out_esc = OutEsc::Csi;
                return;
            }
            '\u{009d}' => {
                self.out_esc = OutEsc::Str;
                return;
            }
            _ => {}
        }

        if self.out_cr {
            self.out_cr = false;
            self.clear_out_line();
            if c == '\n' {
                return;
            }
        }

        match c {
            '\n' => {
                self.end_line(out);
                self.clear_out_line();
            }
            '\r' => {
                self.end_line(out);
                self.out_cr = true;
            }
            '\x08' => {
                if !self.out_consumed {
                    self.out_line.pop();
                }
            }
            '\t' | ' ' => {
                if !self.out_line.is_empty() || c == ' ' {
                    self.push_out(' ');
                }
            }
            c if c.is_control() => {}
            c => {
                self.push_out(c);
                if !self.out_consumed && !self.out_overflow {
                    // Detect prompts immediately; most prompts have no trailing newline.
                    if matches!(c, ':' | '：') {
                        let glued = matches!(self.state, State::AwaitPassword | State::EnableWait)
                            && glued_password_prompt(&self.out_line);
                        if let Some(p) = classify(&self.out_line)
                            .or_else(|| glued.then_some(Prompt::Password))
                        {
                            self.out_consumed = true;
                            let kind = match p {
                                Prompt::Username => "username",
                                Prompt::Password => "password",
                                Prompt::OtherPassword => "change-password",
                                Prompt::Shell { .. } => "shell",
                            };
                            let from = state_name(self.state);
                            self.on_prompt(p, out);
                            self.note(DiagEvent::Prompt {
                                kind,
                                from,
                                to: state_name(self.state),
                            });
                        }
                    } else if matches!(c, '>' | '#' | '$') {
                        // Fiberhome prompts are immediate. Recognize both spaced
                        // and unspaced shell prompts, independently of chunking.
                        if let Some(p @ Prompt::Shell { .. }) = classify(&self.out_line) {
                            self.out_consumed = true;
                            self.on_prompt(p, out);
                        }
                    }
                }
            }
        }
    }

    fn push_out(&mut self, c: char) {
        if self.out_consumed || self.out_overflow {
            return;
        }
        if self.out_line.len() + c.len_utf8() > MAX_LINE {
            wipe(&mut self.out_line);
            self.out_overflow = true;
        } else {
            self.out_line.push(c);
        }
    }

    fn end_line(&mut self, out: &mut Vec<Action>) {
        if self.out_consumed {
            return;
        }
        if self.out_overflow {
            if self.state == State::EnableWait {
                self.state = State::CommandResult;
            }
            return;
        }
        let line = self.out_line.trim();
        if line.is_empty() {
            return;
        }
        let failed = is_failure(line);
        match self.state {
            State::VerifyLogin | State::AwaitPassword | State::Password
                if failed =>
            {
                self.login_failed(out);
            }
            State::VerifyEnable | State::EnableWait | State::EnablePassword if failed => {
                self.enable_failed(out);
                self.state = State::EnableFailed;
            }
            State::EnableWait => {
                // Only a password prompt immediately following enable is eligible.
                self.state = State::CommandResult;
            }
            _ => {}
        }
    }

    fn send_auto(&mut self, kind: &'static str, secret: &str, out: &mut Vec<Action>) {
        self.note(DiagEvent::AutoSent(kind));
        let mut s = String::with_capacity(secret.len() + 1);
        s.push_str(secret);
        s.push('\r');
        out.push(Action::Send(s));
    }

    fn on_prompt(&mut self, p: Prompt, out: &mut Vec<Action>) {
        let logged_in = matches!(
            self.state,
            State::Shell
                | State::CommandResult
                | State::EnableWait
                | State::EnablePassword
                | State::VerifyEnable
                | State::EnableFailed
                | State::IgnoredInput
        );

        match p {
            Prompt::Username => {
                if logged_in {
                    // Logged out or switched context. A new connection is required.
                    self.stop("登录后再次出现登录提示（已退出登录），本次连接停止记录");
                    return;
                }
                if self.state == State::VerifyLogin {
                    self.login_failed(out);
                }
                self.attempt = None;
                self.username = None;
                self.auto_login = false;
                self.state = State::Username;
                self.pump();
                if self.state == State::Username
                    && self.input_empty()
                    && !self.login_auto_blocked
                    && !self.suppress_auto
                {
                    if let Some(user) = self.base.as_ref().filter(|r| r.auto_login).map(|r| r.username.clone()) {
                        self.login_auto_blocked = true;
                        self.auto_login = true;
                        self.username = Some(InputLine {
                            text: Secret::new(user.clone()),
                            valid: true,
                        });
                        self.send_auto("username", &user, out);
                        self.state = State::AwaitPassword;
                    }
                } else if self.suppress_auto {
                    self.login_auto_blocked = true;
                }
            }
            Prompt::Password => match self.state {
                State::AwaitPassword => {
                    self.state = State::Password;
                    self.pump();
                    if self.state == State::Password
                        && self.input_empty()
                        && self.auto_login
                        && !self.suppress_auto
                    {
                        if let Some(pw) = self.base.as_ref().filter(|r| r.auto_login).map(|r| r.password.clone()) {
                            self.send_auto("password", pw.expose(), out);
                            self.attempt = Some(Attempt {
                                password: pw,
                                valid: true,
                                automatic: true,
                            });
                            self.state = State::VerifyLogin;
                        }
                    }
                }
                State::Initial => {
                    // Password-only authentication is not the supported login flow.
                    self.stop("设备只要求密码、没有用户名提示，不支持记录");
                }
                State::Username => {
                    self.stop("用户名尚未输入就出现密码提示，无法对应输入，本次连接不保存密码");
                }
                State::Password => {}
                State::VerifyLogin => {
                    // Some devices repeat the password prompt after a failure.
                    self.login_failed(out);
                    self.state = State::Password;
                    self.pump();
                }
                State::LoginFailed => {
                    self.state = State::Password;
                    self.pump();
                }
                State::EnableWait => {
                    self.auto_enable_waiting = false;
                    self.auto_enable_redrawn = false;
                    self.state = State::EnablePassword;
                    self.pump();
                    if self.state == State::EnablePassword
                        && self.input_empty()
                        && !self.enable_auto_blocked
                        && !self.suppress_auto
                    {
                        if let Some(pw) = self
                            .base
                            .as_ref()
                            .filter(|r| r.auto_enable)
                            .and_then(|r| r.enable_password.clone())
                        {
                            self.send_auto("enable password", pw.expose(), out);
                            self.attempt = Some(Attempt {
                                password: pw,
                                valid: true,
                                automatic: true,
                            });
                            self.state = State::VerifyEnable;
                        }
                    }
                }
                State::VerifyEnable => {
                    self.enable_failed(out);
                    // Capture a manual retry, but never auto-fill it.
                    self.state = State::EnablePassword;
                    self.enable_auto_blocked = true;
                    self.pump();
                }
                State::EnableFailed => {
                    // Device printed an error line (e.g. "Bad Password..." / "Please retry")
                    // and re-prompted directly for Password without another `en`.
                    self.state = State::EnablePassword;
                    self.enable_auto_blocked = true;
                    self.pump();
                }
                State::EnablePassword => {}
                State::Shell | State::CommandResult | State::IgnoredInput => {
                    self.state = State::IgnoredInput;
                    self.pump();
                }
                State::Inactive => {}
            },
            Prompt::OtherPassword => {
                if logged_in {
                    if self.state == State::VerifyEnable {
                        self.enable_failed(out);
                    }
                    self.state = State::IgnoredInput;
                    self.pump();
                } else {
                    self.abort(out, "设备要求修改密码或出现未知密码提示，本次连接不保存密码");
                }
            }
            Prompt::Shell { privileged } => match self.state {
                State::VerifyLogin => {
                    let automatic = self.auto_login
                        && self.attempt.as_ref().is_some_and(|a| a.automatic && a.valid);
                    let unprivileged = !privileged && self.out_line.trim_end().ends_with('>');
                    self.login_success(out);
                    if self.is_active() {
                        let auto_enable = automatic
                            && unprivileged
                            && !self.auto_enable_sent
                            && !self.suppress_auto
                            && !self.enable_auto_blocked
                            && self.input_empty()
                            && self.in_esc == InEsc::None
                            && self.base.as_ref().is_some_and(|r| {
                                r.auto_login
                                    && r.auto_enable
                                    && r.enable_password.as_ref().is_some_and(|p| !p.is_empty())
                            });
                        self.enter_shell();
                        if auto_enable {
                            self.auto_enable_sent = true;
                            self.auto_enable_waiting = true;
                            self.state = State::EnableWait;
                            self.send_auto("enable", "enable", out);
                        }
                    }
                }
                State::VerifyEnable => {
                    if privileged {
                        self.enable_success(out);
                    } else {
                        self.enable_failed(out);
                    }
                    self.enter_shell();
                }
                State::Initial
                | State::Username
                | State::AwaitPassword
                | State::Password
                | State::LoginFailed => {
                    // No verified password exchange; don't infer success.
                    self.stop("没有看到完整的用户名和密码登录过程就进入了命令行，本次连接不保存密码");
                }
                State::Shell => {
                    // Duplicate prompt redraw.
                }
                State::EnableWait
                    if self.auto_enable_waiting
                        && !privileged
                        && self.out_line.trim_end().ends_with('>')
                        && self.input_empty()
                        && self.in_esc == InEsc::None =>
                {
                    // A redraw without a new enable command; never send enable twice.
                    self.auto_enable_redrawn = true;
                }
                State::CommandResult
                | State::EnableWait
                | State::EnablePassword
                | State::EnableFailed
                | State::IgnoredInput => self.enter_shell(),
                State::Inactive => {}
            },
        }
    }

    fn enter_shell(&mut self) {
        self.attempt = None;
        self.auto_enable_waiting = false;
        self.auto_enable_redrawn = false;
        self.state = State::Shell;
        self.pump();
    }

    fn pump(&mut self) {
        while self.is_active() {
            match self.state {
                State::Username
                | State::Password
                | State::Shell
                | State::EnablePassword
                | State::IgnoredInput => {}
                _ => break,
            }
            let Some(mut line) = self.queue.pop_front() else {
                break;
            };
            match self.state {
                State::Username => {
                    self.auto_login = false;
                    self.username = Some(line);
                    self.state = State::AwaitPassword;
                }
                State::Password => {
                    self.attempt = Some(Attempt {
                        password: take_secret(&mut line.text),
                        valid: line.valid,
                        automatic: false,
                    });
                    self.state = State::VerifyLogin;
                }
                State::Shell => {
                    if line.valid && is_enable(line.text.expose()) {
                        self.state = State::EnableWait;
                    } else {
                        self.state = State::CommandResult;
                    }
                }
                State::EnablePassword => {
                    self.attempt = Some(Attempt {
                        password: take_secret(&mut line.text),
                        valid: line.valid,
                        automatic: false,
                    });
                    self.state = State::VerifyEnable;
                }
                State::IgnoredInput => {
                    self.state = State::CommandResult;
                }
                _ => unreachable!(),
            }
        }
    }

    fn login_failed(&mut self, out: &mut Vec<Action>) {
        let automatic = self.attempt.as_ref().is_some_and(|a| a.automatic);
        self.login_auto_blocked = true;
        self.auto_login = false;
        self.attempt = None;
        self.state = State::LoginFailed;
        if automatic {
            out.push(Action::Notify(
                crate::i18n::pick(
                    "已保存的登录密码无效，请手动输入",
                    "Saved login password was rejected; please enter manually",
                )
                .to_string(),
            ));
        }
    }

    fn enable_failed(&mut self, out: &mut Vec<Action>) {
        let automatic = self.attempt.as_ref().is_some_and(|a| a.automatic);
        if automatic {
            out.push(Action::Notify(
                crate::i18n::pick(
                    "已保存的二级密码无效，请手动输入",
                    "Saved enable password was rejected; please enter manually",
                )
                .to_string(),
            ));
        }
        if automatic || self.base.as_ref().is_some_and(|r| r.enable_password.is_some()) {
            self.enable_auto_blocked = true;
        }
        self.attempt = None;
    }

    fn login_success(&mut self, out: &mut Vec<Action>) {
        let attempt = self.attempt.take();
        let username = self.username.take();
        let (Some(a), Some(u)) = (attempt, username) else {
            self.stop("没有记录到本次登录的用户名或密码，本次连接不保存密码");
            return;
        };
        let candidate = if a.valid && u.valid {
            normalize_candidate(
                self.mac.as_deref().unwrap_or(""),
                self.port,
                u.text.expose(),
                &a.password,
            )
        } else {
            None
        };
        let Some(mut candidate) = candidate else {
            self.abort(out, "无法准确记录本次登录输入，本次连接不保存密码");
            return;
        };

        self.verified_login = Some((candidate.username.clone(), candidate.password.clone()));
        match &self.base {
            None => {
                self.base = Some(candidate.clone());
                self.saved_login = true;
                out.push(Action::Save(candidate));
            }
            Some(old) => {
                if old.username != candidate.username {
                    // Don't disclose another account's enable password automatically.
                    self.enable_auto_blocked = true;
                }
                if old.username != candidate.username || old.password != candidate.password {
                    let pair = (candidate.username.clone(), candidate.password.clone());
                    if self.proposed_login.as_ref() != Some(&pair) {
                        self.proposed_login = Some(pair);
                        candidate.enable_password = old.enable_password.clone();
                        candidate.note = old.note.clone();
                        candidate.auto_login = old.auto_login;
                        candidate.auto_enable = old.auto_enable;
                        out.push(Action::AskUpdate {
                            old: old.clone(),
                            new: candidate,
                        });
                    }
                }
            }
        }
    }

    fn enable_success(&mut self, out: &mut Vec<Action>) {
        let Some(a) = self.attempt.take() else {
            return;
        };
        if !a.valid || a.password.is_empty() {
            return;
        }
        let Some(old) = self.base.clone() else {
            return;
        };
        let mut new = old.clone();
        new.enable_password = Some(a.password.clone());
        new.updated = now();
        match &old.enable_password {
            Some(existing) if existing == &a.password => {}
            Some(_) => {
                if self.proposed_enable.as_ref() != Some(&a.password) {
                    self.proposed_enable = Some(a.password);
                    out.push(Action::AskUpdate { old, new });
                }
            }
            None => {
                self.base = Some(new.clone());
                self.saved_enable = true;
                out.push(Action::Save(new));
            }
        }
    }
}

fn push_diag(diag: &mut Vec<DiagEvent>, overflow: &mut bool, ev: DiagEvent) {
    if diag.len() >= MAX_DIAG {
        *overflow = true;
        return;
    }
    diag.push(ev);
}

fn normalize_candidate(mac: &str, port: u16, username: &str, password: &Secret) -> Option<Record> {
    let mut r = Record {
        mac: mac.to_string(),
        port,
        username: username.to_string(),
        password: password.clone(),
        enable_password: None,
        note: None,
        updated: now(),
        auto_login: true,
        auto_enable: true,
    };
    r.validate().ok().map(|_| r)
}

enum Buffered {
    Input(Secret),
    Output(Secret),
}

/// Holds traffic while ARP is being resolved on a background thread.
#[derive(Default)]
pub struct StartupBuffer {
    events: Vec<Buffered>,
    bytes: usize,
    overflow: bool,
    had_input: bool,
}

impl fmt::Debug for StartupBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StartupBuffer")
            .field("events", &self.events.len())
            .field("overflow", &self.overflow)
            .finish()
    }
}

impl StartupBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, e: Buffered, len: usize) {
        if self.overflow {
            return;
        }
        if self.bytes + len > MAX_STARTUP {
            self.events.clear();
            self.overflow = true;
            return;
        }
        self.bytes += len;
        self.events.push(e);
    }

    pub fn feed_input(&mut self, text: &str) {
        if !text.is_empty() {
            self.had_input = true;
        }
        self.push(Buffered::Input(Secret::new(text)), text.len());
    }

    pub fn feed_output(&mut self, text: &str) {
        self.push(Buffered::Output(Secret::new(text)), text.len());
    }

    /// Replay in original order. If the user already typed anything, suppress
    /// automatic sending during replay to avoid mixing credentials.
    pub fn finish(self, session: &mut LoginSession) -> Vec<Action> {
        let mut out = Vec::new();
        if self.overflow {
            session.disable();
            session.stop_reason = Some("识别设备 MAC 期间数据过多，本次连接不记录密码");
            return out;
        }
        session.suppress_auto = self.had_input;
        for e in self.events {
            match e {
                Buffered::Input(s) => out.extend(session.feed_input(s.expose())),
                Buffered::Output(s) => out.extend(session.feed_output(s.expose())),
            }
        }
        if self.had_input && session.is_active() {
            // Never mix an automatic reply with input the user already started.
            if matches!(
                session.state,
                State::Initial | State::Username | State::AwaitPassword | State::Password
            ) {
                session.login_auto_blocked = true;
                session.auto_login = false;
            }
            if matches!(session.state, State::EnableWait | State::EnablePassword) {
                session.enable_auto_blocked = true;
            }
        }
        session.suppress_auto = false;
        out
    }
}

/// Why the peer MAC could not be resolved, for diagnostics in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacLookupFailure {
    /// The local address of the TCP connection is not assigned to any adapter.
    LocalAddressNotFound,
    /// The peer is not on the subnet of the local address (routed connection).
    NotOnLink,
    /// The adapter did not answer ARP for the peer.
    NoArpReply,
    /// Windows returned an error while reading the address tables.
    SystemError,
}

impl MacLookupFailure {
    pub fn message(self) -> &'static str {
        let zh = crate::i18n::is_zh();
        match (self, zh) {
            (MacLookupFailure::LocalAddressNotFound, true) => "本机连接地址不属于任何网卡，无法识别设备 MAC",
            (MacLookupFailure::LocalAddressNotFound, false) => "Local address does not match any adapter; cannot resolve device MAC",
            (MacLookupFailure::NotOnLink, true) => "设备与本机不在同一网段（经过路由），无法按 MAC 记录密码",
            (MacLookupFailure::NotOnLink, false) => "Device is not on the same subnet (routed); MAC tracking skipped",
            (MacLookupFailure::NoArpReply, true) => "ARP 查询没有得到设备 MAC",
            (MacLookupFailure::NoArpReply, false) => "ARP lookup did not return a device MAC",
            (MacLookupFailure::SystemError, true) => "读取本机网络配置失败，无法识别设备 MAC",
            (MacLookupFailure::SystemError, false) => "Failed to read local network configuration; cannot resolve MAC",
        }
    }
}

fn translate_stop_reason<'a>(reason: &'a str, zh: bool) -> &'a str {
    if zh {
        return reason;
    }
    match reason {
        "本次连接已停止自动保存和填充密码" => "Auto-save and autofill stopped for this connection",
        "没有识别到设备 MAC，本次连接不记录密码" => "Device MAC not resolved; not tracking passwords for this connection",
        "端口无效，本次连接不记录密码" => "Invalid port; not tracking passwords for this connection",
        "已保存记录与当前设备不匹配，本次连接不记录密码" => "Saved record does not match this device; tracking disabled",
        "已保存记录与当前设备不匹配，本次连接停止记录" => "Saved record does not match this device; tracking stopped",
        "记录已在密码管理中删除，本次连接不再自动保存" => "Record deleted in Password Manager; auto-save stopped",
        "输入过多，本次连接已停止自动保存和填充密码" => "Too much input; auto-save and autofill stopped",
        "输入已中断，本次连接已停止自动保存和填充密码" => "Input interrupted; auto-save and autofill stopped",
        "输入已中断（Ctrl+C），本次连接已停止自动保存和填充密码" => "Input interrupted (Ctrl+C); auto-save and autofill stopped",
        "输入过长，本次连接已停止自动保存和填充密码" => "Input too long; auto-save and autofill stopped",
        "设备要求修改密码或出现未知密码提示，本次连接不保存密码" => "Password change or unknown password prompt detected; not saving",
        "登录后再次出现登录提示（已退出登录），本次连接停止记录" => "Login prompt reappeared after login; tracking stopped",
        "设备只要求密码、没有用户名提示，不支持记录" => "Device prompted for password without username; tracking unsupported",
        "用户名尚未输入就出现密码提示，无法对应输入，本次连接不保存密码" => "Password prompt appeared before username; not saving",
        "没有看到完整的用户名和密码登录过程就进入了命令行，本次连接不保存密码" => "Entered shell without full username/password flow; not saving",
        "没有记录到本次登录的用户名或密码，本次连接不保存密码" => "Login username or password was not captured; not saving",
        "识别设备 MAC 期间数据过多，本次连接不记录密码" => "Too much data during MAC lookup; not tracking passwords",
        _ => "Could not reliably capture login input; not saving",
    }
}

/// One local IPv4 address: the adapter that owns it, and its on-link prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalAddress {
    pub addr: Ipv4Addr,
    pub prefix_len: u8,
    pub if_index: u32,
}

/// Pick the adapter that owns `local` and check that `peer` is on its subnet.
/// Only the connection's own local address decides the adapter, so two adapters
/// on the same subnet (e.g. WLAN and Ethernet both in 192.168.1.0/24) never
/// make the lookup depend on which route Windows considers "best".
pub fn on_link_interface(
    local: Ipv4Addr,
    peer: Ipv4Addr,
    addresses: &[LocalAddress],
) -> std::result::Result<u32, MacLookupFailure> {
    let mut owned = false;
    for a in addresses.iter().filter(|a| a.addr == local) {
        owned = true;
        if same_subnet(local, peer, a.prefix_len) {
            return Ok(a.if_index);
        }
    }
    Err(if owned {
        MacLookupFailure::NotOnLink
    } else {
        MacLookupFailure::LocalAddressNotFound
    })
}



#[path = "macvault_io.rs"]
mod export_io;
pub use export_io::{decode_import_bytes, ImportIssue, ImportReport};

#[cfg(test)]
#[path = "macvault_tests.rs"]
mod tests;




