//! Modal Win32 dialogs for connect, session, folder, button, script, and data source.

use super::*;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use omnicrt_native::ai::AiMode;
use omnicrt_native::cmdmgr::{find_node, find_node_mut, find_parent_id, insert_node, list_folders, move_node, rename_node, CommandAction, CommandNode, DropTarget};
use omnicrt_native::creds::extract_telnet_creds;
use omnicrt_native::data::{ExternalTool, FolderConfig, NoteEntry, QuickButton, SessionConfig};
use omnicrt_native::script::{cisco_inspect_template, huawei_save_template, loop_ping_template};
use omnicrt_native::serial::{list_ports, BAUD_RATES};
use omnicrt_native::tftp::suggested_bind_addrs;
use omnicrt_native::theme::{dialog_colors, theme_by_id, DIALOG_CHECKBOX_PX};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, RedrawWindow, SetBkColor, SetBkMode, SetTextColor,
    UpdateWindow, HBRUSH, OPAQUE, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, SetActiveWindow, SetFocus, VK_ADD, VK_CONTROL,
    VK_NUMPAD0, VK_OEM_MINUS, VK_OEM_PLUS, VK_SUBTRACT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const D_OK: i32 = 1;
const D_CANCEL: i32 = 2;
const D_CONNECT: i32 = 3;
const D_SAVE_CONNECT: i32 = 4;
const D_RUN: i32 = 5;
const D_STOP: i32 = 6;
const D_CISCO: i32 = 7;
const D_HUAWEI: i32 = 8;
const D_PING: i32 = 9;
const D_APPLY: i32 = 10;
const D_TFTP_TOGGLE: i32 = 11;
const D_TFTP_REFRESH: i32 = 12;
const D_TFTP_CLEAR: i32 = 13;
const D_TFTP_OPEN: i32 = 14;
const D_LOG_TOGGLE: i32 = 15;
const D_LOG_SAVE: i32 = 16;
const D_LOG_OPEN_DIR: i32 = 17;
const D_LOG_OPEN_FILE: i32 = 18;
const D_PROTO: i32 = 20;
const D_CREDS_INPUT: i32 = 21;
const D_CREDS_PASTE: i32 = 22;
const D_CREDS_CLEAR: i32 = 23;
const D_CREDS_COPY23: i32 = 24;
const D_CREDS_COPY26: i32 = 25;
const D_CREDS_COPY_L1U: i32 = 26;
const D_CREDS_COPY_L1P: i32 = 27;
const D_CREDS_COPY_L2U: i32 = 28;
const D_CREDS_COPY_L2P: i32 = 29;
const D_CREDS_COPY_26U: i32 = 30;
const D_CREDS_COPY_26P: i32 = 31;
const D_NOTES_FILTER: i32 = 32;
const D_NOTES_SEARCH: i32 = 33;
const D_NOTES_LIST: i32 = 34;
const D_NOTES_NEW: i32 = 35;
const D_NOTES_DEL: i32 = 36;
const D_NOTES_CAT: i32 = 37;
const D_NOTES_TITLE: i32 = 38;
const D_NOTES_CONTENT: i32 = 39;
const D_NOTES_SAVE: i32 = 40;
const D_NOTES_COPY: i32 = 41;
const D_NOTES_ADD_CAT: i32 = 42;
const D_NOTES_DOCK: i32 = 43;
const D_NOTES_IMPORT: i32 = 44;
const D_NOTES_EXPORT: i32 = 45;
const D_NOTES_TAG_FILTER: i32 = 46;
const D_NOTES_TAGS: i32 = 47;
const D_NOTES_FONT_DEC: i32 = 48;
const D_NOTES_FONT_INC: i32 = 49;
const D_TOOLS_LIST: i32 = 50;
const D_TOOLS_NEW: i32 = 51;
const D_TOOLS_DEL: i32 = 52;
const D_TOOLS_NAME: i32 = 53;
const D_TOOLS_PATH: i32 = 54;
const D_TOOLS_BROWSE: i32 = 55;
const D_TOOLS_ARGS: i32 = 56;
const D_TOOLS_LAUNCH: i32 = 57;
const D_TOOLS_SAVE: i32 = 58;
const D_AI_BASE: i32 = 60;
const D_AI_MODEL: i32 = 61;
const D_AI_KEY: i32 = 62;
const D_AI_SAVE_CFG: i32 = 63;
const D_AI_MODE: i32 = 64;
const D_AI_INPUT: i32 = 65;
const D_AI_PASTE: i32 = 66;
const D_AI_CLEAR: i32 = 67;
const D_AI_SEND: i32 = 68;
const D_AI_OUTPUT: i32 = 69;
const D_AI_COPY: i32 = 75;
const D_AI_FILL: i32 = 76;
const D_AI_NOTE: i32 = 77;
const D_AI_DOCK: i32 = 78;
const D_AI_PRESET: i32 = 79;
const D_AI_GETKEY: i32 = 80;
const D_AI_TEST: i32 = 81;
const D_AI_CFG: i32 = 82;
const D_AI_DEVICE: i32 = 83;
const D_AI_WORDS: i32 = 84;
const D_AI_SAFETY: i32 = 85;
const D_MV_SEARCH: i32 = 200;
const D_MV_AUTO: i32 = 201;
const D_MV_LIST: i32 = 202;
const D_MV_NEW: i32 = 203;
const D_MV_DEL: i32 = 204;
const D_MV_COPY_L1: i32 = 205;
const D_MV_COPY_L2: i32 = 206;
const D_MV_SHOW_PW: i32 = 207;
const D_MV_MAC: i32 = 208;
const D_MV_PORT: i32 = 209;
const D_MV_USER: i32 = 210;
const D_MV_PW1: i32 = 211;
const D_MV_PW2: i32 = 212;
const D_MV_NOTE: i32 = 213;
const D_MV_SAVE: i32 = 214;
const D_MV_IMPORT: i32 = 215;
const D_MV_EXPORT: i32 = 216;
const D_MV_CONN: i32 = 217;
const D_MV_AUTO_LOGIN: i32 = 218;
const D_MV_AUTO_ENABLE: i32 = 219;
static AI_CFG_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const WM_APP_AI_DONE: u32 = WM_APP + 43;
const NOTES_FONT_MIN: i32 = 10;
const NOTES_FONT_MAX: i32 = 32;
const NOTES_FONT_DEFAULT: i32 = 14;
const WM_APP_NOTES_ZOOM: u32 = WM_APP + 42;
static DLG_DPI: AtomicU32 = AtomicU32::new(96);
static TFTP_HWND: AtomicIsize = AtomicIsize::new(0);
static CREDS_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTES_HWND: AtomicIsize = AtomicIsize::new(0);
static TOOLS_HWND: AtomicIsize = AtomicIsize::new(0);
static AI_HWND: AtomicIsize = AtomicIsize::new(0);

fn hwnd_alive(slot: &AtomicIsize) -> bool {
    let h = slot.load(Ordering::Relaxed) as HWND;
    !h.is_null() && unsafe { IsWindow(h) != 0 }
}

pub fn is_tftp_open() -> bool {
    hwnd_alive(&TFTP_HWND)
}

pub fn is_creds_open() -> bool {
    hwnd_alive(&CREDS_HWND)
}

pub fn is_notes_open() -> bool {
    hwnd_alive(&NOTES_HWND)
}

pub fn is_tools_open() -> bool {
    hwnd_alive(&TOOLS_HWND)
}

pub fn is_notes_hwnd_or_child(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let nh = NOTES_HWND.load(Ordering::Relaxed) as HWND;
    if !nh.is_null() && (hwnd == nh || unsafe { IsChild(nh, hwnd) != 0 }) {
        return true;
    }
    let ah = AI_HWND.load(Ordering::Relaxed) as HWND;
    !ah.is_null() && (hwnd == ah || unsafe { IsChild(ah, hwnd) != 0 })
}

pub(super) fn is_floating_tool(hwnd: HWND) -> bool {
    tool_button(hwnd).is_some()
        && unsafe { (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD) == 0 }
}

fn refresh_toolbar_btn(owner: HWND, id: i32) {
    unsafe {
        let btn = GetDlgItem(owner, id);
        if !btn.is_null() {
            InvalidateRect(btn, null(), 0);
        }
    }
}
static NOTES_CONTENT_ORIG_PROC: AtomicIsize = AtomicIsize::new(0);

fn d(v: i32) -> i32 {
    dp(DLG_DPI.load(Ordering::Relaxed), v)
}

/// Pixel width of text in the font of hwnd.
unsafe fn text_px(hwnd: HWND, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let hdc = GetDC(hwnd);
    let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
    let old = if font.is_null() { null_mut() } else { SelectObject(hdc, font as HGDIOBJ) };
    let wide = utf16(text);
    let mut sz: SIZE = zeroed();
    GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
    if !old.is_null() {
        SelectObject(hdc, old);
    }
    ReleaseDC(hwnd, hdc);
    sz.cx.max(1)
}

unsafe fn fit_w(hwnd: HWND, pad: i32, min_w: i32) -> i32 {
    (text_px(hwnd, &get_text(hwnd)) + pad).max(min_w)
}


struct Field {
    label: HWND,
    ctrl: HWND,
    serial_only: bool,
    net_only: bool,
}

struct Dialog {
    hwnd: HWND,
    owner: HWND,
    done: bool,
    modeless: bool,
    kind: Kind,
    bg_brush: HBRUSH,
    field_brush: HBRUSH,
    button_brush: HBRUSH,
    /// Owner-drawn checkboxes do not keep `BM_GETCHECK` state.
    checks: Vec<(i32, bool)>,
}

enum Kind {
    Session {
        quick: bool,
        editing_id: Option<String>,
        fields: SessionFields,
    },
    Folder {
        editing_id: Option<String>,
        name: HWND,
        parent: HWND,
    },
    CmdItem {
        editing_id: Option<String>,
        action: HWND,
        name: HWND,
        folder: HWND,
        folder_ids: Vec<String>,
        content: HWND,
        description: HWND,
    },
    CmdFolder {
        editing_id: Option<String>,
        name: HWND,
        folder: HWND,
        folder_ids: Vec<String>,
    },
    CmdRename {
        node_id: String,
        name: HWND,
    },
    Creds {
        input: HWND,
        l1_user: HWND,
        l1_pass: HWND,
        l2_user: HWND,
        l2_pass: HWND,
        p26_user: HWND,
        p26_pass: HWND,
        status: HWND,
    },
    Notes {
        filter_combo: HWND,
        tag_filter_combo: HWND,
        lbl_search: HWND,
        search: HWND,
        list: HWND,
        btn_new: HWND,
        btn_del: HWND,
        lbl_cat: HWND,
        cat_combo: HWND,
        btn_add_cat: HWND,
        lbl_title: HWND,
        title: HWND,
        lbl_tags: HWND,
        tags_edit: HWND,
        content: HWND,
        status: HWND,
        btn_dock: HWND,
        btn_import: HWND,
        btn_export: HWND,
        btn_font_dec: HWND,
        btn_font_inc: HWND,
        btn_copy: HWND,
        btn_save: HWND,
        content_font: HFONT,
        content_font_size: i32,
        docked: bool,
        filtered_ids: Vec<String>,
        selected_id: Option<String>,
    },
    AiWords {
        edit: HWND,
        result: *mut Option<String>,
    },
    NoteCategory {
        name: HWND,
        result: *mut Option<String>,
    },
    ExtTools {
        list: HWND,
        name: HWND,
        path: HWND,
        args: HWND,
        status: HWND,
        selected_id: Option<String>,
    },
    MacVault {
        search: HWND,
        list: HWND,
        mac: HWND,
        port: HWND,
        user: HWND,
        pw1: HWND,
        pw2: HWND,
        note: HWND,
        status: HWND,
        shown_keys: Vec<(String, u16)>,
        selected_key: Option<(String, u16)>,
        broken: bool,
    },
    Ai {
        ctrls: Vec<HWND>,
        base: HWND,
        model: HWND,
        key: HWND,
        mode: HWND,
        input: HWND,
        counter: HWND,
        output: HWND,
        status: HWND,
        /// Placeholder map of the in-flight request; `Some` while busy.
        pending: Option<Vec<(String, String)>>,
        last_question: String,
        last_answer: String,
        docked: bool,
    },
    Button {
        editing_id: Option<String>,
        label: HWND,
        action: HWND,
        content: HWND,
        group: HWND,
        color: HWND,
        description: HWND,
        send_enter: HWND,
    },
    Script {
        source: HWND,
        log: HWND,
    },
    Data {
        path: HWND,
    },
    Tftp {
        bind: HWND,
        port: HWND,
        root: HWND,
        status: HWND,
        log: HWND,
        toggle: HWND,
    },
    SessionLog {
        dir: HWND,
        file_name: HWND,
        mode: HWND,
        status: HWND,
        toggle: HWND,
    },
}

struct SessionFields {
    name: HWND,
    protocol: HWND,
    host: HWND,
    port: HWND,
    user: HWND,
    auth: HWND,
    password: HWND,
    key: HWND,
    passphrase: HWND,
    serial: HWND,
    baud: HWND,
    data_bits: HWND,
    stop_bits: HWND,
    parity: HWND,
    flow: HWND,
    encoding: HWND,
    term: HWND,
    keepalive: HWND,
    anti: HWND,
    interval: HWND,
    idle: HWND,
    log_mode: HWND,
    auto_log: HWND,
    log_ts: HWND,
    cursor: HWND,
    blink: HWND,
    folder: HWND,
    group: HWND,
    timestamps: HWND,
    font: HWND,
    rows: Vec<Field>,
}

pub fn register(instance: HINSTANCE) {
    unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(dialog_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: w!("OmniCRTDialog"),
        };
        RegisterClassW(&wc);
    }
}

pub fn session(owner: HWND, editing_id: Option<&str>, quick: bool) {
    use omnicrt_native::i18n::{tr, Text};
    let title = if quick {
        tr(Text::DlgQuickConnect)
    } else if editing_id.is_some() {
        tr(Text::DlgEditSession)
    } else {
        tr(Text::DlgNewSession)
    };
    let mut dlg = open_dialog(owner, title, 760, 640);
    let seed = seed_session(owner, editing_id, quick);
    unsafe { build_session(&mut dlg, &seed, quick, editing_id) };
    pump(owner, &mut dlg);
}

pub fn folder(owner: HWND, editing_id: Option<&str>) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(if editing_id.is_some() { omnicrt_native::i18n::Text::DlgEditFolder } else { omnicrt_native::i18n::Text::DlgNewFolder }), 420, 200);
    unsafe { build_folder(&mut dlg, editing_id) };
    pump(owner, &mut dlg);
}

pub fn cmd_item(owner: HWND, editing_id: Option<&str>, default_parent_id: &str) {
    let title = omnicrt_native::i18n::tr(if editing_id.is_some() {
        omnicrt_native::i18n::Text::DlgEditCmd
    } else {
        omnicrt_native::i18n::Text::DlgNewCmd
    });
    let mut dlg = open_dialog(owner, title, 560, 410);
    unsafe { build_cmd_item(&mut dlg, editing_id, default_parent_id) };
    pump(owner, &mut dlg);
}

pub fn cmd_folder(owner: HWND, editing_id: Option<&str>, default_parent_id: &str) {
    let title = omnicrt_native::i18n::tr(if editing_id.is_some() {
        omnicrt_native::i18n::Text::DlgEditCmdFolder
    } else {
        omnicrt_native::i18n::Text::DlgNewCmdFolder
    });
    let mut dlg = open_dialog(owner, title, 430, 195);
    unsafe { build_cmd_folder(&mut dlg, editing_id, default_parent_id) };
    pump(owner, &mut dlg);
}

pub fn cmd_rename(owner: HWND, node_id: &str) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgRename), 400, 155);
    unsafe { build_cmd_rename(&mut dlg, node_id) };
    pump(owner, &mut dlg);
}

pub fn mac_vault(owner: HWND) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgOnuVault), 760, 610);
    unsafe {
        build_mac_vault(dlg.hwnd, &mut dlg);
    }
    pump(owner, &mut dlg);
    if let Kind::MacVault { pw1, pw2, .. } = &dlg.kind {
        set_text(*pw1, "");
        set_text(*pw2, "");
    }
}

pub fn creds(owner: HWND) {
    unsafe {
        let existing = CREDS_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            if !restore_minimized_tool(existing) {
                ShowWindow(existing, SW_RESTORE);
                ShowWindow(existing, SW_SHOW);
                SetForegroundWindow(existing);
            }
            return;
        }
        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        DLG_DPI.store(dpi, Ordering::Relaxed);
        let width = dp(dpi, 520);
        let height = dp(dpi, 500);
        let text = wide_z(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgCreds));
        let (x, y) = center_on_owner(owner, width, height);
        let hwnd = CreateWindowExW(
            0,
            w!("OmniCRTDialog"),
            text.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut boxed = Box::new(Dialog {
            hwnd,
            owner,
            done: false,
            modeless: true,
            kind: Kind::Data { path: null_mut() },
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
        });
        build_creds(&mut boxed);
        prepare_dialog(&mut boxed);
        let raw = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        CREDS_HWND.store(hwnd as isize, Ordering::Relaxed);
        refresh_toolbar_btn(owner, ID_CREDS);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        UpdateWindow(hwnd);
    }
}

pub fn close_notes() {
    unsafe {
        let existing = NOTES_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            DestroyWindow(existing);
        }
        NOTES_HWND.store(0, Ordering::Relaxed);
    }
}

pub fn sync_docked_notes(x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let hwnd = NOTES_HWND.load(Ordering::Relaxed) as HWND;
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return;
        }
        MoveWindow(hwnd, x, y, w, h, 1);
    }
}

struct NotesSnapshot {
    filter: String,
    tag_filter: String,
    search: String,
    selected_id: Option<String>,
    cat: String,
    title: String,
    tags: String,
    content: String,
}

fn open_notes_window(owner: HWND, docked: bool, snap: Option<NotesSnapshot>) {
    if docked {
        float_ai_if_docked(owner);
    }
    unsafe {
        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        DLG_DPI.store(dpi, Ordering::Relaxed);
        let hwnd = if docked {
            CreateWindowExW(
                0,
                w!("OmniCRTDialog"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                dp(dpi, 340),
                dp(dpi, 480),
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        } else {
            let width = dp(dpi, 720);
            let height = dp(dpi, 500);
            let mut orc: RECT = zeroed();
            GetWindowRect(owner, &mut orc);
            let x = (orc.left + ((orc.right - orc.left) - width) / 2).max(20);
            let y = (orc.top + ((orc.bottom - orc.top) - height) / 2).max(20);
            let text = wide_z(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgNotes));
            CreateWindowExW(
                0,
                w!("OmniCRTDialog"),
                text.as_ptr(),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if hwnd.is_null() {
            return;
        }
        let mut boxed = Box::new(Dialog {
            hwnd,
            owner,
            done: false,
            modeless: true,
            kind: Kind::Data { path: null_mut() },
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
        });
        build_notes(&mut boxed);
        prepare_dialog(&mut boxed);

        if let Kind::Notes {
            docked: d_flag,
            btn_dock,
            status,
            ..
        } = &mut boxed.kind
        {
            *d_flag = docked;
            set_text(*btn_dock, if docked { omnicrt_native::i18n::pick("浮动", "Float") } else { omnicrt_native::i18n::pick("靠右", "Dock") });
            if snap.is_some() {
                set_text(
                    *status,
                    if docked {
                        omnicrt_native::i18n::pick("已靠右停靠（拖左侧边线调宽）", "Docked right (drag left edge to resize)")
                    } else {
                        omnicrt_native::i18n::pick("已恢复为独立浮动窗口", "Restored to floating window")
                    },
                );
            }
        }
        if let Some(s) = snap {
            populate_note_categories(&boxed, Some(&s.filter));
            populate_note_tags(&boxed, Some(&s.tag_filter));
            if let Kind::Notes {
                search,
                selected_id,
                cat_combo,
                title,
                tags_edit,
                content,
                ..
            } = &mut boxed.kind
            {
                set_text(*search, &s.search);
                *selected_id = s.selected_id;
                let cat_h = *cat_combo;
                let title_h = *title;
                let tags_h = *tags_edit;
                let content_h = *content;
                refresh_notes_list(&mut boxed, false);
                set_text(cat_h, &s.cat);
                set_text(title_h, &s.title);
                set_text(tags_h, &s.tags);
                set_text(content_h, &s.content);
            }
        }

        let raw = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        NOTES_HWND.store(hwnd as isize, Ordering::Relaxed);
        refresh_toolbar_btn(owner, ID_NOTES);

        if let Some(app) = with_app(owner) {
            app.notes_docked = docked;
            app.layout();
        }
        layout_notes(&mut *raw);
        ShowWindow(hwnd, SW_SHOW);
        if !docked {
            SetForegroundWindow(hwnd);
        }
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        UpdateWindow(hwnd);
    }
}

pub fn ext_tools(owner: HWND) {
    unsafe {
        let existing = TOOLS_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            if !restore_minimized_tool(existing) {
                ShowWindow(existing, SW_RESTORE);
                ShowWindow(existing, SW_SHOW);
                SetForegroundWindow(existing);
            }
            return;
        }
        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        DLG_DPI.store(dpi, Ordering::Relaxed);
        let width = dp(dpi, 580);
        let height = dp(dpi, 420);
        let title = wide_z(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgExtTools));
        let mut or: RECT = zeroed();
        GetWindowRect(owner, &mut or);
        let x = or.left + ((or.right - or.left) - width) / 2;
        let y = or.top + ((or.bottom - or.top) - height) / 2;
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            w!("OmniCRTDialog"),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            x.max(40),
            y.max(40),
            width,
            height,
            owner,
            null_mut(),
            inst(),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut boxed = Box::new(Dialog {
            hwnd,
            owner,
            done: false,
            modeless: true,
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
            kind: Kind::ExtTools {
                list: null_mut(),
                name: null_mut(),
                path: null_mut(),
                args: null_mut(),
                status: null_mut(),
                selected_id: None,
            },
        });
        build_ext_tools(hwnd, &mut boxed);
        prepare_dialog(&mut boxed);
        let raw = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        TOOLS_HWND.store(hwnd as isize, Ordering::Relaxed);
        refresh_toolbar_btn(owner, ID_TOOLS);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }
}

pub fn notes(owner: HWND) {
    unsafe {
        let existing = NOTES_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            let is_docked = with_app(owner).map(|a| a.notes_docked).unwrap_or(false);
            if is_docked {
                DestroyWindow(existing);
                return;
            }
            if !restore_minimized_tool(existing) {
                if IsIconic(existing) != 0 {
                    ShowWindow(existing, SW_RESTORE);
                } else {
                    ShowWindow(existing, SW_SHOW);
                }
                SetForegroundWindow(existing);
            }
            return;
        }
        open_notes_window(owner, false, None);
    }
}

pub fn button(owner: HWND, editing_id: Option<&str>) {
    let title = omnicrt_native::i18n::tr(if editing_id.is_some() {
        omnicrt_native::i18n::Text::DlgEditBtn
    } else {
        omnicrt_native::i18n::Text::DlgNewBtn
    });
    let mut dlg = open_dialog(owner, title, 560, 460);
    unsafe { build_button(&mut dlg, editing_id) };
    pump(owner, &mut dlg);
}

pub fn script(owner: HWND) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgScript), 640, 520);
    unsafe { build_script(&mut dlg) };
    if let Kind::Script { log, .. } = dlg.kind {
        if let Some(app) = with_app(owner) {
            app.script_log_hwnd = log;
            if let Some(tab) = app.active() {
                set_text(log, &tab.script_log);
            }
        }
    }
    pump(owner, &mut dlg);
    if let Some(app) = with_app(owner) {
        app.script_log_hwnd = null_mut();
    }
}

pub fn data_source(owner: HWND) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgDataSource), 560, 180);
    unsafe { build_data(&mut dlg) };
    pump(owner, &mut dlg);
}

pub fn tftp(owner: HWND) {
    unsafe {
        let existing = TFTP_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            if !restore_minimized_tool(existing) {
                ShowWindow(existing, SW_RESTORE);
                ShowWindow(existing, SW_SHOW);
                SetForegroundWindow(existing);
            }
            return;
        }
        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        DLG_DPI.store(dpi, Ordering::Relaxed);
        let width = dp(dpi, 640);
        let height = dp(dpi, 520);
        let title = wide_z(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgTftp));
        let mut or: RECT = zeroed();
        GetWindowRect(owner, &mut or);
        let x = or.left + ((or.right - or.left) - width) / 2;
        let y = or.top + ((or.bottom - or.top) - height) / 2;
        let hwnd = CreateWindowExW(
            0,
            w!("OmniCRTDialog"),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
            x.max(40),
            y.max(40),
            width,
            height,
            owner,
            null_mut(),
            inst(),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut boxed = Box::new(Dialog {
            hwnd,
            owner,
            done: false,
            modeless: true,
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
            kind: Kind::Tftp {
                bind: null_mut(),
                port: null_mut(),
                root: null_mut(),
                log: null_mut(),
                status: null_mut(),
                toggle: null_mut(),
            },
        });
        build_tftp(&mut boxed);
        prepare_dialog(&mut boxed);
        if let Kind::Tftp {
            log,
            status,
            toggle,
            ..
        } = boxed.kind
        {
            if let Some(app) = with_app(owner) {
                app.tftp_log_hwnd = log;
                app.tftp_status_hwnd = status;
                app.tftp_toggle_hwnd = toggle;
                app.refresh_tftp_dialog();
            }
        }
        let raw = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        TFTP_HWND.store(hwnd as isize, Ordering::Relaxed);
        refresh_toolbar_btn(owner, ID_TFTP);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }
}

pub fn session_log(owner: HWND) {
    let mut dlg = open_dialog(owner, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgSessionLog), 640, 340);
    unsafe { build_session_log(&mut dlg) };
    pump(owner, &mut dlg);
}

fn seed_session(owner: HWND, editing_id: Option<&str>, quick: bool) -> SessionConfig {
    if let Some(id) = editing_id {
        if let Some(app) = with_app(owner) {
            if let Some(session) = app.store.session_by_id(id) {
                return session.clone();
            }
        }
    }
    let mut session = SessionConfig::new_named(if quick { "Quick" } else { omnicrt_native::i18n::pick("新会话", "New session") });
    if let Some(app) = with_app(owner) {
        session.theme = app.config.theme.clone();
        session.font_size = app.config.font_size;
        if let Some(TreeRef::Folder(id)) = app.selected_tree.clone() {
            if let Some(group) = omnicrt_native::sidebar::virtual_group_name(&id) {
                session.group = group.to_string();
            } else {
                session.parent_id = id;
            }
        }
    }
    if quick {
        session.id.clear();
    }
    session
}

/// Top-left for a `w`×`h` window centred on `owner`, kept inside the owner's
/// monitor work area (popups given CW_USEDEFAULT land at the screen corner).
fn center_on_owner(owner: HWND, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mut or: RECT = zeroed();
        if owner.is_null() || GetWindowRect(owner, &mut or) == 0 {
            return (100, 100);
        }
        let mut x = or.left + ((or.right - or.left) - w) / 2;
        let mut y = or.top + ((or.bottom - or.top) - h) / 2;
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        let mon = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            let wa = mi.rcWork;
            x = x.min(wa.right - w).max(wa.left);
            y = y.min(wa.bottom - h).max(wa.top);
        }
        (x, y)
    }
}

fn open_dialog(owner: HWND, title: &str, width: i32, height: i32) -> Dialog {
    let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
    DLG_DPI.store(dpi, Ordering::Relaxed);
    let width = dp(dpi, width);
    let height = dp(dpi, height);
    let text = wide_z(title);
    unsafe {
        let (x, y) = center_on_owner(owner, width, height);
        EnableWindow(owner, 0);
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOOLWINDOW,
            w!("OmniCRTDialog"),
            text.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        Dialog {
            hwnd,
            owner,
            done: false,
            modeless: false,
            kind: Kind::Data { path: null_mut() },
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
        }
    }
}

fn pump(owner: HWND, dlg: &mut Dialog) {
    unsafe {
        SetWindowLongPtrW(dlg.hwnd, GWLP_USERDATA, dlg as *mut Dialog as isize);
        prepare_dialog(dlg);
        ShowWindow(dlg.hwnd, SW_SHOW);
        SetForegroundWindow(dlg.hwnd);
        RedrawWindow(
            dlg.hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        UpdateWindow(dlg.hwnd);
        let mut msg: MSG = zeroed();
        while !dlg.done {
            let got = GetMessageW(&mut msg, null_mut(), 0, 0);
            if got <= 0 {
                break;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 0x0D && enter_commits(dlg) {
                commit_default(dlg);
                continue;
            }
            if IsDialogMessageW(dlg.hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Re-enable and activate the owner before destroying the dialog.
        // Destroying an owned popup while the owner is still disabled makes
        // Windows activate another top-level window, which drops the main
        // frame behind other apps or restores a maximized window.
        // Do not ShowWindow the owner: SW_SHOWNORMAL / SW_RESTORE would
        // un-maximize it.
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        SetForegroundWindow(owner);
        if !dlg.hwnd.is_null() && IsWindow(dlg.hwnd) != 0 {
            DestroyWindow(dlg.hwnd);
        }
        drop_dialog_brushes(dlg);
        if matches!(dlg.kind, Kind::Session { .. }) {
            schedule_session_focus(owner);
        } else {
            schedule_focus_terminal(owner);
        }
        trim_working_set();
    }
}

const TOOL_HIDDEN: PCWSTR = w!("OmniToolMinimizedHidden");
const WM_APP_TOOL_HIDDEN: u32 = WM_APP + 44;

fn tool_button(hwnd: HWND) -> Option<i32> {
    for (slot, id) in [
        (&TFTP_HWND, ID_TFTP),
        (&CREDS_HWND, ID_CREDS),
        (&NOTES_HWND, ID_NOTES),
        (&TOOLS_HWND, ID_TOOLS),
        (&AI_HWND, ID_AI),
    ] {
        if slot.load(Ordering::Relaxed) == hwnd as isize {
            return Some(id);
        }
    }
    None
}

pub(super) fn is_tool_hidden(id: i32) -> bool {
    let h = match id {
        ID_TOOLS => TOOLS_HWND.load(Ordering::Relaxed) as HWND,
        _ => null_mut(),
    };
    unsafe { !h.is_null() && IsWindow(h) != 0 && !GetPropW(h, TOOL_HIDDEN).is_null() }
}

unsafe fn mark_tool_hidden(hwnd: HWND, owner: HWND) {
    if GetPropW(hwnd, TOOL_HIDDEN).is_null() {
        let mut maximized = IsZoomed(hwnd) != 0;
        if IsIconic(hwnd) != 0 {
            let mut wp: WINDOWPLACEMENT = zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut wp) != 0 {
                maximized |= wp.flags & WPF_RESTORETOMAXIMIZED != 0;
            }
        }
        SetPropW(hwnd, TOOL_HIDDEN, (if maximized { 2usize } else { 1usize }) as HANDLE);
    }
    if let Some(id) = tool_button(hwnd) {
        refresh_toolbar_btn(owner, id);
    }
}

unsafe fn hide_minimized_tool(hwnd: HWND, owner: HWND) {
    mark_tool_hidden(hwnd, owner);
    let owner_ready = !owner.is_null()
        && IsWindow(owner) != 0
        && IsWindowVisible(owner) != 0
        && IsIconic(owner) == 0
        && IsWindowEnabled(owner) != 0;
    if owner_ready {
        // Hand activation back before hiding so focus never stays in a hidden child.
        SetActiveWindow(owner);
    }
    ShowWindow(hwnd, SW_HIDE);
    if owner_ready {
        SetForegroundWindow(owner);
        schedule_session_focus(owner);
    }
}

/// Restore only a window hidden by minimizing. Visible windows retain their
/// previous toolbar behavior.
unsafe fn restore_minimized_tool(hwnd: HWND) -> bool {
    let saved = RemovePropW(hwnd, TOOL_HIDDEN) as usize;
    if saved == 0 {
        return false;
    }
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, if saved == 2 { SW_SHOWMAXIMIZED } else { SW_RESTORE });
    } else {
        // SW_SHOW preserves the current normal or maximized state and geometry.
        ShowWindow(hwnd, SW_SHOW);
    }
    SetForegroundWindow(hwnd);
    RedrawWindow(
        hwnd,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ERASE | windows_sys::Win32::Graphics::Gdi::RDW_FRAME | RDW_ALLCHILDREN,
    );
    true
}

unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
    let owner = if ptr.is_null() { null_mut() } else { (*ptr).owner };
    if !ptr.is_null() {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let minimizable = (*ptr).modeless && style & WS_CHILD == 0;
        let has_way_back = tool_button(hwnd).is_some();

        if msg == WM_NCDESTROY {
            RemovePropW(hwnd, TOOL_HIDDEN);
        } else if minimizable {
            let hidden = !GetPropW(hwnd, TOOL_HIDDEN).is_null();
            match msg {
                WM_SYSCOMMAND if (wparam as u32 & 0xfff0) == SC_MINIMIZE => {
                    if has_way_back {
                        hide_minimized_tool(hwnd, owner);
                        return 0;
                    }
                    // A tool without a toolbar entry must remain reachable.
                    give_tool_taskbar_button(hwnd);
                }
                WM_SYSCOMMAND if hidden && (wparam as u32 & 0xfff0) == SC_RESTORE => {
                    restore_minimized_tool(hwnd);
                    return 0;
                }
                WM_WINDOWPOSCHANGING if has_way_back && lparam != 0 => {
                    if IsIconic(hwnd) != 0 {
                        mark_tool_hidden(hwnd, owner);
                    }
                    if !GetPropW(hwnd, TOOL_HIDDEN).is_null() {
                        let pos = &mut *(lparam as *mut WINDOWPOS);
                        pos.flags = (pos.flags & !SWP_SHOWWINDOW) | SWP_HIDEWINDOW;
                    }
                }
                WM_SIZE if wparam as u32 == SIZE_MINIMIZED => {
                    if has_way_back {
                        mark_tool_hidden(hwnd, owner);
                        ShowWindow(hwnd, SW_HIDE);
                        PostMessageW(hwnd, WM_APP_TOOL_HIDDEN, 0, 0);
                        return 0;
                    }
                    give_tool_taskbar_button(hwnd);
                }
                WM_APP_TOOL_HIDDEN => {
                    if hidden {
                        hide_minimized_tool(hwnd, owner);
                    }
                    return 0;
                }
                _ => {}
            }
        }
    }
    let result = dialog_proc_dispatch(hwnd, msg, wparam, lparam);
    if !owner.is_null()
        && msg != WM_NCDESTROY
        && msg != WM_PAINT
        && msg != WM_ERASEBKGND
        && IsWindow(owner) != 0
    {
        if let Some(app) = with_app(owner) {
            app.reconcile_theme();
        }
    }
    result
}

