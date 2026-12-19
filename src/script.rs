//! Lightweight line-based automation DSL:
//!
//! ```text
//! send show version\r
//! waitFor > 10
//! waitFor --any ">", "#" timeout=15
//! readUntil Password: 8
//! sleep 0.5
//! log inspection complete
//! ```

use crate::unescape::unescape;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Send(Vec<u8>),
    WaitFor {
        patterns: Vec<String>,
        timeout: Duration,
    },
    ReadUntil {
        pattern: String,
        timeout: Duration,
    },
    Sleep(Duration),
    Log(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    Parse(String),
    Timeout(String),
    Cancelled,
    Io(String),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(s) | Self::Timeout(s) | Self::Io(s) => write!(f, "{s}"),
            Self::Cancelled => write!(f, "script cancelled"),
        }
    }
}

pub trait ScriptHost {
    fn send(&mut self, data: &[u8]) -> Result<(), String>;
    /// Accumulated decoded session output.
    fn output(&self) -> String;
    /// Absolute byte offset and retained session text, sampled together.
    fn output_window(&self) -> (u64, String) {
        (0, self.output())
    }
    fn cancelled(&self) -> bool;
    fn log(&mut self, msg: &str);
    fn sleep(&mut self, dur: Duration) {
        thread::sleep(dur);
    }
}

pub fn parse_script(source: &str) -> Result<Vec<Command>, ScriptError> {
    let mut cmds = Vec::new();
    for (lineno, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (head, rest) = split_head(line);
        let cmd = match head.to_ascii_lowercase().as_str() {
            "send" | "crt.send" => Command::Send(unescape(&unquote(rest))),
            "waitfor" | "wait_for" | "crt.wait_for" | "crt.waitfor" => {
                parse_wait(rest, lineno + 1)?
            }
            "readuntil" | "read_until" | "crt.read_until" | "crt.readuntil" => {
                parse_read_until(rest, lineno + 1)?
            }
            "sleep" | "crt.sleep" => {
                let secs: f64 = rest.trim().parse().map_err(|_| {
                    ScriptError::Parse(format!("line {}: invalid sleep duration", lineno + 1))
                })?;
                Command::Sleep(checked_duration(secs, lineno + 1)?)
            }
            "log" | "crt.log" => Command::Log(unquote(rest)),
            other => {
                return Err(ScriptError::Parse(format!(
                    "line {}: unknown command '{other}'",
                    lineno + 1
                )))
            }
        };
        cmds.push(cmd);
    }
    Ok(cmds)
}

fn split_head(line: &str) -> (&str, &str) {
    match line.find(char::is_whitespace) {
        Some(i) => (&line[..i], line[i..].trim()),
        None => (line, ""),
    }
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn parse_wait(rest: &str, lineno: usize) -> Result<Command, ScriptError> {
    let mut tokens = tokenize(rest);
    let mut any = false;
    if tokens.first().map(|s| s.as_str()) == Some("--any") {
        any = true;
        tokens.remove(0);
    }
    let mut timeout = Duration::from_secs(30);
    let mut patterns = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        if t == "timeout" && i + 1 < tokens.len() {
            timeout = parse_timeout(&tokens[i + 1], lineno)?;
            i += 2;
            continue;
        }
        if let Some(v) = t.strip_prefix("timeout=") {
            timeout = parse_timeout(v, lineno)?;
            i += 1;
            continue;
        }
        patterns.push(unquote(t));
        i += 1;
    }
    if patterns.is_empty() {
        return Err(ScriptError::Parse(format!(
            "line {lineno}: waitFor needs at least one pattern"
        )));
    }
    // A trailing bare number is treated as timeout when more than one token exists
    // and the last token parses as a number: `waitFor > 10`.
    if patterns.len() >= 2 {
        if let Ok(secs) = patterns.last().unwrap().parse::<f64>() {
            timeout = checked_duration(secs, lineno)?;
            patterns.pop();
        }
    }
    if !any && patterns.len() > 1 {
        // Multiple patterns without --any still succeed on any match (OR),
        // which is the useful behaviour for device prompts.
    }
    Ok(Command::WaitFor { patterns, timeout })
}

