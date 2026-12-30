//! Plain-text import/export of the ONU password vault (CSV and JSON).
//! Exported files contain plaintext passwords; the UI must warn before writing one.

use super::*;

const CSV_HEADER: [&str; 8] = ["mac", "port", "username", "password", "enablePassword", "note", "autoLogin", "autoEnable"];
const BOM: &str = "\u{feff}";
pub const JSON_FORMAT: &str = "omnicrt-onu-passwords";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportIssue {
    /// 1-based line (CSV) or record index (JSON). 0 means the whole file.
    pub line: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    /// Rows identical to the stored record.
    pub unchanged: usize,
    pub skipped: usize,
    pub issues: Vec<ImportIssue>,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        if crate::i18n::is_zh() {
            format!(
                "新增 {} 条，更新 {} 条，无变化 {} 条，跳过 {} 条",
                self.added, self.updated, self.unchanged, self.skipped
            )
        } else {
            format!(
                "Added {}, updated {}, unchanged {}, skipped {}",
                self.added, self.updated, self.unchanged, self.skipped
            )
        }
    }
    fn skip(&mut self, line: usize, reason: impl Into<String>) {
        self.skipped += 1;
        self.issues.push(ImportIssue { line, reason: reason.into() });
    }
}

#[derive(Default)]
struct Row {
    mac: String,
    port: String,
    username: String,
    password: Secret,
    enable: Secret,
    note: String,
    auto_login: Option<bool>,
    auto_enable: Option<bool>,
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\r', '\n']) || s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

impl Vault {
    /// CSV, UTF-8 with BOM, CRLF line ends, so Excel opens it correctly.
    pub fn export_csv(&self) -> String {
        let mut out = String::from(BOM);
        out.push_str(&CSV_HEADER.join(","));
        out.push_str("\r\n");
        for r in self.records.values() {
            let fields = [
                r.mac.clone(),
                r.port.to_string(),
                r.username.clone(),
                r.password.expose().to_string(),
                r.enable_password.as_ref().map(|p| p.expose().to_string()).unwrap_or_default(),
                r.note.clone().unwrap_or_default(),
                r.auto_login.to_string(),
                r.auto_enable.to_string(),
            ];
            out.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
            out.push_str("\r\n");
        }
        out
    }

    /// Plain-text JSON export (not the encrypted on-disk format).
    pub fn export_json(&self) -> String {
        let records: Vec<serde_json::Value> = self
            .records
            .values()
            .map(|r| {
                serde_json::json!({
                    "mac": r.mac,
                    "port": r.port,
                    "username": r.username,
                    "password": r.password.expose(),
                    "enablePassword": r.enable_password.as_ref().map(|p| p.expose()),
                    "note": r.note,
                    "autoLogin": r.auto_login,
                    "autoEnable": r.auto_enable,
                })
            })
            .collect();
        let doc = serde_json::json!({ "format": JSON_FORMAT, "version": 1, "records": records });
        serde_json::to_string_pretty(&doc).unwrap_or_default()
    }

    /// Detects CSV or JSON from the content and merges it. Never removes records.
    pub fn import_auto(&mut self, text: &str) -> std::result::Result<ImportReport, String> {
        let body = text.strip_prefix(BOM).unwrap_or(text);
        if body.trim_start().starts_with(['{', '[']) {
            self.import_json(text)
        } else {
            self.import_csv(text)
        }
    }

    pub fn import_csv(&mut self, text: &str) -> std::result::Result<ImportReport, String> {
        let body = text.strip_prefix(BOM).unwrap_or(text);
        let rows = parse_csv(body)?;
        let mut rows = rows.into_iter().filter(|(_, f)| !(f.len() == 1 && f[0].trim().is_empty()));
        let Some((_, header)) = rows.next() else {
            return Err(crate::i18n::pick("文件为空", "File is empty").into());
        };
        let mut cols: [Option<usize>; 8] = [None; 8];
        for (i, h) in header.iter().enumerate() {
            if let Some(k) = header_kind(h) {
                if cols[k].is_none() {
                    cols[k] = Some(i);
                }
            }
        }
        let missing: Vec<&str> = (0..4).filter(|&k| cols[k].is_none()).map(|k| CSV_HEADER[k]).collect();
        if !missing.is_empty() {
            return Err(if crate::i18n::is_zh() {
            format!("缺少表头列：{}", missing.join(", "))
        } else {
            format!("Missing header column(s): {}", missing.join(", "))
        });
        }
        let mut report = ImportReport::default();
        for (line, fields) in rows {
            let get = |k: usize| cols[k].and_then(|i| fields.get(i)).map(String::as_str).unwrap_or("");
            let (Some(auto_login), Some(auto_enable)) =
                (parse_auto(get(6)), parse_auto(get(7)))
            else {
                report.skip(line, crate::i18n::pick("自动登录或自动提权必须为 true 或 false", "auto_login / auto_enable must be true or false"));
                continue;
            };
            let row = Row {
                auto_login,
                auto_enable,
                mac: get(0).to_string(),
                port: get(1).to_string(),
                username: get(2).to_string(),
                password: Secret::new(get(3)),
                enable: Secret::new(get(4)),
                note: get(5).to_string(),
            };
            self.merge_row(line, row, &mut report);
        }
        Ok(report)
    }

