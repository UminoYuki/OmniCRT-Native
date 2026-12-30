//! AI assistant core: local redaction, input limits, endpoint policy, and
//! OpenAI-compatible request/response JSON. No network code lives here so the
//! privacy rules stay unit-testable.

use serde_json::{json, Value};

pub const DEFAULT_MAX_CHARS: usize = 2000;
pub const MAX_CHARS_LIMIT: usize = 8000;
const LONG_BLOB_LEN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiMode {
    Search,
    Parse,
    Ask,
}

impl AiMode {
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => AiMode::Parse,
            2 => AiMode::Ask,
            _ => AiMode::Search,
        }
    }
    pub fn label(self) -> &'static str {
        match (self, crate::i18n::current()) {
            (AiMode::Search, crate::i18n::Lang::Zh) => "搜索命令",
            (AiMode::Parse, crate::i18n::Lang::Zh) => "解析输出",
            (AiMode::Ask, crate::i18n::Lang::Zh) => "自由提问",
            (AiMode::Search, crate::i18n::Lang::En) => "Search Cmds",
            (AiMode::Parse, crate::i18n::Lang::En) => "Parse Output",
            (AiMode::Ask, crate::i18n::Lang::En) => "Free Ask",
        }
    }
}

const PLACEHOLDER_RULE: &str = "文本中形如 <IP_1>、<IP6_1>、<MAC_1>、<SN_1>、<EMAIL_1>、<ID_1>、<SECRET_1> 的占位符代表已在本地脱敏的真实值，回答中需要用到时请原样保留占位符，不要猜测、展开或替换。绝不要求用户提供密码、密钥或未脱敏的原始数据。";

const FORMAT_RULE: &str = "输出会显示在纯文本框里：除命令放在 ``` 代码块外，不要使用 **加粗**、# 标题、表格等 Markdown 标记；分点用“• ”开头，段落之间空一行。";

/// Turn a Markdown-ish answer into tidy plain text for a Win32 EDIT box.
/// Code fences become a 4-space indented block; everything else loses its
/// emphasis/heading markers. Placeholders like `<IP_1>` are left untouched.
pub fn render_plain(md: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    for raw in md.lines() {
        let line = raw.trim_end();
        let t = line.trim_start();
        if t.starts_with("```") {
            in_code = !in_code;
            if in_code {
                if out.last().is_some_and(|l| !l.is_empty()) {
                    out.push(String::new());
                }
            } else {
                out.push(String::new());
            }
            continue;
        }
        if in_code {
            out.push(format!("    {line}"));
            continue;
        }
        if t.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        if t.chars().all(|c| c == '-' || c == '*' || c == '_' || c == ' ') && t.chars().filter(|c| !c.is_whitespace()).count() >= 3 {
            out.push("────────────".into());
            continue;
        }
        let indent = &line[..line.len() - t.len()];
        let level = indent.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>() / 2;
        let pad = "  ".repeat(level);
        let hashes = t.chars().take_while(|c| *c == '#').count();
        let body = if hashes > 0 && t[hashes..].starts_with(' ') {
            format!("【{}】", strip_inline(t[hashes..].trim()).trim_end_matches(['：', ':']))
        } else if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            format!("{pad}• {}", strip_inline(rest))
        } else if t.starts_with('>') {
            format!("{pad}│ {}", strip_inline(t.trim_start_matches('>').trim_start()))
        } else {
            format!("{pad}{}", strip_inline(t))
        };
        out.push(body);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn strip_inline(s: &str) -> String {
    s.replace("**", "").replace("__", "").replace('`', "")
}

/// Common device families offered in the device picker. Index 0 = no constraint.
pub const AI_DEVICES: &[&str] = &[
    "不限（自动判断）",
    "华为 OLT（MA5600T/MA5800）",
    "华为交换机（S 系列 VRP）",
    "华为路由器（AR/NE VRP）",
    "中兴 OLT（C300/C600 ZXAN）",
    "烽火 OLT（AN5516/AN6000）",
    "华为 ONT/光猫（Telnet）",
    "中兴 ONT/光猫（Telnet）",
    "H3C 交换机/路由器（Comware）",
    "锐捷（RGOS）",
    "Cisco IOS/IOS-XE",
    "Linux / BusyBox",
];

pub const AI_DEVICES_EN: &[&str] = &[
    "Any (auto)",
    "Huawei OLT (MA5600T/MA5800)",
    "Huawei Switch (S-Series VRP)",
    "Huawei Router (AR/NE VRP)",
    "ZTE OLT (C300/C600 ZXAN)",
    "FiberHome OLT (AN5516/AN6000)",
    "Huawei ONT/ONU (Telnet)",
    "ZTE ONT/ONU (Telnet)",
    "H3C Switch/Router (Comware)",
    "Ruijie (RGOS)",
    "Cisco IOS/IOS-XE",
    "Linux / BusyBox",
];

pub fn ai_devices() -> &'static [&'static str] {
    if crate::i18n::is_zh() { AI_DEVICES } else { AI_DEVICES_EN }
}

/// Normalise the device text: drop the "any" entry, newlines and excess length.
pub fn clean_device(device: &str) -> String {
    let d: String = device
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if d.is_empty() || d == AI_DEVICES[0] || d == AI_DEVICES_EN[0] {
        return String::new();
    }
    d.chars().take(60).collect()
}

fn device_rule(device: &str) -> String {
    let d = clean_device(device);
    if d.is_empty() {
        return String::new();
    }
    format!("\n目标设备：{d}。只给出该设备/系统版本实际支持的命令语法与视图（如用户视图、系统视图、enable/config 模式），不要混入其他厂商或其他系列的写法；该型号不支持或不确定时直接说明，并给出最接近的替代命令。")
}

pub fn system_prompt(mode: AiMode, device: &str) -> String {
    let device_set = !clean_device(device).is_empty();
    let role = match mode {
        AiMode::Search => "你是资深网络与光接入设备工程师助手（OLT/ONT/交换机/路由器/Linux/BusyBox）。根据用户的中文描述给出可直接使用的命令：命令统一放在 ``` 代码块里，每行一条；代码块后用简短中文说明关键参数、适用厂商与注意事项。",
        AiMode::Parse => "你是资深网络与光接入设备排障工程师。解析用户提供的命令输出或报错：先一句话结论，再列出关键字段含义与异常点，最后把建议的下一步排查命令放在 ``` 代码块里。",
        AiMode::Ask => "你是资深网络与嵌入式设备工程师助手，回答简洁准确，涉及命令时放在 ``` 代码块里。",
    };
    let fallback = if device_set || mode != AiMode::Search {
        ""
    } else {
        "\n未指定设备时分别给出华为/中兴/烽火等常见写法，并标明各自适用的厂商。"
    };
    format!("{role}{}{fallback}\n{FORMAT_RULE}\n{PLACEHOLDER_RULE}", device_rule(device))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    Empty,
    TooLong { chars: usize, max: usize },
    PrivateKey,
    LongBlob,
}

