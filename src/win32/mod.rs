//! Native Win32 + GDI shell. Text is drawn with `CreateFontW`, so Windows
//! serves glyphs from the shared font cache. No font file is read into this
//! process, and the window never creates an OpenGL or Direct3D device.

mod ai_net;
mod chrome;
mod cmdtree;
mod dialogs;
mod keys;
mod macvault_ui;
mod logexport;
mod term;

use omnicrt_native::backend::{Backend, BackendCmd, BackendEvt, ConnStatus};
use omnicrt_native::cmdmgr::{
    find_node, move_node, paste_node, prepare_send_steps, remove_node,
    target_folder_for_selection, CommandAction, CommandNode, DropTarget,
};
use omnicrt_native::config::{find_config_path, AppConfig};
use omnicrt_native::data::{SessionConfig, Store};
use omnicrt_native::sidebar::{
    build_unified_rows, is_virtual_folder, SidebarClipboard, key_for_cmd_folder, key_for_cmd_item, UnifiedRow,
    UnifiedRowKind,
};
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
const TIMER_SEND: usize = 2;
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
const ID_MACVAULT_BTN: i32 = 1029;
const ID_APPLOG_OPEN: i32 = 1030;
const ID_APPLOG_TOGGLE: i32 = 1031;
const ID_LANG_AUTO: i32 = 1032;
const ID_LANG_ZH: i32 = 1033;
const ID_LANG_EN: i32 = 1034;
const ID_SB_INTERVAL: i32 = 1035;
const ID_SB_UNIT: i32 = 1036;
const ID_SB_LOOP: i32 = 1037;
const ID_SB_LOOP_COUNT: i32 = 1038;
#[allow(dead_code)]
const ID_SB_CR: i32 = 1039;
#[allow(dead_code)]
const ID_SB_LF: i32 = 1040;
const ID_SB_SELECTED: i32 = 1041;
const ID_SB_STEP: i32 = 1042;
const ID_SB_ENDING: i32 = 1045;
const ID_CMD_EDIT: i32 = 1043;
const ID_APPLOG_EXPORT: i32 = 1044;
const CMD_BAR_DEFAULT_H: i32 = 116;
const CMD_BAR_MIN_H: i32 = 100;
const ES_NOHIDESEL: u32 = 0x0100;
const ID_EXT_TOOL_BASE: i32 = 4200;
pub(super) const ID_TERM_COPY: i32 = 4101;
pub(super) const ID_TERM_AI_PARSE: i32 = 4102;
pub(super) const ID_TERM_AI_FILL: i32 = 4103;
pub(super) const ID_TERM_PASTE: i32 = 4104;
const MENU_SEPARATOR: usize = usize::MAX;
const ID_THEME: i32 = 1100;
const ID_GROUP: i32 = 1101;
const ID_SEARCH: i32 = 1102;
const ID_BTN_BASE: i32 = 2000;
const ID_BTN_PICK_EDIT: i32 = 3000;
const ID_BTN_PICK_DEL: i32 = 3500;
const ID_CTX_EDIT: i32 = 4101;
const ID_CTX_DEL: i32 = 4102;
const ID_CTX_RUN: i32 = 4103;
const ID_CM_SEND: i32 = 1210;
const ID_CM_NEW: i32 = 1211;
const ID_CM_CUT: i32 = 1212;
const ID_CM_COPY: i32 = 1213;
const ID_CM_PASTE: i32 = 1214;
const ID_CM_DEL: i32 = 1215;
const ID_CM_PROPS: i32 = 1216;
const ID_CM_RENAME: i32 = 1217;
const ID_CM_TREE: i32 = 1221;
const ID_SESS_CTX_CONNECT: i32 = 4520;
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
    sb_interval_label: HWND,
    sb_interval: HWND,
    sb_unit: HWND,
    sb_loop: HWND,
    sb_loop_count: HWND,
    sb_ending_label: HWND,
    sb_ending: HWND,
    sb_times: HWND,
    sb_selected: HWND,
    sb_step: HWND,
    sb_loop_on: bool,
    sb_ending_kind: omnicrt_native::sendbar::Ending,
    sb_selected_on: bool,
    sb_unit_s: bool,
    send_job: Option<omnicrt_native::sendbar::SendJob>,
    job_line_mode: bool,
    job_snapshot: String,
    job_base: u32,
    job_selected: bool,
    job_missing_ending: bool,
    theme_combo: HWND,
    group_combo: HWND,
    status: HWND,
    toolbar: Vec<HWND>,
    side_btns: Vec<HWND>,
    cmd_toolbar: Vec<HWND>,
    cmd_tree: HWND,
    tabbar: HWND,
    splitter: HWND,
    quick_btns: Vec<(HWND, String)>,
    qbar_btns: Vec<HWND>,
    tab_hits: Vec<(i32, i32, i32)>,
    panel_brush: HBRUSH,
    edit_brush: HBRUSH,
    applied_theme: Option<&'static str>,
    theme_closed: bool,
    backend: Backend,
    config: AppConfig,
    config_path: std::path::PathBuf,
    store: Store,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    sidebar_filter: String,
    sidebar_collapsed: bool,
    sidebar_width: i32,
    sidebar_rows: Vec<UnifiedRow>,
    selected_row: Option<String>,
    collapsed_session_folders: std::collections::HashSet<String>,
    cmd_root_expanded: bool,
    selected_cmd: Option<String>,
    cmd_clipboard: Option<SidebarClipboard>,
    cmd_tree_state: cmdtree::CmdTreeState,
    quick_group: String,
    selected_tree: Option<TreeRef>,
    selected_button_id: Option<String>,
    context_button: Option<String>,
    dpi: u32,
    ui_font: HFONT,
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

/// Move focus to the terminal after an explicit session action, even if the
/// action originated in the sidebar tree or its search box.
pub(super) fn schedule_session_focus(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_APP_FOCUS_TERM, 1, 0);
        }
    }
}

fn focus_session_terminal(app: &App) {
    if app.term.is_null() || app.tabs.is_empty() || app.theme_closed {
        return;
    }
    unsafe {
        if IsWindowEnabled(app.hwnd) == 0 || IsIconic(app.hwnd) != 0 {
            return;
        }
        // Judge by this thread's own focus: GetForegroundWindow is unreliable
        // mid-activation. Only yield to another visible window of ours.
        let focus = GetFocus();
        if !focus.is_null() && focus != app.hwnd && IsChild(app.hwnd, focus) == 0 && IsWindowVisible(focus) != 0 {
            return;
        }
        SetFocus(app.term);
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
            || app.is_sendbar_edit(focus)
            || focus == app.cmd_tree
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
    if target == app.term || target == app.search || target == app.cmd_edit || app.is_sendbar_edit(target) || target == app.cmd_tree || dialogs::is_notes_hwnd_or_child(target) {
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

fn applog_target(session: &SessionConfig) -> String {
    if session.protocol.eq_ignore_ascii_case("serial") {
        format!("serial {}", session.serial_port)
    } else {
        format!("{} {}:{}", session.protocol.to_lowercase(), session.host, session.port)
    }
}

fn applog_connect_attempt(what: &str, session: &SessionConfig) {
    omnicrt_native::applog::connection(&format!("{what} {}", applog_target(session)));
}

fn app_log_enabled_in(config: &AppConfig) -> bool {
    config
        .extra
        .get("appLog")
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

fn applog_start(config: &AppConfig, config_path: &std::path::Path, data_dir: &std::path::Path) {
    omnicrt_native::applog::install_panic_hook();
    omnicrt_native::applog::configure(data_dir, app_log_enabled_in(config));
    omnicrt_native::applog::info(&format!(
        "OmniCRT Native v{} start",
        env!("CARGO_PKG_VERSION")
    ));
    match std::fs::read_to_string(config_path) {
        Ok(text) if serde_json::from_str::<serde_json::Value>(&text).is_err() => {
            omnicrt_native::applog::error("config.json is not valid JSON; defaults are used");
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            omnicrt_native::applog::error(&format!("config.json read failed: {e}"));
        }
        _ => {}
    }
}

fn applog_check_data_files(dir: &std::path::Path) {
    for name in [
        "sessions.json",
        "folders.json",
        "buttons.json",
        "notes.json",
        "tools.json",
        "commands.json",
    ] {
        let path = dir.join(name);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let text = text.trim_start_matches('\u{feff}');
                if !text.trim().is_empty() && serde_json::from_str::<serde_json::Value>(text).is_err() {
                    omnicrt_native::applog::error(&format!("{name} is not valid JSON; it was ignored"));
                }
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                omnicrt_native::applog::error(&format!("{name} read failed: {e}"));
            }
            Err(_) => {}
        }
    }
}

impl App {
    fn app_log_enabled(&self) -> bool {
        app_log_enabled_in(&self.config)
    }

    fn applog_conn_status(&mut self, id: u64, status: ConnStatus, message: &str) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let target = applog_target(&self.tabs[index].session);
        let previous = self.tabs[index].status;
        match status {
            ConnStatus::Connected => {
                omnicrt_native::applog::connection(&format!("connected {target}"));
            }
            ConnStatus::Error => {
                omnicrt_native::applog::connection_warn(&format!("connection failed {target}: {message}"));
            }
            ConnStatus::Disconnected if previous != ConnStatus::Disconnected => {
                omnicrt_native::applog::connection(&format!("disconnected {target}: {message}"));
            }
            _ => {}
        }
        if matches!(status, ConnStatus::Disconnected | ConnStatus::Error) {
            let tab = &mut self.tabs[index];
            let mid_flow = tab.vault.session.diag_in_login_flow()
                || tab.vault.lookup_pending
                || tab.vault.startup.is_some();
            self.applog_vault_events(id);
            if mid_flow {
                self.applog_vault_context(id, "connection ended during ONU login flow");
            }
        }
    }

    /// Write pending ONU diagnostic events for one tab.
    fn applog_vault_events(&mut self, id: u64) {
        use omnicrt_native::macvault::DiagEvent;
        if !omnicrt_native::applog::enabled() {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                let _ = tab.vault.session.take_diag();
            }
            return;
        }
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let events = self.tabs[index].vault.session.take_diag();
        if events.is_empty() {
            self.applog_update_wait(index);
            return;
        }
        let tag = {
            let tab = &self.tabs[index];
            match &tab.vault.mac {
                Some(mac) => format!("ONU {} port {}", mac, tab.vault.port),
                None => format!("ONU {}", applog_target(&tab.session)),
            }
        };
        let mut stopped = false;
        for ev in events {
            let line = match ev {
                DiagEvent::Prompt { kind, from, to } => {
                    format!("{tag}: prompt {kind} ({from} -> {to})")
                }
                DiagEvent::State { from, to } => format!("{tag}: state {from} -> {to}"),
                DiagEvent::AutoSent(kind) => format!("{tag}: auto-sent {kind}"),
                DiagEvent::Stopped(reason) => {
                    stopped = true;
                    format!("{tag}: stopped: {reason}")
                }
            };
            omnicrt_native::applog::onu(&line);
        }
        if stopped {
            self.applog_vault_context(id, "ONU login flow stopped");
        }
        self.applog_update_wait(index);
    }

    fn applog_update_wait(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        let state = tab.vault.session.diag_state();
        if tab.vault.session.diag_waiting_on_device() {
            if tab.vault.diag_wait_since.is_none() || tab.vault.diag_wait_state != state {
                tab.vault.diag_wait_since = Some(std::time::Instant::now());
                tab.vault.diag_wait_state = state;
                tab.vault.diag_stuck_logged = false;
            }
        } else {
            tab.vault.diag_wait_since = None;
            tab.vault.diag_stuck_logged = false;
        }
    }

    fn applog_check_stuck(&mut self) {
        if !omnicrt_native::applog::enabled() {
            return;
        }
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.vault.diag_stuck_logged
                    && t.vault
                        .diag_wait_since
                        .is_some_and(|since| since.elapsed() >= std::time::Duration::from_secs(5))
            })
            .map(|t| t.id)
            .collect();
        for id in ids {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                tab.vault.diag_stuck_logged = true;
            }
            self.applog_vault_context(id, "ONU login flow waiting over 5 s");
        }
    }

    /// Log the pending prompt line and recent output lines, scrubbed.
    fn applog_vault_context(&mut self, id: u64, why: &str) {
        if !omnicrt_native::applog::enabled() {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let mut secrets = tab.vault.diag_secrets();
        if let macvault_ui::VaultState::Loaded(v) = &self.vault_state {
            if let Some(mac) = tab.vault.mac.as_deref() {
                if let Some(r) = v.get(mac, tab.vault.port) {
                    secrets.push(r.username.clone());
                    secrets.push(r.password.expose().to_string());
                    if let Some(p) = &r.enable_password {
                        secrets.push(p.expose().to_string());
                    }
                }
            }
        }
        let state = tab.vault.session.diag_state();
        let pending = tab.vault.session.diag_pending_line().to_string();
        let pending = if pending.trim().is_empty() {
            tab.vault.diag_partial.clone()
        } else {
            pending
        };
        omnicrt_native::applog::onu_warn(&format!(
            "{why}; state {state}; pending line: {}",
            omnicrt_native::applog::scrub_line(&pending, &secrets)
        ));
        for line in &tab.vault.diag_lines {
            omnicrt_native::applog::onu_warn(&format!(
                "  previous output: {}",
                omnicrt_native::applog::scrub_line(line, &secrets)
            ));
        }
    }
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
    omnicrt_native::i18n::init(omnicrt_native::i18n::LangPref::from_config(Some(&config.language)));
    let data_dir = config.resolved_data_dir(&config_path);
    applog_start(&config, &config_path, &data_dir);
    let store = Store::load(data_dir);
    applog_check_data_files(&store.data_dir);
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
        cmd_bar_height: CMD_BAR_DEFAULT_H,
        sb_interval_label: null_mut(),
        sb_interval: null_mut(),
        sb_unit: null_mut(),
        sb_loop: null_mut(),
        sb_loop_count: null_mut(),
        sb_ending_label: null_mut(),
        sb_ending: null_mut(),
        sb_times: null_mut(),
        sb_selected: null_mut(),
        sb_step: null_mut(),
        sb_loop_on: false,
        sb_ending_kind: omnicrt_native::sendbar::Ending::Cr,
        sb_selected_on: false,
        sb_unit_s: true,
        send_job: None,
        job_line_mode: false,
        job_snapshot: String::new(),
        job_base: 0,
        job_selected: false,
        job_missing_ending: false,
        theme_combo: null_mut(),
        group_combo: null_mut(),
        status: null_mut(),
        toolbar: Vec::new(),
        side_btns: Vec::new(),
        cmd_toolbar: Vec::new(),
        cmd_tree: null_mut(),
        tabbar: null_mut(),
        splitter: null_mut(),
        quick_btns: Vec::new(),
        qbar_btns: Vec::new(),
        tab_hits: Vec::new(),
        panel_brush: null_mut(),
        edit_brush: null_mut(),
        applied_theme: None,
        theme_closed: false,
        backend,
        sidebar_collapsed: config.sidebar_collapsed,
        sidebar_width: 260,
        sidebar_rows: Vec::new(),
        selected_row: None,
        collapsed_session_folders: std::collections::HashSet::new(),
        cmd_root_expanded: true,
        quick_group: config.quick_button_group.clone(),
        config,
        config_path,
        store,
        tabs: Vec::new(),
        active: 0,
        next_tab_id: 1,
        sidebar_filter: String::new(),
        selected_cmd: None,
        cmd_clipboard: None,
        cmd_tree_state: cmdtree::CmdTreeState::new(),
        selected_tree: None,
        selected_button_id: None,
        context_button: None,
        dpi: 96,
        ui_font: null_mut(),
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
        status_text: omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::StatusReady).into(),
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
        dialogs::register(instance);

        let win_title = wide_z(&format!(
            "OmniCRT Native v{} · {}",
            env!("CARGO_PKG_VERSION"),
            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::AppSubtitle)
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
    // Reconcile before painting, and after any event that could change the
    // active tab or its theme. Unchanged themes do no drawing work.
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if !ptr.is_null() && matches!(msg, WM_PAINT | WM_ERASEBKGND | WM_PRINTCLIENT) {
        (*ptr).reconcile_theme();
    }
    let result = frame_proc_dispatch(hwnd, msg, wparam, lparam);
    if msg != WM_NCCREATE && msg != WM_DESTROY && msg != WM_NCDESTROY {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if !ptr.is_null() {
            (*ptr).reconcile_theme();
        }
    }
    result
}

