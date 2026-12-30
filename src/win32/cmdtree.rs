//! Owner-drawn unified sidebar tree (sessions on top, Command Manager below),
//! themed hover tooltip, and shared filter-box keyboard subclass.

use super::chrome::mix;
use super::*;
use omnicrt_native::cmdmgr::{
    set_folder_expanded, toggle_folder_expanded, CommandAction, DropTarget,
};
use omnicrt_native::sidebar::{UnifiedRow, UnifiedRowKind, CMD_ROOT_KEY};
use omnicrt_native::theme::{theme_by_id, Rgb};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const CMD_TREE_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTCmdTree");
pub(super) const CMD_TIP_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTTip");

pub(super) struct CmdTreeState {
    pub scroll_y: i32,
    pub hover_idx: Option<usize>,
    pub press_pt: Option<POINT>,
    pub drag_src: Option<String>,
    pub dragging: bool,
    pub drop_target: Option<DropTarget>,
    pub sb_dragging: bool,
    pub sb_drag_offset: i32,
    pub tip_hwnd: HWND,
    pub tip_text: String,
    pub tip_pending: Option<(String, POINT, u32)>,
}

impl CmdTreeState {
    pub fn new() -> Self {
        Self {
            scroll_y: 0,
            hover_idx: None,
            press_pt: None,
            drag_src: None,
            dragging: false,
            drop_target: None,
            sb_dragging: false,
            sb_drag_offset: 0,
            tip_hwnd: null_mut(),
            tip_text: String::new(),
            tip_pending: None,
        }
    }
}

pub(super) unsafe fn register(instance: HINSTANCE) {
    let tree_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(cmd_tree_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: CMD_TREE_CLASS,
    };
    RegisterClassW(&tree_wc);

    let tip_wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(tip_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: CMD_TIP_CLASS,
    };
    RegisterClassW(&tip_wc);
}

fn row_height(dpi: u32) -> i32 {
    dp(dpi, 22).max(18)
}

fn sb_width(dpi: u32) -> i32 {
    dp(dpi, 8).max(6)
}

fn max_scroll(app: &App, view_h: i32) -> i32 {
    let total = app.sidebar_rows.len() as i32 * row_height(app.dpi);
    (total - view_h).max(0)
}

pub(super) fn clamp_scroll(app: &mut App) {
    if app.cmd_tree.is_null() {
        return;
    }
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(app.cmd_tree, &mut rc) };
    let ms = max_scroll(app, rc.bottom - rc.top);
    app.cmd_tree_state.scroll_y = app.cmd_tree_state.scroll_y.clamp(0, ms);
}

pub(super) fn ensure_selected_visible(app: &mut App) {
    if app.cmd_tree.is_null() {
        return;
    }
    let Some(sel) = app.selected_row.as_deref() else {
        return;
    };
    let Some(idx) = app.sidebar_rows.iter().position(|r| r.key == sel) else {
        return;
    };
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(app.cmd_tree, &mut rc) };
    let view_h = (rc.bottom - rc.top).max(1);
    let rh = row_height(app.dpi);
    let top = idx as i32 * rh;
    let bot = top + rh;
    if top < app.cmd_tree_state.scroll_y {
        app.cmd_tree_state.scroll_y = top;
    } else if bot > app.cmd_tree_state.scroll_y + view_h {
        app.cmd_tree_state.scroll_y = bot - view_h;
    }
    clamp_scroll(app);
}

fn hit_row(app: &App, y: i32) -> Option<usize> {
    let rh = row_height(app.dpi);
    let abs_y = y + app.cmd_tree_state.scroll_y;
    if abs_y < 0 {
        return None;
    }
    let idx = (abs_y / rh) as usize;
    if idx < app.sidebar_rows.len() {
        Some(idx)
    } else {
        None
    }
}

fn chevron_rect(dpi: u32, row: &UnifiedRow, y: i32) -> RECT {
    let d = |v: i32| dp(dpi, v);
    let left = d(4) + row.depth as i32 * d(14);
    RECT {
        left,
        top: y,
        right: left + d(16),
        bottom: y + row_height(dpi),
    }
}

fn compute_drop_target(app: &App, y: i32) -> Option<DropTarget> {
    let rh = row_height(app.dpi);
    let abs_y = y + app.cmd_tree_state.scroll_y;
    if abs_y < 0 {
        return None;
    }
    let idx = (abs_y / rh) as usize;
    if idx >= app.sidebar_rows.len() {
        return Some(DropTarget::IntoFolder(String::new()));
    }
    let row = &app.sidebar_rows[idx];
    let offset = abs_y - idx as i32 * rh;
    match &row.kind {
        UnifiedRowKind::SessionFolder { .. } | UnifiedRowKind::Session { .. } => None,
        UnifiedRowKind::CmdRoot { .. } | UnifiedRowKind::CmdEmptyHint => {
            Some(DropTarget::IntoFolder(String::new()))
        }
        UnifiedRowKind::CmdFolder { id, .. } => {
            if offset < rh / 4 {
                Some(DropTarget::Before(id.clone()))
            } else if offset > (rh * 3) / 4 {
                Some(DropTarget::After(id.clone()))
            } else {
                Some(DropTarget::IntoFolder(id.clone()))
            }
        }
        UnifiedRowKind::CmdItem { id, .. } => {
            if offset < rh / 2 {
                Some(DropTarget::Before(id.clone()))
            } else {
                Some(DropTarget::After(id.clone()))
            }
        }
    }
}

