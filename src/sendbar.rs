//! Pure logic for the bottom command bar: escapes, line endings, selection,
//! interval / loop parsing, config migration and the send job state machine.

use crate::unescape::{unescape_steps, SendStep};

pub const MAX_INTERVAL_MS: u64 = 3_600_000;
/// Pause between loop rounds only when looping with interval 0.
pub const MIN_LOOP_GAP_MS: u64 = 100;
/// WM_TIMER cannot fire faster than this.
pub const MIN_TIMER_MS: u64 = 10;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Cr,
    Lf,
    CrLf,
    None,
}

impl Ending {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Ending::Cr => b"\r",
            Ending::Lf => b"\n",
            Ending::CrLf => b"\r\n",
            Ending::None => b"",
        }
    }
    pub fn as_config(self) -> &'static str {
        match self {
            Ending::Cr => "cr",
            Ending::Lf => "lf",
            Ending::CrLf => "crlf",
            Ending::None => "none",
        }
    }
    pub fn from_config(s: &str) -> Ending {
        match s.to_ascii_lowercase().as_str() {
            "lf" => Ending::Lf,
            "crlf" => Ending::CrLf,
            "none" => Ending::None,
            _ => Ending::Cr,
        }
    }
    pub fn index(self) -> usize {
        match self {
            Ending::Cr => 0,
            Ending::Lf => 1,
            Ending::CrLf => 2,
            Ending::None => 3,
        }
    }
    pub fn from_index(i: usize) -> Ending {
        match i {
            1 => Ending::Lf,
            2 => Ending::CrLf,
            3 => Ending::None,
            _ => Ending::Cr,
        }
    }
}

/// Old configs stored cr/lf booleans. Both false was the trap, so it becomes CR.
pub fn migrate_ending(cr: Option<bool>, lf: Option<bool>) -> Ending {
    match (cr.unwrap_or(true), lf.unwrap_or(false)) {
        (true, true) => Ending::CrLf,
        (false, true) => Ending::Lf,
        _ => Ending::Cr,
    }
}

/// Full-width digits and punctuation to ASCII.
pub fn normalize_number(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| match c {
            '\u{FF10}'..='\u{FF19}' => char::from_u32(c as u32 - 0xFF10 + '0' as u32).unwrap_or(c),
            '\u{FF0E}' | '\u{3002}' | '\u{FF0C}' | ',' => '.',
            _ => c,
        })
        .collect()
}

/// Empty -> 0. Invalid -> None. Clamped to 3600 s. Returns milliseconds.
pub fn parse_interval_ms(text: &str, unit: Unit) -> Option<u64> {
    let t = normalize_number(text);
    if t.is_empty() {
        return Some(0);
    }
    let v: f64 = match t.parse() {
        Ok(v) => v,
        Err(_) => return None,
    };
    if !v.is_finite() || v < 0.0 {
        return None;
    }
    let ms = match unit {
        Unit::Ms => v,
        Unit::S => v * 1000.0,
    };
    Some((ms.round() as u64).min(MAX_INTERVAL_MS))
}

/// Empty -> 0 (infinite). Invalid -> None.
pub fn parse_loop_count(text: &str) -> Option<u32> {
    let t = normalize_number(text);
    if t.is_empty() {
        return Some(0);
    }
    t.parse::<u32>().ok()
}

/// One-time unit migration for configs that do not yet have the ending key.
/// ms becomes s, keeping the number, only when the interval is <= 60.
pub fn migrate_unit(unit: &str, interval_text: &str) -> Unit {
    let is_ms = !(unit.eq_ignore_ascii_case("s") || unit == "秒");
    if !is_ms {
        return Unit::S;
    }
    let n: f64 = normalize_number(interval_text).parse().unwrap_or(0.0);
    if n <= 60.0 {
        Unit::S
    } else {
        Unit::Ms
    }
}

/// Split editor text into lines. A trailing line break does not add an empty line.
pub fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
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
    if !matches!(text.chars().last(), Some('\r') | Some('\n')) {
        lines.push(cur);
    }
    lines
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Bytes(Vec<u8>),
    Pause(u64),
}

/// Decode one line. Append the ending unless the decoded bytes already end in CR or LF.
pub fn decode_line(line: &str, ending: Ending) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for step in unescape_steps(line, false) {
        match step {
            SendStep::Bytes(b) => {
                if let Some(Piece::Bytes(prev)) = pieces.last_mut() {
                    prev.extend_from_slice(&b);
                } else {
                    pieces.push(Piece::Bytes(b));
                }
            }
            SendStep::PauseMs(ms) => pieces.push(Piece::Pause(ms)),
        }
    }
    let last_byte = pieces.iter().rev().find_map(|p| match p {
        Piece::Bytes(b) if !b.is_empty() => b.last().copied(),
        _ => None,
    });
    let already = matches!(last_byte, Some(b'\r') | Some(b'\n'));
    let end = ending.bytes();
    if !already && !end.is_empty() {
        if let Some(Piece::Bytes(prev)) = pieces.iter_mut().rev().find(|p| matches!(p, Piece::Bytes(_))) {
            prev.extend_from_slice(end);
        } else {
            pieces.push(Piece::Bytes(end.to_vec()));
        }
    }
    pieces
}

