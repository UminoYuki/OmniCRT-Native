//! Diagnostic log export: time-range filtering and a small stored ZIP writer.

use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Today,
    Last3,
    Last7,
    All,
}

impl Range {
    pub fn label(self) -> &'static str {
        match self {
            Range::Today => "today",
            Range::Last3 => "last 3 days",
            Range::Last7 => "last 7 days",
            Range::All => "all",
        }
    }
}

/// First calendar day included, or None for all.
pub fn range_start(range: Range, today: NaiveDate) -> Option<NaiveDate> {
    match range {
        Range::All => None,
        Range::Today => Some(today),
        Range::Last3 => Some(today - Duration::days(2)),
        Range::Last7 => Some(today - Duration::days(6)),
    }
}

fn parse_stamp(line: &str) -> Option<NaiveDateTime> {
    // ai-audit.log entries start with "[YYYY-MM-DD HH:MM:SS]".
    if let Some(rest) = line.strip_prefix('[') {
        if rest.as_bytes().get(19) != Some(&b']') {
            return None;
        }
        return NaiveDateTime::parse_from_str(rest.get(..19)?, "%Y-%m-%d %H:%M:%S").ok();
    }
    if !line.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    NaiveDateTime::parse_from_str(line.get(..23)?, "%Y-%m-%d %H:%M:%S%.3f").ok()
}

fn read_lossy(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Keep entries whose timestamp is inside the range. Lines without a timestamp
/// are continuations and follow the entry above them.
pub fn filter_log(text: &str, range: Range, today: NaiveDate) -> String {
    let start = range_start(range, today);
    let mut out = String::new();
    let mut keep = start.is_none();
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if let Some(ts) = parse_stamp(bare) {
            keep = match start {
                None => true,
                Some(day) => ts.date() >= day,
            };
        }
        if keep {
            out.push_str(line);
        }
    }
    out
}

pub fn module_files(dir: &Path, stem: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in [
        format!("{stem}.2.log"),
        format!("{stem}.1.log"),
        format!("{stem}.log"),
    ] {
        let p = dir.join(name);
        if p.is_file() {
            out.push(p);
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Stored (uncompressed) ZIP. Names are ASCII file names only.
pub fn write_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    use chrono::{Datelike, Timelike};
    let now = Local::now();
    let dos_time = ((now.hour() << 11) | (now.minute() << 5) | (now.second() / 2)) as u16;
    let dos_date = (((now.year() - 1980).clamp(0, 127) as u32) << 9 | now.month() << 5 | now.day()) as u16;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_b = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;
        push_u32(&mut out, 0x0403_4b50);
        push_u16(&mut out, 20);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0); // stored
        push_u16(&mut out, dos_time);
        push_u16(&mut out, dos_date);
        push_u32(&mut out, crc);
        push_u32(&mut out, data.len() as u32);
        push_u32(&mut out, data.len() as u32);
        push_u16(&mut out, name_b.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        push_u32(&mut central, 0x0201_4b50);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, dos_time);
        push_u16(&mut central, dos_date);
        push_u32(&mut central, crc);
        push_u32(&mut central, data.len() as u32);
        push_u32(&mut central, data.len() as u32);
        push_u16(&mut central, name_b.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, offset);
        central.extend_from_slice(name_b);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    push_u32(&mut out, 0x0605_4b50);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, entries.len() as u16);
    push_u16(&mut out, entries.len() as u16);
    push_u32(&mut out, cd_size);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    out
}

pub struct ExportRequest {
    pub diag_dir: PathBuf,
    pub audit_path: PathBuf,
    /// app, connection, onu, usage, tools
    pub modules: [bool; 5],
    pub audit: bool,
    pub range: Range,
    pub logging_enabled: bool,
    pub version: String,
}

pub fn default_zip_name() -> String {
    format!("OmniCRT-logs-{}.zip", Local::now().format("%Y%m%d-%H%M%S"))
}