fn toggle_row_expanded(app: &mut App, row: &UnifiedRow) {
    match &row.kind {
        UnifiedRowKind::SessionFolder { id, .. } => {
            if !app.collapsed_session_folders.remove(id) {
                app.collapsed_session_folders.insert(id.clone());
            }
            app.rebuild_sidebar_tree();
        }
        UnifiedRowKind::CmdRoot { .. } => {
            app.cmd_root_expanded = !app.cmd_root_expanded;
            app.rebuild_sidebar_tree();
        }
        UnifiedRowKind::CmdFolder { id, .. } => {
            if toggle_folder_expanded(&mut app.store.commands.items, id).is_some() {
                let _ = app.store.save_commands();
                app.rebuild_sidebar_tree();
            }
        }
        _ => {}
    }
}

fn set_row_expanded(app: &mut App, row: &UnifiedRow, expand: bool) -> bool {
    match &row.kind {
        UnifiedRowKind::SessionFolder { id, expanded } => {
            if *expanded == expand {
                return false;
            }
            if expand {
                app.collapsed_session_folders.remove(id);
            } else {
                app.collapsed_session_folders.insert(id.clone());
            }
            app.rebuild_sidebar_tree();
            true
        }
        UnifiedRowKind::CmdRoot { expanded } => {
            if *expanded == expand {
                return false;
            }
            app.cmd_root_expanded = expand;
            app.rebuild_sidebar_tree();
            true
        }
        UnifiedRowKind::CmdFolder { id, expanded } => {
            if *expanded == expand {
                return false;
            }
            if set_folder_expanded(&mut app.store.commands.items, id, expand) {
                let _ = app.store.save_commands();
                app.rebuild_sidebar_tree();
                return true;
            }
            false
        }
        _ => false,
    }
}

fn scrollbar_thumb_rect(app: &App, rc: &RECT) -> Option<RECT> {
    let view_h = rc.bottom - rc.top;
    let total_h = app.sidebar_rows.len() as i32 * row_height(app.dpi);
    if total_h <= view_h || view_h <= 0 {
        return None;
    }
    let sw = sb_width(app.dpi);
    let thumb_h = ((view_h as i64 * view_h as i64) / total_h as i64)
        .max(dp(app.dpi, 22) as i64)
        .min(view_h as i64) as i32;
    let max_s = (total_h - view_h).max(1);
    let track = (view_h - thumb_h).max(1);
    let thumb_y = ((app.cmd_tree_state.scroll_y as i64 * track as i64) / max_s as i64) as i32;
    Some(RECT {
        left: rc.right - sw - dp(app.dpi, 2),
        top: thumb_y,
        right: rc.right - dp(app.dpi, 2),
        bottom: thumb_y + thumb_h,
    })
}