    pub fn import_json(&mut self, text: &str) -> std::result::Result<ImportReport, String> {
        let body = text.strip_prefix(BOM).unwrap_or(text);
        let doc: serde_json::Value = serde_json::from_str(body).map_err(|e| if crate::i18n::is_zh() { format!("JSON 格式错误：{e}") } else { format!("Invalid JSON: {e}") })?;
        let records = match &doc {
            serde_json::Value::Array(a) => a,
            serde_json::Value::Object(o) => {
                if o.get("format").and_then(|f| f.as_str()) != Some(JSON_FORMAT) {
                    if o.contains_key("version") {
                        return Err(crate::i18n::pick("这是加密的密码库文件，不是导出文件；请选择用「导出」生成的文件", "This is an encrypted vault file, not an export file; choose a file created with Export").into());
                    }
                    return Err(crate::i18n::pick("不是 ONU 密码导出文件", "Not an ONU password export file").into());
                }
                match o.get("records") {
                    Some(serde_json::Value::Array(a)) => a,
                    _ => return Err(crate::i18n::pick("JSON 缺少 records 数组", "JSON is missing the records array").into()),
                }
            }
            _ => return Err(crate::i18n::pick("JSON 格式错误", "Invalid JSON format").into()),
        };
        let mut report = ImportReport::default();
        for (i, v) in records.iter().enumerate() {
            let line = i + 1;
            let Some(o) = v.as_object() else {
                report.skip(line, crate::i18n::pick("记录不是对象", "Record is not a JSON object"));
                continue;
            };
            let s = |keys: &[&str]| -> Option<String> {
                for (k, val) in o {
                    if keys.iter().any(|want| header_eq(k, want)) {
                        return match val {
                            serde_json::Value::String(s) => Some(s.clone()),
                            serde_json::Value::Number(n) => Some(n.to_string()),
                            serde_json::Value::Null => Some(String::new()),
                            _ => None,
                        };
                    }
                }
                Some(String::new())
            };
            let (Some(mac), Some(port), Some(username), Some(password), Some(enable), Some(note)) = (
                s(&["mac"]),
                s(&["port"]),
                s(&["username"]),
                s(&["password"]),
                s(&["enablePassword", "enable_password"]),
                s(&["note"]),
            ) else {
                report.skip(line, crate::i18n::pick("字段类型错误", "Invalid field type"));
                continue;
            };
            let flag = |keys: &[&str]| -> Option<Option<bool>> {
                for (k, val) in o {
                    if keys.iter().any(|want| header_eq(k, want)) {
                        return match val {
                            serde_json::Value::Bool(b) => Some(Some(*b)),
                            serde_json::Value::Null => Some(None),
                            serde_json::Value::String(s) => parse_auto(s),
                            serde_json::Value::Number(n) => parse_auto(&n.to_string()),
                            _ => None,
                        };
                    }
                }
                Some(None)
            };
            let (Some(auto_login), Some(auto_enable)) = (
                flag(&["autoLogin", "auto_login"]),
                flag(&["autoEnable", "auto_enable"]),
            ) else {
                report.skip(line, crate::i18n::pick("自动登录或自动提权必须为 true 或 false", "auto_login / auto_enable must be true or false"));
                continue;
            };
            let row = Row {
                mac,
                port,
                username,
                password: Secret::new(password),
                enable: Secret::new(enable),
                note,
                auto_login,
                auto_enable,
            };
            self.merge_row(line, row, &mut report);
        }
        Ok(report)
    }

