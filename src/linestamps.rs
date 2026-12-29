//! Per-line arrival timestamps for the on-screen `[HH:mm:ss.SSS]` prefix.
//!
//! Lines are addressed by an absolute index: `scrolled` (lines that have left
//! the top of the live screen) plus the live screen row. A stamp is written
//! the first time output lands on a line and never changes afterwards.

use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct LineStamps {
    base: u64,
    scrolled: u64,
    stamps: VecDeque<Option<String>>,
    cap: usize,
}

impl LineStamps {
    pub fn new(cap: usize) -> Self {
        Self {
            base: 0,
            scrolled: 0,
            stamps: VecDeque::new(),
            cap: cap.max(64),
        }
    }

    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap.max(64);
        self.trim();
    }

    pub fn scrolled(&self) -> u64 {
        self.scrolled
    }

    pub fn add_scrolled(&mut self, n: u64) {
        self.scrolled += n;
        self.trim();
    }

    /// Stamp the live-screen row if it has no stamp yet.
    pub fn mark(&mut self, row: u16, now: &str) {
        let abs = self.scrolled + row as u64;
        if abs < self.base {
            return;
        }
        let idx = (abs - self.base) as usize;
        while self.stamps.len() <= idx {
            self.stamps.push_back(None);
        }
        if self.stamps[idx].is_none() {
            self.stamps[idx] = Some(now.to_string());
        }
        self.trim();
    }

    /// Forget stamps from live row `from_row` downward (screen was erased).
    pub fn clear_live(&mut self, from_row: u16) {
        let abs = self.scrolled + from_row as u64;
        let start = abs.saturating_sub(self.base) as usize;
        if start < self.stamps.len() {
            self.stamps.truncate(start);
        }
    }

    /// Stamp for a visible row while the view is scrolled back by `offset` lines.
    pub fn for_view(&self, offset: usize, row: u16) -> Option<&str> {
        let abs = (self.scrolled + row as u64).checked_sub(offset as u64)?;
        if abs < self.base {
            return None;
        }
        self.stamps
            .get((abs - self.base) as usize)
            .and_then(|s| s.as_deref())
    }

    fn trim(&mut self) {
        while self.stamps.len() > self.cap {
            self.stamps.pop_front();
            self.base += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_is_fixed_after_first_mark() {
        let mut s = LineStamps::new(100);
        s.mark(0, "10:00:00.000");
        s.mark(0, "10:00:05.000");
        assert_eq!(s.for_view(0, 0), Some("10:00:00.000"));
        assert_eq!(s.for_view(0, 1), None);
    }

    #[test]
    fn scrolling_moves_stamps_up() {
        let mut s = LineStamps::new(100);
        s.mark(0, "a");
        s.mark(1, "b");
        s.add_scrolled(1);
        assert_eq!(s.for_view(0, 0), Some("b"));
        s.mark(1, "c");
        assert_eq!(s.for_view(0, 1), Some("c"));
        // scrolled back one line shows the old top line again
        assert_eq!(s.for_view(1, 0), Some("a"));
        assert_eq!(s.for_view(1, 1), Some("b"));
    }

    #[test]
    fn cap_drops_oldest() {
        let mut s = LineStamps::new(64);
        for i in 0..200u32 {
            s.mark(0, &i.to_string());
            s.add_scrolled(1);
        }
        assert!(s.stamps.len() <= 64);
        assert_eq!(s.for_view(1, 0), Some("199"));
        assert_eq!(s.for_view(150, 0), None);
    }
}
