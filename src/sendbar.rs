//! Pure logic for the bottom command bar send controls: line splitting,
//! line endings, selection slicing, interval / loop parsing, the timed send
//! job state machine and the line-by-line step cursor.

pub const MAX_INTERVAL_MS: u64 = 3_600_000;
/// Minimum pause between loop rounds when the interval is shorter.
pub const MIN_LOOP_GAP_MS: u64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Ms,
    S,
}

impl Unit {
    pub fn as_config(self) -> &'static str {
        match self {
            Unit::Ms => "ms",
            Unit::S => "s",
        }
    }
    pub fn from_config(s: &str) -> Unit {
        if s.eq_ignore_ascii_case("s") || s == "秒" {
            Unit::S
        } else {
            Unit::Ms
        }
    }
}

/// Empty or invalid -> 0. Negative -> 0. Clamped to 3600 s. Decimals accepted.
/// Returns milliseconds.
pub fn parse_interval_ms(text: &str, unit: Unit) -> u64 {
    let t = text.trim().replace(',', ".");
    let v: f64 = match t.parse::<f64>() {
        Ok(v) if v.is_finite() => v,
        _ => return 0,
    };
    if v <= 0.0 {
        return 0;
    }
    let ms = match unit {
        Unit::Ms => v,
        Unit::S => v * 1000.0,
    };
    (ms.round() as u64).min(MAX_INTERVAL_MS)
}

/// Empty, 0 or invalid -> 0, meaning infinite.
pub fn parse_loop_count(text: &str) -> u32 {
    text.trim().parse::<u32>().unwrap_or(0)
}

/// Split editor text into lines. CRLF, LF and CR all separate lines.
/// One trailing line break does not create an extra empty line (a single
/// trailing newline is not doubled); inner blank lines are kept.
pub fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut cur));
            }
            '\n' => lines.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    let ended_with_break = matches!(text.chars().last(), Some('\r') | Some('\n'));
    if !ended_with_break {
        lines.push(cur);
    }
    lines
}

pub fn line_ending(cr: bool, lf: bool) -> &'static str {
    match (cr, lf) {
        (true, true) => "\r\n",
        (true, false) => "\r",
        (false, true) => "\n",
        (false, false) => "",
    }
}

pub fn line_bytes(line: &str, cr: bool, lf: bool) -> Vec<u8> {
    let mut s = String::with_capacity(line.len() + 2);
    s.push_str(line);
    s.push_str(line_ending(cr, lf));
    s.into_bytes()
}

pub fn all_bytes(lines: &[String], cr: bool, lf: bool) -> Vec<u8> {
    let end = line_ending(cr, lf);
    let mut s = String::new();
    for l in lines {
        s.push_str(l);
        s.push_str(end);
    }
    s.into_bytes()
}

/// Slice a UTF-16 buffer by selection offsets (order-independent, clamped).
pub fn slice_utf16(buf: &[u16], a: u32, b: u32) -> Vec<u16> {
    let (s, e) = if a <= b { (a, b) } else { (b, a) };
    let s = (s as usize).min(buf.len());
    let e = (e as usize).min(buf.len());
    buf[s..e].to_vec()
}

/// UTF-16 offset ranges of each line (line breaks excluded), same rules as split_lines.
pub fn line_ranges_utf16(text: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if text.is_empty() {
        return out;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut start = 0u32;
    let mut pos = 0u32;
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if u == 0x0d || u == 0x0a {
            out.push((start, pos));
            if u == 0x0d && units.get(i + 1) == Some(&0x0a) {
                i += 1;
                pos += 1;
            }
            i += 1;
            pos += 1;
            start = pos;
            continue;
        }
        i += 1;
        pos += 1;
    }
    let ended = matches!(units.last(), Some(0x0d) | Some(0x0a));
    if !ended {
        out.push((start, pos));
    }
    out
}

/// Index of the line containing UTF-16 offset.
pub fn line_of_offset(ranges: &[(u32, u32)], off: u32) -> usize {
    for (i, (s, e)) in ranges.iter().enumerate() {
        if off < *s {
            return i.saturating_sub(1);
        }
        if off <= *e {
            return i;
        }
    }
    ranges.len().saturating_sub(1)
}

/// A timed / looping send bound to one tab. Content and options are snapshotted.
#[derive(Debug, Clone)]
pub struct SendJob {
    pub tab_id: u64,
    pub lines: Vec<String>,
    pub cr: bool,
    pub lf: bool,
    pub interval_ms: u64,
    pub looping: bool,
    /// 0 = infinite.
    pub loop_count: u32,
    /// 0-based round in progress.
    pub round: u32,
    /// Next line index within the round.
    pub line: usize,
    pub finished_rounds: u32,
    /// 1-based round and line of the most recent transmission.
    pub last_round: u32,
    pub last_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Send { bytes: Vec<u8>, wait_ms: Option<u64> },
    Done,
}

