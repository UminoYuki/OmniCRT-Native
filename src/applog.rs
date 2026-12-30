//! Diagnostic logs under <dataDir>/diag/, split by module.
//!
//! Best-effort and synchronous. Failures are swallowed. Files are opened per
//! write so no handles stay open. Callers must only pass text already free of
//! secrets. The legacy <dataDir>/app.log is never touched.

use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DIAG_DIR: &str = "diag";
pub const ROTATE_BYTES: u64 = 1024 * 1024;
pub const ROTATED_KEEP: u32 = 2;
const MAX_LINE: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    App,
    Connection,
    Onu,
    Usage,
    Tools,
}

impl Module {
    pub const ALL: [Module; 5] = [
        Module::App,
        Module::Connection,
        Module::Onu,
        Module::Usage,
        Module::Tools,
    ];

    pub fn stem(self) -> &'static str {
        match self {
            Module::App => "app",
            Module::Connection => "connection",
            Module::Onu => "onu",
            Module::Usage => "usage",
            Module::Tools => "tools",
        }
    }

    pub fn file_name(self) -> String {
        format!("{}.log", self.stem())
    }

    pub fn rotated_name(self, n: u32) -> String {
        format!("{}.{n}.log", self.stem())
    }
}

struct Sink {
    enabled: bool,
    /// Data directory. Logs are written to <dir>/diag.
    dir: PathBuf,
    failed: [bool; 5],
}

static SINK: Mutex<Sink> = Mutex::new(Sink {
    enabled: true,
    dir: PathBuf::new(),
    failed: [false; 5],
});

fn with_sink(f: impl FnOnce(&mut Sink)) {
    let mut guard = match SINK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    f(&mut guard);
}

fn index(m: Module) -> usize {
    match m {
        Module::App => 0,
        Module::Connection => 1,
        Module::Onu => 2,
        Module::Usage => 3,
        Module::Tools => 4,
    }
}

impl Sink {
    fn diag(&self) -> PathBuf {
        self.dir.join(DIAG_DIR)
    }

    fn rotate(&self, m: Module) {
        let dir = self.diag();
        let _ = fs::remove_file(dir.join(m.rotated_name(ROTATED_KEEP)));
        for n in (1..ROTATED_KEEP).rev() {
            let _ = fs::rename(dir.join(m.rotated_name(n)), dir.join(m.rotated_name(n + 1)));
        }
        let _ = fs::rename(dir.join(m.file_name()), dir.join(m.rotated_name(1)));
    }

    fn write_line(&mut self, m: Module, level: &str, msg: &str) {
        if !self.enabled || self.dir.as_os_str().is_empty() {
            return;
        }
        let i = index(m);
        if self.failed[i] {
            return;
        }
        let dir = self.diag();
        if fs::create_dir_all(&dir).is_err() {
            self.failed[i] = true;
            return;
        }
        let path = dir.join(m.file_name());
        let mut msg = msg.replace(['\r', '\n'], " ");
        if msg.len() > MAX_LINE {
            let mut cut = MAX_LINE;
            while !msg.is_char_boundary(cut) {
                cut -= 1;
            }
            msg.truncate(cut);
            msg.push('…');
        }
        let line = format!(
            "{} [{level}] {msg}\r\n",
            Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
        );
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > 0 && size + line.len() as u64 > ROTATE_BYTES {
            self.rotate(m);
        }
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(mut f) => {
                if f.write_all(line.as_bytes()).is_err() {
                    self.failed[i] = true;
                }
            }
            Err(_) => self.failed[i] = true,
        }
    }
}

/// Point the logs at a data directory (startup or after the data directory changes).
pub fn configure(dir: &Path, enabled: bool) {
    with_sink(|s| {
        s.dir = dir.to_path_buf();
        s.failed = [false; 5];
        s.enabled = enabled;
    });
}

pub fn set_enabled(enabled: bool) {
    with_sink(|s| {
        s.enabled = enabled;
        if enabled {
            s.failed = [false; 5];
        }
    });
}

pub fn enabled() -> bool {
    let guard = match SINK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.enabled
}

/// Data directory the logs belong to (not the diag subdirectory).
pub fn log_dir() -> PathBuf {
    let guard = match SINK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.dir.clone()
}

pub fn diag_dir() -> PathBuf {
    log_dir().join(DIAG_DIR)
}

pub fn write(module: Module, level: &str, msg: &str) {
    with_sink(|s| s.write_line(module, level, msg));
}

pub fn info(msg: &str) {
    write(Module::App, "INFO", msg);
}
pub fn warn(msg: &str) {
    write(Module::App, "WARN", msg);
}
pub fn error(msg: &str) {
    write(Module::App, "ERROR", msg);
}

pub fn connection(msg: &str) {
    write(Module::Connection, "INFO", msg);
}
pub fn connection_warn(msg: &str) {
    write(Module::Connection, "WARN", msg);
}
pub fn onu(msg: &str) {
    write(Module::Onu, "INFO", msg);
}
pub fn onu_warn(msg: &str) {
    write(Module::Onu, "WARN", msg);
}
pub fn onu_error(msg: &str) {
    write(Module::Onu, "ERROR", msg);
}
pub fn usage(msg: &str) {
    write(Module::Usage, "INFO", msg);
}
pub fn tools(msg: &str) {
    write(Module::Tools, "INFO", msg);
}
pub fn tools_warn(msg: &str) {
    write(Module::Tools, "WARN", msg);
}

