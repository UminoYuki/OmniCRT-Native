//! SecureCRT-style independent dockable & auto-hide pane layout math.
//!
//! Pure geometry and config persistence live here so every docking combination,
//! splitter clamp, flyout overlay, and right-dock coexistence case can be
//! unit-tested without Win32.

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneId {
    Sessions,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmdPanePos {
    /// Docked to the right of the Session Manager on the left side (default).
    BesideSessions,
    /// Stacked below the Session Manager in a shared left column.
    BelowSessions,
    /// Docked to the right edge of the main window (coexists with Notes/AI dock).
    RightEdge,
}

impl CmdPanePos {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BesideSessions => "beside",
            Self::BelowSessions => "below",
            Self::RightEdge => "right",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "below" => Self::BelowSessions,
            "right" => Self::RightEdge,
            _ => Self::BesideSessions,
        }
    }
}

/// Logical-pixel pane state persisted in `config.extra`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneConfig {
    pub session_pinned: bool,
    pub cmd_pinned: bool,
    pub cmd_visible: bool,
    pub cmd_pos: CmdPanePos,
    pub session_width: i32,
    pub cmd_width: i32,
    pub cmd_height: i32,
}

impl Default for PaneConfig {
    fn default() -> Self {
        Self {
            session_pinned: true,
            cmd_pinned: true,
            cmd_visible: true,
            cmd_pos: CmdPanePos::BesideSessions,
            session_width: 240,
            cmd_width: 240,
            cmd_height: 260,
        }
    }
}

impl PaneConfig {
    pub fn load_from_extra(extra: &Map<String, Value>) -> Self {
        let mut cfg = Self::default();
        if let Some(v) = extra.get("sessionPanePinned").and_then(|v| v.as_bool()) {
            cfg.session_pinned = v;
        }
        if let Some(v) = extra.get("cmdPanePinned").and_then(|v| v.as_bool()) {
            cfg.cmd_pinned = v;
        }
        if let Some(v) = extra.get("cmdPaneVisible").and_then(|v| v.as_bool()) {
            cfg.cmd_visible = v;
        }
        if let Some(s) = extra.get("cmdPanePos").and_then(|v| v.as_str()) {
            cfg.cmd_pos = CmdPanePos::from_str(s);
        }
        if let Some(w) = extra.get("sidebarWidth").and_then(|v| v.as_i64()) {
            cfg.session_width = (w as i32).clamp(160, 520);
        }
        if let Some(w) = extra.get("cmdPaneWidth").and_then(|v| v.as_i64()) {
            cfg.cmd_width = (w as i32).clamp(160, 520);
        }
        if let Some(h) = extra.get("cmdPaneHeight").and_then(|v| v.as_i64()) {
            cfg.cmd_height = (h as i32).clamp(120, 800);
        }
        cfg
    }