unsafe fn give_tool_taskbar_button(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if ex & WS_EX_APPWINDOW as isize == 0 || GetWindow(hwnd, GW_OWNER) != null_mut() {
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (ex | WS_EX_APPWINDOW as isize) & !(WS_EX_TOOLWINDOW as isize),
        );
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
    }
}

unsafe extern "system" fn dialog_proc_dispatch(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let dlg = &mut *ptr;
    match msg {
        WM_SIZE => {
            if matches!(dlg.kind, Kind::Notes { .. }) {
                layout_notes(dlg);
            } else if matches!(dlg.kind, Kind::Ai { .. }) && wparam as u32 != SIZE_MINIMIZED {
                layout_ai(dlg);
            }
            0
        }
        WM_APP_AI_DONE => {
            if lparam != 0 {
                let result = *Box::from_raw(lparam as *mut AiResult);
                ai_on_done(dlg, result);
            }
            0
        }
        WM_APP_NOTES_ZOOM => {
            notes_zoom_font(dlg, wparam);
            0
        }
        WM_CLOSE => {
            if dlg.modeless {
                DestroyWindow(hwnd);
            } else {
                // × / Alt+F4 ends this dialog only. Teardown happens in pump,
                // after the owner is enabled again. Do not forward WM_CLOSE.
                dlg.done = true;
            }
            0
        }
        WM_NCDESTROY => {
            if dlg.modeless {
                let owner = dlg.owner;
                let foreground = GetForegroundWindow();
                let focus = GetFocus();
                let was_active = foreground == hwnd
                    || foreground == owner
                    || (!focus.is_null() && (focus == hwnd || IsChild(hwnd, focus) != 0));
                if was_active
                    && !owner.is_null()
                    && IsWindow(owner) != 0
                    && IsWindowEnabled(owner) != 0
                    && IsIconic(owner) == 0
                    && (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD) == 0
                {
                    if foreground == hwnd {
                        SetForegroundWindow(owner);
                    }
                    schedule_session_focus(owner);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if TFTP_HWND.load(Ordering::Relaxed) == hwnd as isize {
                    TFTP_HWND.store(0, Ordering::Relaxed);
                    if let Some(app) = with_app(dlg.owner) {
                        app.tftp_log_hwnd = null_mut();
                        app.tftp_status_hwnd = null_mut();
                        app.tftp_toggle_hwnd = null_mut();
                    }
                    refresh_toolbar_btn(dlg.owner, ID_TFTP);
                }
                if CREDS_HWND.load(Ordering::Relaxed) == hwnd as isize {
                    CREDS_HWND.store(0, Ordering::Relaxed);
                    refresh_toolbar_btn(dlg.owner, ID_CREDS);
                }
                if TOOLS_HWND.load(Ordering::Relaxed) == hwnd as isize {
                    TOOLS_HWND.store(0, Ordering::Relaxed);
                    refresh_toolbar_btn(dlg.owner, ID_TOOLS);
                }
                if AI_HWND.load(Ordering::Relaxed) == hwnd as isize {
                    AI_HWND.store(0, Ordering::Relaxed);
                    if let Some(app) = with_app(dlg.owner) {
                        if app.ai_docked {
                            app.ai_docked = false;
                            app.layout();
                        }
                    }
                    refresh_toolbar_btn(dlg.owner, ID_AI);
                }
                if NOTES_HWND.load(Ordering::Relaxed) == hwnd as isize {
                    NOTES_HWND.store(0, Ordering::Relaxed);
                    if let Some(app) = with_app(dlg.owner) {
                        if app.notes_docked {
                            app.notes_docked = false;
                            app.layout();
                        }
                    }
                    refresh_toolbar_btn(dlg.owner, ID_NOTES);
                }
                if !dlg.bg_brush.is_null() {
                    DeleteObject(dlg.bg_brush as _);
                }
                if !dlg.field_brush.is_null() {
                    DeleteObject(dlg.field_brush as _);
                }
                if !dlg.button_brush.is_null() {
                    DeleteObject(dlg.button_brush as _);
                }
                if let Kind::Notes { content_font, .. } = &mut dlg.kind {
                    if !content_font.is_null() {
                        DeleteObject(*content_font as _);
                        *content_font = null_mut();
                    }
                }
                drop(Box::from_raw(ptr));
            }
            0
        }
        WM_KEYDOWN if wparam == 0x1B => {
            if dlg.modeless {
                DestroyWindow(hwnd);
            } else {
                dlg.done = true;
            }
            0
        }
        WM_ERASEBKGND => {
            if !dlg.bg_brush.is_null() {
                let mut rc: RECT = zeroed();
                GetClientRect(hwnd, &mut rc);
                FillRect(wparam as _, &rc, dlg.bg_brush);
            }
            1
        }
        WM_CTLCOLORDLG => dlg.bg_brush as LRESULT,
        WM_CTLCOLORSTATIC => color_dialog(dlg, wparam as _, true),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => color_dialog(dlg, wparam as _, false),
        WM_CTLCOLORBTN => {
            if let Some(colors) = dialog_palette(dlg) {
                SetTextColor(wparam as _, colors.label.to_colorref());
                SetBkColor(wparam as _, colors.bg.to_colorref());
                SetBkMode(wparam as _, OPAQUE as i32);
            }
            dlg.button_brush as LRESULT
        }
        WM_MOUSEACTIVATE => MA_ACTIVATE as LRESULT,
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            if let Some(app) = with_app(dlg.owner) {
                if is_checkbox_id(dis.CtlID as i32) {
                    super::chrome::paint_dialog_check(app, dis, check_on(dlg, dis.CtlID as i32));
                } else {
                    super::chrome::paint_dialog_button(app, dis, is_primary_id(dis.CtlID as i32));
                }
            }
            1
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let code = ((wparam >> 16) & 0xffff) as u32;
            let ctrl = lparam as HWND;
            if id == D_AI_DOCK {
                if let Some((owner, want_docked, snap)) = ai_snapshot(dlg) {
                    AI_HWND.store(0, Ordering::Relaxed);
                    DestroyWindow(hwnd);
                    if let Some(app) = with_app(owner) {
                        app.config.extra.insert("aiDocked".into(), want_docked.into());
                        let _ = app.config.save(&app.config_path);
                    }
                    open_ai_window(owner, want_docked, Some(snap));
                }
                return 0;
            }
            if id == D_NOTES_DOCK {
                let state = match &dlg.kind {
                    Kind::Notes {
                        filter_combo,
                        tag_filter_combo,
                        search,
                        selected_id,
                        cat_combo,
                        title,
                        tags_edit,
                        content,
                        docked,
                        ..
                    } => Some((
                        dlg.owner,
                        !*docked,
                        NotesSnapshot {
                            filter: combo_text(*filter_combo),
                            tag_filter: combo_text(*tag_filter_combo),
                            search: get_text(*search),
                            selected_id: selected_id.clone(),
                            cat: get_text(*cat_combo),
                            title: get_text(*title),
                            tags: get_text(*tags_edit),
                            content: get_text(*content),
                        },
                    )),
                    _ => None,
                };
                if let Some((owner, want_docked, snap)) = state {
                    NOTES_HWND.store(0, Ordering::Relaxed);
                    DestroyWindow(hwnd);
                    open_notes_window(owner, want_docked, Some(snap));
                    return 0;
                }
            }
            if code == CBN_DROPDOWN && !ctrl.is_null() {
                SetWindowPos(
                    ctrl,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            on_dialog_command(dlg, id, code);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn on_dialog_command(dlg: &mut Dialog, id: i32, code: u32) {
    if id == D_AI_DEVICE && (code == CBN_SELCHANGE || code == CBN_KILLFOCUS) {
        ai_save_device(dlg, code == CBN_SELCHANGE);
        return;
    }
    if id == D_AI_PRESET && code == CBN_SELCHANGE {
        ai_on_preset_change(dlg);
        return;
    }
    if id == D_AI_BASE && code == EN_KILLFOCUS {
        ai_sync_preset(dlg);
        ai_refresh_key_cue(dlg);
        return;
    }
    if id == D_PROTO && code == CBN_SELCHANGE {
        if let Kind::Session { fields, .. } = &dlg.kind {
            apply_protocol_visibility(fields);
        }
        return;
    }
    if id == D_CREDS_INPUT && code == EN_CHANGE {
        refresh_creds(dlg);
        return;
    }
    if (id == D_NOTES_FILTER && code == CBN_SELCHANGE)
        || (id == D_NOTES_TAG_FILTER && code == CBN_SELCHANGE)
        || (id == D_NOTES_SEARCH && code == EN_CHANGE)
    {
        refresh_notes_list(dlg, true);
        return;
    }
    if id == D_NOTES_LIST && code == LBN_SELCHANGE {
        load_selected_note(dlg);
        return;
    }
    if id == D_AI_INPUT && code == EN_CHANGE {
        ai_normalize_input_newlines(dlg);
        ai_update_counter(dlg);
        return;
    }
    if matches!(dlg.kind, Kind::Ai { .. }) && (code == BN_CLICKED as u32 || code == 0) {
        match id {
            D_AI_SAVE_CFG => ai_save_config(dlg),
            D_AI_GETKEY => ai_open_key_page(dlg),
            D_AI_TEST => ai_test_connection(dlg),
            D_AI_CFG => ai_set_cfg_open(dlg, !AI_CFG_OPEN.load(Ordering::Relaxed)),
            D_AI_WORDS => ai_edit_words(dlg),
            D_AI_SAFETY => ai_show_safety(dlg),
            D_AI_SEND => ai_send(dlg),
            D_AI_PASTE => {
                if let (Kind::Ai { input, .. }, Some(clip)) = (&dlg.kind, clipboard_get()) {
                    set_text(*input, &crlf(&clip));
                }
                ai_update_counter(dlg);
            }
            D_AI_CLEAR => {
                if let Kind::Ai { input, .. } = &dlg.kind {
                    set_text(*input, "");
                }
                ai_update_counter(dlg);
            }
            D_AI_COPY => ai_copy(dlg),
            D_AI_FILL => ai_fill_cmd_bar(dlg),
            D_AI_NOTE => ai_save_note(dlg),
            _ => {}
        }
        return;
    }
    if id == D_TOOLS_LIST && code == LBN_SELCHANGE {
        load_selected_ext_tool(dlg);
        return;
    }
    if id == D_TOOLS_LIST && code == LBN_DBLCLK {
        load_selected_ext_tool(dlg);
        launch_current_ext_tool(dlg);
        return;
    }
    if id == D_MV_SEARCH && code == EN_CHANGE {
        refresh_mac_vault_list(dlg, false);
        return;
    }
    if id == D_MV_LIST && code == LBN_SELCHANGE {
        load_selected_mac_vault(dlg);
        return;
    }
    if code != BN_CLICKED && id != D_OK && id != D_CANCEL {
        // Menu-less dialog buttons still report BN_CLICKED. Ignore edits.
        if id != D_CISCO && id != D_HUAWEI && id != D_PING {
            return;
        }
    }
    if is_checkbox_id(id) && code == BN_CLICKED {
        let next = !check_on(dlg, id);
        put_check(dlg, id, next);
        if let Some(hwnd) = checkbox_hwnd(dlg, id) {
            unsafe { InvalidateRect(hwnd, null(), 1) };
        }
        if id == D_MV_AUTO {
            mac_vault_toggle_auto(dlg, next);
        } else if id == D_MV_SHOW_PW {
            mac_vault_toggle_show_pw(dlg, next);
        }
        return;
    }
    match id {
        D_CANCEL => {
            if dlg.modeless {
                unsafe { DestroyWindow(dlg.hwnd) };
            } else {
                dlg.done = true;
            }
        }
        D_NOTES_NEW => {
            notes_start_new(dlg);
        }
        D_NOTES_SAVE => {
            notes_save_current(dlg);
        }
        D_NOTES_DEL => {
            notes_delete_current(dlg);
        }
        D_NOTES_COPY => {
            notes_copy_current(dlg);
        }
        D_NOTES_ADD_CAT => {
            notes_add_category(dlg);
        }

        D_NOTES_IMPORT => {
            notes_import_json(dlg);
        }
        D_NOTES_EXPORT => {
            notes_export_json(dlg);
        }
        D_NOTES_FONT_DEC => {
            notes_zoom_font(dlg, 2);
        }
        D_NOTES_FONT_INC => {
            notes_zoom_font(dlg, 1);
        }
        D_TOOLS_NEW => {
            ext_tools_new(dlg);
        }
        D_TOOLS_DEL => {
            ext_tools_delete(dlg);
        }
        D_TOOLS_BROWSE => {
            ext_tools_browse(dlg);
        }
        D_TOOLS_SAVE => {
            ext_tools_save(dlg);
        }
        D_MV_NEW => mac_vault_new(dlg),
        D_MV_DEL => mac_vault_delete(dlg),
        D_MV_SAVE => mac_vault_save(dlg),
        D_MV_COPY_L1 => mac_vault_copy(dlg, false),
        D_MV_COPY_L2 => mac_vault_copy(dlg, true),
        D_MV_IMPORT => mac_vault_transfer(dlg, false),
        D_MV_EXPORT => mac_vault_transfer(dlg, true),
        D_TOOLS_LAUNCH => {
            launch_current_ext_tool(dlg);
        }
        D_CREDS_PASTE => {
            if let Kind::Creds { input, status, .. } = dlg.kind {
                if let Some(clip) = clipboard_get() {
                    set_text(input, &clip);
                    refresh_creds(dlg);
                } else {
                    set_text(status, omnicrt_native::i18n::pick("剪贴板为空", "Clipboard is empty"));
                }
            }
        }
        D_CREDS_CLEAR => {
            if let Kind::Creds {
                input,
                l1_user,
                l1_pass,
                l2_user,
                l2_pass,
                p26_user,
                p26_pass,
                status,
            } = dlg.kind
            {
                for h in [input, l1_user, l1_pass, l2_user, l2_pass, p26_user, p26_pass] {
                    set_text(h, "");
                }
                set_text(status, omnicrt_native::i18n::pick("已清空", "Cleared"));
            }
        }
        D_CREDS_COPY23 => {
            if let Kind::Creds { input, status, .. } = dlg.kind {
                let parsed = extract_telnet_creds(&get_text(input));
                let text = parsed.port23_text();
                if text.is_empty() {
                    set_text(status, omnicrt_native::i18n::pick("未提取到 23 端口账号密码", "No port 23 credentials found"));
                } else {
                    clipboard_set(dlg.hwnd, &text);
                    set_text(status, &if omnicrt_native::i18n::is_zh() { format!("已复制 23 端口全部（{} 行）", parsed.port23.len()) } else { format!("Copied all port 23 credentials ({} lines)", parsed.port23.len()) });
                }
            }
        }
        D_CREDS_COPY26 => {
            if let Kind::Creds { input, status, .. } = dlg.kind {
                let parsed = extract_telnet_creds(&get_text(input));
                let text = parsed.port26_text();
                if text.is_empty() {
                    set_text(status, omnicrt_native::i18n::pick("未提取到 26 端口账号密码", "No port 26 credentials found"));
                } else {
                    clipboard_set(dlg.hwnd, &text);
                    set_text(status, &if omnicrt_native::i18n::is_zh() { format!("已复制 26 端口全部（{} 行）", parsed.port26.len()) } else { format!("Copied all port 26 credentials ({} lines)", parsed.port26.len()) });
                }
            }
        }
        D_CREDS_COPY_L1U
        | D_CREDS_COPY_L1P
        | D_CREDS_COPY_L2U
        | D_CREDS_COPY_L2P
        | D_CREDS_COPY_26U
        | D_CREDS_COPY_26P => {
            if let Kind::Creds {
                l1_user,
                l1_pass,
                l2_user,
                l2_pass,
                p26_user,
                p26_pass,
                status,
                ..
            } = dlg.kind
            {
                let (ctrl, name) = match id {
                    D_CREDS_COPY_L1U => (l1_user, omnicrt_native::i18n::pick("23 端口 L1 账号", "Port 23 L1 user")),
                    D_CREDS_COPY_L1P => (l1_pass, omnicrt_native::i18n::pick("23 端口 L1 密码", "Port 23 L1 pass")),
                    D_CREDS_COPY_L2U => (l2_user, omnicrt_native::i18n::pick("23 端口 L2 账号", "Port 23 L2 user")),
                    D_CREDS_COPY_L2P => (l2_pass, omnicrt_native::i18n::pick("23 端口 L2 密码", "Port 23 L2 pass")),
                    D_CREDS_COPY_26U => (p26_user, omnicrt_native::i18n::pick("26 端口账号", "Port 26 user")),
                    _ => (p26_pass, omnicrt_native::i18n::pick("26 端口密码", "Port 26 pass")),
                };
                let val = get_text(ctrl);
                if val.trim().is_empty() {
                    set_text(status, &if omnicrt_native::i18n::is_zh() { format!("{name} 为空") } else { format!("{name} is empty") });
                } else {
                    clipboard_set(dlg.hwnd, val.trim());
                    set_text(status, &if omnicrt_native::i18n::is_zh() { format!("已复制 {name}") } else { format!("Copied {name}") });
                }
            }
        }
        D_OK | D_CONNECT | D_SAVE_CONNECT | D_APPLY => commit(dlg, id),
        D_RUN => {
            if let Kind::Script { source, .. } = &dlg.kind {
                let text = get_text(*source);
                if let Some(app) = with_app(dlg.owner) {
                    app.run_script(&text);
                }
            }
        }
        D_STOP => {
            if let Some(app) = with_app(dlg.owner) {
                app.stop_script();
            }
        }
        D_CISCO => set_script(dlg, cisco_inspect_template()),
        D_HUAWEI => set_script(dlg, huawei_save_template()),
        D_PING => set_script(dlg, loop_ping_template()),
        D_TFTP_TOGGLE => tftp_toggle(dlg),
        D_TFTP_REFRESH => {
            if let Some(app) = with_app(dlg.owner) {
                app.refresh_tftp_dialog();
            }
        }
        D_TFTP_CLEAR => {
            if let Some(app) = with_app(dlg.owner) {
                app.clear_tftp_log();
                app.refresh_tftp_dialog();
            }
        }
        D_TFTP_OPEN => {
            if let Some(app) = with_app(dlg.owner) {
                if let Kind::Tftp { root, .. } = &dlg.kind {
                    let text = get_text(*root);
                    app.config.tftp_root = text;
                }
                app.open_tftp_folder();
            }
        }
        D_LOG_TOGGLE => session_log_toggle(dlg),
        D_LOG_SAVE => session_log_save_defaults(dlg),
        D_LOG_OPEN_DIR => {
            if let (Kind::SessionLog { dir, .. }, Some(app)) = (&dlg.kind, with_app(dlg.owner)) {
                app.open_log_folder(&get_text(*dir));
            }
        }
        D_LOG_OPEN_FILE => {
            if let (Kind::SessionLog { dir, file_name, .. }, Some(app)) =
                (&dlg.kind, with_app(dlg.owner))
            {
                app.open_log_file(&get_text(*dir), &get_text(*file_name));
            }
        }
        _ => {}
    }
}

fn set_script(dlg: &Dialog, text: &str) {
    if let Kind::Script { source, .. } = &dlg.kind {
        set_text(*source, text);
    }
}

fn commit(dlg: &mut Dialog, id: i32) {
    let send_enter = check_on(dlg, 70);
    let session_meta = match &dlg.kind {
        Kind::Session {
            quick, editing_id, ..
        } => Some((*quick, editing_id.clone())),
        _ => None,
    };
    if let Some((quick, editing_id)) = session_meta {
        let mut session = read_session_with_parent(dlg);
        if quick {
            session.name = if session.name.is_empty() {
                session.display_target()
            } else {
                session.name.clone()
            };
            if let Some(app) = with_app(dlg.owner) {
                app.open_tab(session);
            }
        } else if let Some(app) = with_app(dlg.owner) {
            if let Some(existing) = editing_id.as_ref() {
                session.id = existing.clone();
                if let Some(slot) = app.store.session_by_id_mut(existing) {
                    let extra = slot.extra.clone();
                    *slot = session.clone();
                    slot.extra = extra;
                }
            } else {
                if session.id.is_empty() {
                    session = SessionConfig {
                        id: uuid_fallback(),
                        ..session
                    };
                }
                app.store.sessions.push(session.clone());
            }
            let _ = app.store.save_sessions();
            app.rebuild_tree();
            if id == D_SAVE_CONNECT {
                app.open_tab(session);
            }
        }
        dlg.done = true;
        return;
    }
    match &dlg.kind {
        Kind::Session { .. } => {}
        Kind::Folder {
            editing_id,
            name,
            parent,
        } => {
            let folder_name = get_text(*name);
            if folder_name.trim().is_empty() {
                return;
            }
            let parent_id = folder_parent_id(dlg.owner, *parent);
            if let Some(app) = with_app(dlg.owner) {
                if let Some(id) = editing_id {
                    if let Some(folder) = app.store.folders.iter_mut().find(|f| f.id == *id) {
                        folder.name = folder_name;
                        folder.parent_id = parent_id;
                    }
                } else {
                    app.store
                        .folders
                        .push(FolderConfig::new_named(folder_name, parent_id));
                }
                let _ = app.store.save_folders();
                app.rebuild_tree();
            }
            dlg.done = true;
        }
        Kind::CmdItem {
            editing_id,
            action,
            name,
            folder,
            folder_ids,
            content,
            description,
        } => {
            let act = if combo_index(*action) == 1 {
                CommandAction::Script
            } else {
                CommandAction::Send
            };
            let raw_content = get_text(*content).replace("\r\n", "\n");
            let raw_name = get_text(*name).trim().to_string();
            let final_name = if !raw_name.is_empty() {
                raw_name
            } else {
                let first_line = raw_content
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim())
                    .unwrap_or("");
                if first_line.is_empty() {
                    return;
                }
                first_line.chars().take(32).collect()
            };
            let desc = get_text(*description).trim().to_string();
            let target_parent = folder_ids
                .get(combo_index(*folder))
                .cloned()
                .unwrap_or_default();
            if let Some(app) = with_app(dlg.owner) {
                let saved_id = if let Some(id) = editing_id {
                    if let Some(CommandNode::Command {
                        name: n,
                        action: a,
                        content: c,
                        description: d,
                        ..
                    }) = find_node_mut(&mut app.store.commands.items, id)
                    {
                        *n = final_name;
                        *a = act;
                        *c = raw_content;
                        *d = desc;
                    }
                    let cur_parent = find_parent_id(&app.store.commands.items, id)
                        .unwrap_or_default();
                    if cur_parent != target_parent {
                        move_node(
                            &mut app.store.commands.items,
                            id,
                            DropTarget::IntoFolder(target_parent),
                        );
                    }
                    id.clone()
                } else {
                    let node = CommandNode::new_command(final_name, act, raw_content, desc);
                    let id = node.id().to_string();
                    insert_node(&mut app.store.commands.items, &target_parent, node);
                    id
                };
                let _ = app.store.save_commands();
                app.select_cmd_node(Some(saved_id));
                app.rebuild_cmd_tree();
            }
            dlg.done = true;
        }
        Kind::CmdFolder {
            editing_id,
            name,
            folder,
            folder_ids,
        } => {
            let folder_name = get_text(*name).trim().to_string();
            if folder_name.is_empty() {
                return;
            }
            let target_parent = folder_ids
                .get(combo_index(*folder))
                .cloned()
                .unwrap_or_default();
            if let Some(app) = with_app(dlg.owner) {
                let saved_id = if let Some(id) = editing_id {
                    rename_node(&mut app.store.commands.items, id, &folder_name);
                    let cur_parent = find_parent_id(&app.store.commands.items, id)
                        .unwrap_or_default();
                    if cur_parent != target_parent {
                        move_node(
                            &mut app.store.commands.items,
                            id,
                            DropTarget::IntoFolder(target_parent),
                        );
                    }
                    id.clone()
                } else {
                    let node = CommandNode::new_folder(folder_name);
                    let id = node.id().to_string();
                    insert_node(&mut app.store.commands.items, &target_parent, node);
                    id
                };
                let _ = app.store.save_commands();
                app.select_cmd_node(Some(saved_id));
                app.rebuild_cmd_tree();
            }
            dlg.done = true;
        }
        Kind::CmdRename { node_id, name } => {
            let new_name = get_text(*name).trim().to_string();
            if new_name.is_empty() {
                return;
            }
            if let Some(app) = with_app(dlg.owner) {
                if rename_node(&mut app.store.commands.items, node_id, &new_name) {
                    let _ = app.store.save_commands();
                    app.rebuild_cmd_tree();
                }
            }
            dlg.done = true;
        }
        Kind::Button {
            editing_id,
            label,
            action,
            content,
            group,
            color,
            description,
            send_enter: _,
        } => {
            let mut button = QuickButton::new(
                get_text(*label),
                combo_text(*action),
                get_text(*content),
                get_text(*group),
            );
            let color_text = get_text(*color);
            if !color_text.trim().is_empty() {
                button.color = color_text;
            }
            let description = get_text(*description);
            if let Some(app) = with_app(dlg.owner) {
                if let Some(id) = editing_id {
                    button.id = id.clone();
                    if let Some(slot) = app.store.buttons.iter_mut().find(|b| b.id == *id) {
                        let mut extra = slot.extra.clone();
                        extra.insert("description".into(), serde_json::Value::String(description));
                        extra.insert("sendEnter".into(), serde_json::Value::Bool(send_enter));
                        *slot = button;
                        slot.extra = extra;
                    }
                } else {
                    button
                        .extra
                        .insert("description".into(), serde_json::Value::String(description));
                    button
                        .extra
                        .insert("sendEnter".into(), serde_json::Value::Bool(send_enter));
                    app.store.buttons.push(button);
                }
                let _ = app.store.save_buttons();
                app.fill_group_combo();
                app.rebuild_quick_buttons();
                app.layout();
            }
            dlg.done = true;
        }
        Kind::Data { path } => {
            let value = get_text(*path);
            if let Some(app) = with_app(dlg.owner) {
                app.config.data_dir = value;
                let _ = app.config.save(&app.config_path);
                app.reload_store();
                app.set_status(omnicrt_native::i18n::pick("数据源已更新", "Data source updated"));
            }
            dlg.done = true;
        }
        Kind::Script { .. } => dlg.done = true,
        Kind::Tftp { .. } => dlg.done = true,
        Kind::AiWords { edit, result } => {
            unsafe {
                *(*result) = Some(get_text(*edit));
            }
            dlg.done = true;
        }
        Kind::NoteCategory { name, result } => {
            let val = get_text(*name).trim().to_string();
            if !val.is_empty() {
                unsafe {
                    *(*result) = Some(val);
                }
            }
            dlg.done = true;
        }
        Kind::SessionLog { .. } | Kind::Creds { .. } | Kind::Notes { .. } | Kind::ExtTools { .. } | Kind::MacVault { .. } | Kind::Ai { .. } => dlg.done = true,
    }
}

fn uuid_fallback() -> String {
    SessionConfig::new_named("").id
}

fn folder_parent_id(owner: HWND, combo: HWND) -> String {
    if combo_index(combo) == 0 {
        return String::new();
    }
    let text = combo_text(combo);
    if text == "(root)" || text == "(根目录)" || text.is_empty() {
        return String::new();
    }
    with_app(owner)
        .and_then(|app| {
            app.store
                .folders
                .iter()
                .find(|f| f.name == text)
                .map(|f| f.id.clone())
        })
        .unwrap_or_default()
}

unsafe fn build_session(
    dlg: &mut Dialog,
    seed: &SessionConfig,
    quick: bool,
    editing_id: Option<&str>,
) {
    let hwnd = dlg.hwnd;
    let mut fields = SessionFields::empty();
    let mut y_left = 10;
    let mut y_right = 10;
    let add = |fields: &mut SessionFields,
               y: &mut i32,
               col: i32,
               label: &str,
               class: PCWSTR,
               style: u32,
               id: i32,
               serial_only: bool,
               net_only: bool|
     -> HWND {
        let check = style == BS_AUTOCHECKBOX as u32;
        let combo = class_is(class, w!("COMBOBOX"));
        let lab = child(hwnd, inst(), w!("STATIC"), label, WS_CHILD | WS_VISIBLE, 0);
        let ctrl = child(
            hwnd,
            inst(),
            class,
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | if combo { WS_CLIPSIBLINGS } else { 0 }
                | if check { BS_OWNERDRAW as u32 } else { style },
            id,
        );
        let x = if col == 0 { d(12) } else { d(390) };
        MoveWindow(lab, x, d(*y) + d(3), d(88), d(18), 1);
        if check {
            super::chrome::subclass_button(ctrl);
            MoveWindow(
                ctrl,
                x + d(92),
                d(*y),
                d(DIALOG_CHECKBOX_PX),
                d(DIALOG_CHECKBOX_PX),
                1,
            );
        } else {
            // ComboBox window height includes the dropped list. 22px leaves a 0px list.
            MoveWindow(
                ctrl,
                x + d(92),
                d(*y),
                d(250),
                if combo {
                    d(220)
                } else if style & ES_MULTILINE as u32 != 0 {
                    d(48)
                } else {
                    d(22)
                },
                1,
            );
        }
        fields.rows.push(Field {
            label: lab,
            ctrl,
            serial_only,
            net_only,
        });
        *y += 26;
        ctrl
    };

    fields.name = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("名称", "Name"),
        w!("EDIT"),
        edit_style(),
        100,
        false,
        false,
    );
    fields.protocol = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("协议", "Protocol"),
        w!("COMBOBOX"),
        combo_style(),
        D_PROTO,
        false,
        false,
    );
    fields.host = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("主机", "Host"),
        w!("EDIT"),
        edit_style(),
        101,
        false,
        true,
    );
    fields.port = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("端口", "Port"),
        w!("EDIT"),
        edit_style(),
        102,
        false,
        true,
    );
    fields.user = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("用户名", "User"),
        w!("EDIT"),
        edit_style(),
        103,
        false,
        true,
    );
    fields.auth = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("认证方式", "Auth"),
        w!("COMBOBOX"),
        combo_style(),
        104,
        false,
        true,
    );
    fields.password = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("密码", "Password"),
        w!("EDIT"),
        edit_style() | ES_PASSWORD as u32,
        105,
        false,
        true,
    );
    fields.key = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("私钥路径", "Key"),
        w!("EDIT"),
        edit_style(),
        106,
        false,
        true,
    );
    fields.passphrase = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("私钥口令", "Passphrase"),
        w!("EDIT"),
        edit_style() | ES_PASSWORD as u32,
        107,
        false,
        true,
    );
    fields.serial = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("串口", "COM"),
        w!("COMBOBOX"),
        WS_VSCROLL | CBS_DROPDOWN as u32,
        108,
        true,
        false,
    );
    fields.baud = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("波特率", "Baud"),
        w!("COMBOBOX"),
        combo_style(),
        109,
        true,
        false,
    );
    fields.data_bits = add(
        &mut fields,
        &mut y_left,
        0,
        omnicrt_native::i18n::pick("数据位", "Data bits"),
        w!("EDIT"),
        edit_style(),
        110,
        true,
        false,
    );

    fields.stop_bits = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("停止位", "Stop bits"),
        w!("EDIT"),
        edit_style(),
        111,
        true,
        false,
    );
    fields.parity = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("校验位", "Parity"),
        w!("COMBOBOX"),
        combo_style(),
        112,
        true,
        false,
    );
    fields.flow = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("流控", "Flow"),
        w!("COMBOBOX"),
        combo_style(),
        113,
        true,
        false,
    );
    fields.encoding = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("编码", "Encoding"),
        w!("COMBOBOX"),
        combo_style(),
        114,
        false,
        false,
    );
    fields.term = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("终端类型", "Term"),
        w!("EDIT"),
        edit_style(),
        115,
        false,
        false,
    );
    fields.keepalive = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("保活(秒)", "Keepalive"),
        w!("EDIT"),
        edit_style(),
        116,
        false,
        false,
    );
    fields.anti = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("防空闲", "Anti-idle"),
        w!("BUTTON"),
        BS_AUTOCHECKBOX as u32,
        117,
        false,
        false,
    );
    fields.interval = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("空闲(秒)", "Idle sec"),
        w!("EDIT"),
        edit_style(),
        118,
        false,
        false,
    );
    fields.idle = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("空闲发送", "Idle text"),
        w!("EDIT"),
        edit_style(),
        119,
        false,
        false,
    );
    fields.log_mode = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("日志模式", "Log mode"),
        w!("COMBOBOX"),
        combo_style(),
        120,
        false,
        false,
    );
    fields.auto_log = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("自动日志", "Auto log"),
        w!("BUTTON"),
        BS_AUTOCHECKBOX as u32,
        121,
        false,
        false,
    );
    fields.log_ts = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("日志时间", "Log time"),
        w!("BUTTON"),
        BS_AUTOCHECKBOX as u32,
        122,
        false,
        false,
    );
    fields.cursor = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("光标样式", "Cursor"),
        w!("COMBOBOX"),
        combo_style(),
        124,
        false,
        false,
    );
    fields.blink = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("光标闪烁", "Blink"),
        w!("BUTTON"),
        BS_AUTOCHECKBOX as u32,
        125,
        false,
        false,
    );
    fields.folder = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("文件夹", "Folder"),
        w!("COMBOBOX"),
        combo_style(),
        126,
        false,
        false,
    );
    fields.group = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("分组", "Group"),
        w!("EDIT"),
        edit_style(),
        127,
        false,
        false,
    );
    fields.timestamps = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("屏幕时间", "Timestamps"),
        w!("BUTTON"),
        BS_AUTOCHECKBOX as u32,
        128,
        false,
        false,
    );
    fields.font = add(
        &mut fields,
        &mut y_right,
        1,
        omnicrt_native::i18n::pick("字号(px)", "Font px"),
        w!("EDIT"),
        edit_style(),
        129,
        false,
        false,
    );

    fill_session_controls(dlg, &fields, seed);
    apply_protocol_visibility(&fields);

    let by = 540;
    if quick {
        place_button(hwnd, D_CONNECT, omnicrt_native::i18n::pick("连接", "Connect"), 12, by, 100);
    } else {
        place_button(hwnd, D_OK, omnicrt_native::i18n::pick("保存", "Save"), 12, by, 90);
        place_button(hwnd, D_SAVE_CONNECT, omnicrt_native::i18n::pick("保存并连接", "Save and Connect"), 110, by, 130);
    }
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 250, by, 90);
    apply_font(dlg.owner, hwnd);
    SetFocus(fields.name);
    dlg.kind = Kind::Session {
        quick,
        editing_id: editing_id.map(|s| s.to_string()),
        fields,
    };
}