impl Blocked {
    pub fn message(&self) -> String {
        if crate::i18n::is_zh() {
            match self {
                Blocked::Empty => "输入为空".into(),
                Blocked::TooLong { chars, max } => {
                    format!("输入 {chars} 字，超过单次上限 {max} 字，请删减后再发")
                }
                Blocked::PrivateKey => "检测到私钥/证书内容，已拒绝发送".into(),
                Blocked::LongBlob => "检测到超长编码串（疑似密钥、配置导出或固件数据），已拒绝发送".into(),
            }
        } else {
            match self {
                Blocked::Empty => "Input is empty".into(),
                Blocked::TooLong { chars, max } => {
                    format!("Input has {chars} chars, exceeding the {max}-char limit. Shorten it and try again.")
                }
                Blocked::PrivateKey => "Private key or certificate detected; sending blocked.".into(),
                Blocked::LongBlob => "Very long encoded blob detected (possible key, config export, or firmware); sending blocked.".into(),
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    /// (placeholder, original)
    pub map: Vec<(String, String)>,
}

impl Redacted {
    pub fn count(&self) -> usize {
        self.map.len()
    }
}

struct Ctx {
    map: Vec<(String, String)>,
}

impl Ctx {
    fn tag(&mut self, kind: &str, original: &str) -> String {
        if let Some((p, _)) = self.map.iter().find(|(p, o)| o == original && p.starts_with(&format!("<{kind}_"))) {
            return p.clone();
        }
        let n = self
            .map
            .iter()
            .filter(|(p, _)| p.starts_with(&format!("<{kind}_")))
            .count()
            + 1;
        let p = format!("<{kind}_{n}>");
        self.map.push((p.clone(), original.to_string()));
        p
    }
}

pub fn clamp_max_chars(v: usize) -> usize {
    v.clamp(200, MAX_CHARS_LIMIT)
}

/// Hard checks that refuse to send at all.
pub fn check_input(input: &str, max_chars: usize) -> Result<(), Blocked> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Blocked::Empty);
    }
    let chars = trimmed.chars().count();
    if chars > max_chars {
        return Err(Blocked::TooLong { chars, max: max_chars });
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.contains("PRIVATE KEY-----")
        || upper.contains("BEGIN CERTIFICATE")
        || upper.contains("BEGIN OPENSSH")
        || upper.contains("PUTTY-USER-KEY-FILE")
    {
        return Err(Blocked::PrivateKey);
    }
    let mut run = 0usize;
    for c in trimmed.chars() {
        if c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=' {
            run += 1;
            if run >= LONG_BLOB_LEN {
                return Err(Blocked::LongBlob);
            }
        } else {
            run = 0;
        }
    }
    Ok(())
}

/// Validate input then redact it. Never returns unredacted text on success.
pub fn prepare(input: &str, max_chars: usize) -> Result<Redacted, Blocked> {
    prepare_with(input, max_chars, &[])
}

/// Like [`prepare`], plus the user's own redaction words (customer/site names).
pub fn prepare_with(input: &str, max_chars: usize, words: &[String]) -> Result<Redacted, Blocked> {
    check_input(input, max_chars)?;
    Ok(redact_with(input.trim(), words))
}

pub const MAX_REDACT_WORDS: usize = 200;
const MAX_REDACT_WORD_CHARS: usize = 64;

/// Parse the redaction-word editor text: one word per line (commas also
/// split). Returns the kept words and how many were dropped as too short
/// (ASCII < 3 chars, others < 2) — short words would shred normal output.
pub fn parse_redact_words(text: &str) -> (Vec<String>, usize) {
    let mut out: Vec<String> = Vec::new();
    let mut short = 0;
    for raw in text.split(|c| matches!(c, '\n' | '\r' | ',' | '，' | ';' | '；')) {
        let w: String = raw.trim().chars().take(MAX_REDACT_WORD_CHARS).collect();
        if w.is_empty() {
            continue;
        }
        let min = if w.is_ascii() { 3 } else { 2 };
        if w.chars().count() < min {
            short += 1;
            continue;
        }
        let low = w.to_lowercase();
        if out.iter().any(|o| o.to_lowercase() == low) {
            continue;
        }
        out.push(w);
        if out.len() >= MAX_REDACT_WORDS {
            break;
        }
    }
    (out, short)
}