impl SendJob {
    pub fn new(
        tab_id: u64,
        lines: Vec<String>,
        cr: bool,
        lf: bool,
        interval_ms: u64,
        looping: bool,
        loop_count: u32,
    ) -> Self {
        Self {
            tab_id,
            lines,
            cr,
            lf,
            interval_ms,
            looping,
            loop_count,
            round: 0,
            line: 0,
            finished_rounds: 0,
            last_round: 1,
            last_line: 1,
        }
    }

    /// Whole payload at once: no interval and no loop.
    pub fn is_immediate(&self) -> bool {
        self.interval_ms == 0 && !self.looping
    }

    /// 1-based round and 1-based line just sent, plus total lines.
    pub fn progress(&self) -> (u32, usize, usize) {
        (self.last_round.max(1), self.last_line.max(1), self.lines.len())
    }

    pub fn next(&mut self) -> Step {
        if self.lines.is_empty() {
            return Step::Done;
        }
        if self.is_immediate() {
            if self.round > 0 {
                return Step::Done;
            }
            self.round = 1;
            self.finished_rounds = 1;
            self.line = 0;
            self.last_round = 1;
            self.last_line = self.lines.len();
            return Step::Send {
                bytes: all_bytes(&self.lines, self.cr, self.lf),
                wait_ms: None,
            };
        }
        if self.looping && self.interval_ms == 0 {
            if self.loop_count != 0 && self.round >= self.loop_count {
                return Step::Done;
            }
            let bytes = all_bytes(&self.lines, self.cr, self.lf);
            self.round += 1;
            self.finished_rounds = self.round;
            self.line = 0;
            self.last_round = self.round;
            self.last_line = self.lines.len();
            let more = self.loop_count == 0 || self.round < self.loop_count;
            return Step::Send {
                bytes,
                wait_ms: if more { Some(MIN_LOOP_GAP_MS) } else { None },
            };
        }
        if !self.looping && self.round >= 1 {
            return Step::Done;
        }
        if self.looping && self.loop_count != 0 && self.round >= self.loop_count {
            return Step::Done;
        }
        let bytes = line_bytes(&self.lines[self.line], self.cr, self.lf);
        self.last_round = self.round + 1;
        self.last_line = self.line + 1;
        self.line += 1;
        let last_line = self.line >= self.lines.len();
        let mut more = true;
        if last_line {
            self.finished_rounds = self.round + 1;
            if self.looping {
                let next_round = self.round + 1;
                more = self.loop_count == 0 || next_round < self.loop_count;
                self.round = next_round;
                if more {
                    self.line = 0;
                }
            } else {
                more = false;
                self.round = 1;
            }
        }
        let wait = if !more {
            None
        } else if last_line {
            Some(self.interval_ms.max(if self.looping { MIN_LOOP_GAP_MS } else { 0 }))
        } else {
            Some(self.interval_ms)
        };
        Step::Send { bytes, wait_ms: wait }
    }
}

/// Line-by-line manual cursor.
#[derive(Debug, Clone, Default)]
pub struct StepCursor {
    pub next: Option<usize>,
    pub last_caret: Option<u32>,
    pub range: Option<(u32, u32)>,
    content: String,
}

impl StepCursor {
    pub fn reset(&mut self) {
        self.next = None;
        self.last_caret = None;
        self.range = None;
    }

    /// Multiline edits skip EN_CHANGE on WM_SETTEXT, so compare content instead.
    pub fn sync_content(&mut self, text: &str) {
        if self.content != text {
            self.reset();
            self.content = text.to_string();
        }
    }

    /// If the user moved the caret since our last highlight, start from the caret line.
    pub fn pick(&self, caret: u32, caret_line: usize, total: usize) -> usize {
        if total == 0 {
            return 0;
        }
        match (self.next, self.last_caret) {
            (Some(n), Some(last)) if last == caret => n.min(total - 1),
            _ => caret_line.min(total - 1),
        }
    }