fn fill_session_controls(dlg: &mut Dialog, fields: &SessionFields, seed: &SessionConfig) {
    let owner = dlg.owner;
    set_text(fields.name, &seed.name);
    for item in ["ssh", "telnet", "serial"] {
        combo_add(fields.protocol, item);
    }
    select_combo(fields.protocol, &seed.protocol);
    set_text(fields.host, &seed.host);
    set_text(fields.port, &seed.effective_port().to_string());
    set_text(fields.user, &seed.username);
    for item in ["password", "key"] {
        combo_add(fields.auth, item);
    }
    select_combo(fields.auth, &seed.auth_type);
    set_text(fields.password, &seed.password);
    set_text(fields.key, &seed.private_key);
    set_text(fields.passphrase, &seed.passphrase);
    for port in list_ports() {
        combo_add(fields.serial, &port.friendly);
    }
    if !seed.serial_port.is_empty() {
        set_text(fields.serial, &seed.serial_port);
    }
    for baud in BAUD_RATES {
        combo_add(fields.baud, &baud.to_string());
    }
    select_combo(fields.baud, &seed.baud_rate.to_string());
    set_text(fields.data_bits, &seed.data_bits.to_string());
    set_text(fields.stop_bits, &seed.stop_bits.to_string());
    for item in ["none", "even", "odd"] {
        combo_add(fields.parity, item);
    }
    select_combo(fields.parity, &seed.parity);
    for item in ["none", "software", "hardware"] {
        combo_add(fields.flow, item);
    }
    select_combo(fields.flow, &seed.flow_control);
    for item in ["utf-8", "gbk", "gb2312", "big5"] {
        combo_add(fields.encoding, item);
    }
    select_combo(fields.encoding, &seed.encoding);
    set_text(fields.term, &seed.terminal_type);
    set_text(fields.keepalive, &seed.keep_alive_interval.to_string());
    put_check(dlg, 117, seed.anti_idle_enabled);
    set_text(fields.interval, &seed.anti_idle_interval.to_string());
    set_text(fields.idle, &seed.anti_idle_string);
    for item in ["clean", "raw"] {
        combo_add(fields.log_mode, item);
    }
    select_combo(fields.log_mode, &seed.log_mode);
    put_check(dlg, 121, seed.auto_log);
    put_check(dlg, 122, seed.log_timestamp_enabled);
    for item in ["bar", "block", "underline"] {
        combo_add(fields.cursor, item);
    }
    select_combo(fields.cursor, &seed.cursor_style);
    put_check(dlg, 125, seed.cursor_blink);
    let root_label = omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::RootFolder);
    combo_add(fields.folder, root_label);
    if let Some(app) = with_app(owner) {
        for folder in &app.store.folders {
            combo_add(fields.folder, &folder.name);
        }
        let parent_name = app
            .store
            .folders
            .iter()
            .find(|f| f.id == seed.parent_id)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| root_label.into());
        select_combo(fields.folder, &parent_name);
    }
    set_text(fields.group, &seed.group);
    put_check(dlg, 128, seed.timestamp_enabled);
    set_text(fields.font, &format!("{}", seed.font_size as i32));
}

fn read_session(dlg: &Dialog, fields: &SessionFields) -> SessionConfig {
    let mut session = SessionConfig::new_named(get_text(fields.name));
    session.protocol = combo_text(fields.protocol);
    session.host = get_text(fields.host);
    session.port = get_text(fields.port).parse().unwrap_or(0);
    session.username = get_text(fields.user);
    session.auth_type = combo_text(fields.auth);
    session.password = get_text(fields.password);
    session.private_key = get_text(fields.key);
    session.passphrase = get_text(fields.passphrase);
    session.serial_port = serial_name(&get_text(fields.serial));
    session.baud_rate = combo_text(fields.baud).parse().unwrap_or(9600);
    session.data_bits = get_text(fields.data_bits).parse().unwrap_or(8);
    session.stop_bits = get_text(fields.stop_bits).parse().unwrap_or(1);
    session.parity = combo_text(fields.parity);
    session.flow_control = combo_text(fields.flow);
    session.encoding = combo_text(fields.encoding);
    session.terminal_type = get_text(fields.term);
    session.keep_alive_interval = get_text(fields.keepalive).parse().unwrap_or(30);
    session.anti_idle_enabled = check_on(dlg, 117);
    session.anti_idle_interval = get_text(fields.interval).parse().unwrap_or(60);
    session.anti_idle_string = get_text(fields.idle);
    session.log_mode = combo_text(fields.log_mode);
    session.auto_log = check_on(dlg, 121);
    session.log_timestamp_enabled = check_on(dlg, 122);
    session.theme = with_app(dlg.owner)
        .map(|app| app.config.theme.clone())
        .unwrap_or_default();
    session.cursor_style = combo_text(fields.cursor);
    session.cursor_blink = check_on(dlg, 125);
    session.group = get_text(fields.group);
    session.timestamp_enabled = check_on(dlg, 128);
    session.font_size = get_text(fields.font).parse().unwrap_or(14.0);
    session.parent_id = String::new();
    // parent resolved by caller context is stored as folder name; map below if possible
    session
}

fn serial_name(text: &str) -> String {
    // Friendly labels look like "COM3 (USB Serial)". Keep the port token.
    text.split_whitespace().next().unwrap_or(text).to_string()
}

fn apply_protocol_visibility(fields: &SessionFields) {
    let serial = combo_text(fields.protocol) == "serial";
    for row in &fields.rows {
        let show = if row.serial_only {
            serial
        } else if row.net_only {
            !serial
        } else {
            true
        };
        unsafe {
            ShowWindow(row.label, if show { SW_SHOW } else { SW_HIDE });
            ShowWindow(row.ctrl, if show { SW_SHOW } else { SW_HIDE });
        }
    }
}

unsafe fn build_folder(dlg: &mut Dialog, editing_id: Option<&str>) {
    let hwnd = dlg.hwnd;
    let name = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        40,
    );
    let parent = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        41,
    );
    let root_label = omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::RootFolder);
    label(hwnd, omnicrt_native::i18n::pick("名称", "Name"), 12, 16);
    MoveWindow(name, d(100), d(12), d(280), d(22), 1);
    label(hwnd, omnicrt_native::i18n::pick("上级目录", "Parent"), 12, 48);
    MoveWindow(parent, d(100), d(44), d(280), d(220), 1);
    combo_add(parent, root_label);
    let mut current_name = String::new();
    let mut current_parent = root_label.to_string();
    if let Some(app) = with_app(dlg.owner) {
        for folder in &app.store.folders {
            if editing_id != Some(folder.id.as_str()) {
                combo_add(parent, &folder.name);
            }
        }
        if let Some(id) = editing_id {
            if let Some(folder) = app.store.folders.iter().find(|f| f.id == id) {
                current_name = folder.name.clone();
                current_parent = app
                    .store
                    .folders
                    .iter()
                    .find(|f| f.id == folder.parent_id)
                    .map(|f| f.name.clone())
                    .unwrap_or_else(|| root_label.into());
            }
        }
    }
    set_text(name, &current_name);
    select_combo(parent, &current_parent);
    place_button(hwnd, D_OK, omnicrt_native::i18n::pick("保存", "Save"), 100, 100, 90);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 200, 100, 90);
    apply_font(dlg.owner, hwnd);
    SetFocus(name);
    dlg.kind = Kind::Folder {
        editing_id: editing_id.map(|s| s.to_string()),
        name,
        parent,
    };
}

fn to_crlf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

unsafe fn build_cmd_item(dlg: &mut Dialog, editing_id: Option<&str>, default_parent_id: &str) {
    let hwnd = dlg.hwnd;
    let action = combo(hwnd, 100, 12);
    let name = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        42,
    );
    let folder = combo(hwnd, 100, 72);
    let content = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32,
        43,
    );
    let hint = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("原样发送，需要回车请写 \\r；支持 \\r \\n \\t \\p(暂停1秒) \\e \\b \\\\", "Sent as-is; add \\r for Enter. Escapes: \\r \\n \\t \\p(1s) \\e \\b \\\\"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    let description = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        44,
    );

    label(hwnd, omnicrt_native::i18n::pick("功能", "Action"), 14, 16);
    MoveWindow(action, d(100), d(12), d(426), d(160), 1);
    label(hwnd, omnicrt_native::i18n::pick("名称", "Name"), 14, 46);
    MoveWindow(name, d(100), d(42), d(426), d(22), 1);
    label(hwnd, omnicrt_native::i18n::pick("所在文件夹", "Folder"), 14, 76);
    MoveWindow(folder, d(100), d(72), d(426), d(220), 1);
    label(hwnd, omnicrt_native::i18n::pick("命令内容", "Command"), 14, 106);
    MoveWindow(content, d(100), d(102), d(426), d(146), 1);
    MoveWindow(hint, d(100), d(252), d(426), d(20), 1);
    label(hwnd, omnicrt_native::i18n::pick("描述 (可选)", "Description"), 14, 282);
    MoveWindow(description, d(100), d(278), d(426), d(22), 1);

    combo_add(action, omnicrt_native::i18n::pick("发送字符串", "Send String"));
    combo_add(action, omnicrt_native::i18n::pick("运行脚本", "Run Script"));

    let mut folder_ids = vec![String::new()];
    combo_add(folder, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::RootFolder));
    let mut cur_action = CommandAction::Send;
    let mut cur_name = String::new();
    let mut cur_content = String::new();
    let mut cur_desc = String::new();
    let mut cur_parent = default_parent_id.to_string();

    if let Some(app) = with_app(dlg.owner) {
        for (fid, fpath) in list_folders(&app.store.commands.items, None) {
            folder_ids.push(fid);
            combo_add(folder, &fpath);
        }
        if let Some(id) = editing_id {
            if let Some(CommandNode::Command {
                name: n,
                action: a,
                content: c,
                description: desc,
                ..
            }) = find_node(&app.store.commands.items, id)
            {
                cur_action = *a;
                cur_name = n.clone();
                cur_content = c.clone();
                cur_desc = desc.clone();
            }
            if let Some(pid) = find_parent_id(&app.store.commands.items, id) {
                cur_parent = pid;
            }
        }
    }

    SendMessageW(
        action,
        CB_SETCURSEL,
        if cur_action.is_script() { 1 } else { 0 },
        0,
    );
    set_text(name, &cur_name);
    let fidx = folder_ids
        .iter()
        .position(|id| id == &cur_parent)
        .unwrap_or(0);
    SendMessageW(folder, CB_SETCURSEL, fidx, 0);
    set_text(content, &to_crlf(&cur_content));
    set_text(description, &cur_desc);

    place_button(hwnd, D_OK, omnicrt_native::i18n::pick("保存", "Save"), 100, 322, 96);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 206, 322, 96);
    apply_font(dlg.owner, hwnd);
    SetFocus(name);

    dlg.kind = Kind::CmdItem {
        editing_id: editing_id.map(|s| s.to_string()),
        action,
        name,
        folder,
        folder_ids,
        content,
        description,
    };
}

unsafe fn build_cmd_folder(dlg: &mut Dialog, editing_id: Option<&str>, default_parent_id: &str) {
    let hwnd = dlg.hwnd;
    let name = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        45,
    );
    let folder = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        46,
    );
    label(hwnd, omnicrt_native::i18n::pick("名称", "Name"), 14, 16);
    MoveWindow(name, d(100), d(12), d(294), d(22), 1);
    label(hwnd, omnicrt_native::i18n::pick("所在文件夹", "Folder"), 14, 48);
    MoveWindow(folder, d(100), d(44), d(294), d(220), 1);

    let mut folder_ids = vec![String::new()];
    combo_add(folder, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::RootFolder));
    let mut cur_name = String::new();
    let mut cur_parent = default_parent_id.to_string();

    if let Some(app) = with_app(dlg.owner) {
        for (fid, fpath) in list_folders(&app.store.commands.items, editing_id) {
            folder_ids.push(fid);
            combo_add(folder, &fpath);
        }
        if let Some(id) = editing_id {
            if let Some(node) = find_node(&app.store.commands.items, id) {
                cur_name = node.name().to_string();
            }
            if let Some(pid) = find_parent_id(&app.store.commands.items, id) {
                cur_parent = pid;
            }
        }
    }

    set_text(name, &cur_name);
    let fidx = folder_ids
        .iter()
        .position(|id| id == &cur_parent)
        .unwrap_or(0);
    SendMessageW(folder, CB_SETCURSEL, fidx, 0);

    place_button(hwnd, D_OK, omnicrt_native::i18n::pick("保存", "Save"), 100, 96, 96);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 206, 96, 96);
    apply_font(dlg.owner, hwnd);
    SetFocus(name);

    dlg.kind = Kind::CmdFolder {
        editing_id: editing_id.map(|s| s.to_string()),
        name,
        folder,
        folder_ids,
    };
}

unsafe fn build_cmd_rename(dlg: &mut Dialog, node_id: &str) {
    let hwnd = dlg.hwnd;
    let name = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        47,
    );
    label(hwnd, omnicrt_native::i18n::pick("名称", "Name"), 14, 20);
    MoveWindow(name, d(72), d(16), d(294), d(22), 1);
    let mut cur_name = String::new();
    if let Some(app) = with_app(dlg.owner) {
        if let Some(node) = find_node(&app.store.commands.items, node_id) {
            cur_name = node.name().to_string();
        }
    }
    set_text(name, &cur_name);
    place_button(hwnd, D_OK, omnicrt_native::i18n::pick("确定", "OK"), 72, 62, 92);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 174, 62, 92);
    apply_font(dlg.owner, hwnd);
    SetFocus(name);
    SendMessageW(name, EM_SETSEL, 0, -1);

    dlg.kind = Kind::CmdRename {
        node_id: node_id.to_string(),
        name,
    };
}

fn refresh_creds(dlg: &Dialog) {
    let Kind::Creds {
        input,
        l1_user,
        l1_pass,
        l2_user,
        l2_pass,
        p26_user,
        p26_pass,
        status,
    } = dlg.kind
    else {
        return;
    };
    let raw = get_text(input);
    let parsed = extract_telnet_creds(&raw);
    if !raw.trim().is_empty() {
        // Runs on every keystroke; log only when the outcome changes.
        use std::sync::atomic::{AtomicU8, Ordering};
        static LAST: AtomicU8 = AtomicU8::new(0);
        let now = if parsed.is_empty() { 1 } else { 2 };
        if LAST.swap(now, Ordering::Relaxed) != now {
            omnicrt_native::applog::tools(if now == 1 { "creds extraction empty" } else { "creds extraction ok" });
        }
    }
    set_text(l1_user, &parsed.l1_user);
    set_text(l1_pass, &parsed.l1_pass);
    set_text(l2_user, &parsed.l2_user);
    set_text(l2_pass, &parsed.l2_pass);
    set_text(p26_user, &parsed.p26_user);
    set_text(p26_pass, &parsed.p26_pass);
    if parsed.is_empty() {
        if raw.trim().is_empty() {
            set_text(status, omnicrt_native::i18n::pick(omnicrt_native::i18n::pick(omnicrt_native::i18n::pick("粘贴 Fault diagnosis 输出后自动提取，可边看边操作终端", "Paste Fault diagnosis output to auto-extract credentials"), "Paste Fault diagnosis output to extract credentials automatically"), "Paste Fault diagnosis output to extract credentials automatically"));
        } else {
            set_text(status, omnicrt_native::i18n::pick("未识别到 Level1/Level2 或 26 port 账号密码", "No Level1/Level2 or port 26 credentials found"));
        }
    } else {
        set_text(
            status,
            &if omnicrt_native::i18n::is_zh() {
                format!("已提取：23 端口 {} 项，26 端口 {} 项（点任意一项即可单独复制）", parsed.port23.len(), parsed.port26.len())
            } else {
                format!("Extracted: port 23 ({}), port 26 ({}) — click any Copy button", parsed.port23.len(), parsed.port26.len())
            },
        );
    }
}


unsafe fn cred_row(parent: HWND, title: &str, y: i32, copy_id: i32) -> HWND {
    wide_label(parent, title, 12, y + 4, 88);
    let box_h = child(
        parent,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32 | ES_READONLY as u32,
        0,
    );
    MoveWindow(box_h, d(104), d(y), d(318), d(24), 1);
    place_button(parent, copy_id, omnicrt_native::i18n::pick("复制", "Copy"), 430, y - 1, 66);
    box_h
}

unsafe fn build_creds(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;
    wide_label(hwnd, omnicrt_native::i18n::pick("粘贴诊断输出（实时提取，不锁主窗口）", "Paste diagnostic output"), 12, 14, 300);
    place_button(hwnd, D_CREDS_PASTE, omnicrt_native::i18n::pick("从剪贴板粘贴", "Paste Clipboard"), 318, 10, 106);
    place_button(hwnd, D_CREDS_CLEAR, omnicrt_native::i18n::pick("清空", "Clear"), 430, 10, 66);
    let input = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32,
        D_CREDS_INPUT,
    );
    MoveWindow(input, d(12), d(40), d(484), d(108), 1);

    wide_label(hwnd, omnicrt_native::i18n::pick("23 端口（Level1 / Level2）", "Port 23 (Level1 / Level2)"), 12, 160, 240);
    place_button(hwnd, D_CREDS_COPY23, omnicrt_native::i18n::pick("复制 23 全部", "Copy Port 23"), 386, 156, 110);
    let l1_user = cred_row(hwnd, omnicrt_native::i18n::pick("L1 账号", "L1 User"), 188, D_CREDS_COPY_L1U);
    let l1_pass = cred_row(hwnd, omnicrt_native::i18n::pick("L1 密码", "L1 Pass"), 218, D_CREDS_COPY_L1P);
    let l2_user = cred_row(hwnd, omnicrt_native::i18n::pick("L2 账号", "L2 User"), 248, D_CREDS_COPY_L2U);
    let l2_pass = cred_row(hwnd, omnicrt_native::i18n::pick("L2 密码", "L2 Pass"), 278, D_CREDS_COPY_L2P);

    wide_label(hwnd, omnicrt_native::i18n::pick("26 端口（26 port）", "Port 26"), 12, 316, 240);
    place_button(hwnd, D_CREDS_COPY26, omnicrt_native::i18n::pick("复制 26 全部", "Copy Port 26"), 386, 312, 110);
    let p26_user = cred_row(hwnd, omnicrt_native::i18n::pick("26 账号", "26 User"), 344, D_CREDS_COPY_26U);
    let p26_pass = cred_row(hwnd, omnicrt_native::i18n::pick("26 密码", "26 Pass"), 374, D_CREDS_COPY_26P);

    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("粘贴 Fault diagnosis 输出后自动提取，可边看边操作终端", "Paste Fault diagnosis output to auto-extract credentials"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(status, d(12), d(414), d(404), d(22), 1);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("关闭", "Close"), 430, 410, 66);

    apply_font(dlg.owner, hwnd);
    dlg.kind = Kind::Creds {
        input,
        l1_user,
        l1_pass,
        l2_user,
        l2_pass,
        p26_user,
        p26_pass,
        status,
    };

    if let Some(clip) = clipboard_get() {
        if !extract_telnet_creds(&clip).is_empty() {
            set_text(input, &clip);
            refresh_creds(dlg);
        }
    }
    SetFocus(input);
}
unsafe fn set_cue_banner(edit_hwnd: HWND, hint: &str) {
    const EM_SETCUEBANNER: u32 = 0x1501;
    let w = wide_z(hint);
    SendMessageW(edit_hwnd, EM_SETCUEBANNER, 1, w.as_ptr() as isize);
}

unsafe fn build_notes(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;

    let filter_combo = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        D_NOTES_FILTER,
    );

    let tag_filter_combo = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        D_NOTES_TAG_FILTER,
    );

    let lbl_search = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("搜索", "Find"), WS_CHILD | WS_VISIBLE, 0);
    let search = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_NOTES_SEARCH,
    );
    set_cue_banner(search, omnicrt_native::i18n::pick("搜索标题/标签/命令...", "Filter title / tags / text..."));

    let list = child(
        hwnd,
        inst(),
        w!("LISTBOX"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | LBS_NOTIFY as u32
            | LBS_NOINTEGRALHEIGHT as u32,
        D_NOTES_LIST,
    );

    place_button(hwnd, D_NOTES_NEW, omnicrt_native::i18n::pick("+ 新建笔记", "+ New Note"), 12, 410, 126);
    place_button(hwnd, D_NOTES_DEL, omnicrt_native::i18n::pick("删除", "Delete"), 146, 410, 90);
    let btn_new = GetDlgItem(hwnd, D_NOTES_NEW);
    let btn_del = GetDlgItem(hwnd, D_NOTES_DEL);

    let lbl_cat = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("分类", "Cat"), WS_CHILD | WS_VISIBLE, 0);
    let cat_combo = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWN as u32,
        D_NOTES_CAT,
    );
    place_button(hwnd, D_NOTES_ADD_CAT, "+", 380, 11, 28);
    let btn_add_cat = GetDlgItem(hwnd, D_NOTES_ADD_CAT);

    let lbl_title = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("标题", "Title"), WS_CHILD | WS_VISIBLE, 0);
    let title = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_NOTES_TITLE,
    );
    set_cue_banner(title, omnicrt_native::i18n::pick("如：抓取log / 查光功率", "e.g., Capture log / Check optical power"));

    let lbl_tags = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("标签", "Tags"), WS_CHILD | WS_VISIBLE, 0);
    let tags_edit = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_NOTES_TAGS,
    );
    set_cue_banner(tags_edit, omnicrt_native::i18n::pick("如：博通, 海思, AN5516（逗号分隔）", "e.g., Broadcom, HiSilicon, AN5516 (comma-separated)"));

    let content = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32,
        D_NOTES_CONTENT,
    );
    SendMessageW(content, EM_SETLIMITTEXT, 0, 0);
    let prev_proc = SetWindowLongPtrW(
        content,
        GWLP_WNDPROC,
        notes_content_proc as *const () as usize as isize,
    );
    let _ = NOTES_CONTENT_ORIG_PROC.compare_exchange(
        0,
        prev_proc,
        Ordering::SeqCst,
        Ordering::SeqCst,
    );

    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("右侧写好标题和命令后点「保存」；点「靠右」停靠到主窗口右侧", "Fill in a note, then Save"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    place_button(hwnd, D_NOTES_IMPORT, omnicrt_native::i18n::pick("导入", "Import"), 12, 410, 52);
    place_button(hwnd, D_NOTES_EXPORT, omnicrt_native::i18n::pick("导出", "Export"), 68, 410, 52);
    place_button(hwnd, D_NOTES_FONT_DEC, "A-", 124, 410, 30);
    place_button(hwnd, D_NOTES_FONT_INC, "A+", 158, 410, 30);
    place_button(hwnd, D_NOTES_DOCK, omnicrt_native::i18n::pick("靠右", "Dock"), 482, 410, 62);
    place_button(hwnd, D_NOTES_COPY, omnicrt_native::i18n::pick("复制", "Copy"), 550, 410, 68);
    place_button(hwnd, D_NOTES_SAVE, omnicrt_native::i18n::pick("保存", "Save"), 624, 410, 72);
    let btn_import = GetDlgItem(hwnd, D_NOTES_IMPORT);
    let btn_export = GetDlgItem(hwnd, D_NOTES_EXPORT);
    let btn_font_dec = GetDlgItem(hwnd, D_NOTES_FONT_DEC);
    let btn_font_inc = GetDlgItem(hwnd, D_NOTES_FONT_INC);
    let btn_dock = GetDlgItem(hwnd, D_NOTES_DOCK);
    let btn_copy = GetDlgItem(hwnd, D_NOTES_COPY);
    let btn_save = GetDlgItem(hwnd, D_NOTES_SAVE);

    apply_font(dlg.owner, hwnd);
    let content_font_size = load_notes_font_size(dlg.owner);
    let content_font = make_notes_content_font(hwnd, content_font_size);
    if !content_font.is_null() {
        SendMessageW(content, WM_SETFONT, content_font as usize, 1);
    }
    dlg.kind = Kind::Notes {
        filter_combo,
        tag_filter_combo,
        lbl_search,
        search,
        list,
        btn_new,
        btn_del,
        lbl_cat,
        cat_combo,
        btn_add_cat,
        lbl_title,
        title,
        lbl_tags,
        tags_edit,
        content,
        status,
        btn_dock,
        btn_import,
        btn_export,
        btn_font_dec,
        btn_font_inc,
        btn_copy,
        btn_save,
        content_font,
        content_font_size,
        docked: false,
        filtered_ids: Vec::new(),
        selected_id: None,
    };

    layout_notes(dlg);
    populate_note_categories(dlg, Some(notes_all_cat()));
    populate_note_tags(dlg, Some(notes_all_tag()));
    refresh_notes_list(dlg, true);
}