unsafe extern "system" fn frame_proc_dispatch(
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
            (*ptr).color_control(wparam as HDC, lparam as HWND, msg)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            if dis.CtlType == windows_sys::Win32::UI::Controls::ODT_MENU {
                chrome::paint_dialog_menu(&*ptr, dis);
            } else if (*ptr).is_sendbar_check(dis.CtlID as i32) {
                let checked = (*ptr).sendbar_checked(dis.CtlID as i32);
                chrome::paint_sendbar_check(&*ptr, dis, checked);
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
            if wparam == TIMER_SEND {
                (*ptr).on_send_timer();
            } else {
                (*ptr).on_timer();
            }
            0
        }
        WM_APP_FOCUS_TERM => {
            if wparam == 1 {
                focus_session_terminal(&*ptr);
            } else {
                focus_term_unless_search(&*ptr);
            }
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
                let previous = lparam as HWND;
                let from_tool = !previous.is_null() && dialogs::is_floating_tool(previous);
                let focus = GetFocus();
                // Returning from a tool window restores terminal input. Keep
                // deliberate editing or sidebar navigation when restoring the
                // main window itself.
                if from_tool
                    && focus != (*ptr).cmd_edit
                    && !(*ptr).is_sendbar_edit(focus)
                    && focus != (*ptr).search
                {
                    focus_session_terminal(&*ptr);
                } else {
                    focus_term_unless_search(&*ptr);
                }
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
            let combo_open = (id == ID_THEME || id == ID_GROUP || id == ID_SB_UNIT) && code != CBN_SELCHANGE;
            let keep_cmd_focus = matches!(
                id,
                ID_CM_NEW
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
            let toolbar_action = (*ptr)
                .toolbar
                .iter()
                .any(|&h| GetDlgCtrlID(h) == id);
            if toolbar_action && code == BN_CLICKED {
                schedule_session_focus(hwnd);
            } else if (id == ID_THEME || id == ID_GROUP) && code == CBN_SELCHANGE {
                schedule_session_focus(hwnd);
            } else if matches!(
                id,
                ID_SB_INTERVAL
                    | ID_SB_UNIT
                    | ID_SB_LOOP
                    | ID_SB_LOOP_COUNT
                    | ID_SB_ENDING
                    | ID_SB_SELECTED
                    | ID_SB_STEP
            ) || id == ID_CMD_SEND
                || id == ID_CMD_CLEAR
            {
                // Keep focus in the command bar while editing send options.
            } else if id != ID_SEARCH
                && id != ID_CMD_EDIT
                && code == BN_CLICKED
                && !combo_open
                && !keep_cmd_focus
            {
                // Only real clicks: focus notifications (EN_KILLFOCUS) arrive mid
                // mouse-down, and moving focus then cancels the button press.
                schedule_focus_terminal(hwnd);
            }
            0
        }
        WM_CLOSE => {
            omnicrt_native::applog::info("application exit");
            (*ptr).stop_tftp();
            (*ptr).save_config();
            (*ptr).backend.send(BackendCmd::Shutdown);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            (*ptr).theme_closed = true;
            if !(*ptr).cmd_tree_state.tip_hwnd.is_null() {
                DestroyWindow((*ptr).cmd_tree_state.tip_hwnd);
                (*ptr).cmd_tree_state.tip_hwnd = null_mut();
            }
            dialogs::close_notes();
            KillTimer(hwnd, TIMER_ID);
            KillTimer(hwnd, TIMER_SEND);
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
            if let Some(sw) = self
                .config
                .extra
                .get("sidebarWidth")
                .or_else(|| self.config.extra.get("paneWidth"))
                .and_then(|v| v.as_i64())
            {
                self.sidebar_width = (sw as i32).clamp(160, 520);
            }
            if let Some(height) = self
                .config
                .extra
                .get("cmdBarHeight")
                .and_then(|v| v.as_i64())
            {
                self.cmd_bar_height = (height as i32).clamp(CMD_BAR_MIN_H, 1200);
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
            self.create_sendbar_controls(GetModuleHandleW(null()));
            chrome::subclass_combo(self.theme_combo);
            chrome::subclass_combo(self.group_combo);
            self.recreate_fonts();
            self.apply_theme();
            self.fill_theme_combo();
            self.fill_group_combo();
            self.rebuild_sidebar_tree();
            self.rebuild_quick_buttons();
            self.layout();
            SetTimer(hwnd, TIMER_ID, 33, None);
            set_cue(self.search, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::SearchPlaceholder));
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
        let captions = self.toolbar_captions();
        let tb_ids = [
            ID_SIDEBAR, ID_MENU, ID_QUICK, ID_RECONNECT, ID_DISCONNECT,
            ID_LOG, ID_TS, ID_SCRIPT, ID_DATA, ID_TFTP, ID_CREDS,
            ID_MACVAULT_BTN, ID_NOTES, ID_TOOLS, ID_AI,
        ];
        for (id, label) in tb_ids.into_iter().zip(captions.iter()) {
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
        use omnicrt_native::i18n::{tr, Text};
        for (id, label) in [
            (ID_ADD_SESSION, tr(Text::SideAddSession)),
            (ID_ADD_FOLDER, tr(Text::SideAddFolder)),
            (ID_EDIT, tr(Text::SideEdit)),
            (ID_DELETE, tr(Text::SideDel)),
        ] {
            self.side_btns.push(mk_btn_in(self.hwnd, id, label));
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
            self.cmd_toolbar.push(mk_btn_in(self.hwnd, id, ""));
        }
        self.search = child(
            self.hwnd,
            inst,
            w!("EDIT"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_BORDER | ES_AUTOHSCROLL as u32,
            ID_SEARCH,
        );
        cmdtree::subclass_cmd_filter(self.search);
        self.cmd_tree = CreateWindowExW(
            0,
            cmdtree::CMD_TREE_CLASS,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            self.hwnd,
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
            omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::StatusReady),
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
                | ES_WANTRETURN as u32
                | ES_NOHIDESEL,
            ID_CMD_EDIT,
        );
        self.cmd_send = mk_btn_in(self.hwnd, ID_CMD_SEND, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CmdSend));
        self.cmd_clear = mk_btn_in(self.hwnd, ID_CMD_CLEAR, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CmdClear));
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
            (ID_BTN_EDIT, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::SideEdit)),
            (ID_BTN_DEL, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::SideDel)),
        ] {
            self.qbar_btns.push(mk_btn(id, label));
        }
    }

    pub(super) fn layout(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        self.reconcile_theme();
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

        let right = if self.sidebar_collapsed {
            cmdtree::hide_tip(self);
            unsafe {
                ShowWindow(self.splitter, SW_HIDE);
                ShowWindow(self.search, SW_HIDE);
                ShowWindow(self.cmd_tree, SW_HIDE);
                for btn in self.side_btns.iter().chain(self.cmd_toolbar.iter()) {
                    ShowWindow(*btn, SW_HIDE);
                }
            }
            0
        } else {
            let side_w = dp(dpi, self.sidebar_width).clamp(d(160), (w - d(200)).max(d(160)));
            let split_w = d(4);
            let avail_w = (side_w - d(8)).max(d(40));
            let gap = d(3);

            // Row 1: +Session / +Folder / Edit / Del
            let row1_y = body_y + d(4);
            let row1_h = d(24);
            use omnicrt_native::i18n::{tr, Text};
            let side_labels = [
                tr(Text::SideAddSession),
                tr(Text::SideAddFolder),
                tr(Text::SideEdit),
                tr(Text::SideDel),
            ];
            let mut desired: Vec<i32> = side_labels
                .iter()
                .map(|s| self.measure_ui(s) + d(12))
                .collect();
            let total_w: i32 =
                desired.iter().sum::<i32>() + gap * (side_labels.len() as i32 - 1);
            if total_w > avail_w && total_w > 0 {
                let target_sum = (avail_w - gap * (side_labels.len() as i32 - 1)).max(d(40));
                let raw_sum: i32 = desired.iter().sum();
                if raw_sum > 0 {
                    for bw in &mut desired {
                        *bw = (*bw * target_sum / raw_sum).max(d(24));
                    }
                }
            } else if total_w < avail_w {
                let extra = avail_w - total_w;
                let per = extra / side_labels.len() as i32;
                for bw in &mut desired {
                    *bw += per;
                }
            }
            let mut sx = d(4);
            for (i, btn) in self.side_btns.iter().enumerate() {
                let bw = if i + 1 == self.side_btns.len() {
                    (d(4) + avail_w - sx).max(d(24))
                } else {
                    desired[i]
                };
                unsafe {
                    ShowWindow(*btn, SW_SHOW);
                    SetWindowPos(
                        *btn,
                        null_mut(),
                        sx,
                        row1_y,
                        bw,
                        row1_h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                    );
                }
                sx += bw + gap;
            }

            // Row 2: Flat command icon toolbar directly beneath Row 1
            let row2_y = row1_y + row1_h + d(3);
            let icon_h = d(24);
            let n = self.cmd_toolbar.len() as i32;
            let igap = d(2);
            let extra_sep = d(6);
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
                        row2_y,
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

            // Row 3: Shared search box
            let search_y = row2_y + icon_h + d(4);
            let search_h = d(22);

            // Row 4: Unified tree (sessions on top, Command Manager below)
            let tree_y = search_y + search_h + d(4);
            let tree_h = (body_y + body_h - tree_y - d(4)).max(1);

            unsafe {
                ShowWindow(self.search, SW_SHOW);
                ShowWindow(self.cmd_tree, SW_SHOW);
                ShowWindow(self.splitter, SW_SHOW);
                SetWindowPos(
                    self.search,
                    null_mut(),
                    d(4),
                    search_y,
                    avail_w,
                    search_h,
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
                SetWindowPos(
                    self.splitter,
                    null_mut(),
                    side_w,
                    body_y,
                    split_w,
                    body_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
            self.update_sidebar_toolbar_states();
            side_w + split_w
        };

        let right_w = (w - right).max(1);
        let any_docked = self.notes_docked || self.ai_docked;
        let (term_w, notes_split_x, notes_split_w, notes_dock_x) = if any_docked {
            let nsw = d(6);
            let dock_w = dp(dpi, self.notes_dock_width)
                .clamp(d(240), (right_w - d(160) - nsw).max(d(240)));
            let tw = (right_w - dock_w - nsw).max(d(120));
            (tw, Some(right + tw), nsw, right + tw + nsw)
        } else {
            (right_w, None, 0, w)
        };
        let avail_h = body_h - tab_h;
        let cmd_split_h = if self.cmd_bar_visible && avail_h > d(140) {
            d(6)
        } else {
            0
        };
        let max_cmd_h = (avail_h - cmd_split_h - d(80)).max(d(CMD_BAR_MIN_H));
        let cmd_h = if cmd_split_h > 0 {
            let extra_rows = (self.sendbar_rows(right_w) - 1).max(0);
            let min_h = d(CMD_BAR_MIN_H + 27 * extra_rows);
            d(self.cmd_bar_height).clamp(min_h, max_cmd_h.max(min_h))
        } else {
            0
        };
        let term_h = (avail_h - cmd_split_h - cmd_h).max(1);
        self.notes_dock_rect = RECT {
            left: notes_dock_x,
            top: body_y,
            right: w,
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
            if let Some(nsx) = notes_split_x {
                ShowWindow(self.notes_splitter, SW_SHOW);
                SetWindowPos(
                    self.notes_splitter,
                    null_mut(),
                    nsx,
                    body_y,
                    notes_split_w,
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
                let rows = self.sendbar_rows(right_w);
                let row_h = d(24);
                let controls_h = rows * row_h + (rows - 1) * d(3) + d(4);
                let edit_h = (inner_h - controls_h).max(d(48));
                let btn_w = self.sendbar_action_width();
                let btn_h = ((edit_h - d(4)) / 2).clamp(d(22), d(34));
                let edit_w = (right_w - btn_w - d(14)).max(1);
                ShowWindow(self.cmd_splitter, SW_SHOW);
                ShowWindow(self.cmd_edit, SW_SHOW);
                ShowWindow(self.cmd_send, SW_SHOW);
                ShowWindow(self.cmd_clear, SW_SHOW);
                MoveWindow(self.cmd_splitter, right, split_y, right_w, cmd_split_h, 1);
                MoveWindow(self.cmd_edit, right + d(4), cmd_y, edit_w, edit_h, 1);
                MoveWindow(self.cmd_send, right + right_w - btn_w - d(4), cmd_y, btn_w, btn_h, 1);
                MoveWindow(
                    self.cmd_clear,
                    right + right_w - btn_w - d(4),
                    cmd_y + btn_h + d(4),
                    btn_w,
                    btn_h,
                    1,
                );
                self.layout_sendbar(right, cmd_y + edit_h + d(3), right_w, rows, row_h);
            } else {
                ShowWindow(self.cmd_splitter, SW_HIDE);
                ShowWindow(self.cmd_edit, SW_HIDE);
                ShowWindow(self.cmd_send, SW_HIDE);
                ShowWindow(self.cmd_clear, SW_HIDE);
                self.show_sendbar(false);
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
        self.check_send_job_target();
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
        if self.tick % 15 == 0 {
            self.applog_check_stuck();
        }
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
                    self.applog_conn_status(id, status, &message);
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
                    self.set_status(&localize_status_message(&message));
                    self.check_send_job_target();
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
                    self.applog_vault_events(id);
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
                        self.set_status(&if omnicrt_native::i18n::is_zh() { format!("正在记录日志：{path}") } else { format!("Logging to {path}") });
                    } else if path.is_empty() {
                        self.set_status(omnicrt_native::i18n::pick("日志启动失败", "Log failed"));
                    }
                    self.layout();
                    dirty = true;
                }
                BackendEvt::ScriptDone { id, ok, message } => {
                    if ok {
                        omnicrt_native::applog::tools("script finished");
                    } else {
                        omnicrt_native::applog::tools_warn("script stopped or failed");
                    }
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.script_running = false;
                        push_script_log(
                            tab,
                            &format!("[{}] {message}", if ok { "ok" } else { "stopped" }),
                        );
                    }
                    self.set_status(&localize_status_message(&message));
                }
            }
        }
        for tab in &mut self.tabs {
            if tab.reconnect_hint_pending && !tab.reconnect_hint_shown {
                feed_tab(tab, omnicrt_native::i18n::pick("\r\n[已断开 — 按 Enter 重新连接]\r\n", "\r\n[Disconnected — press Enter to reconnect]\r\n"));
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
            self.rebuild_sidebar_tree();
            return Deferred::None;
        }
        if id == ID_THEME && code == CBN_SELCHANGE {
            let idx = combo_index(self.theme_combo);
            if let Some(theme) = THEMES.get(idx) {
                self.config.theme = theme.id.to_string();
                omnicrt_native::applog::usage(&format!("theme {}", theme.id));
                self.apply_theme();
                self.save_config();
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
            self.quick_group = if combo_index(self.group_combo) == 0 {
                "All".to_string()
            } else {
                combo_text(self.group_combo)
            };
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
                    Ok(()) => self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已启动外部工具：{}", tool.name) } else { format!("Launched external tool: {}", tool.name) }),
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
                omnicrt_native::applog::usage("quick button");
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
                self.layout();
                Deferred::None
            }
            ID_SESS_CTX_CONNECT => {
                if let Some(TreeRef::Session(id)) = self.selected_tree.clone() {
                    self.connect_session(&id);
                }
                Deferred::None
            }
            ID_MENU => {
                self.popup_menu();
                Deferred::None
            }
            ID_QUICK => Deferred::Quick,
            ID_RECONNECT => {
                self.reconnect();
                schedule_session_focus(self.hwnd);
                Deferred::None
            }
            ID_DISCONNECT => {
                self.disconnect();
                Deferred::None
            }
            ID_LOG => {
                omnicrt_native::applog::usage("open session log");
                Deferred::Log
            }
            ID_TS => {
                self.toggle_timestamps();
                Deferred::None
            }
            ID_SCRIPT => {
                omnicrt_native::applog::usage("open script");
                Deferred::Script
            }
            ID_DATA => {
                omnicrt_native::applog::usage("open data source");
                Deferred::Data
            }
            ID_TFTP => {
                omnicrt_native::applog::usage("open tftp");
                Deferred::Tftp
            }
            ID_CREDS => {
                omnicrt_native::applog::usage("open creds");
                Deferred::Creds
            }
            ID_MACVAULT | ID_MACVAULT_BTN => {
                omnicrt_native::applog::usage("open onu password manager");
                Deferred::MacVault
            }
            ID_MACVAULT_TOGGLE => {
                let next = !self.onu_vault_enabled();
                self.set_onu_vault_enabled(next);
                Deferred::None
            }
            ID_APPLOG_OPEN => {
                let dir = omnicrt_native::applog::diag_dir();
                let dir = if dir.as_os_str().is_empty() { self.store.data_dir.join("diag") } else { dir };
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                Deferred::None
            }
            ID_APPLOG_EXPORT => Deferred::ExportLogs,
            ID_APPLOG_TOGGLE => {
                let next = !self.app_log_enabled();
                if !next {
                    omnicrt_native::applog::info("diagnostic log disabled");
                }
                omnicrt_native::applog::set_enabled(next);
                self.config
                    .extra
                    .insert("appLog".to_string(), serde_json::Value::Bool(next));
                self.save_config();
                if next {
                    omnicrt_native::applog::info("diagnostic log enabled");
                    self.set_status(omnicrt_native::i18n::pick("已开启诊断日志", "Diagnostic logs enabled"));
                } else {
                    self.set_status(omnicrt_native::i18n::pick("已关闭诊断日志", "Diagnostic logs disabled"));
                }
                Deferred::None
            }
            ID_LANG_AUTO => {
                self.set_language(omnicrt_native::i18n::LangPref::Auto);
                Deferred::None
            }
            ID_LANG_ZH => {
                self.set_language(omnicrt_native::i18n::LangPref::Zh);
                Deferred::None
            }
            ID_LANG_EN => {
                self.set_language(omnicrt_native::i18n::LangPref::En);
                Deferred::None
            }
            ID_NOTES => {
                omnicrt_native::applog::usage("open notes");
                Deferred::Notes
            }
            ID_TOOLS => {
                if self.store.tools.is_empty() || dialogs::is_tool_hidden(ID_TOOLS) {
                    Deferred::ToolsManage
                } else {
                    self.popup_tools_menu();
                    Deferred::None
                }
            }
            ID_TOOLS_MANAGE => Deferred::ToolsManage,
            ID_AI => {
                omnicrt_native::applog::usage("open ai");
                Deferred::Ai
            }
            ID_CMD_SEND => {
                if code == 5 && self.send_job.is_none() {
                    // Owner-drawn buttons report a fast second click as BN_DOUBLECLICKED.
                    self.start_send_job(omnicrt_native::sendbar::Mode::Batch);
                } else if code != BN_CLICKED {
                } else if self.send_job.is_some() {
                    if !self.job_line_mode {
                        self.stop_send_job(omnicrt_native::i18n::pick("已停止发送", "Sending stopped"));
                    }
                } else {
                    self.start_send_job(omnicrt_native::sendbar::Mode::Batch);
                }
                Deferred::None
            }
            ID_CMD_CLEAR => {
                set_text(self.cmd_edit, "");
                Deferred::None
            }
            ID_SB_STEP => {
                if code == 5 && self.send_job.is_none() {
                    self.start_send_job(omnicrt_native::sendbar::Mode::Lines);
                } else if code == BN_CLICKED {
                    if self.send_job.is_some() {
                        if self.job_line_mode {
                            self.stop_send_job(omnicrt_native::i18n::pick("已停止发送", "Sending stopped"));
                        }
                    } else {
                        self.start_send_job(omnicrt_native::sendbar::Mode::Lines);
                    }
                }
                Deferred::None
            }
            ID_SB_LOOP | ID_SB_SELECTED => {
                if code == BN_CLICKED || code == 5 {
                    self.toggle_sendbar_check(id);
                }
                Deferred::None
            }
            ID_SB_UNIT => {
                if code == CBN_SELCHANGE {
                    let idx = combo_index(self.sb_unit);
                    self.sb_unit_s = idx == 1;
                    self.save_sendbar_config();
                }
                Deferred::None
            }
            ID_SB_ENDING => {
                if code == CBN_SELCHANGE {
                    let idx = combo_index(self.sb_ending);
                    self.sb_ending_kind = omnicrt_native::sendbar::Ending::from_index(idx);
                    self.save_sendbar_config();
                }
                Deferred::None
            }
            ID_SB_INTERVAL | ID_SB_LOOP_COUNT => {
                // EN_KILLFOCUS: EN_CHANGE also fires while loading, before the other fields exist.
                if code == 0x0200 {
                    self.save_sendbar_config();
                }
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
                } else if id == ID_CM_SEND {
                    if let Some(TreeRef::Session(session)) = self.selected_tree.clone() {
                        self.connect_session(&session);
                        schedule_session_focus(self.hwnd);
                    }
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
                } else if id == ID_CM_DEL && self.tree_item_editable() {
                    Deferred::Delete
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
                } else if id == ID_CM_PROPS && self.tree_item_editable() {
                    Deferred::Edit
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

    fn rebuild_tree(&mut self) {
        self.rebuild_sidebar_tree();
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
        combo_add(self.group_combo, omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::GroupAll));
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
        // One app-wide theme; legacy per-session values in sessions.json are ignored.
        self.config.theme.as_str()
    }

    pub(super) fn send_input(&mut self, data: Vec<u8>) {
        let Some(tab) = self.active() else {
            return;
        };
        if data.is_empty() {
            return;
        }
        let id = tab.id;
        self.send_input_to(id, data);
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
        applog_connect_attempt("connect", &session);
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
        schedule_session_focus(self.hwnd);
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
        applog_connect_attempt("reconnect", &cfg);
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
            applog_connect_attempt("disconnect requested", &tab.session.clone());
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
        let zh = omnicrt_native::i18n::is_zh();
        let Some(tab) = self.active() else {
            return if zh { "无活动会话 — 仅修改默认设置" } else { "No active session — default settings only" }.into();
        };
        if tab.logging && !tab.log_path.is_empty() {
            if zh { format!("正在记录：{}", tab.log_path) } else { format!("Logging to: {}", tab.log_path) }
        } else if tab.logging {
            if zh { "正在记录" } else { "Logging" }.into()
        } else {
            if zh { "未记录" } else { "Not logging" }.into()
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
            return Err(omnicrt_native::i18n::pick("无活动会话", "No active session").into());
        };
        if tab.status != ConnStatus::Connected {
            return Err(omnicrt_native::i18n::pick("请先连接会话再记录日志", "Connect the session before logging").into());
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
        schedule_session_focus(self.hwnd);
    }

    pub(super) fn close_active_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let id = self.tabs[self.active].id;
        if self.send_job.as_ref().map(|j| j.tab_id) == Some(id) {
            self.stop_send_job(omnicrt_native::i18n::pick(
                "目标会话已关闭，发送已停止",
                "Target session closed; sending stopped",
            ));
        }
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
        schedule_session_focus(self.hwnd);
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
            self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已选中 {}", button.label) } else { format!("Selected {}", button.label) });
        }
    }

    pub(super) fn run_script(&mut self, source: &str) {
        let Some(tab) = self.active_mut() else {
            self.set_status(omnicrt_native::i18n::pick("请先打开会话再运行脚本", "Open a session before running a script"));
            return;
        };
        if tab.status != ConnStatus::Connected {
            self.set_status(omnicrt_native::i18n::pick("请先连接会话再运行脚本", "Connect a session before running a script"));
            return;
        }
        tab.script_running = true;
        omnicrt_native::applog::tools("script start");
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
        let Some(selected) = self.selected_tree.clone() else {
            self.set_status(omnicrt_native::i18n::pick("请先选择一个会话或文件夹", "Select a session or folder"));
            return;
        };
        match selected {
            TreeRef::Session(id) => {
                self.store.sessions.retain(|s| s.id != id);
                if matches!(
                    &self.cmd_clipboard,
                    Some(SidebarClipboard::Session { session, is_cut: true }) if session.id == id
                ) {
                    self.cmd_clipboard = None;
                }
                let _ = self.store.save_sessions();
            }
            TreeRef::Folder(id) if is_virtual_folder(&id) => {
                self.set_status(omnicrt_native::i18n::pick("该分组目录来自会话的分组名", "This group folder comes from session group names"));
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
        self.selected_row = None;
        self.selected_tree = None;
        self.rebuild_sidebar_tree();
    }

    fn delete_button(&mut self) {
        let Some(id) = self.selected_button_id.clone() else {
            self.set_status(omnicrt_native::i18n::pick("请先选择要删除的快捷按钮", "Choose a quick button to delete"));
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
            self.set_status(omnicrt_native::i18n::pick("当前分组没有快捷按钮", "No quick buttons in this group"));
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
                    omnicrt_native::i18n::pick("编辑按钮", "Edit Button"),
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CTX_DEL,
                    omnicrt_native::i18n::pick("删除按钮", "Delete Button"),
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CTX_RUN,
                    omnicrt_native::i18n::pick("发送命令", "Run Command"),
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
        if dir != omnicrt_native::applog::log_dir() {
            omnicrt_native::applog::info("data directory changed; diagnostic log moves");
            omnicrt_native::applog::configure(&dir, self.app_log_enabled());
            omnicrt_native::applog::info(&format!(
                "OmniCRT Native v{} diagnostic log continued in new data directory",
                env!("CARGO_PKG_VERSION")
            ));
        }
        self.store = Store::load(dir);
        applog_check_data_files(&self.store.data_dir);
        self.vault_state = macvault_ui::VaultState::Unloaded;
        self.pending_vault_updates.clear();
        for tab in &mut self.tabs {
            let enc = tab.session.encoding.clone();
            tab.vault.reset(&enc);
        }
        self.rebuild_sidebar_tree();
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
        if self.sidebar_collapsed {
            self.sidebar_collapsed = false;
            self.config.sidebar_collapsed = false;
            self.layout();
        }
        unsafe {
            SetFocus(self.search);
            SendMessageW(self.search, EM_SETSEL, 0, -1);
        }
    }

    fn sync_selection_from_row(&mut self) {
        let kind = self.selected_row.as_deref().and_then(|key| {
            self.sidebar_rows
                .iter()
                .find(|r| r.key == key)
                .map(|r| r.kind.clone())
        });
        match kind {
            Some(UnifiedRowKind::SessionFolder { id, .. }) => {
                self.selected_tree = Some(TreeRef::Folder(id));
                self.selected_cmd = None;
            }
            Some(UnifiedRowKind::Session { id }) => {
                self.selected_tree = Some(TreeRef::Session(id));
                self.selected_cmd = None;
            }
            Some(UnifiedRowKind::CmdFolder { id, .. } | UnifiedRowKind::CmdItem { id, .. }) => {
                self.selected_tree = None;
                self.selected_cmd = Some(id);
            }
            Some(UnifiedRowKind::CmdRoot { .. }) => {
                self.selected_tree = None;
                self.selected_cmd = None;
            }
            _ => {
                self.selected_row = None;
                self.selected_tree = None;
                self.selected_cmd = None;
            }
        }
    }

    pub(super) fn select_sidebar_row(&mut self, key: Option<String>) {
        self.selected_row = key;
        self.sync_selection_from_row();
        self.update_sidebar_toolbar_states();
        if !self.cmd_tree.is_null() {
            invalidate(self.cmd_tree);
        }
    }

    pub(super) fn select_cmd_node(&mut self, id: Option<String>) {
        match id {
            Some(cid) => {
                self.cmd_root_expanded = true;
                let key = match find_node(&self.store.commands.items, &cid) {
                    Some(CommandNode::Folder { .. }) => key_for_cmd_folder(&cid),
                    _ => key_for_cmd_item(&cid),
                };
                self.selected_row = Some(key);
                self.selected_cmd = Some(cid);
                self.selected_tree = None;
            }
            None => {
                self.selected_row = None;
                self.selected_cmd = None;
                self.selected_tree = None;
            }
        }
        self.update_sidebar_toolbar_states();
        if !self.cmd_tree.is_null() {
            invalidate(self.cmd_tree);
        }
    }

    pub(super) fn update_sidebar_toolbar_states(&self) {
        self.update_cmd_toolbar_state();
        let has_sess = self.selected_tree.is_some();
        for (i, btn) in self.side_btns.iter().enumerate() {
            let enabled = match i {
                2 | 3 => has_sess, // Edit, Del
                _ => true,         // +Session, +Folder
            };
            unsafe {
                EnableWindow(*btn, if enabled { 1 } else { 0 });
                InvalidateRect(*btn, null(), 0);
            }
        }
    }

    pub(super) fn update_cmd_toolbar_state(&self) {
        let selected = self.selected_row.as_deref().and_then(|key| {
            self.sidebar_rows
                .iter()
                .find(|r| r.key == key)
                .map(|r| &r.kind)
        });
        let states = omnicrt_native::sidebar::sidebar_icon_states(
            &self.store,
            selected,
            self.selected_cmd.as_deref(),
            self.cmd_clipboard.as_ref(),
        );
        for (btn, enabled) in self.cmd_toolbar.iter().zip(states.iter()) {
            unsafe {
                EnableWindow(*btn, if *enabled { 1 } else { 0 });
                InvalidateRect(*btn, null(), 0);
            }
        }
    }

    pub(super) fn rebuild_sidebar_tree(&mut self) {
        self.sidebar_rows = build_unified_rows(
            &self.store.folders,
            &self.store.sessions,
            &self.collapsed_session_folders,
            &self.store.commands.items,
            self.cmd_root_expanded,
            &self.sidebar_filter,
        );
        self.sync_selection_from_row();
        cmdtree::clamp_scroll(self);
        self.update_sidebar_toolbar_states();
        if !self.cmd_tree.is_null() {
            invalidate(self.cmd_tree);
        }
    }

    pub(super) fn rebuild_cmd_tree(&mut self) {
        self.rebuild_sidebar_tree();
    }

    pub(super) fn cmd_drop_move(&mut self, src_id: &str, target: DropTarget) {
        if move_node(&mut self.store.commands.items, src_id, target) {
            let _ = self.store.save_commands();
            self.select_cmd_node(Some(src_id.to_string()));
            self.rebuild_sidebar_tree();
            cmdtree::ensure_selected_visible(self);
        }
    }

    fn tree_item_editable(&self) -> bool {
        match &self.selected_tree {
            Some(TreeRef::Session(id)) => self.store.session_by_id(id).is_some(),
            Some(TreeRef::Folder(id)) => {
                !is_virtual_folder(id) && self.store.folders.iter().any(|f| &f.id == id)
            }
            None => false,
        }
    }

    fn selected_sidebar_kind(&self) -> Option<UnifiedRowKind> {
        let key = self.selected_row.as_deref()?;
        self.sidebar_rows
            .iter()
            .find(|r| r.key == key)
            .map(|r| r.kind.clone())
    }

    fn cmd_copy_or_cut(&mut self, is_cut: bool) {
        if let Some(TreeRef::Session(id)) = &self.selected_tree {
            if let Some(session) = self.store.session_by_id(id).cloned() {
                let name = if session.name.trim().is_empty() {
                    session.display_target()
                } else {
                    session.name.clone()
                };
                self.cmd_clipboard = Some(SidebarClipboard::Session {
                    session: Box::new(session),
                    is_cut,
                });
                self.update_cmd_toolbar_state();
                self.set_status(&if omnicrt_native::i18n::is_zh() {
                    format!("{}：{}", if is_cut { "已剪切" } else { "已复制" }, name)
                } else {
                    format!("{}: {}", if is_cut { "Cut" } else { "Copied" }, name)
                });
            }
            return;
        }
        let Some(id) = self.selected_cmd.as_deref() else {
            return;
        };
        if let Some(node) = find_node(&self.store.commands.items, id).cloned() {
            let name = node.name().to_string();
            self.cmd_clipboard = Some(SidebarClipboard::Command { node, is_cut });
            self.update_cmd_toolbar_state();
            self.set_status(&if omnicrt_native::i18n::is_zh() {
                format!("{}：{}", if is_cut { "已剪切" } else { "已复制" }, name)
            } else {
                format!("{}: {}", if is_cut { "Cut" } else { "Copied" }, name)
            });
        }
    }

    fn cmd_paste(&mut self) {
        let Some(clipboard) = self.cmd_clipboard.clone() else {
            return;
        };
        let selected = self.selected_sidebar_kind();
        let compatible = if self.selected_cmd.is_some() {
            matches!(clipboard, SidebarClipboard::Command { .. })
        } else {
            clipboard.can_paste(selected.as_ref())
        };
        if !compatible {
            self.set_status(omnicrt_native::i18n::pick("会话只能粘贴到会话区域，命令只能粘贴到命令区域", "Sessions can only be pasted into sessions, and commands into commands"));
            return;
        }
        if let SidebarClipboard::Session { is_cut, .. } = &clipboard {
            let Some(target) =
                omnicrt_native::sidebar::session_paste_target(&self.store, selected.as_ref())
            else {
                return;
            };
            match omnicrt_native::sidebar::paste_session(&mut self.store, &target, &clipboard) {
                Ok(id) => {
                    if *is_cut {
                        self.cmd_clipboard = None;
                    }
                    // Make the pasted session visible, including any parent folders.
                    let mut folder = target;
                    for _ in 0..=self.store.folders.len() {
                        if folder.is_empty() {
                            break;
                        }
                        self.collapsed_session_folders.remove(&folder);
                        folder = self
                            .store
                            .folders
                            .iter()
                            .find(|f| f.id == folder)
                            .map(|f| f.parent_id.clone())
                            .unwrap_or_default();
                    }
                    self.selected_row = Some(omnicrt_native::sidebar::key_for_session(&id));
                    self.rebuild_sidebar_tree();
                    cmdtree::ensure_selected_visible(self);
                    self.set_status(if *is_cut {
                        omnicrt_native::i18n::pick("已移动会话", "Session moved")
                    } else {
                        omnicrt_native::i18n::pick("已粘贴会话副本", "Session copy pasted")
                    });
                }
                Err(e) => {
                    self.update_cmd_toolbar_state();
                    self.set_status(&e);
                }
            }
            return;
        }
        let SidebarClipboard::Command { node, is_cut } = clipboard else {
            return;
        };
        let target_folder = target_folder_for_selection(
            &self.store.commands.items,
            self.selected_cmd.as_deref(),
        );
        if let Some(new_id) = paste_node(
            &mut self.store.commands.items,
            &target_folder,
            &node,
            is_cut,
        ) {
            if is_cut {
                self.cmd_clipboard = None;
            }
            let _ = self.store.save_commands();
            self.select_cmd_node(Some(new_id));
            self.rebuild_sidebar_tree();
            cmdtree::ensure_selected_visible(self);
        } else if is_cut {
            self.set_status(omnicrt_native::i18n::pick("无法将文件夹移动到自身或其子文件夹内", "Cannot move a folder into itself or a subfolder"));
        }
    }

    fn cmd_delete(&mut self, id: &str) {
        if remove_node(&mut self.store.commands.items, id).is_some() {
            if self
                .cmd_clipboard
                .as_ref()
                .is_some_and(|c| matches!(c, SidebarClipboard::Command { node, .. } if node.id() == id))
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
            self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已复制命令内容：{}", name) } else { format!("Copied command: {}", name) });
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
            self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已填入命令框：{}", name) } else { format!("Filled command bar: {}", name) });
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
                self.applog_vault_events(id);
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
        omnicrt_native::applog::usage(if all_sessions {
            "command manager run all"
        } else {
            "command manager run"
        });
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
                        self.set_status(omnicrt_native::i18n::pick("请先连接会话再运行脚本", "Connect a session before running a script"));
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
                    self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已在 {} 个会话运行脚本：{}", count, name) } else { format!("Running script in {} tab(s): {}", count, name) });
                } else {
                    self.run_script(&content);
                }
            }
            CommandAction::Send => {
                let steps = prepare_send_steps(&content);
                if steps.is_empty() {
                    self.set_status(omnicrt_native::i18n::pick("命令内容为空", "Command content is empty"));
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
                        self.set_status(omnicrt_native::i18n::pick("请先连接会话再发送命令", "Connect a session before sending commands"));
                        return;
                    }
                    let count = connected_idxs.len();
                    for idx in connected_idxs {
                        self.send_steps_to_tab(idx, steps.clone());
                    }
                    self.set_status(&if omnicrt_native::i18n::is_zh() { format!("已发送到 {} 个会话：{}", count, name) } else { format!("Sent to {} tab(s): {}", count, name) });
                } else {
                    let connected = self
                        .active()
                        .map(|t| t.status == ConnStatus::Connected)
                        .unwrap_or(false);
                    if !connected {
                        self.set_status(omnicrt_native::i18n::pick("请先连接会话再发送命令", "Connect a session before sending commands"));
                        return;
                    }
                    self.send_steps_to_tab(self.active, steps);
                }
            }
        }
        self.focus_terminal_now();
    }

    pub(super) fn popup_cmd_context(&mut self, pt: POINT) {
        if let Some(sess_ref) = self.selected_tree.clone() {
            unsafe {
                self.menu_labels.clear();
                let menu = CreatePopupMenu();
                match sess_ref {
                    TreeRef::Session(_) => {
                        append_menu(menu, ID_SESS_CTX_CONNECT, omnicrt_native::i18n::pick("连接会话", "Connect"), &mut self.menu_labels);
                        append_separator(menu);
                        append_menu(menu, ID_CM_CUT, omnicrt_native::i18n::pick("剪切\tCtrl+X", "Cut\tCtrl+X"), &mut self.menu_labels);
                        append_menu(menu, ID_CM_COPY, omnicrt_native::i18n::pick("复制\tCtrl+C", "Copy\tCtrl+C"), &mut self.menu_labels);
                        append_menu(menu, ID_EDIT, omnicrt_native::i18n::pick("编辑...", "Edit..."), &mut self.menu_labels);
                        append_menu(menu, ID_DELETE, omnicrt_native::i18n::pick("删除", "Delete"), &mut self.menu_labels);
                        append_separator(menu);
                        append_menu(menu, ID_ADD_SESSION, omnicrt_native::i18n::pick("新建会话...", "New Session..."), &mut self.menu_labels);
                        append_menu(menu, ID_ADD_FOLDER, omnicrt_native::i18n::pick(omnicrt_native::i18n::pick(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CtxNewFolder), "New Folder..."), "New Folder..."), &mut self.menu_labels);
                    }
                    TreeRef::Folder(_) => {
                        append_menu(menu, ID_ADD_SESSION, omnicrt_native::i18n::pick("新建会话...", "New Session..."), &mut self.menu_labels);
                        append_menu(menu, ID_ADD_FOLDER, omnicrt_native::i18n::pick(omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CtxNewFolder), "New Folder..."), &mut self.menu_labels);
                        append_separator(menu);
                        append_menu(menu, ID_EDIT, omnicrt_native::i18n::pick("编辑...", "Edit..."), &mut self.menu_labels);
                        append_menu(menu, ID_DELETE, omnicrt_native::i18n::pick("删除", "Delete"), &mut self.menu_labels);
                    }
                }
                TrackPopupMenu(
                    menu,
                    TPM_LEFTALIGN | TPM_TOPALIGN,
                    pt.x,
                    pt.y,
                    0,
                    self.hwnd,
                    null(),
                );
                DestroyMenu(menu);
                self.menu_labels.clear();
            }
            return;
        }
        let sel_node = self
            .selected_cmd
            .as_deref()
            .and_then(|id| find_node(&self.store.commands.items, id));
        let is_cmd = sel_node.map(|n| n.is_command()).unwrap_or(false);
        let has_sel = sel_node.is_some();
        let has_clip = matches!(self.cmd_clipboard, Some(SidebarClipboard::Command { .. }));
        unsafe {
            self.menu_labels.clear();
            let menu = CreatePopupMenu();
            if is_cmd {
                append_menu(menu, ID_CM_CTX_SEND, omnicrt_native::i18n::pick("发送命令", "Send Command"), &mut self.menu_labels);
                append_menu(
                    menu,
                    ID_CM_CTX_SEND_ALL,
                    omnicrt_native::i18n::pick("发送命令到所有会话", "Send to All Connected Tabs"),
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CM_CTX_COPY_CONTENT,
                    omnicrt_native::i18n::pick("复制命令内容", "Copy Command Text"),
                    &mut self.menu_labels,
                );
                append_menu(
                    menu,
                    ID_CM_CTX_FILL_CMD,
                    omnicrt_native::i18n::pick("填入命令框", "Fill Command Bar"),
                    &mut self.menu_labels,
                );
                append_separator(menu);
            }
            append_menu(menu, ID_CM_CTX_NEW_CMD, omnicrt_native::i18n::pick("新建命令...", "New Command..."), &mut self.menu_labels);
            append_menu(
                menu,
                ID_CM_CTX_NEW_FOLDER,
                omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CtxNewFolder),
                &mut self.menu_labels,
            );
            append_separator(menu);
            if has_sel {
                append_menu(menu, ID_CM_CTX_CUT, omnicrt_native::i18n::pick("剪切\tCtrl+X", "Cut\tCtrl+X"), &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_COPY, omnicrt_native::i18n::pick("复制\tCtrl+C", "Copy\tCtrl+C"), &mut self.menu_labels);
            }
            if has_clip {
                append_menu(menu, ID_CM_CTX_PASTE, omnicrt_native::i18n::pick("粘贴\tCtrl+V", "Paste\tCtrl+V"), &mut self.menu_labels);
            }
            if has_sel {
                append_separator(menu);
                append_menu(menu, ID_CM_CTX_RENAME, omnicrt_native::i18n::pick("重命名\tF2", "Rename\tF2"), &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_DEL, omnicrt_native::i18n::pick("删除\tDel", "Delete\tDel"), &mut self.menu_labels);
                append_menu(menu, ID_CM_CTX_PROPS, omnicrt_native::i18n::pick("属性...", "Properties..."), &mut self.menu_labels);
            }
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            self.menu_labels.clear();
        }
    }

    fn set_language(&mut self, pref: omnicrt_native::i18n::LangPref) {
        omnicrt_native::applog::usage("language changed");
        use omnicrt_native::i18n::{self, tr, LangPref, Text};
        self.config.language = pref.as_config_str().to_string();
        i18n::init(pref);
        self.save_config();
        let title = format!("OmniCRT Native v{} · {}", env!("CARGO_PKG_VERSION"), tr(Text::AppSubtitle));
        set_text(self.hwnd, &title);
        let captions = self.toolbar_captions();
        for (btn, label) in self.toolbar.iter().zip(captions.iter()) {
            set_text(*btn, label);
        }
        let side_labels = [
            tr(Text::SideAddSession),
            tr(Text::SideAddFolder),
            tr(Text::SideEdit),
            tr(Text::SideDel),
        ];
        for (btn, label) in self.side_btns.iter().zip(side_labels.iter()) {
            set_text(*btn, label);
        }
        let qbar_labels = ["+", tr(Text::SideEdit), tr(Text::SideDel)];
        for (btn, label) in self.qbar_btns.iter().zip(qbar_labels.iter()) {
            set_text(*btn, label);
        }
        set_text(self.cmd_clear, tr(Text::CmdClear));
        self.relang_sendbar();
        set_cue(self.search, tr(Text::SearchPlaceholder));
        self.fill_group_combo();
        self.rebuild_sidebar_tree();
        for tab in &mut self.tabs {
            tab.title = format!("{} · {}", tab.session.name, status_label(tab.status));
        }
        let msg = match pref {
            LangPref::Auto => i18n::pick("界面语言已设为跟随系统", "Language set to follow system"),
            LangPref::Zh => "界面语言已切换为中文",
            LangPref::En => "Language switched to English",
        };
        self.set_status(msg);
        self.layout();
        invalidate(self.term);
        invalidate(self.tabbar);
        invalidate(self.cmd_tree);
        dialogs::relang_open_dialogs(self.hwnd);
    }

    fn toolbar_captions(&self) -> Vec<String> {
        [
            ID_SIDEBAR, ID_MENU, ID_QUICK, ID_RECONNECT, ID_DISCONNECT,
            ID_LOG, ID_TS, ID_SCRIPT, ID_DATA, ID_TFTP, ID_CREDS,
            ID_MACVAULT_BTN, ID_NOTES, ID_TOOLS, ID_AI,
        ]
        .into_iter()
        .map(|id| chrome::button_label(self, id))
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
            if omnicrt_native::i18n::is_zh() {
                format!("运行中：{}", server.address())
            } else {
                format!("Running on {}", server.address())
            }
        } else {
            omnicrt_native::i18n::pick("已停止", "Stopped").into()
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
        let server = match TftpServer::start(settings) {
            Ok(s) => s,
            Err(e) => {
                omnicrt_native::applog::tools_warn("tftp start failed");
                return Err(e);
            }
        };
        omnicrt_native::applog::tools("tftp start");
        self.tftp = Some(server);
        self.layout();
        self.refresh_status();
        Ok(())
    }

    pub(super) fn stop_tftp(&mut self) {
        let stopped = self.tftp.is_some();
        if stopped {
            omnicrt_native::applog::tools("tftp stop");
        }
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
                if self.tftp_running() {
                    omnicrt_native::i18n::pick("停止", "Stop")
                } else {
                    omnicrt_native::i18n::pick("启动", "Start")
                },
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
        if !self.sb_interval.is_null() {
            self.save_sendbar_config();
        }
        self.config.sidebar_collapsed = self.sidebar_collapsed;
        self.config.quick_button_group = self.quick_group.clone();
        self.config.extra.insert(
            "sidebarWidth".into(),
            serde_json::Value::from(self.sidebar_width),
        );
        for old_key in [
            "paneWidth",
            "panePinned",
            "cmdMgrVisible",
            "cmdDock",
            "sessPinned",
            "cmdPinned",
        ] {
            self.config.extra.remove(old_key);
        }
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
            self.theme_combo,
            self.group_combo,
            self.status,
            self.cmd_edit,
            self.sb_interval_label,
            self.sb_interval,
            self.sb_unit,
            self.sb_loop_count,
            self.sb_times,
            self.sb_ending_label,
            self.sb_ending,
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
            // Subtle vertical group separators in the command icon toolbar row
            if !self.sidebar_collapsed && self.cmd_toolbar.len() >= 6 {
                let d = |v: i32| dp(self.dpi, v);
                let line_c = chrome::mix(chrome::mix(theme.fg, theme.panel), theme.panel);
                let lbr = CreateSolidBrush(line_c.to_colorref());
                for idx in [0usize, 1, 4] {
                    let mut brc: RECT = zeroed();
                    if GetWindowRect(self.cmd_toolbar[idx], &mut brc) != 0 {
                        let mut pt_tr = POINT { x: brc.right, y: brc.top };
                        let mut pt_br = POINT { x: brc.right, y: brc.bottom };
                        ScreenToClient(self.hwnd, &mut pt_tr);
                        ScreenToClient(self.hwnd, &mut pt_br);
                        let sx = pt_tr.x + d(4);
                        let s_rc = RECT {
                            left: sx,
                            top: pt_tr.y + d(4),
                            right: sx + 1,
                            bottom: (pt_br.y - d(4)).max(pt_tr.y + d(5)),
                        };
                        FillRect(hdc, &s_rc, lbr);
                    }
                }
                DeleteObject(lbr as HGDIOBJ);
            }
        }
    }

    fn color_control(&self, hdc: HDC, ctrl: HWND, msg: u32) -> LRESULT {
        let theme = theme_by_id(self.active_theme());
        unsafe {
            let disabled = !ctrl.is_null() && IsWindowEnabled(ctrl) == 0;
            let fg = if disabled {
                chrome::mix(theme.fg, theme.panel)
            } else {
                theme.fg
            };
            SetTextColor(hdc, fg.to_colorref());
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
            append_menu(menu, ID_TOOLS_MANAGE, omnicrt_native::i18n::pick("管理外部工具...", "Manage External Tools..."), &mut self.menu_labels);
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
            append_menu(menu, ID_TERM_COPY, omnicrt_native::i18n::pick("复制", "Copy"), &mut self.menu_labels);
            append_menu(menu, ID_TERM_AI_PARSE, omnicrt_native::i18n::pick("AI 解析选中内容    Ctrl+Shift+A", "AI Parse Selection    Ctrl+Shift+A"), &mut self.menu_labels);
            append_menu(menu, ID_TERM_AI_FILL, omnicrt_native::i18n::pick("填入 AI 输入框（补充问题后再发）", "Send to AI Input"), &mut self.menu_labels);
            AppendMenuW(menu, MF_SEPARATOR | MF_OWNERDRAW, 0, MENU_SEPARATOR as *const u16);
            append_menu(menu, ID_TERM_PASTE, omnicrt_native::i18n::pick("粘贴", "Paste"), &mut self.menu_labels);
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
            let app_log_on = self.app_log_enabled();
            let lang_pref = omnicrt_native::i18n::LangPref::from_config(Some(&self.config.language));
            let menu = build_menu(&mut self.menu_labels, vault_on, app_log_on, lang_pref);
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

    fn reconcile_theme(&mut self) {
        if self.applied_theme.is_some() && !self.theme_closed {
            self.apply_theme();
        }
    }

    fn apply_theme(&mut self) {
        if self.hwnd.is_null() || self.theme_closed {
            return;
        }
        let theme = theme_by_id(self.active_theme());
        let previous = self.applied_theme;
        if previous == Some(theme.id) {
            return;
        }
        self.applied_theme = Some(theme.id);
        self.sync_theme_combo();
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
            let was_dark = previous.map(|p| p != "light");
            if was_dark.unwrap_or(false) != (dark != 0) {
                dialogs::apply_control_theme(
                    &[self.theme_combo, self.group_combo, self.sb_unit, self.sb_ending],
                    &[self.cmd_edit, self.search, self.sb_interval, self.sb_loop_count],
                    dark != 0,
                );
            }
            // DWM can cache the caption until the non-client area is refreshed.
            if IsWindowVisible(self.hwnd) != 0 {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
                        | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
                let active = GetActiveWindow() == self.hwnd;
                DefWindowProcW(self.hwnd, WM_NCACTIVATE, usize::from(!active), 0);
                DefWindowProcW(self.hwnd, WM_NCACTIVATE, usize::from(active), 0);
            }
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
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
                let text = utf16(omnicrt_native::i18n::pick("无会话", "No session"));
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
        schedule_session_focus(self.hwnd);
    }

    pub(super) fn drag_splitter(&mut self, x: i32) {
        let logical = (x.max(0) * 96 / self.dpi.max(1) as i32).clamp(160, 520);
        if logical != self.sidebar_width {
            self.sidebar_width = logical;
            self.layout();
        }
    }

    pub(super) fn save_sidebar_width(&mut self) {
        self.save_config();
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
        let max_phys = (q_y - tool_h - tab_h - cmd_split_h - d(80)).max(d(CMD_BAR_MIN_H));
        let desired_phys = (q_y - y - cmd_split_h / 2).clamp(d(CMD_BAR_MIN_H), max_phys);
        let logical = (desired_phys * 96 / self.dpi.max(1) as i32).clamp(CMD_BAR_MIN_H, 1200);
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
        let center_left = if self.sidebar_collapsed {
            0
        } else {
            dp(self.dpi, self.sidebar_width).clamp(d(160), (w - d(200)).max(d(160))) + d(4)
        };
        let center_right = w;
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
                line.push_str(&localize_status_message(&tab.status_msg));
            }
            line
        } else {
            let mut line = omnicrt_native::i18n::pick("就绪  ·  双击会话或点击「快速连接」", "Ready  ·  double-click a session or Quick Connect").to_string();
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

        }
    }
}