pub fn line_missing_ending(line: &str, ending: Ending) -> bool {
    if ending != Ending::None {
        return false;
    }
    let pieces = decode_line(line, ending);
    let last = pieces.iter().rev().find_map(|p| match p {
        Piece::Bytes(b) if !b.is_empty() => b.last().copied(),
        _ => None,
    });
    !matches!(last, Some(b'\r') | Some(b'\n'))
}

pub fn slice_utf16(buf: &[u16], a: u32, b: u32) -> Vec<u16> {
    let (s, e) = if a <= b { (a, b) } else { (b, a) };
    let s = (s as usize).min(buf.len());
    let e = (e as usize).min(buf.len());
    buf[s..e].to_vec()
}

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
    if !matches!(units.last(), Some(0x0d) | Some(0x0a)) {
        out.push((start, pos));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Batch,
    Lines,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Send(Vec<u8>),
    Wait(u64),
    Done,
}

#[derive(Debug, Clone)]
pub struct SendJob {
    pub tab_id: u64,
    pub lines: Vec<String>,
    pub ending: Ending,
    pub interval_ms: u64,
    pub looping: bool,
    pub loop_count: u32,
    pub mode: Mode,
    pub round: u32,
    pub line: usize,
    queue: Vec<Piece>,
    qi: usize,
    started: bool,
    pub finished_rounds: u32,
    pub sent_lines: usize,
    pub showing_line: usize,
    shown: (u32, usize),
}

impl SendJob {
    pub fn new(
        tab_id: u64,
        lines: Vec<String>,
        ending: Ending,
        interval_ms: u64,
        looping: bool,
        loop_count: u32,
        mode: Mode,
    ) -> Self {
        Self {
            tab_id,
            lines,
            ending,
            interval_ms,
            looping,
            loop_count,
            mode,
            round: 0,
            line: 0,
            queue: Vec::new(),
            qi: 0,
            started: false,
            finished_rounds: 0,
            sent_lines: 0,
            showing_line: 0,
            shown: (1, 1),
        }
    }

    pub fn has_pause(&self) -> bool {
        self.lines.iter().any(|l| {
            decode_line(l, self.ending)
                .iter()
                .any(|p| matches!(p, Piece::Pause(_)))
        })
    }

    pub fn progress(&self) -> (u32, usize, usize) {
        (self.shown.0, self.shown.1, self.lines.len())
    }

    fn round_gap(&self) -> u64 {
        if self.interval_ms == 0 {
            MIN_LOOP_GAP_MS
        } else {
            self.interval_ms
        }
    }

    fn more_rounds(&self) -> bool {
        self.looping && (self.loop_count == 0 || self.round + 1 < self.loop_count)
    }

    fn queue_batch(&mut self) {
        self.queue.clear();
        self.qi = 0;
        for line in &self.lines {
            for p in decode_line(line, self.ending) {
                match (self.queue.last_mut(), p) {
                    (Some(Piece::Bytes(prev)), Piece::Bytes(b)) => prev.extend_from_slice(&b),
                    (_, p) => self.queue.push(p),
                }
            }
        }
    }

    fn queue_line(&mut self) {
        self.queue.clear();
        self.qi = 0;
        if let Some(line) = self.lines.get(self.line) {
            self.queue = decode_line(line, self.ending);
        }
    }