unsafe fn layout_notes(dlg: &Dialog) {
    let Kind::Notes {
        filter_combo,
        tag_filter_combo,
        lbl_search,
        search,
        list,
        btn_new,
        btn_del,
        lbl_cat,
        cat_combo,
        btn_add_cat,
        lbl_title,
        title,
        lbl_tags,
        tags_edit,
        content,
        status,
        btn_dock,
        btn_import,
        btn_export,
        btn_font_dec,
        btn_font_inc,
        btn_copy,
        btn_save,
        docked,
        ..
    } = &dlg.kind
    else {
        return;
    };

    let mut rc: RECT = zeroed();
    GetClientRect(dlg.hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(d(220));
    let ch = (rc.bottom - rc.top).max(d(260));
    let pad = d(10);
    let gap = d(6);
    let btn_h = d(28);
    let row_h = d(24);

    if *docked || cw < d(520) {
        let top_pad = if *docked { d(4) } else { pad };
        let inner_w = (cw - pad * 2).max(d(120));
        let filter_w = ((inner_w - gap) * 45 / 100).max(d(76));
        let tag_filter_w = (inner_w - filter_w - gap).max(d(76));
        MoveWindow(*filter_combo, pad, top_pad, filter_w, d(220), 1);
        MoveWindow(*tag_filter_combo, pad + filter_w + gap, top_pad, tag_filter_w, d(220), 1);

        let search_y = top_pad + row_h + gap;
        let slbl_w = fit_w(*lbl_search, d(6), d(32));
        let search_w = (inner_w - slbl_w - gap).max(d(60));
        MoveWindow(*lbl_search, pad, search_y + d(4), slbl_w, d(20), 1);
        MoveWindow(*search, pad + slbl_w + gap, search_y, search_w, row_h, 1);

        let list_y = search_y + row_h + gap;
        let list_h = ((ch * 23) / 100).clamp(d(70), d(170));
        MoveWindow(*list, pad, list_y, inner_w, list_h, 1);

        let row3_y = list_y + list_h + gap;
        let fbtn_w = d(30);
        let fgap = d(4);
        let del_w = fit_w(*btn_del, d(14), d(48));
        let new_w = (inner_w - del_w - fbtn_w * 2 - gap - fgap * 2).max(d(40));
        MoveWindow(*btn_new, pad, row3_y, new_w, btn_h, 1);
        MoveWindow(*btn_del, pad + new_w + gap, row3_y, del_w, btn_h, 1);
        MoveWindow(*btn_font_dec, pad + inner_w - fbtn_w * 2 - fgap, row3_y, fbtn_w, btn_h, 1);
        MoveWindow(*btn_font_inc, pad + inner_w - fbtn_w, row3_y, fbtn_w, btn_h, 1);

        let row4_y = row3_y + btn_h + d(8);
        let lbl_w = fit_w(*lbl_cat, d(6), d(32)).max(fit_w(*lbl_title, d(6), d(32))).max(fit_w(*lbl_tags, d(6), d(32)));
        let plus_w = d(28);
        let cat_w = (inner_w - lbl_w - plus_w - gap * 2).max(d(60));
        MoveWindow(*lbl_cat, pad, row4_y + d(4), lbl_w, d(20), 1);
        MoveWindow(*cat_combo, pad + lbl_w + gap, row4_y, cat_w, d(220), 1);
        MoveWindow(*btn_add_cat, pad + inner_w - plus_w, row4_y - d(1), plus_w, d(26), 1);

        let row5_y = row4_y + row_h + gap;
        let title_w = (inner_w - lbl_w - gap).max(d(60));
        MoveWindow(*lbl_title, pad, row5_y + d(4), lbl_w, d(20), 1);
        MoveWindow(*title, pad + lbl_w + gap, row5_y, title_w, row_h, 1);

        let row6_y = row5_y + row_h + gap;
        MoveWindow(*lbl_tags, pad, row6_y + d(4), lbl_w, d(20), 1);
        MoveWindow(*tags_edit, pad + lbl_w + gap, row6_y, title_w, row_h, 1);

        let bottom_y = ch - pad - btn_h;
        let st_h = d(18);
        let st_y = bottom_y - st_h - d(4);
        let content_y = row6_y + row_h + gap;
        let content_h = (st_y - d(4) - content_y).max(d(50));
        MoveWindow(*content, pad, content_y, inner_w, content_h, 1);
        MoveWindow(*status, pad, st_y, inner_w, st_h, 1);

        let bgap = d(4);
        let imp_w = d(44);
        let exp_w = d(44);
        let dock_w = d(48);
        let save_w = d(52);
        let copy_w = (inner_w - imp_w - exp_w - dock_w - save_w - bgap * 4).clamp(d(44), d(64));
        MoveWindow(*btn_import, pad, bottom_y, imp_w, btn_h, 1);
        MoveWindow(*btn_export, pad + imp_w + bgap, bottom_y, exp_w, btn_h, 1);
        MoveWindow(*btn_dock, pad + inner_w - save_w - copy_w - dock_w - bgap * 2, bottom_y, dock_w, btn_h, 1);
        MoveWindow(*btn_copy, pad + inner_w - save_w - copy_w - bgap, bottom_y, copy_w, btn_h, 1);
        MoveWindow(*btn_save, pad + inner_w - save_w, bottom_y, save_w, btn_h, 1);
    } else {
        let btn_pad = d(16);
        let need_left = fit_w(*btn_new, btn_pad, d(58))
            + fit_w(*btn_del, btn_pad, d(48))
            + fit_w(*btn_import, btn_pad, d(48))
            + fit_w(*btn_export, btn_pad, d(48))
            + d(4) * 3;
        let left_w = d(256).max(need_left).min((cw - pad * 3) / 2).max(d(220));
        let right_x = pad + left_w + d(12);
        let right_w = (cw - right_x - pad).max(d(240));
        let bottom_y = ch - pad - btn_h;
        let row2_y = pad + row_h + gap;
        let body_y = row2_y + row_h + d(8);
        let body_h = (bottom_y - d(8) - body_y).max(d(80));

        let filter_w = ((left_w - gap) * 46 / 100).max(d(84));
        let tag_filter_w = (left_w - filter_w - gap).max(d(84));
        MoveWindow(*filter_combo, pad, pad, filter_w, d(220), 1);
        MoveWindow(*tag_filter_combo, pad + filter_w + gap, pad, tag_filter_w, d(220), 1);
        let slbl_w = fit_w(*lbl_search, d(6), d(32));
        let search_w = (left_w - slbl_w - d(4)).max(d(60));
        MoveWindow(*lbl_search, pad, row2_y + d(4), slbl_w, d(20), 1);
        MoveWindow(*search, pad + slbl_w + d(4), row2_y, search_w, row_h, 1);
        MoveWindow(*list, pad, body_y, left_w, body_h, 1);

        let bgap = d(4);
        let exp_w = fit_w(*btn_export, d(16), d(48));
        let imp_w = fit_w(*btn_import, d(16), d(48));
        let del_w = fit_w(*btn_del, d(16), d(48));
        let new_w = (left_w - del_w - imp_w - exp_w - bgap * 3).max(fit_w(*btn_new, d(16), d(58)));
        MoveWindow(*btn_new, pad, bottom_y, new_w, btn_h, 1);
        MoveWindow(*btn_del, pad + new_w + bgap, bottom_y, del_w, btn_h, 1);
        MoveWindow(*btn_import, pad + new_w + bgap + del_w + bgap, bottom_y, imp_w, btn_h, 1);
        MoveWindow(*btn_export, pad + left_w - exp_w, bottom_y, exp_w, btn_h, 1);

        let lbl_w = fit_w(*lbl_cat, d(6), d(32)).max(fit_w(*lbl_title, d(6), d(32))).max(fit_w(*lbl_tags, d(6), d(32)));
        let cat_w = d(92);
        let plus_w = d(28);
        let mut rx = right_x;
        MoveWindow(*lbl_cat, rx, pad + d(4), lbl_w, d(20), 1);
        rx += lbl_w + d(4);
        MoveWindow(*cat_combo, rx, pad, cat_w, d(220), 1);
        rx += cat_w + d(4);
        MoveWindow(*btn_add_cat, rx, pad - d(1), plus_w, d(26), 1);
        rx += plus_w + d(10);
        MoveWindow(*lbl_title, rx, pad + d(4), lbl_w, d(20), 1);
        rx += lbl_w + d(4);
        let title_w = (right_x + right_w - rx).max(d(80));
        MoveWindow(*title, rx, pad, title_w, row_h, 1);

        let tags_w = (right_w - lbl_w - d(4)).max(d(80));
        MoveWindow(*lbl_tags, right_x, row2_y + d(4), lbl_w, d(20), 1);
        MoveWindow(*tags_edit, right_x + lbl_w + d(4), row2_y, tags_w, row_h, 1);

        MoveWindow(*content, right_x, body_y, right_w, body_h, 1);

        let fbtn_w = d(30);
        let fgap = d(4);
        let save_w = d(64);
        let copy_w = d(62);
        let dock_w = d(58);
        let btns_w = fbtn_w * 2 + fgap + dock_w + copy_w + save_w + gap * 3;
        let st_w = (right_w - btns_w - gap).max(d(60));
        MoveWindow(*status, right_x, bottom_y + d(5), st_w, d(20), 1);
        let bx = right_x + right_w;
        MoveWindow(*btn_font_dec, bx - btns_w, bottom_y, fbtn_w, btn_h, 1);
        MoveWindow(*btn_font_inc, bx - btns_w + fbtn_w + fgap, bottom_y, fbtn_w, btn_h, 1);
        MoveWindow(*btn_dock, bx - save_w - copy_w - dock_w - gap * 2, bottom_y, dock_w, btn_h, 1);
        MoveWindow(*btn_copy, bx - save_w - copy_w - gap, bottom_y, copy_w, btn_h, 1);
        MoveWindow(*btn_save, bx - save_w, bottom_y, save_w, btn_h, 1);
    }

    RedrawWindow(
        dlg.hwnd,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
}



unsafe extern "system" fn notes_content_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEWHEEL => {
            let ctrl = (wparam & 0x0008) != 0 || GetKeyState(VK_CONTROL as i32) < 0;
            if ctrl {
                let delta = ((wparam >> 16) as i16) as i32;
                if delta != 0 {
                    let parent = GetParent(hwnd);
                    if !parent.is_null() {
                        SendMessageW(parent, WM_APP_NOTES_ZOOM, if delta > 0 { 1 } else { 2 }, 0);
                    }
                }
                return 0;
            }
        }
        WM_KEYDOWN => {
            if GetKeyState(VK_CONTROL as i32) < 0 {
                let vk = wparam as u16;
                let mode = if vk == VK_OEM_PLUS || vk == VK_ADD {
                    Some(1usize)
                } else if vk == VK_OEM_MINUS || vk == VK_SUBTRACT {
                    Some(2usize)
                } else if vk == b'0' as u16 || vk == VK_NUMPAD0 {
                    Some(0usize)
                } else {
                    None
                };
                if let Some(m) = mode {
                    let parent = GetParent(hwnd);
                    if !parent.is_null() {
                        SendMessageW(parent, WM_APP_NOTES_ZOOM, m, 0);
                    }
                    return 0;
                }
            }
        }
        _ => {}
    }
    let orig = NOTES_CONTENT_ORIG_PROC.load(Ordering::Relaxed);
    if orig != 0 {
        let proc: WNDPROC = Some(std::mem::transmute(orig as usize));
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn load_notes_font_size(owner: HWND) -> i32 {
    with_app(owner)
        .and_then(|app| {
            app.config
                .extra
                .get("notesFontSize")
                .and_then(|v| v.as_i64())
                .map(|v| (v as i32).clamp(NOTES_FONT_MIN, NOTES_FONT_MAX))
        })
        .unwrap_or(NOTES_FONT_DEFAULT)
}

fn save_notes_font_size(owner: HWND, size: i32) {
    if let Some(app) = with_app(owner) {
        app.config
            .extra
            .insert("notesFontSize".into(), serde_json::Value::from(size));
        let _ = app.config.save(&app.config_path);
    }
}

unsafe fn make_notes_content_font(hwnd: HWND, size: i32) -> HFONT {
    let px = dp(DLG_DPI.load(Ordering::Relaxed), size).max(10);
    let mut font = create_font(-px, false, w!("Microsoft YaHei UI"));
    if !font_face_contains(hwnd, font, "yahei") && !font_face_contains(hwnd, font, "雅黑") {
        DeleteObject(font as _);
        font = create_font(-px, false, w!("Microsoft YaHei"));
    }
    if !font_face_contains(hwnd, font, "yahei") && !font_face_contains(hwnd, font, "雅黑") {
        DeleteObject(font as _);
        font = create_font(-px, false, w!("Segoe UI"));
    }
    font
}

fn notes_zoom_font(dlg: &mut Dialog, mode: usize) {
    let owner = dlg.owner;
    let hwnd = dlg.hwnd;
    let Kind::Notes {
        content,
        status,
        content_font,
        content_font_size,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    let next = match mode {
        1 => (*content_font_size + 1).clamp(NOTES_FONT_MIN, NOTES_FONT_MAX),
        2 => (*content_font_size - 1).clamp(NOTES_FONT_MIN, NOTES_FONT_MAX),
        _ => NOTES_FONT_DEFAULT,
    };
    if next == *content_font_size && !content_font.is_null() {
        set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("正文字号：{next}px（已到边界）") } else { format!("Font size: {next}px (limit reached)") });
        return;
    }
    unsafe {
        let new_font = make_notes_content_font(hwnd, next);
        if !new_font.is_null() {
            SendMessageW(*content, WM_SETFONT, new_font as usize, 1);
            if !content_font.is_null() {
                DeleteObject(*content_font as _);
            }
            *content_font = new_font;
            *content_font_size = next;
        }
    }
    save_notes_font_size(owner, next);
    set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("正文字号：{next}px（Ctrl+滚轮缩放，Ctrl+0 复位）") } else { format!("Font size: {next}px (Ctrl+Wheel zoom, Ctrl+0 reset)") });
}

unsafe fn build_ext_tools(hwnd: HWND, dlg: &mut Dialog) {
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(d(540));
    let ch = (rc.bottom - rc.top).max(d(360));
    let pad = d(12);
    let gap = d(8);
    let inner_w = cw - pad * 2;
    let list_h = d(148);

    let tip = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("已配置的外部工具（双击列表项可直接启动，也可从顶部工具按钮一键打开）", "Configured tools (double-click to launch)"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(tip, pad, pad, inner_w, d(18), 1);

    let list = child(
        hwnd,
        inst(),
        w!("LISTBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
        D_TOOLS_LIST,
    );
    MoveWindow(list, pad, pad + d(22), inner_w, list_h, 1);

    let row_btn_y = pad + d(22) + list_h + gap;
    place_button(hwnd, D_TOOLS_NEW, omnicrt_native::i18n::pick("+ 新建工具", "+ New Tool"), 12, 190, 96);
    place_button(hwnd, D_TOOLS_DEL, omnicrt_native::i18n::pick("删除", "Delete"), 116, 190, 62);
    MoveWindow(GetDlgItem(hwnd, D_TOOLS_NEW), pad, row_btn_y, d(96), d(28), 1);
    MoveWindow(GetDlgItem(hwnd, D_TOOLS_DEL), pad + d(104), row_btn_y, d(62), d(28), 1);

    let lbl_w = d(44);
    let row_h = d(24);
    let y1 = row_btn_y + d(36);
    let lbl_name = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("名称", "Name"), WS_CHILD | WS_VISIBLE, 0);
    let name = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_TOOLS_NAME,
    );
    set_cue_banner(name, omnicrt_native::i18n::pick("例如：Telnet 密码获取工具", "e.g., Wireshark / PuttyGen"));
    MoveWindow(lbl_name, pad, y1 + d(4), lbl_w, d(20), 1);
    MoveWindow(name, pad + lbl_w + gap, y1, inner_w - lbl_w - gap, row_h, 1);

    let y2 = y1 + row_h + gap;
    let browse_w = d(72);
    let lbl_path = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("路径", "Path"), WS_CHILD | WS_VISIBLE, 0);
    let path = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_TOOLS_PATH,
    );
    set_cue_banner(path, omnicrt_native::i18n::pick("点右侧「浏览...」选择 .exe / .bat / .lnk 文件", "Click Browse... to select .exe / .bat / .lnk"));
    place_button(hwnd, D_TOOLS_BROWSE, omnicrt_native::i18n::pick("浏览...", "Browse..."), 460, 260, 72);
    MoveWindow(lbl_path, pad, y2 + d(4), lbl_w, d(20), 1);
    MoveWindow(path, pad + lbl_w + gap, y2, inner_w - lbl_w - browse_w - gap * 2, row_h, 1);
    MoveWindow(GetDlgItem(hwnd, D_TOOLS_BROWSE), pad + inner_w - browse_w, y2 - d(1), browse_w, d(26), 1);

    let y3 = y2 + row_h + gap;
    let lbl_args = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("参数", "Args"), WS_CHILD | WS_VISIBLE, 0);
    let args = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_TOOLS_ARGS,
    );
    set_cue_banner(args, omnicrt_native::i18n::pick("可选，启动参数（留空即可）", "Optional launch arguments"));
    MoveWindow(lbl_args, pad, y3 + d(4), lbl_w, d(20), 1);
    MoveWindow(args, pad + lbl_w + gap, y3, inner_w - lbl_w - gap, row_h, 1);

    let bottom_y = ch - pad - d(28);
    let save_w = d(76);
    let launch_w = d(76);
    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("选择路径并保存后，可直接点「启动」或从顶部工具按钮打开", "Choose a path and Save, then Launch here or from Tools"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    place_button(hwnd, D_TOOLS_LAUNCH, omnicrt_native::i18n::pick("启动", "Launch"), 380, 340, 76);
    place_button(hwnd, D_TOOLS_SAVE, omnicrt_native::i18n::pick("保存", "Save"), 464, 340, 76);
    MoveWindow(status, pad, bottom_y + d(5), inner_w - save_w - launch_w - gap * 2, d(20), 1);
    MoveWindow(GetDlgItem(hwnd, D_TOOLS_LAUNCH), pad + inner_w - save_w - launch_w - gap, bottom_y, launch_w, d(28), 1);
    MoveWindow(GetDlgItem(hwnd, D_TOOLS_SAVE), pad + inner_w - save_w, bottom_y, save_w, d(28), 1);

    apply_font(dlg.owner, hwnd);
    if let Some(colors) = dialog_palette(dlg) {
        let theme_w = wide_z(if colors.dark { "DarkMode_Explorer" } else { "Explorer" });
        let _ = SetWindowTheme(list, theme_w.as_ptr(), null());
    }
    dlg.kind = Kind::ExtTools {
        list,
        name,
        path,
        args,
        status,
        selected_id: None,
    };
    refresh_ext_tools_list(dlg, true);
}

fn refresh_ext_tools_list(dlg: &mut Dialog, sync_editor: bool) {
    let Kind::ExtTools {
        list,
        name,
        path,
        args,
        selected_id,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    let tools: Vec<ExternalTool> = with_app(dlg.owner)
        .map(|a| a.store.tools.clone())
        .unwrap_or_default();
    unsafe {
        SendMessageW(*list, LB_RESETCONTENT, 0, 0);
        let mut sel_idx: Option<usize> = None;
        for (i, t) in tools.iter().enumerate() {
            let fname = std::path::Path::new(&t.path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| t.path.clone());
            let row = if t.name.trim().is_empty() {
                fname
            } else {
                format!("{}  —  {}", t.name, fname)
            };
            let w = wide_z(&row);
            SendMessageW(*list, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            if selected_id.as_deref() == Some(t.id.as_str()) {
                sel_idx = Some(i);
            }
        }
        if sel_idx.is_none() && !tools.is_empty() && sync_editor {
            sel_idx = Some(0);
        }
        if let Some(idx) = sel_idx {
            SendMessageW(*list, LB_SETCURSEL, idx, 0);
            if sync_editor {
                let t = &tools[idx];
                *selected_id = Some(t.id.clone());
                set_text(*name, &t.name);
                set_text(*path, &t.path);
                set_text(*args, &t.args);
            }
        } else if sync_editor {
            *selected_id = None;
            set_text(*name, "");
            set_text(*path, "");
            set_text(*args, "");
        }
    }
}

fn load_selected_ext_tool(dlg: &mut Dialog) {
    let Kind::ExtTools {
        list,
        name,
        path,
        args,
        status,
        selected_id,
    } = &mut dlg.kind
    else {
        return;
    };
    let idx = unsafe { SendMessageW(*list, LB_GETCURSEL, 0, 0) };
    if idx < 0 {
        return;
    }
    let tool = with_app(dlg.owner).and_then(|a| a.store.tools.get(idx as usize).cloned());
    if let Some(t) = tool {
        *selected_id = Some(t.id);
        set_text(*name, &t.name);
        set_text(*path, &t.path);
        set_text(*args, &t.args);
        set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("已选中：{}", t.name) } else { format!("Selected: {}", t.name) });
    }
}

fn ext_tools_new(dlg: &mut Dialog) {
    let Kind::ExtTools {
        list,
        name,
        path,
        args,
        status,
        selected_id,
    } = &mut dlg.kind
    else {
        return;
    };
    *selected_id = None;
    unsafe {
        SendMessageW(*list, LB_SETCURSEL, usize::MAX, 0);
        SetFocus(*name);
    }
    set_text(*name, "");
    set_text(*path, "");
    set_text(*args, "");
    set_text(*status, omnicrt_native::i18n::pick("新建模式：点「浏览...」选工具路径后点「保存」", "New tool: click Browse... to choose a path, then Save"));
}

fn ext_tools_browse(dlg: &mut Dialog) {
    let Kind::ExtTools {
        name, path, status, ..
    } = &dlg.kind
    else {
        return;
    };
    let filter: Vec<u16> = omnicrt_native::i18n::pick("可执行文件 (*.exe;*.bat;*.cmd;*.lnk;*.ps1)\0*.exe;*.bat;*.cmd;*.lnk;*.ps1\0所有文件 (*.*)\0*.*\0\0", "Executables (*.exe;*.bat;*.cmd;*.lnk;*.ps1)\0*.exe;*.bat;*.cmd;*.lnk;*.ps1\0All Files (*.*)\0*.*\0\0")
        .encode_utf16()
        .collect();
    let mut buf = vec![0u16; 4096];
    let title_w = wide_z(omnicrt_native::i18n::pick("选择外部工具", "Select External Tool"));
    let mut ofn: OPENFILENAMEW = unsafe { zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = dlg.hwnd;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let chosen = String::from_utf16_lossy(&buf[..end]);
    if chosen.trim().is_empty() {
        return;
    }
    set_text(*path, &chosen);
    if get_text(*name).trim().is_empty() {
        if let Some(stem) = std::path::Path::new(&chosen).file_stem() {
            set_text(*name, &stem.to_string_lossy());
        }
    }
    set_text(*status, omnicrt_native::i18n::pick("已选定路径，点「保存」即可加入 Tools 菜单", "Path selected; click Save to add to Tools menu"));
}

fn ext_tools_save(dlg: &mut Dialog) {
    let (name_s, path_s, args_s, existing_id, status_h) = match &dlg.kind {
        Kind::ExtTools {
            name,
            path,
            args,
            status,
            selected_id,
            ..
        } => (
            get_text(*name).trim().to_string(),
            get_text(*path).trim().to_string(),
            get_text(*args).trim().to_string(),
            selected_id.clone(),
            *status,
        ),
        _ => return,
    };
    if path_s.is_empty() {
        set_text(status_h, omnicrt_native::i18n::pick("请先选择或填写工具路径", "Please select or enter a tool path"));
        return;
    }
    let display_name = if name_s.is_empty() {
        std::path::Path::new(&path_s)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| omnicrt_native::i18n::pick("外部工具", "External Tool").into())
    } else {
        name_s
    };
    let saved_id = existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let res = with_app(dlg.owner).map(|app| {
        if let Some(t) = app.store.tools.iter_mut().find(|x| x.id == saved_id) {
            t.name = display_name.clone();
            t.path = path_s.clone();
            t.args = args_s.clone();
        } else {
            app.store.tools.push(ExternalTool {
                id: saved_id.clone(),
                name: display_name.clone(),
                path: path_s.clone(),
                args: args_s.clone(),
                extra: serde_json::Map::new(),
            });
        }
        app.store.save_tools()
    });
    if let Kind::ExtTools { selected_id, .. } = &mut dlg.kind {
        *selected_id = Some(saved_id);
    }
    refresh_ext_tools_list(dlg, true);
    match res {
        Some(Ok(())) => set_text(status_h, &if omnicrt_native::i18n::is_zh() { format!("已保存：{display_name}") } else { format!("Saved: {display_name}") }),
        Some(Err(e)) => set_text(status_h, &if omnicrt_native::i18n::is_zh() { format!("保存失败：{e}") } else { format!("Save failed: {e}") }),
        None => {}
    }
}

fn ext_tools_delete(dlg: &mut Dialog) {
    let (target_id, status_h) = match &dlg.kind {
        Kind::ExtTools {
            selected_id, status, ..
        } => (selected_id.clone(), *status),
        _ => return,
    };
    let Some(id) = target_id else {
        set_text(status_h, omnicrt_native::i18n::pick("请先在列表中选中一个工具", "Select a tool from the list first"));
        return;
    };
    if let Some(app) = with_app(dlg.owner) {
        app.store.tools.retain(|t| t.id != id);
        let _ = app.store.save_tools();
    }
    if let Kind::ExtTools { selected_id, .. } = &mut dlg.kind {
        *selected_id = None;
    }
    refresh_ext_tools_list(dlg, true);
    set_text(status_h, omnicrt_native::i18n::pick("已删除", "Deleted"));
}

fn launch_current_ext_tool(dlg: &mut Dialog) {
    let (name_s, path_s, args_s, status_h) = match &dlg.kind {
        Kind::ExtTools {
            name,
            path,
            args,
            status,
            ..
        } => (
            get_text(*name).trim().to_string(),
            get_text(*path).trim().to_string(),
            get_text(*args).trim().to_string(),
            *status,
        ),
        _ => return,
    };
    let tool = ExternalTool {
        id: String::new(),
        name: if name_s.is_empty() {
            path_s.clone()
        } else {
            name_s
        },
        path: path_s,
        args: args_s,
        extra: serde_json::Map::new(),
    };
    match launch_external_tool(dlg.hwnd, &tool) {
        Ok(()) => set_text(status_h, &if omnicrt_native::i18n::is_zh() { format!("已启动：{}", tool.name) } else { format!("Launched: {}", tool.name) }),
        Err(e) => set_text(status_h, &e),
    }
}

fn notes_all_cat() -> &'static str { omnicrt_native::i18n::pick("全部", "All") }
fn notes_all_tag() -> &'static str { omnicrt_native::i18n::pick("全部标签", "All Tags") }
fn is_all_cat(s: &str) -> bool { s.is_empty() || s == "全部" || s == "All" }
fn is_all_tag(s: &str) -> bool { s.is_empty() || s == "全部标签" || s == "All Tags" }

fn populate_note_categories(dlg: &Dialog, keep_filter: Option<&str>) {
    let Kind::Notes {
        filter_combo,
        cat_combo,
        ..
    } = &dlg.kind
    else {
        return;
    };
    let cats = with_app(dlg.owner)
        .map(|a| a.note_categories())
        .unwrap_or_else(|| {
            vec![
                "OLT".into(),
                "ONT".into(),
                "Switch".into(),
                "Other".into(),
            ]
        });
    let current_filter = keep_filter
        .map(str::to_string)
        .unwrap_or_else(|| combo_text(*filter_combo));
    let current_cat = get_text(*cat_combo);

    unsafe {
        SendMessageW(*filter_combo, CB_RESETCONTENT, 0, 0);
        let all_w = wide_z(notes_all_cat());
        SendMessageW(*filter_combo, CB_ADDSTRING, 0, all_w.as_ptr() as isize);
        let mut filter_idx: usize = 0;
        for (i, c) in cats.iter().enumerate() {
            let cw = wide_z(c);
            SendMessageW(*filter_combo, CB_ADDSTRING, 0, cw.as_ptr() as isize);
            if c.eq_ignore_ascii_case(&current_filter) {
                filter_idx = i + 1;
            }
        }
        SendMessageW(*filter_combo, CB_SETCURSEL, filter_idx, 0);

        SendMessageW(*cat_combo, CB_RESETCONTENT, 0, 0);
        for c in &cats {
            let cw = wide_z(c);
            SendMessageW(*cat_combo, CB_ADDSTRING, 0, cw.as_ptr() as isize);
        }
        if !current_cat.trim().is_empty() {
            set_text(*cat_combo, &current_cat);
        } else {
            SendMessageW(*cat_combo, CB_SETCURSEL, 0, 0);
        }
    }
}

fn populate_note_tags(dlg: &Dialog, keep_filter: Option<&str>) {
    let Kind::Notes {
        tag_filter_combo, ..
    } = &dlg.kind
    else {
        return;
    };
    let tags = with_app(dlg.owner)
        .map(|a| a.store.note_tags())
        .unwrap_or_default();
    let current = keep_filter
        .map(str::to_string)
        .unwrap_or_else(|| combo_text(*tag_filter_combo));
    unsafe {
        SendMessageW(*tag_filter_combo, CB_RESETCONTENT, 0, 0);
        let all_w = wide_z(notes_all_tag());
        SendMessageW(*tag_filter_combo, CB_ADDSTRING, 0, all_w.as_ptr() as isize);
        let mut sel_idx: usize = 0;
        for (i, t) in tags.iter().enumerate() {
            let tw = wide_z(t);
            SendMessageW(*tag_filter_combo, CB_ADDSTRING, 0, tw.as_ptr() as isize);
            if t.eq_ignore_ascii_case(&current) {
                sel_idx = i + 1;
            }
        }
        SendMessageW(*tag_filter_combo, CB_SETCURSEL, sel_idx, 0);
    }
}

fn refresh_notes_list(dlg: &mut Dialog, sync_editor: bool) {
    let Kind::Notes {
        filter_combo,
        tag_filter_combo,
        search,
        list,
        cat_combo,
        title,
        tags_edit,
        content,
        status,
        filtered_ids,
        selected_id,
        ..
    } = &mut dlg.kind
    else {
        return;
    };

    let filter = combo_text(*filter_combo);
    let tag_filter = combo_text(*tag_filter_combo);
    let query = get_text(*search).trim().to_lowercase();
    let prev_id = selected_id.clone();

    let items: Vec<(String, String)> = with_app(dlg.owner)
        .map(|app| {
            app.store
                .notes
                .iter()
                .filter(|n| {
                    let cat_ok = filter.is_empty()
                        || is_all_cat(&filter)
                        || n.category.eq_ignore_ascii_case(&filter);
                    if !cat_ok {
                        return false;
                    }
                    let tag_ok = tag_filter.is_empty()
                        || is_all_tag(&tag_filter)
                        || n.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag_filter));
                    if !tag_ok {
                        return false;
                    }
                    if query.is_empty() {
                        return true;
                    }
                    n.title.to_lowercase().contains(&query)
                        || n.category.to_lowercase().contains(&query)
                        || n.tags.iter().any(|t| t.to_lowercase().contains(&query))
                        || n.content.to_lowercase().contains(&query)
                })
                .map(|n| {
                    let t = if n.title.trim().is_empty() {
                        omnicrt_native::i18n::pick("(无标题)", "(Untitled)")
                    } else {
                        n.title.trim()
                    };
                    let label = if n.tags.is_empty() {
                        format!("[{}] {}", n.category, t)
                    } else {
                        let tag_str = n
                            .tags
                            .iter()
                            .map(|x| format!("#{x}"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        format!("[{}] {}  {}", n.category, t, tag_str)
                    };
                    (n.id.clone(), label)
                })
                .collect()
        })
        .unwrap_or_default();

    filtered_ids.clear();
    unsafe {
        SendMessageW(*list, LB_RESETCONTENT, 0, 0);
        for (id, label) in &items {
            filtered_ids.push(id.clone());
            let lw = wide_z(label);
            SendMessageW(*list, LB_ADDSTRING, 0, lw.as_ptr() as isize);
        }
    }

    if filtered_ids.is_empty() {
        *selected_id = None;
        if sync_editor {
            let def_cat = if !is_all_cat(&filter) {
                filter.as_str()
            } else {
                "OLT"
            };
            set_text(*cat_combo, def_cat);
            set_text(*title, "");
            set_text(*tags_edit, "");
            set_text(*content, "");
            let total = with_app(dlg.owner).map(|a| a.store.notes.len()).unwrap_or(0);
            if total == 0 {
                set_text(*status, omnicrt_native::i18n::pick("还没有笔记，填好分类、标题和命令后点「保存」", "No notes yet"));
            } else {
                set_text(*status, omnicrt_native::i18n::pick("当前筛选条件下没有匹配笔记", "No notes match the current filter"));
            }
        }
        return;
    }

    let sel_idx = prev_id
        .as_deref()
        .and_then(|pid| filtered_ids.iter().position(|id| id == pid))
        .unwrap_or(0);
    unsafe {
        SendMessageW(*list, LB_SETCURSEL, sel_idx, 0);
    }
    if sync_editor {
        load_selected_note(dlg);
    }
}

fn load_selected_note(dlg: &mut Dialog) {
    let Kind::Notes {
        list,
        cat_combo,
        title,
        tags_edit,
        content,
        status,
        filtered_ids,
        selected_id,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    let idx = unsafe { SendMessageW(*list, LB_GETCURSEL, 0, 0) };
    if idx < 0 || (idx as usize) >= filtered_ids.len() {
        return;
    }
    let id = filtered_ids[idx as usize].clone();
    *selected_id = Some(id.clone());
    if let Some(note) = with_app(dlg.owner)
        .and_then(|a| a.store.notes.iter().find(|n| n.id == id).cloned())
    {
        set_text(*cat_combo, &note.category);
        set_text(*title, &note.title);
        set_text(*tags_edit, &omnicrt_native::data::format_tags(&note.tags));
        let display_content = note.content.replace("\r\n", "\n").replace('\n', "\r\n");
        set_text(*content, &display_content);
        set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("已加载：[{}] {}", note.category, note.title) } else { format!("Loaded: [{}] {}", note.category, note.title) });
    }
}