fn status_label(status: ConnStatus) -> &'static str {
    let p = omnicrt_native::i18n::pick;
    match status {
        ConnStatus::Disconnected => p("已断开", "disconnected"),
        ConnStatus::Connecting => p("连接中", "connecting"),
        ConnStatus::Connected => p("已连接", "connected"),
        ConnStatus::Error => p("错误", "error"),
    }
}

/// Translate backend status text for display. The backend and app.log stay English.
fn localize_status_message(message: &str) -> String {
    let p = omnicrt_native::i18n::pick;
    if omnicrt_native::i18n::is_zh() {
        if let Some(rest) = message.strip_prefix("Connecting ") {
            return format!("正在连接 {rest}");
        }
        if let Some(rest) = message.strip_prefix("Telnet read: ") {
            return format!("Telnet 读取失败：{rest}");
        }
        if let Some(rest) = message.strip_prefix("SSH connect failed: ") {
            return format!("SSH 连接失败：{rest}");
        }
        if let Some(rest) = message.strip_prefix("SSH password auth failed: ") {
            return format!("SSH 密码认证失败：{rest}");
        }
        if let Some(rest) = message.strip_prefix("cannot open ") {
            return format!("无法打开 {rest}");
        }
    }
    match message {
        "Connected" => p("已连接", "Connected").into(),
        "Disconnected" => p("已断开", "Disconnected").into(),
        "SSH session closed" => p("SSH 会话已关闭", "SSH session closed").into(),
        "Telnet closed" => p("Telnet 已关闭", "Telnet closed").into(),
        "Serial port closed" => p("串口已关闭", "Serial port closed").into(),
        "Script finished" => p("脚本执行完成", "Script finished").into(),
        "Reconnecting…" => p("正在重连…", "Reconnecting…").into(),
        other => other.to_string(),
    }
}

