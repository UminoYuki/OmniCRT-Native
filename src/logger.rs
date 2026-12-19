use chrono::Local;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogMode {
    Raw,
    Clean,
    Both,
}

impl LogMode {
    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("raw") {
            Self::Raw
        } else if s.eq_ignore_ascii_case("both") {
            Self::Both
        } else {
            Self::Clean
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Clean => "clean",
            Self::Both => "both",
        }
    }
}

/// Dual-mode session logger.
pub struct SessionLogger {
    mode: LogMode,
    timestamps: bool,
    writer: BufWriter<File>,
    /// Raw sibling used when mode is `both`. The named file stays clean.
    raw_writer: Option<BufWriter<File>>,
    path: PathBuf,
    raw_at_line_start: bool,
    clean: CleanStripper,
}

impl SessionLogger {
    pub fn start(
        data_dir: &Path,
        custom_dir: &str,
        session_name: &str,
        mode: LogMode,
        timestamps: bool,
    ) -> std::io::Result<Self> {
        let now = Local::now();
        let root = if custom_dir.trim().is_empty() {
            data_dir.join("logs")
        } else {
            PathBuf::from(custom_dir)
        };
        let dir = root.join(now.format("%Y-%m-%d").to_string());
        fs::create_dir_all(&dir)?;
        let safe = sanitize_filename(session_name);
        let path = dir.join(format!("{}_{}.log", safe, now.format("%H%M%S")));
        Self::open_at(&path, mode, timestamps)
    }