fn notes_start_new(dlg: &mut Dialog) {
    let Kind::Notes {
        filter_combo,
        tag_filter_combo,
        list,
        cat_combo,
        title,
        tags_edit,
        content,
        status,
        selected_id,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    *selected_id = None;
    unsafe {
        SendMessageW(*list, LB_SETCURSEL, usize::MAX, 0);
    }
    let filter = combo_text(*filter_combo);
    let def_cat = if !is_all_cat(&filter) {
        filter
    } else {
        "OLT".to_string()
    };
    let tag_filter = combo_text(*tag_filter_combo);
    let def_tag = if !is_all_tag(&tag_filter) {
        tag_filter
    } else {
        String::new()
    };
    set_text(*cat_combo, &def_cat);
    set_text(*title, "");
    set_text(*tags_edit, &def_tag);
    set_text(*content, "");
    set_text(*status, omnicrt_native::i18n::pick("新建笔记：填好分类、标题、标签和命令后点「保存」", "New note"));
    unsafe {
        SetFocus(*title);
    }
}

fn notes_save_current(dlg: &mut Dialog) {
    let (cat_raw, title_raw, tags_raw, content_raw, editing_id, status_hwnd, filter_hwnd, tag_filter_hwnd) = {
        let Kind::Notes {
            filter_combo,
            tag_filter_combo,
            cat_combo,
            title,
            tags_edit,
            content,
            status,
            selected_id,
            ..
        } = &dlg.kind
        else {
            return;
        };
        (
            get_text(*cat_combo),
            get_text(*title),
            get_text(*tags_edit),
            get_text(*content),
            selected_id.clone(),
            *status,
            *filter_combo,
            *tag_filter_combo,
        )
    };
    let tags = omnicrt_native::data::parse_tags(&tags_raw);

    let cat = {
        let c = cat_raw.trim();
        if c.is_empty() {
            "Other".to_string()
        } else {
            c.to_string()
        }
    };
    let title_s = title_raw.trim().to_string();
    let content_s = content_raw.replace("\r\n", "\n");

    if title_s.is_empty() && content_s.trim().is_empty() {
        set_text(status_hwnd, omnicrt_native::i18n::pick("标题和命令内容不能同时为空", "Title and content cannot both be empty"));
        return;
    }
    let final_title = if title_s.is_empty() {
        content_s
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().chars().take(24).collect::<String>())
            .unwrap_or_else(|| omnicrt_native::i18n::pick("未命名命令", "Untitled").to_string())
    } else {
        title_s
    };

    let mut saved_id = None;
    let save_res = with_app(dlg.owner).map(|app| {
        if let Some(ref eid) = editing_id {
            if let Some(existing) = app.store.notes.iter_mut().find(|n| &n.id == eid) {
                existing.category = cat.clone();
                existing.title = final_title.clone();
                existing.tags = tags.clone();
                existing.content = content_s.clone();
                saved_id = Some(eid.clone());
            }
        }
        if saved_id.is_none() {
            let mut entry = NoteEntry::new(cat.clone(), final_title.clone(), content_s.clone());
            entry.tags = tags.clone();
            saved_id = Some(entry.id.clone());
            app.store.notes.insert(0, entry);
        }
        app.add_note_category(&cat);
        app.store.save_notes()
    });

    match save_res {
        Some(Ok(())) => {
            if let Kind::Notes { selected_id, .. } = &mut dlg.kind {
                *selected_id = saved_id;
            }
            let cur_filter = combo_text(filter_hwnd);
            let next_filter = if !is_all_cat(&cur_filter) && !cur_filter.eq_ignore_ascii_case(&cat) {
                notes_all_cat()
            } else if is_all_cat(&cur_filter) {
                notes_all_cat()
            } else {
                cur_filter.as_str()
            };
            let cur_tag_filter = combo_text(tag_filter_hwnd);
            let next_tag_filter = if !is_all_tag(&cur_tag_filter)
                && !tags.iter().any(|t| t.eq_ignore_ascii_case(&cur_tag_filter))
            {
                notes_all_tag()
            } else if is_all_tag(&cur_tag_filter) {
                notes_all_tag()
            } else {
                cur_tag_filter.as_str()
            };
            populate_note_categories(dlg, Some(next_filter));
            populate_note_tags(dlg, Some(next_tag_filter));
            refresh_notes_list(dlg, true);
            set_text(status_hwnd, &if omnicrt_native::i18n::is_zh() { format!("已保存：[{}] {}", cat, final_title) } else { format!("Saved: [{}] {}", cat, final_title) });
        }
        Some(Err(e)) => {
            set_text(status_hwnd, &if omnicrt_native::i18n::is_zh() { format!("保存失败：{}", e) } else { format!("Save failed: {}", e) });
        }
        None => {}
    }
}

fn notes_delete_current(dlg: &mut Dialog) {
    let (target_id, status_hwnd) = {
        let Kind::Notes {
            selected_id,
            status,
            ..
        } = &dlg.kind
        else {
            return;
        };
        (selected_id.clone(), *status)
    };
    let Some(id) = target_id else {
        set_text(status_hwnd, omnicrt_native::i18n::pick("请先在左侧选中要删除的笔记", "Select a note to delete first"));
        return;
    };
    let res = with_app(dlg.owner).map(|app| {
        app.store.notes.retain(|n| n.id != id);
        app.store.save_notes()
    });
    match res {
        Some(Ok(())) => {
            if let Kind::Notes { selected_id, .. } = &mut dlg.kind {
                *selected_id = None;
            }
            populate_note_categories(dlg, None);
            populate_note_tags(dlg, None);
            refresh_notes_list(dlg, true);
            set_text(status_hwnd, omnicrt_native::i18n::pick("已删除该条笔记", "Note deleted"));
        }
        Some(Err(e)) => {
            set_text(status_hwnd, &if omnicrt_native::i18n::is_zh() { format!("删除失败：{}", e) } else { format!("Delete failed: {}", e) });
        }
        None => {}
    }
}

fn notes_copy_current(dlg: &Dialog) {
    let Kind::Notes {
        content, status, ..
    } = &dlg.kind
    else {
        return;
    };
    let full = get_text(*content);
    if full.is_empty() {
        set_text(*status, omnicrt_native::i18n::pick("当前命令内容为空", "Note content is empty"));
        return;
    }
    let mut start: u32 = 0;
    let mut end: u32 = 0;
    unsafe {
        SendMessageW(
            *content,
            EM_GETSEL,
            (&mut start as *mut u32) as usize,
            (&mut end as *mut u32) as isize,
        );
    }
    if end > start {
        let utf16: Vec<u16> = full.encode_utf16().collect();
        let s = (start as usize).min(utf16.len());
        let e = (end as usize).min(utf16.len());
        if e > s {
            let sel = String::from_utf16_lossy(&utf16[s..e]);
            clipboard_set(dlg.hwnd, &sel);
            set_text(*status, omnicrt_native::i18n::pick("已复制选中命令", "Copied selection"));
            return;
        }
    }
    clipboard_set(dlg.hwnd, &full);
    set_text(*status, omnicrt_native::i18n::pick("已复制全部命令", "Copied full note"));
}
fn pick_json_file(owner: HWND, save: bool, default_name: &str) -> Option<std::path::PathBuf> {
    let mut filter: Vec<u16> = Vec::new();
    for part in [omnicrt_native::i18n::pick("JSON 文件 (*.json)", "JSON Files (*.json)"), "*.json", omnicrt_native::i18n::pick("所有文件 (*.*)", "All Files (*.*)"), "*.*"] {
        filter.extend(part.encode_utf16());
        filter.push(0);
    }
    filter.push(0);

    let mut buf: Vec<u16> = vec![0u16; 1024];
    for (i, ch) in default_name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = ch;
    }
    let def_ext = wide_z("json");
    let title = wide_z(if save {
        omnicrt_native::i18n::pick("导出全部笔记", "Export Notes")
    } else {
        omnicrt_native::i18n::pick("导入笔记", "Import Notes")
    });
    let mut ofn: OPENFILENAMEW = unsafe { zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = if save {
        OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR
    } else {
        OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };

    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]);
    if s.trim().is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(s))
    }
}

fn notes_export_json(dlg: &mut Dialog) {
    let status = match dlg.kind {
        Kind::Notes { status, .. } => status,
        _ => return,
    };
    let Some(path) = pick_json_file(dlg.owner, true, "omnicrt-notes.json") else {
        return;
    };
    let Some(app) = with_app(dlg.owner) else {
        return;
    };
    let extra_cats: Vec<String> = app
        .config
        .extra
        .get("noteCategories")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let count = app.store.notes.len();
    match app.store.export_notes_json(&extra_cats) {
        Ok(json) => match std::fs::write(&path, json) {
            Ok(()) => set_text(status, &if omnicrt_native::i18n::is_zh() { format!("已导出 {count} 条笔记") } else { format!("Exported {count} note(s)") }),
            Err(e) => set_text(status, &if omnicrt_native::i18n::is_zh() { format!("导出失败: {e}") } else { format!("Export failed: {e}") }),
        },
        Err(e) => set_text(status, &if omnicrt_native::i18n::is_zh() { format!("序列化失败: {e}") } else { format!("Serialize failed: {e}") }),
    }
}

fn notes_import_json(dlg: &mut Dialog) {
    let status = match dlg.kind {
        Kind::Notes { status, .. } => status,
        _ => return,
    };
    let Some(path) = pick_json_file(dlg.owner, false, "") else {
        return;
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            set_text(status, &if omnicrt_native::i18n::is_zh() { format!("读取失败: {e}") } else { format!("Read failed: {e}") });
            return;
        }
    };
    let result = {
        let Some(app) = with_app(dlg.owner) else {
            return;
        };
        match app.store.import_notes_json(&raw) {
            Ok((added, updated, cats)) => {
                for c in cats {
                    let trimmed = c.trim();
                    if !trimmed.is_empty()
                        && !omnicrt_native::data::DEFAULT_NOTE_CATEGORIES
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(trimmed))
                    {
                        let entry = app
                            .config
                            .extra
                            .entry("noteCategories".to_string())
                            .or_insert_with(|| serde_json::Value::Array(Vec::new()));
                        if let Some(arr) = entry.as_array_mut() {
                            if !arr.iter().any(|v| {
                                v.as_str()
                                    .is_some_and(|s| s.eq_ignore_ascii_case(trimmed))
                            }) {
                                arr.push(serde_json::Value::String(trimmed.to_string()));
                            }
                        }
                    }
                }
                let _ = app.store.save_notes();
                let _ = app.config.save(&app.config_path);
                Ok((added, updated))
            }
            Err(e) => Err(e),
        }
    };
    match result {
        Ok((added, updated)) => {
            populate_note_categories(dlg, None);
            populate_note_tags(dlg, None);
            refresh_notes_list(dlg, true);
            set_text(status, &if omnicrt_native::i18n::is_zh() { format!("导入完成：新增 {added} 条，更新 {updated} 条") } else { format!("Import complete: added {added}, updated {updated}") });
        }
        Err(e) => set_text(status, &if omnicrt_native::i18n::is_zh() { format!("导入失败: {e}") } else { format!("Import failed: {e}") }),
    }
}

fn notes_add_category(dlg: &mut Dialog) {
    let mut picked: Option<String> = None;
    let res_ptr: *mut Option<String> = &mut picked;
    let mut modal = open_dialog(dlg.owner, omnicrt_native::i18n::pick("新建自定义分类", "New Category"), 340, 136);
    unsafe {
        let hwnd = modal.hwnd;
        wide_label(hwnd, omnicrt_native::i18n::pick("分类名", "Name"), 12, 20, 56);
        let name = child(
            hwnd,
            inst(),
            w!("EDIT"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            0,
        );
        MoveWindow(name, d(72), d(16), d(244), d(24), 1);
        place_button(hwnd, D_OK, omnicrt_native::i18n::pick("确定", "OK"), 164, 58, 72);
        place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 244, 58, 72);
        apply_font(modal.owner, hwnd);
        modal.kind = Kind::NoteCategory {
            name,
            result: res_ptr,
        };
        SetFocus(name);
    }
    pump(dlg.owner, &mut modal);
    unsafe {
        SetForegroundWindow(dlg.hwnd);
    }
    if let Some(new_cat) = picked {
        let added = with_app(dlg.owner)
            .map(|a| a.add_note_category(&new_cat))
            .unwrap_or(false);
        populate_note_categories(dlg, None);
        if let Kind::Notes {
            cat_combo, status, ..
        } = &dlg.kind
        {
            set_text(*cat_combo, &new_cat);
            if added {
                set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("已添加自定义分类：{}", new_cat) } else { format!("Added category: {}", new_cat) });
            } else {
                set_text(*status, &format!("已切换到分类：{}", new_cat));
            }
        }
    }
}
unsafe fn build_button(dlg: &mut Dialog, editing_id: Option<&str>) {
    let hwnd = dlg.hwnd;
    let label_edit = edit(hwnd, 110, 12);
    let action = combo(hwnd, 110, 42);
    let content = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32,
        50,
    );
    let hint = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("send 转义: \\r 回车  \\n 换行  \\t Tab  \\p 暂停1秒(可连写)  \\e ESC\n\\b 退格  \\0 空字节  \\xNN 十六进制  \\\\ 反斜杠", "send escapes: \\r Enter  \\n LF  \\t Tab  \\p 1s pause  \\e ESC\n\\b BS  \\0 NUL  \\xNN hex  \\\\ backslash"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(hint, d(110), d(160), d(410), d(34), 1);
    let group = edit(hwnd, 110, 202);
    let color = edit(hwnd, 110, 232);
    let description = edit(hwnd, 110, 262);
    let send_enter = child(
        hwnd,
        inst(),
        w!("BUTTON"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        70,
    );
    super::chrome::subclass_button(send_enter);
    label(hwnd, omnicrt_native::i18n::pick("名称", "Label"), 12, 16);
    label(hwnd, omnicrt_native::i18n::pick("类型", "Action"), 12, 46);
    label(hwnd, omnicrt_native::i18n::pick("命令内容", "Command"), 12, 76);
    MoveWindow(content, d(110), d(72), d(410), d(84), 1);
    label(hwnd, omnicrt_native::i18n::pick("分组", "Group"), 12, 206);
    label(hwnd, omnicrt_native::i18n::pick("颜色", "Color"), 12, 236);
    label(hwnd, omnicrt_native::i18n::pick("描述", "Description"), 12, 266);
    label(hwnd, omnicrt_native::i18n::pick("附加回车", "Send Enter"), 12, 296);
    MoveWindow(send_enter, d(110), d(292), d(22), d(22), 1);
    for item in ["send", "hex", "script"] {
        combo_add(action, item);
    }
    let mut seed = QuickButton::new("", "send", "", "");
    if let (Some(id), Some(app)) = (editing_id, with_app(dlg.owner)) {
        if let Some(found) = app.store.buttons.iter().find(|b| b.id == id) {
            seed = found.clone();
        }
    }
    set_text(label_edit, &seed.label);
    select_combo(action, &seed.action);
    set_text(content, &seed.content);
    set_text(group, &seed.group);
    set_text(color, &seed.color);
    set_text(
        description,
        seed.extra
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    put_check(
        dlg,
        70,
        seed.extra
            .get("sendEnter")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    );
    place_button(hwnd, D_OK, omnicrt_native::i18n::pick("保存", "Save"), 110, 334, 90);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 210, 334, 90);
    apply_font(dlg.owner, hwnd);
    SetFocus(label_edit);
    dlg.kind = Kind::Button {
        editing_id: editing_id.map(|s| s.to_string()),
        label: label_edit,
        action,
        content,
        group,
        color,
        description,
        send_enter,
    };
}

unsafe fn build_script(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;
    place_button(hwnd, D_CISCO, "Cisco", 12, 10, 80);
    place_button(hwnd, D_HUAWEI, "Huawei", 98, 10, 80);
    place_button(hwnd, D_PING, "Ping", 184, 10, 80);
    let source = child(
        hwnd,
        inst(),
        w!("EDIT"),
        cisco_inspect_template(),
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32,
        60,
    );
    let log = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_READONLY as u32,
        61,
    );
    MoveWindow(source, d(12), d(42), d(600), d(220), 1);
    MoveWindow(log, d(12), d(272), d(600), d(160), 1);
    place_button(hwnd, D_RUN, omnicrt_native::i18n::pick("运行", "Run"), 12, 444, 80);
    place_button(hwnd, D_STOP, omnicrt_native::i18n::pick("停止", "Stop"), 100, 444, 80);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("关闭", "Close"), 188, 444, 80);
    apply_font(dlg.owner, hwnd);
    dlg.kind = Kind::Script { source, log };
}

unsafe fn build_data(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;
    wide_label(hwnd, omnicrt_native::i18n::pick("数据目录 (dataDir)", "Data Dir (dataDir)"), 12, 16, 160);
    let path = edit(hwnd, 12, 40);
    MoveWindow(path, d(12), d(40), d(520), d(22), 1);
    if let Some(app) = with_app(dlg.owner) {
        set_text(path, &app.config.data_dir);
    }
    place_button(hwnd, D_APPLY, omnicrt_native::i18n::pick("应用", "Apply"), 12, 80, 90);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("取消", "Cancel"), 112, 80, 90);
    apply_font(dlg.owner, hwnd);
    dlg.kind = Kind::Data { path };
}

unsafe fn build_tftp(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;
    wide_label(hwnd, omnicrt_native::i18n::pick("绑定地址", "Bind IP"), 12, 14, 180);
    let bind = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWN as u32,
        80,
    );
    MoveWindow(bind, d(200), d(12), d(220), d(220), 1);
    wide_label(hwnd, omnicrt_native::i18n::pick("端口", "Port"), 440, 14, 80);
    let port = edit(hwnd, 520, 12);
    MoveWindow(port, d(520), d(12), d(80), d(22), 1);

    wide_label(hwnd, omnicrt_native::i18n::pick("根目录", "Root Dir"), 12, 48, 180);
    let root = edit(hwnd, 200, 46);
    MoveWindow(root, d(200), d(46), d(300), d(22), 1);
    place_button(hwnd, D_TFTP_OPEN, omnicrt_native::i18n::pick("打开目录", "Open Folder"), 510, 42, 100);

    let upload = tftp_check(hwnd, 71, 12, 84);
    wide_label(hwnd, omnicrt_native::i18n::pick("允许上传 (WRQ)", "Allow Upload (WRQ)"), 40, 86, 180);
    let download = tftp_check(hwnd, 72, 230, 84);
    wide_label(hwnd, omnicrt_native::i18n::pick("允许下载 (RRQ)", "Allow Download (RRQ)"), 258, 86, 190);
    let overwrite = tftp_check(hwnd, 73, 460, 84);
    wide_label(hwnd, omnicrt_native::i18n::pick("允许覆盖已有文件", "Overwrite existing"), 488, 86, 140);
    let _ = (upload, download, overwrite);

    let toggle = child(
        hwnd,
        inst(),
        w!("BUTTON"),
        omnicrt_native::i18n::pick("启动", "Start"),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        D_TFTP_TOGGLE,
    );
    super::chrome::subclass_button(toggle);
    MoveWindow(toggle, d(12), d(118), d(90), d(28), 1);
    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("已停止", "Stopped"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(status, d(116), d(124), d(480), d(20), 1);

    wide_label(hwnd, omnicrt_native::i18n::pick("传输日志", "Transfer Log"), 12, 156, 220);
    let log = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_BORDER
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_READONLY as u32,
        81,
    );
    MoveWindow(log, d(12), d(178), d(600), d(250), 1);
    place_button(hwnd, D_TFTP_REFRESH, omnicrt_native::i18n::pick("刷新", "Refresh"), 12, 442, 90);
    place_button(hwnd, D_TFTP_CLEAR, omnicrt_native::i18n::pick("清空", "Clear"), 110, 442, 90);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("关闭", "Close"), 210, 442, 90);

    let mut bind_text = "0.0.0.0".to_string();
    let mut port_text = "69".to_string();
    let mut root_text = String::new();
    let mut upload_on = true;
    let mut download_on = true;
    let mut overwrite_on = true;
    if let Some(app) = with_app(dlg.owner) {
        bind_text = app.config.tftp_bind.clone();
        port_text = app.config.tftp_port.to_string();
        root_text = if app.config.tftp_root.trim().is_empty() {
            app.tftp_root_path().display().to_string()
        } else {
            app.config.tftp_root.clone()
        };
        upload_on = app.config.tftp_allow_upload;
        download_on = app.config.tftp_allow_download;
        overwrite_on = app.config.tftp_overwrite;
    }
    for addr in suggested_bind_addrs() {
        combo_add(bind, &addr);
    }
    if !suggested_bind_addrs().iter().any(|a| a == &bind_text) {
        combo_add(bind, &bind_text);
    }
    select_combo(bind, &bind_text);
    set_text(bind, &bind_text);
    set_text(port, &port_text);
    set_text(root, &root_text);
    put_check(dlg, 71, upload_on);
    put_check(dlg, 72, download_on);
    put_check(dlg, 73, overwrite_on);
    apply_font(dlg.owner, hwnd);
    dlg.kind = Kind::Tftp {
        bind,
        port,
        root,
        status,
        log,
        toggle,
    };
}

unsafe fn wide_label(parent: HWND, text: &str, x: i32, y: i32, w: i32) {
    let h = child(parent, inst(), w!("STATIC"), text, WS_CHILD | WS_VISIBLE, 0);
    MoveWindow(h, d(x), d(y), d(w), d(18), 1);
}

unsafe fn tftp_check(parent: HWND, id: i32, x: i32, y: i32) -> HWND {
    let h = child(
        parent,
        inst(),
        w!("BUTTON"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        id,
    );
    super::chrome::subclass_button(h);
    MoveWindow(h, d(x), d(y), d(22), d(22), 1);
    h
}

fn tftp_toggle(dlg: &mut Dialog) {
    let Kind::Tftp {
        bind,
        port,
        root,
        status,
        ..
    } = dlg.kind
    else {
        return;
    };
    let bind_text = get_text(bind);
    let port_text = get_text(port);
    let root_text = get_text(root);
    let upload = check_on(dlg, 71);
    let download = check_on(dlg, 72);
    let overwrite = check_on(dlg, 73);
    let port_num = port_text.trim().parse::<u16>().unwrap_or(0);
    let Some(app) = with_app(dlg.owner) else {
        return;
    };
    let was_running = app.tftp_running();
    app.save_tftp_settings(bind_text, port_num, root_text, upload, download, overwrite);
    if was_running {
        app.stop_tftp();
        app.refresh_tftp_dialog();
        set_text(status, omnicrt_native::i18n::pick("已停止", "Stopped"));
        return;
    }
    if port_num == 0 {
        app.refresh_tftp_dialog();
        set_text(status, omnicrt_native::i18n::pick("端口必须是 1-65535", "Port must be 1-65535"));
        return;
    }
    match app.start_tftp() {
        Ok(()) => app.refresh_tftp_dialog(),
        Err(err) => {
            set_text(status, &err);
            app.set_status(&err);
        }
    }
}

unsafe fn build_session_log(dlg: &mut Dialog) {
    let hwnd = dlg.hwnd;
    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        "Not logging",
        WS_CHILD | WS_VISIBLE,
        0,
    );
    MoveWindow(status, d(12), d(12), d(600), d(20), 1);

    wide_label(hwnd, omnicrt_native::i18n::pick("日志目录", "Log Dir"), 12, 42, 180);
    let dir = edit(hwnd, 200, 40);
    MoveWindow(dir, d(200), d(40), d(300), d(22), 1);
    place_button(hwnd, D_LOG_OPEN_DIR, omnicrt_native::i18n::pick("打开目录", "Open Folder"), 510, 36, 100);

    wide_label(hwnd, omnicrt_native::i18n::pick("日志文件名", "File Name"), 12, 76, 180);
    let file_name = edit(hwnd, 200, 74);
    MoveWindow(file_name, d(200), d(74), d(410), d(22), 1);

    wide_label(hwnd, omnicrt_native::i18n::pick("日志模式", "Log Mode"), 12, 110, 180);
    let mode = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        82,
    );
    MoveWindow(mode, d(200), d(106), d(180), d(220), 1);
    for item in ["clean", "raw", "both"] {
        combo_add(mode, item);
    }

    let timestamps = tftp_check(hwnd, 74, 200, 144);
    wide_label(hwnd, omnicrt_native::i18n::pick("包含时间戳", "Include Timestamps"), 228, 146, 240);
    let _ = timestamps;

    let toggle = child(
        hwnd,
        inst(),
        w!("BUTTON"),
        omnicrt_native::i18n::pick("开始记录", "Start Logging"),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        D_LOG_TOGGLE,
    );
    super::chrome::subclass_button(toggle);
    MoveWindow(toggle, d(12), d(184), d(130), d(28), 1);
    place_button(hwnd, D_LOG_SAVE, omnicrt_native::i18n::pick("保存默认设置", "Save Defaults"), 150, 184, 120);
    place_button(hwnd, D_LOG_OPEN_FILE, omnicrt_native::i18n::pick("打开日志文件", "Open Log File"), 280, 184, 120);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::pick("关闭", "Close"), 410, 184, 90);

    let mut dir_text = String::new();
    let mut file_text = String::new();
    let mut mode_text = "clean".to_string();
    let mut stamps = false;
    let mut logging = false;
    let mut status_text = omnicrt_native::i18n::pick("无活动会话 — 仅修改默认设置", "No active session — default settings only").to_string();
    if let Some(app) = with_app(dlg.owner) {
        dir_text = if app.config.log_dir.trim().is_empty() {
            app.default_log_dir().display().to_string()
        } else {
            app.config.log_dir.clone()
        };
        mode_text = if matches!(app.config.log_mode.as_str(), "raw" | "clean" | "both") {
            app.config.log_mode.clone()
        } else {
            "clean".into()
        };
        stamps = app.config.log_timestamps;
        if let Some(tab) = app.active() {
            logging = tab.logging;
            if logging {
                if matches!(tab.session.log_mode.as_str(), "raw" | "clean" | "both") {
                    mode_text = tab.session.log_mode.clone();
                }
                stamps = tab.session.log_timestamp_enabled;
                if !tab.log_path.is_empty() {
                    if let Some(name) = std::path::Path::new(&tab.log_path).file_name() {
                        file_text = name.to_string_lossy().into_owned();
                    }
                    if let Some(parent) = std::path::Path::new(&tab.log_path).parent() {
                        dir_text = parent.display().to_string();
                    }
                }
            }
        }
        if file_text.is_empty() {
            file_text = app.suggested_log_filename();
        }
        status_text = app.log_status_line();
    }
    set_text(dir, &dir_text);
    set_text(file_name, &file_text);
    select_combo(mode, &mode_text);
    put_check(dlg, 74, stamps);
    set_text(status, &status_text);
    if logging {
        set_text(toggle, omnicrt_native::i18n::pick("停止记录", "Stop Logging"));
    }
    apply_font(dlg.owner, hwnd);
    dlg.kind = Kind::SessionLog {
        dir,
        file_name,
        mode,
        status,
        toggle,
    };
}

fn session_log_fields(dlg: &Dialog) -> Option<(String, String, String, bool, HWND)> {
    let Kind::SessionLog {
        dir,
        file_name,
        mode,
        status,
        ..
    } = &dlg.kind
    else {
        return None;
    };
    Some((
        get_text(*dir),
        get_text(*file_name),
        combo_text(*mode),
        check_on(dlg, 74),
        *status,
    ))
}

fn session_log_save_defaults(dlg: &Dialog) {
    let Some((dir, _, mode, stamps, status)) = session_log_fields(dlg) else {
        return;
    };
    if let Some(app) = with_app(dlg.owner) {
        app.save_log_defaults(dir, mode, stamps);
        let line = app.log_status_line();
        set_text(status, &line);
        app.set_status(omnicrt_native::i18n::pick("已保存日志默认设置", "Log defaults saved"));
    }
}

fn session_log_toggle(dlg: &mut Dialog) {
    let Some((dir, file_name, mode, stamps, status)) = session_log_fields(dlg) else {
        return;
    };
    let Some(app) = with_app(dlg.owner) else {
        return;
    };
    app.save_log_defaults(dir.clone(), mode.clone(), stamps);
    let logging = app.active().map(|tab| tab.logging).unwrap_or(false);
    if logging {
        app.stop_session_log();
        set_text(status, &app.log_status_line());
        if let Kind::SessionLog { toggle, .. } = dlg.kind {
            set_text(toggle, omnicrt_native::i18n::pick("开始记录", "Start Logging"));
        }
        return;
    }
    match app.start_session_log(&dir, &file_name, &mode, stamps) {
        Ok(path) => {
            set_text(status, &if omnicrt_native::i18n::is_zh() { format!("正在记录：{}", path.display()) } else { format!("Logging to: {}", path.display()) });
            if let Kind::SessionLog { toggle, .. } = dlg.kind {
                set_text(toggle, omnicrt_native::i18n::pick("停止记录", "Stop Logging"));
            }
        }
        Err(err) => {
            set_text(status, &err);
            app.set_status(&err);
        }
    }
}

fn edit_style() -> u32 {
    WS_BORDER | ES_AUTOHSCROLL as u32
}

fn combo_style() -> u32 {
    WS_VSCROLL | CBS_DROPDOWNLIST as u32
}

unsafe fn edit(parent: HWND, x: i32, y: i32) -> HWND {
    let h = child(
        parent,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | edit_style(),
        0,
    );
    MoveWindow(h, d(x), d(y), d(280), d(22), 1);
    h
}

unsafe fn combo(parent: HWND, x: i32, y: i32) -> HWND {
    let h = child(
        parent,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | combo_style(),
        0,
    );
    MoveWindow(h, d(x), d(y), d(180), d(220), 1);
    h
}

unsafe fn label(parent: HWND, text: &str, x: i32, y: i32) {
    let h = child(parent, inst(), w!("STATIC"), text, WS_CHILD | WS_VISIBLE, 0);
    MoveWindow(h, d(x), d(y), d(90), d(18), 1);
}

unsafe fn place_button(parent: HWND, id: i32, text: &str, x: i32, y: i32, w: i32) {
    let h = child(
        parent,
        inst(),
        w!("BUTTON"),
        text,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        id,
    );
    super::chrome::subclass_button(h);
    MoveWindow(h, d(x), d(y), d(w), d(28), 1);
}

fn inst() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

fn select_combo(hwnd: HWND, value: &str) {
    unsafe {
        let count = SendMessageW(hwnd, CB_GETCOUNT, 0, 0);
        for i in 0..count {
            SendMessageW(hwnd, CB_SETCURSEL, i as usize, 0);
            if combo_text(hwnd) == value {
                return;
            }
        }
        if count > 0 {
            SendMessageW(hwnd, CB_SETCURSEL, 0, 0);
        }
    }
}

fn apply_font(owner: HWND, dialog: HWND) {
    let Some(app) = with_app(owner) else {
        return;
    };
    let font = app.ui_font as usize;
    unsafe {
        let mut child_hwnd = GetWindow(dialog, GW_CHILD);
        while !child_hwnd.is_null() {
            SendMessageW(child_hwnd, WM_SETFONT, font, 1);
            child_hwnd = GetWindow(child_hwnd, GW_HWNDNEXT);
        }
    }
}

impl SessionFields {
    fn empty() -> Self {
        Self {
            name: null_mut(),
            protocol: null_mut(),
            host: null_mut(),
            port: null_mut(),
            user: null_mut(),
            auth: null_mut(),
            password: null_mut(),
            key: null_mut(),
            passphrase: null_mut(),
            serial: null_mut(),
            baud: null_mut(),
            data_bits: null_mut(),
            stop_bits: null_mut(),
            parity: null_mut(),
            flow: null_mut(),
            encoding: null_mut(),
            term: null_mut(),
            keepalive: null_mut(),
            anti: null_mut(),
            interval: null_mut(),
            idle: null_mut(),
            log_mode: null_mut(),
            auto_log: null_mut(),
            log_ts: null_mut(),
            cursor: null_mut(),
            blink: null_mut(),
            folder: null_mut(),
            group: null_mut(),
            timestamps: null_mut(),
            font: null_mut(),
            rows: Vec::new(),
        }
    }
}

// Session parent folder is chosen in the dialog; map the combo after read.
fn read_session_with_parent(dlg: &Dialog) -> SessionConfig {
    let Kind::Session { fields, .. } = &dlg.kind else {
        return SessionConfig::new_named("");
    };
    let mut session = read_session(dlg, fields);
    session.parent_id = folder_parent_id(dlg.owner, fields.folder);
    session
}

fn class_is(class: PCWSTR, expected: PCWSTR) -> bool {
    unsafe {
        let mut i = 0;
        loop {
            let a = *class.add(i);
            let b = *expected.add(i);
            if a != b {
                return false;
            }
            if a == 0 {
                return true;
            }
            i += 1;
        }
    }
}

fn put_check(dlg: &mut Dialog, id: i32, on: bool) {
    if let Some(slot) = dlg.checks.iter_mut().find(|(existing, _)| *existing == id) {
        slot.1 = on;
    } else {
        dlg.checks.push((id, on));
    }
}

fn check_on(dlg: &Dialog, id: i32) -> bool {
    dlg.checks
        .iter()
        .find(|(existing, _)| *existing == id)
        .map(|(_, on)| *on)
        .unwrap_or(false)
}