/// Record panics (runs before abort when the profile uses panic = "abort").
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".into());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        let payload = scrub_line(&payload, &[]);
        error(&format!("panic at {location}: {payload}"));
        previous(info);
    }));
}

fn is_credential_line(lower: &str) -> bool {
    [
        "login", "username", "user name", "password", "passwd", "passphrase", "secret",
        "用户名", "用户", "密码", "口令",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

/// Make one captured output line safe to write.
pub fn scrub_line(line: &str, secrets: &[String]) -> String {
    let mut s = line.trim_end_matches(['\r', '\n']).to_string();
    let lower = s.to_lowercase();
    if is_credential_line(&lower) {
        if let Some(pos) = s.find([':', '：']) {
            let end = pos + s[pos..].chars().next().map(char::len_utf8).unwrap_or(1);
            if end < s.len() {
                s.truncate(end);
                s.push_str(" <已隐去>");
            }
        }
    }
    let mut masks: Vec<&str> = secrets
        .iter()
        .map(String::as_str)
        .filter(|m| m.chars().count() >= 2)
        .collect();
    masks.sort_by_key(|m| std::cmp::Reverse(m.len()));
    masks.dedup();
    for m in masks {
        if s.contains(m) {
            s = s.replace(m, "***");
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut count = 0usize;
    for c in s.chars() {
        if count >= 160 {
            out.push('…');
            break;
        }
        count += 1;
        if c.is_control() {
            out.push_str(&format!("\\x{:02x}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omnicrt-applog-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn scrub_drops_echoed_credentials_and_masks_known_values() {
        let secrets = vec!["S3cretPw".to_string(), "root".to_string(), "typed-user".to_string()];
        assert_eq!(
            scrub_line("HG6143F3 login: root", &secrets),
            "HG6143F3 login: <已隐去>"
        );
        assert_eq!(
            scrub_line("factorymode, root login!Password: S3cretPw", &secrets),
            "factorymode, *** login!Password: <已隐去>"
        );
        let line = scrub_line("echo S3cretPw and typed-user\x1b[0m", &secrets);
        assert_eq!(line, "echo *** and ***\\x1b[0m");
        assert!(!line.contains("S3cretPw"));
        let long = "x".repeat(500);
        assert!(scrub_line(&long, &[]).chars().count() <= 161);
    }

    #[test]
    fn modules_write_separate_files_under_diag_and_leave_legacy_log() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = temp_dir("modules");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.log"), "legacy").unwrap();
        configure(&dir, true);
        info("start");
        connection("connected telnet 127.0.0.1:23");
        onu("mac lookup");
        usage("open notes");
        tools("tftp start");
        let diag = dir.join("diag");
        assert!(fs::read_to_string(diag.join("app.log")).unwrap().contains("start"));
        assert!(fs::read_to_string(diag.join("connection.log")).unwrap().contains("connected"));
        assert!(fs::read_to_string(diag.join("onu.log")).unwrap().contains("mac lookup"));
        assert!(fs::read_to_string(diag.join("usage.log")).unwrap().contains("open notes"));
        assert!(fs::read_to_string(diag.join("tools.log")).unwrap().contains("tftp start"));
        assert_eq!(fs::read_to_string(dir.join("app.log")).unwrap(), "legacy");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_keeps_current_and_two_old_files() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = temp_dir("rotate");
        configure(&dir, true);
        let filler = "a".repeat(300);
        for i in 0..14_000 {
            usage(&format!("line {i} {filler}"));
        }
        let diag = dir.join("diag");
        let cur = fs::metadata(diag.join("usage.log")).unwrap().len();
        assert!(cur <= ROTATE_BYTES, "current {cur}");
        assert!(diag.join("usage.1.log").exists());
        assert!(diag.join("usage.2.log").exists());
        assert!(!diag.join("usage.3.log").exists());
        let text = fs::read_to_string(diag.join("usage.log")).unwrap();
        assert!(text.contains("line 13999"));
        assert!(!text.contains("line 0 "));

        let other = temp_dir("other");
        configure(&other, true);
        info("after move");
        assert!(fs::read_to_string(other.join("diag").join("app.log"))
            .unwrap()
            .contains("after move"));

        set_enabled(false);
        info("should not appear");
        connection("should not appear");
        assert!(!fs::read_to_string(other.join("diag").join("app.log"))
            .unwrap()
            .contains("should not appear"));
        assert!(!other.join("diag").join("connection.log").exists());
        set_enabled(true);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn scrubbed_context_written_to_log_never_contains_secrets() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = temp_dir("secrets");
        configure(&dir, true);
        let secrets = vec![
            "S3cretPw".to_string(),
            "En4blePw".to_string(),
            "typed-user".to_string(),
            "manual-pass".to_string(),
        ];
        for line in [
            "HG6143F3 login: typed-user",
            "factorymode, typed-user login!Password: S3cretPw",
            "Password: manual-pass",
            "enable",
            "Password: En4blePw",
            "bad command: S3cretPw manual-pass",
            "> typed-user",
        ] {
            onu_warn(&format!("previous output: {}", scrub_line(line, &secrets)));
        }
        let text = fs::read_to_string(dir.join("diag").join("onu.log")).unwrap();
        for secret in &secrets {
            assert!(!text.contains(secret.as_str()), "{secret} leaked: {text}");
        }
        assert!(text.contains("login: <已隐去>"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
