//! SecureCRT-style pane containers, slim title bars with pushpin & position menu,
//! vertical auto-hide edge strips, and pane splitters.

use super::chrome::mix;
use super::*;
use omnicrt_native::panes::{CmdPanePos, PaneId};
use omnicrt_native::theme::{theme_by_id, Rgb};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const PANE_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTPane");
pub(super) const STRIP_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTStrip");
pub(super) const CMD_SPLIT_V_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTCmdSplitV");
pub(super) const STACK_SPLIT_H_CLASS: windows_sys::core::PCWSTR = w!("OmniCRTStackSplitH");

pub(super) const ID_PANE_SESS: i32 = 1240;
pub(super) const ID_PANE_CMD: i32 = 1241;
pub(super) const ID_STRIP_LEFT: i32 = 1242;
pub(super) const ID_STRIP_RIGHT: i32 = 1243;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TitleHit {
    None,
    Pin,
    PosMenu,
}

pub(super) unsafe fn register(instance: HINSTANCE) {
    let classes: &[(windows_sys::core::PCWSTR, WNDPROC)] = &[
        (PANE_CLASS, Some(pane_proc)),
        (STRIP_CLASS, Some(strip_proc)),
        (CMD_SPLIT_V_CLASS, Some(cmd_split_v_proc)),
        (STACK_SPLIT_H_CLASS, Some(stack_split_h_proc)),
    ];
    for (name, proc) in classes {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: *proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: *name,
        };
        RegisterClassW(&wc);
    }
}

pub(super) fn title_bar_height(dpi: u32) -> i32 {
    dp(dpi, 24)
}

fn pane_id_for(hwnd: HWND) -> PaneId {
    let id = unsafe { GetDlgCtrlID(hwnd) };
    if id == ID_PANE_CMD {
        PaneId::Commands
    } else {
        PaneId::Sessions
    }
}

fn title_button_rects(w: i32, dpi: u32, is_cmd: bool) -> (RECT, Option<RECT>) {
    let th = title_bar_height(dpi);
    let bw = dp(dpi, 20);
    let bh = dp(dpi, 18);
    let pad = dp(dpi, 3);
    let top = (th - bh) / 2;
    let pin = RECT {
        left: (w - pad - bw).max(0),
        top,
        right: (w - pad).max(0),
        bottom: top + bh,
    };
    let menu = if is_cmd {
        let gap = dp(dpi, 2);
        Some(RECT {
            left: (pin.left - gap - bw).max(0),
            top,
            right: (pin.left - gap).max(0),
            bottom: top + bh,
        })
    } else {
        None
    };
    (pin, menu)
}

fn hit_test_title(hwnd: HWND, dpi: u32, x: i32, y: i32) -> TitleHit {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let th = title_bar_height(dpi);
    if y < 0 || y >= th {
        return TitleHit::None;
    }
    let is_cmd = pane_id_for(hwnd) == PaneId::Commands;
    let (pin, menu) = title_button_rects(rc.right - rc.left, dpi, is_cmd);
    if pt_in_rect(&pin, x, y) {
        return TitleHit::Pin;
    }
    if let Some(m) = menu {
        if pt_in_rect(&m, x, y) {
            return TitleHit::PosMenu;
        }
    }
    TitleHit::None
}