fn parse_read_until(rest: &str, lineno: usize) -> Result<Command, ScriptError> {
    let tokens = tokenize(rest);
    if tokens.is_empty() {
        return Err(ScriptError::Parse(format!(
            "line {lineno}: readUntil needs a pattern"
        )));
    }
    let mut timeout = Duration::from_secs(30);
    let mut pattern = unquote(&tokens[0]);
    if tokens.len() >= 2 {
        if let Some(v) = tokens[1].strip_prefix("timeout=") {
            timeout = parse_timeout(v, lineno)?;
        } else if let Ok(secs) = tokens[1].parse::<f64>() {
            timeout = checked_duration(secs, lineno)?;
        } else {
            pattern = tokens
                .iter()
                .map(|t| unquote(t))
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    Ok(Command::ReadUntil { pattern, timeout })
}

fn parse_timeout(s: &str, lineno: usize) -> Result<Duration, ScriptError> {
    let secs: f64 = s
        .parse()
        .map_err(|_| ScriptError::Parse(format!("line {lineno}: invalid timeout '{s}'")))?;
    checked_duration(secs, lineno)
}

fn checked_duration(secs: f64, lineno: usize) -> Result<Duration, ScriptError> {
    Duration::try_from_secs_f64(secs)
        .map_err(|_| ScriptError::Parse(format!("line {lineno}: invalid duration {secs}")))
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in s.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn run_script(source: &str, host: &mut dyn ScriptHost) -> Result<(), ScriptError> {
    let cmds = parse_script(source)?;
    let mut cursor = 0u64;
    for cmd in cmds {
        if host.cancelled() {
            return Err(ScriptError::Cancelled);
        }
        match cmd {
            Command::Send(data) => {
                let (base, text) = host.output_window();
                cursor = base + text.len() as u64;
                host.send(&data).map_err(ScriptError::Io)?;
            }
            Command::Log(msg) => host.log(&msg),
            Command::Sleep(dur) => host.sleep(dur),
            Command::WaitFor { patterns, timeout } => {
                wait_for(host, &mut cursor, &patterns, timeout)?;
            }
            Command::ReadUntil { pattern, timeout } => {
                wait_for(host, &mut cursor, &[pattern], timeout)?;
            }
        }
    }
    Ok(())
}

fn wait_for(
    host: &mut dyn ScriptHost,
    cursor: &mut u64,
    patterns: &[String],
    timeout: Duration,
) -> Result<(), ScriptError> {
    let start = Instant::now();
    loop {
        if host.cancelled() {
            return Err(ScriptError::Cancelled);
        }
        let (base, text) = host.output_window();
        let offset = cursor.saturating_sub(base) as usize;
        if let Some(hay) = text.get(offset..) {
            if let Some((pos, len)) = patterns
                .iter()
                .filter(|p| !p.is_empty())
                .filter_map(|p| hay.find(p).map(|pos| (pos, p.len())))
                .min()
            {
                *cursor = base + (offset + pos + len) as u64;
                return Ok(());
            }
        }
        if start.elapsed() >= timeout {
            return Err(ScriptError::Timeout(format!(
                "timed out waiting for {:?}",
                patterns
            )));
        }
        host.sleep(Duration::from_millis(20));
    }
}

pub fn cisco_inspect_template() -> &'static str {
    r#"# Cisco inspection
send terminal length 0\r
waitFor # 8
send show version\r
waitFor # 15
send show ip interface brief\r
waitFor # 15
log Cisco inspection complete
"#
}

pub fn huawei_save_template() -> &'static str {
    r#"# Huawei save configuration
send screen-length 0 temporary\r
waitFor > 8
send save\r
waitFor Y/N 10
send y\r
waitFor > 20
log Huawei configuration saved
"#
}

pub fn loop_ping_template() -> &'static str {
    r#"# Loop ping
send ping 127.0.0.1\r
waitFor --any "!", "Success", "Reply" timeout=10
log ping finished
"#
}

