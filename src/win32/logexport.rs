//! Modal dialog for exporting diagnostic logs.

use super::*;
use omnicrt_native::diagexport::{collect_export, default_zip_name, write_zip, ExportRequest, Range};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("OmniCRTLogExport");
const ID_CHECK_BASE: i32 = 4601; // 4601..4606
const ID_LABEL_BASE: i32 = 4631; // 4631..4636
const ID_RANGE: i32 = 4610;
const ID_EXPORT: i32 = 4620;
const ID_CANCEL: i32 = 4621;

struct State {
    owner: HWND,
    checks: [bool; 6],
    boxes: [HWND; 6],
    labels: [HWND; 6],
    range: HWND,
    range_label: HWND,
    hint: HWND,
    export: HWND,
    cancel: HWND,
    done: bool,
    bg: HBRUSH,
    field: HBRUSH,
}

fn palette(owner: HWND) -> Option<omnicrt_native::theme::DialogColors> {
    with_app(owner).map(|a| omnicrt_native::theme::dialog_colors(omnicrt_native::theme::theme_by_id(a.active_theme_id())))
}

pub fn open(owner: HWND) {
    unsafe {
        let inst = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: CLASS,
        };
        RegisterClassW(&class);

        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        let w = dp(dpi, 440);
        let h = dp(dpi, 360);
        let title = wide_z(omnicrt_native::i18n::pick("导出诊断日志", "Export diagnostic logs"));
        let mut state = Box::new(State {
            owner,
            checks: [true, true, true, true, true, false],
            boxes: [null_mut(); 6],
            labels: [null_mut(); 6],
            range: null_mut(),
            range_label: null_mut(),
            hint: null_mut(),
            export: null_mut(),
            cancel: null_mut(),
            done: false,
            bg: null_mut(),
            field: null_mut(),
        });
        EnableWindow(owner, 0);
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            CLASS,
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            200,
            160,
            w,
            h,
            owner,
            null_mut(),
            inst,
            &mut *state as *mut State as *const _,
        );
        if hwnd.is_null() {
            EnableWindow(owner, 1);
            return;
        }
        center(owner, hwnd, w, h);
        build(hwnd, &mut state, inst);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(state.export);
        let mut msg: MSG = zeroed();
        while !state.done {
            let got = GetMessageW(&mut msg, null_mut(), 0, 0);
            if got <= 0 {
                if got == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 0x1b && SendMessageW(state.range, CB_GETDROPPEDSTATE, 0, 0) == 0 {
                break;
            }
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        SetForegroundWindow(owner);
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        for b in [state.bg, state.field] {
            if !b.is_null() {
                DeleteObject(b as HGDIOBJ);
            }
        }
    }
}