pub(super) unsafe extern "system" fn cmd_tree_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let owner = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
    if owner.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            if let Some(app) = with_app(owner) {
                clamp_scroll(app);
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if msg == WM_KILLFOCUS {
                if let Some(app) = with_app(owner) {
                    hide_tip(app);
                }
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                paint_tree(hwnd, hdc, app);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xffff) as i16;
            if let Some(app) = with_app(owner) {
                let step = row_height(app.dpi) * 3;
                if delta > 0 {
                    app.cmd_tree_state.scroll_y -= step;
                } else if delta < 0 {
                    app.cmd_tree_state.scroll_y += step;
                }
                clamp_scroll(app);
                hide_tip(app);
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let x = xl(lparam);
            let y = yl(lparam);
            if let Some(app) = with_app(owner) {
                hide_tip(app);
                let mut rc: RECT = zeroed();
                GetClientRect(hwnd, &mut rc);
                if let Some(thumb) = scrollbar_thumb_rect(app, &rc) {
                    if x >= thumb.left - dp(app.dpi, 3) {
                        app.cmd_tree_state.sb_dragging = true;
                        app.cmd_tree_state.sb_drag_offset = if y >= thumb.top && y <= thumb.bottom {
                            y - thumb.top
                        } else {
                            (thumb.bottom - thumb.top) / 2
                        };
                        SetCapture(hwnd);
                        return 0;
                    }
                }
                if let Some(idx) = hit_row(app, y) {
                    let row = app.sidebar_rows[idx].clone();
                    if !row.is_selectable() {
                        app.select_sidebar_row(Some(CMD_ROOT_KEY.to_string()));
                        InvalidateRect(hwnd, null(), 0);
                        return 0;
                    }
                    let row_y = idx as i32 * row_height(app.dpi) - app.cmd_tree_state.scroll_y;
                    let chev = chevron_rect(app.dpi, &row, row_y);
                    app.select_sidebar_row(Some(row.key.clone()));
                    if row.is_folder_like() && x >= chev.left && x <= chev.right {
                        toggle_row_expanded(app, &row);
                        return 0;
                    }
                    // Allow drag-and-drop among commands when not filtering.
                    if app.sidebar_filter.trim().is_empty() {
                        if let Some(cmd_id) = row.cmd_id() {
                            app.cmd_tree_state.press_pt = Some(POINT { x, y });
                            app.cmd_tree_state.drag_src = Some(cmd_id.to_string());
                        }
                    }
                } else {
                    app.select_sidebar_row(None);
                }
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDBLCLK => {
            let y = yl(lparam);
            if let Some(app) = with_app(owner) {
                hide_tip(app);
                app.cmd_tree_state.press_pt = None;
                app.cmd_tree_state.drag_src = None;
                app.cmd_tree_state.dragging = false;
                app.cmd_tree_state.drop_target = None;
                if let Some(idx) = hit_row(app, y) {
                    let row = app.sidebar_rows[idx].clone();
                    if row.is_selectable() {
                        app.select_sidebar_row(Some(row.key.clone()));
                        match &row.kind {
                            UnifiedRowKind::Session { id } => {
                                app.connect_session(id);
                                schedule_session_focus(app.hwnd);
                            }
                            UnifiedRowKind::CmdItem { id, .. } => {
                                app.fire_command_node(id, false);
                            }
                            UnifiedRowKind::SessionFolder { .. }
                            | UnifiedRowKind::CmdRoot { .. }
                            | UnifiedRowKind::CmdFolder { .. } => {
                                toggle_row_expanded(app, &row);
                            }
                            UnifiedRowKind::CmdEmptyHint => {}
                        }
                    }
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = xl(lparam);
            let y = yl(lparam);
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            if let Some(app) = with_app(owner) {
                if app.cmd_tree_state.sb_dragging {
                    let mut rc: RECT = zeroed();
                    GetClientRect(hwnd, &mut rc);
                    let view_h = (rc.bottom - rc.top).max(1);
                    let total_h = app.sidebar_rows.len() as i32 * row_height(app.dpi);
                    if let Some(thumb) = scrollbar_thumb_rect(app, &rc) {
                        let thumb_h = thumb.bottom - thumb.top;
                        let track_h = (view_h - thumb_h).max(1);
                        let new_top = (y - app.cmd_tree_state.sb_drag_offset).clamp(0, track_h);
                        let max_s = (total_h - view_h).max(0);
                        app.cmd_tree_state.scroll_y =
                            ((new_top as i64 * max_s as i64) / track_h as i64) as i32;
                        InvalidateRect(hwnd, null(), 0);
                    }
                    return 0;
                }
                if (wparam as u32) & MK_LBUTTON != 0 {
                    if let (Some(start), Some(_src)) =
                        (app.cmd_tree_state.press_pt, app.cmd_tree_state.drag_src.as_ref())
                    {
                        let dist = (x - start.x).abs().max((y - start.y).abs());
                        if !app.cmd_tree_state.dragging && dist >= dp(app.dpi, 5) {
                            app.cmd_tree_state.dragging = true;
                            hide_tip(app);
                            SetCapture(hwnd);
                        }
                        if app.cmd_tree_state.dragging {
                            let target = compute_drop_target(app, y);
                            if app.cmd_tree_state.drop_target != target {
                                app.cmd_tree_state.drop_target = target;
                                InvalidateRect(hwnd, null(), 0);
                            }
                            return 0;
                        }
                    }
                }
                let hit = hit_row(app, y).filter(|&i| app.sidebar_rows[i].is_selectable());
                if app.cmd_tree_state.hover_idx != hit {
                    app.cmd_tree_state.hover_idx = hit;
                    if let Some(idx) = hit {
                        let desc = app.sidebar_rows[idx].description().trim().to_string();
                        if !desc.is_empty() {
                            let mut pt = POINT { x, y };
                            ClientToScreen(hwnd, &mut pt);
                            schedule_tip(app, desc, POINT { x: pt.x + 12, y: pt.y + 18 });
                        } else {
                            hide_tip(app);
                        }
                    } else {
                        hide_tip(app);
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = with_app(owner) {
                if app.cmd_tree_state.hover_idx.is_some() {
                    app.cmd_tree_state.hover_idx = None;
                    InvalidateRect(hwnd, null(), 0);
                }
                hide_tip(app);
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(app) = with_app(owner) {
                if app.cmd_tree_state.sb_dragging {
                    app.cmd_tree_state.sb_dragging = false;
                    ReleaseCapture();
                    return 0;
                }
                let was_dragging = app.cmd_tree_state.dragging;
                let src = app.cmd_tree_state.drag_src.take();
                let target = app.cmd_tree_state.drop_target.take();
                app.cmd_tree_state.press_pt = None;
                app.cmd_tree_state.dragging = false;
                if was_dragging {
                    ReleaseCapture();
                    if let (Some(src_id), Some(drop)) = (src, target) {
                        app.cmd_drop_move(&src_id, drop);
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_RBUTTONUP => {
            SetFocus(hwnd);
            let x = xl(lparam);
            let y = yl(lparam);
            let mut pt = POINT { x, y };
            ClientToScreen(hwnd, &mut pt);
            if let Some(app) = with_app(owner) {
                hide_tip(app);
                if let Some(idx) = hit_row(app, y) {
                    let row = &app.sidebar_rows[idx];
                    if row.is_selectable() {
                        app.select_sidebar_row(Some(row.key.clone()));
                    } else {
                        app.select_sidebar_row(Some(CMD_ROOT_KEY.to_string()));
                    }
                } else {
                    app.select_sidebar_row(None);
                }
                InvalidateRect(hwnd, null(), 0);
            }
            let packed = ((pt.y as u32) << 16) | (pt.x as u32 & 0xffff);
            PostMessageW(owner, WM_CONTEXTMENU, hwnd as usize, packed as isize);
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if let Some(app) = with_app(owner) {
                hide_tip(app);
                if ctrl {
                    if vk == b'X' as u16 && (app.selected_cmd.is_some() || matches!(app.selected_tree, Some(super::TreeRef::Session(_)))) {
                        PostMessageW(owner, WM_COMMAND, ID_CM_CUT as usize, 0);
                        return 0;
                    }
                    if vk == b'C' as u16 && (app.selected_cmd.is_some() || matches!(app.selected_tree, Some(super::TreeRef::Session(_)))) {
                        PostMessageW(owner, WM_COMMAND, ID_CM_COPY as usize, 0);
                        return 0;
                    }
                    if vk == b'V' as u16 && app.cmd_clipboard.is_some() {
                        PostMessageW(owner, WM_COMMAND, ID_CM_PASTE as usize, 0);
                        return 0;
                    }
                }
                match vk {
                    x if x == VK_ESCAPE => {
                        app.focus_terminal_now();
                    }
                    x if x == VK_UP => move_selection(app, -1),
                    x if x == VK_DOWN => move_selection(app, 1),
                    x if x == VK_HOME => {
                        if let Some(first) = app.sidebar_rows.iter().find(|r| r.is_selectable()) {
                            let key = first.key.clone();
                            app.select_sidebar_row(Some(key));
                            ensure_selected_visible(app);
                        }
                    }
                    x if x == VK_END => {
                        if let Some(last) = app.sidebar_rows.iter().rev().find(|r| r.is_selectable()) {
                            let key = last.key.clone();
                            app.select_sidebar_row(Some(key));
                            ensure_selected_visible(app);
                        }
                    }
                    x if x == VK_LEFT => {
                        if let Some(sel) = app.selected_row.clone() {
                            if let Some(idx) = app.sidebar_rows.iter().position(|r| r.key == sel) {
                                let row = app.sidebar_rows[idx].clone();
                                if row.is_folder_like() && row.is_expanded() {
                                    set_row_expanded(app, &row, false);
                                } else if row.depth > 0 {
                                    if let Some(parent) = app.sidebar_rows[..idx]
                                        .iter()
                                        .rev()
                                        .find(|r| r.depth < row.depth && r.is_selectable())
                                    {
                                        let key = parent.key.clone();
                                        app.select_sidebar_row(Some(key));
                                        ensure_selected_visible(app);
                                    }
                                }
                            }
                        }
                    }
                    x if x == VK_RIGHT => {
                        if let Some(sel) = app.selected_row.clone() {
                            if let Some(idx) = app.sidebar_rows.iter().position(|r| r.key == sel) {
                                let row = app.sidebar_rows[idx].clone();
                                if row.is_folder_like() && !row.is_expanded() {
                                    set_row_expanded(app, &row, true);
                                } else if let Some(next) = app.sidebar_rows.get(idx + 1) {
                                    if next.depth > row.depth && next.is_selectable() {
                                        let key = next.key.clone();
                                        app.select_sidebar_row(Some(key));
                                        ensure_selected_visible(app);
                                    }
                                }
                            }
                        }
                    }
                    x if x == VK_RETURN => {
                        if let Some(sel) = app.selected_row.clone() {
                            if let Some(row) =
                                app.sidebar_rows.iter().find(|r| r.key == sel).cloned()
                            {
                                match &row.kind {
                                    UnifiedRowKind::Session { id } => {
                                        app.connect_session(id);
                                        schedule_session_focus(app.hwnd);
                                    }
                                    UnifiedRowKind::CmdItem { id, .. } => {
                                        app.fire_command_node(id, false);
                                    }
                                    UnifiedRowKind::SessionFolder { .. }
                                    | UnifiedRowKind::CmdRoot { .. }
                                    | UnifiedRowKind::CmdFolder { .. } => {
                                        toggle_row_expanded(app, &row);
                                    }
                                    UnifiedRowKind::CmdEmptyHint => {}
                                }
                            }
                        }
                    }
                    x if x == VK_DELETE => {
                        if app.selected_cmd.is_some() {
                            PostMessageW(owner, WM_COMMAND, ID_CM_DEL as usize, 0);
                        } else if app.selected_tree.is_some() {
                            PostMessageW(owner, WM_COMMAND, ID_DELETE as usize, 0);
                        }
                    }
                    x if x == VK_F2 => {
                        if app.selected_cmd.is_some() {
                            PostMessageW(owner, WM_COMMAND, ID_CM_RENAME as usize, 0);
                        } else if app.selected_tree.is_some() {
                            PostMessageW(owner, WM_COMMAND, ID_EDIT as usize, 0);
                        }
                    }
                    _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
                }
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn move_selection(app: &mut App, delta: i32) {
    let selectable: Vec<usize> = app
        .sidebar_rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.is_selectable())
        .map(|(i, _)| i)
        .collect();
    if selectable.is_empty() {
        return;
    }
    let cur_pos = app.selected_row.as_deref().and_then(|key| {
        selectable
            .iter()
            .position(|&i| app.sidebar_rows[i].key == key)
    });
    let next_pos = match cur_pos {
        Some(p) => (p as i32 + delta).clamp(0, selectable.len() as i32 - 1) as usize,
        None => 0,
    };
    let key = app.sidebar_rows[selectable[next_pos]].key.clone();
    app.select_sidebar_row(Some(key));
    ensure_selected_visible(app);
}

unsafe fn draw_chevron(mem: HDC, indent: i32, cy: i32, expanded: bool, dpi: u32, color: Rgb) {
    let d = |v: i32| dp(dpi, v);
    let c_pen = CreatePen(PS_SOLID, 1, color.to_colorref());
    let op = SelectObject(mem, c_pen as HGDIOBJ);
    let cx = indent + d(6);
    if expanded {
        MoveToEx(mem, cx - d(3), cy - d(1), null_mut());
        LineTo(mem, cx, cy + d(2));
        LineTo(mem, cx + d(4), cy - d(2));
    } else {
        MoveToEx(mem, cx - d(1), cy - d(3), null_mut());
        LineTo(mem, cx + d(2), cy);
        LineTo(mem, cx - d(2), cy + d(4));
    }
    SelectObject(mem, op);
    DeleteObject(c_pen as HGDIOBJ);
}

unsafe fn draw_folder_icon(mem: HDC, indent: i32, cy: i32, dpi: u32, edge: Rgb, fill: Rgb) {
    let d = |v: i32| dp(dpi, v);
    let fx = indent + d(16);
    let fy = cy - d(5);
    let fw = d(13);
    let fh = d(10);
    let f_pen = CreatePen(PS_SOLID, 1, edge.to_colorref());
    let f_br = CreateSolidBrush(fill.to_colorref());
    let op = SelectObject(mem, f_pen as HGDIOBJ);
    let ob = SelectObject(mem, f_br as HGDIOBJ);
    Rectangle(mem, fx, fy, fx + d(6), fy + d(3));
    Rectangle(mem, fx, fy + d(2), fx + fw, fy + fh);
    SelectObject(mem, ob);
    SelectObject(mem, op);
    DeleteObject(f_br as HGDIOBJ);
    DeleteObject(f_pen as HGDIOBJ);
}

unsafe fn draw_session_icon(mem: HDC, indent: i32, cy: i32, dpi: u32, edge: Rgb, fill: Rgb, accent: Rgb) {
    let d = |v: i32| dp(dpi, v);
    let sx = indent + d(16);
    let sy = cy - d(5);
    let sw = d(13);
    let sh = d(10);
    let pen = CreatePen(PS_SOLID, 1, edge.to_colorref());
    let br = CreateSolidBrush(fill.to_colorref());
    let op = SelectObject(mem, pen as HGDIOBJ);
    let ob = SelectObject(mem, br as HGDIOBJ);
    Rectangle(mem, sx, sy, sx + sw, sy + sh);
    SelectObject(mem, ob);
    SelectObject(mem, op);
    DeleteObject(br as HGDIOBJ);
    DeleteObject(pen as HGDIOBJ);

    // Tiny prompt chevron ">_" inside the mini terminal box
    let apen = CreatePen(PS_SOLID, 1, accent.to_colorref());
    let op = SelectObject(mem, apen as HGDIOBJ);
    let px = sx + d(3);
    let py = cy;
    MoveToEx(mem, px, py - d(2), null_mut());
    LineTo(mem, px + d(2), py);
    LineTo(mem, px - d(1), py + d(3));
    MoveToEx(mem, px + d(4), py + d(2), null_mut());
    LineTo(mem, px + d(8), py + d(2));
    SelectObject(mem, op);
    DeleteObject(apen as HGDIOBJ);
}

unsafe fn paint_tree(hwnd: HWND, hdc: HDC, app: &App) {
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);
    let theme = theme_by_id(app.active_theme_id());

    let mem = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old_bmp = SelectObject(mem, bmp as HGDIOBJ);

    let bg_br = CreateSolidBrush(theme.panel.to_colorref());
    FillRect(mem, &rc, bg_br);
    DeleteObject(bg_br as HGDIOBJ);

    // Subtle border
    stroke_rect(mem, 0, 0, w - 1, h - 1, 1, mix(theme.fg, theme.panel));

    let d = |v: i32| dp(app.dpi, v);
    let rh = row_height(app.dpi);
    let focused = GetFocus() == hwnd;
    let right_pad = if scrollbar_thumb_rect(app, &rc).is_some() {
        sb_width(app.dpi) + d(6)
    } else {
        d(4)
    };

    SetBkMode(mem, TRANSPARENT as i32);
    SelectObject(mem, app.ui_font as HGDIOBJ);

    let muted = mix(theme.fg, theme.panel);

    for (idx, row) in app.sidebar_rows.iter().enumerate() {
        let y = idx as i32 * rh - app.cmd_tree_state.scroll_y;
        if y + rh < 0 || y > h {
            continue;
        }
        let row_rc = RECT {
            left: 1,
            top: y.max(1),
            right: (w - right_pad).max(2),
            bottom: (y + rh).min(h - 1),
        };

        // Subtle divider above 命令管理 root when sessions appear above it
        if idx > 0 && matches!(row.kind, UnifiedRowKind::CmdRoot { .. }) && y > 1 {
            let sep_rc = RECT {
                left: d(6),
                top: y,
                right: (w - right_pad - d(4)).max(d(6)),
                bottom: y + 1,
            };
            let sep_br = CreateSolidBrush(mix(muted, theme.panel).to_colorref());
            FillRect(mem, &sep_rc, sep_br);
            DeleteObject(sep_br as HGDIOBJ);
        }

        let selected = row.is_selectable() && app.selected_row.as_deref() == Some(row.key.as_str());
        let hovered = row.is_selectable() && app.cmd_tree_state.hover_idx == Some(idx);
        if selected {
            let fill = if focused {
                mix(theme.accent, theme.panel)
            } else {
                mix(theme.accent, mix(theme.panel, theme.bg))
            };
            let br = CreateSolidBrush(fill.to_colorref());
            FillRect(mem, &row_rc, br);
            DeleteObject(br as HGDIOBJ);
        } else if hovered {
            let fill = mix(muted, theme.panel);
            let br = CreateSolidBrush(fill.to_colorref());
            FillRect(mem, &row_rc, br);
            DeleteObject(br as HGDIOBJ);
        }

        let indent = d(4) + row.depth as i32 * d(14);
        let cy = y + rh / 2;

        match &row.kind {
            UnifiedRowKind::SessionFolder { expanded, .. } => {
                draw_chevron(mem, indent, cy, *expanded, app.dpi, muted);
                draw_folder_icon(
                    mem,
                    indent,
                    cy,
                    app.dpi,
                    Rgb::new(0xc9, 0x94, 0x26),
                    Rgb::new(0xf3, 0xc9, 0x52),
                );
            }
            UnifiedRowKind::Session { .. } => {
                draw_session_icon(mem, indent, cy, app.dpi, muted, theme.bg, theme.accent);
            }
            UnifiedRowKind::CmdRoot { expanded } => {
                draw_chevron(mem, indent, cy, *expanded, app.dpi, muted);
                draw_folder_icon(
                    mem,
                    indent,
                    cy,
                    app.dpi,
                    theme.accent,
                    mix(theme.accent, theme.panel),
                );
            }
            UnifiedRowKind::CmdFolder { expanded, .. } => {
                draw_chevron(mem, indent, cy, *expanded, app.dpi, muted);
                draw_folder_icon(
                    mem,
                    indent,
                    cy,
                    app.dpi,
                    Rgb::new(0xc9, 0x94, 0x26),
                    Rgb::new(0xf3, 0xc9, 0x52),
                );
            }
            UnifiedRowKind::CmdItem { action, .. } => {
                let (fill_c, edge_c, hi_c) = match action {
                    CommandAction::Send => (
                        Rgb::new(0x36, 0xc9, 0x45),
                        Rgb::new(0x1f, 0x8f, 0x2b),
                        Rgb::new(0xb8, 0xf7, 0xbe),
                    ),
                    CommandAction::Script => (
                        Rgb::new(0xe0, 0x3e, 0x3e),
                        Rgb::new(0x9b, 0x1f, 0x1f),
                        Rgb::new(0xff, 0xb8, 0xb8),
                    ),
                };
                let r = d(5).max(4);
                let cx = indent + d(22);
                let pen = CreatePen(PS_SOLID, 1, edge_c.to_colorref());
                let br = CreateSolidBrush(fill_c.to_colorref());
                let op = SelectObject(mem, pen as HGDIOBJ);
                let ob = SelectObject(mem, br as HGDIOBJ);
                Ellipse(mem, cx - r, cy - r, cx + r, cy + r);
                SelectObject(mem, ob);
                SelectObject(mem, op);
                DeleteObject(br as HGDIOBJ);
                DeleteObject(pen as HGDIOBJ);

                let hi_rc = RECT {
                    left: cx - r / 2,
                    top: cy - r / 2,
                    right: (cx - r / 2 + d(2).max(2)).min(cx + r - 1),
                    bottom: (cy - r / 2 + d(2).max(2)).min(cy + r - 1),
                };
                let hi_br = CreateSolidBrush(hi_c.to_colorref());
                FillRect(mem, &hi_rc, hi_br);
                DeleteObject(hi_br as HGDIOBJ);
            }
            UnifiedRowKind::CmdEmptyHint => {}
        }

        // Text
        let text_x = if matches!(row.kind, UnifiedRowKind::CmdEmptyHint) {
            indent + d(12)
        } else {
            indent + d(33)
        };
        let mut trc = RECT {
            left: text_x,
            top: y,
            right: (w - right_pad - d(2)).max(text_x),
            bottom: y + rh,
        };
        let wide = utf16(&row.name);
        let text_color = if matches!(row.kind, UnifiedRowKind::CmdEmptyHint) {
            muted
        } else {
            theme.fg
        };
        SetTextColor(mem, text_color.to_colorref());
        DrawTextW(
            mem,
            wide.as_ptr(),
            wide.len() as i32,
            &mut trc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );

        // Drag-and-drop indicator (only for command rows)
        if app.cmd_tree_state.dragging {
            if let Some(target) = &app.cmd_tree_state.drop_target {
                match (&row.kind, target) {
                    (UnifiedRowKind::CmdRoot { .. }, DropTarget::IntoFolder(fid))
                        if fid.is_empty() =>
                    {
                        stroke_rect(
                            mem,
                            row_rc.left + 1,
                            y + 1,
                            row_rc.right - 2,
                            y + rh - 2,
                            2,
                            theme.accent,
                        );
                    }
                    (UnifiedRowKind::CmdFolder { id, .. }, DropTarget::IntoFolder(fid))
                        if fid == id =>
                    {
                        stroke_rect(
                            mem,
                            row_rc.left + 1,
                            y + 1,
                            row_rc.right - 2,
                            y + rh - 2,
                            2,
                            theme.accent,
                        );
                    }
                    (
                        UnifiedRowKind::CmdFolder { id, .. } | UnifiedRowKind::CmdItem { id, .. },
                        DropTarget::Before(tid),
                    ) if tid == id => {
                        draw_drop_line(mem, row_rc.left + 2, row_rc.right - 2, y.max(1), theme.accent);
                    }
                    (
                        UnifiedRowKind::CmdFolder { id, .. } | UnifiedRowKind::CmdItem { id, .. },
                        DropTarget::After(tid),
                    ) if tid == id => {
                        draw_drop_line(
                            mem,
                            row_rc.left + 2,
                            row_rc.right - 2,
                            (y + rh - 1).min(h - 2),
                            theme.accent,
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    // Thin custom scrollbar
    if let Some(thumb) = scrollbar_thumb_rect(app, &rc) {
        let color = if app.cmd_tree_state.sb_dragging {
            theme.accent
        } else {
            muted
        };
        let br = CreateSolidBrush(color.to_colorref());
        FillRect(mem, &thumb, br);
        DeleteObject(br as HGDIOBJ);
    }

    BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp as HGDIOBJ);
    DeleteDC(mem);
}

unsafe fn stroke_rect(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    width: i32,
    color: Rgb,
) {
    let pen = CreatePen(PS_SOLID, width, color.to_colorref());
    let op = SelectObject(hdc, pen as HGDIOBJ);
    MoveToEx(hdc, left, top, null_mut());
    LineTo(hdc, right, top);
    LineTo(hdc, right, bottom);
    LineTo(hdc, left, bottom);
    LineTo(hdc, left, top);
    SelectObject(hdc, op);
    DeleteObject(pen as HGDIOBJ);
}

unsafe fn draw_drop_line(hdc: HDC, left: i32, right: i32, y: i32, color: Rgb) {
    let br = CreateSolidBrush(color.to_colorref());
    let rc = RECT {
        left,
        top: y,
        right,
        bottom: y + 2,
    };
    FillRect(hdc, &rc, br);
    DeleteObject(br as HGDIOBJ);
}

// ───────────────────────── Themed Hover Tooltip ─────────────────────────

pub(super) fn schedule_tip(app: &mut App, text: String, screen_pt: POINT) {
    if text.is_empty() {
        hide_tip(app);
        return;
    }
    app.cmd_tree_state.tip_pending = Some((text, screen_pt, app.tick));
}

pub(super) fn hide_tip(app: &mut App) {
    app.cmd_tree_state.tip_pending = None;
    if !app.cmd_tree_state.tip_hwnd.is_null() {
        unsafe { ShowWindow(app.cmd_tree_state.tip_hwnd, SW_HIDE) };
    }
}

pub(super) fn tick_tip(app: &mut App) {
    let Some((text, pt, started)) = app.cmd_tree_state.tip_pending.as_ref() else {
        return;
    };
    if app.tick.wrapping_sub(*started) < 11 {
        return;
    }
    let text = text.clone();
    let pt = *pt;
    app.cmd_tree_state.tip_pending = None;
    unsafe { show_tip_now(app, text, pt) };
}

unsafe fn show_tip_now(app: &mut App, text: String, pt: POINT) {
    if app.cmd_tree_state.tip_hwnd.is_null() {
        let inst = GetModuleHandleW(null());
        app.cmd_tree_state.tip_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CMD_TIP_CLASS,
            w!(""),
            WS_POPUP | WS_BORDER,
            0,
            0,
            10,
            10,
            app.hwnd,
            null_mut(),
            inst,
            app.hwnd as *const _,
        );
    }
    if app.cmd_tree_state.tip_hwnd.is_null() {
        return;
    }
    app.cmd_tree_state.tip_text = text;
    let wide = utf16(&app.cmd_tree_state.tip_text);
    let hdc = GetDC(app.cmd_tree_state.tip_hwnd);
    SelectObject(hdc, app.ui_font as HGDIOBJ);
    let mut size: SIZE = zeroed();
    if !wide.is_empty() {
        GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut size);
    }
    ReleaseDC(app.cmd_tree_state.tip_hwnd, hdc);

    let d = |v: i32| dp(app.dpi, v);
    let w = (size.cx + d(14)).clamp(d(40), d(360));
    let h = (size.cy + d(8)).max(d(22));
    SetWindowPos(
        app.cmd_tree_state.tip_hwnd,
        HWND_TOPMOST,
        pt.x,
        pt.y,
        w,
        h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    InvalidateRect(app.cmd_tree_state.tip_hwnd, null(), 1);
}

unsafe extern "system" fn tip_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let owner = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        if let Some(app) = with_app(owner) {
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let theme = theme_by_id(app.active_theme_id());
            let br = CreateSolidBrush(theme.bg.to_colorref());
            FillRect(hdc, &rc, br);
            DeleteObject(br as HGDIOBJ);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, theme.fg.to_colorref());
            SelectObject(hdc, app.ui_font as HGDIOBJ);
            let wide = utf16(&app.cmd_tree_state.tip_text);
            let mut trc = RECT {
                left: rc.left + dp(app.dpi, 6),
                top: rc.top,
                right: rc.right - dp(app.dpi, 6),
                bottom: rc.bottom,
            };
            DrawTextW(
                hdc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut trc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ───────────────────────── Shared Filter Edit Subclass ─────────────────────────

pub(super) unsafe fn subclass_cmd_filter(hwnd: HWND) {
    let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, cmd_filter_proc as *const () as isize);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, prev);
}

unsafe extern "system" fn cmd_filter_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let prev = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    match msg {
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let owner = GetAncestor(hwnd, GA_ROOT);
            if vk == VK_RETURN {
                if let Some(app) = with_app(owner).filter(|a| !a.sidebar_filter.trim().is_empty()) {
                    // Prefer currently selected session or command; otherwise first matching one.
                    let chosen = app
                        .selected_row
                        .as_deref()
                        .and_then(|key| app.sidebar_rows.iter().find(|r| r.key == key))
                        .filter(|r| {
                            matches!(
                                r.kind,
                                UnifiedRowKind::Session { .. } | UnifiedRowKind::CmdItem { .. }
                            )
                        })
                        .or_else(|| {
                            app.sidebar_rows.iter().find(|r| {
                                matches!(
                                    r.kind,
                                    UnifiedRowKind::Session { .. } | UnifiedRowKind::CmdItem { .. }
                                )
                            })
                        })
                        .cloned();
                    if let Some(row) = chosen {
                        app.select_sidebar_row(Some(row.key.clone()));
                        match &row.kind {
                            UnifiedRowKind::Session { id } => {
                                app.connect_session(id);
                                schedule_session_focus(app.hwnd);
                            }
                            UnifiedRowKind::CmdItem { id, .. } => {
                                app.fire_command_node(id, false);
                            }
                            _ => {}
                        }
                    }
                }
                return 0;
            }
            if vk == VK_ESCAPE {
                if let Some(app) = with_app(owner) {
                    if !app.sidebar_filter.is_empty() {
                        set_text(hwnd, "");
                    } else {
                        app.focus_terminal_now();
                    }
                }
                return 0;
            }
            if vk == VK_DOWN {
                if let Some(app) = with_app(owner) {
                    if app.selected_row.is_none() {
                        if let Some(first) = app.sidebar_rows.iter().find(|r| r.is_selectable()) {
                            let key = first.key.clone();
                            app.select_sidebar_row(Some(key));
                        }
                    }
                    SetFocus(app.cmd_tree);
                    InvalidateRect(app.cmd_tree, null(), 0);
                }
                return 0;
            }
        }
        WM_CHAR => {
            if wparam == 0x0d || wparam == 0x1b {
                return 0;
            }
        }
        _ => {}
    }
    if prev == 0 {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    } else {
        let proc: WNDPROC = std::mem::transmute(prev);
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    }
}