fn dialog_palette(dlg: &Dialog) -> Option<omnicrt_native::theme::DialogColors> {
    with_app(dlg.owner).map(|app| dialog_colors(theme_by_id(app.active_theme_id())))
}

#[link(name = "uxtheme")]
extern "system" {
    fn SetWindowTheme(
        hwnd: HWND,
        psz_sub_app_name: *const u16,
        psz_sub_id_list: *const u16,
    ) -> i32;
}

pub(super) unsafe fn apply_control_theme(combos: &[HWND], scrolls: &[HWND], dark: bool) {
    let combo_theme = wide_z(if dark { "DarkMode_CFD" } else { "Explorer" });
    let scroll_theme = wide_z(if dark { "DarkMode_Explorer" } else { "Explorer" });
    for &h in combos {
        if !h.is_null() {
            let _ = SetWindowTheme(h, combo_theme.as_ptr(), null());
            let mut info: windows_sys::Win32::UI::Controls::COMBOBOXINFO = zeroed();
            info.cbSize = std::mem::size_of_val(&info) as u32;
            if windows_sys::Win32::UI::Controls::GetComboBoxInfo(h, &mut info) != 0
                && !info.hwndList.is_null()
            {
                let _ = SetWindowTheme(info.hwndList, scroll_theme.as_ptr(), null());
            }
        }
    }
    for &h in scrolls {
        if !h.is_null() {
            let _ = SetWindowTheme(h, scroll_theme.as_ptr(), null());
        }
    }
}

unsafe fn apply_notes_control_theme(dlg: &Dialog, dark: bool) {
    let Kind::Notes {
        filter_combo,
        tag_filter_combo,
        cat_combo,
        list,
        content,
        ..
    } = &dlg.kind
    else {
        return;
    };
    apply_control_theme(
        &[*filter_combo, *tag_filter_combo, *cat_combo],
        &[*list, *content],
        dark,
    );
}

unsafe fn prepare_dialog(dlg: &mut Dialog) {
    let Some(colors) = dialog_palette(dlg) else {
        return;
    };
    let is_child = (GetWindowLongPtrW(dlg.hwnd, GWL_STYLE) as u32 & WS_CHILD) != 0;
    let panel_bg = if is_child {
        with_app(dlg.owner)
            .map(|a| theme_by_id(a.active_theme_id()).panel)
            .unwrap_or(colors.bg)
    } else {
        colors.bg
    };
    dlg.bg_brush = CreateSolidBrush(panel_bg.to_colorref());
    dlg.field_brush = CreateSolidBrush(colors.field.to_colorref());
    dlg.button_brush = CreateSolidBrush(colors.button.to_colorref());
    let dark: i32 = if colors.dark { 1 } else { 0 };
    if !is_child {
        let _ = DwmSetWindowAttribute(
            dlg.hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            dlg.hwnd,
            19,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
    apply_notes_control_theme(dlg, colors.dark);
}

unsafe fn drop_dialog_brushes(dlg: &mut Dialog) {
    for brush in [dlg.bg_brush, dlg.field_brush, dlg.button_brush] {
        if !brush.is_null() {
            DeleteObject(brush as _);
        }
    }
    dlg.bg_brush = null_mut();
    dlg.field_brush = null_mut();
    dlg.button_brush = null_mut();
}

unsafe fn color_dialog(dlg: &Dialog, hdc: HDC, label: bool) -> LRESULT {
    let Some(colors) = dialog_palette(dlg) else {
        return dlg.bg_brush as LRESULT;
    };
    if label {
        let is_child = (GetWindowLongPtrW(dlg.hwnd, GWL_STYLE) as u32 & WS_CHILD) != 0;
        let bg = if is_child {
            with_app(dlg.owner)
                .map(|a| theme_by_id(a.active_theme_id()).panel)
                .unwrap_or(colors.bg)
        } else {
            colors.bg
        };
        SetTextColor(hdc, colors.label.to_colorref());
        SetBkColor(hdc, bg.to_colorref());
        SetBkMode(hdc, TRANSPARENT as i32);
        dlg.bg_brush as LRESULT
    } else {
        SetTextColor(hdc, colors.field_text.to_colorref());
        SetBkColor(hdc, colors.field.to_colorref());
        SetBkMode(hdc, OPAQUE as i32);
        dlg.field_brush as LRESULT
    }
}

fn is_checkbox_id(id: i32) -> bool {
    matches!(id, 70 | 71 | 72 | 73 | 74 | 117 | 121 | 122 | 125 | 128 | D_MV_AUTO | D_MV_SHOW_PW | D_MV_AUTO_LOGIN | D_MV_AUTO_ENABLE)
}

fn is_primary_id(id: i32) -> bool {
    matches!(
        id,
        D_OK | D_CONNECT | D_SAVE_CONNECT | D_APPLY | D_RUN | D_TFTP_TOGGLE | D_LOG_TOGGLE | D_NOTES_SAVE | D_TOOLS_SAVE | D_AI_SEND | D_MV_SAVE
    )
}

fn checkbox_hwnd(dlg: &Dialog, id: i32) -> Option<HWND> {
    match &dlg.kind {
        Kind::Session { fields, .. } => Some(match id {
            117 => fields.anti,
            121 => fields.auto_log,
            122 => fields.log_ts,
            125 => fields.blink,
            128 => fields.timestamps,
            _ => return None,
        }),
        Kind::Button { send_enter, .. } if id == 70 => Some(*send_enter),
        Kind::Tftp { .. } if matches!(id, 71 | 72 | 73) => checkbox_by_id(dlg.hwnd, id),
        Kind::SessionLog { .. } if id == 74 => checkbox_by_id(dlg.hwnd, id),
        Kind::MacVault { .. } if matches!(id, D_MV_AUTO | D_MV_SHOW_PW | D_MV_AUTO_LOGIN | D_MV_AUTO_ENABLE) => checkbox_by_id(dlg.hwnd, id),
        _ => None,
    }
}

fn checkbox_by_id(dialog: HWND, id: i32) -> Option<HWND> {
    unsafe {
        let hwnd = GetDlgItem(dialog, id);
        if hwnd.is_null() {
            None
        } else {
            Some(hwnd)
        }
    }
}

fn enter_commits(dlg: &Dialog) -> bool {
    unsafe {
        let focus = GetFocus();
        if focus.is_null() {
            return true;
        }
        let style = GetWindowLongW(focus, GWL_STYLE) as u32;
        style & ES_MULTILINE as u32 == 0
    }
    .then_some(())
    .map(|_| match &dlg.kind {
        Kind::Script { .. }
        | Kind::Tftp { .. }
        | Kind::SessionLog { .. }
        | Kind::Creds { .. }
        | Kind::Notes { .. }
        | Kind::ExtTools { .. }
        | Kind::MacVault { .. }
        | Kind::Ai { .. } => false,
        _ => true,
    })
    .unwrap_or(false)
}

fn commit_default(dlg: &mut Dialog) {
    let id = match &dlg.kind {
        Kind::Session { quick: true, .. } => D_CONNECT,
        Kind::Session { .. } | Kind::Folder { .. } | Kind::Button { .. } | Kind::NoteCategory { .. } | Kind::AiWords { .. } | Kind::CmdItem { .. } | Kind::CmdFolder { .. } | Kind::CmdRename { .. } => D_OK,
        Kind::Data { .. } => D_APPLY,
        Kind::Script { .. }
        | Kind::Tftp { .. }
        | Kind::SessionLog { .. }
        | Kind::Creds { .. }
        | Kind::Notes { .. }
        | Kind::ExtTools { .. }
        | Kind::MacVault { .. }
        | Kind::Ai { .. } => return,
    };
    commit(dlg, id);
}

// ───────────────────────── AI assistant window ─────────────────────────

fn ai_default_tip() -> &'static str {
    omnicrt_native::i18n::pick(
        "仅发送下方输入框内容 · 发送前本地脱敏并预览 · 回答只复制/填入命令框，绝不直接下发",
        "Only sends the input below · Local redaction and preview · Answers are never auto-sent",
    )
}

pub fn is_ai_open() -> bool {
    hwnd_alive(&AI_HWND)
}

fn ai_cfg_str(owner: HWND, key: &str) -> String {
    with_app(owner)
        .and_then(|a| a.config.extra.get(key).and_then(|v| v.as_str()).map(str::to_string))
        .unwrap_or_default()
}

fn ai_max_chars(owner: HWND) -> usize {
    with_app(owner)
        .and_then(|a| a.config.extra.get("aiMaxChars").and_then(|v| v.as_u64()))
        .map(|v| omnicrt_native::ai::clamp_max_chars(v as usize))
        .unwrap_or(omnicrt_native::ai::DEFAULT_MAX_CHARS)
}

/// Encrypted key (hex) for the provider at `base`. Keys are stored per
/// host so a key is never sent to a different provider. The legacy single
/// `aiKeyEnc` is honoured only for the host it was saved with.
fn ai_saved_key_hex(owner: HWND, base: &str) -> String {
    let Some(slot) = omnicrt_native::ai::key_slot(base) else {
        return String::new();
    };
    let Some(app) = with_app(owner) else {
        return String::new();
    };
    if let Some(h) = app
        .config
        .extra
        .get("aiKeys")
        .and_then(|m| m.get(&slot))
        .and_then(|v| v.as_str())
    {
        return h.to_string();
    }
    let legacy_base = app.config.extra.get("aiBaseUrl").and_then(|v| v.as_str()).unwrap_or("");
    if omnicrt_native::ai::key_slot(legacy_base).as_deref() == Some(slot.as_str()) {
        if let Some(h) = app.config.extra.get("aiKeyEnc").and_then(|v| v.as_str()) {
            return h.to_string();
        }
    }
    String::new()
}

/// Move the pre-0.4.2 single `aiKeyEnc` into the per-provider `aiKeys` map.
fn ai_migrate_legacy_key(owner: HWND) {
    let Some(app) = with_app(owner) else { return };
    let Some(hex) = app.config.extra.get("aiKeyEnc").and_then(|v| v.as_str()).map(str::to_string) else {
        return;
    };
    let base = app.config.extra.get("aiBaseUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if let Some(slot) = omnicrt_native::ai::key_slot(&base) {
        let keys = app
            .config
            .extra
            .entry("aiKeys".to_string())
            .or_insert_with(|| serde_json::Value::Object(Default::default()));
        if let Some(m) = keys.as_object_mut() {
            m.entry(slot).or_insert(hex.into());
        }
    }
    app.config.extra.remove("aiKeyEnc");
    let _ = app.config.save(&app.config_path);
}

fn ai_persist_endpoint(owner: HWND, base: &str, model: &str) {
    if let Some(app) = with_app(owner) {
        app.config.extra.insert("aiBaseUrl".into(), base.into());
        app.config.extra.insert("aiModel".into(), model.into());
        let _ = app.config.save(&app.config_path);
    }
}

fn ai_has_saved_key(owner: HWND, base: &str) -> bool {
    !ai_saved_key_hex(owner, base).is_empty()
}

fn ai_saved_key(owner: HWND, base: &str) -> String {
    let hex = ai_saved_key_hex(owner, base);
    omnicrt_native::ai::from_hex(&hex)
        .and_then(|c| super::ai_net::unprotect(&c))
        .and_then(|p| String::from_utf8(p).ok())
        .unwrap_or_default()
}

fn crlf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn ai(owner: HWND) {
    unsafe {
        let existing = AI_HWND.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            let is_docked = with_app(owner).map(|a| a.ai_docked).unwrap_or(false);
            if is_docked {
                DestroyWindow(existing);
                return;
            }
            if !restore_minimized_tool(existing) {
                ShowWindow(existing, SW_RESTORE);
                ShowWindow(existing, SW_SHOW);
                SetForegroundWindow(existing);
            }
            return;
        }
    }
    ai_migrate_legacy_key(owner);
    let docked = with_app(owner)
        .and_then(|a| a.config.extra.get("aiDocked").and_then(|v| v.as_bool()))
        .unwrap_or(false);
    open_ai_window(owner, docked, None);
}

struct AiSnapshot {
    base: String,
    model: String,
    key: String,
    mode: usize,
    input: String,
    output: String,
    last_question: String,
    last_answer: String,
}

fn ai_snapshot(dlg: &Dialog) -> Option<(HWND, bool, AiSnapshot)> {
    let Kind::Ai {
        base,
        model,
        key,
        mode,
        input,
        output,
        pending,
        last_question,
        last_answer,
        docked,
        ..
    } = &dlg.kind
    else {
        return None;
    };
    if pending.is_some() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("请求进行中，回答回来后再切换停靠", "Request in progress; wait before toggling dock"));
        return None;
    }
    Some((
        dlg.owner,
        !*docked,
        AiSnapshot {
            base: get_text(*base),
            model: get_text(*model),
            key: get_text(*key),
            mode: combo_index(*mode),
            input: get_text(*input),
            output: get_text(*output),
            last_question: last_question.clone(),
            last_answer: last_answer.clone(),
        },
    ))
}

/// Float the AI panel if it currently occupies the right dock.
fn float_ai_if_docked(owner: HWND) {
    let docked = with_app(owner).map(|a| a.ai_docked).unwrap_or(false);
    let h = AI_HWND.load(Ordering::Relaxed) as HWND;
    if docked && !h.is_null() && unsafe { IsWindow(h) } != 0 {
        unsafe { SendMessageW(h, WM_COMMAND, D_AI_DOCK as usize, 0) };
    }
}

/// Float the Notes panel if it currently occupies the right dock.
fn float_notes_if_docked(owner: HWND) {
    let docked = with_app(owner).map(|a| a.notes_docked).unwrap_or(false);
    let h = NOTES_HWND.load(Ordering::Relaxed) as HWND;
    if docked && !h.is_null() && unsafe { IsWindow(h) } != 0 {
        unsafe { SendMessageW(h, WM_COMMAND, D_NOTES_DOCK as usize, 0) };
    }
}

pub fn sync_docked_ai(x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let hwnd = AI_HWND.load(Ordering::Relaxed) as HWND;
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return;
        }
        MoveWindow(hwnd, x, y, w, h, 1);
    }
}

fn open_ai_window(owner: HWND, docked: bool, snap: Option<AiSnapshot>) {
    if docked {
        float_notes_if_docked(owner);
    }
    unsafe {
        let dpi = with_app(owner).map(|a| a.dpi).unwrap_or(96);
        DLG_DPI.store(dpi, Ordering::Relaxed);
        let hwnd = if docked {
            CreateWindowExW(
                0,
                w!("OmniCRTDialog"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                dp(dpi, 340),
                dp(dpi, 480),
                owner,
                null_mut(),
                inst(),
                null(),
            )
        } else {
            let width = dp(dpi, 660);
            let height = dp(dpi, 640);
            let title = wide_z(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::DlgAi));
            let mut or: RECT = zeroed();
            GetWindowRect(owner, &mut or);
            let x = or.left + ((or.right - or.left) - width) / 2;
            let y = or.top + ((or.bottom - or.top) - height) / 2;
            CreateWindowExW(
                0,
                w!("OmniCRTDialog"),
                title.as_ptr(),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME | WS_CLIPCHILDREN,
                x.max(40),
                y.max(40),
                width,
                height,
                owner,
                null_mut(),
                inst(),
                null(),
            )
        };
        if hwnd.is_null() {
            return;
        }
        let mut boxed = Box::new(Dialog {
            hwnd,
            owner,
            done: false,
            modeless: true,
            bg_brush: null_mut(),
            field_brush: null_mut(),
            button_brush: null_mut(),
            checks: Vec::new(),
            kind: Kind::Ai {
                ctrls: Vec::new(),
                base: null_mut(),
                model: null_mut(),
                key: null_mut(),
                mode: null_mut(),
                input: null_mut(),
                counter: null_mut(),
                output: null_mut(),
                status: null_mut(),
                pending: None,
                last_question: String::new(),
                last_answer: String::new(),
                docked,
            },
        });
        build_ai(hwnd, &mut boxed, docked);
        prepare_dialog(&mut boxed);
        ai_apply_control_theme(&boxed);
        if let Some(s) = snap {
            if let Kind::Ai {
                base,
                model,
                key,
                mode,
                input,
                output,
                last_question,
                last_answer,
                ..
            } = &mut boxed.kind
            {
                set_text(*base, &s.base);
                set_text(*model, &s.model);
                set_text(*key, &s.key);
                SendMessageW(*mode, CB_SETCURSEL, s.mode, 0);
                set_text(*input, &s.input);
                set_text(*output, &s.output);
                *last_question = s.last_question;
                *last_answer = s.last_answer;
            }
            ai_update_counter(&boxed);
            ai_sync_preset(&boxed);
            ai_refresh_key_cue(&boxed);
            ai_set_status(
                &boxed,
                if docked {
                omnicrt_native::i18n::pick("已靠右停靠（拖左侧边线调宽）", "Docked right (drag left edge to resize)")
            } else {
                omnicrt_native::i18n::pick("已恢复为独立浮动窗口", "Restored to floating window")
            },
            );
        }
        let raw = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        AI_HWND.store(hwnd as isize, Ordering::Relaxed);
        if let Some(app) = with_app(owner) {
            app.ai_docked = docked;
            app.layout();
        }
        refresh_toolbar_btn(owner, ID_AI);
        layout_ai(&*raw);
        ShowWindow(hwnd, SW_SHOW);
        if !docked {
            SetForegroundWindow(hwnd);
        }
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        if let Kind::Ai { input, .. } = &(*raw).kind {
            SetFocus(*input);
        }
    }
}

unsafe fn build_ai(hwnd: HWND, dlg: &mut Dialog, docked: bool) {
    let owner = dlg.owner;
    let st = |text: &str| child(hwnd, inst(), w!("STATIC"), text, WS_CHILD | WS_VISIBLE, 0);
    let ed = |id: i32, extra: u32| {
        child(
            hwnd,
            inst(),
            w!("EDIT"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | extra,
            id,
        )
    };
    let lbl_preset = st(omnicrt_native::i18n::pick("服务商", "Provider"));
    let preset = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | combo_style(),
        D_AI_PRESET,
    );
    for p in omnicrt_native::ai::AI_PRESETS {
        combo_add(preset, p.display_label());
    }
    combo_add(preset, omnicrt_native::i18n::pick("自定义", "Custom"));
    place_button(hwnd, D_AI_GETKEY, omnicrt_native::i18n::pick("申请 Key", "Get Key"), 0, 0, 84);
    let lbl_base = st(omnicrt_native::i18n::pick("接口", "Endpoint"));
    let base = ed(D_AI_BASE, ES_AUTOHSCROLL as u32);
    set_cue_banner(base, omnicrt_native::i18n::pick(
        "https://api.deepseek.com/v1  或本机 http://127.0.0.1:11434/v1",
        "https://api.deepseek.com/v1  or local http://127.0.0.1:11434/v1",
    ));
    set_text(base, &ai_cfg_str(owner, "aiBaseUrl"));

    let lbl_model = st(omnicrt_native::i18n::pick("模型", "Model"));
    let model = ed(D_AI_MODEL, ES_AUTOHSCROLL as u32);
    set_cue_banner(model, "deepseek-chat / qwen2.5:7b");
    set_text(model, &ai_cfg_str(owner, "aiModel"));
    let lbl_key = st("Key");
    let key = ed(D_AI_KEY, ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32);
    place_button(hwnd, D_AI_TEST, omnicrt_native::i18n::pick("测试连接", "Test"), 0, 0, 84);
    place_button(hwnd, D_AI_CFG, omnicrt_native::i18n::pick("设置", "Settings"), 0, 0, 72);
    let summary = st("");
    place_button(hwnd, D_AI_SAVE_CFG, omnicrt_native::i18n::pick("保存配置", "Save"), 0, 0, 84);

    let lbl_mode = st(omnicrt_native::i18n::pick("模式", "Mode"));
    let mode = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | combo_style(),
        D_AI_MODE,
    );
    for m in [AiMode::Search, AiMode::Parse, AiMode::Ask] {
        combo_add(mode, m.label());
    }
    SendMessageW(mode, CB_SETCURSEL, 0, 0);
    let tip = st(ai_default_tip());
    let lbl_device = st(omnicrt_native::i18n::pick("设备", "Device"));
    let device = child(
        hwnd,
        inst(),
        w!("COMBOBOX"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWN as u32 | CBS_AUTOHSCROLL as u32,
        D_AI_DEVICE,
    );
    for dname in omnicrt_native::ai::ai_devices() {
        combo_add(device, dname);
    }
    let saved_dev = ai_cfg_str(owner, "aiDevice");
    if saved_dev.trim().is_empty() {
        SendMessageW(device, CB_SETCURSEL, 0, 0);
    } else {
        set_text(device, &saved_dev);
    }

    let input = ed(
        D_AI_INPUT,
        ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32 | WS_VSCROLL,
    );
    set_cue_banner(input, omnicrt_native::i18n::pick(
        "例如：华为 OLT 查看 0/1 口下 ONT 的光功率；或粘贴一段报错让 AI 解析",
        "e.g. Huawei OLT show ONT optical power on 0/1; or paste an error log to explain",
    ));
    SendMessageW(input, EM_SETLIMITTEXT, omnicrt_native::ai::MAX_CHARS_LIMIT * 2, 0);
    let counter = st("");
    place_button(hwnd, D_AI_PASTE, omnicrt_native::i18n::pick("粘贴", "Paste"), 0, 0, 60);
    place_button(hwnd, D_AI_CLEAR, omnicrt_native::i18n::pick("清空", "Clear"), 0, 0, 60);
    place_button(hwnd, D_AI_SEND, omnicrt_native::i18n::pick("预览并发送", "Preview and Send"), 0, 0, 114);
    place_button(hwnd, D_AI_SAFETY, omnicrt_native::i18n::pick("安全说明", "Safety"), 0, 0, 76);
    place_button(hwnd, D_AI_WORDS, omnicrt_native::i18n::pick("脱敏词", "Redact"), 0, 0, 84);

    let lbl_out = st(omnicrt_native::i18n::pick("AI 回答（占位符已在本地还原）", "AI Response (placeholders restored locally)"));
    let output = ed(
        D_AI_OUTPUT,
        ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_READONLY as u32 | WS_VSCROLL,
    );
    let status = st("");
    place_button(hwnd, D_AI_DOCK, if docked { omnicrt_native::i18n::pick("浮动", "Float") } else { omnicrt_native::i18n::pick("靠右", "Dock") }, 0, 0, 62);
    place_button(hwnd, D_AI_NOTE, omnicrt_native::i18n::pick("存为笔记", "Save Note"), 0, 0, 84);
    place_button(hwnd, D_AI_FILL, omnicrt_native::i18n::pick("填入命令框", "Fill Input"), 0, 0, 96);
    place_button(hwnd, D_AI_COPY, omnicrt_native::i18n::pick("复制", "Copy"), 0, 0, 64);

    apply_font(owner, hwnd);
    dlg.kind = Kind::Ai {
        ctrls: vec![lbl_base, lbl_model, lbl_key, lbl_mode, tip, lbl_out, lbl_preset, preset, summary, lbl_device, device],
        base,
        model,
        key,
        mode,
        input,
        counter,
        output,
        status,
        pending: None,
        last_question: String::new(),
        last_answer: String::new(),
        docked,
    };
    ai_update_counter(dlg);
    ai_sync_preset(dlg);
    let b = get_text(base);
    let local = omnicrt_native::ai::parse_endpoint(&b).map(|e| e.is_local()).unwrap_or(false);
    let ready = !b.trim().is_empty() && (local || ai_has_saved_key(owner, &b));
    AI_CFG_OPEN.store(!ready, Ordering::Relaxed);
    ai_refresh_key_cue(dlg);
}

fn ai_set_cfg_open(dlg: &Dialog, open: bool) {
    AI_CFG_OPEN.store(open, Ordering::Relaxed);
    unsafe {
        set_text(GetDlgItem(dlg.hwnd, D_AI_CFG), if open { omnicrt_native::i18n::pick("收起", "Hide") } else { omnicrt_native::i18n::pick("设置", "Settings") });
        layout_ai(dlg);
    }
}

fn ai_preset_combo(dlg: &Dialog) -> HWND {
    unsafe { GetDlgItem(dlg.hwnd, D_AI_PRESET) }
}

/// Select the preset matching the current base URL (or 自定义).
fn ai_sync_preset(dlg: &Dialog) {
    let Kind::Ai { base, .. } = &dlg.kind else { return };
    let idx = omnicrt_native::ai::preset_for_base(&get_text(*base))
        .unwrap_or(omnicrt_native::ai::AI_PRESETS.len());
    unsafe { SendMessageW(ai_preset_combo(dlg), CB_SETCURSEL, idx, 0) };
}

fn ai_refresh_key_cue(dlg: &Dialog) {
    let Kind::Ai { base, key, .. } = &dlg.kind else { return };
    let b = get_text(*base);
    let local = omnicrt_native::ai::parse_endpoint(&b).map(|e| e.is_local()).unwrap_or(false);
    let saved = ai_saved_key(dlg.owner, &b);
    let cue = if !saved.is_empty() {
        if omnicrt_native::i18n::is_zh() {
            format!("已保存 {}（留空则沿用，输入新 Key 可替换）", omnicrt_native::ai::mask_key(&saved))
        } else {
            format!("Saved {} (leave blank to keep, or enter new key)", omnicrt_native::ai::mask_key(&saved))
        }
    } else if ai_has_saved_key(dlg.owner, &b) {
        omnicrt_native::i18n::pick("已保存，但本机账户无法解密，请重新填写", "Saved, but cannot decrypt under this account; re-enter").to_string()
    } else if local {
        omnicrt_native::i18n::pick("本机模型无需 Key", "No API key needed for local model").to_string()
    } else {
        omnicrt_native::i18n::pick("API Key（按服务商分别 DPAPI 加密保存）", "API Key (encrypted per provider with DPAPI)").to_string()
    };
    let model_s = match &dlg.kind {
        Kind::Ai { model, .. } => get_text(*model).trim().to_string(),
        _ => String::new(),
    };
    let summary = if b.trim().is_empty() {
        omnicrt_native::i18n::pick("未配置接口，点「设置」", "No endpoint set").to_string()
    } else if local {
        format!("{model_s} · {}", omnicrt_native::i18n::pick("本机模型", "Local model"))
    } else if !saved.is_empty() {
        format!("{model_s} · {} {}", omnicrt_native::i18n::pick("Key 已保存", "Key saved"), omnicrt_native::ai::mask_key(&saved))
    } else {
        format!("{model_s} · {}", omnicrt_native::i18n::pick("未配置 Key", "No API key"))
    };
    drop(saved);
    unsafe {
        set_cue_banner(*key, &cue);
        if let Kind::Ai { ctrls, .. } = &dlg.kind {
            if let Some(h) = ctrls.get(8) {
                set_text(*h, &summary);
            }
        }
        set_text(GetDlgItem(dlg.hwnd, D_AI_CFG), if AI_CFG_OPEN.load(Ordering::Relaxed) { omnicrt_native::i18n::pick("收起", "Hide") } else { omnicrt_native::i18n::pick("设置", "Settings") });
    }
}

fn ai_on_preset_change(dlg: &mut Dialog) {
    let idx = combo_index(ai_preset_combo(dlg));
    let Some(p) = omnicrt_native::ai::AI_PRESETS.get(idx).copied() else {
        ai_set_status(dlg, omnicrt_native::i18n::pick("自定义：手动填写任意 OpenAI 兼容接口", "Custom: enter any OpenAI-compatible endpoint"));
        return;
    };
    if let Kind::Ai { base, model, key, .. } = &dlg.kind {
        set_text(*base, p.base);
        set_text(*model, p.model);
        set_text(*key, "");
    }
    ai_persist_endpoint(dlg.owner, p.base, p.model);
    ai_refresh_key_cue(dlg);
    let has = ai_has_saved_key(dlg.owner, p.base);
    let local = omnicrt_native::ai::parse_endpoint(p.base).map(|e| e.is_local()).unwrap_or(false);
    let tail = if has || local {
        ""
    } else {
        omnicrt_native::i18n::pick(" · 点「申请 Key」获取后填入并保存", " · Click Get Key, paste and Save")
    };
    if !has && !local {
        ai_set_cfg_open(dlg, true);
    }
    ai_set_status(dlg, &format!("{}{}", p.display_note(), tail));
}