unsafe fn center(owner: HWND, hwnd: HWND, w: i32, h: i32) {
    let mut or: RECT = zeroed();
    if GetWindowRect(owner, &mut or) == 0 {
        return;
    }
    let x = or.left + ((or.right - or.left) - w) / 2;
    let y = or.top + ((or.bottom - or.top) - h) / 2;
    SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

fn captions() -> [&'static str; 6] {
    let p = omnicrt_native::i18n::pick;
    [
        p("程序日志 app.log", "Application log (app.log)"),
        p("连接日志 connection.log", "Connection log (connection.log)"),
        p("ONU 日志 onu.log", "ONU log (onu.log)"),
        p("使用日志 usage.log", "Usage log (usage.log)"),
        p("工具日志 tools.log", "Tools log (tools.log)"),
        p("AI 审计日志 ai-audit.log", "AI audit log (ai-audit.log)"),
    ]
}

unsafe fn build(hwnd: HWND, state: &mut State, inst: HINSTANCE) {
    let dpi = with_app(state.owner).map(|a| a.dpi).unwrap_or(96);
    let d = |v: i32| dp(dpi, v);
    let font = with_app(state.owner).map(|a| a.ui_font).unwrap_or(null_mut());
    let names = captions();
    for i in 0..6 {
        let b = child(
            hwnd,
            inst,
            w!("BUTTON"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            ID_CHECK_BASE + i as i32,
        );
        chrome::subclass_button(b);
        // SS_NOTIFY | SS_CENTERIMAGE: clicking the caption toggles the box.
        let l = child(hwnd, inst, w!("STATIC"), names[i], WS_CHILD | WS_VISIBLE | 0x0300, ID_LABEL_BASE + i as i32);
        state.boxes[i] = b;
        state.labels[i] = l;
        let y = 14 + i as i32 * 30;
        let side = (d(18)).min(26);
        MoveWindow(b, d(16), d(y + 11) - side / 2, side, side, 1);
        MoveWindow(l, d(16) + side + d(6), d(y), d(370), d(22), 1);
    }
    state.hint = child(
        hwnd,
        inst,
        w!("STATIC"),
        omnicrt_native::i18n::pick(
            "AI 审计日志包含 AI 的提问和回答。",
            "The AI audit log contains AI questions and answers.",
        ),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(state.hint, d(16), d(194), d(400), d(22), 1);
    state.range_label = child(
        hwnd,
        inst,
        w!("STATIC"),
        omnicrt_native::i18n::pick("时间范围", "Time range"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    state.range = child(
        hwnd,
        inst,
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        ID_RANGE,
    );
    for item in [
        omnicrt_native::i18n::pick("今天", "Today"),
        omnicrt_native::i18n::pick("最近 3 天", "Last 3 days"),
        omnicrt_native::i18n::pick("最近 7 天", "Last 7 days"),
        omnicrt_native::i18n::pick("全部", "All"),
    ] {
        combo_add(state.range, item);
    }
    SendMessageW(state.range, CB_SETCURSEL, 2, 0);
    MoveWindow(state.range_label, d(16), d(228), d(110), d(22), 1);
    MoveWindow(state.range, d(130), d(224), d(180), d(180), 1);

    state.export = child(
        hwnd,
        inst,
        w!("BUTTON"),
        omnicrt_native::i18n::pick("导出", "Export"),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        ID_EXPORT,
    );
    chrome::subclass_button(state.export);
    state.cancel = child(
        hwnd,
        inst,
        w!("BUTTON"),
        omnicrt_native::i18n::pick("取消", "Cancel"),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        ID_CANCEL,
    );
    chrome::subclass_button(state.cancel);
    MoveWindow(state.export, d(220), d(276), d(90), d(28), 1);
    MoveWindow(state.cancel, d(320), d(276), d(90), d(28), 1);

    if !font.is_null() {
        for h in state
            .boxes
            .iter()
            .chain(state.labels.iter())
            .chain([state.hint, state.range, state.range_label, state.export, state.cancel].iter())
        {
            SendMessageW(*h, WM_SETFONT, font as usize, 1);
        }
    }
    if let Some(colors) = palette(state.owner) {
        state.bg = CreateSolidBrush(colors.bg.to_colorref());
        state.field = CreateSolidBrush(colors.field.to_colorref());
        dialogs::apply_control_theme(&[state.range], &[], colors.dark);
        let dark: i32 = colors.dark as i32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const i32 as *const _,
            size_of::<i32>() as u32,
        );
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;
    match msg {
        WM_ERASEBKGND if !state.bg.is_null() => {
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(wparam as HDC, &rc, state.bg);
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            if let Some(colors) = palette(state.owner) {
                let hdc = wparam as HDC;
                SetBkMode(hdc, OPAQUE as i32);
                if msg == WM_CTLCOLORLISTBOX || msg == WM_CTLCOLOREDIT {
                    SetTextColor(hdc, colors.field_text.to_colorref());
                    SetBkColor(hdc, colors.field.to_colorref());
                    return state.field as LRESULT;
                }
                SetTextColor(hdc, colors.label.to_colorref());
                SetBkColor(hdc, colors.bg.to_colorref());
                return state.bg as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            if let Some(app) = with_app(state.owner) {
                let id = dis.CtlID as i32;
                if (ID_CHECK_BASE..ID_CHECK_BASE + 6).contains(&id) {
                    let idx = (id - ID_CHECK_BASE) as usize;
                    chrome::paint_dialog_check(app, dis, state.checks[idx]);
                } else {
                    chrome::paint_dialog_button(app, dis, id == ID_EXPORT);
                }
            }
            1
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let code = ((wparam >> 16) & 0xffff) as u32;
            let id = if (ID_LABEL_BASE..ID_LABEL_BASE + 6).contains(&id) && code <= 1 {
                id - ID_LABEL_BASE + ID_CHECK_BASE
            } else {
                id
            };
            if (ID_CHECK_BASE..ID_CHECK_BASE + 6).contains(&id) && (code == BN_CLICKED || code == 5 || code == 1) {
                let idx = (id - ID_CHECK_BASE) as usize;
                state.checks[idx] = !state.checks[idx];
                InvalidateRect(state.boxes[idx], null(), 0);
            } else if id == ID_EXPORT {
                do_export(hwnd, state);
            } else if id == ID_CANCEL || id == 2 {
                state.done = true;
            }
            0
        }
        WM_CLOSE => {
            state.done = true;
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn do_export(hwnd: HWND, state: &mut State) {
    let idx = SendMessageW(state.range, CB_GETCURSEL, 0, 0);
    let range = match idx {
        0 => Range::Today,
        1 => Range::Last3,
        3 => Range::All,
        _ => Range::Last7,
    };
    let (diag, audit, enabled, version) = match with_app(state.owner) {
        Some(app) => (
            omnicrt_native::applog::diag_dir(),
            app.store.data_dir.join("ai-audit.log"),
            omnicrt_native::applog::enabled(),
            env!("CARGO_PKG_VERSION").to_string(),
        ),
        None => return,
    };
    let req = ExportRequest {
        diag_dir: diag,
        audit_path: audit,
        modules: [
            state.checks[0],
            state.checks[1],
            state.checks[2],
            state.checks[3],
            state.checks[4],
        ],
        audit: state.checks[5],
        range,
        logging_enabled: enabled,
        version,
    };
    let Some(entries) = collect_export(&req) else {
        message(
            hwnd,
            omnicrt_native::i18n::pick("没有可导出的日志。", "There are no logs to export."),
        );
        return;
    };
    let Some(path) = save_path(hwnd) else {
        return;
    };
    let bytes = write_zip(&entries);
    if std::fs::write(&path, bytes).is_err() {
        message(
            hwnd,
            omnicrt_native::i18n::pick("写入导出文件失败。", "Could not write the export file."),
        );
        return;
    }
    omnicrt_native::applog::usage("export diagnostic logs");
    let body = wide_z(omnicrt_native::i18n::pick(
        "诊断日志已导出。是否打开所在文件夹？",
        "Diagnostic logs exported. Open the folder?",
    ));
    let title = wide_z(omnicrt_native::i18n::pick("导出诊断日志", "Export diagnostic logs"));
    let answer = MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONINFORMATION);
    if answer == IDYES {
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
    }
    state.done = true;
}

unsafe fn message(hwnd: HWND, text: &str) {
    let body = wide_z(text);
    let title = wide_z(omnicrt_native::i18n::pick("导出诊断日志", "Export diagnostic logs"));
    MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
}

unsafe fn save_path(owner: HWND) -> Option<String> {
    let mut filter: Vec<u16> = Vec::new();
    for part in ["ZIP (*.zip)", "*.zip"] {
        filter.extend(part.encode_utf16());
        filter.push(0);
    }
    filter.push(0);
    let name = default_zip_name();
    let mut buf = vec![0u16; 1024];
    for (i, ch) in name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = ch;
    }
    let def_ext = wide_z("zip");
    let title = wide_z(omnicrt_native::i18n::pick("导出诊断日志", "Export diagnostic logs"));
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;
    if GetSaveFileNameW(&mut ofn) == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]);
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}