    pub fn save_to_extra(&self, extra: &mut Map<String, Value>) {
        extra.insert("sessionPanePinned".into(), Value::Bool(self.session_pinned));
        extra.insert("cmdPanePinned".into(), Value::Bool(self.cmd_pinned));
        extra.insert("cmdPaneVisible".into(), Value::Bool(self.cmd_visible));
        extra.insert("cmdPanePos".into(), Value::String(self.cmd_pos.as_str().into()));
        extra.insert("sidebarWidth".into(), Value::from(self.session_width));
        extra.insert("cmdPaneWidth".into(), Value::from(self.cmd_width));
        extra.insert("cmdPaneHeight".into(), Value::from(self.cmd_height));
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
    pub session_pinned: bool,
    pub cmd_visible: bool,
    pub cmd_pinned: bool,
    pub cmd_pos: CmdPanePos,
    pub session_width: i32,
    pub cmd_width: i32,
    pub cmd_height: i32,
    pub notes_or_ai_docked: bool,
    pub notes_dock_width: i32,
    pub flyout: Option<PaneId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneLayout {
    pub left_strip: Option<LayoutRect>,
    pub left_strip_tabs: Vec<PaneId>,
    pub right_strip: Option<LayoutRect>,
    pub right_strip_tabs: Vec<PaneId>,
    pub sess_pane: Option<LayoutRect>,
    pub sess_is_flyout: bool,
    pub cmd_pane: Option<LayoutRect>,
    pub cmd_is_flyout: bool,
    /// Vertical splitter on the right edge of the session pane (or shared stacked column).
    pub sess_split: Option<LayoutRect>,
    /// Vertical splitter for the command pane (right edge when on left, left edge when on right).
    pub cmd_split_v: Option<LayoutRect>,
    /// Horizontal splitter between stacked Session and Command panes.
    pub stack_split_h: Option<LayoutRect>,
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
    let hsplit_h = d(5);
    let min_pane_w = d(160);
    let min_term_w = d(180);

    let cmd_on_left = inp.cmd_pos != CmdPanePos::RightEdge;
    let cmd_on_right = inp.cmd_pos == CmdPanePos::RightEdge;

    let mut left_strip_tabs = Vec::new();
    let mut right_strip_tabs = Vec::new();

    if !inp.sidebar_collapsed {
        if !inp.session_pinned {
            left_strip_tabs.push(PaneId::Sessions);
        }
        if inp.cmd_visible && !inp.cmd_pinned && cmd_on_left {
            left_strip_tabs.push(PaneId::Commands);
        }
    }
    if inp.cmd_visible && !inp.cmd_pinned && cmd_on_right {
        right_strip_tabs.push(PaneId::Commands);
    }

    let left_strip = if left_strip_tabs.is_empty() {
        None
    } else {
        Some(LayoutRect::new(0, body_y, strip_w, body_y + body_h))
    };
    let right_strip = if right_strip_tabs.is_empty() {
        None
    } else {
        Some(LayoutRect::new(w - strip_w, body_y, w, body_y + body_h))
    };

    let left_origin = if left_strip.is_some() { strip_w } else { 0 };
    let mut right_edge = if right_strip.is_some() { w - strip_w } else { w };

    let mut sess_pane = None;
    let mut sess_is_flyout = false;
    let mut cmd_pane = None;
    let mut cmd_is_flyout = false;
    let mut sess_split = None;
    let mut cmd_split_v = None;
    let mut stack_split_h = None;

    // Reserve minimum room for center + optional right-docked Notes/AI + optional right-docked Cmd.
    let notes_reserve = if inp.notes_or_ai_docked {
        d(240) + d(6)
    } else {
        0
    };

    // 1. Right-docked Command Manager (when cmd_pos == RightEdge && cmd_visible && cmd_pinned).
    if inp.cmd_visible && inp.cmd_pinned && cmd_on_right {
        let left_min_reserve = if !inp.sidebar_collapsed && inp.session_pinned {
            min_pane_w + split_w
        } else {
            0
        };
        let avail_for_right_cmd =
            (right_edge - left_origin - left_min_reserve - min_term_w - notes_reserve - split_w)
                .max(min_pane_w);
        let cw = d(inp.cmd_width).clamp(min_pane_w, avail_for_right_cmd.min((w / 2).max(min_pane_w)));
        let cmd_left = (right_edge - cw).max(left_origin);
        cmd_pane = Some(LayoutRect::new(cmd_left, body_y, right_edge, body_y + body_h));
        cmd_split_v = Some(LayoutRect::new(
            (cmd_left - split_w).max(left_origin),
            body_y,
            cmd_left,
            body_y + body_h,
        ));
        right_edge = (cmd_left - split_w).max(left_origin);
    }

    // 2. Left-docked panes (hidden as a whole when sidebar_collapsed).
    let mut center_left = left_origin;
    if !inp.sidebar_collapsed {
        let max_left_total = (right_edge - left_origin - min_term_w - notes_reserve).max(min_pane_w);
        match inp.cmd_pos {
            CmdPanePos::BesideSessions => {
                let both_docked = inp.session_pinned && inp.cmd_visible && inp.cmd_pinned;
                let mut x = left_origin;
                if inp.session_pinned {
                    let max_sw = if both_docked {
                        (max_left_total - min_pane_w - split_w * 2).max(min_pane_w)
                    } else {
                        (max_left_total - split_w).max(min_pane_w)
                    };
                    let sw = d(inp.session_width).clamp(min_pane_w, max_sw.min((w / 2).max(min_pane_w)));
                    sess_pane = Some(LayoutRect::new(x, body_y, x + sw, body_y + body_h));
                    sess_split = Some(LayoutRect::new(x + sw, body_y, x + sw + split_w, body_y + body_h));
                    x += sw + split_w;
                }
                if inp.cmd_visible && inp.cmd_pinned {
                    let max_cw = (right_edge - x - min_term_w - notes_reserve - split_w).max(min_pane_w);
                    let cw = d(inp.cmd_width).clamp(min_pane_w, max_cw.min((w / 2).max(min_pane_w)));
                    cmd_pane = Some(LayoutRect::new(x, body_y, x + cw, body_y + body_h));
                    cmd_split_v = Some(LayoutRect::new(x + cw, body_y, x + cw + split_w, body_y + body_h));
                    x += cw + split_w;
                }
                center_left = x;
            }
            CmdPanePos::BelowSessions => {
                if inp.session_pinned && inp.cmd_visible && inp.cmd_pinned {
                    let max_col = (max_left_total - split_w).max(min_pane_w);
                    let col_w = d(inp.session_width).clamp(min_pane_w, max_col.min((w / 2).max(min_pane_w)));
                    let min_h = d(100);
                    let max_ch = (body_h - hsplit_h - min_h).max(min_h);
                    let ch = d(inp.cmd_height).clamp(min_h, max_ch);
                    let sh = (body_h - hsplit_h - ch).max(d(60));
                    sess_pane = Some(LayoutRect::new(left_origin, body_y, left_origin + col_w, body_y + sh));
                    stack_split_h = Some(LayoutRect::new(
                        left_origin,
                        body_y + sh,
                        left_origin + col_w,
                        body_y + sh + hsplit_h,
                    ));
                    cmd_pane = Some(LayoutRect::new(
                        left_origin,
                        body_y + sh + hsplit_h,
                        left_origin + col_w,
                        body_y + body_h,
                    ));
                    sess_split = Some(LayoutRect::new(
                        left_origin + col_w,
                        body_y,
                        left_origin + col_w + split_w,
                        body_y + body_h,
                    ));
                    center_left = left_origin + col_w + split_w;
                } else if inp.session_pinned {
                    let max_sw = (max_left_total - split_w).max(min_pane_w);
                    let sw = d(inp.session_width).clamp(min_pane_w, max_sw.min((w / 2).max(min_pane_w)));
                    sess_pane = Some(LayoutRect::new(left_origin, body_y, left_origin + sw, body_y + body_h));
                    sess_split = Some(LayoutRect::new(
                        left_origin + sw,
                        body_y,
                        left_origin + sw + split_w,
                        body_y + body_h,
                    ));
                    center_left = left_origin + sw + split_w;
                } else if inp.cmd_visible && inp.cmd_pinned {
                    let max_cw = (max_left_total - split_w).max(min_pane_w);
                    let cw = d(inp.cmd_width).clamp(min_pane_w, max_cw.min((w / 2).max(min_pane_w)));
                    cmd_pane = Some(LayoutRect::new(left_origin, body_y, left_origin + cw, body_y + body_h));
                    cmd_split_v = Some(LayoutRect::new(
                        left_origin + cw,
                        body_y,
                        left_origin + cw + split_w,
                        body_y + body_h,
                    ));
                    center_left = left_origin + cw + split_w;
                }
            }
            CmdPanePos::RightEdge => {
                if inp.session_pinned {
                    let max_sw = (max_left_total - split_w).max(min_pane_w);
                    let sw = d(inp.session_width).clamp(min_pane_w, max_sw.min((w / 2).max(min_pane_w)));
                    sess_pane = Some(LayoutRect::new(left_origin, body_y, left_origin + sw, body_y + body_h));
                    sess_split = Some(LayoutRect::new(
                        left_origin + sw,
                        body_y,
                        left_origin + sw + split_w,
                        body_y + body_h,
                    ));
                    center_left = left_origin + sw + split_w;
                }
            }
        }
    }

    // 3. Flyout overlays (do NOT affect center_left / center_right / terminal size!).
    match inp.flyout {
        Some(PaneId::Sessions) if !inp.sidebar_collapsed && !inp.session_pinned => {
            let fw = d(inp.session_width).clamp(d(180), ((w - strip_w) / 2).max(d(180)));
            let left = strip_w;
            let right = (left + fw).min(w);
            sess_pane = Some(LayoutRect::new(left, body_y, right, body_y + body_h));
            sess_is_flyout = true;
        }
        Some(PaneId::Commands) if inp.cmd_visible && !inp.cmd_pinned => {
            if cmd_on_right {
                let fw = d(inp.cmd_width).clamp(d(180), ((w - strip_w) / 2).max(d(180)));
                let right = (w - strip_w).max(0);
                let left = (right - fw).max(0);
                cmd_pane = Some(LayoutRect::new(left, body_y, right, body_y + body_h));
                cmd_is_flyout = true;
            } else if !inp.sidebar_collapsed {
                let fw = d(inp.cmd_width).clamp(d(180), ((w - strip_w) / 2).max(d(180)));
                let left = strip_w;
                let right = (left + fw).min(w);
                cmd_pane = Some(LayoutRect::new(left, body_y, right, body_y + body_h));
                cmd_is_flyout = true;
            }
        }
        _ => {}
    }

    // 4. Center region: Terminal + Tabbar + optional Notes/AI right dock.
    let center_right = right_edge.max(center_left + 1);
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
        right_strip,
        right_strip_tabs,
        sess_pane,
        sess_is_flyout,
        cmd_pane,
        cmd_is_flyout,
        sess_split,
        cmd_split_v,
        stack_split_h,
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
            session_pinned: true,
            cmd_visible: true,
            cmd_pinned: true,
            cmd_pos: CmdPanePos::BesideSessions,
            session_width: 240,
            cmd_width: 240,
            cmd_height: 260,
            notes_or_ai_docked: false,
            notes_dock_width: 340,
            flyout: None,
        }
    }

