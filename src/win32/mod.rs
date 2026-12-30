//! Native Win32 + GDI shell. Text is drawn with `CreateFontW`, so Windows
//! serves glyphs from the shared font cache. No font file is read into this
//! process, and the window never creates an OpenGL or Direct3D device.

mod ai_net;
mod chrome;
mod cmdtree;
mod dialogs;
mod keys;
mod macvault_ui;
mod panes_ui;
mod term;

use omnicrt_native::backend::{Backend, BackendCmd, BackendEvt, ConnStatus};
use omnicrt_native::cmdmgr::{
    find_node, flatten_filtered, move_node, paste_node, prepare_send_steps, remove_node,
    target_folder_for_selection, CommandAction, CommandNode, DropTarget, FlatRow,
};
use omnicrt_native::config::{find_config_path, AppConfig};
use omnicrt_native::data::{SessionConfig, Store};
use omnicrt_native::panes::{compute_layout, CmdPanePos, LayoutInput, LayoutRect, PaneConfig, PaneId, PaneLayout};
use omnicrt_native::sidebar::{build_sidebar, is_virtual_folder, SidebarNode};
use omnicrt_native::tftp::{TftpServer, TftpSettings};
use omnicrt_native::theme::{theme_by_id, THEMES};
use omnicrt_native::unescape::{parse_hex, unescape_steps, SendStep};
use std::mem::{size_of, zeroed};
use std::num::NonZeroU16;
use std::ptr::{null, null_mut};
use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TIMER_ID: usize = 1;
const CF_UNICODETEXT: u32 = 13;

const ID_QUICK: i32 = 1001;
const ID_RECONNECT: i32 = 1002;
const ID_DISCONNECT: i32 = 1003;
const ID_LOG: i32 = 1004;
const ID_TS: i32 = 1005;
const ID_SCRIPT: i32 = 1006;
const ID_DATA: i32 = 1007;
const ID_SIDEBAR: i32 = 1008;
const ID_ADD_SESSION: i32 = 1009;
const ID_EDIT: i32 = 1010;
const ID_DELETE: i32 = 1011;
const ID_ADD_FOLDER: i32 = 1012;
const ID_BTN_ADD: i32 = 1013;
const ID_BTN_EDIT: i32 = 1014;
const ID_BTN_DEL: i32 = 1015;
const ID_EXIT: i32 = 1016;
const ID_MENU: i32 = 1017;
const ID_TFTP: i32 = 1018;
const ID_CREDS: i32 = 1019;
const ID_CMD_SEND: i32 = 1020;
const ID_CMD_CLEAR: i32 = 1021;
const ID_CMD_TOGGLE: i32 = 1022;
const ID_NOTES: i32 = 1023;
const ID_TOOLS: i32 = 1024;
const ID_TOOLS_MANAGE: i32 = 1025;
const ID_AI: i32 = 1026;
const ID_MACVAULT: i32 = 1027;
const ID_MACVAULT_TOGGLE: i32 = 1028;
const ID_EXT_TOOL_BASE: i32 = 4200;
pub(super) const ID_TERM_COPY: i32 = 4101;
pub(super) const ID_TERM_AI_PARSE: i32 = 4102;
pub(super) const ID_TERM_AI_FILL: i32 = 4103;
pub(super) const ID_TERM_PASTE: i32 = 4104;
const MENU_SEPARATOR: usize = usize::MAX;
const ID_THEME: i32 = 1100;
const ID_GROUP: i32 = 1101;
const ID_SEARCH: i32 = 1102;
const ID_TREE: i32 = 1103;
const ID_BTN_BASE: i32 = 2000;
const ID_BTN_PICK_EDIT: i32 = 3000;
const ID_BTN_PICK_DEL: i32 = 3500;
const ID_CTX_EDIT: i32 = 4101;
const ID_CTX_DEL: i32 = 4102;
const ID_CTX_RUN: i32 = 4103;
const ID_VIEW_CMD_MGR: i32 = 1230;
pub(super) const ID_SESS_PIN: i32 = 1231;
pub(super) const ID_CMD_PIN: i32 = 1232;
const ID_CMD_POS_BESIDE: i32 = 1233;
const ID_CMD_POS_BELOW: i32 = 1234;
const ID_CMD_POS_RIGHT: i32 = 1235;
const ID_SESS_FLYOUT: i32 = 1236;
const ID_CMD_FLYOUT: i32 = 1237;
const ID_CM_SEND: i32 = 1210;
const ID_CM_NEW: i32 = 1211;
const ID_CM_CUT: i32 = 1212;
const ID_CM_COPY: i32 = 1213;
const ID_CM_PASTE: i32 = 1214;
const ID_CM_DEL: i32 = 1215;
const ID_CM_PROPS: i32 = 1216;
const ID_CM_RENAME: i32 = 1217;
const ID_CM_FILTER: i32 = 1220;
const ID_CM_TREE: i32 = 1221;
const ID_CM_CTX_SEND: i32 = 4501;
const ID_CM_CTX_SEND_ALL: i32 = 4502;
const ID_CM_CTX_NEW_CMD: i32 = 4503;
const ID_CM_CTX_NEW_FOLDER: i32 = 4504;
const ID_CM_CTX_CUT: i32 = 4505;
const ID_CM_CTX_COPY: i32 = 4506;
const ID_CM_CTX_PASTE: i32 = 4507;
const ID_CM_CTX_DEL: i32 = 4508;
const ID_CM_CTX_RENAME: i32 = 4509;
const ID_CM_CTX_PROPS: i32 = 4510;
const ID_CM_CTX_COPY_CONTENT: i32 = 4511;
const ID_CM_CTX_FILL_CMD: i32 = 4512;
const WM_APP_FOCUS_TERM: u32 = WM_APP + 20;
const WM_APP_MACVAULT_ARP: u32 = WM_APP + 60;
const WM_APP_MACVAULT_ASK: u32 = WM_APP + 61;

#[derive(Clone)]
struct CmdClipboard {
    node: CommandNode,
    is_cut: bool,
}
#[derive(Clone)]
enum TreeRef {
    Folder(String),
    Session(String),
}

pub(super) struct Tab {
    id: u64,
    title: String,
    session: SessionConfig,
    status: ConnStatus,
    status_msg: String,
    parser: vt100::Parser,
    logging: bool,
    log_path: String,
    timestamps: bool,
    stamps: omnicrt_native::linestamps::LineStamps,
    scrollback_cap: usize,
    font_size: f32,
    theme: String,
    cursor_style: String,
    cursor_blink: bool,
    cols: u16,
    rows: u16,
    selection: Option<((u16, u16), (u16, u16))>,
    selecting: bool,
    script_log: String,
    script_running: bool,
    reconnect_hint_pending: bool,
    reconnect_hint_shown: bool,
    vault: macvault_ui::TabVault,
}

pub struct App {
    hwnd: HWND,
    term: HWND,
    search: HWND,
    cmd_splitter: HWND,
    cmd_edit: HWND,
    cmd_send: HWND,
    cmd_clear: HWND,
    cmd_bar_visible: bool,
    cmd_bar_height: i32,
    tree: HWND,
    theme_combo: HWND,
    group_combo: HWND,
    status: HWND,
    toolbar: Vec<HWND>,
    sess_pane: HWND,
    cmd_pane: HWND,
    left_strip: HWND,
    right_strip: HWND,
    cmd_split_v: HWND,
    stack_split_h: HWND,
    side_btns: Vec<HWND>,
    cmd_toolbar: Vec<HWND>,
    cmd_filter: HWND,
    cmd_tree: HWND,
    tabbar: HWND,
    splitter: HWND,
    quick_btns: Vec<(HWND, String)>,
    qbar_btns: Vec<HWND>,
    tab_hits: Vec<(i32, i32, i32)>,
    pane_cfg: PaneConfig,
    pub(super) flyout_pane: Option<PaneId>,
    pub(super) flyout_hover_target: Option<(PaneId, u32)>,
    flyout_leave_tick: Option<u32>,
    pub(super) left_strip_tabs: Vec<PaneId>,
    pub(super) right_strip_tabs: Vec<PaneId>,
    pub(super) strip_hover_tab: Option<PaneId>,
    sess_title_hover: panes_ui::TitleHit,
    cmd_title_hover: panes_ui::TitleHit,
    menu_active: bool,
    last_layout: Option<PaneLayout>,
    panel_brush: HBRUSH,
    edit_brush: HBRUSH,
    backend: Backend,
    config: AppConfig,
    config_path: std::path::PathBuf,
    store: Store,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    sidebar_filter: String,
    sidebar_collapsed: bool,
    cmd_filter_text: String,
    cmd_rows: Vec<FlatRow>,
    selected_cmd: Option<String>,
    cmd_clipboard: Option<CmdClipboard>,
    cmd_tree_state: cmdtree::CmdTreeState,
    quick_group: String,
    tree_refs: Vec<TreeRef>,
    selected_tree: Option<TreeRef>,
    selected_button_id: Option<String>,
    context_button: Option<String>,
    dpi: u32,
    ui_font: HFONT,
    pub(super) ui_font_vert: HFONT,
    ui_font_px: i32,
    term_font: HFONT,
    char_w: i32,
    char_h: i32,
    ts_w: i32,
    back_dc: HDC,
    back_bmp: HBITMAP,
    back_old: HGDIOBJ,
    back_w: i32,
    back_h: i32,
    backbuf_suspended: bool,
    blink_on: bool,
    tick: u32,
    high_surrogate: u16,
    script_log_hwnd: HWND,
    tftp: Option<TftpServer>,
    tftp_log_hwnd: HWND,
    tftp_status_hwnd: HWND,
    tftp_toggle_hwnd: HWND,
    status_text: String,
    /// Owner-drawn menu labels. `dwItemData` is an index into this table.
    menu_labels: Vec<String>,
    notes_splitter: HWND,
    pub(super) notes_docked: bool,
    pub(super) ai_docked: bool,
    pub(super) notes_dock_width: i32,
    notes_dock_rect: RECT,
    vault_state: macvault_ui::VaultState,
    arp_tx: crossbeam_channel::Sender<macvault_ui::ArpResult>,
    arp_rx: crossbeam_channel::Receiver<macvault_ui::ArpResult>,
    pending_vault_updates: std::collections::VecDeque<macvault_ui::PendingVaultUpdate>,
    asking_vault_update: bool,
}

// windows-sys 0.59 exposes SetProcessWorkingSetSizeEx, not the older
// SetProcessWorkingSetSize that trims the working set when both limits are -1.
#[link(name = "kernel32")]
extern "system" {
    fn SetProcessWorkingSetSize(
        process: windows_sys::Win32::Foundation::HANDLE,
        minimum: usize,
        maximum: usize,
    ) -> i32;
}

pub(super) fn trim_working_set() {
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub(super) fn schedule_focus_terminal(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        PostMessageW(hwnd, WM_APP_FOCUS_TERM, 0, 0);
    }
}

fn focus_term_unless_search(app: &App) {
    if app.term.is_null() || app.tabs.is_empty() {
        return;
    }
    unsafe {
        let focus = GetFocus();
        if focus == app.search
            || focus == app.cmd_edit
            || focus == app.cmd_filter
            || focus == app.cmd_tree
            || (app.flyout_pane == Some(PaneId::Sessions) && focus == app.tree)
            || dialogs::is_notes_hwnd_or_child(focus)
        {
            return;
        }
        SetFocus(app.term);
    }
}

unsafe fn redirect_typing_to_terminal(app: *mut App, msg: &mut MSG) {
    if app.is_null() {
        return;
    }
    match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_IME_CHAR => {}
        _ => return,
    }
    let app = &*app;
    if app.term.is_null() || app.tabs.is_empty() || IsWindowEnabled(app.hwnd) == 0 {
        return;
    }
    let target = msg.hwnd;
    if target != app.hwnd && IsChild(app.hwnd, target) == 0 {
        return;
    }
    if target == app.term || target == app.search || target == app.tree || target == app.cmd_edit || target == app.cmd_filter || target == app.cmd_tree || dialogs::is_notes_hwnd_or_child(target) {
        return;
    }
    if combo_list_is_open(target) {
        return;
    }
    SetFocus(app.term);
    msg.hwnd = app.term;
}

unsafe fn combo_list_is_open(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let mut class = [0u16; 32];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    if n <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&class[..n as usize]);
    if !name.eq_ignore_ascii_case("ComboBox") {
        return false;
    }
    SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_TREEVIEW_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);
    }

    let config_path = find_config_path();
    let config = AppConfig::load(&config_path);
    let data_dir = config.resolved_data_dir(&config_path);
    let store = Store::load(data_dir);
    let backend = Backend::spawn();
    let (arp_tx, arp_rx) = crossbeam_channel::unbounded();

    let app = Box::new(App {
        hwnd: null_mut(),
        term: null_mut(),
        search: null_mut(),
        cmd_splitter: null_mut(),
        cmd_edit: null_mut(),
        cmd_send: null_mut(),
        cmd_clear: null_mut(),
        cmd_bar_visible: true,
        cmd_bar_height: 82,
        tree: null_mut(),
        theme_combo: null_mut(),
        group_combo: null_mut(),
        status: null_mut(),
        toolbar: Vec::new(),
        sess_pane: null_mut(),
        cmd_pane: null_mut(),
        left_strip: null_mut(),
        right_strip: null_mut(),
        cmd_split_v: null_mut(),
        stack_split_h: null_mut(),
        side_btns: Vec::new(),
        cmd_toolbar: Vec::new(),
        cmd_filter: null_mut(),
        cmd_tree: null_mut(),
        tabbar: null_mut(),
        splitter: null_mut(),
        quick_btns: Vec::new(),
        qbar_btns: Vec::new(),
        tab_hits: Vec::new(),
        pane_cfg: PaneConfig::default(),
        flyout_pane: None,
        flyout_hover_target: None,
        flyout_leave_tick: None,
        left_strip_tabs: Vec::new(),
        right_strip_tabs: Vec::new(),
        strip_hover_tab: None,
        sess_title_hover: panes_ui::TitleHit::None,
        cmd_title_hover: panes_ui::TitleHit::None,
        menu_active: false,
        last_layout: None,
        panel_brush: null_mut(),
        edit_brush: null_mut(),
        backend,
        sidebar_collapsed: config.sidebar_collapsed,
        quick_group: config.quick_button_group.clone(),
        config,
        config_path,
        store,
        tabs: Vec::new(),
        active: 0,
        next_tab_id: 1,
        sidebar_filter: String::new(),
        cmd_filter_text: String::new(),
        cmd_rows: Vec::new(),
        selected_cmd: None,
        cmd_clipboard: None,
        cmd_tree_state: cmdtree::CmdTreeState::new(),
        tree_refs: Vec::new(),
        selected_tree: None,
        selected_button_id: None,
        context_button: None,
        dpi: 96,
        ui_font: null_mut(),
        ui_font_vert: null_mut(),
        ui_font_px: 0,
        term_font: null_mut(),
        char_w: 8,
        char_h: 16,
        ts_w: 120,
        back_dc: null_mut(),
        back_bmp: null_mut(),
        back_old: null_mut(),
        back_w: 0,
        back_h: 0,
        backbuf_suspended: false,
        blink_on: true,
        tick: 0,
        high_surrogate: 0,
        script_log_hwnd: null_mut(),
        tftp: None,
        tftp_log_hwnd: null_mut(),
        tftp_status_hwnd: null_mut(),
        tftp_toggle_hwnd: null_mut(),
        status_text: "Ready".into(),
        menu_labels: Vec::new(),
        notes_splitter: null_mut(),
        notes_docked: false,
        ai_docked: false,
        notes_dock_width: 340,
        notes_dock_rect: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        vault_state: macvault_ui::VaultState::Unloaded,
        arp_tx,
        arp_rx,
        pending_vault_updates: std::collections::VecDeque::new(),
        asking_vault_update: false,
    });
    let raw = Box::into_raw(app);

    unsafe {
        let instance = GetModuleHandleW(null());
        register_class(w!("OmniCRTFrame"), Some(frame_proc), instance);
        register_class(w!("OmniCRTTerm"), Some(term::term_proc), instance);
        register_class(w!("OmniCRTTabs"), Some(chrome::tabs_proc), instance);
        register_class(w!("OmniCRTSplit"), Some(chrome::split_proc), instance);
        register_class(w!("OmniCRTCmdSplit"), Some(chrome::cmd_split_proc), instance);
        register_class(
            w!("OmniCRTNotesSplit"),
            Some(chrome::notes_split_proc),
            instance,
        );
        cmdtree::register(instance);
        panes_ui::register(instance);
        dialogs::register(instance);

        let win_title = wide_z(&format!(
            "OmniCRT Native v{} · 极速原生终端",
            env!("CARGO_PKG_VERSION")
        ));
        let hwnd = CreateWindowExW(
            0,
            w!("OmniCRTFrame"),
            win_title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            800,
            null_mut(),
            null_mut(),
            instance,
            raw as *const _,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(raw));
            return;
        }
        (*raw).on_create(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_SYSKEYDOWN
                && msg.wParam == b'Y' as usize
                && (msg.lParam & (1 << 29)) != 0
                && IsWindowEnabled((*raw).hwnd) != 0
            {
                (*raw).activate_cmd_filter();
                continue;
            }
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_ESCAPE as usize
                && (*raw).flyout_pane.is_some()
                && !(*raw).menu_active
                && IsWindowEnabled((*raw).hwnd) != 0
            {
                let focus = GetFocus();
                let clear_cmd_filter =
                    focus == (*raw).cmd_filter && !(&(*raw).cmd_filter_text).is_empty();
                let clear_sess_filter =
                    focus == (*raw).search && !(&(*raw).sidebar_filter).is_empty();
                if clear_sess_filter {
                    set_text((*raw).search, "");
                    continue;
                }
                if !clear_cmd_filter {
                    (*raw).hide_flyout();
                    (*raw).focus_terminal_now();
                    continue;
                }
            }
            redirect_typing_to_terminal(raw, &mut msg);
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drop(Box::from_raw(raw));
    }
}

unsafe fn register_class(name: PCWSTR, proc: WNDPROC, instance: HINSTANCE) {
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: name,
    };
    RegisterClassW(&wc);
}