/// Collect filtered logs. Returns None when nothing matches.
pub fn collect_export(req: &ExportRequest) -> Option<Vec<(String, Vec<u8>)>> {
    let today = Local::now().date_naive();
    let stems = ["app", "connection", "onu", "usage", "tools"];
    let mut entries = Vec::new();
    for (i, stem) in stems.iter().enumerate() {
        if !req.modules[i] {
            continue;
        }
        for path in module_files(&req.diag_dir, stem) {
            let Some(text) = read_lossy(&path) else { continue };
            let filtered = filter_log(&text, req.range, today);
            if filtered.is_empty() {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            entries.push((name, filtered.into_bytes()));
        }
    }
    if req.audit {
        for path in [req.audit_path.with_extension("log.old"), req.audit_path.clone()] {
            let Some(text) = read_lossy(&path) else { continue };
            let filtered = filter_log(&text, req.range, today);
            if !filtered.is_empty() {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                entries.push((name, filtered.into_bytes()));
            }
        }
    }
    if entries.is_empty() {
        return None;
    }
    let mut modules = Vec::new();
    for (i, stem) in stems.iter().enumerate() {
        if req.modules[i] {
            modules.push(*stem);
        }
    }
    if req.audit {
        modules.push("ai-audit");
    }
    let info = format!(
        "OmniCRT Native v{}\r\nexported: {}\r\nrange: {}\r\nmodules: {}\r\nlogging enabled: {}\r\n",
        req.version,
        Local::now().format("%Y-%m-%d %H:%M:%S"),
        req.range.label(),
        modules.join(", "),
        if req.logging_enabled { "yes" } else { "no" }
    );
    entries.push(("info.txt".into(), info.into_bytes()));
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_keeps_continuations_with_their_entry() {
        let text = "2026-12-20 10:00:00.000 [INFO] old\r\n2026-12-29 10:00:00.000 [INFO] recent\r\ncontinued\r\n2026-12-30 10:00:00.000 [INFO] today\r\n";
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let got = filter_log(text, Range::Today, today);
        assert!(got.contains("today"));
        assert!(!got.contains("recent"));
        assert!(!got.contains("continued"));
        let got = filter_log(text, Range::Last3, today);
        assert!(got.contains("recent"));
        assert!(got.contains("continued"));
        assert!(!got.contains("old"));
        let got = filter_log(text, Range::All, today);
        assert!(got.contains("old"));
    }

    #[test]
    fn filter_reads_audit_entries() {
        let text = "[2026-12-01 10:00:00] host model=m\n>>> old\n\n[2026-12-30 09:00:00] host model=m\n>>> 中文提问内容比较长一些\n    2026-12-01 00:00:00.000 inner\n<<< answer\n\n";
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let got = filter_log(text, Range::Last7, today);
        assert!(got.starts_with("[2026-12-30"));
        assert!(got.contains("inner") && got.contains("answer"));
        assert!(parse_stamp("中文中文中文中文中文中文").is_none());
    }

    #[test]
    fn stored_zip_layout() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let zip = write_zip(&[
            ("info.txt".into(), b"hello".to_vec()),
            ("usage.log".into(), b"line\r\n".to_vec()),
        ]);
        assert_eq!(&zip[..4], b"PK\x03\x04");
        let end = zip.len() - 22;
        assert_eq!(&zip[end..end + 4], b"PK\x05\x06");
        assert_eq!(zip[end + 10], 2);
        let cd = u32::from_le_bytes(zip[end + 16..end + 20].try_into().unwrap()) as usize;
        assert_eq!(&zip[cd..cd + 4], b"PK\x01\x02");
    }

    #[test]
    fn empty_export_is_none() {
        let dir = std::env::temp_dir().join(format!("omnicrt-exp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let req = ExportRequest {
            diag_dir: dir.clone(),
            audit_path: dir.join("ai-audit.log"),
            modules: [true; 5],
            audit: false,
            range: Range::All,
            logging_enabled: true,
            version: "0.5.11".into(),
        };
        assert!(collect_export(&req).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