pub(super) fn launch_external_tool(
    owner: HWND,
    tool: &omnicrt_native::data::ExternalTool,
) -> Result<(), String> {
    let raw = tool.path.trim();
    if raw.is_empty() {
        return Err(omnicrt_native::i18n::pick("外部工具路径为空", "External tool path is empty").into());
    }
    let path = std::path::Path::new(raw);
    if !path.exists() {
        return Err(if omnicrt_native::i18n::is_zh() { format!("找不到外部工具：{raw}") } else { format!("External tool not found: {raw}") });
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
        omnicrt_native::applog::tools_warn("external tool launch failed");
        Err(if omnicrt_native::i18n::is_zh() { format!("启动失败（错误码 {}）：{}", res as isize, tool.name) } else { format!("Failed to launch (code {}): {}", res as isize, tool.name) })
    } else {
        omnicrt_native::applog::tools("external tool launch ok");
        Ok(())
    }
}

fn dp(dpi: u32, v: i32) -> i32 {
    (v * dpi as i32 + 48) / 96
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
    app_log_on: bool,
    lang_pref: omnicrt_native::i18n::LangPref,
) -> HMENU {
    use omnicrt_native::i18n::{tr, LangPref, Text};
    let bar = CreatePopupMenu();
    let file = CreatePopupMenu();
    append_menu(file, ID_QUICK, tr(Text::MenuQuickConnect), labels);
    append_menu(file, ID_RECONNECT, tr(Text::MenuReconnect), labels);
    append_menu(file, ID_DISCONNECT, tr(Text::MenuDisconnect), labels);
    append_separator(file);
    append_menu(file, ID_EXIT, tr(Text::MenuExit), labels);
    let session = CreatePopupMenu();
    append_menu(session, ID_ADD_SESSION, tr(Text::MenuNewSession), labels);
    append_menu(session, ID_ADD_FOLDER, tr(Text::MenuNewFolder), labels);
    append_menu(session, ID_EDIT, tr(Text::MenuEdit), labels);
    append_menu(session, ID_DELETE, tr(Text::MenuDelete), labels);
    append_separator(session);
    append_menu(session, ID_LOG, tr(Text::MenuLog), labels);
    let view = CreatePopupMenu();
    append_menu(view, ID_SIDEBAR, tr(Text::MenuToggleSidebar), labels);
    append_separator(view);
    append_menu(view, ID_TS, tr(Text::MenuToggleTimestamps), labels);
    append_menu(view, ID_CMD_TOGGLE, tr(Text::MenuToggleCmdBar), labels);
    append_menu(view, ID_LOG, tr(Text::MenuLog), labels);
    append_separator(view);
    let lang = CreatePopupMenu();
    append_menu(
        lang,
        ID_LANG_AUTO,
        tr(if lang_pref == LangPref::Auto { Text::MenuLangAutoOn } else { Text::MenuLangAutoOff }),
        labels,
    );
    append_menu(
        lang,
        ID_LANG_ZH,
        tr(if lang_pref == LangPref::Zh { Text::MenuLangZhOn } else { Text::MenuLangZhOff }),
        labels,
    );
    append_menu(
        lang,
        ID_LANG_EN,
        tr(if lang_pref == LangPref::En { Text::MenuLangEnOn } else { Text::MenuLangEnOff }),
        labels,
    );
    append_popup(view, lang, tr(Text::MenuLanguage), labels);
    let tools = CreatePopupMenu();
    append_menu(tools, ID_SCRIPT, tr(Text::MenuScriptRunner), labels);
    append_menu(tools, ID_DATA, tr(Text::MenuDataSource), labels);
    append_menu(tools, ID_TFTP, tr(Text::MenuTftpServer), labels);
    append_menu(tools, ID_CREDS, tr(Text::MenuTelnetCreds), labels);
    append_menu(tools, ID_MACVAULT, tr(Text::MenuOnuVault), labels);
    append_menu(
        tools,
        ID_MACVAULT_TOGGLE,
        tr(if onu_vault_on { Text::MenuOnuVaultToggleOn } else { Text::MenuOnuVaultToggleOff }),
        labels,
    );
    append_menu(tools, ID_NOTES, tr(Text::MenuNotes), labels);
    append_menu(tools, ID_TOOLS_MANAGE, tr(Text::MenuExtTools), labels);
    append_menu(tools, ID_AI, tr(Text::MenuAi), labels);
    append_separator(tools);
    append_menu(tools, ID_APPLOG_OPEN, tr(Text::MenuAppLogOpen), labels);
    append_menu(
        tools,
        ID_APPLOG_EXPORT,
        omnicrt_native::i18n::pick("导出诊断日志…", "Export diagnostic logs…"),
        labels,
    );
    append_menu(
        tools,
        ID_APPLOG_TOGGLE,
        tr(if app_log_on { Text::MenuAppLogToggleOn } else { Text::MenuAppLogToggleOff }),
        labels,
    );
    append_menu(tools, ID_BTN_ADD, tr(Text::MenuNewQuickBtn), labels);
    append_popup(bar, file, tr(Text::MenuFile), labels);
    append_popup(bar, session, tr(Text::MenuSession), labels);
    append_popup(bar, view, tr(Text::MenuView), labels);
    append_popup(bar, tools, tr(Text::MenuTools), labels);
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
        return Err(omnicrt_native::i18n::pick("日志文件名无效", "Log file name is not valid").into());
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(omnicrt_native::i18n::pick("日志文件名无效", "Log file name is not valid").into());
    }
    let file = std::path::Path::new(&name)
        .file_name()
        .ok_or_else(|| omnicrt_native::i18n::pick("日志文件名无效", "Log file name is not valid").to_string())?;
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
    ExportLogs,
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
        Deferred::ExportLogs => logexport::open(hwnd),
        Deferred::AddSession => dialogs::session(hwnd, None, false),
        Deferred::AddFolder => dialogs::folder(hwnd, None),
        Deferred::Edit => {
            let selected = (*ptr).selected_tree.clone();
            match selected {
                Some(TreeRef::Session(id)) => dialogs::session(hwnd, Some(&id), false),
                Some(TreeRef::Folder(id)) if is_virtual_folder(&id) => {
                    (*ptr).set_status(omnicrt_native::i18n::pick("该分组目录来自会话的分组名", "This group folder comes from session group names"));
                }
                Some(TreeRef::Folder(id)) => dialogs::folder(hwnd, Some(&id)),
                None => (*ptr).set_status(omnicrt_native::i18n::pick("请先选择一个会话或文件夹", "Select a session or folder")),
            }
        }
        Deferred::Delete => {
            if (*ptr).selected_tree.is_none() {
                (*ptr).set_status(omnicrt_native::i18n::pick("请先选择一个会话或文件夹", "Select a session or folder"));
            } else if confirm(hwnd, omnicrt_native::i18n::pick("确定删除所选条目吗？", "Delete the selected item?")) {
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
                (*ptr).set_status(omnicrt_native::i18n::pick("请先选择要删除的快捷按钮", "Choose a quick button to delete"));
            } else if confirm(hwnd, omnicrt_native::i18n::pick("确定删除这个快捷按钮吗？", "Delete this quick button?")) {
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
                    if omnicrt_native::i18n::is_zh() { format!("确定删除文件夹「{}」及其中的所有命令吗？", name) } else { format!("Delete folder \"{}\" and all commands inside it?", name) }
                }
                Some(CommandNode::Command { name, .. }) => {
                    if omnicrt_native::i18n::is_zh() { format!("确定删除命令「{}」吗？", name) } else { format!("Delete command \"{}\"?", name) }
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
            self.set_status(omnicrt_native::i18n::pick("已关闭 ONU 密码自动保存与填充（已保存记录保留）", "ONU password auto-save and autofill disabled (saved records kept)"));
        } else {
            self.set_status(omnicrt_native::i18n::pick("已开启 ONU 密码自动保存与填充（下次连接生效）", "ONU password auto-save and autofill enabled (applies to next connection)"));
        }
    }

    /// Status text of the active tab for the password manager, and the
    /// (MAC, port) to preselect when that tab knows its device MAC.
    pub(super) fn mac_vault_tab_status(&self) -> (String, Option<(String, u16)>) {
        let enabled = self.onu_vault_enabled();
        let Some(tab) = self.active() else {
            let st = macvault_ui::TabVault::new("utf-8").describe(enabled, false, "");
            return (st.text, None);
        };
        let st = tab.vault.describe(
            enabled,
            tab.status == ConnStatus::Connected,
            &tab.session.protocol,
        );
        let text = if omnicrt_native::i18n::is_zh() { format!("标签「{}」\r\n{}", tab.session.name, st.text) } else { format!("Tab \"{}\"\r\n{}", tab.session.name, st.text) };
        (text, st.device)
    }

    /// After an import, refresh every connected tab's stored credentials.
    pub(super) fn sync_all_vault_sessions(&mut self) {
        let loaded = matches!(self.vault_state, macvault_ui::VaultState::Loaded(_));
        if !loaded {
            return;
        }
        for tab in &mut self.tabs {
            let Some(mac) = tab.vault.mac.clone() else {
                continue;
            };
            let rec = match &self.vault_state {
                macvault_ui::VaultState::Loaded(v) => v.get(&mac, tab.vault.port).cloned(),
                _ => None,
            };
            tab.vault.session.sync_record(rec);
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
                omnicrt_native::applog::onu_error(&format!("ONU password vault load failed: {msg}"));
                self.vault_state = macvault_ui::VaultState::Broken(msg.clone());
                self.set_status(&if omnicrt_native::i18n::is_zh() {
                    format!("ONU 密码库加载失败（原文件已保留，未覆盖）：{msg}")
                } else {
                    format!("Failed to load ONU password vault (original file kept): {msg}")
                });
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
            macvault_ui::VaultState::Unloaded => return Err(omnicrt_native::i18n::pick("密码库未加载", "Password vault not loaded").into()),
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
        let port = peer.port();
        let endpoints = match (macvault_ui::to_ipv4(local.ip()), macvault_ui::to_ipv4(peer.ip())) {
            (Some(l), Some(p)) => Some(macvault_ui::MacLookup { mac: None, failure: None, local: l, peer: p }),
            _ => None,
        };
        let skip = if !self.onu_vault_enabled() {
            Some(omnicrt_native::i18n::pick("自动保存并填充已关闭，本次连接不记录", "Auto-save and fill is off; not recording this connection").to_string())
        } else if port != 23 && port != 26 {
            Some(if omnicrt_native::i18n::is_zh() { format!("端口 {port} 不是 23/26，本次连接不记录") } else { format!("Port {port} is not 23/26; not recording") })
        } else if endpoints.is_none() {
            Some(omnicrt_native::i18n::pick("连接地址不是 IPv4，无法按 MAC 记录", "Connection is not IPv4; cannot record by MAC").to_string())
        } else {
            self.ensure_vault_loaded();
            match &self.vault_state {
                macvault_ui::VaultState::Loaded(_) => None,
                macvault_ui::VaultState::Broken(e) => Some(if omnicrt_native::i18n::is_zh() { format!("密码库无法读取，本次连接不记录：{e}") } else { format!("Vault unreadable; not recording: {e}") }),
                macvault_ui::VaultState::Unloaded => Some(omnicrt_native::i18n::pick("密码库未加载，本次连接不记录", "Vault not loaded; not recording").to_string()),
            }
        };
        if let Some(reason) = skip {
            omnicrt_native::applog::onu(&format!("ONU password tracking skipped: {reason}"));
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                let enc = tab.session.encoding.clone();
                tab.vault.mark_skipped(&enc, reason, endpoints);
                tab.vault.port = port;
            }
            return;
        }
        let (Some(local_v4), Some(peer_v4)) = (
            macvault_ui::to_ipv4(local.ip()),
            macvault_ui::to_ipv4(peer.ip()),
        ) else {
            return;
        };
        let vault_path = self.vault_path();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let enc = tab.session.encoding.clone();
        tab.vault.reset(&enc);
        tab.vault.startup = Some(omnicrt_native::macvault::StartupBuffer::new());
        tab.vault.port = port;
        tab.vault.vault_path = vault_path;
        tab.vault.lookup_pending = true;
        let gen = tab.vault.generation;
        let tx = self.arp_tx.clone();
        let hwnd_raw = self.hwnd as isize;
        std::thread::Builder::new()
            .name("onu-arp".into())
            .spawn(move || {
                let lookup = macvault_ui::resolve_on_link(local_v4, peer_v4);
                let _ = tx.send(macvault_ui::ArpResult {
                    tab_id,
                    generation: gen,
                    lookup,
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
            if !self.tabs.iter().any(|t| {
                t.id == res.tab_id
                    && t.status == ConnStatus::Connected
                    && t.vault.generation == res.generation
            }) {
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
            omnicrt_native::applog::onu(&format!(
                "ONU MAC lookup: {}",
                res.lookup.describe()
            ));
            let Some(mac) = res.lookup.mac.clone() else {
                let hint = if omnicrt_native::i18n::is_zh() { format!("ONU 密码：{}", res.lookup.describe_ui()) } else { format!("ONU Passwords: {}", res.lookup.describe_ui()) };
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == res.tab_id) {
                    tab.vault.lookup = Some(res.lookup);
                    tab.vault.lookup_pending = false;
                }
                if self.active().map(|t| t.id) == Some(res.tab_id) {
                    self.set_status(&hint);
                }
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
                tab.vault.lookup = Some(res.lookup);
                tab.vault.lookup_pending = false;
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
            if let Some(tab) = self.tabs.iter().find(|t| t.id == res.tab_id) {
                let flags = tab.vault.session.diag_record();
                let desc = match flags {
                    Some((login, enable)) => format!(
                        "record exists, auto login {}, auto enable {}",
                        if login { "on" } else { "off" },
                        if enable { "on" } else { "off" }
                    ),
                    None => "no saved record".to_string(),
                };
                omnicrt_native::applog::onu(&format!(
                    "ONU {} port {}: {}, state {}",
                    mac,
                    port,
                    desc,
                    tab.vault.session.diag_state()
                ));
            }
            self.applog_vault_events(res.tab_id);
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
                            self.set_status(&if omnicrt_native::i18n::is_zh() {
                                format!("已自动填充 ONU 密码（{} 端口 {}）", mac, port)
                            } else {
                                format!("Auto-filled ONU password ({} port {})", mac, port)
                            });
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
                                omnicrt_native::applog::onu(&format!(
                                    "ONU {} port {}: credentials saved",
                                    record.mac, record.port
                                ));
                                let saved = next.get(&record.mac, record.port).cloned();
                                self.vault_state = macvault_ui::VaultState::Loaded(next);
                                if let Some(rec) = saved {
                                    let mac = rec.mac.clone();
                                    let port = rec.port;
                                    self.sync_vault_sessions(&mac, port, Some(rec));
                                }
                                self.set_status(&if omnicrt_native::i18n::is_zh() {
                                    format!("已保存 ONU 密码（{} 端口 {}）", record.mac, record.port)
                                } else {
                                    format!("Saved ONU password ({} port {})", record.mac, record.port)
                                });
                            }
                            Err(e) => {
                                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    let enc = tab.session.encoding.clone();
                                    tab.vault.reset(&enc);
                                }
                                self.set_status(&if omnicrt_native::i18n::is_zh() { format!("保存 ONU 密码失败：{e}") } else { format!("Failed to save ONU password: {e}") });
                            }
                        },
                        Some(Err(Error::Conflict)) => {
                            omnicrt_native::applog::onu(&format!(
                                "ONU {} port {}: saved credentials differ; asking whether to update",
                                record.mac, record.port
                            ));
                            if let Some(old) = next.get(&record.mac, record.port).cloned() {
                                self.queue_vault_update(old, record);
                            }
                        }
                        Some(Err(e)) => {
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                let enc = tab.session.encoding.clone();
                                tab.vault.reset(&enc);
                            }
                            self.set_status(&if omnicrt_native::i18n::is_zh() { format!("保存 ONU 密码失败：{e}") } else { format!("Failed to save ONU password: {e}") });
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

    pub(super) fn send_job_running(&self) -> bool {
        self.send_job.is_some()
    }

    fn is_sendbar_edit(&self, hwnd: HWND) -> bool {
        !hwnd.is_null()
            && (hwnd == self.sb_interval || hwnd == self.sb_loop_count || hwnd == self.sb_unit || hwnd == self.sb_ending)
    }

    fn is_sendbar_check(&self, id: i32) -> bool {
        matches!(id, ID_SB_LOOP | ID_SB_SELECTED)
    }

    fn sendbar_checked(&self, id: i32) -> bool {
        match id {
            ID_SB_LOOP => self.sb_loop_on,
            ID_SB_SELECTED => self.sb_selected_on,
            _ => false,
        }
    }

    fn sendbar_controls(&self) -> [HWND; 10] {
        [
            self.sb_interval_label,
            self.sb_interval,
            self.sb_unit,
            self.sb_loop,
            self.sb_loop_count,
            self.sb_times,
            self.sb_ending_label,
            self.sb_ending,
            self.sb_selected,
            self.sb_step,
        ]
    }

    unsafe fn create_sendbar_controls(&mut self, inst: HINSTANCE) {
        use omnicrt_native::i18n::pick;
        let mk = |class: PCWSTR, label: &str, style: u32, id: i32| {
            child(self.hwnd, inst, class, label, style, id)
        };
        let stat = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | 0x0200;
        let edit = WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_CLIPSIBLINGS
            | WS_BORDER
            | ES_AUTOHSCROLL as u32;
        let btn = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | BS_OWNERDRAW as u32;
        self.sb_interval_label = mk(w!("STATIC"), pick("间隔", "Interval"), stat, 0);
        self.sb_interval = mk(w!("EDIT"), "0", edit, ID_SB_INTERVAL);
        self.sb_unit = mk(
            w!("COMBOBOX"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            ID_SB_UNIT,
        );
        self.sb_loop = mk(w!("BUTTON"), pick("循环", "Loop"), btn, ID_SB_LOOP);
        chrome::subclass_button(self.sb_loop);
        self.sb_loop_count = mk(w!("EDIT"), "", edit, ID_SB_LOOP_COUNT);
        self.sb_times = mk(w!("STATIC"), pick("次", "times"), stat, 0);
        self.sb_ending_label = mk(w!("STATIC"), pick("行尾", "Ending"), stat, 0);
        self.sb_ending = mk(
            w!("COMBOBOX"),
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            ID_SB_ENDING,
        );
        chrome::subclass_combo(self.sb_ending);
        self.sb_selected = mk(w!("BUTTON"), pick("发送所选", "Send selected"), btn, ID_SB_SELECTED);
        chrome::subclass_button(self.sb_selected);
        self.sb_step = mk(w!("BUTTON"), pick("逐行发送", "Send line by line"), btn, ID_SB_STEP);
        chrome::subclass_button(self.sb_step);
        chrome::subclass_combo(self.sb_unit);
        self.fill_sendbar_units();
        set_cue(self.sb_loop_count, pick("不限", "∞"));
        self.load_sendbar_config();
    }

    fn fill_sendbar_units(&self) {
        use omnicrt_native::i18n::pick;
        unsafe {
            SendMessageW(self.sb_unit, CB_RESETCONTENT, 0, 0);
        }
        combo_add(self.sb_unit, pick("毫秒", "ms"));
        combo_add(self.sb_unit, pick("秒", "s"));
        unsafe {
            SendMessageW(self.sb_unit, CB_SETCURSEL, if self.sb_unit_s { 1 } else { 0 }, 0);
        }
    }

    fn fill_sendbar_endings(&self) {
        use omnicrt_native::i18n::pick;
        unsafe {
            SendMessageW(self.sb_ending, CB_RESETCONTENT, 0, 0);
        }
        combo_add(self.sb_ending, "CR");
        combo_add(self.sb_ending, "LF");
        combo_add(self.sb_ending, "CRLF");
        combo_add(self.sb_ending, pick("不加", "None"));
        unsafe {
            SendMessageW(self.sb_ending, CB_SETCURSEL, self.sb_ending_kind.index(), 0);
        }
    }

    fn load_sendbar_config(&mut self) {
        use omnicrt_native::sendbar::{migrate_ending, migrate_unit, Ending, Unit};
        let Some(obj) = self.config.extra.get("sendBar").and_then(|v| v.as_object()).cloned() else {
            set_text(self.sb_interval, "0");
            self.sb_unit_s = true;
            self.sb_ending_kind = Ending::Cr;
            self.fill_sendbar_units();
            self.fill_sendbar_endings();
            self.sync_loop_count_enabled();
            return;
        };
        let text_of = |v: &serde_json::Value| match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let interval_text = obj.get("interval").map(text_of).unwrap_or_else(|| "0".into());
        set_text(
            self.sb_interval,
            if interval_text.is_empty() { "0" } else { &interval_text },
        );
        let unit_text = obj
            .get("unit")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let migrated = !obj.contains_key("ending");
        if migrated {
            self.sb_unit_s = migrate_unit(&unit_text, &interval_text) == Unit::S;
            let cr = obj.get("cr").and_then(|v| v.as_bool());
            let lf = obj.get("lf").and_then(|v| v.as_bool());
            self.sb_ending_kind = migrate_ending(cr, lf);
        } else {
            self.sb_unit_s = if unit_text.is_empty() {
                true
            } else {
                Unit::from_config(&unit_text) == Unit::S
            };
            self.sb_ending_kind = obj
                .get("ending")
                .and_then(|v| v.as_str())
                .map(Ending::from_config)
                .unwrap_or(Ending::Cr);
        }
        if let Some(v) = obj.get("loopCount") {
            set_text(self.sb_loop_count, &text_of(v));
        }
        self.sb_loop_on = false;
        self.sb_selected_on = false;
        self.fill_sendbar_units();
        self.fill_sendbar_endings();
        self.sync_loop_count_enabled();
        if migrated {
            self.save_sendbar_config();
        }
    }

    fn save_sendbar_config(&mut self) {
        let mut obj = match self.config.extra.get("sendBar").and_then(|v| v.as_object()) {
            Some(old) => old.clone(),
            None => serde_json::Map::new(),
        };
        obj.insert(
            "interval".into(),
            serde_json::Value::String(get_text(self.sb_interval)),
        );
        obj.insert(
            "unit".into(),
            serde_json::Value::String(if self.sb_unit_s { "s" } else { "ms" }.into()),
        );
        obj.insert(
            "ending".into(),
            serde_json::Value::String(self.sb_ending_kind.as_config().into()),
        );
        obj.insert(
            "loopCount".into(),
            serde_json::Value::String(get_text(self.sb_loop_count)),
        );
        obj.remove("cr");
        obj.remove("lf");
        let value = serde_json::Value::Object(obj);
        if self.config.extra.get("sendBar") == Some(&value) {
            return;
        }
        self.config.extra.insert("sendBar".into(), value);
        let _ = self.config.save(&self.config_path);
    }

    fn sync_loop_count_enabled(&self) {
        let on = self.sb_loop_on && self.send_job.is_none();
        unsafe {
            EnableWindow(self.sb_loop_count, if on { 1 } else { 0 });
            EnableWindow(self.sb_times, if on { 1 } else { 0 });
        }
        invalidate(self.sb_loop_count);
        invalidate(self.sb_times);
    }

    fn toggle_sendbar_check(&mut self, id: i32) {
        if self.send_job.is_some() {
            return;
        }
        match id {
            ID_SB_LOOP => self.sb_loop_on = !self.sb_loop_on,
            ID_SB_SELECTED => self.sb_selected_on = !self.sb_selected_on,
            _ => {}
        }
        let hwnd = match id {
            ID_SB_LOOP => self.sb_loop,
            ID_SB_SELECTED => self.sb_selected,
            _ => null_mut(),
        };
        invalidate(hwnd);
        self.sync_loop_count_enabled();
    }

    fn relang_sendbar(&mut self) {
        use omnicrt_native::i18n::pick;
        set_text(self.sb_interval_label, pick("间隔", "Interval"));
        set_text(self.sb_loop, pick("循环", "Loop"));
        set_cue(self.sb_loop_count, pick("不限", "∞"));
        set_text(self.sb_times, pick("次", "times"));
        set_text(self.sb_ending_label, pick("行尾", "Ending"));
        set_text(self.sb_selected, pick("发送所选", "Send selected"));
        self.fill_sendbar_units();
        self.fill_sendbar_endings();
        self.refresh_send_button();
        for h in self.sendbar_controls() {
            invalidate(h);
        }
    }

    fn refresh_send_button(&mut self) {
        use omnicrt_native::i18n::{pick, tr, Text};
        let running = self.send_job.is_some();
        let stop = pick("停止", "Stop");
        let send_label = if running && !self.job_line_mode {
            stop
        } else {
            tr(Text::CmdSend)
        };
        let step_label = if running && self.job_line_mode {
            stop
        } else {
            pick("逐行发送", "Send line by line")
        };
        set_text(self.cmd_send, send_label);
        set_text(self.sb_step, step_label);
        unsafe {
            EnableWindow(self.cmd_send, if running && self.job_line_mode { 0 } else { 1 });
            EnableWindow(self.sb_step, if running && !self.job_line_mode { 0 } else { 1 });
            let lock = if running { 0 } else { 1 };
            for h in [
                self.cmd_clear,
                self.sb_interval,
                self.sb_unit,
                self.sb_loop,
                self.sb_ending,
                self.sb_selected,
            ] {
                EnableWindow(h, lock);
            }
        }
        self.sync_loop_count_enabled();
        for h in self.sendbar_controls() {
            invalidate(h);
        }
        invalidate(self.cmd_send);
        invalidate(self.cmd_clear);
    }

    fn sendbar_action_width(&self) -> i32 {
        let d = |v: i32| dp(self.dpi, v);
        let send = omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CmdSend);
        let stop = omnicrt_native::i18n::pick("停止", "Stop");
        let clear = omnicrt_native::i18n::tr(omnicrt_native::i18n::Text::CmdClear);
        let w = self
            .measure_ui(send)
            .max(self.measure_ui(stop))
            .max(self.measure_ui(clear));
        (w + d(18)).max(d(68))
    }

    fn sendbar_item_widths(&self) -> [i32; 10] {
        let d = |v: i32| dp(self.dpi, v);
        let label = self.measure_ui(&get_text(self.sb_interval_label)) + d(6);
        let interval = d(52);
        let unit = self
            .measure_ui(omnicrt_native::i18n::pick("毫秒", "ms"))
            .max(self.measure_ui(omnicrt_native::i18n::pick("秒", "s")))
            + d(28);
        let check = |h: HWND| self.measure_ui(&get_text(h)) + d(26);
        let step = self
            .measure_ui(&get_text(self.sb_step))
            .max(self.measure_ui(omnicrt_native::i18n::pick("停止", "Stop")))
            .max(self.measure_ui(omnicrt_native::i18n::pick("逐行发送", "Send line by line")))
            + d(18);
        let ending = [
            "CR",
            "LF",
            "CRLF",
            omnicrt_native::i18n::pick("不加", "None"),
        ]
        .iter()
        .map(|t| self.measure_ui(t))
        .max()
        .unwrap_or(0)
            + d(32);
        [
            label,
            interval,
            unit,
            check(self.sb_loop),
            (self.measure_ui(omnicrt_native::i18n::pick("不限", "∞")) + d(16)).max(d(44)),
            self.measure_ui(&get_text(self.sb_times)) + d(12),
            self.measure_ui(&get_text(self.sb_ending_label)) + d(6),
            ending,
            check(self.sb_selected),
            step.max(d(72)),
        ]
    }

    fn sendbar_rows(&self, right_w: i32) -> i32 {
        let d = |v: i32| dp(self.dpi, v);
        let widths = self.sendbar_item_widths();
        let gap = d(4);
        let total: i32 = widths.iter().sum::<i32>() + gap * (widths.len() as i32 - 1) + d(8);
        if total <= right_w {
            1
        } else {
            2
        }
    }

    fn show_sendbar(&self, show: bool) {
        let cmd = if show { SW_SHOW } else { SW_HIDE };
        for h in self.sendbar_controls() {
            unsafe { ShowWindow(h, cmd) };
        }
    }

    fn layout_sendbar(&self, right: i32, y: i32, right_w: i32, rows: i32, row_h: i32) {
        let d = |v: i32| dp(self.dpi, v);
        self.show_sendbar(true);
        let widths = self.sendbar_item_widths();
        let gap = d(4);
        let handles = self.sendbar_controls();
        let mut x = right + d(4);
        let mut row = 0;
        let limit = right + right_w - d(4);
        // Split point for two rows: after the times label.
        let split_after = 5;
        for (i, h) in handles.iter().enumerate() {
            if rows > 1 && i == split_after + 1 {
                row = 1;
                x = right + d(4);
            }
            let mut w = widths[i];
            if x + w > limit {
                w = (limit - x).max(d(12));
            }
            let yy = y + row * (row_h + d(3));
            let hh = if i == 2 || i == 7 { d(180) } else { row_h };
            unsafe { MoveWindow(*h, x, yy, w, hh, 1) };
            x += w + gap;
        }
    }

    fn cmd_edit_utf16(&self) -> Vec<u16> {
        unsafe {
            let len = GetWindowTextLengthW(self.cmd_edit);
            if len <= 0 {
                return Vec::new();
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(self.cmd_edit, buf.as_mut_ptr(), buf.len() as i32);
            buf.truncate(n.max(0) as usize);
            buf
        }
    }

    fn cmd_selection(&self) -> (u32, u32) {
        let mut a = 0u32;
        let mut b = 0u32;
        unsafe {
            SendMessageW(
                self.cmd_edit,
                EM_GETSEL,
                &mut a as *mut u32 as usize,
                &mut b as *mut u32 as isize,
            );
        }
        (a, b)
    }

    /// Text to send, plus UTF-16 base offset of that text inside the edit.
    fn sendbar_source(&mut self, announce_empty_selection: bool) -> Option<(String, u32)> {
        let buf = self.cmd_edit_utf16();
        if self.sb_selected_on {
            let (a, b) = self.cmd_selection();
            if a == b {
                if announce_empty_selection {
                    self.set_status(omnicrt_native::i18n::pick(
                        "没有选中内容，未发送",
                        "Nothing selected; nothing sent",
                    ));
                }
                return None;
            }
            let slice = omnicrt_native::sendbar::slice_utf16(&buf, a, b);
            let base = a.min(b);
            return Some((String::from_utf16_lossy(&slice), base));
        }
        let text = String::from_utf16_lossy(&buf);
        if text.is_empty() {
            if announce_empty_selection {
                self.set_status(omnicrt_native::i18n::pick("命令框为空", "Command box is empty"));
            }
            return None;
        }
        Some((text, 0))
    }

    fn tab_connected(&self, id: u64) -> bool {
        self.tabs
            .iter()
            .any(|t| t.id == id && t.status == ConnStatus::Connected)
    }

    fn send_input_to(&mut self, id: u64, data: Vec<u8>) -> bool {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        if self.tabs[idx].status != ConnStatus::Connected {
            return false;
        }
        if data.is_empty() {
            return true;
        }
        let mut vault_actions = None;
        {
            let tab = &mut self.tabs[idx];
            tab.parser.screen_mut().set_scrollback(0);
            tab.selection = None;
            let actions = tab.vault.feed_input_bytes(&data);
            if !actions.is_empty() {
                vault_actions = Some((tab.vault.generation, actions));
            }
        }
        self.backend.send(BackendCmd::Input { id, data });
        self.applog_vault_events(id);
        if let Some((gen, actions)) = vault_actions {
            self.handle_macvault_actions(id, gen, actions);
        }
        if self.tabs.get(self.active).map(|t| t.id) == Some(id) {
            invalidate(self.term);
        }
        true
    }

    fn start_send_job(&mut self, mode: omnicrt_native::sendbar::Mode) {
        use omnicrt_native::i18n::pick;
        use omnicrt_native::sendbar::{self, Mode};
        let Some((raw, base)) = self.sendbar_source(true) else {
            omnicrt_native::applog::usage(if self.sb_selected_on {
                "command bar send refused: nothing selected"
            } else {
                "command bar send refused: empty"
            });
            return;
        };
        let Some(tab_id) = self.active().map(|t| t.id) else {
            omnicrt_native::applog::usage("command bar send refused: not connected");
            self.set_status(pick(
                "请先连接会话再发送命令",
                "Connect a session before sending commands",
            ));
            return;
        };
        if !self.tab_connected(tab_id) {
            omnicrt_native::applog::usage("command bar send refused: not connected");
            self.set_status(pick(
                "请先连接会话再发送命令",
                "Connect a session before sending commands",
            ));
            return;
        }
        let unit = if self.sb_unit_s {
            sendbar::Unit::S
        } else {
            sendbar::Unit::Ms
        };
        let Some(interval) = sendbar::parse_interval_ms(&get_text(self.sb_interval), unit) else {
            omnicrt_native::applog::usage("command bar send refused: invalid interval");
            self.set_status(pick(
                "间隔不是有效数字，未发送",
                "Interval is not a valid number; nothing sent",
            ));
            return;
        };
        let looping = self.sb_loop_on;
        let loop_count = if looping {
            let Some(n) = sendbar::parse_loop_count(&get_text(self.sb_loop_count)) else {
                omnicrt_native::applog::usage("command bar send refused: invalid loop count");
                self.set_status(pick(
                    "循环次数不是有效数字，未发送",
                    "Loop count is not a valid number; nothing sent",
                ));
                return;
            };
            n
        } else {
            1
        };
        self.save_sendbar_config();
        let lines = sendbar::split_lines(&raw);
        if lines.is_empty() {
            self.set_status(pick("命令框为空", "Command box is empty"));
            return;
        }
        let ending = self.sb_ending_kind;
        let missing = lines.iter().any(|l| sendbar::line_missing_ending(l, ending));
        let job = sendbar::SendJob::new(
            tab_id,
            lines,
            ending,
            interval,
            looping,
            loop_count,
            mode,
        );
        let mode_name = if mode == Mode::Lines { "lines" } else { "batch" };
        omnicrt_native::applog::usage(&format!(
            "command bar send mode={} loop={} count={} interval_ms={} ending={} selected={} lines={}",
            mode_name,
            looping,
            loop_count,
            interval,
            ending.as_config(),
            self.sb_selected_on,
            job.lines.len()
        ));
        self.job_line_mode = mode == Mode::Lines;
        self.job_snapshot = get_text(self.cmd_edit);
        self.job_base = base;
        self.job_selected = self.sb_selected_on;
        self.job_missing_ending = missing;
        self.send_job = Some(job);
        self.refresh_send_button();
        self.advance_send_job();
    }

    fn on_send_timer(&mut self) {
        unsafe { KillTimer(self.hwnd, TIMER_SEND) };
        self.advance_send_job();
    }

    fn send_progress_text(&self) -> String {
        let Some(job) = self.send_job.as_ref() else {
            return String::new();
        };
        let (round, line, total) = job.progress();
        let rounds = if job.looping && job.loop_count == 0 {
            format!("{round}")
        } else if job.looping {
            format!("{round}/{}", job.loop_count)
        } else {
            "1/1".into()
        };
        let zh = omnicrt_native::i18n::is_zh();
        if job.mode == omnicrt_native::sendbar::Mode::Batch {
            if zh {
                format!("发送中：第 {rounds} 轮")
            } else {
                format!("Sending: round {rounds}")
            }
        } else if zh {
            format!("发送中：第 {rounds} 轮，第 {line}/{total} 行")
        } else {
            format!("Sending: round {rounds}, line {line}/{total}")
        }
    }

    fn highlight_send_line(&self) {
        if !self.job_line_mode || self.job_selected {
            return;
        }
        if get_text(self.cmd_edit) != self.job_snapshot {
            return;
        }
        let Some(job) = self.send_job.as_ref() else {
            return;
        };
        let ranges = omnicrt_native::sendbar::line_ranges_utf16(
            &self.sendbar_highlight_source(),
        );
        let idx = job.showing_line.min(ranges.len().saturating_sub(1));
        let Some(&(a, b)) = ranges.get(idx) else {
            return;
        };
        let sel_s = self.job_base + a;
        let sel_e = self.job_base + b;
        unsafe {
            SendMessageW(self.cmd_edit, EM_SETSEL, sel_s as usize, sel_e as isize);
            SendMessageW(self.cmd_edit, 0x00B7, 0, 0);
        }
    }

    fn sendbar_highlight_source(&self) -> String {
        if self.job_base == 0 && !self.job_selected {
            return self.job_snapshot.clone();
        }
        let buf: Vec<u16> = self.job_snapshot.encode_utf16().collect();
        // job_base is a UTF-16 offset into the edit text at start.
        let start = (self.job_base as usize).min(buf.len());
        String::from_utf16_lossy(&buf[start..])
    }

    fn clear_send_highlight(&self) {
        if self.job_selected || !self.job_line_mode {
            return;
        }
        if get_text(self.cmd_edit) != self.job_snapshot {
            return;
        }
        unsafe {
            SendMessageW(self.cmd_edit, EM_SETSEL, 0, 0);
        }
    }

    fn advance_send_job(&mut self) {
        use omnicrt_native::sendbar::Step;
        let Some(tab_id) = self.send_job.as_ref().map(|j| j.tab_id) else {
            return;
        };
        if !self.tab_connected(tab_id) {
            self.stop_send_job(omnicrt_native::i18n::pick(
                "目标会话已断开，发送已停止",
                "Target session disconnected; sending stopped",
            ));
            return;
        }
        loop {
            let step = self.send_job.as_mut().map(|j| j.next());
            match step {
                Some(Step::Send(bytes)) => {
                    if !self.send_input_to(tab_id, bytes) {
                        self.stop_send_job(omnicrt_native::i18n::pick(
                            "目标会话已断开，发送已停止",
                            "Target session disconnected; sending stopped",
                        ));
                        return;
                    }
                    self.highlight_send_line();
                }
                Some(Step::Wait(ms)) => {
                    let mut msg = self.send_progress_text();
                    if self.job_missing_ending {
                        msg.push_str(omnicrt_native::i18n::pick(
                            "（未追加回车）",
                            " (no Enter appended)",
                        ));
                    }
                    self.set_status(&msg);
                    self.highlight_send_line();
                    unsafe {
                        SetTimer(self.hwnd, TIMER_SEND, ms.clamp(10, 3_600_000) as u32, None);
                    }
                    return;
                }
                Some(Step::Done) | None => {
                    let rounds = self
                        .send_job
                        .as_ref()
                        .map(|j| j.finished_rounds.max(1))
                        .unwrap_or(1);
                    let unused_gap = self.send_job.as_ref().is_some_and(|j| {
                        !j.looping && j.interval_ms > 0 && j.lines.len() > 1 && j.mode == omnicrt_native::sendbar::Mode::Batch
                    });
                    self.send_job = None;
                    unsafe { KillTimer(self.hwnd, TIMER_SEND) };
                    self.clear_send_highlight();
                    self.refresh_send_button();
                    let mut msg = if omnicrt_native::i18n::is_zh() {
                        format!("发送完成：共 {rounds} 轮")
                    } else {
                        format!("Send finished: {rounds} round(s)")
                    };
                    if self.job_missing_ending {
                        msg.push_str(omnicrt_native::i18n::pick(
                            "（未追加回车）",
                            " (no Enter appended)",
                        ));
                    }
                    if unused_gap {
                        msg.push_str(omnicrt_native::i18n::pick(
                            "，已整段发送；要按间隔逐行发请点「逐行发送」",
                            "; sent as one batch, use Send line by line to apply the interval",
                        ));
                    }
                    self.set_status(&msg);
                    return;
                }
            }
        }
    }

    fn check_send_job_target(&mut self) {
        if let Some(id) = self.send_job.as_ref().map(|j| j.tab_id) {
            if !self.tab_connected(id) {
                self.stop_send_job(omnicrt_native::i18n::pick(
                    "目标会话已断开，发送已停止",
                    "Target session disconnected; sending stopped",
                ));
            }
        }
    }

    fn stop_send_job(&mut self, reason: &str) {
        if self.send_job.is_none() {
            return;
        }
        self.send_job = None;
        unsafe { KillTimer(self.hwnd, TIMER_SEND) };
        self.clear_send_highlight();
        self.refresh_send_button();
        omnicrt_native::applog::usage("command bar send stopped");
        self.set_status(reason);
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
    let title = wide_z(omnicrt_native::i18n::pick("更新 ONU 密码", "Update ONU Password"));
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
                        omnicrt_native::applog::onu(&format!(
                            "ONU {} port {}: credentials updated after confirmation",
                            updated.mac, updated.port
                        ));
                        let mac = updated.mac.clone();
                        let port = updated.port;
                        app.vault_state = macvault_ui::VaultState::Loaded(next);
                        app.sync_vault_sessions(&mac, port, Some(updated));
                        app.set_status(&if omnicrt_native::i18n::is_zh() {
                            format!("已更新 ONU 密码（{} 端口 {}）", mac, port)
                        } else {
                            format!("Updated ONU password ({} port {})", mac, port)
                        });
                    }
                    Err(e) => {
                        app.set_status(&if omnicrt_native::i18n::is_zh() { format!("更新 ONU 密码失败：{e}") } else { format!("Failed to update ONU password: {e}") });
                    }
                },
                Err(_) => {
                    app.set_status(omnicrt_native::i18n::pick("ONU 密码记录已变更或被删除，请在「ONU 密码管理」中检查", "ONU password record changed or was deleted; check ONU Password Manager"));
                }
            }
        }
    } else if answer == IDNO {
        omnicrt_native::applog::onu(&format!(
            "ONU {} port {}: update declined; previous credentials kept",
            item.new.mac, item.new.port
        ));
        app.set_status(&if omnicrt_native::i18n::is_zh() {
            format!("已保留原有 ONU 密码（{} 端口 {}）", item.new.mac, item.new.port)
        } else {
            format!("Kept previous ONU password ({} port {})", item.new.mac, item.new.port)
        });
    }

    if !app.pending_vault_updates.is_empty() {
        PostMessageW(app.hwnd, WM_APP_MACVAULT_ASK, 0, 0);
    }
}