    pub fn next(&mut self) -> Step {
        if self.lines.is_empty() {
            return Step::Done;
        }
        if !self.started {
            self.started = true;
            if self.mode == Mode::Batch {
                self.queue_batch();
            } else {
                self.queue_line();
            }
        }
        loop {
            if self.qi < self.queue.len() {
                let piece = self.queue[self.qi].clone();
                self.qi += 1;
                // Report what was last sent, not what is queued behind a wait.
                self.shown = (self.round + 1, if self.mode == Mode::Batch { self.lines.len() } else { self.line + 1 });
                self.showing_line = self.line;
                match piece {
                    Piece::Bytes(b) => {
                        if self.mode == Mode::Lines && self.qi == self.queue.len() {
                            self.sent_lines = self.line + 1;
                        }
                        if b.is_empty() {
                            continue;
                        }
                        return Step::Send(b);
                    }
                    Piece::Pause(ms) => return Step::Wait(ms.max(MIN_TIMER_MS)),
                }
            }
            if self.mode == Mode::Lines && self.line + 1 < self.lines.len() {
                self.line += 1;
                self.queue_line();
                if self.interval_ms > 0 {
                    return Step::Wait(self.interval_ms.max(MIN_TIMER_MS));
                }
                continue;
            }
            self.finished_rounds = self.round + 1;
            if self.more_rounds() {
                self.round += 1;
                self.line = 0;
                self.sent_lines = 0;
                if self.mode == Mode::Batch {
                    self.queue_batch();
                } else {
                    self.queue_line();
                }
                return Step::Wait(self.round_gap().max(MIN_TIMER_MS));
            }
            return Step::Done;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(job: &mut SendJob) -> Vec<Step> {
        let mut out = Vec::new();
        for _ in 0..200 {
            let s = job.next();
            let done = s == Step::Done;
            out.push(s);
            if done {
                break;
            }
        }
        out
    }

    fn bytes_of(steps: &[Step]) -> Vec<u8> {
        let mut b = Vec::new();
        for s in steps {
            if let Step::Send(x) = s {
                b.extend_from_slice(x);
            }
        }
        b
    }

    #[test]
    fn escape_newline_does_not_double_ending() {
        let p = decode_line("s v\\n", Ending::Cr);
        assert_eq!(p, vec![Piece::Bytes(b"s v\n".to_vec())]);
        let lines = split_lines("ddd\\n\nts\\n\nexit\\n\n");
        assert_eq!(lines, vec!["ddd\\n", "ts\\n", "exit\\n"]);
        let mut job = SendJob::new(1, lines, Ending::Cr, 0, false, 0, Mode::Batch);
        assert_eq!(bytes_of(&collect(&mut job)), b"ddd\nts\nexit\n");
    }

    #[test]
    fn default_cr_plain() {
        let mut job = SendJob::new(1, split_lines("a\nb"), Ending::Cr, 0, false, 0, Mode::Batch);
        assert_eq!(bytes_of(&collect(&mut job)), b"a\rb\r");
    }

    #[test]
    fn modes_match_when_interval_zero_no_loop() {
        let lines = split_lines("a\nb\nc");
        let mut b = SendJob::new(1, lines.clone(), Ending::CrLf, 0, false, 0, Mode::Batch);
        let mut l = SendJob::new(1, lines, Ending::CrLf, 0, false, 0, Mode::Lines);
        assert_eq!(bytes_of(&collect(&mut b)), bytes_of(&collect(&mut l)));
    }

    #[test]
    fn interval_honored_and_loop_floor_only_when_zero() {
        let mut j = SendJob::new(1, split_lines("a"), Ending::Cr, 2000, true, 2, Mode::Batch);
        let steps = collect(&mut j);
        assert!(steps.contains(&Step::Wait(2000)), "{steps:?}");
        let mut j = SendJob::new(1, split_lines("a"), Ending::Cr, 0, true, 2, Mode::Batch);
        let steps = collect(&mut j);
        assert!(steps.contains(&Step::Wait(100)), "{steps:?}");
        let mut j = SendJob::new(1, split_lines("a\nb"), Ending::Cr, 300, false, 0, Mode::Lines);
        let steps = collect(&mut j);
        assert!(steps.contains(&Step::Wait(300)), "{steps:?}");
    }

    #[test]
    fn progress_shows_last_sent() {
        let mut j = SendJob::new(1, split_lines("a\nb"), Ending::Cr, 300, true, 3, Mode::Lines);
        let mut seen = Vec::new();
        loop {
            match j.next() {
                Step::Wait(_) => seen.push(j.progress()),
                Step::Done => break,
                _ => {}
            }
        }
        assert_eq!(&seen[..3], &[(1, 1, 2), (1, 2, 2), (2, 1, 2)]);
    }

    #[test]
    fn pause_escape() {
        let p = decode_line("a\\pb", Ending::Cr);
        assert_eq!(
            p,
            vec![
                Piece::Bytes(b"a".to_vec()),
                Piece::Pause(1000),
                Piece::Bytes(b"b\r".to_vec())
            ]
        );
    }

    #[test]
    fn parsing_and_migration() {
        assert_eq!(parse_interval_ms("", Unit::S), Some(0));
        assert_eq!(parse_interval_ms("0.3", Unit::S), Some(300));
        assert_eq!(parse_interval_ms("２", Unit::S), Some(2000));
        assert_eq!(parse_interval_ms("x", Unit::S), None);
        assert_eq!(parse_loop_count(""), Some(0));
        assert_eq!(parse_loop_count("１０"), Some(10));
        assert_eq!(parse_loop_count("no"), None);
        assert_eq!(migrate_ending(Some(false), Some(false)), Ending::Cr);
        assert_eq!(migrate_ending(Some(true), Some(true)), Ending::CrLf);
        assert_eq!(migrate_unit("ms", "2"), Unit::S);
        assert_eq!(migrate_unit("ms", "100"), Unit::Ms);
        assert_eq!(migrate_unit("s", "2"), Unit::S);
    }

    #[test]
    fn trailing_selection_break_drops_empty_line() {
        assert_eq!(split_lines("ab\r\n"), vec!["ab"]);
        assert_eq!(split_lines("ab\r\n\r\n"), vec!["ab", ""]);
    }
}