fn lc(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Case-insensitive replace of user words with `<KW_n>`; longest word wins.
fn redact_words(text: &str, words: &[String], ctx: &mut Ctx) -> String {
    let mut ws: Vec<Vec<char>> = words
        .iter()
        .map(|w| w.trim().chars().map(lc).collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
        .collect();
    if ws.is_empty() {
        return text.to_string();
    }
    ws.sort_by(|a, b| b.len().cmp(&a.len()));
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars.iter().map(|c| lc(*c)).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < chars.len() {
        for w in &ws {
            if low[i..].starts_with(w) {
                let orig: String = chars[i..i + w.len()].iter().collect();
                out.push_str(&ctx.tag("KW", &orig));
                i += w.len();
                continue 'outer;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

const SECRET_KEYS: &[&str] = &[
    "password", "passwd", "pwd", "pass", "passphrase", "secret", "token", "apikey", "api_key",
    "api-key", "key", "community", "psk", "wpa-psk", "wpakey", "pre-shared-key", "authkey",
    "auth-key", "enable-password", "telecomadmin", "密码", "口令", "密钥",
];
const ID_KEYS: &[&str] = &[
    "user", "username", "user-name", "login", "account", "pppoe", "local-user", "loid", "sn",
    "serial", "serialnumber", "serial-number", "ploam", "imei", "账号", "用户名",
];
const VALUE_MODIFIERS: &[&str] = &[
    "cipher", "irreversible-cipher", "simple", "plain", "encrypted", "hash", "sha256", "md5",
    "0", "5", "7", "8", "9", "read", "write", "ro", "rw", "is", "=", ":", "：",
];

const CRED_CONTEXT: &[&str] = &[
    "telnet", "ssh", "login", "port", "ftp", "root", "admin", "账号", "密码", "登录", "credential",
];

/// `root/hg2x0` style user/password pairs.
fn user_slash_pass(tok: &str) -> Option<(String, String)> {
    let t = tok.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '"' | '\''));
    let (u, p) = t.split_once('/')?;
    if p.contains('/') || u.is_empty() || u.len() > 32 || p.len() < 4 || p.len() > 64 {
        return None;
    }
    if !u.chars().next()?.is_ascii_alphabetic()
        || !u.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return None;
    }
    let has_alpha = p.chars().any(|c| c.is_ascii_alphabetic());
    let has_other = p.chars().any(|c| c.is_ascii_digit() || (c.is_ascii_punctuation() && c != '.'));
    if !(has_alpha && has_other) || p.contains('.') || p.chars().any(char::is_whitespace) {
        return None;
    }
    Some((u.to_string(), p.to_string()))
}

fn norm_key(tok: &str) -> String {
    tok.trim_matches(|c: char| c == '"' || c == '\'' || c == '{' || c == ',')
        .trim_end_matches(|c| c == '=' || c == ':' || c == '：')
        .trim_matches(|c: char| c == '"' || c == '\'')
        .to_lowercase()
}

fn key_kind(tok: &str) -> Option<&'static str> {
    let k = norm_key(tok);
    if k.is_empty() {
        return None;
    }
    if SECRET_KEYS.iter().any(|s| *s == k) {
        Some("SECRET")
    } else if ID_KEYS.iter().any(|s| *s == k) {
        Some("ID")
    } else {
        None
    }
}

fn is_placeholder(tok: &str) -> bool {
    tok.starts_with('<') && tok.ends_with('>') && tok.contains('_')
}

fn strip_value(tok: &str) -> (&str, &str, &str) {
    // returns (prefix, core, suffix) peeling quotes/commas/braces
    let start = tok
        .char_indices()
        .find(|(_, c)| !matches!(c, '"' | '\'' | '(' | '['))
        .map(|(i, _)| i)
        .unwrap_or(tok.len());
    let end = tok
        .char_indices()
        .rev()
        .find(|(_, c)| !matches!(c, '"' | '\'' | ',' | ';' | '}' | ')' | ']'))
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(start);
    if end <= start {
        return (tok, "", "");
    }
    (&tok[..start], &tok[start..end], &tok[end..])
}

fn redact_line_keywords(line: &str, ctx: &mut Ctx) -> String {
    // Split keeping whitespace so formatting survives.
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_ws = None;
    for c in line.chars() {
        let ws = c.is_whitespace();
        if in_ws == Some(!ws) && !cur.is_empty() {
            parts.push(std::mem::take(&mut cur));
        }
        in_ws = Some(ws);
        cur.push(c);
    }
    if !cur.is_empty() {
        parts.push(cur);
    }

    let low_line = line.to_lowercase();
    let cred_context = CRED_CONTEXT.iter().any(|w| low_line.contains(w));
    let mut pending: Option<&'static str> = None;
    for part in parts.iter_mut() {
        if part.chars().all(char::is_whitespace) {
            continue;
        }
        if cred_context && pending.is_none() {
            if let Some((u, pw)) = user_slash_pass(part) {
                let a = ctx.tag("ID", &u);
                let b = ctx.tag("SECRET", &pw);
                *part = format!("{a}/{b}");
                continue;
            }
        }
        // key=value / key:value inside one token
        if let Some(pos) = part.find(['=', ':', '：']) {
            let (k, rest) = part.split_at(pos);
            let sep_len = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            let v = &rest[sep_len..];
            if let Some(kind) = key_kind(k) {
                if v.trim_matches(|c: char| c == '"' || c == '\'' || c == ',').is_empty() {
                    pending = Some(kind);
                    continue;
                }
                let (pre, core, suf) = strip_value(v);
                if !core.is_empty() && !is_placeholder(core) {
                    let p = ctx.tag(kind, core);
                    *part = format!("{k}{}{pre}{p}{suf}", &rest[..sep_len]);
                }
                pending = None;
                continue;
            }
        }
        if let Some(kind) = pending {
            let low = part.to_lowercase();
            if VALUE_MODIFIERS.iter().any(|m| *m == low) {
                continue;
            }
            let (pre, core, suf) = strip_value(part);
            if !core.is_empty() && !is_placeholder(core) {
                let p = ctx.tag(kind, core);
                *part = format!("{pre}{p}{suf}");
            }
            pending = None;
            continue;
        }
        if let Some(kind) = key_kind(part) {
            pending = Some(kind);
        }
    }
    parts.concat()
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn ipv4_at(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && (is_word_char(chars[i - 1]) || chars[i - 1] == '.') {
        return None;
    }
    let mut j = i;
    for octet in 0..4 {
        let start = j;
        while j < chars.len() && chars[j].is_ascii_digit() && j - start < 3 {
            j += 1;
        }
        if j == start {
            return None;
        }
        let v: u32 = chars[start..j].iter().collect::<String>().parse().ok()?;
        if v > 255 {
            return None;
        }
        if octet < 3 {
            if j >= chars.len() || chars[j] != '.' {
                return None;
            }
            j += 1;
        }
    }
    if j < chars.len() && (is_word_char(chars[j]) || (chars[j] == '.' && chars.get(j + 1).is_some_and(|c| c.is_ascii_digit()))) {
        return None;
    }
    Some(j)
}

fn hex_run(chars: &[char], i: usize, n: usize) -> bool {
    i + n <= chars.len() && chars[i..i + n].iter().all(|c| c.is_ascii_hexdigit())
}

fn mac_at(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && (chars[i - 1].is_ascii_alphanumeric() || matches!(chars[i - 1], ':' | '-' | '.')) {
        return None;
    }
    let end_ok = |j: usize| j >= chars.len() || !(chars[j].is_ascii_alphanumeric() || matches!(chars[j], ':' | '-'));
    // aa:bb:cc:dd:ee:ff or aa-bb-...
    if hex_run(chars, i, 2) {
        if let Some(&sep) = chars.get(i + 2) {
            if sep == ':' || sep == '-' {
                let mut j = i;
                let mut ok = true;
                for g in 0..6 {
                    if !hex_run(chars, j, 2) {
                        ok = false;
                        break;
                    }
                    j += 2;
                    if g < 5 {
                        if chars.get(j) != Some(&sep) {
                            ok = false;
                            break;
                        }
                        j += 1;
                    }
                }
                if ok && end_ok(j) {
                    return Some(j);
                }
            }
        }
    }
    // aabb.ccdd.eeff or aabb-ccdd-eeff
    if hex_run(chars, i, 4) {
        if let Some(&sep) = chars.get(i + 4) {
            if sep == '.' || sep == '-' {
                let mut j = i;
                let mut ok = true;
                let mut has_alpha_or_digit_mix = false;
                for g in 0..3 {
                    if !hex_run(chars, j, 4) {
                        ok = false;
                        break;
                    }
                    if chars[j..j + 4].iter().any(|c| c.is_ascii_alphabetic()) {
                        has_alpha_or_digit_mix = true;
                    }
                    j += 4;
                    if g < 2 {
                        if chars.get(j) != Some(&sep) {
                            ok = false;
                            break;
                        }
                        j += 1;
                    }
                }
                let _ = has_alpha_or_digit_mix;
                if ok && end_ok(j) && !(j < chars.len() && chars[j] == '.') {
                    return Some(j);
                }
            }
        }
    }
    None
}

fn ipv6_at(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == ':') {
        if !(chars[i] == ':' && i > 0 && !chars[i - 1].is_ascii_alphanumeric() && chars[i - 1] != ':') {
            return None;
        }
    }
    if !(chars[i].is_ascii_hexdigit() || chars[i] == ':') {
        return None;
    }
    let mut j = i;
    while j < chars.len() && (chars[j].is_ascii_hexdigit() || chars[j] == ':') {
        j += 1;
    }
    // allow embedded IPv4 tail like ::ffff:1.2.3.4
    let tok: String = chars[i..j].iter().collect();
    let colons = tok.matches(':').count();
    let double = tok.contains("::");
    if !(double && colons >= 2 || colons >= 5) {
        return None;
    }
    if tok.len() < 3 || tok.split(':').any(|g| g.len() > 4) {
        return None;
    }
    if !tok.chars().any(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '.') {
        return None;
    }
    Some(j)
}

fn sn_at(chars: &[char], i: usize) -> Option<usize> {
    // GPON SN style: 4 uppercase letters + 8 hex (HWTC1234ABCD, FHTT0011AABB, ZTEGC0FFEE01)
    if i > 0 && chars[i - 1].is_ascii_alphanumeric() {
        return None;
    }
    if i + 12 > chars.len() {
        return None;
    }
    if !chars[i..i + 4].iter().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    if !hex_run(chars, i + 4, 8) {
        return None;
    }
    if !chars[i + 4..i + 12].iter().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let j = i + 12;
    if j < chars.len() && chars[j].is_ascii_alphanumeric() {
        return None;
    }
    Some(j)
}

fn email_at(chars: &[char], i: usize) -> Option<usize> {
    let local = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+');
    if !local(chars[i]) || (i > 0 && local(chars[i - 1])) {
        return None;
    }
    let mut j = i;
    while j < chars.len() && local(chars[j]) {
        j += 1;
    }
    if j == i || chars.get(j) != Some(&'@') {
        return None;
    }
    j += 1;
    let dom_start = j;
    while j < chars.len() && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '.' | '-')) {
        j += 1;
    }
    let dom: String = chars[dom_start..j].iter().collect();
    let dom = dom.trim_end_matches('.');
    if !dom.contains('.') {
        return None;
    }
    Some(dom_start + dom.chars().count())
}