fn ai_open_key_page(dlg: &Dialog) {
    let idx = combo_index(ai_preset_combo(dlg));
    let Some(p) = omnicrt_native::ai::AI_PRESETS.get(idx) else {
        ai_set_status(dlg, omnicrt_native::i18n::pick("自定义接口请到对应服务商官网申请 Key", "Get an API key from your custom provider's website"));
        return;
    };
    let url = wide_z(p.key_url);
    let verb = wide_z("open");
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            dlg.hwnd,
            verb.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn layout_ai(dlg: &Dialog) {
    let Kind::Ai {
        ctrls,
        base,
        model,
        key,
        mode,
        input,
        counter,
        output,
        status,
        ..
    } = &dlg.kind
    else {
        return;
    };
    if ctrls.len() < 11 {
        return;
    }
    let hwnd = dlg.hwnd;
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(d(280));
    let ch = (rc.bottom - rc.top).max(d(360));
    let narrow = cw < d(560);
    let pad = if narrow { d(8) } else { d(12) };
    let gap = if narrow { d(6) } else { d(8) };
    let lbl_w = [
        ctrls[6], ctrls[0], ctrls[1], ctrls[2], ctrls[3],
    ]
    .into_iter()
    .map(|h| fit_w(h, d(8), d(44)))
    .max()
    .unwrap_or(d(44));
    let row_h = d(24);
    let btn_h = d(28);
    let inner_w = cw - pad * 2;
    let mv = |h: HWND, x: i32, y: i32, w: i32, hh: i32| {
        MoveWindow(h, x, y, w.max(d(16)), hh, 1);
    };
    let btn = |id: i32, x: i32, y: i32, w: i32| {
        MoveWindow(GetDlgItem(hwnd, id), x, y, w, btn_h, 1);
    };
    let field_x = pad + lbl_w + gap;
    let field_w = inner_w - lbl_w - gap;
    let save_w = d(84);
    let test_w = d(56);

    let mut y = pad;
    let cfg_open = AI_CFG_OPEN.load(Ordering::Relaxed);
    let cfg_w = d(72);
    mv(ctrls[6], pad, y + d(4), lbl_w, d(20));
    let preset_w = if narrow { field_w - cfg_w - gap } else { d(220) };
    mv(ctrls[7], field_x, y, preset_w, d(260));
    btn(D_AI_CFG, pad + inner_w - cfg_w, y - d(2), cfg_w);
    if narrow {
        ShowWindow(ctrls[8], SW_HIDE);
    } else {
        let sx = field_x + preset_w + gap * 2;
        mv(ctrls[8], sx, y + d(4), pad + inner_w - cfg_w - gap - sx, d(20));
        ShowWindow(ctrls[8], SW_SHOW);
    }
    y += row_h + gap;

    let cfg_ctrls = [
        ctrls[0],
        *base,
        ctrls[1],
        *model,
        ctrls[2],
        *key,
        GetDlgItem(hwnd, D_AI_GETKEY),
        GetDlgItem(hwnd, D_AI_TEST),
        GetDlgItem(hwnd, D_AI_SAVE_CFG),
        GetDlgItem(hwnd, D_AI_WORDS),
    ];
    for h in cfg_ctrls {
        ShowWindow(h, if cfg_open { SW_SHOW } else { SW_HIDE });
    }
    if cfg_open {
        let getkey_w = d(84);
        mv(ctrls[0], pad, y + d(4), lbl_w, d(20));
        mv(*base, field_x, y, field_w, row_h);
        y += row_h + gap;
        mv(ctrls[1], pad, y + d(4), lbl_w, d(20));
        mv(*model, field_x, y, field_w, row_h);
        y += row_h + gap;
        mv(ctrls[2], pad, y + d(4), lbl_w, d(20));
        mv(*key, field_x, y, field_w - getkey_w - gap, row_h);
        btn(D_AI_GETKEY, pad + inner_w - getkey_w, y - d(2), getkey_w);
        y += row_h + gap;
        let test_w2 = d(84);
        btn(D_AI_SAVE_CFG, pad + inner_w - save_w, y, save_w);
        btn(D_AI_TEST, pad + inner_w - save_w - gap - test_w2, y, test_w2);
        btn(D_AI_WORDS, pad, y, d(84));
        y += btn_h + gap;
    }
    let _ = test_w;

    let mode_w = d(120);
    mv(ctrls[3], pad, y + d(4), lbl_w, d(20));
    mv(*mode, field_x, y, mode_w, d(200));
    ShowWindow(ctrls[4], SW_HIDE);
    let dev_lbl_x = field_x + mode_w + gap * 2;
    let dev_lbl_w = fit_w(ctrls[9], d(8), d(32));
    mv(ctrls[9], dev_lbl_x, y + d(4), dev_lbl_w, d(20));
    let dev_x = dev_lbl_x + dev_lbl_w + gap;
    mv(ctrls[10], dev_x, y, pad + inner_w - dev_x, d(320));
    y += row_h + gap + d(2);

    // Bottom area: status line (own row when narrow) + action buttons.
    let dock_w = d(62);
    let copy_w = d(64);
    let fill_w = if narrow { d(88) } else { d(96) };
    let note_w = if narrow { d(76) } else { d(84) };
    let bottom_y = ch - pad - btn_h;
    let actions_w = dock_w + note_w + fill_w + copy_w + gap * 3;
    let status_own_row = narrow || inner_w - actions_w - gap < d(120);
    let status_h = d(20);
    let content_bottom = if status_own_row {
        bottom_y - gap - status_h - d(2)
    } else {
        bottom_y - gap
    };

    let send_row = btn_h + gap;
    let out_lbl = d(24);
    let flex = (content_bottom - y - send_row - out_lbl - gap).max(d(120));
    let input_h = (flex * 35 / 100).max(d(60));
    let output_h = (flex - input_h).max(d(60));
    mv(*input, pad, y, inner_w, input_h);
    let y5 = y + input_h + gap;
    let send_w = fit_w(GetDlgItem(hwnd, D_AI_SEND), d(20), if narrow { d(96) } else { d(110) });
    let small = d(52);
    btn(D_AI_SEND, pad + inner_w - send_w, y5, send_w);
    btn(D_AI_CLEAR, pad + inner_w - send_w - gap - small, y5, small);
    btn(D_AI_PASTE, pad + inner_w - send_w - gap * 2 - small * 2, y5, small);
    let safety_w = d(76);
    btn(D_AI_SAFETY, pad + inner_w - send_w - gap * 3 - small * 2 - safety_w, y5, safety_w);
    mv(*counter, pad, y5 + d(5), inner_w - send_w - small * 2 - safety_w - gap * 4, d(20));
    let y6 = y5 + btn_h + gap;
    mv(ctrls[5], pad, y6, inner_w, d(20));
    let y7 = y6 + out_lbl;
    mv(*output, pad, y7, inner_w, output_h.max(content_bottom - y7));

    // Buttons right-aligned; when they do not fit, shrink from the left.
    let mut x = pad + inner_w - copy_w;
    btn(D_AI_COPY, x, bottom_y, copy_w);
    x -= gap + fill_w;
    btn(D_AI_FILL, x, bottom_y, fill_w);
    x -= gap + note_w;
    btn(D_AI_NOTE, x, bottom_y, note_w);
    x -= gap + dock_w;
    btn(D_AI_DOCK, x.max(pad), bottom_y, dock_w);
    if status_own_row {
        mv(*status, pad, bottom_y - gap - status_h, inner_w, status_h);
    } else {
        mv(*status, pad, bottom_y + d(5), inner_w - actions_w - gap, status_h);
    }
    InvalidateRect(hwnd, null(), 1);
}

fn ai_update_counter(dlg: &Dialog) {
    let Kind::Ai { input, counter, .. } = &dlg.kind else {
        return;
    };
    let max = ai_max_chars(dlg.owner);
    let n = get_text(*input).trim().chars().count();
    let warn = if n > max { omnicrt_native::i18n::pick("（超出上限，无法发送）", " (over limit)") } else { "" };
    if omnicrt_native::i18n::is_zh() {
        set_text(*counter, &format!("{n} / {max} 字{warn}"));
    } else {
        set_text(*counter, &format!("{n} / {max} chars{warn}"));
    }
}

fn ai_set_status(dlg: &Dialog, text: &str) {
    if let Kind::Ai { status, .. } = &dlg.kind {
        set_text(*status, text);
    }
}

fn ai_save_config(dlg: &mut Dialog) {
    let Kind::Ai { base, model, key, .. } = &dlg.kind else {
        return;
    };
    let (base_s, model_s, key_s) = (get_text(*base).trim().to_string(), get_text(*model).trim().to_string(), get_text(*key));
    let key_h = *key;
    if !base_s.is_empty() {
        if let Err(e) = omnicrt_native::ai::parse_endpoint(&base_s) {
            ai_set_status(dlg, &e);
            return;
        }
    }
    let mut key_saved = false;
    if let Some(app) = with_app(dlg.owner) {
        app.config.extra.insert("aiBaseUrl".into(), base_s.clone().into());
        app.config.extra.insert("aiModel".into(), model_s.into());
        let k = key_s.trim();
        if !k.is_empty() {
            let Some(slot) = omnicrt_native::ai::key_slot(&base_s) else {
                ai_set_status(dlg, omnicrt_native::i18n::pick("请先填写正确的接口地址，再保存 Key", "Enter a valid endpoint URL before saving the key"));
                return;
            };
            match super::ai_net::protect(k.as_bytes()) {
                Some(c) => {
                    let keys = app
                        .config
                        .extra
                        .entry("aiKeys".to_string())
                        .or_insert_with(|| serde_json::Value::Object(Default::default()));
                    if !keys.is_object() {
                        *keys = serde_json::Value::Object(Default::default());
                    }
                    if let Some(m) = keys.as_object_mut() {
                        m.insert(slot, omnicrt_native::ai::to_hex(&c).into());
                    }
                    key_saved = true;
                }
                None => {
                    ai_set_status(dlg, omnicrt_native::i18n::pick("Key 加密失败，未保存", "Failed to encrypt API key; not saved"));
                    return;
                }
            }
        }
        let _ = app.config.save(&app.config_path);
    }
    if key_saved {
        set_text(key_h, "");
    }
    ai_refresh_key_cue(dlg);
    if key_saved || omnicrt_native::ai::parse_endpoint(&base_s).map(|e| e.is_local()).unwrap_or(false) {
        ai_set_cfg_open(dlg, false);
    }
    ai_set_status(
        dlg,
        if key_saved {
            omnicrt_native::i18n::pick("配置已保存，Key 已用 Windows DPAPI 加密（仅本机本账户可解密）", "Settings saved; key encrypted with Windows DPAPI (current user only)")
        } else {
            omnicrt_native::i18n::pick("配置已保存", "Settings saved")
        },
    );
}

struct AiJob {
    endpoint: omnicrt_native::ai::Endpoint,
    key: String,
    body: String,
    audit_path: std::path::PathBuf,
    audit_head: String,
}

struct AiResult {
    outcome: Result<String, String>,
    test: Option<(String, u128)>,
}

fn ai_send(dlg: &mut Dialog) {
    let device_s = omnicrt_native::ai::clean_device(&get_text(unsafe { GetDlgItem(dlg.hwnd, D_AI_DEVICE) }));
    let (base_s, model_s, key_typed, mode_idx, input_s, busy) = match &dlg.kind {
        Kind::Ai { base, model, key, mode, input, pending, .. } => (
            get_text(*base).trim().to_string(),
            get_text(*model).trim().to_string(),
            get_text(*key).trim().to_string(),
            combo_index(*mode),
            get_text(*input),
            pending.is_some(),
        ),
        _ => return,
    };
    if busy {
        ai_set_status(dlg, omnicrt_native::i18n::pick("上一条请求还在进行中", "A request is already in progress"));
        return;
    }
    let endpoint = match omnicrt_native::ai::parse_endpoint(&base_s) {
        Ok(e) => e,
        Err(e) => {
            ai_set_status(dlg, if base_s.is_empty() { omnicrt_native::i18n::pick("请先填写接口地址", "Enter an endpoint URL first") } else { &e });
            return;
        }
    };
    if model_s.is_empty() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("请先填写模型名称", "Enter a model name first"));
        return;
    }
    let key = if key_typed.is_empty() { ai_saved_key(dlg.owner, &base_s) } else { key_typed };
    if key.is_empty() && !endpoint.is_local() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("远程接口需要 API Key，填好后点「保存配置」", "Remote endpoint requires an API key; enter it and click Save"));
        return;
    }
    let max = ai_max_chars(dlg.owner);
    let mode = AiMode::from_index(mode_idx);
    let words = ai_redact_words(dlg.owner);
    let red = match omnicrt_native::ai::prepare_with(&input_s, max, &words) {
        Ok(r) => r,
        Err(b) => {
            let msg = b.message();
            ai_set_status(dlg, &msg);
            let body = wide_z(&format!(
                "{msg}\n\n{}",
                omnicrt_native::i18n::pick("本次内容不会发送到任何地方。", "Nothing was sent.")
            ));
            let title = wide_z(omnicrt_native::i18n::pick("AI 助手 · 已拦截", "AI Assistant · Blocked"));
            unsafe { MessageBoxW(dlg.hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
            return;
        }
    };
    let mut kinds: Vec<&str> = Vec::new();
    for (p, _) in &red.map {
        let k = p.trim_start_matches('<').split('_').next().unwrap_or("");
        let label = match k {
            "IP" | "IP6" => "IP",
            "MAC" => "MAC",
            "SN" => "SN",
            "EMAIL" => omnicrt_native::i18n::pick("邮箱", "Email"),
            "KW" => omnicrt_native::i18n::pick("自定义词", "Custom word"),
            "ID" => omnicrt_native::i18n::pick("账号/标识", "Account/ID"),
            _ => omnicrt_native::i18n::pick("密码/密钥", "Password/Secret"),
        };
        if !kinds.contains(&label) {
            kinds.push(label);
        }
    }
    let red_summary = if red.count() == 0 {
        omnicrt_native::i18n::pick("未发现敏感字段", "No sensitive fields detected").to_string()
    } else if omnicrt_native::i18n::is_zh() {
        format!("已脱敏 {} 处（{}）", red.count(), kinds.join("、"))
    } else {
        format!("Redacted {} item(s) ({})", red.count(), kinds.join(", "))
    };
    let where_ = format!(
        "{}://{}{}{}",
        if endpoint.https { "https" } else { "http" },
        endpoint.host,
        if (endpoint.https && endpoint.port == 443) || (!endpoint.https && endpoint.port == 80) {
            String::new()
        } else {
            format!(":{}", endpoint.port)
        },
        endpoint.path
    );
    let preview = if omnicrt_native::i18n::is_zh() {
        format!(
            "将发送到：{where_}{}\n数据去向：{}\n模型：{model_s}　模式：{}\n设备：{}\n{red_summary}\n\n———— 实际发出的内容 ————\n{}\n\n确认发送？",
            if endpoint.is_local() { "（本机模型，不出网）" } else { "" },
            omnicrt_native::ai::data_destination(&base_s),
            mode.label(),
            if device_s.is_empty() { "不限".to_string() } else { device_s.clone() },
            red.text
        )
    } else {
        format!(
            "Send to: {where_}{}\nData destination: {}\nModel: {model_s}  Mode: {}\nDevice: {}\n{red_summary}\n\n---- Payload to be sent ----\n{}\n\nSend now?",
            if endpoint.is_local() { " (local, offline)" } else { "" },
            omnicrt_native::ai::data_destination(&base_s),
            mode.label(),
            if device_s.is_empty() { "Any".to_string() } else { device_s.clone() },
            red.text
        )
    };
    let body_w = wide_z(&preview);
    let title_w = wide_z(omnicrt_native::i18n::pick("AI 助手 · 发送前预览", "AI Assistant · Send Preview"));
    let yes = unsafe { MessageBoxW(dlg.hwnd, body_w.as_ptr(), title_w.as_ptr(), MB_YESNO | MB_ICONQUESTION) } == IDYES;
    if !yes {
        ai_set_status(dlg, omnicrt_native::i18n::pick("已取消，未发送任何内容", "Cancelled; nothing was sent"));
        return;
    }
    let audit_path = with_app(dlg.owner)
        .map(|a| a.store.data_dir.join("ai-audit.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("ai-audit.log"));
    let job = AiJob {
        body: omnicrt_native::ai::build_request_body(&model_s, mode, &device_s, &red.text),
        audit_head: format!(
            "[{}] {where_} model={model_s} mode={} redactions={}\n>>> {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            mode.label(),
            red.count(),
            red.text.replace('\n', "\n    ")
        ),
        endpoint,
        key,
        audit_path,
    };
    if let Kind::Ai { pending, last_question, output, .. } = &mut dlg.kind {
        *pending = Some(red.map.clone());
        *last_question = input_s.trim().to_string();
        set_text(*output, "");
    }
    unsafe { EnableWindow(GetDlgItem(dlg.hwnd, D_AI_SEND), 0) };
    ai_set_status(dlg, &if omnicrt_native::i18n::is_zh() { format!("正在请求 {} …", job.endpoint.host) } else { format!("Requesting {} ...", job.endpoint.host) });
    let target = dlg.hwnd as isize;
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let outcome = super::ai_net::post_json(&job.endpoint, &job.key, &job.body)
            .and_then(|(status, body)| omnicrt_native::ai::parse_response(status, &body));
        ai_diag_outcome("request", &outcome, started);
        ai_write_audit(&job.audit_path, &job.audit_head, &outcome);
        drop(job);
        let boxed = Box::into_raw(Box::new(AiResult { outcome, test: None }));
        unsafe {
            let hwnd = target as HWND;
            if IsWindow(hwnd) == 0 || PostMessageW(hwnd, WM_APP_AI_DONE, 0, boxed as isize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}


fn ai_diag_outcome(kind: &str, outcome: &Result<String, String>, started: std::time::Instant) {
    let ms = started.elapsed().as_millis();
    match outcome {
        Ok(_) => omnicrt_native::applog::tools(&format!("ai {kind} ok duration_ms={ms}")),
        Err(e) => {
            let digits = |t: &str| t.chars().take_while(char::is_ascii_digit).take(6).collect::<String>();
            let detail = if let Some(rest) = e.strip_prefix("HTTP ") {
                format!("category=http status={}", digits(rest))
            } else if let Some(rest) = e.split_once("错误码 ").or_else(|| e.split_once("(error ")).map(|x| x.1) {
                let code = digits(rest);
                let category = if code == "12002" { "timeout" } else { "network" };
                format!("category={category} code={code}")
            } else {
                "category=error".to_string()
            };
            omnicrt_native::applog::tools_warn(&format!("ai {kind} failed {detail} duration_ms={ms}"));
        }
    }
}

fn ai_write_audit(path: &std::path::Path, head: &str, outcome: &Result<String, String>) {
    use std::io::Write;
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 1024 * 1024 {
            let _ = std::fs::rename(path, path.with_extension("log.old"));
        }
    }
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let tail = match outcome {
        // Raw answer still carries placeholders, so no real values hit the disk.
        Ok(a) => {
            let short: String = a.chars().take(4000).collect();
            format!("<<< {}\n\n", short.replace('\n', "\n    "))
        }
        Err(e) => format!("!!! {e}\n\n"),
    };
    let _ = f.write_all(head.as_bytes());
    let _ = f.write_all(tail.as_bytes());
}

fn ai_test_connection(dlg: &mut Dialog) {
    let (base_s, model_s, key_typed, busy) = match &dlg.kind {
        Kind::Ai { base, model, key, pending, .. } => (
            get_text(*base).trim().to_string(),
            get_text(*model).trim().to_string(),
            get_text(*key).trim().to_string(),
            pending.is_some(),
        ),
        _ => return,
    };
    if busy {
        ai_set_status(dlg, omnicrt_native::i18n::pick("上一条请求还在进行中", "A request is already in progress"));
        return;
    }
    let endpoint = match omnicrt_native::ai::parse_endpoint(&base_s) {
        Ok(e) => e,
        Err(e) => {
            ai_set_status(dlg, if base_s.is_empty() { omnicrt_native::i18n::pick("请先填写接口地址", "Enter an endpoint URL first") } else { &e });
            return;
        }
    };
    if model_s.is_empty() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("请先填写模型名称", "Enter a model name first"));
        return;
    }
    let key = if key_typed.is_empty() { ai_saved_key(dlg.owner, &base_s) } else { key_typed };
    if key.is_empty() && !endpoint.is_local() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("还没有这个服务商的 Key，填好后再测试", "No API key for this provider yet; enter one before testing"));
        return;
    }
    let audit_path = with_app(dlg.owner)
        .map(|a| a.store.data_dir.join("ai-audit.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("ai-audit.log"));
    let audit_head = format!(
        "[{}] test {}://{}{} model={model_s}\n>>> ping\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        if endpoint.https { "https" } else { "http" },
        endpoint.host,
        endpoint.path
    );
    let body = omnicrt_native::ai::build_test_body(&model_s);
    if let Kind::Ai { pending, .. } = &mut dlg.kind {
        *pending = Some(Vec::new());
    }
    unsafe {
        EnableWindow(GetDlgItem(dlg.hwnd, D_AI_SEND), 0);
        EnableWindow(GetDlgItem(dlg.hwnd, D_AI_TEST), 0);
    }
    ai_set_status(dlg, &if omnicrt_native::i18n::is_zh() { format!("正在测试 {} …（只发送 \"ping\"）", endpoint.host) } else { format!("Testing {} ... (sends only \"ping\")", endpoint.host) });
    let target = dlg.hwnd as isize;
    std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let outcome = super::ai_net::post_json(&endpoint, &key, &body)
            .and_then(|(status, body)| omnicrt_native::ai::parse_response(status, &body));
        let ms = t0.elapsed().as_millis();
        ai_diag_outcome("test", &outcome, t0);
        ai_write_audit(&audit_path, &audit_head, &outcome);
        drop(key);
        let boxed = Box::into_raw(Box::new(AiResult { outcome, test: Some((model_s, ms)) }));
        unsafe {
            let hwnd = target as HWND;
            if IsWindow(hwnd) == 0 || PostMessageW(hwnd, WM_APP_AI_DONE, 0, boxed as isize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

fn ai_on_done(dlg: &mut Dialog, result: AiResult) {
    unsafe {
        EnableWindow(GetDlgItem(dlg.hwnd, D_AI_SEND), 1);
        EnableWindow(GetDlgItem(dlg.hwnd, D_AI_TEST), 1);
    }
    if let Some((model, ms)) = &result.test {
        if let Kind::Ai { pending, .. } = &mut dlg.kind {
            *pending = None;
        }
        let msg = match &result.outcome {
            Ok(_) => if omnicrt_native::i18n::is_zh() { format!("✔ 连接成功 · {model} · {ms} ms") } else { format!("✔ Connected · {model} · {ms} ms") },
            Err(e) => {
                let short: String = e.chars().take(90).collect();
                if omnicrt_native::i18n::is_zh() { format!("✘ 连接失败：{short}") } else { format!("✘ Connection failed: {short}") }
            }
        };
        ai_set_status(dlg, &msg);
        return;
    }
    let Kind::Ai { pending, output, last_answer, .. } = &mut dlg.kind else {
        return;
    };
    let map = pending.take().unwrap_or_default();
    match result.outcome {
        Ok(answer) => {
            let restored = omnicrt_native::ai::restore(&answer, &map);
            set_text(*output, &crlf(&omnicrt_native::ai::render_plain(&restored)));
            *last_answer = restored;
            let n = map.len();
            ai_set_status(
                dlg,
                &if n == 0 {
                    omnicrt_native::i18n::pick("完成", "Done").to_string()
                } else if omnicrt_native::i18n::is_zh() {
                    format!("完成 · 已在本地还原 {n} 处占位符")
                } else {
                    format!("Done · restored {n} placeholder(s) locally")
                },
            );
        }
        Err(e) => {
            set_text(*output, &crlf(&if omnicrt_native::i18n::is_zh() { format!("请求失败：{e}") } else { format!("Request failed: {e}") }));
            last_answer.clear();
            ai_set_status(dlg, omnicrt_native::i18n::pick("请求失败，详情见回答框", "Request failed; see response box"));
        }
    }
}

fn ai_selected_or_all(edit_h: HWND) -> String {
    let full = get_text(edit_h);
    let mut start: u32 = 0;
    let mut end: u32 = 0;
    unsafe {
        SendMessageW(
            edit_h,
            EM_GETSEL,
            (&mut start as *mut u32) as usize,
            (&mut end as *mut u32) as isize,
        );
    }
    if end > start {
        let u: Vec<u16> = full.encode_utf16().collect();
        let s = (start as usize).min(u.len());
        let e = (end as usize).min(u.len());
        if e > s {
            return String::from_utf16_lossy(&u[s..e]);
        }
    }
    full
}

/// Ctrl+V of LF-only text (e.g. copied from the terminal) shows as one line
/// in a Win32 EDIT; convert it to CRLF in place, keeping the caret position.
fn ai_normalize_input_newlines(dlg: &Dialog) {
    let Kind::Ai { input, .. } = &dlg.kind else { return };
    let text = get_text(*input);
    let b = text.as_bytes();
    let lone = b.iter().enumerate().any(|(i, &c)| (c == b'\n' && (i == 0 || b[i - 1] != b'\r')) || (c == b'\r' && b.get(i + 1) != Some(&b'\n')));
    if !lone {
        return;
    }
    let fixed = text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    unsafe {
        let mut caret: u32 = 0;
        SendMessageW(*input, EM_GETSEL, 0, &mut caret as *mut u32 as isize);
        let before: String = String::from_utf16_lossy(&text.encode_utf16().take(caret as usize).collect::<Vec<u16>>());
        let new_caret = before
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n")
            .encode_utf16()
            .count();
        set_text(*input, &fixed);
        SendMessageW(*input, EM_SETSEL, new_caret, new_caret as isize);
        SendMessageW(*input, EM_SCROLLCARET, 0, 0);
    }
}

fn ai_save_device(dlg: &Dialog, from_list: bool) {
    let combo = unsafe { GetDlgItem(dlg.hwnd, D_AI_DEVICE) };
    let raw = if from_list {
        let idx = combo_index(combo);
        omnicrt_native::ai::AI_DEVICES.get(idx).map(|s| s.to_string()).unwrap_or_else(|| get_text(combo))
    } else {
        get_text(combo)
    };
    let dev = omnicrt_native::ai::clean_device(&raw);
    if let Some(app) = with_app(dlg.owner) {
        let prev = app.config.extra.get("aiDevice").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if prev != dev {
            app.config.extra.insert("aiDevice".into(), dev.clone().into());
            let _ = app.config.save(&app.config_path);
            ai_set_status(
                dlg,
                &if dev.is_empty() {
            omnicrt_native::i18n::pick("设备：不限，AI 会给出多家厂商写法", "Device: Any (AI will show multiple vendors)").to_string()
        } else if omnicrt_native::i18n::is_zh() {
            format!("设备已设为：{dev}")
        } else {
            format!("Device set to: {dev}")
        },
            );
        }
    }
}

fn ai_copy(dlg: &Dialog) {
    let Kind::Ai { output, .. } = &dlg.kind else {
        return;
    };
    let text = ai_selected_or_all(*output);
    if text.trim().is_empty() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("还没有回答可复制", "No response to copy yet"));
        return;
    }
    clipboard_set(dlg.hwnd, &text);
    ai_set_status(dlg, omnicrt_native::i18n::pick("已复制到剪贴板", "Copied to clipboard"));
}

fn ai_fill_cmd_bar(dlg: &Dialog) {
    let Kind::Ai { last_answer, .. } = &dlg.kind else {
        return;
    };
    if last_answer.trim().is_empty() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("还没有回答可填入", "No response to fill yet"));
        return;
    }
    let cmds = omnicrt_native::ai::extract_commands(last_answer);
    if let Some(app) = with_app(dlg.owner) {
        set_text(app.cmd_edit, &crlf(&cmds));
        if !app.cmd_bar_visible {
            app.cmd_bar_visible = true;
            app.layout();
            app.sync_term_grid(false);
        }
    }
    ai_set_status(dlg, omnicrt_native::i18n::pick("已填入底部命令框（未发送，核对后自己点 Send）", "Filled command input (not sent; review and click Send)"));
}

fn ai_save_note(dlg: &Dialog) {
    let Kind::Ai { last_answer, last_question, .. } = &dlg.kind else {
        return;
    };
    if last_answer.trim().is_empty() {
        ai_set_status(dlg, omnicrt_native::i18n::pick("还没有回答可保存", "No response to save yet"));
        return;
    }
    let first: String = last_question.lines().next().unwrap_or("").chars().take(30).collect();
    let title = if first.is_empty() { omnicrt_native::i18n::pick("AI 回答", "AI Answer").to_string() } else { format!("AI: {first}") };
    let mut note = NoteEntry::new("AI", title, last_answer.clone());
    note.tags = vec!["AI".into()];
    note.updated_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let saved = with_app(dlg.owner)
        .map(|app| {
            app.store.notes.push(note);
            app.store.save_notes().is_ok()
        })
        .unwrap_or(false);
    let nh = NOTES_HWND.load(Ordering::Relaxed) as HWND;
    if !nh.is_null() && unsafe { IsWindow(nh) } != 0 {
        let p = unsafe { GetWindowLongPtrW(nh, GWLP_USERDATA) } as *mut Dialog;
        if !p.is_null() {
            unsafe {
                populate_note_categories(&*p, None);
                refresh_notes_list(&mut *p, false);
            }
        }
    }
    ai_set_status(dlg, if saved { omnicrt_native::i18n::pick("已存入命令笔记（分类 AI）", "Saved to Command Notes (category: AI)") } else { omnicrt_native::i18n::pick("保存笔记失败", "Failed to save note") });
}


fn open_modeless_hwnds() -> Vec<HWND> {
    [&TFTP_HWND, &CREDS_HWND, &NOTES_HWND, &TOOLS_HWND, &AI_HWND]
        .iter()
        .map(|a| a.load(Ordering::Relaxed) as HWND)
        .filter(|h| !h.is_null() && unsafe { IsWindow(*h) } != 0)
        .collect()
}

/// Swap the shared UI font on every open modeless window. Controls that use
/// their own font (e.g. the notes editor) are left alone.
pub fn reapply_ui_font(old: HFONT, new: HFONT) {
    for hwnd in open_modeless_hwnds() {
        unsafe {
            let mut c = GetWindow(hwnd, GW_CHILD);
            while !c.is_null() {
                let cur = SendMessageW(c, WM_GETFONT, 0, 0) as HFONT;
                if cur.is_null() || cur == old {
                    SendMessageW(c, WM_SETFONT, new as usize, 1);
                }
                c = GetWindow(c, GW_HWNDNEXT);
            }
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
            if !p.is_null() && matches!((*p).kind, Kind::Ai { .. }) {
                layout_ai(&*p);
            }
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }
}

/// Rebuild brushes and control themes of open modeless windows after the
/// app theme changed, so text background and field fill stay in sync.
/// Recreate or relabel any open modeless/docked dialogs after a UI language switch.
pub fn relang_open_dialogs(owner: HWND) {
    unsafe {
        // 1. Notes (floating or docked)
        let nh = NOTES_HWND.load(Ordering::Relaxed) as HWND;
        if !nh.is_null() && IsWindow(nh) != 0 {
            let ptr = GetWindowLongPtrW(nh, GWLP_USERDATA) as *mut Dialog;
            let state = if ptr.is_null() {
                None
            } else {
                let dlg = &*ptr;
                match &dlg.kind {
                    Kind::Notes {
                        filter_combo,
                        tag_filter_combo,
                        search,
                        selected_id,
                        cat_combo,
                        title,
                        tags_edit,
                        content,
                        docked,
                        ..
                    } => {
                        let f = combo_text(*filter_combo);
                        let tf = combo_text(*tag_filter_combo);
                        Some((
                            *docked,
                            NotesSnapshot {
                                filter: if is_all_cat(&f) { notes_all_cat().into() } else { f },
                                tag_filter: if is_all_tag(&tf) { notes_all_tag().into() } else { tf },
                                search: get_text(*search),
                                selected_id: selected_id.clone(),
                                cat: get_text(*cat_combo),
                                title: get_text(*title),
                                tags: get_text(*tags_edit),
                                content: get_text(*content),
                            },
                        ))
                    }
                    _ => None,
                }
            };
            if let Some((docked, snap)) = state {
                NOTES_HWND.store(0, Ordering::Relaxed);
                DestroyWindow(nh);
                open_notes_window(owner, docked, Some(snap));
            }
        }

        // 2. AI Assistant (floating or docked; skip if request is in flight)
        let ah = AI_HWND.load(Ordering::Relaxed) as HWND;
        if !ah.is_null() && IsWindow(ah) != 0 {
            let ptr = GetWindowLongPtrW(ah, GWLP_USERDATA) as *mut Dialog;
            let state = if ptr.is_null() {
                None
            } else {
                let dlg = &*ptr;
                match &dlg.kind {
                    Kind::Ai {
                        base,
                        model,
                        key,
                        mode,
                        input,
                        output,
                        pending,
                        last_question,
                        last_answer,
                        docked,
                        ..
                    } if pending.is_none() => Some((
                        *docked,
                        AiSnapshot {
                            base: get_text(*base),
                            model: get_text(*model),
                            key: get_text(*key),
                            mode: combo_index(*mode),
                            input: get_text(*input),
                            output: get_text(*output),
                            last_question: last_question.clone(),
                            last_answer: last_answer.clone(),
                        },
                    )),
                    _ => None,
                }
            };
            if let Some((docked, snap)) = state {
                AI_HWND.store(0, Ordering::Relaxed);
                DestroyWindow(ah);
                open_ai_window(owner, docked, Some(snap));
            }
        }

        // 3. TFTP server window
        let th = TFTP_HWND.load(Ordering::Relaxed) as HWND;
        if !th.is_null() && IsWindow(th) != 0 {
            let ptr = GetWindowLongPtrW(th, GWLP_USERDATA) as *mut Dialog;
            let saved = if ptr.is_null() {
                None
            } else {
                match &(*ptr).kind {
                    Kind::Tftp { root, port, bind, log, .. } => Some((
                        get_text(*root),
                        get_text(*port),
                        get_text(*bind),
                        get_text(*log),
                    )),
                    _ => None,
                }
            };
            TFTP_HWND.store(0, Ordering::Relaxed);
            DestroyWindow(th);
            tftp(owner);
            let nh = TFTP_HWND.load(Ordering::Relaxed) as HWND;
            if let (Some((d_s, p_s, b_s, l_s)), false) = (saved, nh.is_null()) {
                let np = GetWindowLongPtrW(nh, GWLP_USERDATA) as *mut Dialog;
                if !np.is_null() {
                    if let Kind::Tftp { root, port, bind, log, .. } = &(*np).kind {
                        set_text(*root, &d_s);
                        set_text(*port, &p_s);
                        set_text(*bind, &b_s);
                        set_text(*log, &l_s);
                    }
                }
            }
        }

        // 4. Credentials window
        let ch = CREDS_HWND.load(Ordering::Relaxed) as HWND;
        if !ch.is_null() && IsWindow(ch) != 0 {
            let ptr = GetWindowLongPtrW(ch, GWLP_USERDATA) as *mut Dialog;
            let saved = if ptr.is_null() {
                None
            } else {
                match &(*ptr).kind {
                    Kind::Creds { input, .. } => Some(get_text(*input)),
                    _ => None,
                }
            };
            CREDS_HWND.store(0, Ordering::Relaxed);
            DestroyWindow(ch);
            creds(owner);
            let nh = CREDS_HWND.load(Ordering::Relaxed) as HWND;
            if let (Some(inp), false) = (saved, nh.is_null()) {
                let np = GetWindowLongPtrW(nh, GWLP_USERDATA) as *mut Dialog;
                if !np.is_null() {
                    if let Kind::Creds { input, .. } = &(*np).kind {
                        set_text(*input, &inp);
                    }
                    refresh_creds(&*np);
                }
            }
        }

        // 5. External Tools window
        let eh = TOOLS_HWND.load(Ordering::Relaxed) as HWND;
        if !eh.is_null() && IsWindow(eh) != 0 {
            let ptr = GetWindowLongPtrW(eh, GWLP_USERDATA) as *mut Dialog;
            let saved = if ptr.is_null() {
                None
            } else {
                match &(*ptr).kind {
                    Kind::ExtTools { name, path, args, selected_id, .. } => Some((
                        get_text(*name),
                        get_text(*path),
                        get_text(*args),
                        selected_id.clone(),
                    )),
                    _ => None,
                }
            };
            TOOLS_HWND.store(0, Ordering::Relaxed);
            DestroyWindow(eh);
            ext_tools(owner);
            let nh = TOOLS_HWND.load(Ordering::Relaxed) as HWND;
            if let (Some((nm, pt, ar, sid)), false) = (saved, nh.is_null()) {
                let np = GetWindowLongPtrW(nh, GWLP_USERDATA) as *mut Dialog;
                if !np.is_null() {
                    if let Kind::ExtTools { name, path, args, selected_id, .. } = &mut (*np).kind {
                        set_text(*name, &nm);
                        set_text(*path, &pt);
                        set_text(*args, &ar);
                        *selected_id = sid;
                    }
                }
            }
        }
    }
}

pub fn retheme_open_dialogs() {
    for hwnd in open_modeless_hwnds() {
        unsafe {
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
            if p.is_null() {
                continue;
            }
            drop_dialog_brushes(&mut *p);
            prepare_dialog(&mut *p);
            ai_apply_control_theme(&*p);
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
        }
    }
}

unsafe fn ai_apply_control_theme(dlg: &Dialog) {
    let Some(colors) = dialog_palette(dlg) else { return };
    if let Kind::Ai { mode, input, output, .. } = &dlg.kind {
        apply_control_theme(
            &[*mode, GetDlgItem(dlg.hwnd, D_AI_PRESET), GetDlgItem(dlg.hwnd, D_AI_DEVICE)],
            &[*input, *output],
            colors.dark,
        );
    }
}

/// Open (or focus) the AI panel with `text` in the input box, optionally
/// switching mode and going straight to the send preview.
pub fn ai_with_text(owner: HWND, text: &str, mode: Option<usize>, send: bool) {
    unsafe {
        let mut h = AI_HWND.load(Ordering::Relaxed) as HWND;
        if h.is_null() || IsWindow(h) == 0 {
            ai(owner);
            h = AI_HWND.load(Ordering::Relaxed) as HWND;
            if h.is_null() || IsWindow(h) == 0 {
                return;
            }
        } else if (GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD) == 0 {
            if !restore_minimized_tool(h) {
                ShowWindow(h, SW_RESTORE);
                ShowWindow(h, SW_SHOW);
                SetForegroundWindow(h);
            }
        }
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
        if p.is_null() {
            return;
        }
        let dlg = &mut *p;
        let Kind::Ai { mode: mode_h, input, pending, .. } = &dlg.kind else {
            return;
        };
        if pending.is_some() {
            ai_set_status(dlg, omnicrt_native::i18n::pick("上一条请求还在进行中，稍后再试", "Request in progress; try again shortly"));
            return;
        }
        if let Some(i) = mode {
            SendMessageW(*mode_h, CB_SETCURSEL, i, 0);
        }
        let body = text
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
        set_text(*input, &crlf(body.trim_matches('\n')));
        let input_h = *input;
        SetFocus(input_h);
        SendMessageW(input_h, EM_SETSEL, usize::MAX, -1);
        SendMessageW(input_h, EM_SCROLLCARET, 0, 0);
        ai_update_counter(dlg);
        if send {
            ai_send(dlg);
        } else {
            ai_set_status(dlg, omnicrt_native::i18n::pick("已填入终端选中内容，可在后面补充问题再发送", "Inserted terminal selection; add your question and send"));
        }
    }
}


fn ai_redact_words(owner: HWND) -> Vec<String> {
    with_app(owner)
        .and_then(|a| a.config.extra.get("aiRedactWords").and_then(|v| v.as_array()).cloned())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn ai_show_safety(dlg: &Dialog) {
    let base_s = match &dlg.kind {
        Kind::Ai { base, .. } => get_text(*base).trim().to_string(),
        _ => return,
    };
    let text = omnicrt_native::ai::security_notice(&base_s, ai_redact_words(dlg.owner).len(), ai_max_chars(dlg.owner));
    let body = wide_z(&text);
    let title = wide_z(omnicrt_native::i18n::pick("AI 助手 · 数据安全说明", "AI Assistant · Data Safety"));
    unsafe { MessageBoxW(dlg.hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

fn ai_edit_words(dlg: &mut Dialog) {
    let current = ai_redact_words(dlg.owner);
    let mut picked: Option<String> = None;
    let res_ptr: *mut Option<String> = &mut picked;
    let mut modal = open_dialog(dlg.owner, omnicrt_native::i18n::pick("自定义脱敏词", "Redaction Words"), 420, 400);
    unsafe {
        let hwnd = modal.hwnd;
        wide_label(hwnd, omnicrt_native::i18n::pick("一行一个，也可用逗号分隔，不区分大小写。", "One per line or comma-separated (case-insensitive)."), 12, 10, 390);
        wide_label(hwnd, omnicrt_native::i18n::pick("发送前替换为 <KW_n>，回答回来后在本机还原。", "Replaced with <KW_n> before sending, restored locally."), 12, 30, 390);
        wide_label(hwnd, omnicrt_native::i18n::pick("适合客户名、站点名；英文至少 3 字符，中文至少 2 字。", "For customer/site names; min 3 Latin chars or 2 CJK chars."), 12, 50, 390);
        let edit = child(
            hwnd,
            inst(),
            w!("EDIT"),
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32
                | ES_WANTRETURN as u32,
            0,
        );
        MoveWindow(edit, d(12), d(76), d(380), d(234), 1);
        set_text(edit, &current.join("\r\n"));
        place_button(hwnd, D_OK, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::BtnSave), 240, 322, 72);
        place_button(hwnd, D_CANCEL, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::BtnCancel), 320, 322, 72);
        apply_font(modal.owner, hwnd);
        modal.kind = Kind::AiWords { edit, result: res_ptr };
        SetFocus(edit);
    }
    pump(dlg.owner, &mut modal);
    unsafe {
        SetForegroundWindow(dlg.hwnd);
    }
    let Some(text) = picked else {
        return;
    };
    let (words, short) = omnicrt_native::ai::parse_redact_words(&text);
    let n = words.len();
    if let Some(app) = with_app(dlg.owner) {
        app.config.extra.insert("aiRedactWords".into(), words.into());
        let _ = app.config.save(&app.config_path);
    }
    let mut msg = if omnicrt_native::i18n::is_zh() { format!("已保存 {n} 个脱敏词") } else { format!("Saved {n} redaction word(s)") };
    if short > 0 {
        if omnicrt_native::i18n::is_zh() {
            msg.push_str(&format!("，忽略 {short} 个过短的词"));
        } else {
            msg.push_str(&format!(", ignored {short} too-short"));
        }
    }
    if n >= omnicrt_native::ai::MAX_REDACT_WORDS {
        if omnicrt_native::i18n::is_zh() {
            msg.push_str(&format!("（最多 {} 个）", omnicrt_native::ai::MAX_REDACT_WORDS));
        } else {
            msg.push_str(&format!(" (max {})", omnicrt_native::ai::MAX_REDACT_WORDS));
        }
    }
    ai_set_status(dlg, &msg);
}


unsafe fn build_mac_vault(hwnd: HWND, dlg: &mut Dialog) {
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let cw = (rc.right - rc.left).max(d(650));
    let ch = (rc.bottom - rc.top).max(d(410));
    let pad = d(12);
    let gap = d(8);
    let inner_w = cw - pad * 2;
    let row_h = d(24);
    let cb_px = d(DIALOG_CHECKBOX_PX);

    // Row 0: active tab connection / MAC / capture status
    let conn = child(
        hwnd,
        inst(),
        w!("STATIC"),
        "",
        WS_CHILD | WS_VISIBLE,
        D_MV_CONN,
    );
    MoveWindow(conn, pad, pad, inner_w, d(72), 1);

    // Row 1: Search box + Auto-save/fill toggle
    let y0 = pad + d(72) + gap;
    let lbl_search = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("搜索", "Search"), WS_CHILD | WS_VISIBLE, 0);
    let search = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_MV_SEARCH,
    );
    set_cue_banner(search, omnicrt_native::i18n::pick("按 MAC、用户名、端口或备注筛选", "Filter by MAC, username, port, or note"));
    let auto_chk = child(
        hwnd,
        inst(),
        w!("BUTTON"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        D_MV_AUTO,
    );
    super::chrome::subclass_button(auto_chk);
    let auto_lbl = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("自动保存并填充 (Telnet 23/26)", "Auto-save and fill (Telnet 23/26)"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    let auto_lbl_w = d(205);
    let search_lbl_w = fit_w(lbl_search, d(8), d(34));
    let search_w = (inner_w - search_lbl_w - gap - cb_px - d(6) - auto_lbl_w - d(12)).max(d(180));
    MoveWindow(lbl_search, pad, y0 + d(4), search_lbl_w, d(18), 1);
    MoveWindow(search, pad + search_lbl_w + gap, y0, search_w, row_h, 1);
    let auto_x = pad + inner_w - auto_lbl_w - d(6) - cb_px;
    MoveWindow(auto_chk, auto_x, y0 + (row_h - cb_px) / 2, cb_px, cb_px, 1);
    MoveWindow(auto_lbl, auto_x + cb_px + d(6), y0 + d(4), auto_lbl_w, d(18), 1);

    let auto_on = with_app(dlg.owner)
        .map(|a| a.onu_vault_enabled())
        .unwrap_or(true);
    put_check(dlg, D_MV_AUTO, auto_on);

    // Row 2: Record list
    let list_y = y0 + row_h + gap;
    let list_h = d(146);
    let list = child(
        hwnd,
        inst(),
        w!("LISTBOX"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | WS_VSCROLL
            | LBS_NOTIFY as u32
            | LBS_NOINTEGRALHEIGHT as u32,
        D_MV_LIST,
    );
    MoveWindow(list, pad, list_y, inner_w, list_h, 1);

    // Row 3: Action buttons + Show plaintext toggle
    let btn_y = list_y + list_h + gap;
    let btn_h = d(26);
    place_button(hwnd, D_MV_NEW, omnicrt_native::i18n::pick("+ 新增", "+ New"), 0, 0, 74);
    place_button(hwnd, D_MV_DEL, omnicrt_native::i18n::pick("删除", "Delete"), 0, 0, 62);
    place_button(hwnd, D_MV_COPY_L1, omnicrt_native::i18n::pick("复制一级密码", "Copy L1 Pass"), 0, 0, 104);
    place_button(hwnd, D_MV_COPY_L2, omnicrt_native::i18n::pick("复制二级密码", "Copy L2 Pass"), 0, 0, 104);
    MoveWindow(GetDlgItem(hwnd, D_MV_NEW), pad, btn_y, d(74), btn_h, 1);
    MoveWindow(GetDlgItem(hwnd, D_MV_DEL), pad + d(82), btn_y, d(62), btn_h, 1);
    MoveWindow(GetDlgItem(hwnd, D_MV_COPY_L1), pad + d(152), btn_y, d(104), btn_h, 1);
    MoveWindow(GetDlgItem(hwnd, D_MV_COPY_L2), pad + d(264), btn_y, d(104), btn_h, 1);
    place_button(hwnd, D_MV_IMPORT, omnicrt_native::i18n::pick("导入…", "Import..."), 0, 0, 72);
    place_button(hwnd, D_MV_EXPORT, omnicrt_native::i18n::pick("导出…", "Export..."), 0, 0, 72);
    MoveWindow(GetDlgItem(hwnd, D_MV_IMPORT), pad + d(376), btn_y, d(72), btn_h, 1);
    MoveWindow(GetDlgItem(hwnd, D_MV_EXPORT), pad + d(456), btn_y, d(72), btn_h, 1);

    let show_chk = child(
        hwnd,
        inst(),
        w!("BUTTON"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        D_MV_SHOW_PW,
    );
    super::chrome::subclass_button(show_chk);
    let show_lbl = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("显示明文密码", "Show passwords"), WS_CHILD | WS_VISIBLE, 0);
    let show_lbl_w = d(96);
    let show_x = pad + inner_w - show_lbl_w - d(6) - cb_px;
    MoveWindow(show_chk, show_x, btn_y + (btn_h - cb_px) / 2, cb_px, cb_px, 1);
    MoveWindow(show_lbl, show_x + cb_px + d(6), btn_y + d(5), show_lbl_w, d(18), 1);
    put_check(dlg, D_MV_SHOW_PW, false);

    // Row 4: MAC + Port + Username
    let y1 = btn_y + btn_h + d(10);
    let lbl_w = d(68);
    let lbl_mac = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("MAC 地址", "MAC"), WS_CHILD | WS_VISIBLE, 0);
    let mac = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_MV_MAC,
    );
    set_cue_banner(mac, "00:11:22:AA:BB:CC");
    let lbl_port = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("端口", "Port"), WS_CHILD | WS_VISIBLE, 0);
    let port = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "23",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_MV_PORT,
    );
    let lbl_user = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("用户名", "User"), WS_CHILD | WS_VISIBLE, 0);
    let user = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_MV_USER,
    );
    let mac_w = d(190);
    let port_lbl_w = d(36);
    let port_w = d(62);
    let user_lbl_w = d(48);
    let mut x = pad;
    MoveWindow(lbl_mac, x, y1 + d(4), lbl_w, d(18), 1);
    x += lbl_w + d(6);
    MoveWindow(mac, x, y1, mac_w, row_h, 1);
    x += mac_w + d(12);
    MoveWindow(lbl_port, x, y1 + d(4), port_lbl_w, d(18), 1);
    x += port_lbl_w + d(6);
    MoveWindow(port, x, y1, port_w, row_h, 1);
    x += port_w + d(12);
    MoveWindow(lbl_user, x, y1 + d(4), user_lbl_w, d(18), 1);
    x += user_lbl_w + d(6);
    MoveWindow(user, x, y1, (pad + inner_w - x).max(d(80)), row_h, 1);

    // Row 5: L1 Password + L2 Password (both masked by default)
    let y2 = y1 + row_h + gap;
    let lbl_pw1 = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("一级密码", "L1 Pass"), WS_CHILD | WS_VISIBLE, 0);
    let pw1 = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | ES_AUTOHSCROLL as u32
            | ES_PASSWORD as u32,
        D_MV_PW1,
    );
    let lbl_pw2 = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("二级密码", "L2 Pass"), WS_CHILD | WS_VISIBLE, 0);
    let pw2 = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_BORDER
            | ES_AUTOHSCROLL as u32
            | ES_PASSWORD as u32,
        D_MV_PW2,
    );
    set_cue_banner(pw2, omnicrt_native::i18n::pick("可选，en / enable 密码", "Optional, en / enable password"));
    let half_w = (inner_w - d(12)) / 2;
    let pw1_w = (half_w - lbl_w - d(6)).max(d(100));
    MoveWindow(lbl_pw1, pad, y2 + d(4), lbl_w, d(18), 1);
    MoveWindow(pw1, pad + lbl_w + d(6), y2, pw1_w, row_h, 1);
    let rx = pad + half_w + d(12);
    MoveWindow(lbl_pw2, rx, y2 + d(4), lbl_w, d(18), 1);
    MoveWindow(pw2, rx + lbl_w + d(6), y2, (pad + inner_w - (rx + lbl_w + d(6))).max(d(100)), row_h, 1);

    // Per-record automatic input, saved together with the record.
    let auto_y = y2 + row_h + gap;
    for (id, label, x) in [
        (D_MV_AUTO_LOGIN, omnicrt_native::i18n::pick("自动登录", "Auto-login"), pad + lbl_w + d(6)),
        (D_MV_AUTO_ENABLE, omnicrt_native::i18n::pick("自动提权", "Auto-enable"), rx + lbl_w + d(6)),
    ] {
        let chk = child(
            hwnd,
            inst(),
            w!("BUTTON"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            id,
        );
        super::chrome::subclass_button(chk);
        let lbl = child(hwnd, inst(), w!("STATIC"), label, WS_CHILD | WS_VISIBLE, 0);
        MoveWindow(chk, x, auto_y, cb_px, cb_px, 1);
        MoveWindow(lbl, x + cb_px + d(6), auto_y + d(3), d(100), d(18), 1);
        put_check(dlg, id, true);
    }

    // Row 6: Note
    let y3 = auto_y + cb_px + gap;
    let lbl_note = child(hwnd, inst(), w!("STATIC"), omnicrt_native::i18n::pick("备注", "Note"), WS_CHILD | WS_VISIBLE, 0);
    let note = child(
        hwnd,
        inst(),
        w!("EDIT"),
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        D_MV_NOTE,
    );
    set_cue_banner(note, omnicrt_native::i18n::pick("可选，设备型号或备注", "Optional, device model or note"));
    MoveWindow(lbl_note, pad, y3 + d(4), lbl_w, d(18), 1);
    MoveWindow(note, pad + lbl_w + d(6), y3, inner_w - lbl_w - d(6), row_h, 1);

    // Row 7: Vault file hint
    let y4 = y3 + row_h + gap;
    let path_hint = with_app(dlg.owner)
        .map(|a| format!("{}{}", omnicrt_native::i18n::pick("DPAPI 本机用户加密存储：", "DPAPI encrypted (current user): "), a.vault_path().display()))
        .unwrap_or_default();
    let lbl_path = child(hwnd, inst(), w!("STATIC"), &path_hint, WS_CHILD | WS_VISIBLE, 0);
    MoveWindow(lbl_path, pad, y4, inner_w, d(18), 1);

    // Bottom Row: Status + Save + Close
    let bottom_y = ch - pad - d(28);
    let save_w = d(80);
    let close_w = d(76);
    let status = child(
        hwnd,
        inst(),
        w!("STATIC"),
        omnicrt_native::i18n::pick("选择记录可编辑、复制或删除；点「+ 新增」手动录入", "Select a record to edit, copy, or delete; click + New to add"),
        WS_CHILD | WS_VISIBLE,
        0,
    );
    place_button(hwnd, D_MV_SAVE, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::BtnSave), 0, 0, 80);
    place_button(hwnd, D_CANCEL, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::BtnClose), 0, 0, 76);
    MoveWindow(status, pad, bottom_y + d(5), inner_w - save_w - close_w - gap * 2, d(20), 1);
    MoveWindow(GetDlgItem(hwnd, D_MV_SAVE), pad + inner_w - save_w - close_w - gap, bottom_y, save_w, d(28), 1);
    MoveWindow(GetDlgItem(hwnd, D_CANCEL), pad + inner_w - close_w, bottom_y, close_w, d(28), 1);

    apply_font(dlg.owner, hwnd);
    if let Some(colors) = dialog_palette(dlg) {
        let theme_w = wide_z(if colors.dark { "DarkMode_Explorer" } else { "Explorer" });
        let _ = SetWindowTheme(list, theme_w.as_ptr(), null());
    }

    dlg.kind = Kind::MacVault {
        search,
        list,
        mac,
        port,
        user,
        pw1,
        pw2,
        note,
        status,
        shown_keys: Vec::new(),
        selected_key: None,
        broken: false,
    };
    refresh_mac_vault_list(dlg, true);
    mac_vault_show_tab_status(dlg, conn, true);
}