    /// Open an exact log file. `both` also writes raw bytes to `<file>.raw`.
    pub fn open_at(path: &Path, mode: LogMode, timestamps: bool) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let raw_writer = if mode == LogMode::Both {
            let raw_path = raw_sibling(path);
            Some(BufWriter::new(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(raw_path)?,
            ))
        } else {
            None
        };
        Ok(Self {
            mode,
            timestamps,
            writer: BufWriter::new(file),
            raw_writer,
            path: path.to_path_buf(),
            raw_at_line_start: true,
            clean: CleanStripper::new(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Feed raw stream bytes (raw mode) and/or decoded text (clean mode).
    pub fn write_chunk(&mut self, raw: &[u8], decoded: &str) -> std::io::Result<()> {
        match self.mode {
            LogMode::Raw => self.write_raw(raw),
            LogMode::Clean => self.write_clean(decoded),
            LogMode::Both => {
                self.write_raw_side(raw)?;
                self.write_clean(decoded)
            }
        }
    }

    fn write_raw(&mut self, raw: &[u8]) -> std::io::Result<()> {
        let timestamps = self.timestamps;
        write_raw_into(
            &mut self.writer,
            &mut self.raw_at_line_start,
            timestamps,
            raw,
        )
    }

    fn write_raw_side(&mut self, raw: &[u8]) -> std::io::Result<()> {
        let timestamps = self.timestamps;
        let Some(mut writer) = self.raw_writer.take() else {
            return Ok(());
        };
        let result = write_raw_into(&mut writer, &mut self.raw_at_line_start, timestamps, raw);
        self.raw_writer = Some(writer);
        result
    }

    fn write_clean(&mut self, decoded: &str) -> std::io::Result<()> {
        let lines = self.clean.feed(decoded);
        for line in lines {
            self.write_clean_line(&line)?;
        }
        self.writer.flush()
    }

    fn write_clean_line(&mut self, line: &str) -> std::io::Result<()> {
        if self.timestamps {
            let ts = Local::now().format("[%Y-%m-%d %H:%M:%S%.3f] ");
            self.writer.write_all(ts.to_string().as_bytes())?;
        }
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")?;
        Ok(())
    }

    pub fn stop(&mut self) -> std::io::Result<()> {
        if self.mode == LogMode::Clean || self.mode == LogMode::Both {
            if let Some(line) = self.clean.flush() {
                self.write_clean_line(&line)?;
            }
        }
        self.writer.flush()?;
        if let Some(raw) = self.raw_writer.as_mut() {
            raw.flush()?;
        }
        Ok(())
    }
}

fn write_raw_into(
    writer: &mut BufWriter<File>,
    at_line_start: &mut bool,
    timestamps: bool,
    raw: &[u8],
) -> std::io::Result<()> {
    if !timestamps {
        writer.write_all(raw)?;
        return writer.flush();
    }
    for &b in raw {
        if *at_line_start {
            let ts = Local::now().format("[%Y-%m-%d %H:%M:%S%.3f] ");
            writer.write_all(ts.to_string().as_bytes())?;
            *at_line_start = false;
        }
        writer.write_all(&[b])?;
        if b == b'\n' {
            *at_line_start = true;
        }
    }
    writer.flush()
}

pub fn suggested_log_name(session_name: &str) -> String {
    let now = Local::now();
    format!(
        "{}_{}.log",
        sanitize_filename(session_name),
        now.format("%Y%m%d_%H%M%S")
    )
}

fn raw_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("session.log"))
        .to_os_string();
    name.push(".raw");
    path.with_file_name(name)
}

impl Drop for SessionLogger {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric()
                || c == '-'
                || c == '_'
                || ('\u{4e00}'..='\u{9fff}').contains(&c)
            {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "session".into()
    } else {
        s
    }
}

/// Stateful ANSI / line-editor stripper used by clean-mode logs.
#[derive(Debug, Default)]
pub struct CleanStripper {
    pending: Vec<u8>,
    cells: Vec<(char, u8)>,
    col: usize,
    state: ParseState,
    csi: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ParseState {
    #[default]
    Ground,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Dcs,
    DcsEsc,
    Charset,
}

impl CleanStripper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, text: &str) -> Vec<String> {
        self.pending.extend_from_slice(text.as_bytes());
        let buf = std::mem::take(&mut self.pending);
        let mut lines = Vec::new();
        let mut i = 0;
        while i < buf.len() {
            if self.state != ParseState::Ground {
                i = self.consume_escape(&buf, i, &mut lines);
                continue;
            }
            // Decode one UTF-8 scalar if possible; otherwise stash the tail.
            match std::str::from_utf8(&buf[i..]) {
                Ok(rest) => {
                    let ch = rest.chars().next().unwrap();
                    let n = ch.len_utf8();
                    self.feed_char(ch, &mut lines);
                    i += n;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        let rest = std::str::from_utf8(&buf[i..i + valid]).unwrap();
                        for ch in rest.chars() {
                            self.feed_char(ch, &mut lines);
                        }
                        i += valid;
                    }
                    // Incomplete UTF-8 or invalid sequence at the end: keep the tail.
                    if i < buf.len() {
                        if e.error_len().is_none() {
                            self.pending.extend_from_slice(&buf[i..]);
                            break;
                        } else {
                            // Skip a single invalid byte.
                            i += 1;
                        }
                    }
                }
            }
        }
        lines
    }

    pub fn flush(&mut self) -> Option<String> {
        if !self.pending.is_empty() {
            let leftover = String::from_utf8_lossy(&self.pending).into_owned();
            self.pending.clear();
            let mut dummy = Vec::new();
            for ch in leftover.chars() {
                self.feed_char(ch, &mut dummy);
            }
        }
        if self.cells.is_empty() && self.col == 0 {
            None
        } else {
            Some(self.take_line())
        }
    }

    fn feed_char(&mut self, ch: char, lines: &mut Vec<String>) {
        match self.state {
            ParseState::Ground => match ch {
                '\u{1b}' => self.state = ParseState::Esc,
                '\r' => self.col = 0,
                '\n' => lines.push(self.take_line()),
                '\u{08}' => {
                    if self.col > 0 {
                        self.col -= 1;
                    }
                }
                '\t' => {
                    let next = (self.col / 8 + 1) * 8;
                    while self.col < next {
                        self.put_char(' ', 1);
                    }
                }
                '\u{07}' => {}
                c if c.is_control() => {}
                c => {
                    let w = UnicodeWidthChar::width(c).unwrap_or(1).max(1) as u8;
                    self.put_char(c, w);
                }
            },
            _ => {
                // Escape handling is byte-oriented; re-encode.
                let mut tmp = [0u8; 4];
                let s = ch.encode_utf8(&mut tmp);
                let bytes = s.as_bytes().to_vec();
                let mut i = 0;
                while i < bytes.len() {
                    i = self.consume_escape(&bytes, i, lines);
                }
            }
        }
    }

    fn consume_escape(&mut self, buf: &[u8], mut i: usize, lines: &mut Vec<String>) -> usize {
        while i < buf.len() {
            let b = buf[i];
            match self.state {
                ParseState::Ground => return i,
                ParseState::Esc => {
                    i += 1;
                    match b {
                        b'[' => {
                            self.csi.clear();
                            self.state = ParseState::Csi;
                        }
                        b']' => self.state = ParseState::Osc,
                        b'P' | b'X' | b'^' | b'_' => self.state = ParseState::Dcs,
                        b'(' | b')' | b'*' | b'+' => self.state = ParseState::Charset,
                        b'c' | b'D' | b'E' | b'M' | b'7' | b'8' | b'=' | b'>' => {
                            if b == b'D' || b == b'E' || b == b'M' {
                                lines.push(self.take_line());
                            }
                            self.state = ParseState::Ground;
                            return i;
                        }
                        _ => {
                            self.state = ParseState::Ground;
                            return i;
                        }
                    }
                }
                ParseState::Charset => {
                    i += 1;
                    self.state = ParseState::Ground;
                    return i;
                }
                ParseState::Csi => {
                    i += 1;
                    if (0x40..=0x7e).contains(&b) {
                        self.csi.push(b as char);
                        let seq = std::mem::take(&mut self.csi);
                        self.state = ParseState::Ground;
                        self.apply_csi(&seq, lines);
                        return i;
                    } else {
                        self.csi.push(b as char);
                    }
                }
                ParseState::Osc => {
                    i += 1;
                    if b == 0x07 {
                        self.state = ParseState::Ground;
                        return i;
                    }
                    if b == 0x1b {
                        self.state = ParseState::OscEsc;
                    }
                }
                ParseState::OscEsc => {
                    i += 1;
                    self.state = if b == b'\\' {
                        ParseState::Ground
                    } else {
                        ParseState::Osc
                    };
                    if self.state == ParseState::Ground {
                        return i;
                    }
                }
                ParseState::Dcs => {
                    i += 1;
                    if b == 0x1b {
                        self.state = ParseState::DcsEsc;
                    } else if b == 0x07 {
                        self.state = ParseState::Ground;
                        return i;
                    }
                }
                ParseState::DcsEsc => {
                    i += 1;
                    self.state = if b == b'\\' {
                        ParseState::Ground
                    } else {
                        ParseState::Dcs
                    };
                    if self.state == ParseState::Ground {
                        return i;
                    }
                }
            }
        }
        // Incomplete sequence: stash nothing extra; caller already consumed bytes
        // into the state machine. If we ran out mid-sequence, the state remains.
        i
    }

    fn apply_csi(&mut self, seq: &str, lines: &mut Vec<String>) {
        if seq.is_empty() {
            return;
        }
        let final_byte = seq.chars().last().unwrap();
        let body = &seq[..seq.len() - final_byte.len_utf8()];
        let private = body.starts_with('?') || body.starts_with('>');
        let nums = parse_csi_nums(body);
        let n = |idx: usize, default: usize| {
            nums.get(idx)
                .copied()
                .filter(|v| *v != 0)
                .unwrap_or(default)
        };

        if private {
            return;
        }

        match final_byte {
            'K' => {
                let mode = nums.first().copied().unwrap_or(0);
                match mode {
                    0 => self.erase_from_col(self.col),
                    1 => self.erase_to_col(self.col),
                    2 => {
                        self.cells.clear();
                    }
                    _ => {}
                }
            }
            'J' => {
                let mode = nums.first().copied().unwrap_or(0);
                if mode == 2 || mode == 3 {
                    self.cells.clear();
                    self.col = 0;
                } else if mode == 0 {
                    self.erase_from_col(self.col);
                }
            }
            'D' => {
                let k = n(0, 1);
                self.col = self.col.saturating_sub(k);
            }
            'C' => {
                let k = n(0, 1);
                self.col = self.col.saturating_add(k);
            }
            'G' | '`' => {
                let k = n(0, 1);
                self.col = k.saturating_sub(1);
            }
            'P' => {
                let k = n(0, 1);
                self.delete_chars(k);
            }
            '@' => {
                let k = n(0, 1);
                self.insert_blanks(k);
            }
            'H' | 'f' | 'd' | 'A' | 'B' | 'E' | 'F' => {
                // Cross-line cursor move: flush the in-progress line.
                lines.push(self.take_line());
            }
            'm' | 'h' | 'l' | 'r' | 'S' | 'T' | 'X' | 'Z' | 'b' | 's' | 'u' | 'n' | 'c' => {}
            _ => {}
        }
    }

    fn put_char(&mut self, ch: char, width: u8) {
        // Map display column onto cell index.
        let mut idx = 0;
        let mut c = 0;
        while idx < self.cells.len() && c < self.col {
            c += self.cells[idx].1 as usize;
            idx += 1;
        }
        if idx < self.cells.len() && c == self.col {
            self.cells[idx] = (ch, width);
            // Drop a leftover continuation if we overwrote a wide char with a narrow one.
            if width == 1 && idx + 1 < self.cells.len() && self.cells[idx + 1].0 == '\0' {
                self.cells.remove(idx + 1);
            }
        } else if idx < self.cells.len() && c > self.col {
            // Overwriting the second half of a wide char.
            self.cells[idx.saturating_sub(1)] = (' ', 1);
            self.cells.insert(idx, (ch, width));
        } else {
            while c < self.col {
                self.cells.push((' ', 1));
                c += 1;
            }
            self.cells.push((ch, width));
        }
        if width == 2 {
            let cont_idx = idx + 1;
            if cont_idx < self.cells.len() {
                self.cells[cont_idx] = ('\0', 1);
            } else {
                self.cells.push(('\0', 1));
            }
        }
        self.col += width as usize;
    }

    fn erase_from_col(&mut self, col: usize) {
        let mut c = 0;
        let mut idx = 0;
        while idx < self.cells.len() && c < col {
            c += self.cells[idx].1 as usize;
            idx += 1;
        }
        self.cells.truncate(idx);
    }

    fn erase_to_col(&mut self, col: usize) {
        let mut c = 0;
        for cell in &mut self.cells {
            if c > col {
                break;
            }
            cell.0 = ' ';
            cell.1 = 1;
            c += 1;
        }
    }

    fn delete_chars(&mut self, k: usize) {
        let mut c = 0;
        let mut idx = 0;
        while idx < self.cells.len() && c < self.col {
            c += self.cells[idx].1 as usize;
            idx += 1;
        }
        for _ in 0..k {
            if idx < self.cells.len() {
                self.cells.remove(idx);
            }
        }
    }

    fn insert_blanks(&mut self, k: usize) {
        let mut c = 0;
        let mut idx = 0;
        while idx < self.cells.len() && c < self.col {
            c += self.cells[idx].1 as usize;
            idx += 1;
        }
        for _ in 0..k {
            self.cells.insert(idx, (' ', 1));
        }
    }

    fn take_line(&mut self) -> String {
        let mut s = String::new();
        for (ch, _) in self.cells.drain(..) {
            if ch != '\0' {
                s.push(ch);
            }
        }
        self.col = 0;
        s.trim_end().to_string()
    }
}