    /// Advance after sending a line. Returns (next line, wrapped).
    pub fn advance(&mut self, sent: usize, total: usize, caret_after: u32) -> (usize, bool) {
        let wrapped = sent + 1 >= total;
        let next = if wrapped { 0 } else { sent + 1 };
        self.next = Some(next);
        self.last_caret = Some(caret_after);
        (next, wrapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cr_matches_legacy_normalization() {
        for raw in [
            "show run",
            "a\r\nb",
            "a\nb\n",
            "a\n\nb",
            "\n",
            "\n\n",
            "a\r\nb\r\n",
            "x\ry",
            "a\n\n",
        ] {
            let mut legacy = raw.replace("\r\n", "\r").replace('\n', "\r");
            if !legacy.ends_with('\r') {
                legacy.push('\r');
            }
            let got = all_bytes(&split_lines(raw), true, false);
            assert_eq!(got, legacy.into_bytes(), "{raw:?}");
        }
    }

    #[test]
    fn endings() {
        let l = split_lines("a\r\nb");
        assert_eq!(all_bytes(&l, true, true), b"a\r\nb\r\n");
        assert_eq!(all_bytes(&l, false, true), b"a\nb\n");
        assert_eq!(all_bytes(&l, false, false), b"ab");
        assert_eq!(line_bytes("", true, false), b"\r");
    }

    #[test]
    fn interval_parsing() {
        assert_eq!(parse_interval_ms("", Unit::Ms), 0);
        assert_eq!(parse_interval_ms("abc", Unit::Ms), 0);
        assert_eq!(parse_interval_ms("-5", Unit::S), 0);
        assert_eq!(parse_interval_ms("250", Unit::Ms), 250);
        assert_eq!(parse_interval_ms("0.5", Unit::S), 500);
        assert_eq!(parse_interval_ms("1,5", Unit::S), 1500);
        assert_eq!(parse_interval_ms("99999", Unit::S), MAX_INTERVAL_MS);
        assert_eq!(parse_loop_count(""), 0);
        assert_eq!(parse_loop_count("3"), 3);
        assert_eq!(parse_loop_count("x"), 0);
        assert_eq!(Unit::from_config("s"), Unit::S);
        assert_eq!(Unit::from_config("ms"), Unit::Ms);
    }

    #[test]
    fn immediate_job_sends_once() {
        let mut j = SendJob::new(1, split_lines("a\nb"), true, false, 0, false, 0);
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\rb\r".to_vec(),
                wait_ms: None
            }
        );
        assert_eq!(j.next(), Step::Done);
    }

    #[test]
    fn interval_job_lines() {
        let mut j = SendJob::new(1, split_lines("a\nb"), true, false, 200, false, 0);
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\r".to_vec(),
                wait_ms: Some(200)
            }
        );
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"b\r".to_vec(),
                wait_ms: None
            }
        );
        assert_eq!(j.next(), Step::Done);
    }

    #[test]
    fn loop_count_and_min_gap() {
        let mut j = SendJob::new(1, split_lines("a"), true, false, 0, true, 2);
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\r".to_vec(),
                wait_ms: Some(100)
            }
        );
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\r".to_vec(),
                wait_ms: None
            }
        );
        assert_eq!(j.next(), Step::Done);
    }

    #[test]
    fn loop_with_interval_between_rounds() {
        let mut j = SendJob::new(1, split_lines("a\nb"), false, true, 50, true, 2);
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\n".to_vec(),
                wait_ms: Some(50)
            }
        );
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"b\n".to_vec(),
                wait_ms: Some(100)
            }
        );
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"a\n".to_vec(),
                wait_ms: Some(50)
            }
        );
        assert_eq!(
            j.next(),
            Step::Send {
                bytes: b"b\n".to_vec(),
                wait_ms: None
            }
        );
        assert_eq!(j.next(), Step::Done);
    }

    #[test]
    fn infinite_loop_keeps_going() {
        let mut j = SendJob::new(7, split_lines("x"), true, false, 0, true, 0);
        for _ in 0..50 {
            assert!(matches!(j.next(), Step::Send { wait_ms: Some(100), .. }));
        }
        assert_eq!(j.tab_id, 7);
    }

    #[test]
    fn selection_and_ranges() {
        let buf: Vec<u16> = "a😀b".encode_utf16().collect();
        assert_eq!(String::from_utf16(&slice_utf16(&buf, 3, 1)).unwrap(), "😀");
        let r = line_ranges_utf16("ab\r\n\r\ncd\r\n");
        assert_eq!(r, vec![(0, 2), (4, 4), (6, 8)]);
        assert_eq!(line_of_offset(&r, 7), 2);
        assert_eq!(line_of_offset(&r, 3), 0);
        assert_eq!(line_ranges_utf16("a\nb").len(), split_lines("a\nb").len());
    }

    #[test]
    fn step_cursor() {
        let mut c = StepCursor::default();
        assert_eq!(c.pick(5, 1, 3), 1);
        let (n, w) = c.advance(1, 3, 8);
        assert_eq!((n, w), (2, false));
        assert_eq!(c.pick(8, 2, 3), 2);
        assert_eq!(c.pick(0, 0, 3), 0);
        let (n, w) = c.advance(2, 3, 0);
        assert_eq!((n, w), (0, true));
        c.reset();
        assert_eq!(c.next, None);
        c.sync_content("a");
        c.advance(0, 3, 1);
        c.sync_content("a");
        assert_eq!(c.next, Some(1));
        c.sync_content("b");
        assert_eq!(c.next, None);
    }
}
