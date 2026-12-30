//! Application diagnostic log: <dataDir>/app.log.
//!
//! Best-effort and synchronous: every failure is swallowed, nothing here can
//! panic or block the UI beyond a local file append. Callers must only pass
//! text that has already been scrubbed of secrets.

use chrono::Local;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const LOG_FILE: &str = "app.log";
/// Rotate when app.log reaches this size.
pub const ROTATE_BYTES: u64 = 1024 * 1024;
/// Rotated copies kept besides app.log: app.1.log and app.2.log.
pub const ROTATED_KEEP: u32 = 2;
const MAX_LINE: usize = 400;

struct Sink {
    enabled: bool,
    dir: PathBuf,
    file: Option<File>,
    size: u64,
    /// Set after an I/O error so a failing disk is not retried on every line.
    failed: bool,
}

static SINK: Mutex<Sink> = Mutex::new(Sink {
    enabled: true,
    dir: PathBuf::new(),
    file: None,
    size: 0,
    failed: false,
});

fn with_sink(f: impl FnOnce(&mut Sink)) {
    // A poisoned lock only means a previous writer panicked; the sink stays usable.
    let mut guard = match SINK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    f(&mut guard);
}

fn rotated_name(n: u32) -> String {
    format!("app.{n}.log")
}

impl Sink {
    fn path(&self) -> PathBuf {
        self.dir.join(LOG_FILE)
    }

    fn open(&mut self) {
        if self.file.is_some() || self.failed || self.dir.as_os_str().is_empty() {
            return;
        }
        if fs::create_dir_all(&self.dir).is_err() {
            self.failed = true;
            return;
        }
        match OpenOptions::new().create(true).append(true).open(self.path()) {
            Ok(f) => {
                self.size = f.metadata().map(|m| m.len()).unwrap_or(0);
                self.file = Some(f);
            }
            Err(_) => self.failed = true,
        }
    }

    fn rotate(&mut self) {
        self.file = None;
        let _ = fs::remove_file(self.dir.join(rotated_name(ROTATED_KEEP)));
        for n in (1..ROTATED_KEEP).rev() {
            let _ = fs::rename(self.dir.join(rotated_name(n)), self.dir.join(rotated_name(n + 1)));
        }
        let _ = fs::rename(self.path(), self.dir.join(rotated_name(1)));
        self.size = 0;
    }

    fn write_line(&mut self, level: &str, msg: &str) {
        if !self.enabled {
            return;
        }
        self.open();
        let Some(_) = self.file else { return };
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
        if self.size > 0 && self.size + line.len() as u64 > ROTATE_BYTES {
            self.rotate();
            self.open();
        }
        let Some(file) = self.file.as_mut() else { return };
        // One write per line; the OS append keeps lines whole.
        if file.write_all(line.as_bytes()).is_err() {
            self.file = None;
            self.failed = true;
            return;
        }
        self.size += line.len() as u64;
    }
}

/// Point the log at a data directory (startup or after the data directory changes).
pub fn configure(dir: &Path, enabled: bool) {
    with_sink(|s| {
        if s.dir != dir {
            s.file = None;
            s.dir = dir.to_path_buf();
        }
        s.failed = false;
        s.enabled = enabled;
    });
}

pub fn set_enabled(enabled: bool) {
    with_sink(|s| {
        s.enabled = enabled;
        if enabled {
            s.failed = false;
        } else {
            s.file = None;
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

pub fn log_dir() -> PathBuf {
    let guard = match SINK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.dir.clone()
}

pub fn info(msg: &str) {
    with_sink(|s| s.write_line("INFO", msg));
}

pub fn warn(msg: &str) {
    with_sink(|s| s.write_line("WARN", msg));
}

pub fn error(msg: &str) {
    with_sink(|s| s.write_line("ERROR", msg));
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
        // Panic messages are program text, but scrub anything that looks secret anyway.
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

/// Make one captured output line safe to write:
/// - on login/password lines, drop everything after the first ':' / '：'
///   (the device may echo the typed username or password there);
/// - mask every occurrence of a known secret or recently typed input;
/// - escape control characters and truncate.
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

    // The sink is global, so tests that reconfigure it must not overlap.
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
        // Not a credential line: the colon stays, but known values are masked.
        let line = scrub_line("echo S3cretPw and typed-user\x1b[0m", &secrets);
        assert_eq!(line, "echo *** and ***\\x1b[0m");
        assert!(!line.contains("S3cretPw"));
        let long = "x".repeat(500);
        assert!(scrub_line(&long, &[]).chars().count() <= 161);
    }

    #[test]
    fn rotation_keeps_current_and_two_old_files() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = temp_dir("rotate");
        configure(&dir, true);
        let filler = "a".repeat(300);
        for i in 0..14_000 {
            info(&format!("line {i} {filler}"));
        }
        let cur = fs::metadata(dir.join(LOG_FILE)).unwrap().len();
        assert!(cur <= ROTATE_BYTES, "current {cur}");
        assert!(dir.join("app.1.log").exists());
        assert!(dir.join("app.2.log").exists());
        assert!(!dir.join("app.3.log").exists());
        for n in 1..=2 {
            assert!(fs::metadata(dir.join(rotated_name(n))).unwrap().len() <= ROTATE_BYTES + 512);
        }
        // Oldest lines are gone, newest remain in app.log.
        let text = fs::read_to_string(dir.join(LOG_FILE)).unwrap();
        assert!(text.contains("line 13999"));
        assert!(!text.contains("line 0 "));

        // Data directory change moves the log.
        let other = temp_dir("other");
        configure(&other, true);
        info("after move");
        assert!(fs::read_to_string(other.join(LOG_FILE)).unwrap().contains("after move"));

        set_enabled(false);
        info("should not appear");
        assert!(!fs::read_to_string(other.join(LOG_FILE)).unwrap().contains("should not appear"));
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
            warn(&format!("previous output: {}", scrub_line(line, &secrets)));
        }
        let text = fs::read_to_string(dir.join(LOG_FILE)).unwrap();
        for secret in &secrets {
            assert!(!text.contains(secret.as_str()), "{secret} leaked: {text}");
        }
        assert!(text.contains("login: <已隐去>"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
