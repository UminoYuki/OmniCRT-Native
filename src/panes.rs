//! SecureCRT-style single left column with one pinned pane and auto-hide tabs.
//!
//! Pure geometry and config persistence live here so the column, the edge
//! strip, the flyout overlay, and splitter clamping can be unit-tested
//! without Win32.
//!
//! Rules (v0.5.3):
//! - Exactly one left column; at most one pane is pinned in it.
//! - Default: 命令管理 pinned, 会话管理 auto-hidden as a vertical tab.
//! - A flyout covers the same column area (full height, shared width).
//! - Pinning the flyout swaps it into the column; unpinning the pinned pane
//!   leaves both panes as vertical tabs.
//! - Hiding 命令管理 puts 会话管理 back into the column.

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneId {
    Sessions,
    Commands,
}

impl PaneId {
    pub fn other(self) -> Self {
        match self {
            Self::Sessions => Self::Commands,
            Self::Commands => Self::Sessions,
        }
    }
}

/// Which pane, if any, is pinned in the single left column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarPinned {
    #[default]
    Commands,
    Sessions,
    None,
}

impl SidebarPinned {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Commands => "commands",
            Self::Sessions => "sessions",
            Self::None => "none",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "sessions" => Self::Sessions,
            "none" => Self::None,
            _ => Self::Commands,
        }
    }

    pub fn pane(self) -> Option<PaneId> {
        match self {
            Self::Commands => Some(PaneId::Commands),
            Self::Sessions => Some(PaneId::Sessions),
            Self::None => None,
        }
    }
}

pub const MIN_WIDTH: i32 = 160;
pub const MAX_WIDTH: i32 = 520;
pub const DEFAULT_WIDTH: i32 = 240;

/// Logical-pixel pane state persisted in `config.extra`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneConfig {
    pub pinned: SidebarPinned,
    pub cmd_visible: bool,
    /// Shared column width (`sidebarWidth`).
    pub width: i32,
}

impl Default for PaneConfig {
    fn default() -> Self {
        Self {
            pinned: SidebarPinned::Commands,
            cmd_visible: true,
            width: DEFAULT_WIDTH,
        }
    }
}

pub const KEY_PINNED: &str = "sidebarPinned";
pub const KEY_CMD_VISIBLE: &str = "commandManagerVisible";

impl PaneConfig {
    /// v0.5.2 keys (`sessionPanePinned`, `cmdPanePinned`, `cmdPanePos`,
    /// `cmdPaneWidth`, `cmdPaneHeight`, `cmdPaneVisible`) are deliberately
    /// ignored so existing users land on the new single-column default.
    pub fn load_from_extra(extra: &Map<String, Value>) -> Self {
        let mut cfg = Self::default();
        if let Some(s) = extra.get(KEY_PINNED).and_then(|v| v.as_str()) {
            cfg.pinned = SidebarPinned::from_str(s);
        }
        if let Some(v) = extra.get(KEY_CMD_VISIBLE).and_then(|v| v.as_bool()) {
            cfg.cmd_visible = v;
        }
        if let Some(w) = extra.get("sidebarWidth").and_then(|v| v.as_i64()) {
            cfg.width = (w as i32).clamp(MIN_WIDTH, MAX_WIDTH);
        }
        if !cfg.cmd_visible {
            cfg.pinned = SidebarPinned::Sessions;
        }
        cfg
    }

    pub fn save_to_extra(&self, extra: &mut Map<String, Value>) {
        extra.insert(KEY_PINNED.into(), Value::String(self.pinned.as_str().into()));
        extra.insert(KEY_CMD_VISIBLE.into(), Value::Bool(self.cmd_visible));
        extra.insert("sidebarWidth".into(), Value::from(self.width));
        for stale in [
            "sessionPanePinned",
            "cmdPanePinned",
            "cmdPanePos",
            "cmdPaneWidth",
            "cmdPaneHeight",
            "cmdPaneVisible",
        ] {
            extra.remove(stale);
        }
    }

    /// Pane pinned in the column, if any. A hidden command manager always
    /// leaves 会话管理 in the column.
    pub fn column_pane(&self) -> Option<PaneId> {
        if !self.cmd_visible {
            return Some(PaneId::Sessions);
        }
        self.pinned.pane()
    }

    pub fn is_pinned(&self, pane: PaneId) -> bool {
        self.column_pane() == Some(pane)
    }

    /// Auto-hide tabs on the left edge, top to bottom.
    pub fn strip_tabs(&self) -> Vec<PaneId> {
        let col = self.column_pane();
        let mut tabs = Vec::new();
        if col != Some(PaneId::Sessions) {
            tabs.push(PaneId::Sessions);
        }
        if self.cmd_visible && col != Some(PaneId::Commands) {
            tabs.push(PaneId::Commands);
        }
        tabs
    }