fn pt_in_rect(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

fn strip_tab_rects(tabs: &[PaneId], strip_w: i32, dpi: u32) -> Vec<(PaneId, RECT)> {
    let tab_h = dp(dpi, 88);
    let gap = dp(dpi, 4);
    let inset = dp(dpi, 2);
    let mut y = dp(dpi, 4);
    let mut out = Vec::with_capacity(tabs.len());
    for &pane in tabs {
        out.push((
            pane,
            RECT {
                left: inset,
                top: y,
                right: (strip_w - inset).max(inset + 4),
                bottom: y + tab_h,
            },
        ));
        y += tab_h + gap;
    }
    out
}

unsafe fn draw_pushpin(hdc: HDC, rc: &RECT, pinned: bool, color: Rgb, dpi: u32) {
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    let u = |v: i32| dp(dpi, v);
    let pen = CreatePen(PS_SOLID, u(1).max(1), color.to_colorref());
    let brush = CreateSolidBrush(color.to_colorref());
    let old_p = SelectObject(hdc, pen as HGDIOBJ);
    let old_b = SelectObject(hdc, brush as HGDIOBJ);
    if pinned {
        // Vertical pushpin (SecureCRT style): head, body, collar, needle down.
        let head = RECT {
            left: cx - u(3),
            top: cy - u(5),
            right: cx + u(4),
            bottom: cy - u(3),
        };
        FillRect(hdc, &head, brush);
        let body = RECT {
            left: cx - u(2),
            top: cy - u(3),
            right: cx + u(3),
            bottom: cy + u(1),
        };
        FillRect(hdc, &body, brush);
        let collar = RECT {
            left: cx - u(4),
            top: cy + u(1),
            right: cx + u(5),
            bottom: cy + u(2) + 1,
        };
        FillRect(hdc, &collar, brush);
        MoveToEx(hdc, cx, cy + u(2), null_mut());
        LineTo(hdc, cx, cy + u(6) + 1);
    } else {
        // Horizontal pushpin (auto-hide): head on right, needle pointing left.
        let head = RECT {
            left: cx + u(3),
            top: cy - u(3),
            right: cx + u(5),
            bottom: cy + u(4),
        };
        FillRect(hdc, &head, brush);
        let body = RECT {
            left: cx - u(1),
            top: cy - u(2),
            right: cx + u(3),
            bottom: cy + u(3),
        };
        FillRect(hdc, &body, brush);
        let collar = RECT {
            left: cx - u(2) - 1,
            top: cy - u(4),
            right: cx - u(1),
            bottom: cy + u(5),
        };
        FillRect(hdc, &collar, brush);
        MoveToEx(hdc, cx - u(2), cy, null_mut());
        LineTo(hdc, cx - u(6) - 1, cy);
    }
    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(brush as HGDIOBJ);
}

unsafe fn draw_chevron_down(hdc: HDC, rc: &RECT, color: Rgb, dpi: u32) {
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    let u = |v: i32| dp(dpi, v);
    let pen = CreatePen(PS_SOLID, u(1).max(1), color.to_colorref());
    let old = SelectObject(hdc, pen as HGDIOBJ);
    MoveToEx(hdc, cx - u(3), cy - u(1), null_mut());
    LineTo(hdc, cx, cy + u(2));
    LineTo(hdc, cx + u(3) + 1, cy - u(1) - 1);
    SelectObject(hdc, old);
    DeleteObject(pen as HGDIOBJ);
}

unsafe fn fill_hover_box(hdc: HDC, rc: &RECT, fill: Rgb, border: Rgb) {
    let brush = CreateSolidBrush(fill.to_colorref());
    let pen = CreatePen(PS_SOLID, 1, border.to_colorref());
    let old_b = SelectObject(hdc, brush as HGDIOBJ);
    let old_p = SelectObject(hdc, pen as HGDIOBJ);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 4, 4);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush as HGDIOBJ);
    DeleteObject(pen as HGDIOBJ);
}