/// Shared cancel flag used by the GUI Stop button.
#[derive(Clone, Default)]
pub struct CancelFlag(pub Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct MockHost {
        sent: Vec<u8>,
        output: String,
        logs: Vec<String>,
        cancel: CancelFlag,
        /// Bytes appended to output after each send, simulating a device.
        replies: Vec<String>,
    }

    impl MockHost {
        fn new(replies: Vec<&str>) -> Self {
            Self {
                sent: Vec::new(),
                output: String::new(),
                logs: Vec::new(),
                cancel: CancelFlag::new(),
                replies: replies.into_iter().map(|s| s.to_string()).collect(),
            }
        }
    }

    impl ScriptHost for MockHost {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.sent.extend_from_slice(data);
            if !self.replies.is_empty() {
                let r = self.replies.remove(0);
                self.output.push_str(&r);
            }
            Ok(())
        }
        fn output(&self) -> String {
            self.output.clone()
        }
        fn cancelled(&self) -> bool {
            self.cancel.is_cancelled()
        }
        fn log(&mut self, msg: &str) {
            self.logs.push(msg.to_string());
        }
        fn sleep(&mut self, dur: Duration) {
            thread::sleep(dur.min(Duration::from_millis(5)));
        }
    }

    #[test]
    fn parse_and_send_waitfor_readuntil() {
        let src = r#"
            send show version\r
            waitFor Version 2
            readUntil # 2
            log done
        "#;
        let mut host = MockHost::new(vec!["Version 15.2\nRouter#"]);
        run_script(src, &mut host).unwrap();
        assert_eq!(host.sent, b"show version\r");
        assert_eq!(host.logs, vec!["done"]);
    }

    #[test]
    fn waitfor_multiple_patterns() {
        let src = "waitFor --any \">\" \"#\" timeout=1\n";
        let mut host = MockHost::new(vec![]);
        host.output = "hostname#".into();
        run_script(src, &mut host).unwrap();
    }

    #[test]
    fn prompts_are_consumed_once() {
        let mut host = MockHost::new(vec!["#", ""]);
        host.output = "old#".into();
        for src in ["send a\nwaitFor # 0\nreadUntil # 0", "send b\nwaitFor # 0"] {
            assert!(matches!(
                run_script(src, &mut host),
                Err(ScriptError::Timeout(_))
            ));
        }
    }

    #[test]
    fn waitfor_timeout() {
        let src = "waitFor NEVER timeout=0.05\n";
        let mut host = MockHost::new(vec![]);
        let err = run_script(src, &mut host).unwrap_err();
        match err {
            ScriptError::Timeout(_) => {}
            other => panic!("expected timeout, got {other}"),
        }
    }

    #[test]
    fn cancel_stops_wait() {
        let src = "waitFor NEVER timeout=5\n";
        let mut host = MockHost::new(vec![]);
        host.cancel.cancel();
        let err = run_script(src, &mut host).unwrap_err();
        assert_eq!(err, ScriptError::Cancelled);
    }

    #[test]
    fn invalid_duration_returns_parse_error() {
        for cmd in [
            "sleep 1e30",
            "waitFor # inf",
            "readUntil x NaN",
            "waitFor # timeout=-1",
        ] {
            assert!(matches!(parse_script(cmd), Err(ScriptError::Parse(_))));
        }
    }

    #[test]
    fn templates_parse() {
        parse_script(cisco_inspect_template()).unwrap();
        parse_script(huawei_save_template()).unwrap();
        parse_script(loop_ping_template()).unwrap();
    }

    // silence unused import in some rustc versions
    #[allow(dead_code)]
    fn _keep_mutex() -> Mutex<()> {
        Mutex::new(())
    }
}