    fn merge_row(&mut self, line: usize, row: Row, report: &mut ImportReport) {
        let mac = match normalize_mac(&row.mac) {
            Ok(m) => m,
            Err(_) => return report.skip(line, if crate::i18n::is_zh() { format!("MAC 地址无效：{}", row.mac.trim()) } else { format!("Invalid MAC address: {}", row.mac.trim()) }),
        };
        let port_text = row.port.trim();
        let port: u16 = if port_text.is_empty() {
            23
        } else {
            match port_text.parse::<u16>() {
                Ok(p) if p != 0 => p,
                _ => return report.skip(line, if crate::i18n::is_zh() { format!("端口无效：{port_text}") } else { format!("Invalid port: {port_text}") }),
            }
        };
        let username = row.username.trim().to_string();
        let enable = row.enable.expose();
        let note = row.note.trim();
        let mut rec = Record {
            mac: mac.clone(),
            port,
            username,
            password: row.password.clone(),
            enable_password: if enable.is_empty() { None } else { Some(Secret::new(enable)) },
            note: if note.is_empty() { None } else { Some(note.to_string()) },
            updated: now(),
            auto_login: row.auto_login.unwrap_or(true),
            auto_enable: row.auto_enable.unwrap_or(true),
        };
        if rec.validate().is_err() {
            let why = if rec.username.is_empty() {
                crate::i18n::pick("用户名为空", "Username is empty")
            } else if rec.password.is_empty() {
                crate::i18n::pick("密码为空", "Password is empty")
            } else {
                crate::i18n::pick("用户名、密码或二级密码含控制字符或过长", "Username, password, or enable password has control chars or is too long")
            };
            return report.skip(line, why);
        }
        match self.records.get(&(mac.clone(), port)) {
            None => {
                self.records.insert((mac, port), rec);
                report.added += 1;
            }
            Some(old) => {
                rec.auto_login = row.auto_login.unwrap_or(old.auto_login);
                rec.auto_enable = row.auto_enable.unwrap_or(old.auto_enable);
                let same = old.username == rec.username
                    && old.auto_login == rec.auto_login
                    && old.auto_enable == rec.auto_enable
                    && old.password == rec.password
                    && old.enable_password == rec.enable_password
                    && old.note.as_deref().unwrap_or("") == rec.note.as_deref().unwrap_or("");
                if same {
                    report.unchanged += 1;
                } else {
                    rec.updated = now().max(old.updated);
                    self.records.insert((mac, port), rec);
                    report.updated += 1;
                }
            }
        }
    }
}

fn header_eq(a: &str, b: &str) -> bool {
    let norm = |s: &str| -> String {
        s.trim().trim_start_matches(BOM).chars().filter(|c| !matches!(c, ' ' | '_' | '-')).flat_map(char::to_lowercase).collect()
    };
    norm(a) == norm(b)
}

fn parse_auto(s: &str) -> Option<Option<bool>> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" => Some(None),
        "true" | "1" | "yes" | "on" | "是" | "开" => Some(Some(true)),
        "false" | "0" | "no" | "off" | "否" | "关" => Some(Some(false)),
        _ => None,
    }
}

fn header_kind(h: &str) -> Option<usize> {
    const ALIASES: [&[&str]; 8] = [
        &["mac", "macaddress", "macaddr", "设备mac", "mac地址"],
        &["port", "端口"],
        &["username", "user", "login", "用户名", "账号", "帐号"],
        &["password", "pass", "pwd", "密码", "一级密码", "登录密码"],
        &["enablepassword", "enable", "enablepwd", "二级密码", "enable密码"],
        &["note", "notes", "comment", "备注", "说明"],
        &["autoLogin", "自动登录"],
        &["autoEnable", "自动提权"],
    ];
    (0..8).find(|&k| ALIASES[k].iter().any(|a| header_eq(h, a)))
}

/// RFC 4180-style parser. Returns (starting line, fields) per record.
fn parse_csv(s: &str) -> std::result::Result<Vec<(usize, Vec<String>)>, String> {
    let mut rows = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut line = 1usize;
    let mut start_line = 1usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => in_quotes = true,
            ',' => {
                fields.push(std::mem::take(&mut field));
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line += 1;
                fields.push(std::mem::take(&mut field));
                rows.push((start_line, std::mem::take(&mut fields)));
                start_line = line;
            }
            _ => field.push(c),
        }
    }
    if in_quotes {
        return Err(if crate::i18n::is_zh() { format!("第 {start_line} 行起有未闭合的引号") } else { format!("Unclosed quote starting at line {start_line}") });
    }
    if !field.is_empty() || !fields.is_empty() {
        fields.push(field);
        rows.push((start_line, fields));
    }
    Ok(rows)
}

/// Decode an import file: UTF-8 (with or without BOM) first, then UTF-16 when
/// it carries a BOM, then GBK, which is what Excel on Chinese Windows writes
/// for "CSV (Comma delimited)".
pub fn decode_import_bytes(bytes: &[u8]) -> std::result::Result<String, String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(rest)
            .map(str::to_string)
            .map_err(|_| crate::i18n::pick("文件带 UTF-8 BOM，但内容不是有效的 UTF-8", "File has UTF-8 BOM but invalid UTF-8 content").to_string());
    }
    let utf16 = |b: &[u8], le: bool| -> Option<String> {
        if b.len() % 2 != 0 {
            return None;
        }
        let units: Vec<u16> = b
            .chunks(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16(&units).ok()
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true).ok_or_else(|| crate::i18n::pick("UTF-16 文件内容损坏", "Corrupted UTF-16 file").to_string());
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false).ok_or_else(|| crate::i18n::pick("UTF-16 文件内容损坏", "Corrupted UTF-16 file").to_string());
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_string());
    }
    let (text, had_errors) = encoding_rs::GBK.decode_without_bom_handling(bytes);
    if had_errors {
        return Err(crate::i18n::pick("文件既不是 UTF-8，也不是 GBK 编码，无法读取", "File is neither valid UTF-8 nor GBK").to_string());
    }
    Ok(text.into_owned())
}