unsafe extern "system" fn pane_proc(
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
        WM_COMMAND
        | WM_NOTIFY
        | WM_DRAWITEM
        | WM_MEASUREITEM
        | WM_CTLCOLORSTATIC
        | WM_CTLCOLOREDIT
        | WM_CTLCOLORLISTBOX
        | WM_CTLCOLORBTN
        | WM_CONTEXTMENU => SendMessageW(owner, msg, wparam, lparam),
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                paint_pane(app, hwnd, hdc);
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_MOUSEMOVE => {
            if let Some(app) = with_app(owner) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                let pane = pane_id_for(hwnd);
                let hit = hit_test_title(hwnd, app.dpi, xl(lparam), yl(lparam));
                let prev = app.pane_title_hover(pane);
                if prev != hit {
                    app.set_pane_title_hover(pane, hit);
                    let mut rc: RECT = zeroed();
                    GetClientRect(hwnd, &mut rc);
                    rc.bottom = title_bar_height(app.dpi);
                    InvalidateRect(hwnd, &rc, 0);
                    match hit {
                        TitleHit::Pin => {
                            let pinned = app.is_pane_pinned(pane);
                            let tip = if pinned {
                                "取消固定（自动隐藏）"
                            } else {
                                "固定面板"
                            };
                            let mut wrc: RECT = zeroed();
                            GetWindowRect(hwnd, &mut wrc);
                            cmdtree::schedule_tip(
                                app,
                                tip.into(),
                                POINT {
                                    x: wrc.right - dp(app.dpi, 80),
                                    y: wrc.top + title_bar_height(app.dpi) + 4,
                                },
                            );
                        }
                        TitleHit::PosMenu => {
                            let mut wrc: RECT = zeroed();
                            GetWindowRect(hwnd, &mut wrc);
                            cmdtree::schedule_tip(
                                app,
                                "调整命令管理位置".into(),
                                POINT {
                                    x: wrc.right - dp(app.dpi, 110),
                                    y: wrc.top + title_bar_height(app.dpi) + 4,
                                },
                            );
                        }
                        TitleHit::None => cmdtree::hide_tip(app),
                    }
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = with_app(owner) {
                let pane = pane_id_for(hwnd);
                if app.pane_title_hover(pane) != TitleHit::None {
                    app.set_pane_title_hover(pane, TitleHit::None);
                    let mut rc: RECT = zeroed();
                    GetClientRect(hwnd, &mut rc);
                    rc.bottom = title_bar_height(app.dpi);
                    InvalidateRect(hwnd, &rc, 0);
                    cmdtree::hide_tip(app);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(app) = with_app(owner) {
                cmdtree::hide_tip(app);
                let pane = pane_id_for(hwnd);
                let hit = hit_test_title(hwnd, app.dpi, xl(lparam), yl(lparam));
                match hit {
                    TitleHit::Pin => {
                        let cmd = if pane == PaneId::Sessions {
                            ID_SESS_PIN
                        } else {
                            ID_CMD_PIN
                        };
                        PostMessageW(owner, WM_COMMAND, cmd as usize, 0);
                    }
                    TitleHit::PosMenu if pane == PaneId::Commands => {
                        let mut rc: RECT = zeroed();
                        GetClientRect(hwnd, &mut rc);
                        let (_, menu_rc) = title_button_rects(rc.right - rc.left, app.dpi, true);
                        let m = menu_rc.unwrap_or(rc);
                        let mut pt = POINT {
                            x: m.left,
                            y: m.bottom + 2,
                        };
                        ClientToScreen(hwnd, &mut pt);
                        app.popup_cmd_pos_menu(pt);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_RBUTTONUP => {
            if let Some(app) = with_app(owner) {
                let pane = pane_id_for(hwnd);
                if pane == PaneId::Commands && yl(lparam) < title_bar_height(app.dpi) {
                    let mut pt = POINT {
                        x: xl(lparam),
                        y: yl(lparam),
                    };
                    ClientToScreen(hwnd, &mut pt);
                    app.popup_cmd_pos_menu(pt);
                    return 0;
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_pane(app: &App, hwnd: HWND, hdc: HDC) {
    let theme = theme_by_id(app.active_theme_id());
    let pane = pane_id_for(hwnd);
    let is_cmd = pane == PaneId::Commands;
    let pinned = app.is_pane_pinned(pane);
    let is_flyout = app.flyout_pane == Some(pane);
    let hover = app.pane_title_hover(pane);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let th = title_bar_height(app.dpi);

    // Pane body background.
    let body_br = CreateSolidBrush(theme.panel.to_colorref());
    FillRect(hdc, &rc, body_br);
    DeleteObject(body_br as HGDIOBJ);

    // Slim title bar background.
    let header_fill = if is_flyout {
        mix(theme.accent, theme.panel)
    } else {
        mix(mix(theme.fg, theme.panel), theme.panel)
    };
    let header_rc = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: th,
    };
    let hdr_br = CreateSolidBrush(header_fill.to_colorref());
    FillRect(hdc, &header_rc, hdr_br);
    DeleteObject(hdr_br as HGDIOBJ);

    // Bottom divider line of title bar.
    let div_rc = RECT {
        left: 0,
        top: (th - 1).max(0),
        right: w,
        bottom: th,
    };
    let div_br = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
    FillRect(hdc, &div_rc, div_br);
    DeleteObject(div_br as HGDIOBJ);

    // Buttons on right of title bar.
    let (pin_rc, menu_rc) = title_button_rects(w, app.dpi, is_cmd);
    let text_right = menu_rc.map(|r| r.left).unwrap_or(pin_rc.left) - dp(app.dpi, 4);

    // Title text on left.
    let title = if is_cmd { "命令管理" } else { "会话管理" };
    let wide = utf16(title);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, theme.fg.to_colorref());
    SelectObject(hdc, app.ui_font as HGDIOBJ);
    let mut text_rc = RECT {
        left: dp(app.dpi, 8),
        top: 0,
        right: text_right.max(dp(app.dpi, 8)),
        bottom: th,
    };
    DrawTextW(
        hdc,
        wide.as_ptr(),
        wide.len() as i32,
        &mut text_rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );

    // Position menu chevron button (Command Manager only).
    if let Some(m_rc) = menu_rc {
        if hover == TitleHit::PosMenu {
            fill_hover_box(hdc, &m_rc, mix(theme.fg, header_fill), theme.accent);
        }
        draw_chevron_down(hdc, &m_rc, theme.fg, app.dpi);
    }

    // Pushpin button.
    if hover == TitleHit::Pin {
        fill_hover_box(hdc, &pin_rc, mix(theme.fg, header_fill), theme.accent);
    }
    let pin_color = if hover == TitleHit::Pin || !pinned {
        theme.accent
    } else {
        theme.fg
    };
    draw_pushpin(hdc, &pin_rc, pinned, pin_color, app.dpi);

    // Crisp outer border when shown as a floating overlay above the terminal.
    if is_flyout {
        let frame_br = CreateSolidBrush(theme.accent.to_colorref());
        FrameRect(hdc, &rc, frame_br);
        DeleteObject(frame_br as HGDIOBJ);
    }
}

// ───────────────────────── Auto-Hide Vertical Edge Strip ─────────────────────────

unsafe extern "system" fn strip_proc(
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
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                paint_strip(app, hwnd, hdc);
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_MOUSEMOVE => {
            if let Some(app) = with_app(owner) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                let hit = strip_hit_test(app, hwnd, xl(lparam), yl(lparam));
                if app.strip_hover_tab != hit {
                    app.strip_hover_tab = hit;
                    InvalidateRect(hwnd, null(), 0);
                }
                app.on_strip_hover(hit);
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = with_app(owner) {
                if app.strip_hover_tab.is_some() {
                    app.strip_hover_tab = None;
                    InvalidateRect(hwnd, null(), 0);
                }
                app.flyout_hover_target = None;
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(app) = with_app(owner) {
                if let Some(pane) = strip_hit_test(app, hwnd, xl(lparam), yl(lparam)) {
                    app.toggle_flyout(pane);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn strip_tabs_for(app: &App, hwnd: HWND) -> &[PaneId] {
    if unsafe { GetDlgCtrlID(hwnd) } == ID_STRIP_RIGHT {
        &app.right_strip_tabs
    } else {
        &app.left_strip_tabs
    }
}

fn strip_hit_test(app: &App, hwnd: HWND, x: i32, y: i32) -> Option<PaneId> {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let tabs = strip_tabs_for(app, hwnd);
    for (pane, trc) in strip_tab_rects(tabs, rc.right - rc.left, app.dpi) {
        if pt_in_rect(&trc, x, y) {
            return Some(pane);
        }
    }
    None
}

unsafe fn paint_strip(app: &App, hwnd: HWND, hdc: HDC) {
    let theme = theme_by_id(app.active_theme_id());
    let is_right = GetDlgCtrlID(hwnd) == ID_STRIP_RIGHT;
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;

    let bg = CreateSolidBrush(theme.panel.to_colorref());
    FillRect(hdc, &rc, bg);
    DeleteObject(bg as HGDIOBJ);

    // Subtle divider on the inner edge of the strip.
    let line_x = if is_right { 0 } else { (w - 1).max(0) };
    let line_rc = RECT {
        left: line_x,
        top: 0,
        right: line_x + 1,
        bottom: rc.bottom,
    };
    let line_br = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
    FillRect(hdc, &line_rc, line_br);
    DeleteObject(line_br as HGDIOBJ);

    let tabs = strip_tabs_for(app, hwnd);
    let rects = strip_tab_rects(tabs, w, app.dpi);
    SetBkMode(hdc, TRANSPARENT as i32);

    for (pane, trc) in rects {
        let active = app.flyout_pane == Some(pane);
        let hovered = app.strip_hover_tab == Some(pane);
        let fill = if active {
            mix(theme.accent, theme.panel)
        } else if hovered {
            mix(theme.fg, theme.panel)
        } else {
            mix(mix(theme.fg, theme.panel), theme.panel)
        };
        let border = if active || hovered {
            theme.accent
        } else {
            mix(theme.fg, theme.panel)
        };
        fill_hover_box(hdc, &trc, fill, border);

        if active {
            let bar_x = if is_right {
                (trc.right - dp(app.dpi, 2)).max(trc.left)
            } else {
                trc.left
            };
            let bar = RECT {
                left: bar_x,
                top: trc.top + dp(app.dpi, 3),
                right: bar_x + dp(app.dpi, 2),
                bottom: trc.bottom - dp(app.dpi, 3),
            };
            let abr = CreateSolidBrush(theme.accent.to_colorref());
            FillRect(hdc, &bar, abr);
            DeleteObject(abr as HGDIOBJ);
        }

        let label = match pane {
            PaneId::Sessions => "会话管理",
            PaneId::Commands => "命令管理",
        };
        let wide = utf16(label);
        // Measure unrotated extent with ui_font, then draw rotated 90° CW with ui_font_vert.
        let mut sz: SIZE = zeroed();
        SelectObject(hdc, app.ui_font as HGDIOBJ);
        GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
        let tab_w = trc.right - trc.left;
        let tab_h = trc.bottom - trc.top;
        // For cEscapement = 2700 (90° CW), (tx, ty) is the top-right corner of the rotated box.
        let tx = trc.left + (tab_w + sz.cy) / 2;
        let ty = trc.top + (tab_h - sz.cx) / 2;
        SetTextColor(hdc, theme.fg.to_colorref());
        let font = if !app.ui_font_vert.is_null() {
            app.ui_font_vert
        } else {
            app.ui_font
        };
        SelectObject(hdc, font as HGDIOBJ);
        TextOutW(hdc, tx, ty, wide.as_ptr(), wide.len() as i32);
    }
}

// ───────────────────────── Pane Splitters ─────────────────────────

unsafe extern "system" fn cmd_split_v_proc(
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
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            1
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                let theme = theme_by_id(app.active_theme_id());
                let mut rc: RECT = zeroed();
                GetClientRect(hwnd, &mut rc);
                let brush = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
                FillRect(hdc, &rc, brush);
                DeleteObject(brush as HGDIOBJ);
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if (wparam & 0x0001) != 0 {
                if let Some(app) = with_app(owner) {
                    let mut pt = POINT {
                        x: xl(lparam),
                        y: yl(lparam),
                    };
                    ClientToScreen(hwnd, &mut pt);
                    ScreenToClient(owner, &mut pt);
                    app.drag_cmd_pane_splitter_v(pt.x);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                app.save_pane_config();
                schedule_focus_terminal(owner);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn stack_split_h_proc(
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
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZENS));
            1
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(app) = with_app(owner) {
                let theme = theme_by_id(app.active_theme_id());
                let mut rc: RECT = zeroed();
                GetClientRect(hwnd, &mut rc);
                let bg = CreateSolidBrush(theme.panel.to_colorref());
                FillRect(hdc, &rc, bg);
                DeleteObject(bg as HGDIOBJ);
                let mid = (rc.top + rc.bottom) / 2;
                let line = RECT {
                    left: rc.left,
                    top: mid,
                    right: rc.right,
                    bottom: (mid + 1).min(rc.bottom),
                };
                let lbr = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
                FillRect(hdc, &line, lbr);
                DeleteObject(lbr as HGDIOBJ);
            }
            EndPaint(hwnd, &mut ps);
            0
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if (wparam & 0x0001) != 0 {
                if let Some(app) = with_app(owner) {
                    let mut pt = POINT {
                        x: xl(lparam),
                        y: yl(lparam),
                    };
                    ClientToScreen(hwnd, &mut pt);
                    ScreenToClient(owner, &mut pt);
                    app.drag_stack_splitter_h(pt.y);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                app.save_pane_config();
                schedule_focus_terminal(owner);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) fn cmd_pos_label(pos: CmdPanePos) -> &'static str {
    match pos {
        CmdPanePos::BesideSessions => "并排在会话右侧",
        CmdPanePos::BelowSessions => "在会话下方",
        CmdPanePos::RightEdge => "停靠到右侧",
    }
}