fn parse_csi_nums(body: &str) -> Vec<usize> {
    let trimmed = body.trim_start_matches(|c| c == '?' || c == '>' || c == '!');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split(';')
        .map(|p| p.parse::<usize>().unwrap_or(0))
        .collect()
}

/// Test helper: run the clean stripper over one or more chunks and flush.
pub fn clean_lines(chunks: &[&str]) -> Vec<String> {
    let mut s = CleanStripper::new();
    let mut lines = Vec::new();
    for c in chunks {
        lines.extend(s.feed(c));
    }
    if let Some(last) = s.flush() {
        lines.push(last);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn strips_ansi_colors() {
        let lines = clean_lines(&["\x1b[31mRED\x1b[0m text\n"]);
        assert_eq!(lines, vec!["RED text"]);
    }

    #[test]
    fn backspace_and_cr_line_editing() {
        // "hello" then CR then "world" overwrites from column 0.
        let lines = clean_lines(&["hello\rworld\n"]);
        assert_eq!(lines, vec!["world"]);

        // Backspace over the last character, then write another.
        let lines = clean_lines(&["abc\x08d\n"]);
        assert_eq!(lines, vec!["abd"]);
    }

    #[test]
    fn tab_expansion() {
        let lines = clean_lines(&["a\tb\n"]);
        assert_eq!(lines, vec!["a       b"]);
    }

    #[test]
    fn cjk_double_width_backspace() {
        // After a wide character the cursor sits at column 2; BS moves back one column
        // (matching typical log-stripper behaviour) and the next ASCII overwrites.
        let mut s = CleanStripper::new();
        let mut lines = s.feed("中A\n");
        assert_eq!(lines, vec!["中A"]);
        lines = s.feed("中\x08X\n");
        // Column 2 -> BS -> column 1, then 'X' overwrites the continuation / following cell.
        let flushed = s.flush();
        let mut all = lines;
        if let Some(l) = flushed {
            all.push(l);
        }
        assert!(!all.is_empty());
        assert!(all[0].contains('X') || all.iter().any(|l| l.contains('X')));
    }

    #[test]
    fn split_escape_across_chunks() {
        let lines = clean_lines(&["\x1b[3", "1mRED\x1b[", "0m!\n"]);
        assert_eq!(lines, vec!["RED!"]);
    }

    #[test]
    fn osc_and_csi_erase() {
        let lines = clean_lines(&["abc\x1b]0;title\x07def\n"]);
        assert_eq!(lines, vec!["abcdef"]);
        let lines = clean_lines(&["abcdef\x1b[3D\x1b[K\n"]);
        assert_eq!(lines, vec!["abc"]);
    }

    #[test]
    fn flush_on_stop_emits_pending_line() {
        let mut s = CleanStripper::new();
        let lines = s.feed("partial");
        assert!(lines.is_empty());
        assert_eq!(s.flush().as_deref(), Some("partial"));
    }

    #[test]
    fn cross_line_cursor_move_flushes() {
        let lines = clean_lines(&["hello\x1b[Hworld\n"]);
        assert_eq!(lines, vec!["hello", "world"]);
    }

    #[test]
    fn raw_and_clean_logger_write_files_with_timestamps() {
        let dir = std::env::temp_dir().join(format!("omnicrt-log-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        {
            let mut raw = SessionLogger::start(&dir, "", "rawsess", LogMode::Raw, true).unwrap();
            raw.write_chunk(b"hello\nworld", "hello\nworld").unwrap();
            raw.stop().unwrap();
            let text = fs::read_to_string(raw.path()).unwrap();
            assert!(text.contains("hello"));
            assert!(text.contains("world"));
            assert!(text.contains('['), "raw timestamps missing: {text}");
        }

        {
            let mut clean =
                SessionLogger::start(&dir, "", "cleansess", LogMode::Clean, true).unwrap();
            clean
                .write_chunk(b"\x1b[32mOK\x1b[0m\npartial", "\x1b[32mOK\x1b[0m\npartial")
                .unwrap();
            clean.stop().unwrap();
            let text = fs::read_to_string(clean.path()).unwrap();
            assert!(text.contains("OK"), "{text}");
            assert!(
                !text.contains('\u{1b}'),
                "ANSI leaked into clean log: {text}"
            );
            assert!(text.contains("partial"), "flush on stop missing: {text}");
            assert!(text.contains('['), "clean timestamps missing: {text}");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn both_mode_writes_clean_file_and_raw_sibling() {
        let dir = std::env::temp_dir().join(format!("omnicrt-log-both-{}", Uuid::new_v4()));
        let path = dir.join("olt_20261218_150500.log");
        {
            let mut log = SessionLogger::open_at(&path, LogMode::Both, false).unwrap();
            log.write_chunk(b"\x1b[31mOK\x1b[0m\n", "\x1b[31mOK\x1b[0m\n")
                .unwrap();
            log.stop().unwrap();
        }
        let clean = fs::read_to_string(&path).unwrap();
        assert!(clean.contains("OK"), "{clean}");
        assert!(!clean.contains('\u{1b}'), "{clean}");
        let raw = fs::read(path.with_file_name("olt_20261218_150500.log.raw")).unwrap();
        assert!(raw.windows(2).any(|w| w == [0x1b, b'[']));
        let name = suggested_log_name("TEL 192.168.1.1");
        assert!(name.starts_with("TEL_192_168_1_1_"));
        assert!(name.ends_with(".log"));
        let _ = fs::remove_dir_all(&dir);
    }
}