    #[test]
    fn default_both_pinned_side_by_side() {
        let lay = compute_layout(&base_input());
        assert!(lay.left_strip.is_none());
        assert!(lay.right_strip.is_none());
        assert_eq!(lay.sess_pane, Some(LayoutRect::new(0, 36, 240, 736)));
        assert_eq!(lay.sess_split, Some(LayoutRect::new(240, 36, 244, 736)));
        assert_eq!(lay.cmd_pane, Some(LayoutRect::new(244, 36, 484, 736)));
        assert_eq!(lay.cmd_split_v, Some(LayoutRect::new(484, 36, 488, 736)));
        assert!(lay.stack_split_h.is_none());
        assert_eq!(lay.center_left, 488);
        assert_eq!(lay.center_right, 1280);
        assert_eq!(lay.term_w, 1280 - 488);
        assert!(!lay.sess_is_flyout && !lay.cmd_is_flyout);
    }

    #[test]
    fn session_unpinned_cmd_pinned_matches_securecrt_screenshot() {
        let mut inp = base_input();
        inp.session_pinned = false;
        let lay = compute_layout(&inp);
        assert_eq!(lay.left_strip, Some(LayoutRect::new(0, 36, 24, 736)));
        assert_eq!(lay.left_strip_tabs, vec![PaneId::Sessions]);
        assert!(lay.sess_pane.is_none());
        assert!(lay.sess_split.is_none());
        assert_eq!(lay.cmd_pane, Some(LayoutRect::new(24, 36, 264, 736)));
        assert_eq!(lay.cmd_split_v, Some(LayoutRect::new(264, 36, 268, 736)));
        assert_eq!(lay.center_left, 268);

        // Hover/click Sessions tab -> flyout overlays without resizing terminal!
        inp.flyout = Some(PaneId::Sessions);
        let lay_fly = compute_layout(&inp);
        assert_eq!(lay_fly.center_left, lay.center_left);
        assert_eq!(lay_fly.term_w, lay.term_w);
        assert!(lay_fly.sess_is_flyout);
        assert_eq!(lay_fly.sess_pane, Some(LayoutRect::new(24, 36, 264, 736)));
        assert_eq!(lay_fly.cmd_pane, lay.cmd_pane);
    }