/// Show the active tab's connection, MAC lookup and capture status. On open,
/// preselect the record for that tab's device, or prefill MAC and port.
fn mac_vault_show_tab_status(dlg: &mut Dialog, conn: HWND, preselect: bool) {
    let Some((text, device)) = with_app(dlg.owner).map(|a| a.mac_vault_tab_status()) else {
        return;
    };
    set_text(conn, &text);
    if !preselect {
        return;
    }
    let Some((mac, port)) = device else {
        return;
    };
    let exists = with_app(dlg.owner)
        .and_then(|a| a.vault_records_search("").ok())
        .is_some_and(|v| v.iter().any(|r| r.mac == mac && r.port == port));
    let Kind::MacVault {
        search,
        list,
        mac: mac_ed,
        port: port_ed,
        user,
        pw1,
        pw2,
        note,
        status,
        shown_keys,
        selected_key,
        broken,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    if *broken {
        return;
    }
    if exists {
        if !shown_keys.contains(&(mac.clone(), port)) {
            set_text(*search, "");
            *selected_key = Some((mac.clone(), port));
            refresh_mac_vault_list(dlg, true);
            return;
        }
        let status = *status;
        if let Some(i) = shown_keys.iter().position(|k| *k == (mac.clone(), port)) {
            unsafe {
                SendMessageW(*list, LB_SETCURSEL, i, 0);
            }
            load_selected_mac_vault(dlg);
        }
        set_text(status, &if omnicrt_native::i18n::is_zh() { format!("已选中当前连接设备 {}（端口 {}）的记录", mac, port) } else { format!("Selected record for active device {} (port {})", mac, port) });
    } else {
        *selected_key = None;
        unsafe {
            SendMessageW(*list, LB_SETCURSEL, usize::MAX, 0);
        }
        set_text(*mac_ed, &mac);
        set_text(*port_ed, &port.to_string());
        set_text(*user, "");
        set_text(*pw1, "");
        set_text(*pw2, "");
        set_text(*note, "");
        set_text(
            *status,
            &if omnicrt_native::i18n::is_zh() { format!("当前连接设备 {}（端口 {}）还没有记录，可手动填写后保存", mac, port) } else { format!("No record yet for active device {} (port {}); fill in and Save", mac, port) },
        );
        set_mac_vault_auto(dlg, true, true);
    }
}

fn mac_vault_transfer(dlg: &mut Dialog, export: bool) {
    let result = with_app(dlg.owner).and_then(|app| {
        if export {
            super::macvault_ui::export_vault(app, dlg.hwnd)
        } else {
            super::macvault_ui::import_vault(app, dlg.hwnd)
        }
    });
    let Some(msg) = result else {
        return;
    };
    if !export {
        refresh_mac_vault_list(dlg, true);
    }
    if let Kind::MacVault { status, broken, .. } = &dlg.kind {
        if !*broken || export {
            set_text(*status, &msg);
        }
    }
}

fn refresh_mac_vault_list(dlg: &mut Dialog, sync_editor: bool) {
    let Kind::MacVault {
        search,
        list,
        status,
        shown_keys,
        selected_key,
        broken,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    let query = get_text(*search);
    let result = with_app(dlg.owner)
        .map(|a| a.vault_records_search(&query))
        .unwrap_or_else(|| Ok(Vec::new()));

    unsafe {
        SendMessageW(*list, LB_RESETCONTENT, 0, 0);
    }
    shown_keys.clear();

    match result {
        Ok(records) => {
            *broken = false;
            let mut select_idx: Option<usize> = None;
            for (idx, rec) in records.iter().enumerate() {
                let row = wide_z(&super::macvault_ui::format_record_row(rec));
                unsafe {
                    SendMessageW(*list, LB_ADDSTRING, 0, row.as_ptr() as LPARAM);
                }
                let key = (rec.mac.clone(), rec.port);
                if selected_key.as_ref() == Some(&key) {
                    select_idx = Some(idx);
                }
                shown_keys.push(key);
            }
            if select_idx.is_none() && !records.is_empty() && sync_editor {
                select_idx = Some(0);
            }
            if let Some(i) = select_idx {
                unsafe {
                    SendMessageW(*list, LB_SETCURSEL, i, 0);
                }
                if sync_editor {
                    load_selected_mac_vault(dlg);
                }
            } else if sync_editor {
                *selected_key = None;
            }
        }
        Err(err) => {
            *broken = true;
            set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("密码库损坏或无法解密（原文件已保留）：{err}") } else { format!("Vault corrupted or unreadable (file kept): {err}") });
            unsafe {
                EnableWindow(GetDlgItem(dlg.hwnd, D_MV_SAVE), 0);
                EnableWindow(GetDlgItem(dlg.hwnd, D_MV_DEL), 0);
            }
        }
    }
}

fn load_selected_mac_vault(dlg: &mut Dialog) {
    let Kind::MacVault {
        list,
        mac,
        port,
        user,
        pw1,
        pw2,
        note,
        shown_keys,
        selected_key,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    let idx = unsafe { SendMessageW(*list, LB_GETCURSEL, 0, 0) };
    if idx < 0 || (idx as usize) >= shown_keys.len() {
        return;
    }
    let key = shown_keys[idx as usize].clone();
    let rec = with_app(dlg.owner).and_then(|a| {
        a.vault_records_search("")
            .ok()
            .and_then(|v| v.into_iter().find(|r| r.mac == key.0 && r.port == key.1))
    });
    if let Some(r) = rec {
        set_text(*mac, &r.mac);
        set_text(*port, &r.port.to_string());
        set_text(*user, &r.username);
        set_text(*pw1, r.password.expose());
        set_text(
            *pw2,
            r.enable_password
                .as_ref()
                .map(|s| s.expose())
                .unwrap_or(""),
        );
        set_text(*note, r.note.as_deref().unwrap_or(""));
        *selected_key = Some(key);
        set_mac_vault_auto(dlg, r.auto_login, r.auto_enable);
    }
}

fn set_mac_vault_auto(dlg: &mut Dialog, auto_login: bool, auto_enable: bool) {
    for (id, on) in [(D_MV_AUTO_LOGIN, auto_login), (D_MV_AUTO_ENABLE, auto_enable)] {
        put_check(dlg, id, on);
        unsafe {
            let h = GetDlgItem(dlg.hwnd, id);
            if !h.is_null() {
                InvalidateRect(h, null(), 1);
            }
        }
    }
}

fn mac_vault_new(dlg: &mut Dialog) {
    let Kind::MacVault {
        list,
        mac,
        port,
        user,
        pw1,
        pw2,
        note,
        status,
        selected_key,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    *selected_key = None;
    unsafe {
        SendMessageW(*list, LB_SETCURSEL, usize::MAX, 0);
    }
    set_text(*mac, "");
    set_text(*port, "23");
    set_text(*user, "");
    set_text(*pw1, "");
    set_text(*pw2, "");
    set_text(*note, "");
    set_text(*status, omnicrt_native::i18n::pick("请输入 MAC、端口、用户名和密码后点「保存」", "Enter MAC, port, username, and password, then click Save"));
    unsafe {
        SetFocus(*mac);
    }
    set_mac_vault_auto(dlg, true, true);
}

fn mac_vault_save(dlg: &mut Dialog) {
    let auto_login = check_on(dlg, D_MV_AUTO_LOGIN);
    let auto_enable = check_on(dlg, D_MV_AUTO_ENABLE);
    let Kind::MacVault {
        mac,
        port,
        user,
        pw1,
        pw2,
        note,
        status,
        selected_key,
        broken,
        ..
    } = &mut dlg.kind
    else {
        return;
    };
    if *broken {
        return;
    }
    let mac_raw = get_text(*mac);
    let port_raw = get_text(*port);
    let user_raw = get_text(*user);
    let pw1_raw = get_text(*pw1);
    let pw2_raw = get_text(*pw2);
    let note_raw = get_text(*note);

    let Ok(port_num) = port_raw.trim().parse::<u16>() else {
        set_text(*status, omnicrt_native::i18n::pick("端口必须是 1~65535 的数字", "Port must be a number between 1 and 65535"));
        return;
    };
    if port_num == 0 {
        set_text(*status, omnicrt_native::i18n::pick("端口必须是 1~65535 的数字", "Port must be a number between 1 and 65535"));
        return;
    }
    let Ok(mut rec) = omnicrt_native::macvault::Record::new(
        mac_raw.trim(),
        port_num,
        user_raw.trim(),
        pw1_raw.as_str(),
    ) else {
        set_text(*status, omnicrt_native::i18n::pick("请填写合法的 MAC 地址、用户名和一级密码", "Enter a valid MAC address, username, and L1 password"));
        return;
    };
    if !pw2_raw.is_empty() {
        rec.enable_password = Some(omnicrt_native::macvault::Secret::new(pw2_raw));
    }
    rec.auto_login = auto_login;
    rec.auto_enable = auto_enable;
    let note_trim = note_raw.trim();
    if !note_trim.is_empty() {
        rec.note = Some(note_trim.to_string());
    }
    let old_key = selected_key.clone();
    let new_key = (rec.mac.clone(), rec.port);
    let res = with_app(dlg.owner)
        .map(|a| a.vault_upsert_record(old_key, rec))
        .unwrap_or_else(|| Err(omnicrt_native::i18n::pick("无法访问主窗口", "Cannot access main window").into()));
    match res {
        Ok(()) => {
            *selected_key = Some(new_key.clone());
            set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("已保存 {}（端口 {}）", new_key.0, new_key.1) } else { format!("Saved {} (port {})", new_key.0, new_key.1) });
            refresh_mac_vault_list(dlg, true);
        }
        Err(e) => {
            set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("保存失败：{e}") } else { format!("Save failed: {e}") });
        }
    }
}

fn mac_vault_delete(dlg: &mut Dialog) {
    let (key, status_hwnd, broken) = match &dlg.kind {
        Kind::MacVault {
            selected_key,
            status,
            broken,
            ..
        } => (selected_key.clone(), *status, *broken),
        _ => return,
    };
    if broken {
        return;
    }
    let Some((mac, port)) = key else {
        set_text(status_hwnd, omnicrt_native::i18n::pick("请先在列表中选择一条记录", "Select a record in the list first"));
        return;
    };
    let msg = if omnicrt_native::i18n::is_zh() { format!("确定删除 {}（端口 {}）的密码记录？", mac, port) } else { format!("Delete password record for {} (port {})?", mac, port) };
    if !confirm(dlg.hwnd, &msg) {
        return;
    }
    let res = with_app(dlg.owner)
        .map(|a| a.vault_delete_record(&mac, port))
        .unwrap_or_else(|| Err(omnicrt_native::i18n::pick("无法访问主窗口", "Cannot access main window").into()));
    match res {
        Ok(()) => {
            if let Kind::MacVault {
                mac: m_ed,
                port: p_ed,
                user,
                pw1,
                pw2,
                note,
                selected_key,
                ..
            } = &mut dlg.kind
            {
                *selected_key = None;
                set_text(*m_ed, "");
                set_text(*p_ed, "23");
                set_text(*user, "");
                set_text(*pw1, "");
                set_text(*pw2, "");
                set_text(*note, "");
            }
            set_text(status_hwnd, &if omnicrt_native::i18n::is_zh() { format!("已删除 {}（端口 {}）", mac, port) } else { format!("Deleted {} (port {})", mac, port) });
            refresh_mac_vault_list(dlg, true);
        }
        Err(e) => {
            set_text(status_hwnd, &if omnicrt_native::i18n::is_zh() { format!("删除失败：{e}") } else { format!("Delete failed: {e}") });
        }
    }
}

fn mac_vault_copy(dlg: &Dialog, enable_pw: bool) {
    let Kind::MacVault {
        pw1, pw2, status, ..
    } = &dlg.kind
    else {
        return;
    };
    let (ctrl, label) = if enable_pw {
        (*pw2, omnicrt_native::i18n::pick("二级密码", "L2 password"))
    } else {
        (*pw1, omnicrt_native::i18n::pick("一级密码", "L1 password"))
    };
    let val = get_text(ctrl);
    if val.is_empty() {
        set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("{label}为空") } else { format!("{label} is empty") });
    } else {
        clipboard_set(dlg.hwnd, &val);
        set_text(*status, &if omnicrt_native::i18n::is_zh() { format!("已复制{label}到剪贴板") } else { format!("Copied {label} to clipboard") });
    }
}

fn mac_vault_toggle_auto(dlg: &Dialog, on: bool) {
    if let Some(app) = with_app(dlg.owner) {
        app.set_onu_vault_enabled(on);
    }
    if let Kind::MacVault { status, .. } = &dlg.kind {
        set_text(
            *status,
            if on {
                omnicrt_native::i18n::pick("已开启自动保存并填充（下次连接生效）", "Auto-save and fill enabled (effective on next connect)")
            } else {
                omnicrt_native::i18n::pick("已关闭自动保存并填充（已保存记录保留）", "Auto-save and fill disabled (saved records kept)")
            },
        );
    }
}

fn mac_vault_toggle_show_pw(dlg: &Dialog, show: bool) {
    let Kind::MacVault { pw1, pw2, .. } = &dlg.kind else {
        return;
    };
    let ch: usize = if show { 0 } else { 0x25CF };
    unsafe {
        SendMessageW(*pw1, EM_SETPASSWORDCHAR, ch, 0);
        SendMessageW(*pw2, EM_SETPASSWORDCHAR, ch, 0);
        InvalidateRect(*pw1, null(), 1);
        InvalidateRect(*pw2, null(), 1);
    }
}