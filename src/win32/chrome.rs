//! Flat owner-drawn chrome: toolbar buttons, tab strip, and the sidebar splitter.

use super::*;
use omnicrt_native::backend::ConnStatus;
use omnicrt_native::theme::{theme_by_id, Rgb};
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const HOVER_PROP: windows_sys::core::PCWSTR = windows_sys::core::w!("OmniHover");

pub unsafe fn subclass_button(hwnd: HWND) {
    let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, button_proc as *const () as isize);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, prev);
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let prev = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    match msg {
        WM_MOUSEMOVE => {
            if GetPropW(hwnd, HOVER_PROP).is_null() {
                SetPropW(hwnd, HOVER_PROP, 1 as _);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                let id = GetDlgCtrlID(hwnd);
                if let Some(tip) = cmd_toolbar_tooltip(id) {
                    let parent = GetAncestor(hwnd, GA_ROOT);
                    if let Some(app) = with_app(parent) {
                        let mut rc: RECT = zeroed();
                        GetWindowRect(hwnd, &mut rc);
                        let tip = if id == ID_CM_SEND
                            && matches!(app.selected_tree, Some(TreeRef::Session(_)))
                        {
                            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::TipConnect)
                        } else if id == ID_CM_PROPS
                            && matches!(app.selected_tree, Some(TreeRef::Folder(_)))
                        {
                            omnicrt_native::i18n::pick("重命名文件夹", "Rename Folder")
                        } else {
                            tip
                        };
                        cmdtree::schedule_tip(
                            app,
                            tip.to_string(),
                            POINT { x: rc.left, y: rc.bottom + 4 },
                        );
                    }
                }
            }
        }
        WM_MOUSELEAVE => {
            RemovePropW(hwnd, HOVER_PROP);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            let id = GetDlgCtrlID(hwnd);
            if cmd_toolbar_tooltip(id).is_some() {
                let parent = GetAncestor(hwnd, GA_ROOT);
                if let Some(app) = with_app(parent) {
                    cmdtree::hide_tip(app);
                }
            }
        }
        WM_LBUTTONDOWN => {
            let id = GetDlgCtrlID(hwnd);
            if cmd_toolbar_tooltip(id).is_some() {
                let parent = GetAncestor(hwnd, GA_ROOT);
                if let Some(app) = with_app(parent) {
                    cmdtree::hide_tip(app);
                }
            }
        }
        WM_RBUTTONUP => {
            let id = GetDlgCtrlID(hwnd);
            if (ID_BTN_BASE..ID_BTN_BASE + 500).contains(&id) {
                let parent = GetAncestor(hwnd, GA_ROOT);
                let mut pt = POINT {
                    x: xl(lparam),
                    y: yl(lparam),
                };
                ClientToScreen(hwnd, &mut pt);
                let packed = ((pt.y as u32) << 16) | (pt.x as u32 & 0xffff);
                SendMessageW(parent, WM_CONTEXTMENU, hwnd as usize, packed as isize);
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

pub fn button_hovered(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, HOVER_PROP).is_null() }
}