    #[test]
    fn stacked_below_sessions_has_horizontal_splitter() {
        let mut inp = base_input();
        inp.cmd_pos = CmdPanePos::BelowSessions;
        let lay = compute_layout(&inp);
        assert!(lay.left_strip.is_none());
        assert_eq!(lay.center_left, 244);
        assert_eq!(lay.sess_pane, Some(LayoutRect::new(0, 36, 240, 471)));
        assert_eq!(lay.stack_split_h, Some(LayoutRect::new(0, 471, 240, 476)));
        assert_eq!(lay.cmd_pane, Some(LayoutRect::new(0, 476, 240, 736)));
        assert_eq!(lay.sess_split, Some(LayoutRect::new(240, 36, 244, 736)));
        assert!(lay.cmd_split_v.is_none());
    }

    #[test]
    fn right_dock_coexists_with_notes_or_ai_dock() {
        let mut inp = base_input();
        inp.cmd_pos = CmdPanePos::RightEdge;
        inp.notes_or_ai_docked = true;
        let lay = compute_layout(&inp);
        assert_eq!(lay.sess_pane, Some(LayoutRect::new(0, 36, 240, 736)));
        assert_eq!(lay.center_left, 244);
        assert_eq!(lay.cmd_pane, Some(LayoutRect::new(1040, 36, 1280, 736)));
        assert_eq!(lay.cmd_split_v, Some(LayoutRect::new(1036, 36, 1040, 736)));
        assert_eq!(lay.center_right, 1036);
        assert_eq!(lay.notes_dock_w, 340);
        assert_eq!(lay.notes_dock_x + lay.notes_dock_w, 1036);
        assert_eq!(lay.term_w, 1036 - 244 - 340 - 6);
    }