fn long_hex_at(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && chars[i - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = i;
    while j < chars.len() && chars[j].is_ascii_hexdigit() {
        j += 1;
    }
    if j - i >= 24 && (j >= chars.len() || !chars[j].is_ascii_alphanumeric()) {
        Some(j)
    } else {
        None
    }
}

fn redact_patterns(text: &str, ctx: &mut Ctx) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        // skip existing placeholders
        if chars[i] == '<' {
            if let Some(rel) = chars[i..].iter().take(24).position(|c| *c == '>') {
                let tok: String = chars[i..=i + rel].iter().collect();
                if is_placeholder(&tok) {
                    out.push_str(&tok);
                    i += rel + 1;
                    continue;
                }
            }
        }
        let hit = if let Some(j) = mac_at(&chars, i) {
            Some(("MAC", j))
        } else if let Some(j) = ipv4_at(&chars, i) {
            let s: String = chars[i..j].iter().collect();
            if s == "0.0.0.0" || s.starts_with("255.") || s.starts_with("127.") {
                None
            } else {
                Some(("IP", j))
            }
        } else if let Some(j) = email_at(&chars, i) {
            Some(("EMAIL", j))
        } else if let Some(j) = sn_at(&chars, i) {
            Some(("SN", j))
        } else if let Some(j) = long_hex_at(&chars, i) {
            Some(("SECRET", j))
        } else if let Some(j) = ipv6_at(&chars, i) {
            let s: String = chars[i..j].iter().collect();
            if s == "::" || s == "::1" {
                None
            } else {
                Some(("IP6", j))
            }
        } else {
            None
        };
        match hit {
            Some((kind, j)) => {
                let s: String = chars[i..j].iter().collect();
                out.push_str(&ctx.tag(kind, &s));
                i = j;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

pub fn redact(input: &str) -> Redacted {
    redact_with(input, &[])
}

pub fn redact_with(input: &str, words: &[String]) -> Redacted {
    let mut ctx = Ctx { map: Vec::new() };
    let input = redact_words(input, words, &mut ctx);
    let mut lines = Vec::new();
    for line in input.split('\n') {
        lines.push(redact_line_keywords(line, &mut ctx));
    }
    let joined = lines.join("\n");
    let text = redact_patterns(&joined, &mut ctx);
    Redacted { text, map: ctx.map }
}

pub fn restore(text: &str, map: &[(String, String)]) -> String {
    let mut out = text.to_string();
    for (p, o) in map {
        out = out.replace(p, o);
    }
    out
}

/// Pull commands out of ``` fences; falls back to the whole answer.
pub fn extract_commands(answer: &str) -> String {
    let mut blocks = Vec::new();
    let mut inside = false;
    let mut cur = Vec::new();
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            if inside {
                blocks.push(cur.join("\n"));
                cur.clear();
            }
            inside = !inside;
            continue;
        }
        if inside {
            cur.push(line);
        }
    }
    if blocks.is_empty() {
        answer.trim().to_string()
    } else {
        blocks.join("\n").trim().to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Endpoint {
    pub fn is_local(&self) -> bool {
        is_local_host(&self.host)
    }
}

fn is_local_host(h: &str) -> bool {
    let h = h.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
    h == "localhost" || h == "::1" || h.starts_with("127.")
}

/// Parse an OpenAI-compatible base URL (e.g. `https://api.deepseek.com/v1`).
/// Plain `http://` is only allowed for local models (Ollama / LM Studio).
/// Built-in provider presets. All speak the OpenAI chat-completions format.
#[derive(Debug, Clone, Copy)]
pub struct AiPreset {
    pub label: &'static str,
    pub label_en: &'static str,
    pub base: &'static str,
    pub model: &'static str,
    pub key_url: &'static str,
    pub note: &'static str,
    pub note_en: &'static str,
}

impl AiPreset {
    pub fn display_label(&self) -> &'static str {
        if crate::i18n::is_zh() { self.label } else { self.label_en }
    }
    pub fn display_note(&self) -> &'static str {
        if crate::i18n::is_zh() { self.note } else { self.note_en }
    }
}

pub const AI_PRESETS: &[AiPreset] = &[
    AiPreset {
        label: "智谱 GLM（免费）",
        label_en: "Zhipu GLM (Free)",
        base: "https://open.bigmodel.cn/api/paas/v4",
        model: "glm-4.7-flash",
        key_url: "https://open.bigmodel.cn/usercenter/apikeys",
        note: "GLM-4.7-Flash 免费，中文和网络设备命令表现好",
        note_en: "GLM-4.7-Flash is free; strong on Chinese and network commands",
    },
    AiPreset {
        label: "Groq（免费额度）",
        label_en: "Groq (Free tier)",
        base: "https://api.groq.com/openai/v1",
        model: "openai/gpt-oss-120b",
        key_url: "https://console.groq.com/keys",
        note: "免费档约每模型 10 次/分、100 次/天，速度很快",
        note_en: "Free tier ~10 req/min, 100 req/day per model; very fast",
    },
    AiPreset {
        label: "Google Gemini（免费额度）",
        label_en: "Google Gemini (Free tier)",
        base: "https://generativelanguage.googleapis.com/v1beta/openai/",
        model: "gemini-3.5-flash-lite",
        key_url: "https://aistudio.google.com/apikey",
        note: "免费档数据可能被用于训练，别贴敏感配置",
        note_en: "Free tier may be used for training; avoid sensitive configs",
    },
    AiPreset {
        label: "OpenRouter（:free 模型）",
        label_en: "OpenRouter (:free models)",
        base: "https://openrouter.ai/api/v1",
        model: "openrouter/free",
        key_url: "https://openrouter.ai/keys",
        note: "openrouter/free 自动挑免费模型；未充值每天约 50 次",
        note_en: "openrouter/free picks free models automatically; ~50 req/day",
    },
    AiPreset {
        label: "硅基流动（免费小模型）",
        label_en: "SiliconFlow (Free small models)",
        base: "https://api.siliconflow.cn/v1",
        model: "Qwen/Qwen3-8B",
        key_url: "https://cloud.siliconflow.cn/account/ak",
        note: "免费模型需实名；带 Pro/ 前缀的模型收费",
        note_en: "Free models require verification; Pro/ models are paid",
    },
    AiPreset {
        label: "Ollama 本机（离线）",
        label_en: "Ollama Local (Offline)",
        base: "http://127.0.0.1:11434/v1",
        model: "qwen2.5:7b",
        key_url: "https://ollama.com/download",
        note: "数据不出本机，Key 留空；先 ollama pull qwen2.5:7b",
        note_en: "Data stays local, leave Key empty; run ollama pull qwen2.5:7b",
    },
    AiPreset {
        label: "DeepSeek（付费）",
        label_en: "DeepSeek (Paid)",
        base: "https://api.deepseek.com/v1",
        model: "deepseek-chat",
        key_url: "https://platform.deepseek.com/api_keys",
        note: "按量付费，价格便宜",
        note_en: "Pay-as-you-go, low cost",
    },
];

/// Where data sent to `base` ends up, in one line for the UI.
pub fn data_destination(base: &str) -> String {
    let zh = crate::i18n::is_zh();
    let Ok(e) = parse_endpoint(base) else {
        return if zh { "未配置接口" } else { "Endpoint not configured" }.into();
    };
    if e.is_local() {
        return if zh {
            "本机模型，数据不出这台电脑"
        } else {
            "Local model; data never leaves this PC"
        }
        .into();
    }
    let h = e.host.to_ascii_lowercase();
    let known: &[(&str, &str, &str)] = &[
        ("bigmodel.cn", "智谱 AI（国内云服务）", "Zhipu AI (China cloud)"),
        ("groq.com", "Groq（境外云服务）", "Groq (cloud service)"),
        (
            "googleapis.com",
            "Google Gemini（境外云服务；免费档数据可能被用于训练模型）",
            "Google Gemini (cloud; free tier data may be used for training)",
        ),
        (
            "openrouter.ai",
            "OpenRouter（境外云服务，会转发给实际模型的提供方）",
            "OpenRouter (cloud; forwards requests to model providers)",
        ),
        ("siliconflow.cn", "硅基流动（国内云服务）", "SiliconFlow (China cloud)"),
        ("deepseek.com", "DeepSeek（国内云服务）", "DeepSeek (China cloud)"),
    ];
    for (suffix, label_zh, label_en) in known {
        if h == *suffix || h.ends_with(&format!(".{suffix}")) {
            return if zh { *label_zh } else { *label_en }.to_string();
        }
    }
    if zh {
        format!("自定义接口 {}，数据政策请自行确认", e.host)
    } else {
        format!("Custom endpoint {}; verify its data policy yourself", e.host)
    }
}

/// Body of the in-app「安全说明」dialog.
pub fn security_notice(base: &str, word_count: usize, max_chars: usize) -> String {
    let dest = data_destination(base);
    if crate::i18n::is_zh() {
        format!(
            "【会发出去什么】
• 只发送 AI 输入框里的文字，不读取终端历史、会话日志、会话配置和密码。
• 从终端右键解析时，只发送你划选的那一段。
• 每次发送前都会弹出预览，预览里就是实际发出的全部内容。

【发送前在本机脱敏】
• 自动替换：IPv4/IPv6、MAC、GPON SN、邮箱、长十六进制串，以及 password、user、community、psk 等字段后面的值。
• 自定义脱敏词：当前 {word_count} 个（「设置」→「脱敏词」里维护客户名、站点名等）。
• 替换成 <IP_1>、<KW_1> 这样的占位符，回答回来后在本机还原，服务商只看到占位符。

【直接拦截，不会发送】
• 私钥、证书、PuTTY 密钥文件；超长编码串（疑似密钥、配置导出或固件）；超过 {max_chars} 字的内容。

【传输与存储】
• 远程接口强制 https，明文 http 只允许连本机模型（如 Ollama）。
• API Key 用 Windows DPAPI 加密保存，只有本机当前账户能解密；按服务商分开保存，不会发给别家。
• 每次请求记入本地 ai-audit.log，只记录脱敏后的内容，超过 1 MB 自动轮转。
• AI 回答只能复制、填入命令框或存为笔记，绝不会自动下发到设备。

【局限，请注意】
• 脱敏按规则匹配，认不出没加进脱敏词的客户名、站点名、description 描述、VLAN 命名等业务信息。
• 脱敏后的内容仍会到达服务商，各家对数据的保存和使用政策不同。
• 真正敏感的现网配置，请切换到「Ollama 本机」，数据不出这台电脑。

【当前数据去向】
{dest}"
        )
    } else {
        format!(
            "[What Gets Sent]
• Only the text in the AI input box is sent. Terminal history, session logs, session configs, and passwords are never read.
• When parsing from the terminal context menu, only your highlighted selection is sent.
• A preview dialog is shown before every request with the exact payload to be sent.

[Local Redaction Before Sending]
• Automatically replaces IPv4/IPv6, MAC, GPON SN, emails, long hex strings, and values after password, user, community, psk, etc.
• Custom redaction words: {word_count} configured (manage customer/site names in Settings -> Redaction Words).
• Replaced with placeholders like <IP_1>, <KW_1> and restored locally when the reply arrives; the provider only sees placeholders.

[Blocked Automatically]
• Private keys, certificates, PuTTY key files; very long encoded blobs (possible keys, config exports, or firmware); inputs over {max_chars} chars.

[Transport & Storage]
• Remote endpoints require https://; plain http:// is only allowed for local models (e.g. Ollama).
• API keys are encrypted with Windows DPAPI per provider (only decryptable by the current Windows user on this PC).
• Every request is logged to local ai-audit.log with redacted text only, rotating at 1 MB.
• AI replies can only be copied, inserted into the Command Bar, or saved as a note; they are never auto-sent to devices.

[Limitations]
• Rule-based redaction cannot detect unlisted customer/site names, interface descriptions, or VLAN names.
• Redacted text still reaches the provider under its own retention policy.
• For truly sensitive production configs, switch to Ollama Local so data stays on this PC.

[Current Data Destination]
{dest}"
        )
    }
}

/// Index into [`AI_PRESETS`] whose host and port match `base`, if any.
pub fn preset_for_base(base: &str) -> Option<usize> {
    let e = parse_endpoint(base).ok()?;
    AI_PRESETS.iter().position(|p| {
        parse_endpoint(p.base)
            .map(|pe| pe.host.eq_ignore_ascii_case(&e.host) && pe.port == e.port)
            .unwrap_or(false)
    })
}

/// Config key under which a provider's encrypted API key is stored.
pub fn key_slot(base: &str) -> Option<String> {
    let e = parse_endpoint(base).ok()?;
    Some(format!("{}:{}", e.host.to_ascii_lowercase(), e.port))
}

pub fn parse_endpoint(base: &str) -> Result<Endpoint, String> {
    let base = base.trim();
    let (https, rest) = if let Some(r) = base.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = base.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(crate::i18n::pick(
            "接口地址需以 https:// 开头（本机模型可用 http://127.0.0.1）",
            "Endpoint URL must start with https:// (http://127.0.0.1 allowed for local models)",
        ).into());
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if hostport.is_empty() || hostport.contains('@') {
        return Err(crate::i18n::pick("接口地址格式不正确", "Invalid endpoint URL").into());
    }
    let (host, port) = if let Some(stripped) = hostport.strip_prefix('[') {
        let end = stripped.find(']').ok_or(crate::i18n::pick("IPv6 地址格式不正确", "Invalid IPv6 address"))?;
        let h = &stripped[..end];
        let p = stripped[end + 1..].strip_prefix(':');
        (h.to_string(), p.map(|s| s.parse::<u16>()).transpose().map_err(|_| crate::i18n::pick("端口无效", "Invalid port"))?)
    } else if let Some((h, p)) = hostport.rsplit_once(':') {
        (h.to_string(), Some(p.parse::<u16>().map_err(|_| crate::i18n::pick("端口无效", "Invalid port"))?))
    } else {
        (hostport.to_string(), None)
    };
    if !https && !is_local_host(&host) {
        return Err(crate::i18n::pick(
            "为防止明文泄露，远程接口必须使用 https://；http:// 仅允许本机模型",
            "Remote endpoints must use https://; http:// is only allowed for local models",
        ).into());
    }
    let mut path = path.trim_end_matches('/').to_string();
    if !path.ends_with("/chat/completions") {
        path.push_str("/chat/completions");
    }
    Ok(Endpoint {
        https,
        port: port.unwrap_or(if https { 443 } else { 80 }),
        host,
        path,
    })
}

pub fn build_request_body(model: &str, mode: AiMode, device: &str, redacted_user: &str) -> String {
    json!({
        "model": model,
        "stream": false,
        "temperature": 0.2,
        "messages": [
            {"role": "system", "content": system_prompt(mode, device)},
            {"role": "user", "content": redacted_user},
        ]
    })
    .to_string()
}

/// Minimal request used by the connection test: no user data at all.
pub fn build_test_body(model: &str) -> String {
    json!({
        "model": model,
        "stream": false,
        "max_tokens": 8,
        "messages": [{"role": "user", "content": "ping"}]
    })
    .to_string()
}

/// Show only enough of a key to recognise it: `sk-…a1b2`.
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() < 8 {
        return "…".repeat(1) + &"*".repeat(chars.len().min(4));
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    let head: String = chars.iter().take_while(|c| **c != '-' && **c != '_').take(4).collect();
    let sep = chars.get(head.chars().count()).copied().filter(|c| *c == '-' || *c == '_');
    match sep {
        Some(s) if !head.is_empty() => format!("{head}{s}…{tail}"),
        _ => format!("…{tail}"),
    }
}

pub fn parse_response(status: u32, body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| {
        let snippet: String = body.chars().take(160).collect();
        if crate::i18n::is_zh() {
            format!("HTTP {status}：返回内容无法解析 {snippet}")
        } else {
            format!("HTTP {status}: unparseable response {snippet}")
        }
    })?;
    if let Some(msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
        return Err(format!("HTTP {status}：{msg}"));
    }
    if let Some(msg) = v.get("error").and_then(|m| m.as_str()) {
        return Err(format!("HTTP {status}：{msg}"));
    }
    if let Some(c) = v.pointer("/choices/0/message/content").and_then(|m| m.as_str()) {
        return Ok(c.trim().to_string());
    }
    if let Some(c) = v.pointer("/message/content").and_then(|m| m.as_str()) {
        return Ok(c.trim().to_string());
    }
    if crate::i18n::is_zh() {
        Err(format!("HTTP {status}：返回中没有回答内容"))
    } else {
        Err(format!("HTTP {status}: response contained no answer"))
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_ipv4_but_keeps_masks_and_loopback() {
        let r = redact("ping 192.168.1.1 mask 255.255.255.0 via 10.0.0.254, lo 127.0.0.1");
        assert_eq!(r.text, "ping <IP_1> mask 255.255.255.0 via <IP_2>, lo 127.0.0.1");
        assert_eq!(restore(&r.text, &r.map), "ping 192.168.1.1 mask 255.255.255.0 via 10.0.0.254, lo 127.0.0.1");
    }

    #[test]
    fn same_value_reuses_placeholder() {
        let r = redact("telnet 192.168.1.1 23\nping 192.168.1.1");
        assert_eq!(r.text, "telnet <IP_1> 23\nping <IP_1>");
        assert_eq!(r.count(), 1);
    }

    #[test]
    fn ip_with_port_and_prefix() {
        let r = redact("connect 192.168.15.1:23 route 172.16.0.0/16");
        assert_eq!(r.text, "connect <IP_1>:23 route <IP_2>/16");
    }

    #[test]
    fn version_numbers_are_not_ips() {
        let r = redact("firmware V1.2.3.4.5 and 1.2.3");
        assert_eq!(r.text, "firmware V1.2.3.4.5 and 1.2.3");
    }

    #[test]
    fn redacts_macs_in_three_formats() {
        let r = redact("a 00:1A:2b:3c:4D:5e b 00-11-22-33-44-55 c 001a.2b3c.4d5e d 4c1f-cc12-ab34");
        assert_eq!(r.text, "a <MAC_1> b <MAC_2> c <MAC_3> d <MAC_4>");
    }

    #[test]
    fn times_are_not_macs_or_ipv6() {
        let r = redact("uptime 12:30:45 at 2026-12-28 21:50:00");
        assert_eq!(r.text, "uptime 12:30:45 at 2026-12-28 21:50:00");
    }

    #[test]
    fn redacts_ipv6() {
        let r = redact("addr 2408:8207:abcd::1 and fe80::1ff:fe23:4567:890a/64 lo ::1");
        assert_eq!(r.text, "addr <IP6_1> and <IP6_2>/64 lo ::1");
    }

    #[test]
    fn redacts_gpon_sn() {
        let r = redact("ont add 0 1 sn-auth HWTC1A2B3C4D omci");
        assert!(r.text.contains("<SN_1>") || r.text.contains("<ID_1>"), "{}", r.text);
        assert!(!r.text.contains("HWTC1A2B3C4D"));
        let r2 = redact("found FHTT0011AABB online");
        assert_eq!(r2.text, "found <SN_1> online");
    }

    #[test]
    fn redacts_password_keyword_values() {
        let r = redact("local-user admin password irreversible-cipher Admin@123\nsnmp-agent community read Public123");
        assert!(!r.text.contains("Admin@123"), "{}", r.text);
        assert!(!r.text.contains("Public123"), "{}", r.text);
        assert!(!r.text.contains("admin password"), "{}", r.text);
        assert!(r.text.contains("irreversible-cipher <SECRET_1>"), "{}", r.text);
    }

    #[test]
    fn redacts_key_value_and_json_forms() {
        let r = redact("pwd=abc123 user:root \"password\": \"s3cr3t\", token=xyz");
        assert!(!r.text.contains("abc123"));
        assert!(!r.text.contains("root"));
        assert!(!r.text.contains("s3cr3t"));
        assert!(!r.text.contains("xyz"));
        let back = restore(&r.text, &r.map);
        assert_eq!(back, "pwd=abc123 user:root \"password\": \"s3cr3t\", token=xyz");
    }

    #[test]
    fn user_slash_pass_in_cred_context() {
        let r = redact("port 26 root/hg2x0 and interface gpon 0/1 file var/tr.log");
        assert_eq!(r.text, "port 26 <ID_1>/<SECRET_1> and interface gpon 0/1 file var/tr.log");
        let r2 = redact("cd 2ONU/var2 now");
        assert_eq!(r2.text, "cd 2ONU/var2 now");
    }

    #[test]
    fn fault_diagnosis_lines() {
        let r = redact("Telnet Level1 username: admin1\nTelnet Level1 password: Pa55w0rd!\n26 port username: root");
        assert!(!r.text.contains("admin1") && !r.text.contains("Pa55w0rd!") && !r.text.contains(": root"), "{}", r.text);
    }

    #[test]
    fn cisco_password_7() {
        let r = redact("enable password 7 0822455D0A16");
        assert!(r.text.contains("password 7 <SECRET_1>"), "{}", r.text);
    }

    #[test]
    fn chinese_keywords() {
        let r = redact("密码：Abc12345 账号: test01");
        assert!(!r.text.contains("Abc12345"), "{}", r.text);
        assert!(!r.text.contains("test01"), "{}", r.text);
    }

    #[test]
    fn redacts_email_and_long_hex() {
        let r = redact("mail ops@example.com hash 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b");
        assert_eq!(r.text, "mail <EMAIL_1> hash <SECRET_1>");
    }

    #[test]
    fn plain_commands_unchanged() {
        let s = "display ont info 0 1 all\ncfg_cmd set InternetGatewayDevice.DeviceInfo.X_FH_MODULE_LOG.Enable 1\ncd /var; tar cvf var.tar.gz .";
        assert_eq!(redact(s).text, s);
    }

    #[test]
    fn blocks_private_keys_and_blobs() {
        assert_eq!(check_input("-----BEGIN RSA PRIVATE KEY-----\nabc", 2000), Err(Blocked::PrivateKey));
        let blob = "A".repeat(250);
        assert_eq!(check_input(&blob, 2000), Err(Blocked::LongBlob));
        assert_eq!(check_input("   ", 2000), Err(Blocked::Empty));
        let long = "x ".repeat(1500);
        assert!(matches!(check_input(&long, 2000), Err(Blocked::TooLong { .. })));
        assert!(check_input("display version", 2000).is_ok());
    }

    #[test]
    fn markdown_rendered_as_plain_text() {
        let md = "**结论：** 正常\n\n### 关键字段\n- `User>`：用户视图\n  - 子项 **粗**\n\n```\ndisplay version\n```\n---\n保留 <IP_1>";
        let p = render_plain(md);
        assert!(!p.contains("**") && !p.contains('`') && !p.contains("###"));
        assert!(p.contains("结论： 正常"));
        assert!(p.contains("【关键字段】"));
        assert!(p.contains("• User>：用户视图"));
        assert!(p.contains("  • 子项 粗"));
        assert!(p.contains("    display version"));
        assert!(p.contains("<IP_1>"));
        assert!(p.contains("────"));
        assert!(!p.contains("\n\n\n"));
    }

    #[test]
    fn key_masking_hides_middle() {
        assert_eq!(mask_key("sk-1234567890abcdefa1b2"), "sk-…a1b2");
        assert_eq!(mask_key("gsk_ABCDEFGHIJKLMNOP9z9z"), "gsk_…9z9z");
        assert_eq!(mask_key("abcdef0123456789wxyz"), "…wxyz");
        assert_eq!(mask_key("short"), "…****");
        let m = mask_key("sk-verysecretmiddlepartXYZW");
        assert!(!m.contains("secret"));
        let b: serde_json::Value = serde_json::from_str(&build_test_body("m")).unwrap();
        assert_eq!(b["messages"][0]["content"], "ping");
    }

    #[test]
    fn presets_are_valid_and_matchable() {
        for (i, p) in AI_PRESETS.iter().enumerate() {
            let e = parse_endpoint(p.base).unwrap();
            assert!(e.path.ends_with("/chat/completions"), "{}", p.label);
            assert_eq!(preset_for_base(p.base), Some(i));
            assert!(p.key_url.starts_with("https://"));
        }
        assert_eq!(
            parse_endpoint(AI_PRESETS[2].base).unwrap().path,
            "/v1beta/openai/chat/completions"
        );
        assert_eq!(preset_for_base("https://example.com/v1"), None);
        assert_eq!(key_slot("https://API.groq.com/openai/v1").as_deref(), Some("api.groq.com:443"));
        assert_ne!(key_slot(AI_PRESETS[0].base), key_slot(AI_PRESETS[1].base));
    }

    #[test]
    fn endpoint_policy() {
        let e = parse_endpoint("https://api.deepseek.com/v1").unwrap();
        assert_eq!((e.https, e.host.as_str(), e.port, e.path.as_str()), (true, "api.deepseek.com", 443, "/v1/chat/completions"));
        let e = parse_endpoint("http://127.0.0.1:11434/v1/").unwrap();
        assert_eq!((e.https, e.port, e.path.as_str()), (false, 11434, "/v1/chat/completions"));
        assert!(e.is_local());
        let e = parse_endpoint("https://x.com/v1/chat/completions").unwrap();
        assert_eq!(e.path, "/v1/chat/completions");
        assert!(parse_endpoint("http://api.openai.com/v1").is_err());
        assert!(parse_endpoint("ftp://a").is_err());
        assert!(parse_endpoint("https://user@evil.com/v1").is_err());
    }

    #[test]
    fn response_parsing() {
        let ok = r#"{"choices":[{"message":{"role":"assistant","content":" hi "}}]}"#;
        assert_eq!(parse_response(200, ok).unwrap(), "hi");
        let err = r#"{"error":{"message":"bad key"}}"#;
        assert!(parse_response(401, err).unwrap_err().contains("bad key"));
        assert!(parse_response(502, "<html>").is_err());
    }

    #[test]
    fn request_body_has_system_rule() {
        let b = build_request_body("m", AiMode::Search, "", "<IP_1>");
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["model"], "m");
        assert!(v["messages"][0]["content"].as_str().unwrap().contains("占位符"));
        assert_eq!(v["messages"][1]["content"], "<IP_1>");
    }

    #[test]
    fn device_constrains_prompt() {
        let any = system_prompt(AiMode::Search, AI_DEVICES[0]);
        assert!(any.contains("华为/中兴/烽火") && !any.contains("目标设备"));
        let s = system_prompt(AiMode::Search, "华为 S7700\nV200R010");
        assert!(s.contains("目标设备：华为 S7700 V200R010"));
        assert!(!s.contains("华为/中兴/烽火"));
        assert_eq!(clean_device("   "), "");
        assert_eq!(clean_device(&"x".repeat(100)).chars().count(), 60);
        let b: Value = serde_json::from_str(&build_request_body("m", AiMode::Parse, "Cisco IOS/IOS-XE", "hi")).unwrap();
        assert!(b["messages"][0]["content"].as_str().unwrap().contains("Cisco IOS"));
    }

    #[test]
    fn extracts_fenced_commands() {
        let a = "说明\n```bash\ndisplay ont optical-info 0 1\n```\n再看\n```\nquit\n```";
        assert_eq!(extract_commands(a), "display ont optical-info 0 1\nquit");
        assert_eq!(extract_commands("just text"), "just text");
    }

    #[test]
    fn hex_round_trip() {
        let b = vec![0u8, 1, 0xab, 0xff];
        assert_eq!(from_hex(&to_hex(&b)).unwrap(), b);
        assert!(from_hex("abc").is_none());
    }

    #[test]
    fn custom_words_redact_case_insensitive_and_restore() {
        let words = vec!["Acmec".to_string(), "华南一号站".to_string()];
        let r = redact_with("ACMEC-OLT-01 at 华南一号站, peer acmec", &words);
        assert!(!r.text.to_lowercase().contains("acmec"));
        assert!(!r.text.contains("华南一号站"));
        assert!(r.text.contains("<KW_"));
        let back = restore(&r.text, &r.map);
        assert_eq!(back, "ACMEC-OLT-01 at 华南一号站, peer acmec");
    }

    #[test]
    fn longest_word_wins() {
        let words = vec!["Zeta".to_string(), "Zeta Norte".to_string()];
        let r = redact_with("site Zeta Norte", &words);
        assert_eq!(r.map.len(), 1);
        assert_eq!(r.map[0].1, "Zeta Norte");
    }

    #[test]
    fn parse_words_drops_short_and_dupes() {
        let (w, short) = parse_redact_words("Acmec\r\nab\n移\n华南站\nacmec, Globexco；  \n");
        assert_eq!(w, vec!["Acmec", "华南站", "Globexco"]);
        assert_eq!(short, 2);
    }

    #[test]
    fn destination_labels() {
        assert!(data_destination("http://127.0.0.1:11434/v1").contains("不出"));
        assert!(data_destination("https://api.deepseek.com/v1").contains("DeepSeek"));
        assert!(data_destination("https://llm.example.com/v1").contains("自定义"));
    }
}