pub unsafe fn paint_button(app: &App, dis: &DRAWITEMSTRUCT) {
    let theme = theme_by_id(app.active_theme_id());
    let id = dis.CtlID as i32;
    let toggled = match id {
        ID_LOG => app.active().map(|t| t.logging).unwrap_or(false),
        ID_TS => app.active().map(|t| t.timestamps).unwrap_or(false),
        ID_TFTP => app.tftp_running() || dialogs::is_tftp_open(),
        ID_CREDS => dialogs::is_creds_open(),
        ID_NOTES => dialogs::is_notes_open(),
        ID_TOOLS => dialogs::is_tools_open(),
        ID_AI => dialogs::is_ai_open(),
        _ => false,
    };
    let selected = (ID_BTN_BASE..ID_BTN_BASE + 500).contains(&id)
        && app
            .quick_btns
            .get((id - ID_BTN_BASE) as usize)
            .and_then(|(_, button_id)| app.selected_button_id.as_ref().map(|sel| sel == button_id))
            .unwrap_or(false);
    if is_cmd_icon_button(id) {
        // SecureCRT-style flat toolbar: no border, no resting fill; a soft
        // highlight only while hovered or pressed.
        let disabled = IsWindowEnabled(dis.hwndItem) == 0;
        let pressed = !disabled && (dis.itemState & ODS_SELECTED != 0);
        let hover = !disabled && button_hovered(dis.hwndItem);
        let mut fill = theme.panel;
        if pressed {
            fill = mix(theme.accent, theme.panel);
        } else if hover {
            fill = mix(theme.fg, theme.panel);
        }
        let bg_br = CreateSolidBrush(theme.panel.to_colorref());
        FillRect(dis.hDC, &dis.rcItem, bg_br);
        DeleteObject(bg_br as HGDIOBJ);
        if pressed || hover {
            let hl = CreateSolidBrush(fill.to_colorref());
            FillRect(dis.hDC, &dis.rcItem, hl);
            DeleteObject(hl as HGDIOBJ);
        }
        let icon_color = if disabled {
            mix(theme.fg, theme.panel)
        } else {
            theme.fg
        };
        paint_cmd_icon(dis.hDC, &dis.rcItem, id, icon_color, fill, app.dpi);
        return;
    }
    let disabled = IsWindowEnabled(dis.hwndItem) == 0;
    let pressed = !disabled && (dis.itemState & ODS_SELECTED != 0);
    let hover = !disabled && button_hovered(dis.hwndItem);
    let mut fill = theme.panel;
    if !disabled {
        if toggled || selected {
            fill = mix(theme.accent, theme.panel);
        } else if pressed {
            fill = mix(theme.accent, theme.bg);
        } else if hover {
            fill = mix(theme.fg, theme.panel);
        }
    }
    let border = if !disabled && (toggled || selected || hover) {
        theme.accent
    } else {
        mix(theme.fg, theme.panel)
    };
    fill_round(dis.hDC, &dis.rcItem, fill, border);

    let mut accent = None;
    if (ID_BTN_BASE..ID_BTN_BASE + 500).contains(&id) {
        let idx = (id - ID_BTN_BASE) as usize;
        if let Some((_, button_id)) = app.quick_btns.get(idx) {
            if let Some(button) = app.store.buttons.iter().find(|b| b.id == *button_id) {
                accent = parse_hex_color(&button.color);
            }
        }
    }
    if let Some(color) = accent {
        let bar = RECT {
            left: dis.rcItem.left + 1,
            top: dis.rcItem.top + 3,
            right: dis.rcItem.left + 4,
            bottom: dis.rcItem.bottom - 3,
        };
        let brush = CreateSolidBrush(color.to_colorref());
        FillRect(dis.hDC, &bar, brush);
        DeleteObject(brush as HGDIOBJ);
    }

    let label = button_label(app, id);
    let wide = utf16(&label);
    SetBkMode(dis.hDC, TRANSPARENT as i32);
    let text_color = if disabled {
        mix(theme.fg, theme.panel)
    } else {
        theme.fg
    };
    SetTextColor(dis.hDC, text_color.to_colorref());
    SelectObject(dis.hDC, app.ui_font as HGDIOBJ);
    let mut text_rc = dis.rcItem;
    if accent.is_some() {
        text_rc.left += 4;
    }
    if !wide.is_empty() {
        DrawTextW(
            dis.hDC,
            wide.as_ptr(),
            wide.len() as i32,
            &mut text_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

pub(super) fn button_label(app: &App, id: i32) -> String {
    if (ID_BTN_BASE..ID_BTN_BASE + 500).contains(&id) {
        let idx = (id - ID_BTN_BASE) as usize;
        if let Some((_, button_id)) = app.quick_btns.get(idx) {
            if let Some(button) = app.store.buttons.iter().find(|b| b.id == *button_id) {
                return button.label.clone();
            }
        }
    }
    use omnicrt_native::i18n::{tr, Text};
    match id {
        ID_SIDEBAR => "☰".into(),
        ID_MENU => tr(Text::TbMenu).into(),
        ID_QUICK => tr(Text::TbQuickConnect).into(),
        ID_RECONNECT => tr(Text::TbReconnect).into(),
        ID_DISCONNECT => tr(Text::TbDisconnect).into(),
        ID_LOG => {
            if app.active().map(|t| t.logging).unwrap_or(false) {
                tr(Text::TbLogOn).into()
            } else {
                tr(Text::TbLog).into()
            }
        }
        ID_TS => tr(Text::TbTimestamps).into(),
        ID_SCRIPT => tr(Text::TbScript).into(),
        ID_DATA => tr(Text::TbData).into(),
        ID_TFTP => {
            if app.tftp_running() {
                tr(Text::TbTftpOn).into()
            } else {
                tr(Text::TbTftp).into()
            }
        }
        ID_CREDS => tr(Text::TbCreds).into(),
        ID_MACVAULT_BTN => tr(Text::TbPasswords).into(),
        ID_NOTES => tr(Text::TbNotes).into(),
        ID_AI => tr(Text::TbAi).into(),
        ID_TOOLS => tr(Text::TbTools).into(),
        ID_CMD_SEND => {
            if app.send_job_running() {
                omnicrt_native::i18n::pick("停止", "Stop").into()
            } else {
                tr(Text::CmdSend).into()
            }
        }
        ID_SB_STEP => omnicrt_native::i18n::pick("逐行发送", "Send line by line").into(),
        ID_CMD_CLEAR => tr(Text::CmdClear).into(),
        ID_ADD_SESSION => tr(Text::SideAddSession).into(),
        ID_ADD_FOLDER => tr(Text::SideAddFolder).into(),
        ID_EDIT | ID_BTN_EDIT => tr(Text::SideEdit).into(),
        ID_DELETE | ID_BTN_DEL => tr(Text::SideDel).into(),
        ID_BTN_ADD => "+".into(),
        _ => String::new(),
    }
}

fn is_cmd_icon_button(id: i32) -> bool {
    matches!(
        id,
        ID_CM_SEND | ID_CM_NEW | ID_CM_CUT | ID_CM_COPY | ID_CM_PASTE | ID_CM_DEL | ID_CM_PROPS
    )
}

pub(super) fn cmd_toolbar_tooltip(id: i32) -> Option<&'static str> {
    let p = omnicrt_native::i18n::pick;
    match id {
        ID_CM_SEND => Some(p("发送命令到活动会话", "Send command to active tab")),
        ID_CM_NEW => Some(p("新建命令", "New Command")),
        ID_CM_CUT => Some(p("剪切 (Ctrl+X)", "Cut (Ctrl+X)")),
        ID_CM_COPY => Some(p("复制 (Ctrl+C)", "Copy (Ctrl+C)")),
        ID_CM_PASTE => Some(p("粘贴 (Ctrl+V)", "Paste (Ctrl+V)")),
        ID_CM_DEL => Some(p("删除 (Del)", "Delete (Del)")),
        ID_CM_PROPS => Some(p("属性", "Properties")),
        _ => None,
    }
}

unsafe fn paint_cmd_icon(hdc: HDC, rc: &RECT, id: i32, fg: Rgb, bg: Rgb, dpi: u32) {
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    let s = dp(dpi, 6).max(5);
    let stroke = dp(dpi, 2).max(1);
    let thin = dp(dpi, 1).max(1);

    match id {
        ID_CM_SEND => {
            // Paper plane pointing top-right (SecureCRT style)
            let pts = [
                POINT { x: cx - s, y: cy },
                POINT { x: cx + s, y: cy - s + 1 },
                POINT { x: cx + 1, y: cy + s },
                POINT { x: cx - 1, y: cy + 2 },
            ];
            let pen = CreatePen(PS_SOLID, thin, fg.to_colorref());
            let br = CreateSolidBrush(fg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            let ob = SelectObject(hdc, br as HGDIOBJ);
            Polygon(hdc, pts.as_ptr(), pts.len() as i32);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(br as HGDIOBJ);
            DeleteObject(pen as HGDIOBJ);

            // Inner fold line
            let fpen = CreatePen(PS_SOLID, thin, bg.to_colorref());
            let op = SelectObject(hdc, fpen as HGDIOBJ);
            MoveToEx(hdc, cx - 1, cy + 2, null_mut());
            LineTo(hdc, cx + s - 1, cy - s + 2);
            SelectObject(hdc, op);
            DeleteObject(fpen as HGDIOBJ);
        }
        ID_CM_NEW => {
            // Bold '+'
            let pen = CreatePen(PS_SOLID, stroke, fg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            MoveToEx(hdc, cx - s + 1, cy, null_mut());
            LineTo(hdc, cx + s, cy);
            MoveToEx(hdc, cx, cy - s + 1, null_mut());
            LineTo(hdc, cx, cy + s);
            SelectObject(hdc, op);
            DeleteObject(pen as HGDIOBJ);
        }
        ID_CM_CUT => {
            // Scissors: two crossed blades + two rings
            let pen = CreatePen(PS_SOLID, thin, fg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            MoveToEx(hdc, cx - s + 2, cy - s + 1, null_mut());
            LineTo(hdc, cx + s - 1, cy + s - 3);
            MoveToEx(hdc, cx + s - 2, cy - s + 1, null_mut());
            LineTo(hdc, cx - s + 1, cy + s - 3);
            let br = CreateSolidBrush(bg.to_colorref());
            let ob = SelectObject(hdc, br as HGDIOBJ);
            let r = dp(dpi, 2).max(2);
            Ellipse(hdc, cx - s + 1, cy + s - r * 2, cx - s + 1 + r * 2, cy + s);
            Ellipse(hdc, cx + s - 1 - r * 2, cy + s - r * 2, cx + s - 1, cy + s);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(br as HGDIOBJ);
            DeleteObject(pen as HGDIOBJ);
        }
        ID_CM_COPY => {
            // Two overlapping pages
            let pen = CreatePen(PS_SOLID, thin, fg.to_colorref());
            let br = CreateSolidBrush(bg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            let ob = SelectObject(hdc, br as HGDIOBJ);
            let off = dp(dpi, 2).max(2);
            Rectangle(hdc, cx - s + off, cy - s, cx + s, cy + s - off);
            Rectangle(hdc, cx - s, cy - s + off, cx + s - off, cy + s);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(br as HGDIOBJ);
            DeleteObject(pen as HGDIOBJ);
        }
        ID_CM_PASTE => {
            // Clipboard outline + top clip
            let pen = CreatePen(PS_SOLID, thin, fg.to_colorref());
            let br = CreateSolidBrush(bg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            let ob = SelectObject(hdc, br as HGDIOBJ);
            Rectangle(hdc, cx - s + 1, cy - s + 2, cx + s, cy + s);
            let clip_br = CreateSolidBrush(fg.to_colorref());
            SelectObject(hdc, clip_br as HGDIOBJ);
            Rectangle(hdc, cx - s / 2, cy - s, cx + s / 2 + 1, cy - s + 4);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(clip_br as HGDIOBJ);
            DeleteObject(br as HGDIOBJ);
            DeleteObject(pen as HGDIOBJ);
        }
        ID_CM_DEL => {
            // Bold 'X'
            let pen = CreatePen(PS_SOLID, stroke, fg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            let d = s - 1;
            MoveToEx(hdc, cx - d, cy - d, null_mut());
            LineTo(hdc, cx + d + 1, cy + d + 1);
            MoveToEx(hdc, cx + d, cy - d, null_mut());
            LineTo(hdc, cx - d - 1, cy + d + 1);
            SelectObject(hdc, op);
            DeleteObject(pen as HGDIOBJ);
        }
        ID_CM_PROPS => {
            // Gear: 4 crossed spokes + outer circle + inner hole
            let pen = CreatePen(PS_SOLID, stroke, fg.to_colorref());
            let op = SelectObject(hdc, pen as HGDIOBJ);
            MoveToEx(hdc, cx - s, cy, null_mut());
            LineTo(hdc, cx + s + 1, cy);
            MoveToEx(hdc, cx, cy - s, null_mut());
            LineTo(hdc, cx, cy + s + 1);
            let diag = (s * 7) / 10;
            MoveToEx(hdc, cx - diag, cy - diag, null_mut());
            LineTo(hdc, cx + diag + 1, cy + diag + 1);
            MoveToEx(hdc, cx + diag, cy - diag, null_mut());
            LineTo(hdc, cx - diag - 1, cy + diag + 1);
            SelectObject(hdc, op);
            DeleteObject(pen as HGDIOBJ);

            let tpen = CreatePen(PS_SOLID, thin, fg.to_colorref());
            let fbr = CreateSolidBrush(fg.to_colorref());
            let op = SelectObject(hdc, tpen as HGDIOBJ);
            let ob = SelectObject(hdc, fbr as HGDIOBJ);
            let r_out = (s * 2) / 3;
            Ellipse(hdc, cx - r_out, cy - r_out, cx + r_out + 1, cy + r_out + 1);
            let bbr = CreateSolidBrush(bg.to_colorref());
            SelectObject(hdc, bbr as HGDIOBJ);
            let r_in = (s / 3).max(2);
            Ellipse(hdc, cx - r_in, cy - r_in, cx + r_in + 1, cy + r_in + 1);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(bbr as HGDIOBJ);
            DeleteObject(fbr as HGDIOBJ);
            DeleteObject(tpen as HGDIOBJ);
        }
        _ => {}
    }
}

pub unsafe extern "system" fn tabs_proc(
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
                app.paint_tabs(hwnd, hdc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = with_app(owner) {
                app.click_tab(xl(lparam), yl(lparam), false);
            }
            0
        }
        WM_MBUTTONDOWN => {
            if let Some(app) = with_app(owner) {
                app.click_tab(xl(lparam), yl(lparam), true);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub unsafe extern "system" fn split_proc(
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
            EndPaint(hwnd, &ps);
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
                    app.drag_splitter(pt.x);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                app.save_sidebar_width();
                schedule_focus_terminal(owner);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub unsafe extern "system" fn cmd_split_proc(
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

                let mid_y = (rc.top + rc.bottom) / 2;
                let line_rc = RECT {
                    left: rc.left,
                    top: mid_y,
                    right: rc.right,
                    bottom: (mid_y + 1).min(rc.bottom),
                };
                let line_br = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
                FillRect(hdc, &line_rc, line_br);
                DeleteObject(line_br as HGDIOBJ);

                let grip_w = 36.min((rc.right - rc.left) / 3).max(12);
                let cx = (rc.left + rc.right) / 2;
                let grip_rc = RECT {
                    left: cx - grip_w / 2,
                    top: (mid_y - 1).max(rc.top),
                    right: cx + grip_w / 2,
                    bottom: (mid_y + 2).min(rc.bottom),
                };
                let grip_br = CreateSolidBrush(mix(theme.accent, theme.fg).to_colorref());
                FillRect(hdc, &grip_rc, grip_br);
                DeleteObject(grip_br as HGDIOBJ);
            }
            EndPaint(hwnd, &ps);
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
                    app.drag_cmd_splitter(pt.y);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                app.save_cmd_bar_height();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub unsafe extern "system" fn notes_split_proc(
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
                let bg = CreateSolidBrush(theme.panel.to_colorref());
                FillRect(hdc, &rc, bg);
                DeleteObject(bg as HGDIOBJ);

                let mid_x = (rc.left + rc.right) / 2;
                let line_rc = RECT {
                    left: mid_x,
                    top: rc.top,
                    right: (mid_x + 1).min(rc.right),
                    bottom: rc.bottom,
                };
                let line_br = CreateSolidBrush(mix(theme.fg, theme.panel).to_colorref());
                FillRect(hdc, &line_rc, line_br);
                DeleteObject(line_br as HGDIOBJ);

                let grip_h = 36.min((rc.bottom - rc.top) / 3).max(12);
                let cy = (rc.top + rc.bottom) / 2;
                let grip_rc = RECT {
                    left: (mid_x - 1).max(rc.left),
                    top: cy - grip_h / 2,
                    right: (mid_x + 2).min(rc.right),
                    bottom: cy + grip_h / 2,
                };
                let grip_br = CreateSolidBrush(mix(theme.accent, theme.fg).to_colorref());
                FillRect(hdc, &grip_rc, grip_br);
                DeleteObject(grip_br as HGDIOBJ);
            }
            EndPaint(hwnd, &ps);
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
                    app.drag_notes_splitter(pt.x);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(app) = with_app(owner) {
                app.save_notes_dock_width();
                schedule_focus_terminal(owner);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn status_color(status: ConnStatus) -> Rgb {
    match status {
        ConnStatus::Connected => Rgb::new(0x3d, 0xd6, 0x8c),
        ConnStatus::Connecting => Rgb::new(0xe6, 0xb8, 0x4d),
        ConnStatus::Error => Rgb::new(0xe0, 0x5a, 0x5a),
        ConnStatus::Disconnected => Rgb::new(0x8a, 0x8f, 0x98),
    }
}

pub fn parse_hex_color(text: &str) -> Option<Rgb> {
    let s = text.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Rgb::new(r, g, b))
}

pub fn mix(a: Rgb, b: Rgb) -> Rgb {
    Rgb::new(
        ((a.r as u16 * 2 + b.r as u16 * 3) / 5) as u8,
        ((a.g as u16 * 2 + b.g as u16 * 3) / 5) as u8,
        ((a.b as u16 * 2 + b.b as u16 * 3) / 5) as u8,
    )
}

pub unsafe fn paint_dialog_button(app: &App, dis: &DRAWITEMSTRUCT, primary: bool) {
    let colors = omnicrt_native::theme::dialog_colors(theme_by_id(app.active_theme_id()));
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let hover = button_hovered(dis.hwndItem);
    let mut fill = if primary {
        colors.accent
    } else {
        colors.button
    };
    if pressed {
        fill = mix(colors.accent, fill);
    } else if hover {
        fill = mix(colors.accent, fill);
    }
    let border = if primary || hover || dis.itemState & ODS_FOCUS != 0 {
        colors.accent
    } else {
        colors.border
    };
    let text = if primary {
        if colors.dark {
            Rgb::new(0x12, 0x14, 0x18)
        } else {
            Rgb::new(0xff, 0xff, 0xff)
        }
    } else {
        colors.field_text
    };
    fill_round(dis.hDC, &dis.rcItem, fill, border);
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(dis.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
    SetBkMode(dis.hDC, TRANSPARENT as i32);
    SetTextColor(dis.hDC, text.to_colorref());
    SelectObject(dis.hDC, app.ui_font as HGDIOBJ);
    let mut text_rc = dis.rcItem;
    DrawTextW(
        dis.hDC,
        buf.as_ptr(),
        n,
        &mut text_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}


pub unsafe fn paint_sendbar_check(app: &App, dis: &DRAWITEMSTRUCT, checked: bool) {
    let theme = theme_by_id(app.active_theme_id());
    let bg = CreateSolidBrush(theme.panel.to_colorref());
    FillRect(dis.hDC, &dis.rcItem, bg);
    DeleteObject(bg as HGDIOBJ);
    let dpi = app.dpi;
    let box_sz = dp(dpi, 14).max(12);
    let top = dis.rcItem.top + ((dis.rcItem.bottom - dis.rcItem.top) - box_sz) / 2;
    let box_rc = RECT {
        left: dis.rcItem.left + dp(dpi, 2),
        top,
        right: dis.rcItem.left + dp(dpi, 2) + box_sz,
        bottom: top + box_sz,
    };
    let colors = omnicrt_native::theme::dialog_colors(theme);
    let disabled = IsWindowEnabled(dis.hwndItem) == 0;
    let fill = if checked { colors.accent } else { colors.field };
    let fill = if disabled { mix(fill, theme.panel) } else { fill };
    let border = if disabled {
        mix(theme.fg, theme.panel)
    } else if dis.itemState & ODS_FOCUS != 0 || button_hovered(dis.hwndItem) {
        colors.accent
    } else {
        colors.border
    };
    fill_round(dis.hDC, &box_rc, fill, border);
    if checked {
        let pen = CreatePen(PS_SOLID, dp(dpi, 2).max(1), Rgb::new(0xff, 0xff, 0xff).to_colorref());
        let old = SelectObject(dis.hDC, pen as HGDIOBJ);
        let x = box_rc.left;
        let y = box_rc.top;
        MoveToEx(dis.hDC, x + box_sz / 5, y + box_sz / 2, null_mut());
        LineTo(dis.hDC, x + box_sz * 2 / 5, y + box_sz * 3 / 4);
        LineTo(dis.hDC, x + box_sz * 4 / 5, y + box_sz / 4);
        SelectObject(dis.hDC, old);
        DeleteObject(pen as HGDIOBJ);
    }
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(dis.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
    SetBkMode(dis.hDC, TRANSPARENT as i32);
    let text_color = if disabled {
        mix(theme.fg, theme.panel)
    } else {
        theme.fg
    };
    SetTextColor(dis.hDC, text_color.to_colorref());
    SelectObject(dis.hDC, app.ui_font as HGDIOBJ);
    let mut text_rc = dis.rcItem;
    text_rc.left = box_rc.right + dp(dpi, 4);
    if n > 0 {
        DrawTextW(
            dis.hDC,
            buf.as_ptr(),
            n,
            &mut text_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

pub unsafe fn paint_dialog_check(app: &App, dis: &DRAWITEMSTRUCT, checked: bool) {
    let colors = omnicrt_native::theme::dialog_colors(theme_by_id(app.active_theme_id()));
    let bg = CreateSolidBrush(colors.bg.to_colorref());
    FillRect(dis.hDC, &dis.rcItem, bg);
    DeleteObject(bg as HGDIOBJ);
    let box_rc = RECT {
        left: dis.rcItem.left + 2,
        top: dis.rcItem.top + 2,
        right: dis.rcItem.right - 2,
        bottom: dis.rcItem.bottom - 2,
    };
    let fill = if checked { colors.accent } else { colors.field };
    let border = if dis.itemState & ODS_FOCUS != 0 || button_hovered(dis.hwndItem) {
        colors.accent
    } else {
        colors.border
    };
    fill_round(dis.hDC, &box_rc, fill, border);
    if checked {
        let pen = CreatePen(PS_SOLID, 2, Rgb::new(0xff, 0xff, 0xff).to_colorref());
        let old = SelectObject(dis.hDC, pen as HGDIOBJ);
        MoveToEx(dis.hDC, box_rc.left + 4, box_rc.top + 8, null_mut());
        LineTo(dis.hDC, box_rc.left + 7, box_rc.bottom - 4);
        LineTo(dis.hDC, box_rc.right - 3, box_rc.top + 4);
        SelectObject(dis.hDC, old);
        DeleteObject(pen as HGDIOBJ);
    }
}

pub unsafe fn paint_dialog_menu(app: &App, dis: &DRAWITEMSTRUCT) {
    let colors = omnicrt_native::theme::dialog_colors(theme_by_id(app.active_theme_id()));
    let selected = dis.itemState & ODS_SELECTED != 0;
    let fill = if selected {
        if colors.dark {
            Rgb::new(0x2d, 0x31, 0x40)
        } else {
            mix(colors.accent, colors.bg)
        }
    } else {
        colors.bg
    };
    let brush = CreateSolidBrush(fill.to_colorref());
    FillRect(dis.hDC, &dis.rcItem, brush);
    DeleteObject(brush as HGDIOBJ);
    if dis.itemData == usize::MAX {
        let y = (dis.rcItem.top + dis.rcItem.bottom) / 2;
        let pen = CreatePen(PS_SOLID, 1, colors.border.to_colorref());
        let old = SelectObject(dis.hDC, pen as HGDIOBJ);
        MoveToEx(dis.hDC, dis.rcItem.left + 8, y, null_mut());
        LineTo(dis.hDC, dis.rcItem.right - 8, y);
        SelectObject(dis.hDC, old);
        DeleteObject(pen as HGDIOBJ);
        return;
    }
    let Some(label) = app.menu_label(dis.itemData) else {
        return;
    };
    let wide = utf16(label);
    let text = if colors.dark {
        Rgb::new(0xe8, 0xec, 0xf4)
    } else {
        Rgb::new(0x1a, 0x1d, 0x24)
    };
    SetBkMode(dis.hDC, TRANSPARENT as i32);
    SetTextColor(dis.hDC, text.to_colorref());
    SelectObject(dis.hDC, app.ui_font as HGDIOBJ);
    let mut rc = dis.rcItem;
    rc.left += 12;
    rc.right -= 16;
    DrawTextW(
        dis.hDC,
        wide.as_ptr(),
        wide.len() as i32,
        &mut rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

unsafe fn fill_round(hdc: HDC, rc: &RECT, fill: Rgb, border: Rgb) {
    let brush = CreateSolidBrush(fill.to_colorref());
    let pen = CreatePen(PS_SOLID, 1, border.to_colorref());
    let old_b = SelectObject(hdc, brush as HGDIOBJ);
    let old_p = SelectObject(hdc, pen as HGDIOBJ);
    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 6, 6);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush as HGDIOBJ);
    DeleteObject(pen as HGDIOBJ);
}

// Dark rendering for the two native dropdown-list controls in the main window.
// Light mode delegates all painting to the original Windows control.
const COMBO_PREV: PCWSTR = w!("OmniComboPrev");

pub(super) unsafe fn subclass_combo(hwnd: HWND) {
    if hwnd.is_null() || !GetPropW(hwnd, COMBO_PREV).is_null() {
        return;
    }
    let prev = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
    if prev != 0 && SetPropW(hwnd, COMBO_PREV, prev as HANDLE) != 0 {
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, combo_proc as *const () as isize);
    }
}

unsafe fn dark_combo_theme(hwnd: HWND) -> Option<(&'static omnicrt_native::theme::Theme, HFONT, u32)> {
    let app = with_app(GetParent(hwnd))?;
    let theme = theme_by_id(app.active_theme_id());
    if theme.id == "light" {
        None
    } else {
        Some((theme, app.ui_font, app.dpi))
    }
}

unsafe fn paint_combo(hwnd: HWND, hdc: HDC) {
    let Some((theme, font, dpi)) = dark_combo_theme(hwnd) else {
        return;
    };
    let colors = omnicrt_native::theme::dialog_colors(theme);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    SetDCBrushColor(hdc, theme.bg.to_colorref());
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    FillRect(hdc, &rc, brush);
    let border = if GetFocus() == hwnd { theme.accent } else { colors.border };
    SetDCBrushColor(hdc, border.to_colorref());
    FrameRect(hdc, &rc, brush);

    let arrow_w = dp(dpi, 20).min(rc.right);
    let cx = rc.right - arrow_w / 2 - 1;
    let cy = (rc.top + rc.bottom) / 2;
    let a = dp(dpi, 4).max(3);
    let fg = if IsWindowEnabled(hwnd) != 0 {
        theme.fg
    } else {
        chrome::mix(theme.fg, theme.bg)
    };
    let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
    let old_brush = SelectObject(hdc, brush as HGDIOBJ);
    SetDCBrushColor(hdc, fg.to_colorref());
    let points = [
        POINT { x: cx - a, y: cy - a / 2 },
        POINT { x: cx + a, y: cy - a / 2 },
        POINT { x: cx, y: cy + (a + 1) / 2 },
    ];
    Polygon(hdc, points.as_ptr(), points.len() as i32);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);

    let mut text = [0u16; 256];
    let n = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32).max(0);
    let old_font = SelectObject(hdc, font as HGDIOBJ);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, fg.to_colorref());
    let mut tr = rc;
    tr.left += dp(dpi, 5);
    tr.right -= arrow_w;
    DrawTextW(
        hdc,
        text.as_ptr(),
        n,
        &mut tr,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old_font);
}

unsafe fn repaint_combo(hwnd: HWND) {
    if IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 && dark_combo_theme(hwnd).is_some() {
        let hdc = GetDC(hwnd);
        if !hdc.is_null() {
            paint_combo(hwnd, hdc);
            ReleaseDC(hwnd, hdc);
        }
        ValidateRect(hwnd, null());
    }
}

unsafe extern "system" fn combo_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let prev = GetPropW(hwnd, COMBO_PREV) as isize;
    let call = |msg, wparam, lparam| -> LRESULT {
        if prev == 0 {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        } else {
            let proc: WNDPROC = std::mem::transmute(prev);
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        }
    };
    match msg {
        WM_NCDESTROY => {
            let result = call(msg, wparam, lparam);
            RemovePropW(hwnd, COMBO_PREV);
            return result;
        }
        WM_ERASEBKGND if dark_combo_theme(hwnd).is_some() => return 1,
        WM_PAINT if dark_combo_theme(hwnd).is_some() => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_combo(hwnd, hdc);
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_PRINT | WM_PRINTCLIENT if wparam != 0 && dark_combo_theme(hwnd).is_some() => {
            paint_combo(hwnd, wparam as HDC);
            return 0;
        }
        WM_CTLCOLORLISTBOX if dark_combo_theme(hwnd).is_some() => {
            if let Some(app) = with_app(GetParent(hwnd)) {
                return app.color_control(wparam as HDC, lparam as HWND, msg);
            }
        }
        _ => {}
    }
    let result = call(msg, wparam, lparam);
    // Native combo boxes also draw directly in response to input and selection.
    if matches!(
        msg,
        WM_MOUSEMOVE
            | WM_MOUSELEAVE
            | WM_MOUSEHOVER
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENABLE
            | WM_SETTEXT
            | WM_SETFONT
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_CHAR
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | WM_MOUSEWHEEL
            | WM_CAPTURECHANGED
            | WM_TIMER
            | CB_SETCURSEL
            | CB_RESETCONTENT
            | CB_SHOWDROPDOWN
            | CB_SELECTSTRING
    ) {
        // Cover any synchronous native repaint before returning to the screen.
        repaint_combo(hwnd);
    }
    result
}