    #[test]
    fn right_edge_unpinned_uses_right_strip_and_flyout() {
        let mut inp = base_input();
        inp.cmd_pos = CmdPanePos::RightEdge;
        inp.cmd_pinned = false;
        let lay = compute_layout(&inp);
        assert!(lay.left_strip.is_none());
        assert_eq!(lay.right_strip, Some(LayoutRect::new(1256, 36, 1280, 736)));
        assert_eq!(lay.right_strip_tabs, vec![PaneId::Commands]);
        assert!(lay.cmd_pane.is_none());
        assert_eq!(lay.center_right, 1256);

        inp.flyout = Some(PaneId::Commands);
        let lay_fly = compute_layout(&inp);
        assert_eq!(lay_fly.term_w, lay.term_w);
        assert!(lay_fly.cmd_is_flyout);
        assert_eq!(lay_fly.cmd_pane, Some(LayoutRect::new(1016, 36, 1256, 736)));
    }

    #[test]
    fn sidebar_collapsed_hides_left_area_but_keeps_right_cmd_pane() {
        let mut inp = base_input();
        inp.sidebar_collapsed = true;
        inp.cmd_pos = CmdPanePos::BesideSessions;
        let lay_left = compute_layout(&inp);
        assert!(lay_left.left_strip.is_none());
        assert!(lay_left.sess_pane.is_none());
        assert!(lay_left.cmd_pane.is_none());
        assert_eq!(lay_left.center_left, 0);

        inp.cmd_pos = CmdPanePos::RightEdge;
        let lay_right = compute_layout(&inp);
        assert!(lay_right.sess_pane.is_none());
        assert_eq!(lay_right.center_left, 0);
        assert_eq!(lay_right.cmd_pane, Some(LayoutRect::new(1040, 36, 1280, 736)));
    }

    #[test]
    fn config_roundtrip_defaults_and_clamping() {
        let empty = Map::new();
        let def = PaneConfig::load_from_extra(&empty);
        assert_eq!(def, PaneConfig::default());
        assert!(def.session_pinned && def.cmd_pinned && def.cmd_visible);
        assert_eq!(def.cmd_pos, CmdPanePos::BesideSessions);

        let mut extra = Map::new();
        let custom = PaneConfig {
            session_pinned: false,
            cmd_pinned: true,
            cmd_visible: false,
            cmd_pos: CmdPanePos::RightEdge,
            session_width: 300,
            cmd_width: 280,
            cmd_height: 310,
        };
        custom.save_to_extra(&mut extra);
        assert_eq!(PaneConfig::load_from_extra(&extra), custom);
    }
}