    pub fn is_auto_hidden(&self, pane: PaneId) -> bool {
        self.strip_tabs().contains(&pane)
    }

    /// Pushpin clicked on `pane`: a pinned pane unpins (both become tabs);
    /// a flyout pane takes the column and the other becomes a tab.
    pub fn toggle_pin(&mut self, pane: PaneId) {
        if !self.cmd_visible {
            // Only 会话管理 is shown; nothing to swap with.
            return;
        }
        if self.is_pinned(pane) {
            self.pinned = SidebarPinned::None;
        } else {
            self.pinned = match pane {
                PaneId::Sessions => SidebarPinned::Sessions,
                PaneId::Commands => SidebarPinned::Commands,
            };
        }
    }

    /// View menu toggle of 命令管理. Hiding puts 会话管理 back in the column.
    /// Returns true when the command manager was just shown again.
    pub fn toggle_cmd_visible(&mut self) -> bool {
        if self.cmd_visible {
            self.cmd_visible = false;
            self.pinned = SidebarPinned::Sessions;
            false
        } else {
            self.cmd_visible = true;
            true
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LayoutRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl LayoutRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutInput {
    pub width: i32,
    pub body_y: i32,
    pub body_h: i32,
    pub tab_h: i32,
    pub dpi: u32,
    pub sidebar_collapsed: bool,
    pub pinned: SidebarPinned,
    pub cmd_visible: bool,
    /// Shared logical column width.
    pub pane_width: i32,
    pub notes_or_ai_docked: bool,
    pub notes_dock_width: i32,
    pub flyout: Option<PaneId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneLayout {
    pub left_strip: Option<LayoutRect>,
    pub left_strip_tabs: Vec<PaneId>,
    pub sess_pane: Option<LayoutRect>,
    pub sess_is_flyout: bool,
    pub cmd_pane: Option<LayoutRect>,
    pub cmd_is_flyout: bool,
    /// The single vertical splitter on the right edge of the column.
    pub split: Option<LayoutRect>,
    /// Horizontal span of the center area (terminal + tabbar + bottom cmd bar + Notes/AI dock).
    pub center_left: i32,
    pub center_right: i32,
    /// Terminal + tabbar width inside `center_left..center_right`.
    pub term_w: i32,
    pub notes_split: Option<LayoutRect>,
    pub notes_dock_x: i32,
    pub notes_dock_w: i32,
}

fn dp(dpi: u32, v: i32) -> i32 {
    (v * dpi.max(96) as i32 + 48) / 96
}

pub fn compute_layout(inp: &LayoutInput) -> PaneLayout {
    let d = |v: i32| dp(inp.dpi, v);
    let w = inp.width.max(1);
    let body_y = inp.body_y;
    let body_h = inp.body_h.max(d(40));
    let strip_w = d(24);
    let split_w = d(4);
    let min_pane_w = d(MIN_WIDTH);
    let min_term_w = d(180);

    let cfg = PaneConfig {
        pinned: inp.pinned,
        cmd_visible: inp.cmd_visible,
        width: inp.pane_width,
    };

    let left_strip_tabs = if inp.sidebar_collapsed {
        Vec::new()
    } else {
        cfg.strip_tabs()
    };
    let left_strip = if left_strip_tabs.is_empty() {
        None
    } else {
        Some(LayoutRect::new(0, body_y, strip_w, body_y + body_h))
    };
    let left_origin = if left_strip.is_some() { strip_w } else { 0 };

    let notes_reserve = if inp.notes_or_ai_docked {
        d(240) + d(6)
    } else {
        0
    };

    let mut sess_pane = None;
    let mut sess_is_flyout = false;
    let mut cmd_pane = None;
    let mut cmd_is_flyout = false;
    let mut split = None;
    let mut center_left = left_origin;
    let mut col_w = 0;

    // 1. The single docked column.
    let column = if inp.sidebar_collapsed {
        None
    } else {
        cfg.column_pane()
    };
    if let Some(pane) = column {
        let max_col = (w - left_origin - min_term_w - notes_reserve - split_w).max(min_pane_w);
        col_w = d(inp.pane_width).clamp(min_pane_w, max_col.min((w / 2).max(min_pane_w)));
        let rect = LayoutRect::new(left_origin, body_y, left_origin + col_w, body_y + body_h);
        match pane {
            PaneId::Sessions => sess_pane = Some(rect),
            PaneId::Commands => cmd_pane = Some(rect),
        }
        split = Some(LayoutRect::new(
            left_origin + col_w,
            body_y,
            left_origin + col_w + split_w,
            body_y + body_h,
        ));
        center_left = left_origin + col_w + split_w;
    }

    // 2. Flyout overlay: same area as the column (full height, shared width);
    //    never moves the terminal.
    if let Some(pane) = inp.flyout {
        if !inp.sidebar_collapsed && cfg.is_auto_hidden(pane) {
            let fw = if column.is_some() {
                col_w
            } else {
                d(inp.pane_width).clamp(min_pane_w, ((w - left_origin) / 2).max(min_pane_w))
            };
            let right = (left_origin + fw).min(w);
            let rect = LayoutRect::new(left_origin, body_y, right, body_y + body_h);
            match pane {
                PaneId::Sessions => {
                    sess_pane = Some(rect);
                    sess_is_flyout = true;
                }
                PaneId::Commands => {
                    cmd_pane = Some(rect);
                    cmd_is_flyout = true;
                }
            }
        }
    }

    // 3. Center region: Terminal + Tabbar + optional Notes/AI right dock.
    let center_right = w.max(center_left + 1);
    let center_w = (center_right - center_left).max(1);
    let notes_split_w = if inp.notes_or_ai_docked { d(6) } else { 0 };
    let notes_dock_w = if inp.notes_or_ai_docked {
        let max_dock = (center_w - notes_split_w - d(160)).max(d(240));
        d(inp.notes_dock_width).clamp(d(240), max_dock)
    } else {
        0
    };
    let term_w = (center_w - notes_split_w - notes_dock_w).max(1);
    let notes_dock_x = center_left + term_w + notes_split_w;
    let notes_split = if inp.notes_or_ai_docked {
        Some(LayoutRect::new(
            center_left + term_w,
            body_y,
            center_left + term_w + notes_split_w,
            body_y + body_h,
        ))
    } else {
        None
    };

    PaneLayout {
        left_strip,
        left_strip_tabs,
        sess_pane,
        sess_is_flyout,
        cmd_pane,
        cmd_is_flyout,
        split,
        center_left,
        center_right,
        term_w,
        notes_split,
        notes_dock_x,
        notes_dock_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> LayoutInput {
        LayoutInput {
            width: 1280,
            body_y: 36,
            body_h: 700,
            tab_h: 28,
            dpi: 96,
            sidebar_collapsed: false,
            pinned: SidebarPinned::Commands,
            cmd_visible: true,
            pane_width: 240,
            notes_or_ai_docked: false,
            notes_dock_width: 340,
            flyout: None,
        }
    }

    #[test]
    fn default_commands_pinned_sessions_auto_hidden_on_left_edge() {
        let lay = compute_layout(&base_input());
        assert_eq!(lay.left_strip, Some(LayoutRect::new(0, 36, 24, 736)));
        assert_eq!(lay.left_strip_tabs, vec![PaneId::Sessions]);
        assert!(lay.sess_pane.is_none());
        assert_eq!(lay.cmd_pane, Some(LayoutRect::new(24, 36, 264, 736)));
        assert_eq!(lay.split, Some(LayoutRect::new(264, 36, 268, 736)));
        assert_eq!(lay.center_left, 268);
        assert_eq!(lay.term_w, 1280 - 268);
        assert!(!lay.cmd_is_flyout && !lay.sess_is_flyout);
    }

    #[test]
    fn session_flyout_covers_same_column_area() {
        let mut inp = base_input();
        let docked = compute_layout(&inp);
        inp.flyout = Some(PaneId::Sessions);
        let lay = compute_layout(&inp);
        assert!(lay.sess_is_flyout);
        assert_eq!(lay.sess_pane, docked.cmd_pane);
        assert_eq!(lay.cmd_pane, docked.cmd_pane);
        assert_eq!(lay.center_left, docked.center_left);
        assert_eq!(lay.term_w, docked.term_w);
    }

    #[test]
    fn flyout_of_pinned_pane_is_ignored() {
        let mut inp = base_input();
        inp.flyout = Some(PaneId::Commands);
        let lay = compute_layout(&inp);
        assert!(!lay.cmd_is_flyout);
        assert!(lay.sess_pane.is_none());
    }

    #[test]
    fn pinning_flyout_swaps_and_unpinning_leaves_both_tabs() {
        let mut cfg = PaneConfig::default();
        assert!(cfg.is_pinned(PaneId::Commands));
        cfg.toggle_pin(PaneId::Sessions);
        assert!(cfg.is_pinned(PaneId::Sessions));
        assert_eq!(cfg.strip_tabs(), vec![PaneId::Commands]);

        let mut inp = base_input();
        inp.pinned = cfg.pinned;
        let lay = compute_layout(&inp);
        assert_eq!(lay.sess_pane, Some(LayoutRect::new(24, 36, 264, 736)));
        assert!(lay.cmd_pane.is_none());
        inp.flyout = Some(PaneId::Commands);
        let fly = compute_layout(&inp);
        assert!(fly.cmd_is_flyout);
        assert_eq!(fly.cmd_pane, lay.sess_pane);

        cfg.toggle_pin(PaneId::Sessions);
        assert_eq!(cfg.pinned, SidebarPinned::None);
        assert_eq!(cfg.strip_tabs(), vec![PaneId::Sessions, PaneId::Commands]);
        inp.pinned = cfg.pinned;
        inp.flyout = None;
        let none = compute_layout(&inp);
        assert_eq!(none.left_strip, Some(LayoutRect::new(0, 36, 24, 736)));
        assert!(none.sess_pane.is_none() && none.cmd_pane.is_none());
        assert!(none.split.is_none());
        assert_eq!(none.center_left, 24);

        inp.flyout = Some(PaneId::Commands);
        let fly = compute_layout(&inp);
        assert!(fly.cmd_is_flyout);
        assert_eq!(fly.cmd_pane, Some(LayoutRect::new(24, 36, 264, 736)));
        assert_eq!(fly.center_left, 24);
    }

    #[test]
    fn hiding_command_manager_puts_sessions_in_column() {
        let mut cfg = PaneConfig::default();
        cfg.toggle_pin(PaneId::Commands); // none pinned
        assert!(!cfg.toggle_cmd_visible());
        assert!(!cfg.cmd_visible);
        assert_eq!(cfg.column_pane(), Some(PaneId::Sessions));
        assert!(cfg.strip_tabs().is_empty());

        let mut inp = base_input();
        inp.cmd_visible = false;
        inp.pinned = SidebarPinned::None;
        inp.flyout = Some(PaneId::Commands);
        let lay = compute_layout(&inp);
        assert!(lay.left_strip.is_none());
        assert_eq!(lay.sess_pane, Some(LayoutRect::new(0, 36, 240, 736)));
        assert!(lay.cmd_pane.is_none());
        assert_eq!(lay.center_left, 244);

        assert!(cfg.toggle_cmd_visible());
        assert!(cfg.cmd_visible);
    }

    #[test]
    fn sidebar_collapsed_hides_everything_on_the_left() {
        let mut inp = base_input();
        inp.sidebar_collapsed = true;
        inp.flyout = Some(PaneId::Sessions);
        let lay = compute_layout(&inp);
        assert!(lay.left_strip.is_none());
        assert!(lay.sess_pane.is_none());
        assert!(lay.cmd_pane.is_none());
        assert!(lay.split.is_none());
        assert_eq!(lay.center_left, 0);
    }

    #[test]
    fn notes_dock_shares_center_with_terminal() {
        let mut inp = base_input();
        inp.notes_or_ai_docked = true;
        let lay = compute_layout(&inp);
        assert_eq!(lay.center_left, 268);
        assert_eq!(lay.notes_dock_w, 340);
        assert_eq!(lay.notes_dock_x + lay.notes_dock_w, 1280);
        assert_eq!(lay.term_w, 1280 - 268 - 340 - 6);
    }

    #[test]
    fn stale_v052_keys_are_ignored_and_new_state_roundtrips() {
        let mut extra = Map::new();
        extra.insert("sessionPanePinned".into(), Value::Bool(true));
        extra.insert("cmdPanePinned".into(), Value::Bool(true));
        extra.insert("cmdPanePos".into(), Value::String("beside".into()));
        extra.insert("cmdPaneVisible".into(), Value::Bool(false));
        extra.insert("cmdPaneWidth".into(), Value::from(300));
        extra.insert("sidebarWidth".into(), Value::from(300));
        let cfg = PaneConfig::load_from_extra(&extra);
        assert_eq!(cfg, PaneConfig { width: 300, ..PaneConfig::default() });

        let custom = PaneConfig {
            pinned: SidebarPinned::None,
            cmd_visible: true,
            width: 280,
        };
        custom.save_to_extra(&mut extra);
        assert!(!extra.contains_key("cmdPanePos"));
        assert!(!extra.contains_key("sessionPanePinned"));
        assert_eq!(extra.get(KEY_PINNED).and_then(|v| v.as_str()), Some("none"));
        assert_eq!(PaneConfig::load_from_extra(&extra), custom);

        extra.insert("sidebarWidth".into(), Value::from(5000));
        assert_eq!(PaneConfig::load_from_extra(&extra).width, MAX_WIDTH);
        assert_eq!(PaneConfig::load_from_extra(&Map::new()), PaneConfig::default());
    }
}
