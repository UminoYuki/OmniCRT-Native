//! SecureCRT-style pane containers, slim title bars with a pushpin, and the
//! vertical auto-hide edge strip on the left.

use super::chrome::mix;
use super::*;
use omnicrt_native::panes::PaneId;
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

pub(super) const ID_PANE_SESS: i32 = 1240;
pub(super) const ID_PANE_CMD: i32 = 1241;
pub(super) const ID_STRIP_LEFT: i32 = 1242;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TitleHit {
    None,
    Pin,
}

pub(super) unsafe fn register(instance: HINSTANCE) {
    let classes: &[(windows_sys::core::PCWSTR, WNDPROC)] = &[
        (PANE_CLASS, Some(pane_proc)),
        (STRIP_CLASS, Some(strip_proc)),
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

fn pin_button_rect(w: i32, dpi: u32) -> RECT {
    let th = title_bar_height(dpi);
    let bw = dp(dpi, 20);
    let bh = dp(dpi, 18);
    let pad = dp(dpi, 3);
    let top = (th - bh) / 2;
    RECT {
        left: (w - pad - bw).max(0),
        top,
        right: (w - pad).max(0),
        bottom: top + bh,
    }
}

fn hit_test_title(hwnd: HWND, dpi: u32, x: i32, y: i32) -> TitleHit {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let th = title_bar_height(dpi);
    if y < 0 || y >= th {
        return TitleHit::None;
    }
    let pin = pin_button_rect(rc.right - rc.left, dpi);
    if pt_in_rect(&pin, x, y) {
        TitleHit::Pin
    } else {
        TitleHit::None
    }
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
                    _ => {}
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
    let pin_rc = pin_button_rect(w, app.dpi);
    let text_right = pin_rc.left - dp(app.dpi, 4);

    // Title text on left.
    let title = if pane == PaneId::Commands {
        "命令管理"
    } else {
        "会话管理"
    };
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

    // SecureCRT-style group separators between command toolbar icons:
    // send | new | cut copy paste | delete props.
    if pane == PaneId::Commands {
        paint_cmd_toolbar_separators(app, hdc);
    }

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

fn strip_tabs_for(app: &App) -> &[PaneId] {
    &app.left_strip_tabs
}

fn strip_hit_test(app: &App, hwnd: HWND, x: i32, y: i32) -> Option<PaneId> {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let tabs = strip_tabs_for(app);
    for (pane, trc) in strip_tab_rects(tabs, rc.right - rc.left, app.dpi) {
        if pt_in_rect(&trc, x, y) {
            return Some(pane);
        }
    }
    None
}

unsafe fn paint_strip(app: &App, hwnd: HWND, hdc: HDC) {
    let theme = theme_by_id(app.active_theme_id());
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;

    let bg = CreateSolidBrush(theme.panel.to_colorref());
    FillRect(hdc, &rc, bg);
    DeleteObject(bg as HGDIOBJ);

    // Subtle divider on the inner edge of the strip.
    let line_x = (w - 1).max(0);
    let line_rc = RECT {
        left: line_x,
        top: 0,
        right: line_x + 1,
        bottom: rc.bottom,
    };
    let line_br = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
    FillRect(hdc, &line_rc, line_br);
    DeleteObject(line_br as HGDIOBJ);

    let tabs = strip_tabs_for(app);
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
            let bar_x = trc.left;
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
        // Stack the characters upright (top to bottom) with the normal UI font:
        // rotated CJK glyphs are hard to read on a narrow strip.
        let chars: Vec<Vec<u16>> = label.chars().map(|c| utf16(&c.to_string())).collect();
        SelectObject(hdc, app.ui_font as HGDIOBJ);
        SetTextColor(hdc, theme.fg.to_colorref());
        let mut line_h = 0;
        for ch in &chars {
            let mut sz: SIZE = zeroed();
            GetTextExtentPoint32W(hdc, ch.as_ptr(), ch.len() as i32, &mut sz);
            line_h = line_h.max(sz.cy);
        }
        let step = line_h + dp(app.dpi, 1);
        let total = step * chars.len() as i32;
        let tab_w = trc.right - trc.left;
        let tab_h = trc.bottom - trc.top;
        let mut cy = trc.top + (tab_h - total) / 2;
        for ch in &chars {
            let mut sz: SIZE = zeroed();
            GetTextExtentPoint32W(hdc, ch.as_ptr(), ch.len() as i32, &mut sz);
            let cx = trc.left + (tab_w - sz.cx) / 2 + dp(app.dpi, 1);
            TextOutW(hdc, cx, cy, ch.as_ptr(), ch.len() as i32);
            cy += step;
        }
    }
}


unsafe fn paint_cmd_toolbar_separators(app: &App, hdc: HDC) {
    let theme = theme_by_id(app.active_theme_id());
    let btns = app.cmd_toolbar_buttons();
    if btns.len() < 7 {
        return;
    }
    let brush = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
    // Separator sits in the gap after these button indices.
    for (left_idx, right_idx) in [(0usize, 1usize), (1, 2), (4, 5)] {
        let mut a: RECT = zeroed();
        let mut b: RECT = zeroed();
        if GetWindowRect(btns[left_idx], &mut a) == 0 || GetWindowRect(btns[right_idx], &mut b) == 0 {
            continue;
        }
        let mut pt = POINT { x: a.right, y: a.top };
        ScreenToClient(app.cmd_pane_hwnd(), &mut pt);
        let mut pt2 = POINT { x: b.left, y: a.bottom };
        ScreenToClient(app.cmd_pane_hwnd(), &mut pt2);
        let x = (pt.x + pt2.x) / 2;
        let inset = dp(app.dpi, 4);
        let line = RECT {
            left: x,
            top: pt.y + inset,
            right: x + 1,
            bottom: (pt2.y - inset).max(pt.y + inset + 1),
        };
        FillRect(hdc, &line, brush);
    }
    DeleteObject(brush as HGDIOBJ);
}