unsafe extern "system" fn frame_proc(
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_ERASEBKGND => {
            (*ptr).paint_frame(wparam as HDC);
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            (*ptr).color_control(wparam as HDC, msg)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            if dis.CtlType == windows_sys::Win32::UI::Controls::ODT_MENU {
                chrome::paint_dialog_menu(&*ptr, dis);
            } else {
                chrome::paint_button(&*ptr, dis);
            }
            1
        }
        WM_MEASUREITEM => {
            let mis = &mut *(lparam as *mut windows_sys::Win32::UI::Controls::MEASUREITEMSTRUCT);
            if mis.CtlType == windows_sys::Win32::UI::Controls::ODT_MENU {
                (*ptr).measure_menu_item(mis);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOVE => {
            (*ptr).sync_docked_notes();
            0
        }
        WM_SIZE => {
            if wparam == SIZE_MINIMIZED as usize {
                (*ptr).backbuf_suspended = true;
                (*ptr).drop_backbuf();
                trim_working_set();
            } else {
                (*ptr).backbuf_suspended = false;
                (*ptr).layout();
            }
            0
        }
        WM_DPICHANGED => {
            let rect = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            (*ptr).dpi = (wparam & 0xffff) as u32;
            (*ptr).recreate_fonts();
            (*ptr).layout();
            0
        }
        WM_TIMER => {
            (*ptr).on_timer();
            0
        }
        WM_APP_FOCUS_TERM => {
            focus_term_unless_search(&*ptr);
            0
        }
        WM_APP_MACVAULT_ARP => {
            (*ptr).drain_arp();
            0
        }
        WM_APP_MACVAULT_ASK => {
            process_pending_vault_update(ptr);
            0
        }
        WM_ACTIVATE => {
            let active = (wparam & 0xffff) as u32 != WA_INACTIVE;
            let result = DefWindowProcW(hwnd, msg, wparam, lparam);
            if active {
                focus_term_unless_search(&*ptr);
            }
            result
        }
        WM_SETFOCUS => {
            focus_term_unless_search(&*ptr);
            0
        }
        WM_CONTEXTMENU => {
            let src = wparam as HWND;
            if src == (*ptr).cmd_tree {
                let pt = POINT {
                    x: xl(lparam),
                    y: yl(lparam),
                };
                (*ptr).popup_cmd_context(pt);
                return 0;
            }
            if (*ptr).quick_button_at(src).is_some() {
                (*ptr).popup_button_context(src);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let code = ((wparam >> 16) & 0xffff) as u32;
            // Dialogs and MessageBox pump messages. Drop the App borrow first
            // so a nested WM_TIMER cannot alias `&mut App`.
            let deferred = (*ptr).on_command(id, code);
            run_deferred(ptr, deferred);
            let combo_open = (id == ID_THEME || id == ID_GROUP) && code != CBN_SELCHANGE;
            let keep_cmd_focus = matches!(
                id,
                ID_CM_FILTER
                    | ID_SESS_PIN
                    | ID_CMD_PIN
                    | ID_CMD_POS_BESIDE
                    | ID_CMD_POS_BELOW
                    | ID_CMD_POS_RIGHT
                    | ID_SESS_FLYOUT
                    | ID_CMD_FLYOUT
                    | ID_CM_NEW
                    | ID_CM_CUT
                    | ID_CM_COPY
                    | ID_CM_PASTE
                    | ID_CM_DEL
                    | ID_CM_PROPS
                    | ID_CM_RENAME
                    | ID_CM_CTX_NEW_CMD
                    | ID_CM_CTX_NEW_FOLDER
                    | ID_CM_CTX_CUT
                    | ID_CM_CTX_COPY
                    | ID_CM_CTX_PASTE
                    | ID_CM_CTX_DEL
                    | ID_CM_CTX_RENAME
                    | ID_CM_CTX_PROPS
                    | ID_CM_CTX_COPY_CONTENT
                    | ID_CM_CTX_FILL_CMD
            );
            if id != ID_SEARCH && !combo_open && !keep_cmd_focus {
                schedule_focus_terminal(hwnd);
            }
            0
        }
        WM_NOTIFY => {
            (*ptr).on_notify(lparam);
            0
        }
        WM_CLOSE => {
            (*ptr).stop_tftp();
            (*ptr).save_config();
            (*ptr).backend.send(BackendCmd::Shutdown);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if !(*ptr).cmd_tree_state.tip_hwnd.is_null() {
                DestroyWindow((*ptr).cmd_tree_state.tip_hwnd);
                (*ptr).cmd_tree_state.tip_hwnd = null_mut();
            }
            dialogs::close_notes();
            KillTimer(hwnd, TIMER_ID);
            (*ptr).drop_backbuf();
            (*ptr).drop_fonts();
            (*ptr).drop_brushes();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl App {
    fn on_create(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            self.dpi = if dpi == 0 { 96 } else { dpi };
            self.pane_cfg = PaneConfig::load_from_extra(&self.config.extra);
            if let Some(height) = self
                .config
                .extra
                .get("cmdBarHeight")
                .and_then(|v| v.as_i64())
            {
                self.cmd_bar_height = (height as i32).clamp(56, 1200);
            }
            if let Some(width) = self
                .config
                .extra
                .get("notesDockWidth")
                .and_then(|v| v.as_i64())
            {
                self.notes_dock_width = (width as i32).clamp(240, 900);
            }
            self.create_children();
            self.recreate_fonts();
            self.apply_theme();
            self.fill_theme_combo();
            self.fill_group_combo();
            self.rebuild_tree();
            self.rebuild_cmd_tree();
            self.rebuild_quick_buttons();
            self.layout();
            SetTimer(hwnd, TIMER_ID, 33, None);
            set_cue(self.search, "Search / 搜索");
            set_cue(self.cmd_filter, "按文件夹/命令名筛选 <Alt+Y>");
        }
    }

    unsafe fn create_children(&mut self) {
        let inst = GetModuleHandleW(null());
        let mk_btn = |id: i32, label: &str| {
            let h = child(
                self.hwnd,
                inst,
                w!("BUTTON"),
                label,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                id,
            );
            chrome::subclass_button(h);
            h
        };
        for (id, label) in [
            (ID_SIDEBAR, "☰"),
            (ID_MENU, "Menu"),
            (ID_QUICK, "Quick Connect"),
            (ID_RECONNECT, "Reconnect"),
            (ID_DISCONNECT, "Disconnect"),
            (ID_LOG, "Log"),
            (ID_TS, "Timestamps"),
            (ID_SCRIPT, "Script"),
            (ID_DATA, "Data"),
            (ID_TFTP, "TFTP"),
            (ID_CREDS, "Creds"),
            (ID_NOTES, "Notes"),
            (ID_TOOLS, "Tools"),
            (ID_AI, "AI"),
        ] {
            self.toolbar.push(mk_btn(id, label));
        }
        let mk_btn_in = |parent: HWND, id: i32, label: &str| {
            let h = child(
                parent,
                inst,
                w!("BUTTON"),
                label,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | BS_OWNERDRAW as u32,
                id,
            );
            chrome::subclass_button(h);
            h
        };
        self.sess_pane = CreateWindowExW(
            0,
            panes_ui::PANE_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            self.hwnd,
            panes_ui::ID_PANE_SESS as usize as HMENU,
            inst,
            self.hwnd as *const _,
        );
        self.cmd_pane = CreateWindowExW(
            0,
            panes_ui::PANE_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            self.hwnd,
            panes_ui::ID_PANE_CMD as usize as HMENU,
            inst,
            self.hwnd as *const _,
        );
        self.left_strip = CreateWindowExW(
            0,
            panes_ui::STRIP_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            24,
            10,
            self.hwnd,
            panes_ui::ID_STRIP_LEFT as usize as HMENU,
            inst,
            self.hwnd as *const _,
        );
        self.right_strip = CreateWindowExW(
            0,
            panes_ui::STRIP_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            24,
            10,
            self.hwnd,
            panes_ui::ID_STRIP_RIGHT as usize as HMENU,
            inst,
            self.hwnd as *const _,
        );
        for (id, label) in [
            (ID_ADD_SESSION, "+Session"),
            (ID_ADD_FOLDER, "+Folder"),
            (ID_EDIT, "Edit"),
            (ID_DELETE, "Del"),
        ] {
            self.side_btns.push(mk_btn_in(self.sess_pane, id, label));
        }
        for id in [
            ID_CM_SEND,
            ID_CM_NEW,
            ID_CM_CUT,
            ID_CM_COPY,
            ID_CM_PASTE,
            ID_CM_DEL,
            ID_CM_PROPS,
        ] {
            self.cmd_toolbar.push(mk_btn_in(self.cmd_pane, id, ""));
        }
        self.cmd_filter = child(
            self.cmd_pane,
            inst,
            w!("EDIT"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            ID_CM_FILTER,
        );
        cmdtree::subclass_cmd_filter(self.cmd_filter);
        self.cmd_tree = CreateWindowExW(
            0,
            cmdtree::CMD_TREE_CLASS,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            0,
            0,
            10,
            10,
            self.cmd_pane,
            ID_CM_TREE as usize as HMENU,
            inst,
            self.hwnd as *const _,
        );
        self.theme_combo = child(
            self.hwnd,
            inst,
            w!("COMBOBOX"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            ID_THEME,
        );
        self.search = child(
            self.sess_pane,
            inst,
            w!("EDIT"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            ID_SEARCH,
        );
        self.tree = CreateWindowExW(
            0,
            w!("SysTreeView32"),
            w!(""),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | TVS_HASLINES
                | TVS_LINESATROOT
                | TVS_HASBUTTONS
                | TVS_SHOWSELALWAYS
                | TVS_FULLROWSELECT
                | TVS_NOHSCROLL,
            0,
            0,
            10,
            10,
            self.sess_pane,
            ID_TREE as usize as HMENU,
            inst,
            null(),
        );
        self.splitter = CreateWindowExW(
            0,
            w!("OmniCRTSplit"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            4,
            10,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.cmd_split_v = CreateWindowExW(
            0,
            panes_ui::CMD_SPLIT_V_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            4,
            10,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.stack_split_h = CreateWindowExW(
            0,
            panes_ui::STACK_SPLIT_H_CLASS,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            5,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.tabbar = CreateWindowExW(
            0,
            w!("OmniCRTTabs"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.status = child(
            self.hwnd,
            inst,
            w!("STATIC"),
            "Ready",
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
        );
        self.cmd_splitter = CreateWindowExW(
            0,
            w!("OmniCRTCmdSplit"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            6,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.notes_splitter = CreateWindowExW(
            0,
            w!("OmniCRTNotesSplit"),
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            6,
            10,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.cmd_edit = child(
            self.hwnd,
            inst,
            w!("EDIT"),
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_CLIPSIBLINGS
                | WS_BORDER
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32
                | ES_WANTRETURN as u32,
            0,
        );
        self.cmd_send = mk_btn_in(self.hwnd, ID_CMD_SEND, "Send");
        self.cmd_clear = mk_btn_in(self.hwnd, ID_CMD_CLEAR, "Clear");
        self.term = CreateWindowExW(
            0,
            w!("OmniCRTTerm"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            self.hwnd,
            null_mut(),
            inst,
            self.hwnd as *const _,
        );
        self.group_combo = child(
            self.hwnd,
            inst,
            w!("COMBOBOX"),
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_CLIPSIBLINGS
                | WS_VSCROLL
                | CBS_DROPDOWNLIST as u32,
            ID_GROUP,
        );
        for (id, label) in [
            (ID_BTN_ADD, "+"),
            (ID_BTN_EDIT, "Edit"),
            (ID_BTN_DEL, "Del"),
        ] {
            self.qbar_btns.push(mk_btn(id, label));
        }
    }

    pub(super) fn layout(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let dpi = self.dpi;
        let d = |v: i32| dp(dpi, v);
        let tool_h = d(36);
        let status_h = d(24);
        let tab_h = d(28);

        let q_h = self.quick_bar_height(w);

        let mut x = d(6);
        let captions = self.toolbar_captions();
        for (btn, label) in self.toolbar.iter().zip(captions.iter()) {
            let label_w = self.measure_ui(label) + d(18);
            // NOCOPYBITS: a caption change (e.g. "Log" -> "Log: ON") shifts every
            // later button; letting Windows blit old pixels left ghosted labels.
            unsafe {
                SetWindowPos(
                    *btn,
                    null_mut(),
                    x,
                    d(5),
                    label_w,
                    d(26),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                )
            };
            x += label_w + d(4);
        }
        unsafe {
            SetWindowPos(
                self.theme_combo,
                null_mut(),
                x + d(4),
                d(6),
                d(150),
                d(220),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            let strip = RECT { left: 0, top: 0, right: w, bottom: tool_h };
            RedrawWindow(
                self.hwnd,
                &strip,
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }

        let status_y = h - status_h;
        unsafe {
            MoveWindow(self.status, d(8), status_y + d(3), w - d(16), d(18), 1);
        }

        let q_y = status_y - q_h;
        let body_y = tool_h;
        let body_h = (q_y - body_y).max(d(40));

        // Ensure flyout state is valid for current pin/visibility/collapse state.
        match self.flyout_pane {
            Some(PaneId::Sessions) if self.sidebar_collapsed || self.pane_cfg.session_pinned => {
                self.flyout_pane = None;
            }
            Some(PaneId::Commands)
                if !self.pane_cfg.cmd_visible
                    || self.pane_cfg.cmd_pinned
                    || (self.sidebar_collapsed && self.pane_cfg.cmd_pos != CmdPanePos::RightEdge) =>
            {
                self.flyout_pane = None;
            }
            _ => {}
        }

        let any_docked = self.notes_docked || self.ai_docked;
        let lay = compute_layout(&LayoutInput {
            width: w,
            body_y,
            body_h,
            tab_h,
            dpi,
            sidebar_collapsed: self.sidebar_collapsed,
            session_pinned: self.pane_cfg.session_pinned,
            cmd_visible: self.pane_cfg.cmd_visible,
            cmd_pinned: self.pane_cfg.cmd_pinned,
            cmd_pos: self.pane_cfg.cmd_pos,
            session_width: self.pane_cfg.session_width,
            cmd_width: self.pane_cfg.cmd_width,
            cmd_height: self.pane_cfg.cmd_height,
            notes_or_ai_docked: any_docked,
            notes_dock_width: self.notes_dock_width,
            flyout: self.flyout_pane,
        });

        self.left_strip_tabs = lay.left_strip_tabs.clone();
        self.right_strip_tabs = lay.right_strip_tabs.clone();
        if lay.cmd_pane.is_none() {
            cmdtree::hide_tip(self);
        }

        let place_rect = |hwnd: HWND, rect: Option<LayoutRect>, top_z: bool| unsafe {
            if let Some(r) = rect {
                let z = if top_z { HWND_TOP } else { null_mut() };
                let mut flags = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOCOPYBITS;
                if !top_z {
                    flags |= SWP_NOZORDER;
                }
                SetWindowPos(hwnd, z, r.left, r.top, r.width().max(1), r.height().max(1), flags);
                InvalidateRect(hwnd, null(), 0);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        };

        place_rect(self.left_strip, lay.left_strip, false);
        place_rect(self.right_strip, lay.right_strip, false);
        place_rect(self.splitter, lay.sess_split, false);
        place_rect(self.cmd_split_v, lay.cmd_split_v, false);
        place_rect(self.stack_split_h, lay.stack_split_h, false);
        place_rect(self.sess_pane, lay.sess_pane, lay.sess_is_flyout);
        place_rect(self.cmd_pane, lay.cmd_pane, lay.cmd_is_flyout);

        if let Some(r) = lay.sess_pane {
            self.layout_session_pane_children(r.width(), r.height());
        }
        if let Some(r) = lay.cmd_pane {
            self.layout_cmd_pane_children(r.width(), r.height());
        }

        let right = lay.center_left;
        let right_w = (lay.center_right - lay.center_left).max(1);
        let term_w = lay.term_w;
        let avail_h = body_h - tab_h;
        let cmd_split_h = if self.cmd_bar_visible && avail_h > d(140) {
            d(6)
        } else {
            0
        };
        let max_cmd_h = (avail_h - cmd_split_h - d(80)).max(d(56));
        let cmd_h = if cmd_split_h > 0 {
            d(self.cmd_bar_height).clamp(d(56), max_cmd_h)
        } else {
            0
        };
        let term_h = (avail_h - cmd_split_h - cmd_h).max(1);
        self.notes_dock_rect = RECT {
            left: lay.notes_dock_x,
            top: body_y,
            right: lay.center_right,
            bottom: body_y + tab_h + term_h,
        };
        unsafe {
            SetWindowPos(
                self.tabbar,
                null_mut(),
                right,
                body_y,
                term_w,
                tab_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            SetWindowPos(
                self.term,
                null_mut(),
                right,
                body_y + tab_h,
                term_w,
                term_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            if let Some(ns) = lay.notes_split {
                ShowWindow(self.notes_splitter, SW_SHOW);
                SetWindowPos(
                    self.notes_splitter,
                    null_mut(),
                    ns.left,
                    body_y,
                    ns.width(),
                    tab_h + term_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            } else {
                ShowWindow(self.notes_splitter, SW_HIDE);
            }
            if cmd_h > 0 {
                let split_y = body_y + tab_h + term_h;
                let cmd_y = split_y + cmd_split_h + d(3);
                let inner_h = (cmd_h - d(6)).max(d(40));
                let btn_w = d(68);
                let btn_h = ((inner_h - d(4)) / 2).clamp(d(22), d(34));
                let edit_w = (right_w - btn_w - d(14)).max(1);
                ShowWindow(self.cmd_splitter, SW_SHOW);
                ShowWindow(self.cmd_edit, SW_SHOW);
                ShowWindow(self.cmd_send, SW_SHOW);
                ShowWindow(self.cmd_clear, SW_SHOW);
                MoveWindow(self.cmd_splitter, right, split_y, right_w, cmd_split_h, 1);
                MoveWindow(self.cmd_edit, right + d(4), cmd_y, edit_w, inner_h, 1);
                MoveWindow(self.cmd_send, right + right_w - btn_w - d(4), cmd_y, btn_w, btn_h, 1);
                MoveWindow(
                    self.cmd_clear,
                    right + right_w - btn_w - d(4),
                    cmd_y + btn_h + d(4),
                    btn_w,
                    btn_h,
                    1,
                );
            } else {
                ShowWindow(self.cmd_splitter, SW_HIDE);
                ShowWindow(self.cmd_edit, SW_HIDE);
                ShowWindow(self.cmd_send, SW_HIDE);
                ShowWindow(self.cmd_clear, SW_HIDE);
            }
            // Keep any active flyout strictly on top of terminal, tabs, and docked panes.
            if lay.sess_is_flyout {
                SetWindowPos(
                    self.sess_pane,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            } else if lay.cmd_is_flyout {
                SetWindowPos(
                    self.cmd_pane,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            MoveWindow(self.group_combo, d(6), q_y + d(4), d(110), d(220), 1);
        }
        let mut qx = d(122);
        for btn in &self.qbar_btns {
            let label = get_text(*btn);
            let bw = self.measure_ui(&label).max(d(22)) + d(14);
            unsafe { MoveWindow(*btn, qx, q_y + d(4), bw, d(24), 1) };
            qx += bw + d(4);
        }
        let manage = d(4);
        let _ = manage;
        let mut bx = qx + d(6);
        let mut by = q_y + d(4);
        for (btn, id) in &self.quick_btns {
            let label = self
                .store
                .buttons
                .iter()
                .find(|b| b.id == *id)
                .map(|b| b.label.clone())
                .unwrap_or_default();
            let bw = self.measure_ui(&label) + d(20);
            if bx + bw > w - d(6) {
                bx = d(6);
                by += d(28);
            }
            unsafe { MoveWindow(*btn, bx, by, bw, d(24), 1) };
            bx += bw + d(4);
        }
        self.measure_font();
        self.sync_term_grid(false);
        self.last_layout = Some(lay);
        self.refresh_status();
        self.sync_docked_notes();
        invalidate(self.term);
        invalidate(self.tabbar);
        unsafe { InvalidateRect(self.hwnd, null(), 1) };
    }

    pub(super) fn sync_docked_notes(&self) {
        if !self.notes_docked && !self.ai_docked {
            return;
        }
        let r = self.notes_dock_rect;
        let rw = r.right - r.left;
        let rh = r.bottom - r.top;
        if rw <= 0 || rh <= 0 {
            return;
        }
        if self.notes_docked {
            dialogs::sync_docked_notes(r.left, r.top, rw, rh);
        } else {
            dialogs::sync_docked_ai(r.left, r.top, rw, rh);
        }
    }

    fn layout_session_pane_children(&self, pw: i32, ph: i32) {
        let d = |v: i32| dp(self.dpi, v);
        let title_h = panes_ui::title_bar_height(self.dpi);
        let avail_w = (pw - d(8)).max(d(40));
        let gap = d(3);
        let pane_y = title_h + d(4);
        let side_labels = ["+Session", "+Folder", "Edit", "Del"];
        let text_ws: Vec<i32> = side_labels.iter().map(|l| self.measure_ui(l)).collect();
        let total_for = |pad: i32| -> i32 {
            text_ws.iter().map(|w| *w + pad).sum::<i32>() + gap * (side_labels.len() as i32 - 1)
        };
        let btn_h = d(22);
        let btn_area_h = if total_for(d(14)) <= avail_w || total_for(d(8)) <= avail_w {
            let pad = if total_for(d(14)) <= avail_w { d(14) } else { d(8) };
            let mut sx = d(4);
            for (btn, tw) in self.side_btns.iter().zip(text_ws.iter()) {
                unsafe {
                    ShowWindow(*btn, SW_SHOW);
                    SetWindowPos(
                        *btn,
                        null_mut(),
                        sx,
                        pane_y,
                        *tw + pad,
                        btn_h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                    );
                }
                sx += *tw + pad + gap;
            }
            btn_h
        } else {
            let half_w = ((avail_w - gap) / 2).max(d(20));
            let right_w = (avail_w - gap - half_w).max(d(20));
            let row_gap = d(4);
            for (i, btn) in self.side_btns.iter().enumerate() {
                let row = (i / 2) as i32;
                let col = (i % 2) as i32;
                let bx = d(4) + if col == 0 { 0 } else { half_w + gap };
                let bw = if col == 0 { half_w } else { right_w };
                let by = pane_y + row * (btn_h + row_gap);
                unsafe {
                    ShowWindow(*btn, SW_SHOW);
                    SetWindowPos(
                        *btn,
                        null_mut(),
                        bx,
                        by,
                        bw,
                        btn_h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                    );
                }
            }
            btn_h * 2 + row_gap
        };
        let search_y = pane_y + btn_area_h + d(4);
        let tree_y = search_y + d(22) + d(4);
        let tree_h = (ph - tree_y - d(4)).max(1);
        unsafe {
            ShowWindow(self.search, SW_SHOW);
            ShowWindow(self.tree, SW_SHOW);
            SetWindowPos(
                self.search,
                null_mut(),
                d(4),
                search_y,
                avail_w,
                d(22),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            SetWindowPos(
                self.tree,
                null_mut(),
                d(4),
                tree_y,
                avail_w,
                tree_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            RedrawWindow(
                self.sess_pane,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
    }

    fn layout_cmd_pane_children(&self, pw: i32, ph: i32) {
        let d = |v: i32| dp(self.dpi, v);
        let title_h = panes_ui::title_bar_height(self.dpi);
        let avail_w = (pw - d(8)).max(d(40));
        let pane_y = title_h + d(4);
        let icon_h = d(24);
        let n = self.cmd_toolbar.len() as i32;
        let igap = d(2);
        let extra_sep = d(4);
        let total_gaps = igap * (n - 1) + extra_sep * 3;
        let bw = ((avail_w - total_gaps) / n).clamp(d(20), d(34));
        let mut ix = d(4);
        for (i, btn) in self.cmd_toolbar.iter().enumerate() {
            unsafe {
                ShowWindow(*btn, SW_SHOW);
                SetWindowPos(
                    *btn,
                    null_mut(),
                    ix,
                    pane_y,
                    bw,
                    icon_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
            ix += bw + igap;
            if matches!(i, 0 | 1 | 4) {
                ix += extra_sep;
            }
        }
        let filter_y = pane_y + icon_h + d(4);
        let tree_y = filter_y + d(22) + d(4);
        let tree_h = (ph - tree_y - d(4)).max(1);
        unsafe {
            ShowWindow(self.cmd_filter, SW_SHOW);
            ShowWindow(self.cmd_tree, SW_SHOW);
            SetWindowPos(
                self.cmd_filter,
                null_mut(),
                d(4),
                filter_y,
                avail_w,
                d(22),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            SetWindowPos(
                self.cmd_tree,
                null_mut(),
                d(4),
                tree_y,
                avail_w,
                tree_h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
            RedrawWindow(
                self.cmd_pane,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        self.update_cmd_toolbar_state();
    }

    pub(super) fn is_pane_pinned(&self, pane: PaneId) -> bool {
        match pane {
            PaneId::Sessions => self.pane_cfg.session_pinned,
            PaneId::Commands => self.pane_cfg.cmd_pinned,
        }
    }

    fn pane_title_hover(&self, pane: PaneId) -> panes_ui::TitleHit {
        match pane {
            PaneId::Sessions => self.sess_title_hover,
            PaneId::Commands => self.cmd_title_hover,
        }
    }

    fn set_pane_title_hover(&mut self, pane: PaneId, hit: panes_ui::TitleHit) {
        match pane {
            PaneId::Sessions => self.sess_title_hover = hit,
            PaneId::Commands => self.cmd_title_hover = hit,
        }
    }

    pub(super) fn on_strip_hover(&mut self, pane: Option<PaneId>) {
        match pane {
            Some(p) => {
                if self.flyout_pane == Some(p) {
                    self.flyout_hover_target = None;
                    self.flyout_leave_tick = None;
                } else if self.flyout_hover_target.map(|(cur, _)| cur) != Some(p) {
                    self.flyout_hover_target = Some((p, self.tick));
                }
            }
            None => {
                self.flyout_hover_target = None;
            }
        }
    }

    pub(super) fn show_flyout(&mut self, pane: PaneId) {
        let can_show = match pane {
            PaneId::Sessions => !self.sidebar_collapsed && !self.pane_cfg.session_pinned,
            PaneId::Commands => {
                self.pane_cfg.cmd_visible
                    && !self.pane_cfg.cmd_pinned
                    && (!self.sidebar_collapsed || self.pane_cfg.cmd_pos == CmdPanePos::RightEdge)
            }
        };
        if !can_show {
            return;
        }
        self.flyout_hover_target = None;
        self.flyout_leave_tick = None;
        if self.flyout_pane == Some(pane) {
            return;
        }
        self.flyout_pane = Some(pane);
        self.update_flyout_windows();
    }

    pub(super) fn toggle_flyout(&mut self, pane: PaneId) {
        if self.flyout_pane == Some(pane) {
            self.hide_flyout();
        } else {
            self.show_flyout(pane);
        }
    }

    pub(super) fn hide_flyout(&mut self) {
        self.flyout_hover_target = None;
        self.flyout_leave_tick = None;
        if self.flyout_pane.is_none() {
            return;
        }
        self.flyout_pane = None;
        cmdtree::hide_tip(self);
        self.update_flyout_windows();
    }

    /// Shows/hides flyout overlay windows WITHOUT resizing or redrawing the terminal grid.
    fn update_flyout_windows(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let d = |v: i32| dp(self.dpi, v);
        let tool_h = d(36);
        let status_h = d(24);
        let tab_h = d(28);
        let q_h = self.quick_bar_height(w);
        let body_y = tool_h;
        let body_h = (h - status_h - q_h - body_y).max(d(40));
        let lay = compute_layout(&LayoutInput {
            width: w,
            body_y,
            body_h,
            tab_h,
            dpi: self.dpi,
            sidebar_collapsed: self.sidebar_collapsed,
            session_pinned: self.pane_cfg.session_pinned,
            cmd_visible: self.pane_cfg.cmd_visible,
            cmd_pinned: self.pane_cfg.cmd_pinned,
            cmd_pos: self.pane_cfg.cmd_pos,
            session_width: self.pane_cfg.session_width,
            cmd_width: self.pane_cfg.cmd_width,
            cmd_height: self.pane_cfg.cmd_height,
            notes_or_ai_docked: self.notes_docked || self.ai_docked,
            notes_dock_width: self.notes_dock_width,
            flyout: self.flyout_pane,
        });
        unsafe {
            if !self.pane_cfg.session_pinned {
                if let Some(r) = lay.sess_pane {
                    SetWindowPos(
                        self.sess_pane,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.width().max(1),
                        r.height().max(1),
                        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                    );
                    self.layout_session_pane_children(r.width(), r.height());
                } else {
                    ShowWindow(self.sess_pane, SW_HIDE);
                }
            }
            if !self.pane_cfg.cmd_pinned {
                if let Some(r) = lay.cmd_pane {
                    SetWindowPos(
                        self.cmd_pane,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.width().max(1),
                        r.height().max(1),
                        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                    );
                    self.layout_cmd_pane_children(r.width(), r.height());
                } else {
                    ShowWindow(self.cmd_pane, SW_HIDE);
                }
            }
            if !self.left_strip.is_null() {
                InvalidateRect(self.left_strip, null(), 0);
            }
            if !self.right_strip.is_null() {
                InvalidateRect(self.right_strip, null(), 0);
            }
        }
    }

    fn tick_flyout(&mut self) {
        // 1. Hover-to-open (~250ms = 8 ticks at 33ms).
        if let Some((pane, start_tick)) = self.flyout_hover_target {
            let strip = if pane == PaneId::Commands && self.pane_cfg.cmd_pos == CmdPanePos::RightEdge
            {
                self.right_strip
            } else {
                self.left_strip
            };
            let mut pt: POINT = unsafe { zeroed() };
            let mut srect: RECT = unsafe { zeroed() };
            let over_strip = unsafe {
                GetCursorPos(&mut pt) != 0
                    && !strip.is_null()
                    && IsWindowVisible(strip) != 0
                    && GetWindowRect(strip, &mut srect) != 0
                    && pt.x >= srect.left
                    && pt.x < srect.right
                    && pt.y >= srect.top
                    && pt.y < srect.bottom
            };
            if !over_strip {
                self.flyout_hover_target = None;
            } else if self.tick.wrapping_sub(start_tick) >= 8 {
                self.show_flyout(pane);
            }
        }

        // 2. Auto-hide when mouse leaves flyout + strip after short delay (~400ms = 12 ticks).
        let Some(active_pane) = self.flyout_pane else {
            self.flyout_leave_tick = None;
            return;
        };
        unsafe {
            if self.menu_active
                || IsWindowEnabled(self.hwnd) == 0
                || self.cmd_tree_state.dragging
                || self.cmd_tree_state.sb_dragging
            {
                self.flyout_leave_tick = None;
                return;
            }
            let focus = GetFocus();
            let typing_in_filter = match active_pane {
                PaneId::Sessions => focus == self.search,
                PaneId::Commands => focus == self.cmd_filter,
            };
            if typing_in_filter {
                self.flyout_leave_tick = None;
                return;
            }
            let pane_hwnd = match active_pane {
                PaneId::Sessions => self.sess_pane,
                PaneId::Commands => self.cmd_pane,
            };
            let strip_hwnd =
                if active_pane == PaneId::Commands && self.pane_cfg.cmd_pos == CmdPanePos::RightEdge
                {
                    self.right_strip
                } else {
                    self.left_strip
                };
            let mut pt: POINT = zeroed();
            if GetCursorPos(&mut pt) == 0 {
                return;
            }
            let margin = dp(self.dpi, 4);
            let in_hwnd = |h: HWND| -> bool {
                if h.is_null() || IsWindowVisible(h) == 0 {
                    return false;
                }
                let mut r: RECT = zeroed();
                if GetWindowRect(h, &mut r) == 0 {
                    return false;
                }
                pt.x >= r.left - margin
                    && pt.x <= r.right + margin
                    && pt.y >= r.top - margin
                    && pt.y <= r.bottom + margin
            };
            if in_hwnd(pane_hwnd) || in_hwnd(strip_hwnd) {
                self.flyout_leave_tick = None;
            } else {
                let start = *self.flyout_leave_tick.get_or_insert(self.tick);
                if self.tick.wrapping_sub(start) >= 12 {
                    self.hide_flyout();
                }
            }
        }
    }

    pub(super) fn popup_cmd_pos_menu(&mut self, pt: POINT) {
        unsafe {
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            let pos = self.pane_cfg.cmd_pos;
            for (id, p) in [
                (ID_CMD_POS_BESIDE, CmdPanePos::BesideSessions),
                (ID_CMD_POS_BELOW, CmdPanePos::BelowSessions),
                (ID_CMD_POS_RIGHT, CmdPanePos::RightEdge),
            ] {
                let prefix = if pos == p { "✓ " } else { "   " };
                let label = format!("{}{}", prefix, panes_ui::cmd_pos_label(p));
                append_menu(menu, id, &label, &mut self.menu_labels);
            }
            append_separator(menu);
            append_menu(
                menu,
                ID_CMD_PIN,
                if self.pane_cfg.cmd_pinned {
                    "取消固定（自动隐藏）"
                } else {
                    "固定面板"
                },
                &mut self.menu_labels,
            );
            append_menu(menu, ID_VIEW_CMD_MGR, "隐藏命令管理", &mut self.menu_labels);
            self.menu_active = true;
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            );
            self.menu_active = false;
            DestroyMenu(menu);
        }
    }

    fn quick_bar_height(&self, width: i32) -> i32 {
        let d = |v: i32| dp(self.dpi, v);
        let mut x = d(122);
        for btn in &self.qbar_btns {
            let label = get_text(*btn);
            x += self.measure_ui(&label).max(d(22)) + d(18);
        }
        x += d(6);
        let mut rows = 1;
        for (_, id) in &self.quick_btns {
            let label = self
                .store
                .buttons
                .iter()
                .find(|b| b.id == *id)
                .map(|b| b.label.as_str())
                .unwrap_or("");
            let bw = self.measure_ui(label) + d(24);
            if x + bw > width - d(6) {
                rows += 1;
                x = d(6);
            }
            x += bw + d(4);
        }
        d(8) + rows * d(28)
    }

    fn measure_ui(&self, text: &str) -> i32 {
        if self.hwnd.is_null() || text.is_empty() {
            return dp(self.dpi, 12) * text.chars().count() as i32;
        }
        unsafe {
            let hdc = GetDC(self.hwnd);
            let old = if self.ui_font.is_null() {
                null_mut()
            } else {
                SelectObject(hdc, self.ui_font as HGDIOBJ)
            };
            let wide = utf16(text);
            let mut sz: SIZE = zeroed();
            GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
            if !old.is_null() {
                SelectObject(hdc, old);
            }
            ReleaseDC(self.hwnd, hdc);
            sz.cx.max(1)
        }
    }

    fn on_timer(&mut self) {
        self.drain_backend();
        self.tick = self.tick.wrapping_add(1);
        let blink = self.active().map(|t| t.cursor_blink).unwrap_or(false);
        if blink && self.tick % 15 == 0 {
            self.blink_on = !self.blink_on;
            invalidate(self.term);
        }
        if !self.script_log_hwnd.is_null() {
            if let Some(tab) = self.active() {
                set_text(self.script_log_hwnd, &tab.script_log);
            }
        }
        if self.tick % 15 == 0 {
            self.refresh_tftp_dialog();
        }
        cmdtree::tick_tip(self);
        self.tick_flyout();
    }

    fn drain_backend(&mut self) {
        self.drain_arp();
        let mut dirty = false;
        while let Some(evt) = self.backend.try_recv() {
            match evt {
                BackendEvt::Status {
                    id,
                    status,
                    message,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.status = status;
                        tab.status_msg = message.clone();
                        tab.title = format!("{} · {}", tab.session.name, status_label(status));
                        match status {
                            ConnStatus::Disconnected | ConnStatus::Error => {
                                tab.reconnect_hint_pending = true;
                                let enc = tab.session.encoding.clone();
                                tab.vault.reset(&enc);
                            }
                            ConnStatus::Connected => {
                                tab.reconnect_hint_pending = false;
                                tab.reconnect_hint_shown = false;
                            }
                            ConnStatus::Connecting => {
                                tab.reconnect_hint_pending = false;
                            }
                        }
                    }
                    self.set_status(&message);
                    self.rebuild_tabs();
                    dirty = true;
                }
                BackendEvt::TelnetPeer { id, local, peer } => {
                    self.on_telnet_peer(id, local, peer);
                }
                BackendEvt::Data { id, text, .. } => {
                    let mut vault_actions = None;
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        feed_tab(tab, &text);
                        let actions = tab.vault.feed_output(&text);
                        if !actions.is_empty() {
                            vault_actions = Some((tab.vault.generation, actions));
                        }
                    }
                    if let Some((gen, actions)) = vault_actions {
                        self.handle_macvault_actions(id, gen, actions);
                    }
                    dirty = true;
                }
                BackendEvt::ScriptLog { id, line } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        push_script_log(tab, &line);
                    }
                }
                BackendEvt::LogPath { id, path, enabled } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.logging = enabled;
                        if !path.is_empty() {
                            tab.log_path = path.clone();
                        }
                    }
                    if enabled {
                        self.set_status(&format!("Logging to {path}"));
                    } else if path.is_empty() {
                        self.set_status("Log failed");
                    }
                    self.layout();
                    dirty = true;
                }
                BackendEvt::ScriptDone { id, ok, message } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.script_running = false;
                        push_script_log(
                            tab,
                            &format!("[{}] {message}", if ok { "ok" } else { "stopped" }),
                        );
                    }
                    self.set_status(&message);
                }
            }
        }
        for tab in &mut self.tabs {
            if tab.reconnect_hint_pending && !tab.reconnect_hint_shown {
                feed_tab(tab, "\r\n[Disconnected — press Enter to reconnect]\r\n");
                tab.reconnect_hint_shown = true;
                dirty = true;
            }
        }
        if dirty {
            invalidate(self.term);
        }
    }

    fn on_command(&mut self, id: i32, code: u32) -> Deferred {
        if id == ID_SEARCH && code == EN_CHANGE {
            self.sidebar_filter = get_text(self.search);
            self.rebuild_tree();
            return Deferred::None;
        }
        if id == ID_CM_FILTER && code == EN_CHANGE {
            self.cmd_filter_text = get_text(self.cmd_filter);
            self.rebuild_cmd_tree();
            return Deferred::None;
        }
        if id == ID_THEME && code == CBN_SELCHANGE {
            let idx = combo_index(self.theme_combo);
            if let Some(theme) = THEMES.get(idx) {
                let theme_id = theme.id.to_string();
                if let Some(tab) = self.active_mut() {
                    tab.theme = theme_id.clone();
                }
                self.config.theme = theme_id;
                self.apply_theme();
                invalidate(self.term);
            }
            return Deferred::None;
        }
        if id == ID_GROUP && code == CBN_DROPDOWN {
            unsafe {
                SetWindowPos(
                    self.group_combo,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            return Deferred::None;
        }
        if id == ID_GROUP && code == CBN_SELCHANGE {
            self.quick_group = combo_text(self.group_combo);
            self.config.quick_button_group = self.quick_group.clone();
            self.rebuild_quick_buttons();
            self.layout();
            return Deferred::None;
        }
        if (ID_BTN_PICK_EDIT..ID_BTN_PICK_EDIT + 500).contains(&id) {
            let idx = (id - ID_BTN_PICK_EDIT) as usize;
            if let Some((_, button_id)) = self.quick_btns.get(idx).cloned() {
                self.select_quick_button(button_id);
                return Deferred::BtnEdit;
            }
            return Deferred::None;
        }
        if (ID_EXT_TOOL_BASE..ID_EXT_TOOL_BASE + 200).contains(&id) {
            let idx = (id - ID_EXT_TOOL_BASE) as usize;
            if let Some(tool) = self.store.tools.get(idx).cloned() {
                match launch_external_tool(self.hwnd, &tool) {
                    Ok(()) => self.set_status(&format!("已启动外部工具：{}", tool.name)),
                    Err(e) => self.set_status(&e),
                }
            }
            return Deferred::None;
        }
        if (ID_BTN_PICK_DEL..ID_BTN_PICK_DEL + 500).contains(&id) {
            let idx = (id - ID_BTN_PICK_DEL) as usize;
            if let Some((_, button_id)) = self.quick_btns.get(idx).cloned() {
                self.select_quick_button(button_id);
                return Deferred::BtnDel;
            }
            return Deferred::None;
        }
        if (ID_BTN_BASE..ID_BTN_BASE + 500).contains(&id) && code == BN_CLICKED {
            let idx = (id - ID_BTN_BASE) as usize;
            if let Some((_, button_id)) = self.quick_btns.get(idx).cloned() {
                self.select_quick_button(button_id.clone());
                self.fire_button(&button_id);
            }
            return Deferred::None;
        }
        if code != BN_CLICKED && id < ID_QUICK {
            return Deferred::None;
        }
        // Menu items arrive with code 0, same as BN_CLICKED.
        match id {
            ID_SIDEBAR => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.config.sidebar_collapsed = self.sidebar_collapsed;
                if self.sidebar_collapsed {
                    if self.flyout_pane == Some(PaneId::Sessions)
                        || (self.flyout_pane == Some(PaneId::Commands)
                            && self.pane_cfg.cmd_pos != CmdPanePos::RightEdge)
                    {
                        self.flyout_pane = None;
                    }
                }
                self.layout();
                Deferred::None
            }
            ID_VIEW_CMD_MGR => {
                self.pane_cfg.cmd_visible = !self.pane_cfg.cmd_visible;
                if !self.pane_cfg.cmd_visible && self.flyout_pane == Some(PaneId::Commands) {
                    self.flyout_pane = None;
                }
                if self.pane_cfg.cmd_visible
                    && self.pane_cfg.cmd_pos != CmdPanePos::RightEdge
                    && self.sidebar_collapsed
                {
                    self.sidebar_collapsed = false;
                    self.config.sidebar_collapsed = false;
                }
                self.save_pane_config();
                self.layout();
                Deferred::None
            }
            ID_SESS_PIN => {
                self.pane_cfg.session_pinned = !self.pane_cfg.session_pinned;
                if self.flyout_pane == Some(PaneId::Sessions) {
                    self.flyout_pane = None;
                }
                self.save_pane_config();
                self.layout();
                Deferred::None
            }
            ID_CMD_PIN => {
                self.pane_cfg.cmd_pinned = !self.pane_cfg.cmd_pinned;
                if self.flyout_pane == Some(PaneId::Commands) {
                    self.flyout_pane = None;
                }
                self.save_pane_config();
                self.layout();
                Deferred::None
            }
            ID_CMD_POS_BESIDE | ID_CMD_POS_BELOW | ID_CMD_POS_RIGHT => {
                self.pane_cfg.cmd_pos = match id {
                    ID_CMD_POS_BELOW => CmdPanePos::BelowSessions,
                    ID_CMD_POS_RIGHT => CmdPanePos::RightEdge,
                    _ => CmdPanePos::BesideSessions,
                };
                self.pane_cfg.cmd_visible = true;
                if self.pane_cfg.cmd_pos != CmdPanePos::RightEdge && self.sidebar_collapsed {
                    self.sidebar_collapsed = false;
                    self.config.sidebar_collapsed = false;
                }
                self.flyout_pane = None;
                self.save_pane_config();
                self.layout();
                Deferred::None
            }
            ID_SESS_FLYOUT => {
                if self.pane_cfg.session_pinned {
                    self.pane_cfg.session_pinned = false;
                    self.save_pane_config();
                    self.layout();
                }
                self.show_flyout(PaneId::Sessions);
                Deferred::None
            }
            ID_CMD_FLYOUT => {
                self.pane_cfg.cmd_visible = true;
                if self.pane_cfg.cmd_pinned {
                    self.pane_cfg.cmd_pinned = false;
                    self.save_pane_config();
                    self.layout();
                }
                self.show_flyout(PaneId::Commands);
                Deferred::None
            }
            ID_MENU => {
                self.popup_menu();
                Deferred::None
            }
            ID_QUICK => Deferred::Quick,
            ID_RECONNECT => {
                self.reconnect();
                Deferred::None
            }
            ID_DISCONNECT => {
                self.disconnect();
                Deferred::None
            }
            ID_LOG => Deferred::Log,
            ID_TS => {
                self.toggle_timestamps();
                Deferred::None
            }
            ID_SCRIPT => Deferred::Script,
            ID_DATA => Deferred::Data,
            ID_TFTP => Deferred::Tftp,
            ID_CREDS => Deferred::Creds,
            ID_MACVAULT => Deferred::MacVault,
            ID_MACVAULT_TOGGLE => {
                let next = !self.onu_vault_enabled();
                self.set_onu_vault_enabled(next);
                Deferred::None
            }
            ID_NOTES => Deferred::Notes,
            ID_TOOLS => {
                if self.store.tools.is_empty() {
                    Deferred::ToolsManage
                } else {
                    self.popup_tools_menu();
                    Deferred::None
                }
            }
            ID_TOOLS_MANAGE => Deferred::ToolsManage,
            ID_AI => Deferred::Ai,
            ID_CMD_SEND => {
                self.send_cmd_bar();
                Deferred::None
            }
            ID_CMD_CLEAR => {
                set_text(self.cmd_edit, "");
                Deferred::None
            }
            ID_CMD_TOGGLE => {
                self.cmd_bar_visible = !self.cmd_bar_visible;
                self.layout();
                self.sync_term_grid(false);
                Deferred::None
            }
            ID_ADD_SESSION => Deferred::AddSession,
            ID_ADD_FOLDER => Deferred::AddFolder,
            ID_EDIT => Deferred::Edit,
            ID_DELETE => Deferred::Delete,
            ID_BTN_ADD => Deferred::BtnAdd,
            ID_BTN_EDIT => self.edit_selected_button(),
            ID_BTN_DEL => self.delete_selected_button(),
            ID_CTX_EDIT => {
                if let Some(id) = self.context_button.clone() {
                    self.select_quick_button(id);
                    Deferred::BtnEdit
                } else {
                    Deferred::None
                }
            }
            ID_CTX_DEL => {
                if let Some(id) = self.context_button.clone() {
                    self.select_quick_button(id);
                    Deferred::BtnDel
                } else {
                    Deferred::None
                }
            }
            ID_CTX_RUN => {
                if let Some(id) = self.context_button.clone() {
                    self.select_quick_button(id.clone());
                    self.fire_button(&id);
                }
                Deferred::None
            }
            ID_CM_SEND | ID_CM_CTX_SEND => {
                if let Some(id) = self.selected_cmd.clone() {
                    self.fire_command_node(&id, false);
                }
                Deferred::None
            }
            ID_CM_CTX_SEND_ALL => {
                if let Some(id) = self.selected_cmd.clone() {
                    self.fire_command_node(&id, true);
                }
                Deferred::None
            }
            ID_CM_NEW | ID_CM_CTX_NEW_CMD => {
                let parent = target_folder_for_selection(
                    &self.store.commands.items,
                    self.selected_cmd.as_deref(),
                );
                Deferred::CmdNewCmd(parent)
            }
            ID_CM_CTX_NEW_FOLDER => {
                let parent = target_folder_for_selection(
                    &self.store.commands.items,
                    self.selected_cmd.as_deref(),
                );
                Deferred::CmdNewFolder(parent)
            }
            ID_CM_CUT | ID_CM_CTX_CUT => {
                self.cmd_copy_or_cut(true);
                Deferred::None
            }
            ID_CM_COPY | ID_CM_CTX_COPY => {
                self.cmd_copy_or_cut(false);
                Deferred::None
            }
            ID_CM_PASTE | ID_CM_CTX_PASTE => {
                self.cmd_paste();
                Deferred::None
            }
            ID_CM_DEL | ID_CM_CTX_DEL => {
                if let Some(id) = self.selected_cmd.clone() {
                    Deferred::CmdDel(id)
                } else {
                    Deferred::None
                }
            }
            ID_CM_RENAME | ID_CM_CTX_RENAME => {
                if let Some(id) = self.selected_cmd.clone() {
                    Deferred::CmdRename(id)
                } else {
                    Deferred::None
                }
            }
            ID_CM_PROPS | ID_CM_CTX_PROPS => {
                if let Some(id) = self.selected_cmd.clone() {
                    Deferred::CmdProps(id)
                } else {
                    Deferred::None
                }
            }
            ID_CM_CTX_COPY_CONTENT => {
                if let Some(id) = self.selected_cmd.clone() {
                    self.cmd_copy_content_to_clipboard(&id);
                }
                Deferred::None
            }
            ID_CM_CTX_FILL_CMD => {
                if let Some(id) = self.selected_cmd.clone() {
                    self.cmd_fill_into_cmd_bar(&id);
                }
                Deferred::None
            }
            ID_EXIT => Deferred::Exit,
            _ => Deferred::None,
        }
    }

    fn on_notify(&mut self, lparam: LPARAM) {
        let hdr = unsafe { &*(lparam as *const NMHDR) };
        if hdr.hwndFrom != self.tree {
            return;
        }
        if hdr.code == NM_DBLCLK || hdr.code == NM_RETURN {
            let selected = self.selected_tree.clone().or_else(|| self.tree_selection());
            if let Some(TreeRef::Session(id)) = selected {
                if self.flyout_pane == Some(PaneId::Sessions) {
                    self.hide_flyout();
                }
                self.connect_session(&id);
                schedule_focus_terminal(self.hwnd);
            }
        } else if hdr.code == TVN_SELCHANGEDW {
            self.selected_tree = self.tree_selection();
        }
    }

    fn tree_selection(&self) -> Option<TreeRef> {
        unsafe {
            let item = SendMessageW(self.tree, TVM_GETNEXTITEM, TVGN_CARET as usize, 0);
            if item == 0 {
                return None;
            }
            let mut tv: TVITEMW = zeroed();
            tv.mask = TVIF_PARAM | TVIF_HANDLE;
            tv.hItem = item;
            SendMessageW(self.tree, TVM_GETITEMW, 0, &mut tv as *mut _ as isize);
            self.tree_refs.get(tv.lParam as usize).cloned()
        }
    }

    fn rebuild_tree(&mut self) {
        unsafe { SendMessageW(self.tree, TVM_DELETEITEM, 0, TVI_ROOT) };
        self.tree_refs.clear();
        let nodes = build_sidebar(
            &self.store.folders,
            &self.store.sessions,
            &self.sidebar_filter,
        );
        self.insert_nodes(TVI_ROOT, &nodes);
    }

    fn insert_nodes(&mut self, parent: HTREEITEM, nodes: &[SidebarNode]) {
        for node in nodes {
            match node {
                SidebarNode::Folder { id, name, children } => {
                    let item = self.insert_tree(parent, name, TreeRef::Folder(id.clone()));
                    self.insert_nodes(item, children);
                    unsafe { SendMessageW(self.tree, TVM_EXPAND, TVE_EXPAND as usize, item) };
                }
                SidebarNode::Session { id, label } => {
                    self.insert_tree(parent, label, TreeRef::Session(id.clone()));
                }
            }
        }
    }

    fn insert_tree(&mut self, parent: HTREEITEM, label: &str, refer: TreeRef) -> HTREEITEM {
        let index = self.tree_refs.len();
        self.tree_refs.push(refer);
        let mut text = wide_z(label);
        unsafe {
            let mut ins: TVINSERTSTRUCTW = zeroed();
            ins.hParent = parent;
            ins.hInsertAfter = TVI_LAST;
            ins.Anonymous.item.mask = TVIF_TEXT | TVIF_PARAM;
            ins.Anonymous.item.pszText = text.as_mut_ptr();
            ins.Anonymous.item.lParam = index as isize;
            SendMessageW(self.tree, TVM_INSERTITEMW, 0, &ins as *const _ as isize)
        }
    }

    fn rebuild_tabs(&mut self) {
        self.layout();
    }

    fn rebuild_quick_buttons(&mut self) {
        for (btn, _) in self.quick_btns.drain(..) {
            unsafe { DestroyWindow(btn) };
        }
        let inst = unsafe { GetModuleHandleW(null()) };
        let group = self.quick_group.clone();
        let buttons: Vec<_> = self
            .store
            .buttons
            .iter()
            .filter(|b| {
                group.eq_ignore_ascii_case("All")
                    || group.is_empty()
                    || b.group.eq_ignore_ascii_case(&group)
            })
            .cloned()
            .collect();
        for (i, button) in buttons.iter().enumerate() {
            let btn = unsafe {
                child(
                    self.hwnd,
                    inst,
                    w!("BUTTON"),
                    &button.label,
                    WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                    ID_BTN_BASE + i as i32,
                )
            };
            unsafe { chrome::subclass_button(btn) };
            self.quick_btns.push((btn, button.id.clone()));
        }
    }

    fn fill_theme_combo(&mut self) {
        unsafe { SendMessageW(self.theme_combo, CB_RESETCONTENT, 0, 0) };
        for theme in THEMES {
            combo_add(self.theme_combo, theme.label);
        }
        self.sync_theme_combo();
    }

    fn sync_theme_combo(&self) {
        let id = self.active_theme();
        let idx = THEMES.iter().position(|t| t.id == id).unwrap_or(2);
        unsafe { SendMessageW(self.theme_combo, CB_SETCURSEL, idx, 0) };
    }

    fn fill_group_combo(&mut self) {
        unsafe { SendMessageW(self.group_combo, CB_RESETCONTENT, 0, 0) };
        combo_add(self.group_combo, "All");
        let mut groups: Vec<String> = self
            .store
            .buttons
            .iter()
            .map(|b| b.group.clone())
            .filter(|g| !g.is_empty())
            .collect();
        groups.sort();
        groups.dedup();
        for g in &groups {
            combo_add(self.group_combo, g);
        }
        let want = if self.quick_group.is_empty() {
            "All".to_string()
        } else {
            self.quick_group.clone()
        };
        let idx = std::iter::once("All".to_string())
            .chain(groups)
            .position(|g| g == want)
            .unwrap_or(0);
        unsafe { SendMessageW(self.group_combo, CB_SETCURSEL, idx, 0) };
    }

    pub(super) fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub(super) fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    fn active_theme(&self) -> &str {
        self.active()
            .map(|t| t.theme.as_str())
            .unwrap_or(self.config.theme.as_str())
    }

    pub(super) fn send_input(&mut self, data: Vec<u8>) {
        let Some(tab) = self.active() else {
            return;
        };
        if tab.status != ConnStatus::Connected || data.is_empty() {
            return;
        }
        let id = tab.id;
        let mut vault_actions = None;
        if let Some(tab) = self.active_mut() {
            tab.parser.screen_mut().set_scrollback(0);
            tab.selection = None;
            let actions = tab.vault.feed_input_bytes(&data);
            if !actions.is_empty() {
                vault_actions = Some((tab.vault.generation, actions));
            }
        }
        self.backend.send(BackendCmd::Input { id, data });
        if let Some((gen, actions)) = vault_actions {
            self.handle_macvault_actions(id, gen, actions);
        }
        invalidate(self.term);
    }

    fn open_tab(&mut self, session: SessionConfig) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let rows = 24u16;
        let cols = 80u16;
        let parser = vt100::Parser::new(
            NonZeroU16::new(rows).unwrap(),
            NonZeroU16::new(cols).unwrap(),
            self.config.clamped_scrollback(),
        );
        let title = if session.name.is_empty() {
            session.display_target()
        } else {
            session.name.clone()
        };
        let logging = session.auto_log;
        let timestamps = session.timestamp_enabled;
        let font_size = if session.font_size > 0.0 {
            session.font_size
        } else {
            self.config.font_size
        };
        let theme = if session.theme.is_empty() {
            self.config.theme.clone()
        } else {
            session.theme.clone()
        };
        self.tabs.push(Tab {
            id,
            title,
            cursor_style: session.cursor_style.clone(),
            cursor_blink: session.cursor_blink,
            session: session.clone(),
            status: ConnStatus::Connecting,
            status_msg: String::new(),
            parser,
            logging,
            log_path: String::new(),
            timestamps,
            stamps: omnicrt_native::linestamps::LineStamps::new(
                self.config.clamped_scrollback() + rows as usize + 64,
            ),
            scrollback_cap: self.config.clamped_scrollback(),
            font_size,
            theme,
            cols,
            rows,
            selection: None,
            selecting: false,
            script_log: String::new(),
            script_running: false,
            reconnect_hint_pending: false,
            reconnect_hint_shown: false,
            vault: macvault_ui::TabVault::new(&session.encoding),
        });
        self.active = self.tabs.len() - 1;
        self.recreate_fonts();
        self.sync_term_grid(false);
        let (cols, rows) = self
            .active()
            .map(|t| (t.cols, t.rows))
            .unwrap_or((cols, rows));
        let data_dir = self.store.data_dir.clone();
        self.backend.send(BackendCmd::Connect {
            id,
            cfg: session.clone(),
            cols,
            rows,
            data_dir: data_dir.clone(),
        });
        if logging {
            self.backend.send(BackendCmd::SetLogging {
                id,
                enabled: true,
                data_dir,
                path: std::path::PathBuf::new(),
                mode: session.log_mode.clone(),
                timestamps: session.log_timestamp_enabled,
            });
        }
        self.rebuild_tabs();
        self.sync_theme_combo();
        schedule_focus_terminal(self.hwnd);
    }

    pub(super) fn connect_session(&mut self, id: &str) {
        if let Some(session) = self.store.session_by_id(id).cloned() {
            self.open_tab(session);
        }
    }

    pub(super) fn reconnect_if_down(&mut self) -> bool {
        let down = self
            .active()
            .is_some_and(|tab| matches!(tab.status, ConnStatus::Disconnected | ConnStatus::Error));
        if !down {
            return false;
        }
        self.reconnect();
        true
    }

    pub(super) fn reconnect(&mut self) {
        let Some(tab) = self.active() else {
            return;
        };
        if tab.status == ConnStatus::Connecting {
            return;
        }
        let id = tab.id;
        let cfg = tab.session.clone();
        let cols = tab.cols;
        let rows = tab.rows;
        self.backend.send(BackendCmd::Disconnect { id });
        self.backend.send(BackendCmd::Connect {
            id,
            cfg,
            cols,
            rows,
            data_dir: self.store.data_dir.clone(),
        });
        if let Some(tab) = self.active_mut() {
            tab.status = ConnStatus::Connecting;
            tab.status_msg = "Reconnecting…".into();
            tab.reconnect_hint_pending = false;
            tab.title = format!("{} · {}", tab.session.name, status_label(tab.status));
            let enc = tab.session.encoding.clone();
            tab.vault.reset(&enc);
        }
        self.rebuild_tabs();
        self.refresh_status();
    }

    fn disconnect(&mut self) {
        if let Some(tab) = self.active_mut() {
            let id = tab.id;
            let enc = tab.session.encoding.clone();
            tab.vault.reset(&enc);
            self.backend.send(BackendCmd::Disconnect { id });
        }
    }

    pub(super) fn default_log_dir(&self) -> std::path::PathBuf {
        let raw = self.config.log_dir.trim();
        if raw.is_empty() {
            self.store.data_dir.join("logs")
        } else {
            let path = std::path::PathBuf::from(raw);
            if path.is_absolute() {
                path
            } else {
                self.config_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join(path)
            }
        }
    }

    pub(super) fn save_log_defaults(&mut self, dir: String, mode: String, timestamps: bool) {
        self.config.log_dir = dir.trim().to_string();
        let mode = mode.trim().to_ascii_lowercase();
        self.config.log_mode = if matches!(mode.as_str(), "raw" | "clean" | "both") {
            mode
        } else {
            "clean".into()
        };
        self.config.log_timestamps = timestamps;
        self.save_config();
    }

    pub(super) fn log_status_line(&self) -> String {
        let Some(tab) = self.active() else {
            return "No active session — default settings only".into();
        };
        if tab.logging && !tab.log_path.is_empty() {
            format!("Logging to: {}", tab.log_path)
        } else if tab.logging {
            "Logging".into()
        } else {
            "Not logging".into()
        }
    }

    pub(super) fn suggested_log_filename(&self) -> String {
        let name = self
            .active()
            .map(|tab| {
                if tab.session.name.is_empty() {
                    tab.session.display_target()
                } else {
                    tab.session.name.clone()
                }
            })
            .unwrap_or_else(|| "session".into());
        omnicrt_native::logger::suggested_log_name(&name)
    }

    pub(super) fn start_session_log(
        &mut self,
        dir: &str,
        file_name: &str,
        mode: &str,
        timestamps: bool,
    ) -> Result<std::path::PathBuf, String> {
        let Some(tab) = self.active() else {
            return Err("No active session".into());
        };
        if tab.status != ConnStatus::Connected {
            return Err("Connect the session before logging".into());
        }
        let dir_path = if dir.trim().is_empty() {
            self.default_log_dir()
        } else {
            std::path::PathBuf::from(dir.trim())
        };
        let file_name = file_name.trim();
        let file_name = if file_name.is_empty() {
            self.suggested_log_filename()
        } else {
            file_name.to_string()
        };
        let path = log_file_in_dir(&dir_path, &file_name)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let id = tab.id;
        let mode_owned = if matches!(mode, "raw" | "clean" | "both") {
            mode.to_string()
        } else {
            "clean".into()
        };
        if let Some(tab) = self.active_mut() {
            tab.session.log_directory = dir_path.display().to_string();
            tab.session.log_mode = mode_owned.clone();
            tab.session.log_timestamp_enabled = timestamps;
            tab.logging = true;
            tab.log_path = path.display().to_string();
        }
        self.backend.send(BackendCmd::SetLogging {
            id,
            enabled: true,
            data_dir: self.store.data_dir.clone(),
            path: path.clone(),
            mode: mode_owned,
            timestamps,
        });
        self.layout();
        self.refresh_status();
        Ok(path)
    }

    pub(super) fn stop_session_log(&mut self) {
        let Some(tab) = self.active_mut() else {
            return;
        };
        let id = tab.id;
        tab.logging = false;
        self.backend.send(BackendCmd::SetLogging {
            id,
            enabled: false,
            data_dir: self.store.data_dir.clone(),
            path: std::path::PathBuf::new(),
            mode: String::new(),
            timestamps: false,
        });
        self.layout();
        self.refresh_status();
    }

    pub(super) fn open_log_folder(&self, dir: &str) {
        let path = if dir.trim().is_empty() {
            self.default_log_dir()
        } else {
            std::path::PathBuf::from(dir.trim())
        };
        let _ = std::fs::create_dir_all(&path);
        open_shell(&path);
    }

    pub(super) fn open_log_file(&self, dir: &str, file_name: &str) {
        let path = self.active().and_then(|tab| {
            if tab.log_path.is_empty() {
                None
            } else {
                Some(std::path::PathBuf::from(&tab.log_path))
            }
        });
        let path = path.unwrap_or_else(|| {
            let dir_path = if dir.trim().is_empty() {
                self.default_log_dir()
            } else {
                std::path::PathBuf::from(dir.trim())
            };
            dir_path.join(file_name.trim())
        });
        if path.is_file() {
            open_shell(&path);
        }
    }

    fn send_cmd_bar(&mut self) {
        let raw = get_text(self.cmd_edit);
        if raw.is_empty() {
            self.set_status("Command box is empty");
            return;
        }
        let connected = self
            .active()
            .map(|t| t.status == ConnStatus::Connected)
            .unwrap_or(false);
        if !connected {
            self.set_status("Connect a session before sending commands");
            return;
        }
        let mut normalized = raw.replace("\r\n", "\r").replace('\n', "\r");
        if !normalized.ends_with('\r') {
            normalized.push('\r');
        }
        self.send_input(normalized.into_bytes());
    }

    fn toggle_timestamps(&mut self) {
        if let Some(tab) = self.active_mut() {
            tab.timestamps = !tab.timestamps;
        }
        for btn in &self.toolbar {
            unsafe { InvalidateRect(*btn, null(), 0) };
        }
        self.sync_term_grid(true);
        invalidate(self.term);
    }

    pub(super) fn cycle_tab(&mut self, reverse: bool) {
        if self.tabs.is_empty() {
            return;
        }
        if reverse {
            self.active = if self.active == 0 {
                self.tabs.len() - 1
            } else {
                self.active - 1
            };
        } else {
            self.active = (self.active + 1) % self.tabs.len();
        }
        self.rebuild_tabs();
        self.sync_theme_combo();
        schedule_focus_terminal(self.hwnd);
    }

    pub(super) fn close_active_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let id = self.tabs[self.active].id;
        self.backend.send(BackendCmd::Disconnect { id });
        let mut closed = self.tabs.remove(self.active);
        closed.script_log.clear();
        closed.script_log.shrink_to_fit();
        drop(closed);
        self.tabs.shrink_to_fit();
        trim_working_set();
        if self.active >= self.tabs.len() && self.active > 0 {
            self.active -= 1;
        }
        self.rebuild_tabs();
        invalidate(self.term);
        schedule_focus_terminal(self.hwnd);
    }

    pub(super) fn zoom(&mut self, delta: i32) {
        let Some(tab) = self.active_mut() else {
            return;
        };
        tab.font_size = (tab.font_size + delta as f32).clamp(8.0, 36.0);
        self.config.font_size = tab.font_size;
        self.recreate_fonts();
        self.sync_term_grid(true);
        invalidate(self.term);
    }

    fn fire_button(&mut self, button_id: &str) {
        let Some(button) = self
            .store
            .buttons
            .iter()
            .find(|b| b.id == button_id)
            .cloned()
        else {
            return;
        };
        match button.action.as_str() {
            "hex" => match parse_hex(&button.content) {
                Ok(bytes) => {
                    if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
                        if let Some(tab) = self.active_mut() {
                            let enc = tab.session.encoding.clone();
                            tab.vault.reset(&enc);
                        }
                    }
                    self.send_input(bytes);
                }
                Err(err) => self.set_status(&err),
            },
            "script" => self.run_script(&button.content),
            _ => {
                let send_enter = button
                    .extra
                    .get("sendEnter")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let steps = unescape_steps(&button.content, send_enter);
                let has_pause = steps.iter().any(|s| matches!(s, SendStep::PauseMs(_)));
                if !has_pause {
                    let mut bytes = Vec::new();
                    for step in steps {
                        if let SendStep::Bytes(chunk) = step {
                            bytes.extend_from_slice(&chunk);
                        }
                    }
                    self.send_input(bytes);
                } else if let Some(tab) = self.active() {
                    if tab.status == ConnStatus::Connected {
                        let id = tab.id;
                        if let Some(tab) = self.active_mut() {
                            tab.parser.screen_mut().set_scrollback(0);
                            tab.selection = None;
                            let enc = tab.session.encoding.clone();
                            tab.vault.reset(&enc);
                        }
                        let tx = self.backend.sender();
                        std::thread::spawn(move || {
                            for step in steps {
                                match step {
                                    SendStep::Bytes(data) if !data.is_empty() => {
                                        if tx.send(BackendCmd::Input { id, data }).is_err() {
                                            break;
                                        }
                                    }
                                    SendStep::PauseMs(ms) => {
                                        std::thread::sleep(std::time::Duration::from_millis(ms));
                                    }
                                    _ => {}
                                }
                            }
                        });
                    }
                }
            }
        }
        if self
            .active()
            .map(|t| t.status != ConnStatus::Connected)
            .unwrap_or(true)
            && button.action != "script"
        {
            self.set_status(&format!("Selected {}", button.label));
        }
    }

    pub(super) fn run_script(&mut self, source: &str) {
        let Some(tab) = self.active_mut() else {
            self.set_status("Open a session before running a script");
            return;
        };
        if tab.status != ConnStatus::Connected {
            self.set_status("Connect a session before running a script");
            return;
        }
        tab.script_running = true;
        tab.script_log.clear();
        let enc = tab.session.encoding.clone();
        tab.vault.reset(&enc);
        let id = tab.id;
        self.backend.send(BackendCmd::RunScript {
            id,
            source: source.to_string(),
        });
    }

    pub(super) fn stop_script(&mut self) {
        if let Some(tab) = self.active() {
            let id = tab.id;
            self.backend.send(BackendCmd::StopScript { id });
        }
    }

    fn delete_selected(&mut self) {
        let Some(selected) = self.selected_tree.clone().or_else(|| self.tree_selection()) else {
            self.set_status("Select a session or folder");
            return;
        };
        match selected {
            TreeRef::Session(id) => {
                self.store.sessions.retain(|s| s.id != id);
                let _ = self.store.save_sessions();
            }
            TreeRef::Folder(id) if is_virtual_folder(&id) => {
                self.set_status("This group folder comes from session group names");
                return;
            }
            TreeRef::Folder(id) => {
                self.store.folders.retain(|f| f.id != id);
                for session in &mut self.store.sessions {
                    if session.parent_id == id {
                        session.parent_id.clear();
                    }
                }
                for folder in &mut self.store.folders {
                    if folder.parent_id == id {
                        folder.parent_id.clear();
                    }
                }
                let _ = self.store.save_folders();
                let _ = self.store.save_sessions();
            }
        }
        self.selected_tree = None;
        self.rebuild_tree();
    }

    fn delete_button(&mut self) {
        let Some(id) = self.selected_button_id.clone() else {
            self.set_status("Choose a quick button to delete");
            return;
        };
        self.store.buttons.retain(|b| b.id != id);
        let _ = self.store.save_buttons();
        self.selected_button_id = None;
        self.context_button = None;
        self.fill_group_combo();
        self.rebuild_quick_buttons();
        self.layout();
    }

    fn button_still_exists(&self, id: &str) -> bool {
        self.store.buttons.iter().any(|b| b.id == id)
    }

    fn select_quick_button(&mut self, id: String) {
        self.selected_button_id = Some(id);
        for (hwnd, _) in &self.quick_btns {
            unsafe { InvalidateRect(*hwnd, null(), 0) };
        }
    }

    fn edit_selected_button(&mut self) -> Deferred {
        if let Some(id) = self.selected_button_id.clone() {
            if self.button_still_exists(&id) {
                return Deferred::BtnEdit;
            }
        }
        self.popup_button_picker(false);
        Deferred::None
    }

    fn delete_selected_button(&mut self) -> Deferred {
        if let Some(id) = self.selected_button_id.clone() {
            if self.button_still_exists(&id) {
                return Deferred::BtnDel;
            }
        }
        self.popup_button_picker(true);
        Deferred::None
    }

    fn quick_button_at(&self, hwnd: HWND) -> Option<String> {
        self.quick_btns
            .iter()
            .find(|(h, _)| *h == hwnd)
            .map(|(_, id)| id.clone())
    }

    fn popup_button_picker(&mut self, delete: bool) {
        if self.quick_btns.is_empty() {
            self.set_status("No quick buttons in this group");
            return;
        }
        let anchor =
            unsafe { GetDlgItem(self.hwnd, if delete { ID_BTN_DEL } else { ID_BTN_EDIT }) };
        self.track_button_menu(anchor, false);
    }

    fn popup_button_context(&mut self, hwnd: HWND) {
        let Some(id) = self.quick_button_at(hwnd) else {
            return;
        };
        self.context_button = Some(id);
        self.track_button_menu(hwnd, true);
    }

    fn track_button_menu(&mut self, anchor: HWND, context: bool) {
        if anchor.is_null() {
            return;
        }
        unsafe {
            let mut rc: RECT = zeroed();
            GetWindowRect(anchor, &mut rc);
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            if context {
                append_menu(
                    menu,
                    ID_CTX_EDIT,
                    "Edit Button / 编辑按钮",
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CTX_DEL,
                    "Delete Button / 删除按钮",
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CTX_RUN,
                    "Run Command / 发送命令",
                    &mut self.menu_labels,
                );
            } else {
                let delete = GetDlgCtrlID(anchor) == ID_BTN_DEL;
                for (i, (_, id)) in self.quick_btns.iter().enumerate() {
                    let label = self
                        .store
                        .buttons
                        .iter()
                        .find(|b| b.id == *id)
                        .map(|b| b.label.clone())
                        .unwrap_or_else(|| format!("Button {}", i + 1));
                    let cmd = if delete {
                        ID_BTN_PICK_DEL + i as i32
                    } else {
                        ID_BTN_PICK_EDIT + i as i32
                    };
                    append_menu(menu, cmd, &label, &mut self.menu_labels);
                }
            }
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                rc.left,
                rc.bottom,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            self.menu_labels.clear();
            schedule_focus_terminal(self.hwnd);
        }
    }

    pub(super) fn reload_store(&mut self) {
        let dir = self.config.resolved_data_dir(&self.config_path);
        self.store = Store::load(dir);
        self.vault_state = macvault_ui::VaultState::Unloaded;
        self.pending_vault_updates.clear();
        for tab in &mut self.tabs {
            let enc = tab.session.encoding.clone();
            tab.vault.reset(&enc);
        }
        self.rebuild_tree();
        self.rebuild_cmd_tree();
        self.fill_group_combo();
        self.rebuild_quick_buttons();
        self.layout();
    }

    pub(super) fn focus_terminal_now(&self) {
        if !self.term.is_null() && !self.tabs.is_empty() {
            unsafe { SetFocus(self.term) };
        }
    }

    fn activate_cmd_filter(&mut self) {
        self.pane_cfg.cmd_visible = true;
        if self.pane_cfg.cmd_pos != CmdPanePos::RightEdge {
            self.sidebar_collapsed = false;
            self.config.sidebar_collapsed = false;
        }
        if !self.pane_cfg.cmd_pinned {
            self.flyout_pane = Some(PaneId::Commands);
            self.flyout_leave_tick = None;
        }
        self.layout();
        unsafe {
            SetFocus(self.cmd_filter);
            SendMessageW(self.cmd_filter, EM_SETSEL, 0, -1);
        }
    }

    pub(super) fn select_cmd_node(&mut self, id: Option<String>) {
        self.selected_cmd = id;
        self.update_cmd_toolbar_state();
        if !self.cmd_tree.is_null() {
            invalidate(self.cmd_tree);
        }
    }

    pub(super) fn update_cmd_toolbar_state(&self) {
        let sel_node = self
            .selected_cmd
            .as_deref()
            .and_then(|id| find_node(&self.store.commands.items, id));
        let has_sel = sel_node.is_some();
        let is_cmd = sel_node.map(|n| n.is_command()).unwrap_or(false);
        let has_clip = self.cmd_clipboard.is_some();
        let states = [
            is_cmd,   // ID_CM_SEND
            true,     // ID_CM_NEW
            has_sel,  // ID_CM_CUT
            has_sel,  // ID_CM_COPY
            has_clip, // ID_CM_PASTE
            has_sel,  // ID_CM_DEL
            has_sel,  // ID_CM_PROPS
        ];
        for (btn, enabled) in self.cmd_toolbar.iter().zip(states.iter()) {
            unsafe {
                EnableWindow(*btn, if *enabled { 1 } else { 0 });
                InvalidateRect(*btn, null(), 0);
            }
        }
    }

    pub(super) fn rebuild_cmd_tree(&mut self) {
        self.cmd_rows = flatten_filtered(&self.store.commands.items, &self.cmd_filter_text);
        if let Some(sel) = self.selected_cmd.as_deref() {
            if !self.cmd_rows.iter().any(|r| r.id == sel) {
                self.selected_cmd = None;
            }
        }
        cmdtree::clamp_scroll(self);
        self.update_cmd_toolbar_state();
        if !self.cmd_tree.is_null() {
            invalidate(self.cmd_tree);
        }
    }

    pub(super) fn cmd_drop_move(&mut self, src_id: &str, target: DropTarget) {
        if move_node(&mut self.store.commands.items, src_id, target) {
            let _ = self.store.save_commands();
            self.selected_cmd = Some(src_id.to_string());
            self.rebuild_cmd_tree();
            cmdtree::ensure_selected_visible(self);
        }
    }

    fn cmd_copy_or_cut(&mut self, is_cut: bool) {
        let Some(id) = self.selected_cmd.as_deref() else {
            return;
        };
        if let Some(node) = find_node(&self.store.commands.items, id).cloned() {
            let name = node.name().to_string();
            self.cmd_clipboard = Some(CmdClipboard { node, is_cut });
            self.update_cmd_toolbar_state();
            self.set_status(&format!(
                "{}：{}",
                if is_cut { "已剪切" } else { "已复制" },
                name
            ));
        }
    }

    fn cmd_paste(&mut self) {
        let Some(clip) = self.cmd_clipboard.clone() else {
            return;
        };
        let target_folder = target_folder_for_selection(
            &self.store.commands.items,
            self.selected_cmd.as_deref(),
        );
        if let Some(new_id) = paste_node(
            &mut self.store.commands.items,
            &target_folder,
            &clip.node,
            clip.is_cut,
        ) {
            if clip.is_cut {
                self.cmd_clipboard = None;
            }
            let _ = self.store.save_commands();
            self.selected_cmd = Some(new_id);
            self.rebuild_cmd_tree();
            cmdtree::ensure_selected_visible(self);
        } else if clip.is_cut {
            self.set_status("无法将文件夹移动到自身或其子文件夹内");
        }
    }

    fn cmd_delete(&mut self, id: &str) {
        if remove_node(&mut self.store.commands.items, id).is_some() {
            if self
                .cmd_clipboard
                .as_ref()
                .map(|c| c.node.id() == id)
                .unwrap_or(false)
            {
                self.cmd_clipboard = None;
            }
            if self.selected_cmd.as_deref() == Some(id) {
                self.selected_cmd = None;
            }
            let _ = self.store.save_commands();
            self.rebuild_cmd_tree();
        }
    }

    fn cmd_copy_content_to_clipboard(&mut self, id: &str) {
        if let Some(CommandNode::Command { name, content, .. }) =
            find_node(&self.store.commands.items, id)
        {
            let crlf = content.replace("\r\n", "\n").replace('\n', "\r\n");
            clipboard_set(self.hwnd, &crlf);
            self.set_status(&format!("已复制命令内容：{}", name));
        }
    }

    fn cmd_fill_into_cmd_bar(&mut self, id: &str) {
        if let Some(CommandNode::Command { name, content, .. }) =
            find_node(&self.store.commands.items, id).cloned()
        {
            if !self.cmd_bar_visible {
                self.cmd_bar_visible = true;
                self.layout();
            }
            let crlf = content.replace("\r\n", "\n").replace('\n', "\r\n");
            set_text(self.cmd_edit, &crlf);
            unsafe { SetFocus(self.cmd_edit) };
            self.set_status(&format!("已填入命令框：{}", name));
        }
    }

    fn send_steps_to_tab(&mut self, tab_idx: usize, steps: Vec<SendStep>) {
        if steps.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        if tab.status != ConnStatus::Connected {
            return;
        }
        let id = tab.id;
        tab.parser.screen_mut().set_scrollback(0);
        tab.selection = None;
        let has_pause = steps.iter().any(|s| matches!(s, SendStep::PauseMs(_)));
        if !has_pause {
            let mut bytes = Vec::new();
            for step in steps {
                if let SendStep::Bytes(chunk) = step {
                    bytes.extend_from_slice(&chunk);
                }
            }
            if !bytes.is_empty() {
                let actions = tab.vault.feed_input_bytes(&bytes);
                let gen = tab.vault.generation;
                self.backend.send(BackendCmd::Input { id, data: bytes });
                if !actions.is_empty() {
                    self.handle_macvault_actions(id, gen, actions);
                }
            }
        } else {
            let enc = tab.session.encoding.clone();
            tab.vault.reset(&enc);
            let tx = self.backend.sender();
            std::thread::spawn(move || {
                for step in steps {
                    match step {
                        SendStep::Bytes(data) if !data.is_empty() => {
                            if tx.send(BackendCmd::Input { id, data }).is_err() {
                                break;
                            }
                        }
                        SendStep::PauseMs(ms) => {
                            std::thread::sleep(std::time::Duration::from_millis(ms));
                        }
                        _ => {}
                    }
                }
            });
        }
        invalidate(self.term);
    }

    pub(super) fn fire_command_node(&mut self, id: &str, all_sessions: bool) {
        let Some(CommandNode::Command {
            name,
            action,
            content,
            ..
        }) = find_node(&self.store.commands.items, id).cloned()
        else {
            return;
        };
        match action {
            CommandAction::Script => {
                if all_sessions {
                    let connected_idxs: Vec<usize> = self
                        .tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.status == ConnStatus::Connected)
                        .map(|(i, _)| i)
                        .collect();
                    if connected_idxs.is_empty() {
                        self.set_status("请先连接会话再运行脚本");
                        return;
                    }
                    let count = connected_idxs.len();
                    for idx in connected_idxs {
                        let tab = &mut self.tabs[idx];
                        tab.script_running = true;
                        tab.script_log.clear();
                        let enc = tab.session.encoding.clone();
                        tab.vault.reset(&enc);
                        let tid = tab.id;
                        self.backend.send(BackendCmd::RunScript {
                            id: tid,
                            source: content.clone(),
                        });
                    }
                    self.set_status(&format!("已在 {} 个会话运行脚本：{}", count, name));
                } else {
                    self.run_script(&content);
                }
            }
            CommandAction::Send => {
                let steps = prepare_send_steps(&content);
                if steps.is_empty() {
                    self.set_status("命令内容为空");
                    return;
                }
                if all_sessions {
                    let connected_idxs: Vec<usize> = self
                        .tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.status == ConnStatus::Connected)
                        .map(|(i, _)| i)
                        .collect();
                    if connected_idxs.is_empty() {
                        self.set_status("请先连接会话再发送命令");
                        return;
                    }
                    let count = connected_idxs.len();
                    for idx in connected_idxs {
                        self.send_steps_to_tab(idx, steps.clone());
                    }
                    self.set_status(&format!("已发送到 {} 个会话：{}", count, name));
                } else {
                    let connected = self
                        .active()
                        .map(|t| t.status == ConnStatus::Connected)
                        .unwrap_or(false);
                    if !connected {
                        self.set_status("请先连接会话再发送命令");
                        return;
                    }
                    self.send_steps_to_tab(self.active, steps);
                }
            }
        }
        if self.flyout_pane == Some(PaneId::Commands) {
            self.hide_flyout();
        }
        self.focus_terminal_now();
    }

    pub(super) fn popup_cmd_context(&mut self, pt: POINT) {
        let sel_node = self
            .selected_cmd
            .as_deref()
            .and_then(|id| find_node(&self.store.commands.items, id));
        let is_cmd = sel_node.map(|n| n.is_command()).unwrap_or(false);
        let has_sel = sel_node.is_some();
        let has_clip = self.cmd_clipboard.is_some();
        unsafe {
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            if is_cmd {
                append_menu(menu, ID_CM_CTX_SEND, "发送命令", &mut self.menu_labels);
                append_menu(
                    menu,
                    ID_CM_CTX_SEND_ALL,
                    "发送命令到所有会话",
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CM_CTX_COPY_CONTENT,
                    "复制命令内容",
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CM_CTX_FILL_CMD,
                    "填入命令框",
                    &mut self.menu_labels,
                );
                append_separator(menu);
            }
            append_menu(menu, ID_CM_CTX_NEW_CMD, "新建命令...", &mut self.menu_labels);
            append_menu(
                menu,
                ID_CM_CTX_NEW_FOLDER,
                "新建文件夹...",
                &mut self.menu_labels,
            );
            append_separator(menu);
            if has_sel {
                append_menu(menu, ID_CM_CTX_CUT, "剪切	Ctrl+X", &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_COPY, "复制	Ctrl+C", &mut self.menu_labels);
            }
            if has_clip {
                append_menu(menu, ID_CM_CTX_PASTE, "粘贴	Ctrl+V", &mut self.menu_labels);
            }
            if has_sel {
                append_separator(menu);
                append_menu(menu, ID_CM_CTX_RENAME, "重命名	F2", &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_DEL, "删除	Del", &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_PROPS, "属性...", &mut self.menu_labels);
            }
            self.menu_active = true;
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            );
            self.menu_active = false;
            DestroyMenu(menu);
            self.menu_labels.clear();
        }
    }

    fn toolbar_captions(&self) -> Vec<String> {
        let tftp = if self.tftp_running() {
            "TFTP: ON"
        } else {
            "TFTP"
        };
        [
            "☰",
            "Menu",
            "Quick Connect",
            "Reconnect",
            "Disconnect",
            if self.active().map(|t| t.logging).unwrap_or(false) {
                "Log: ON"
            } else {
                "Log"
            },
            "Timestamps",
            "Script",
            "Data",
            tftp,
            "Creds",
            "Notes",
            "Tools",
            "AI",
        ]
        .into_iter()
        .map(str::to_string)
        .collect()
    }

    pub(super) fn tftp_running(&self) -> bool {
        self.tftp.is_some()
    }

    pub(super) fn tftp_root_path(&self) -> std::path::PathBuf {
        let raw = self.config.tftp_root.trim();
        if raw.is_empty() {
            self.config
                .resolved_data_dir(&self.config_path)
                .join("tftp")
        } else {
            let path = std::path::PathBuf::from(raw);
            if path.is_absolute() {
                path
            } else {
                self.config_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join(path)
            }
        }
    }

    pub(super) fn tftp_status_line(&self) -> String {
        if let Some(server) = &self.tftp {
            format!("Running on {}", server.address())
        } else {
            "Stopped".into()
        }
    }

    pub(super) fn tftp_log_text(&self) -> String {
        self.tftp
            .as_ref()
            .map(|server| server.events().join("\r\n"))
            .unwrap_or_default()
    }

    pub(super) fn save_tftp_settings(
        &mut self,
        bind: String,
        port: u16,
        root: String,
        upload: bool,
        download: bool,
        overwrite: bool,
    ) {
        self.config.tftp_bind = if bind.trim().is_empty() {
            "0.0.0.0".into()
        } else {
            bind.trim().to_string()
        };
        self.config.tftp_port = port;
        self.config.tftp_root = root.trim().to_string();
        self.config.tftp_allow_upload = upload;
        self.config.tftp_allow_download = download;
        self.config.tftp_overwrite = overwrite;
        self.save_config();
    }

    pub(super) fn start_tftp(&mut self) -> Result<(), String> {
        self.stop_tftp();
        let settings = TftpSettings {
            bind_ip: self.config.tftp_bind.clone(),
            port: self.config.tftp_port,
            root: self.tftp_root_path(),
            allow_upload: self.config.tftp_allow_upload,
            allow_download: self.config.tftp_allow_download,
            overwrite: self.config.tftp_overwrite,
        };
        let server = TftpServer::start(settings)?;
        self.tftp = Some(server);
        self.layout();
        self.refresh_status();
        Ok(())
    }

    pub(super) fn stop_tftp(&mut self) {
        let stopped = self.tftp.is_some();
        if let Some(mut server) = self.tftp.take() {
            server.stop();
        }
        if !self.hwnd.is_null() {
            self.layout();
            self.refresh_status();
        }
        if stopped {
            trim_working_set();
        }
    }

    pub(super) fn clear_tftp_log(&mut self) {
        if let Some(server) = &self.tftp {
            server.clear_events();
        }
    }

    pub(super) fn refresh_tftp_dialog(&mut self) {
        if self.tftp_log_hwnd.is_null() {
            return;
        }
        let log = self.tftp_log_text();
        let status = self.tftp_status_line();
        set_text(self.tftp_log_hwnd, &log);
        if !self.tftp_status_hwnd.is_null() {
            set_text(self.tftp_status_hwnd, &status);
        }
        if !self.tftp_toggle_hwnd.is_null() {
            set_text(
                self.tftp_toggle_hwnd,
                if self.tftp_running() { "Stop" } else { "Start" },
            );
        }
    }

    pub(super) fn open_tftp_folder(&mut self) {
        let root = self.tftp_root_path();
        let _ = std::fs::create_dir_all(&root);
        let _ = std::process::Command::new("explorer").arg(&root).spawn();
    }

    pub(super) fn set_status(&mut self, text: &str) {
        self.status_text = text.to_string();
        if !self.status.is_null() {
            set_text(self.status, text);
        }
    }

    fn save_config(&mut self) {
        self.config.sidebar_collapsed = self.sidebar_collapsed;
        self.config.quick_button_group = self.quick_group.clone();
        self.pane_cfg.save_to_extra(&mut self.config.extra);
        let _ = self.config.save(&self.config_path);
    }

    pub(super) fn save_pane_config(&mut self) {
        self.pane_cfg.save_to_extra(&mut self.config.extra);
        let _ = self.config.save(&self.config_path);
    }

    fn recreate_fonts(&mut self) {
        unsafe {
            if !self.term_font.is_null() {
                DeleteObject(self.term_font as HGDIOBJ);
                self.term_font = null_mut();
            }
        }
        let font_size = self
            .active()
            .map(|t| t.font_size)
            .unwrap_or(self.config.font_size)
            .max(8.0);
        let px = ((font_size * self.dpi as f32) / 96.0).round() as i32;
        let ui_px = ((13.0 * self.dpi as f32) / 96.0).round() as i32;
        unsafe {
            self.term_font = create_font(-px.max(8), true, w!("Cascadia Mono"));
            if !font_face_contains(self.hwnd, self.term_font, "cascadia") {
                DeleteObject(self.term_font as HGDIOBJ);
                self.term_font = create_font(-px.max(8), true, w!("Consolas"));
            }
            // Open dialogs hold the UI font handle, so only rebuild it when the
            // DPI actually changed, and hand dialogs the new one before freeing.
            if !self.ui_font.is_null() && self.ui_font_px == ui_px {
                self.measure_font();
                return;
            }
            let old_ui = self.ui_font;
            let old_vert = self.ui_font_vert;
            self.ui_font_px = ui_px;
            let mut ui_face = w!("Microsoft YaHei UI");
            self.ui_font = create_font(-ui_px.max(11), false, ui_face);
            if !font_face_contains(self.hwnd, self.ui_font, "yahei")
                && !font_face_contains(self.hwnd, self.ui_font, "雅黑")
            {
                DeleteObject(self.ui_font as HGDIOBJ);
                ui_face = w!("Microsoft YaHei");
                self.ui_font = create_font(-ui_px.max(11), false, ui_face);
            }
            if !font_face_contains(self.hwnd, self.ui_font, "yahei")
                && !font_face_contains(self.hwnd, self.ui_font, "雅黑")
            {
                DeleteObject(self.ui_font as HGDIOBJ);
                ui_face = w!("Segoe UI");
                self.ui_font = create_font(-ui_px.max(11), false, ui_face);
            }
            self.ui_font_vert = create_rotated_font(-ui_px.max(11), 2700, ui_face);
            if !old_vert.is_null() {
                DeleteObject(old_vert as HGDIOBJ);
            }
            self.apply_ui_font();
            dialogs::reapply_ui_font(old_ui, self.ui_font);
            if !old_ui.is_null() {
                DeleteObject(old_ui as HGDIOBJ);
            }
        }
        self.measure_font();
    }

    unsafe fn apply_ui_font(&self) {
        let font = self.ui_font as usize;
        for h in self
            .toolbar
            .iter()
            .chain(self.side_btns.iter())
            .chain(self.cmd_toolbar.iter())
            .chain(self.qbar_btns.iter())
            .chain(self.quick_btns.iter().map(|(h, _)| h))
        {
            SendMessageW(*h, WM_SETFONT, font, 1);
        }
        for h in [
            self.search,
            self.tree,
            self.cmd_filter,
            self.theme_combo,
            self.group_combo,
            self.status,
        ] {
            if !h.is_null() {
                SendMessageW(h, WM_SETFONT, font, 1);
            }
        }
    }

    pub(super) fn active_theme_id(&self) -> &str {
        self.active_theme()
    }

    fn paint_frame(&self, hdc: HDC) {
        let theme = theme_by_id(self.active_theme());
        let mut rc: RECT = unsafe { zeroed() };
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
            let brush = if self.panel_brush.is_null() {
                CreateSolidBrush(theme.panel.to_colorref())
            } else {
                self.panel_brush
            };
            FillRect(hdc, &rc, brush);
            if self.panel_brush.is_null() {
                DeleteObject(brush as HGDIOBJ);
            }
            let sep_y = (dp(self.dpi, 36) - 1).max(0);
            if sep_y < rc.bottom {
                let sep_rc = RECT {
                    left: rc.left,
                    top: sep_y,
                    right: rc.right,
                    bottom: sep_y + 1,
                };
                let sep_br = CreateSolidBrush(chrome::mix(theme.fg, theme.panel).to_colorref());
                FillRect(hdc, &sep_rc, sep_br);
                DeleteObject(sep_br as HGDIOBJ);
            }
        }
    }

    fn color_control(&self, hdc: HDC, msg: u32) -> LRESULT {
        let theme = theme_by_id(self.active_theme());
        unsafe {
            SetTextColor(hdc, theme.fg.to_colorref());
            let bg = if msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX {
                theme.bg
            } else {
                theme.panel
            };
            SetBkColor(hdc, bg.to_colorref());
            SetBkMode(hdc, OPAQUE as i32);
            let brush = if msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX {
                self.edit_brush
            } else {
                self.panel_brush
            };
            brush as LRESULT
        }
    }

    fn popup_tools_menu(&mut self) {
        unsafe {
            let btn = GetDlgItem(self.hwnd, ID_TOOLS);
            let mut rc: RECT = zeroed();
            GetWindowRect(btn, &mut rc);
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            for (i, tool) in self.store.tools.iter().take(200).enumerate() {
                let label = if tool.name.trim().is_empty() {
                    tool.path.clone()
                } else {
                    tool.name.clone()
                };
                append_menu(menu, ID_EXT_TOOL_BASE + i as i32, &label, &mut self.menu_labels);
            }
            if !self.store.tools.is_empty() {
                AppendMenuW(
                    menu,
                    MF_SEPARATOR | MF_OWNERDRAW,
                    0,
                    MENU_SEPARATOR as *const u16,
                );
            }
            append_menu(menu, ID_TOOLS_MANAGE, "管理外部工具...", &mut self.menu_labels);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                rc.left,
                rc.bottom,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            self.menu_labels.clear();
            schedule_focus_terminal(self.hwnd);
        }
    }

    /// Right-click menu over a terminal selection; returns the chosen id or 0.
    pub(super) fn popup_term_menu(&mut self, x: i32, y: i32) -> i32 {
        unsafe {
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            append_menu(menu, ID_TERM_COPY, "复制", &mut self.menu_labels);
            append_menu(menu, ID_TERM_AI_PARSE, "AI 解析选中内容    Ctrl+Shift+A", &mut self.menu_labels);
            append_menu(menu, ID_TERM_AI_FILL, "填入 AI 输入框（补充问题后再发）", &mut self.menu_labels);
            AppendMenuW(menu, MF_SEPARATOR | MF_OWNERDRAW, 0, MENU_SEPARATOR as *const u16);
            append_menu(menu, ID_TERM_PASTE, "粘贴", &mut self.menu_labels);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                x,
                y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            self.menu_labels.clear();
            cmd
        }
    }

    fn popup_menu(&mut self) {
        unsafe {
            let btn = GetDlgItem(self.hwnd, ID_MENU);
            let mut rc: RECT = zeroed();
            GetWindowRect(btn, &mut rc);
            self.menu_labels.clear();
            let vault_on = self.onu_vault_enabled();
            let menu = build_menu(
                &mut self.menu_labels,
                vault_on,
                self.pane_cfg.cmd_visible,
                self.pane_cfg.cmd_pos,
            );
            self.menu_active = true;
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                rc.left,
                rc.bottom,
                0,
                self.hwnd,
                null(),
            );
            self.menu_active = false;
            DestroyMenu(menu);
            self.menu_labels.clear();
            schedule_focus_terminal(self.hwnd);
        }
    }

    pub(super) fn menu_label(&self, index: usize) -> Option<&str> {
        self.menu_labels.get(index).map(String::as_str)
    }

    fn measure_menu_item(&self, mis: &mut MEASUREITEMSTRUCT) {
        unsafe {
            if mis.itemData == MENU_SEPARATOR {
                mis.itemWidth = 80;
                mis.itemHeight = dp(self.dpi, 8) as u32;
                return;
            }
            let Some(label) = self.menu_labels.get(mis.itemData) else {
                mis.itemWidth = 80;
                mis.itemHeight = dp(self.dpi, 26) as u32;
                return;
            };
            let wide = wide_z(label);
            let len = wide.len().saturating_sub(1) as i32;
            let hdc = GetDC(self.hwnd);
            let old = SelectObject(hdc, self.ui_font as HGDIOBJ);
            let mut size: SIZE = zeroed();
            GetTextExtentPoint32W(hdc, wide.as_ptr(), len, &mut size);
            SelectObject(hdc, old);
            ReleaseDC(self.hwnd, hdc);
            mis.itemWidth = (size.cx + dp(self.dpi, 36)).max(140) as u32;
            mis.itemHeight = dp(self.dpi, 26) as u32;
        }
    }

    fn apply_theme(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let theme = theme_by_id(self.active_theme());
        self.drop_brushes();
        dialogs::retheme_open_dialogs();
        unsafe {
            self.panel_brush = CreateSolidBrush(theme.panel.to_colorref());
            self.edit_brush = CreateSolidBrush(theme.bg.to_colorref());
            let dark: i32 = if theme.id == "light" { 0 } else { 1 };
            let _ = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.hwnd,
                windows_sys::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            // Windows 10 before 20H1 used attribute 19.
            let _ = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.hwnd,
                19,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            if !self.tree.is_null() {
                SendMessageW(
                    self.tree,
                    TVM_SETBKCOLOR,
                    0,
                    theme.panel.to_colorref() as isize,
                );
                SendMessageW(
                    self.tree,
                    TVM_SETTEXTCOLOR,
                    0,
                    theme.fg.to_colorref() as isize,
                );
                SendMessageW(
                    self.tree,
                    TVM_SETLINECOLOR,
                    0,
                    chrome::mix(theme.fg, theme.panel).to_colorref() as isize,
                );
            }
            InvalidateRect(self.hwnd, null(), 1);
            if !self.term.is_null() {
                InvalidateRect(self.term, null(), 0);
            }
            if !self.tabbar.is_null() {
                InvalidateRect(self.tabbar, null(), 0);
            }
            if !self.splitter.is_null() {
                InvalidateRect(self.splitter, null(), 0);
            }
            if !self.cmd_splitter.is_null() {
                InvalidateRect(self.cmd_splitter, null(), 0);
            }
            if !self.notes_splitter.is_null() {
                InvalidateRect(self.notes_splitter, null(), 0);
            }
            for h in [
                self.sess_pane,
                self.cmd_pane,
                self.left_strip,
                self.right_strip,
                self.cmd_split_v,
                self.stack_split_h,
                self.cmd_edit,
                self.cmd_send,
                self.cmd_clear,
                self.cmd_filter,
                self.cmd_tree,
                self.cmd_tree_state.tip_hwnd,
            ] {
                if !h.is_null() {
                    InvalidateRect(h, null(), 1);
                }
            }
            for btn in self
                .toolbar
                .iter()
                .chain(self.side_btns.iter())
                .chain(self.cmd_toolbar.iter())
                .chain(self.qbar_btns.iter())
                .chain(self.quick_btns.iter().map(|(h, _)| h))
            {
                InvalidateRect(*btn, null(), 0);
            }
        }
    }

    fn drop_brushes(&mut self) {
        unsafe {
            if !self.panel_brush.is_null() {
                DeleteObject(self.panel_brush as HGDIOBJ);
                self.panel_brush = null_mut();
            }
            if !self.edit_brush.is_null() {
                DeleteObject(self.edit_brush as HGDIOBJ);
                self.edit_brush = null_mut();
            }
        }
    }

    pub(super) fn paint_tabs(&mut self, hwnd: HWND, hdc: HDC) {
        let theme = theme_by_id(self.active_theme());
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(hwnd, &mut rc) };
        self.tab_hits.clear();
        unsafe {
            let brush = CreateSolidBrush(theme.panel.to_colorref());
            FillRect(hdc, &rc, brush);
            DeleteObject(brush as HGDIOBJ);
            SelectObject(hdc, self.ui_font as HGDIOBJ);
            SetBkMode(hdc, TRANSPARENT as i32);
        }
        if self.tabs.is_empty() {
            unsafe {
                SetTextColor(hdc, chrome::mix(theme.fg, theme.panel).to_colorref());
                let text = utf16("No session");
                TextOutW(
                    hdc,
                    dp(self.dpi, 8),
                    dp(self.dpi, 6),
                    text.as_ptr(),
                    text.len() as i32,
                );
            }
            return;
        }
        let mut x = dp(self.dpi, 4);
        let h = rc.bottom - rc.top;
        for (i, tab) in self.tabs.iter().enumerate() {
            let title = if tab.session.name.is_empty() {
                tab.session.display_target()
            } else {
                tab.session.name.clone()
            };
            let tw = self.measure_ui(&title);
            let width = (tw + dp(self.dpi, 36)).clamp(dp(self.dpi, 90), dp(self.dpi, 220));
            let active = i == self.active;
            let fill = if active { theme.bg } else { theme.panel };
            let rect = RECT {
                left: x,
                top: dp(self.dpi, 3),
                right: x + width,
                bottom: h - 1,
            };
            unsafe {
                let brush = CreateSolidBrush(fill.to_colorref());
                FillRect(hdc, &rect, brush);
                DeleteObject(brush as HGDIOBJ);
                let dot = CreateSolidBrush(chrome::status_color(tab.status).to_colorref());
                let dot_rc = RECT {
                    left: x + dp(self.dpi, 8),
                    top: h / 2 - dp(self.dpi, 4),
                    right: x + dp(self.dpi, 16),
                    bottom: h / 2 + dp(self.dpi, 4),
                };
                FillRect(hdc, &dot_rc, dot);
                DeleteObject(dot as HGDIOBJ);
                SetTextColor(hdc, theme.fg.to_colorref());
                let wide = utf16(&title);
                let mut text_rc = RECT {
                    left: x + dp(self.dpi, 20),
                    top: rect.top,
                    right: rect.right - dp(self.dpi, 18),
                    bottom: rect.bottom,
                };
                DrawTextW(
                    hdc,
                    wide.as_ptr(),
                    wide.len() as i32,
                    &mut text_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                SetTextColor(hdc, chrome::mix(theme.fg, theme.panel).to_colorref());
                let close = utf16("×");
                TextOutW(
                    hdc,
                    rect.right - dp(self.dpi, 16),
                    dp(self.dpi, 5),
                    close.as_ptr(),
                    close.len() as i32,
                );
                if active {
                    let accent = CreateSolidBrush(theme.accent.to_colorref());
                    let line = RECT {
                        left: rect.left,
                        top: h - dp(self.dpi, 2),
                        right: rect.right,
                        bottom: h,
                    };
                    FillRect(hdc, &line, accent);
                    DeleteObject(accent as HGDIOBJ);
                }
            }
            self.tab_hits
                .push((rect.left, rect.right, rect.right - dp(self.dpi, 18)));
            x += width + dp(self.dpi, 2);
        }
    }

    pub(super) fn click_tab(&mut self, x: i32, _y: i32, middle: bool) {
        let hit = self
            .tab_hits
            .iter()
            .position(|(left, right, _)| x >= *left && x < *right);
        let Some(idx) = hit else {
            return;
        };
        let close_at = self.tab_hits[idx].2;
        if middle || x >= close_at {
            self.active = idx;
            self.close_active_tab();
        } else {
            self.active = idx;
            self.sync_theme_combo();
            self.recreate_fonts();
            self.apply_theme();
            self.sync_term_grid(true);
            self.layout();
        }
        schedule_focus_terminal(self.hwnd);
    }

    pub(super) fn drag_splitter(&mut self, x: i32) {
        let left_origin = self
            .last_layout
            .as_ref()
            .and_then(|l| l.left_strip.map(|r| r.right))
            .unwrap_or(0);
        let phys = (x - left_origin).max(0);
        let logical = (phys * 96 / self.dpi.max(1) as i32).clamp(160, 520);
        if logical != self.pane_cfg.session_width {
            self.pane_cfg.session_width = logical;
            self.layout();
        }
    }

    pub(super) fn save_sidebar_width(&mut self) {
        self.save_pane_config();
    }

    pub(super) fn drag_cmd_pane_splitter_v(&mut self, x: i32) {
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right - rc.left;
        let phys = if self.pane_cfg.cmd_pos == CmdPanePos::RightEdge {
            let right_bound = self
                .last_layout
                .as_ref()
                .and_then(|l| l.right_strip.map(|r| r.left))
                .unwrap_or(w);
            (right_bound - x).max(0)
        } else {
            let cmd_left = self
                .last_layout
                .as_ref()
                .and_then(|l| l.cmd_pane.map(|r| r.left))
                .unwrap_or(0);
            (x - cmd_left).max(0)
        };
        let logical = (phys * 96 / self.dpi.max(1) as i32).clamp(160, 520);
        if logical != self.pane_cfg.cmd_width {
            self.pane_cfg.cmd_width = logical;
            self.layout();
        }
    }

    pub(super) fn drag_stack_splitter_h(&mut self, y: i32) {
        let body_bottom = self
            .last_layout
            .as_ref()
            .and_then(|l| l.cmd_pane.map(|r| r.bottom))
            .unwrap_or(0);
        if body_bottom <= 0 {
            return;
        }
        let phys = (body_bottom - y).max(0);
        let logical = (phys * 96 / self.dpi.max(1) as i32).clamp(120, 800);
        if logical != self.pane_cfg.cmd_height {
            self.pane_cfg.cmd_height = logical;
            self.layout();
        }
    }

    pub(super) fn drag_cmd_splitter(&mut self, y: i32) {
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let d = |v: i32| dp(self.dpi, v);
        let tool_h = d(36);
        let tab_h = d(28);
        let status_h = d(24);
        let q_h = self.quick_bar_height(w);
        let q_y = h - status_h - q_h;
        let cmd_split_h = d(6);
        let max_phys = (q_y - tool_h - tab_h - cmd_split_h - d(80)).max(d(56));
        let desired_phys = (q_y - y - cmd_split_h / 2).clamp(d(56), max_phys);
        let logical = (desired_phys * 96 / self.dpi.max(1) as i32).clamp(56, 1200);
        if logical != self.cmd_bar_height {
            self.cmd_bar_height = logical;
            self.layout();
        }
    }

    pub(super) fn save_cmd_bar_height(&mut self) {
        self.config.extra.insert(
            "cmdBarHeight".into(),
            serde_json::Value::from(self.cmd_bar_height),
        );
        let _ = self.config.save(&self.config_path);
    }

    pub(super) fn drag_notes_splitter(&mut self, x: i32) {
        if !self.notes_docked && !self.ai_docked {
            return;
        }
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = rc.right - rc.left;
        let d = |v: i32| dp(self.dpi, v);
        let (center_left, center_right) = self
            .last_layout
            .as_ref()
            .map(|l| (l.center_left, l.center_right))
            .unwrap_or((0, w));
        let notes_split_w = d(6);
        let max_phys = (center_right - center_left - notes_split_w - d(160)).max(d(240));
        let desired_phys = (center_right - x - notes_split_w / 2).clamp(d(240), max_phys);
        let logical = (desired_phys * 96 / self.dpi.max(1) as i32).clamp(240, 900);
        if logical != self.notes_dock_width {
            self.notes_dock_width = logical;
            self.layout();
        }
    }

    pub(super) fn save_notes_dock_width(&mut self) {
        self.config.extra.insert(
            "notesDockWidth".into(),
            serde_json::Value::from(self.notes_dock_width),
        );
        let _ = self.config.save(&self.config_path);
    }

    pub(super) fn note_categories(&self) -> Vec<String> {
        let mut cats = self.store.note_categories();
        if let Some(arr) = self
            .config
            .extra
            .get("noteCategories")
            .and_then(|v| v.as_array())
        {
            for v in arr {
                if let Some(s) = v.as_str() {
                    let c = s.trim();
                    if !c.is_empty() && !cats.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                        cats.push(c.to_string());
                    }
                }
            }
        }
        cats
    }

    pub(super) fn add_note_category(&mut self, name: &str) -> bool {
        let c = name.trim();
        if c.is_empty() {
            return false;
        }
        let existing = self.note_categories();
        if existing.iter().any(|x| x.eq_ignore_ascii_case(c)) {
            return false;
        }
        let mut saved: Vec<serde_json::Value> = self
            .config
            .extra
            .get("noteCategories")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        saved.push(serde_json::Value::String(c.to_string()));
        self.config
            .extra
            .insert("noteCategories".into(), serde_json::Value::Array(saved));
        let _ = self.config.save(&self.config_path);
        true
    }

    fn refresh_status(&mut self) {
        let text = if let Some(tab) = self.active() {
            let mut line = format!(
                "{}  {}  {}  {}x{}",
                status_label(tab.status),
                tab.session.protocol.to_uppercase(),
                tab.session.display_target(),
                tab.cols,
                tab.rows
            );
            if !tab.session.encoding.is_empty() {
                line.push_str("  ");
                line.push_str(&tab.session.encoding);
            }
            if tab.logging {
                line.push_str("  log ");
                if tab.log_path.is_empty() {
                    line.push_str(&self.default_log_dir().display().to_string());
                } else {
                    line.push_str(&tab.log_path);
                }
            }
            if let Some(server) = &self.tftp {
                line.push_str("  TFTP ");
                line.push_str(&server.address().to_string());
            }
            if !tab.status_msg.is_empty() {
                line.push_str("  ");
                line.push_str(&tab.status_msg);
            }
            line
        } else {
            let mut line = "Ready  ·  double-click a session or Quick Connect".to_string();
            if let Some(server) = &self.tftp {
                line.push_str("  TFTP ");
                line.push_str(&server.address().to_string());
            }
            line
        };
        self.status_text = text.clone();
        if !self.status.is_null() {
            set_text(self.status, &text);
        }
    }

    fn drop_fonts(&mut self) {
        unsafe {
            if !self.term_font.is_null() {
                DeleteObject(self.term_font as HGDIOBJ);
                self.term_font = null_mut();
            }
            if !self.ui_font.is_null() {
                DeleteObject(self.ui_font as HGDIOBJ);
                self.ui_font = null_mut();
                self.ui_font_px = 0;
            }
            if !self.ui_font_vert.is_null() {
                DeleteObject(self.ui_font_vert as HGDIOBJ);
                self.ui_font_vert = null_mut();
            }
        }
    }
}

fn status_label(status: ConnStatus) -> &'static str {
    match status {
        ConnStatus::Disconnected => "disconnected",
        ConnStatus::Connecting => "connecting",
        ConnStatus::Connected => "connected",
        ConnStatus::Error => "error",
    }
}

pub(super) fn launch_external_tool(
    owner: HWND,
    tool: &omnicrt_native::data::ExternalTool,
) -> Result<(), String> {
    let raw = tool.path.trim();
    if raw.is_empty() {
        return Err("外部工具路径为空".into());
    }
    let path = std::path::Path::new(raw);
    if !path.exists() {
        return Err(format!("找不到外部工具：{raw}"));
    }
    let verb = wide_z("open");
    let file_w = wide_z(raw);
    let args_w = if tool.args.trim().is_empty() {
        None
    } else {
        Some(wide_z(tool.args.trim()))
    };
    let dir_w = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| wide_z(&p.to_string_lossy()));
    let res = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            owner,
            verb.as_ptr(),
            file_w.as_ptr(),
            args_w.as_ref().map(|v| v.as_ptr()).unwrap_or(null()),
            dir_w.as_ref().map(|v| v.as_ptr()).unwrap_or(null()),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        Err(format!("启动失败（错误码 {}）：{}", res as isize, tool.name))
    } else {
        Ok(())
    }
}

fn dp(dpi: u32, v: i32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

unsafe fn create_rotated_font(height: i32, escapement: i32, face: PCWSTR) -> HFONT {
    CreateFontW(
        height,
        0,
        escapement,
        escapement,
        FW_NORMAL as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        face,
    )
}

unsafe fn create_font(height: i32, mono: bool, face: PCWSTR) -> HFONT {
    CreateFontW(
        height,
        0,
        0,
        0,
        FW_NORMAL as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        if mono {
            (FIXED_PITCH | FF_MODERN) as u32
        } else {
            0
        },
        face,
    )
}

unsafe fn font_face_contains(hwnd: HWND, font: HFONT, needle: &str) -> bool {
    if font.is_null() || hwnd.is_null() {
        return false;
    }
    let hdc = GetDC(hwnd);
    let old = SelectObject(hdc, font as HGDIOBJ);
    let mut face = [0u16; 64];
    let n = GetTextFaceW(hdc, face.len() as i32, face.as_mut_ptr());
    SelectObject(hdc, old);
    ReleaseDC(hwnd, hdc);
    if n <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&face[..n as usize]).to_lowercase();
    name.contains(&needle.to_lowercase())
}

unsafe fn build_menu(
    labels: &mut Vec<String>,
    onu_vault_on: bool,
    cmd_visible: bool,
    cmd_pos: CmdPanePos,
) -> HMENU {
    let bar = CreatePopupMenu();
    let file = CreatePopupMenu();
    append_menu(file, ID_QUICK, "Quick Connect", labels);
    append_menu(file, ID_RECONNECT, "Reconnect", labels);
    append_menu(file, ID_DISCONNECT, "Disconnect", labels);
    append_separator(file);
    append_menu(file, ID_EXIT, "Exit", labels);
    let session = CreatePopupMenu();
    append_menu(session, ID_ADD_SESSION, "New Session", labels);
    append_menu(session, ID_ADD_FOLDER, "New Folder", labels);
    append_menu(session, ID_EDIT, "Edit", labels);
    append_menu(session, ID_DELETE, "Delete", labels);
    append_separator(session);
    append_menu(session, ID_LOG, "Log...", labels);
    let view = CreatePopupMenu();
    append_menu(view, ID_SIDEBAR, "Toggle Sidebar", labels);
    append_menu(
        view,
        ID_VIEW_CMD_MGR,
        if cmd_visible {
            "✓ 命令管理"
        } else {
            "   命令管理"
        },
        labels,
    );
    let cmd_pos_menu = CreatePopupMenu();
    for (id, p) in [
        (ID_CMD_POS_BESIDE, CmdPanePos::BesideSessions),
        (ID_CMD_POS_BELOW, CmdPanePos::BelowSessions),
        (ID_CMD_POS_RIGHT, CmdPanePos::RightEdge),
    ] {
        let prefix = if cmd_pos == p { "✓ " } else { "   " };
        let label = format!("{}{}", prefix, panes_ui::cmd_pos_label(p));
        append_menu(cmd_pos_menu, id, &label, labels);
    }
    append_popup(view, cmd_pos_menu, "命令管理位置", labels);
    append_separator(view);
    append_menu(view, ID_TS, "Toggle Timestamps", labels);
    append_menu(view, ID_CMD_TOGGLE, "Toggle Command Bar", labels);
    append_menu(view, ID_LOG, "Log...", labels);
    let tools = CreatePopupMenu();
    append_menu(tools, ID_SCRIPT, "Script Runner", labels);
    append_menu(tools, ID_DATA, "Data Source", labels);
    append_menu(tools, ID_TFTP, "TFTP Server", labels);
    append_menu(tools, ID_CREDS, "Telnet Creds", labels);
    append_menu(tools, ID_MACVAULT, "ONU 密码管理...", labels);
    append_menu(
        tools,
        ID_MACVAULT_TOGGLE,
        if onu_vault_on {
            "✓ 自动保存并填充 ONU 密码"
        } else {
            "   自动保存并填充 ONU 密码"
        },
        labels,
    );
    append_menu(tools, ID_NOTES, "Command Notes", labels);
    append_menu(tools, ID_TOOLS_MANAGE, "External Tools...", labels);
    append_menu(tools, ID_AI, "AI Assistant", labels);
    append_menu(tools, ID_BTN_ADD, "New Quick Button", labels);
    append_popup(bar, file, "File", labels);
    append_popup(bar, session, "Session", labels);
    append_popup(bar, view, "View", labels);
    append_popup(bar, tools, "Tools", labels);
    bar
}

unsafe fn append_menu(menu: HMENU, id: i32, label: &str, labels: &mut Vec<String>) {
    let index = labels.len();
    labels.push(label.to_string());
    AppendMenuW(menu, MF_OWNERDRAW, id as usize, index as *const u16);
}

unsafe fn append_popup(menu: HMENU, popup: HMENU, label: &str, labels: &mut Vec<String>) {
    let index = labels.len();
    labels.push(label.to_string());
    AppendMenuW(
        menu,
        MF_POPUP | MF_OWNERDRAW,
        popup as usize,
        index as *const u16,
    );
}

unsafe fn append_separator(menu: HMENU) {
    AppendMenuW(
        menu,
        MF_SEPARATOR | MF_OWNERDRAW,
        0,
        MENU_SEPARATOR as *const u16,
    );
}

pub(super) fn with_app(hwnd: HWND) -> Option<&'static mut App> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if ptr.is_null() {
            None
        } else {
            Some(&mut *ptr)
        }
    }
}

pub(super) fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

pub(super) fn wide_z(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) fn xl(lparam: LPARAM) -> i32 {
    (lparam as u32 & 0xffff) as i16 as i32
}

pub(super) fn yl(lparam: LPARAM) -> i32 {
    ((lparam as u32 >> 16) & 0xffff) as i16 as i32
}

pub(super) fn invalidate(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

pub(super) unsafe fn child(
    parent: HWND,
    inst: HINSTANCE,
    class: PCWSTR,
    label: &str,
    style: u32,
    id: i32,
) -> HWND {
    let text = wide_z(label);
    CreateWindowExW(
        0,
        class,
        text.as_ptr(),
        style,
        0,
        0,
        10,
        10,
        parent,
        id as usize as HMENU,
        inst,
        null(),
    )
}

pub(super) fn set_text(hwnd: HWND, text: &str) {
    let wide = wide_z(text);
    unsafe { SetWindowTextW(hwnd, wide.as_ptr()) };
}

pub(super) fn get_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

pub(super) fn combo_add(hwnd: HWND, text: &str) {
    let wide = wide_z(text);
    unsafe { SendMessageW(hwnd, CB_ADDSTRING, 0, wide.as_ptr() as isize) };
}

pub(super) fn combo_index(hwnd: HWND) -> usize {
    let idx = unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0) };
    if idx < 0 {
        0
    } else {
        idx as usize
    }
}

pub(super) fn combo_text(hwnd: HWND) -> String {
    let idx = combo_index(hwnd);
    unsafe {
        let len = SendMessageW(hwnd, CB_GETLBTEXTLEN, idx, 0);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        SendMessageW(hwnd, CB_GETLBTEXT, idx, buf.as_mut_ptr() as isize);
        String::from_utf16_lossy(&buf)
            .trim_end_matches('\0')
            .to_string()
    }
}

pub(super) fn set_cue(hwnd: HWND, text: &str) {
    let wide = wide_z(text);
    // EM_SETCUEBANNER
    unsafe { SendMessageW(hwnd, 0x1501, 1, wide.as_ptr() as isize) };
}

pub(super) fn confirm(hwnd: HWND, text: &str) -> bool {
    let body = wide_z(text);
    let title = wide_z("OmniCRT Native");
    unsafe { MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_YESNO) == IDYES }
}

pub(super) fn clipboard_set(hwnd: HWND, text: &str) {
    let wide = wide_z(text);
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !mem.is_null() {
            let ptr = GlobalLock(mem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                GlobalUnlock(mem);
                SetClipboardData(CF_UNICODETEXT, mem);
            }
        }
        CloseClipboard();
    }
}

pub(super) fn clipboard_get() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                    if len > 1_000_000 {
                        break;
                    }
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                    ptr, len,
                )));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

fn push_script_log(tab: &mut Tab, line: &str) {
    if !tab.script_log.is_empty() {
        tab.script_log.push('\n');
    }
    tab.script_log.push_str(line);
    const CAP: usize = 64 * 1024;
    if tab.script_log.len() > CAP {
        let mut cut = tab.script_log.len() - CAP / 2;
        while cut < tab.script_log.len() && !tab.script_log.is_char_boundary(cut) {
            cut += 1;
        }
        tab.script_log.drain(..cut);
        tab.script_log.shrink_to_fit();
    }
}

fn log_file_in_dir(dir: &std::path::Path, name: &str) -> Result<std::path::PathBuf, String> {
    let name = name.trim().replace('\\', "/");
    if name.is_empty()
        || name.contains('\0')
        || name.contains("..")
        || name.starts_with('/')
        || name.starts_with('\\')
    {
        return Err("Log file name is not valid".into());
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("Log file name is not valid".into());
    }
    let file = std::path::Path::new(&name)
        .file_name()
        .ok_or_else(|| "Log file name is not valid".to_string())?;
    Ok(dir.join(file))
}

fn open_shell(path: &std::path::Path) {
    if path.is_dir() {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    } else {
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", &path.display().to_string()])
            .spawn();
    }
}

enum Deferred {
    None,
    Quick,
    Script,
    Data,
    Tftp,
    Creds,
    MacVault,
    Notes,
    ToolsManage,
    Ai,
    Log,
    AddSession,
    AddFolder,
    Edit,
    Delete,
    BtnAdd,
    BtnEdit,
    BtnDel,
    CmdNewCmd(String),
    CmdNewFolder(String),
    CmdProps(String),
    CmdRename(String),
    CmdDel(String),
    Exit,
}

unsafe fn run_deferred(ptr: *mut App, deferred: Deferred) {
    let hwnd = (*ptr).hwnd;
    match deferred {
        Deferred::None => {}
        Deferred::Quick => dialogs::session(hwnd, None, true),
        Deferred::Script => dialogs::script(hwnd),
        Deferred::Data => dialogs::data_source(hwnd),
        Deferred::Tftp => dialogs::tftp(hwnd),
        Deferred::Creds => dialogs::creds(hwnd),
        Deferred::MacVault => dialogs::mac_vault(hwnd),
        Deferred::Notes => dialogs::notes(hwnd),
        Deferred::ToolsManage => dialogs::ext_tools(hwnd),
        Deferred::Ai => dialogs::ai(hwnd),
        Deferred::Log => dialogs::session_log(hwnd),
        Deferred::AddSession => dialogs::session(hwnd, None, false),
        Deferred::AddFolder => dialogs::folder(hwnd, None),
        Deferred::Edit => {
            let selected = (*ptr)
                .selected_tree
                .clone()
                .or_else(|| (*ptr).tree_selection());
            match selected {
                Some(TreeRef::Session(id)) => dialogs::session(hwnd, Some(&id), false),
                Some(TreeRef::Folder(id)) if is_virtual_folder(&id) => {
                    (*ptr).set_status("This group folder comes from session group names");
                }
                Some(TreeRef::Folder(id)) => dialogs::folder(hwnd, Some(&id)),
                None => (*ptr).set_status("Select a session or folder"),
            }
        }
        Deferred::Delete => {
            if (*ptr).selected_tree.is_none() && (*ptr).tree_selection().is_none() {
                (*ptr).set_status("Select a session or folder");
            } else if confirm(hwnd, "Delete the selected item?") {
                (*ptr).delete_selected();
            }
        }
        Deferred::BtnAdd => dialogs::button(hwnd, None),
        Deferred::BtnEdit => {
            let id = (*ptr).selected_button_id.clone();
            dialogs::button(hwnd, id.as_deref());
        }
        Deferred::BtnDel => {
            if (*ptr).selected_button_id.is_none() {
                (*ptr).set_status("Choose a quick button to delete");
            } else if confirm(hwnd, "Delete this quick button?") {
                (*ptr).delete_button();
            }
        }
        Deferred::CmdNewCmd(parent) => dialogs::cmd_item(hwnd, None, &parent),
        Deferred::CmdNewFolder(parent) => dialogs::cmd_folder(hwnd, None, &parent),
        Deferred::CmdProps(id) => {
            let is_folder = find_node(&(*ptr).store.commands.items, &id)
                .map(|n| n.is_folder())
                .unwrap_or(false);
            if is_folder {
                dialogs::cmd_folder(hwnd, Some(&id), "");
            } else {
                dialogs::cmd_item(hwnd, Some(&id), "");
            }
        }
        Deferred::CmdRename(id) => dialogs::cmd_rename(hwnd, &id),
        Deferred::CmdDel(id) => {
            let prompt = match find_node(&(*ptr).store.commands.items, &id) {
                Some(CommandNode::Folder { name, .. }) => {
                    format!("确定删除文件夹「{}」及其中的所有命令吗？", name)
                }
                Some(CommandNode::Command { name, .. }) => {
                    format!("确定删除命令「{}」吗？", name)
                }
                None => return,
            };
            if confirm(hwnd, &prompt) {
                (*ptr).cmd_delete(&id);
            }
        }
        Deferred::Exit => {
            (*ptr).stop_tftp();
            (*ptr).save_config();
            DestroyWindow(hwnd);
        }
    }
}

fn scrollback_len(parser: &mut vt100::Parser) -> usize {
    let screen = parser.screen_mut();
    let cur = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let n = screen.scrollback();
    screen.set_scrollback(cur);
    n
}

/// Feed terminal output line by line so each row gets the time its text
/// first arrived; the stamp is frozen afterwards.
fn feed_tab(tab: &mut Tab, text: &str) {
    let now = chrono::Local::now().format("%H:%M:%S%.3f").to_string();
    for piece in text.split_inclusive('\n') {
        let (body, nl) = match piece.strip_suffix('\n') {
            Some(b) => (b, true),
            None => (piece, false),
        };
        let mut before = scrollback_len(&mut tab.parser);
        if !body.is_empty() {
            if body.contains("\x1b[2J") || body.contains("\x1b[3J") {
                tab.stamps.clear_live(0);
            } else if body.contains("\x1b[J") || body.contains("\x1b[0J") {
                let (r, _) = tab.parser.screen().cursor_position();
                tab.stamps.clear_live(r + 1);
            }
            tab.parser.process(body.as_bytes());
            let after = scrollback_len(&mut tab.parser);
            if after > before {
                tab.stamps.add_scrolled((after - before) as u64);
            }
            before = after;
            let visible = body.chars().any(|c| !c.is_control() && c != ' ');
            if visible {
                let (r, _) = tab.parser.screen().cursor_position();
                tab.stamps.mark(r, &now);
            }
        }
        if nl {
            let (r, _) = tab.parser.screen().cursor_position();
            let at_bottom = r + 1 >= tab.rows;
            tab.stamps.mark(r, &now);
            tab.parser.process(b"\n");
            let after = scrollback_len(&mut tab.parser);
            if after > before {
                tab.stamps.add_scrolled((after - before) as u64);
            } else if at_bottom && before >= tab.scrollback_cap {
                tab.stamps.add_scrolled(1);
            }
        }
    }
}


impl App {
    pub(super) fn onu_vault_enabled(&self) -> bool {
        self.config
            .extra
            .get("onuPasswordVault")
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    pub(super) fn set_onu_vault_enabled(&mut self, on: bool) {
        self.config.extra.insert(
            "onuPasswordVault".to_string(),
            serde_json::Value::Bool(on),
        );
        self.save_config();
        if !on {
            self.pending_vault_updates.clear();
            for tab in &mut self.tabs {
                let enc = tab.session.encoding.clone();
                tab.vault.reset(&enc);
            }
            self.set_status("已关闭 ONU 密码自动保存与填充（已保存记录保留）");
        } else {
            self.set_status("已开启 ONU 密码自动保存与填充（下次连接生效）");
        }
    }

    pub(super) fn vault_path(&self) -> std::path::PathBuf {
        self.store.data_dir.join(macvault_ui::VAULT_FILE_NAME)
    }

    pub(super) fn ensure_vault_loaded(&mut self) {
        if !matches!(self.vault_state, macvault_ui::VaultState::Unloaded) {
            return;
        }
        let path = self.vault_path();
        let cipher = macvault_ui::onu_cipher();
        match omnicrt_native::macvault::Vault::load(&path, &cipher) {
            Ok(v) => self.vault_state = macvault_ui::VaultState::Loaded(v),
            Err(e) => {
                let msg = e.to_string();
                self.vault_state = macvault_ui::VaultState::Broken(msg.clone());
                self.set_status(&format!(
                    "ONU 密码库加载失败（原文件已保留，未覆盖）：{msg}"
                ));
            }
        }
    }

    pub(super) fn vault_records_search(
        &mut self,
        query: &str,
    ) -> Result<Vec<omnicrt_native::macvault::Record>, String> {
        self.ensure_vault_loaded();
        match &self.vault_state {
            macvault_ui::VaultState::Loaded(v) => {
                Ok(v.search(query).into_iter().cloned().collect())
            }
            macvault_ui::VaultState::Broken(e) => Err(e.clone()),
            macvault_ui::VaultState::Unloaded => Ok(Vec::new()),
        }
    }

    pub(super) fn vault_upsert_record(
        &mut self,
        old_key: Option<(String, u16)>,
        record: omnicrt_native::macvault::Record,
    ) -> Result<(), String> {
        self.ensure_vault_loaded();
        let current = match &self.vault_state {
            macvault_ui::VaultState::Loaded(v) => v.clone(),
            macvault_ui::VaultState::Broken(e) => return Err(e.clone()),
            macvault_ui::VaultState::Unloaded => omnicrt_native::macvault::Vault::new(),
        };
        let path = self.vault_path();
        let cipher = macvault_ui::onu_cipher();
        let mut next = omnicrt_native::macvault::Vault::load(&path, &cipher)
            .unwrap_or(current);
        if let Some((old_mac, old_port)) = &old_key {
            if *old_mac != record.mac || *old_port != record.port {
                next.remove(old_mac, *old_port);
            }
        }
        next.upsert(record.clone()).map_err(|e| e.to_string())?;
        next.save(&path, &cipher).map_err(|e| e.to_string())?;
        self.vault_state = macvault_ui::VaultState::Loaded(next);
        if let Some((old_mac, old_port)) = old_key {
            if old_mac != record.mac || old_port != record.port {
                self.sync_vault_sessions(&old_mac, old_port, None);
            }
        }
        let mac = record.mac.clone();
        let port = record.port;
        self.sync_vault_sessions(&mac, port, Some(record));
        Ok(())
    }

    pub(super) fn vault_delete_record(&mut self, mac: &str, port: u16) -> Result<(), String> {
        self.ensure_vault_loaded();
        let current = match &self.vault_state {
            macvault_ui::VaultState::Loaded(v) => v.clone(),
            macvault_ui::VaultState::Broken(e) => return Err(e.clone()),
            macvault_ui::VaultState::Unloaded => return Err("密码库未加载".into()),
        };
        let path = self.vault_path();
        let cipher = macvault_ui::onu_cipher();
        let mut next = omnicrt_native::macvault::Vault::load(&path, &cipher)
            .unwrap_or(current);
        next.remove(mac, port);
        next.save(&path, &cipher).map_err(|e| e.to_string())?;
        self.vault_state = macvault_ui::VaultState::Loaded(next);
        self.pending_vault_updates
            .retain(|p| !(p.new.mac == mac && p.new.port == port));
        self.sync_vault_sessions(mac, port, None);
        Ok(())
    }

    pub(super) fn sync_vault_sessions(
        &mut self,
        mac: &str,
        port: u16,
        rec: Option<omnicrt_native::macvault::Record>,
    ) {
        for tab in &mut self.tabs {
            if tab.vault.mac.as_deref() == Some(mac) && tab.vault.port == port {
                tab.vault.session.sync_record(rec.clone());
            }
        }
    }

    fn on_telnet_peer(
        &mut self,
        tab_id: u64,
        local: std::net::SocketAddr,
        peer: std::net::SocketAddr,
    ) {
        if !self.onu_vault_enabled() {
            return;
        }
        let port = peer.port();
        if port != 23 && port != 26 {
            return;
        }
        let (Some(local_v4), Some(peer_v4)) = (
            macvault_ui::to_ipv4(local.ip()),
            macvault_ui::to_ipv4(peer.ip()),
        ) else {
            return;
        };
        self.ensure_vault_loaded();
        if !matches!(self.vault_state, macvault_ui::VaultState::Loaded(_)) {
            return;
        }
        let vault_path = self.vault_path();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let enc = tab.session.encoding.clone();
        tab.vault.reset(&enc);
        tab.vault.startup = Some(omnicrt_native::macvault::StartupBuffer::new());
        tab.vault.port = port;
        tab.vault.vault_path = vault_path;
        let gen = tab.vault.generation;
        let tx = self.arp_tx.clone();
        let hwnd_raw = self.hwnd as isize;
        std::thread::Builder::new()
            .name("onu-arp".into())
            .spawn(move || {
                let mac = macvault_ui::resolve_on_link(local_v4, peer_v4);
                let _ = tx.send(macvault_ui::ArpResult {
                    tab_id,
                    generation: gen,
                    mac,
                });
                if hwnd_raw != 0 {
                    unsafe {
                        PostMessageW(hwnd_raw as HWND, WM_APP_MACVAULT_ARP, 0, 0);
                    }
                }
            })
            .ok();
    }

    fn drain_arp(&mut self) {
        while let Ok(res) = self.arp_rx.try_recv() {
            if !self.onu_vault_enabled() {
                continue;
            }
            let current_path = self.vault_path();
            let (port, startup) = {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.id == res.tab_id) else {
                    continue;
                };
                if tab.status != ConnStatus::Connected
                    || tab.vault.generation != res.generation
                    || tab.vault.vault_path != current_path
                {
                    continue;
                }
                (tab.vault.port, tab.vault.startup.take())
            };
            let Some(mac) = res.mac else {
                continue;
            };
            let stored = match &self.vault_state {
                macvault_ui::VaultState::Loaded(v) => v.get(&mac, port).cloned(),
                _ => continue,
            };
            let actions = {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.id == res.tab_id) else {
                    continue;
                };
                if tab.vault.generation != res.generation {
                    continue;
                }
                tab.vault.mac = Some(mac.clone());
                tab.vault.session =
                    omnicrt_native::macvault::LoginSession::new(Some(&mac), port, stored);
                match startup {
                    Some(buf) => buf.finish(&mut tab.vault.session),
                    None => Vec::new(),
                }
            };
            if !actions.is_empty() {
                self.handle_macvault_actions(res.tab_id, res.generation, actions);
            }
        }
    }

    fn handle_macvault_actions(
        &mut self,
        tab_id: u64,
        generation: u64,
        actions: Vec<omnicrt_native::macvault::Action>,
    ) {
        use omnicrt_native::macvault::{Action, Error, Vault};
        for action in actions {
            match action {
                Action::Send(text) => {
                    let info = self.tabs.iter().find(|t| t.id == tab_id).and_then(|t| {
                        if t.status == ConnStatus::Connected && t.vault.generation == generation {
                            Some((
                                t.session.encoding.clone(),
                                t.vault.mac.clone().unwrap_or_default(),
                                t.vault.port,
                            ))
                        } else {
                            None
                        }
                    });
                    if let Some((encoding, mac, port)) = info {
                        let data = omnicrt_native::encoding::encode_text(&encoding, &text);
                        self.backend.send(BackendCmd::Input { id: tab_id, data });
                        if !mac.is_empty() {
                            self.set_status(&format!(
                                "已自动填充 ONU 密码（{} 端口 {}）",
                                mac, port
                            ));
                        }
                    }
                }
                Action::Save(record) => {
                    self.ensure_vault_loaded();
                    let current = match &self.vault_state {
                        macvault_ui::VaultState::Loaded(v) => v.clone(),
                        _ => continue,
                    };
                    let path = self.vault_path();
                    let cipher = macvault_ui::onu_cipher();
                    let mut next = Vault::load(&path, &cipher).unwrap_or(current);
                    let commit_res = self
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id && t.vault.generation == generation)
                        .map(|t| t.vault.session.commit_save(&mut next, record.clone()));
                    match commit_res {
                        Some(Ok(())) => match next.save(&path, &cipher) {
                            Ok(()) => {
                                let saved = next.get(&record.mac, record.port).cloned();
                                self.vault_state = macvault_ui::VaultState::Loaded(next);
                                if let Some(rec) = saved {
                                    let mac = rec.mac.clone();
                                    let port = rec.port;
                                    self.sync_vault_sessions(&mac, port, Some(rec));
                                }
                                self.set_status(&format!(
                                    "已保存 ONU 密码（{} 端口 {}）",
                                    record.mac, record.port
                                ));
                            }
                            Err(e) => {
                                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    let enc = tab.session.encoding.clone();
                                    tab.vault.reset(&enc);
                                }
                                self.set_status(&format!("保存 ONU 密码失败：{e}"));
                            }
                        },
                        Some(Err(Error::Conflict)) => {
                            if let Some(old) = next.get(&record.mac, record.port).cloned() {
                                self.queue_vault_update(old, record);
                            }
                        }
                        Some(Err(e)) => {
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                let enc = tab.session.encoding.clone();
                                tab.vault.reset(&enc);
                            }
                            self.set_status(&format!("保存 ONU 密码失败：{e}"));
                        }
                        None => {}
                    }
                }
                Action::AskUpdate { old, new } => {
                    self.queue_vault_update(old, new);
                }
                Action::Notify(msg) => {
                    self.set_status(&msg);
                }
            }
        }
    }

    fn queue_vault_update(
        &mut self,
        old: omnicrt_native::macvault::Record,
        new: omnicrt_native::macvault::Record,
    ) {
        self.pending_vault_updates
            .push_back(macvault_ui::PendingVaultUpdate {
                old,
                new,
                vault_path: self.vault_path(),
            });
        if !self.asking_vault_update && !self.hwnd.is_null() {
            unsafe {
                PostMessageW(self.hwnd, WM_APP_MACVAULT_ASK, 0, 0);
            }
        }
    }
}

/// Deferred out of any `&mut App` borrow so MessageBoxW's nested message loop
/// cannot alias `App`. Never displays any password in clear text.
unsafe fn process_pending_vault_update(ptr: *mut App) {
    if ptr.is_null() {
        return;
    }
    let (hwnd, item) = {
        let app = &mut *ptr;
        if app.asking_vault_update {
            return;
        }
        let Some(item) = app.pending_vault_updates.pop_front() else {
            return;
        };
        if !app.onu_vault_enabled() || item.vault_path != app.vault_path() {
            if !app.pending_vault_updates.is_empty() {
                PostMessageW(app.hwnd, WM_APP_MACVAULT_ASK, 0, 0);
            }
            return;
        }
        app.asking_vault_update = true;
        (app.hwnd, item)
    };

    let prompt = macvault_ui::format_update_prompt(&item.old, &item.new);
    let title = wide_z("更新 ONU 密码");
    let body = wide_z(&prompt);
    let answer = MessageBoxW(
        hwnd,
        body.as_ptr(),
        title.as_ptr(),
        MB_YESNO | MB_ICONQUESTION,
    );

    let app = &mut *ptr;
    app.asking_vault_update = false;
    if answer == IDYES && app.onu_vault_enabled() && item.vault_path == app.vault_path() {
        app.ensure_vault_loaded();
        if let macvault_ui::VaultState::Loaded(current) = &app.vault_state {
            let cipher = macvault_ui::onu_cipher();
            let mut next = omnicrt_native::macvault::Vault::load(&item.vault_path, &cipher)
                .unwrap_or_else(|_| current.clone());
            match next.apply_update(&item.old, &item.new) {
                Ok(updated) => match next.save(&item.vault_path, &cipher) {
                    Ok(()) => {
                        let mac = updated.mac.clone();
                        let port = updated.port;
                        app.vault_state = macvault_ui::VaultState::Loaded(next);
                        app.sync_vault_sessions(&mac, port, Some(updated));
                        app.set_status(&format!(
                            "已更新 ONU 密码（{} 端口 {}）",
                            mac, port
                        ));
                    }
                    Err(e) => {
                        app.set_status(&format!("更新 ONU 密码失败：{e}"));
                    }
                },
                Err(_) => {
                    app.set_status("ONU 密码记录已变更或被删除，请在「ONU 密码管理」中检查");
                }
            }
        }
    } else if answer == IDNO {
        app.set_status(&format!(
            "已保留原有 ONU 密码（{} 端口 {}）",
            item.new.mac, item.new.port
        ));
    }

    if !app.pending_vault_updates.is_empty() {
        PostMessageW(app.hwnd, WM_APP_MACVAULT_ASK, 0, 0);
    }
}
