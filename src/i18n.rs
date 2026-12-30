//! UI localization (Simplified Chinese / English).
//!
//! Static string tables with zero runtime allocations for fixed labels.
//! Default follows the Windows UI language (`GetUserDefaultUILanguage`):
//! any Chinese primary language ID (0x04) resolves to `Lang::Zh`, everything
//! else resolves to `Lang::En`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangPref {
    Auto,
    Zh,
    En,
}

impl LangPref {
    pub fn from_config(s: Option<&str>) -> Self {
        match s.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("zh" | "zh-cn" | "zh_cn" | "cn") => Self::Zh,
            Some("en" | "en-us" | "en_us") => Self::En,
            _ => Self::Auto,
        }
    }

    pub fn as_config_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Zh => "zh",
            Self::En => "en",
        }
    }
}

impl Lang {
    /// Map a Windows LANGID (from `GetUserDefaultUILanguage`) to a UI language.
    /// Primary language ID is the low 10 bits; `0x04` is `LANG_CHINESE`.
    pub fn from_win_langid(langid: u16) -> Self {
        const LANG_CHINESE: u16 = 0x04;
        if (langid & 0x03FF) == LANG_CHINESE {
            Self::Zh
        } else {
            Self::En
        }
    }
}

#[cfg(windows)]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn system_lang() -> Lang {
    #[cfg(windows)]
    {
        // SAFETY: Win32 kernel32 API taking no pointers and returning a u16 LANGID.
        Lang::from_win_langid(unsafe { GetUserDefaultUILanguage() })
    }
    #[cfg(not(windows))]
    {
        Lang::En
    }
}

pub fn resolve_with(pref: LangPref, sys: Lang) -> Lang {
    match pref {
        LangPref::Auto => sys,
        LangPref::Zh => Lang::Zh,
        LangPref::En => Lang::En,
    }
}

pub fn resolve(pref: LangPref) -> Lang {
    resolve_with(pref, system_lang())
}

// Default to Zh before GUI startup so headless library tests see the original strings.
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(
        match lang {
            Lang::Zh => 0,
            Lang::En => 1,
        },
        Ordering::Relaxed,
    );
}

pub fn init(pref: LangPref) -> Lang {
    let lang = resolve(pref);
    set(lang);
    lang
}

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Zh
    }
}

pub fn is_zh() -> bool {
    current() == Lang::Zh
}

pub fn is_en() -> bool {
    current() == Lang::En
}

#[inline]
pub fn pick<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if is_zh() { zh } else { en }
}

macro_rules! define_texts {
    ($( $name:ident => ($zh:literal, $en:literal) ),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(usize)]
        pub enum Text {
            $( $name, )*
        }

        impl Text {
            pub const ALL: &'static [Text] = &[
                $( Text::$name, )*
            ];
        }

        pub const fn text(key: Text, lang: Lang) -> &'static str {
            match (key, lang) {
                $(
                    (Text::$name, Lang::Zh) => $zh,
                    (Text::$name, Lang::En) => $en,
                )*
            }
        }
    };
}

define_texts! {
    // App & Main window
    AppSubtitle => ("极速原生终端", "Fast Native Terminal"),
    StatusReady => ("就绪", "Ready"),
    WelcomeLine1 => ("双击左侧会话或点击「快速连接」开始连接", "Double-click a session or click Quick Connect"),
    WelcomeLine2 => ("Ctrl+Shift+C 复制    右键粘贴    Ctrl+W 关闭标签", "Ctrl+Shift+C Copy    Right-click Paste    Ctrl+W Close tab"),
    CopiedSelection => ("已复制选中内容", "Copied selection"),

    // Toolbar
    TbMenu => ("菜单", "Menu"),
    TbQuickConnect => ("快速连接", "Quick Connect"),
    TbReconnect => ("重连", "Reconnect"),
    TbDisconnect => ("断开", "Disconnect"),
    TbLog => ("日志", "Log"),
    TbLogOn => ("日志: 开", "Log: ON"),
    TbTimestamps => ("时间戳", "Timestamps"),
    TbTimestampsOn => ("时间戳: 开", "Timestamps: ON"),
    TbScript => ("脚本", "Script"),
    TbData => ("数据", "Data"),
    TbTftp => ("TFTP", "TFTP"),
    TbTftpOn => ("TFTP: 开", "TFTP: ON"),
    TbCreds => ("提密", "Creds"),
    TbPasswords => ("密码", "Passwords"),
    TbNotes => ("笔记", "Notes"),
    TbTools => ("工具", "Tools"),
    TbAi => ("AI", "AI"),

    // Sidebar & Quick bar & Command bar
    SideAddSession => ("+会话", "+Session"),
    SideAddFolder => ("+目录", "+Folder"),
    SideEdit => ("编辑", "Edit"),
    SideDel => ("删除", "Del"),
    SearchPlaceholder => ("搜索会话或命令 (Alt+Y)", "Filter sessions or commands (Alt+Y)"),
    CmdSend => ("发送", "Send"),
    CmdClear => ("清空", "Clear"),
    GroupAll => ("全部", "All"),
    RootFolder => ("(根目录)", "(root)"),
    CmdMgrRoot => ("命令管理", "Command Manager"),
    CmdMgrNoMatch => ("无匹配命令", "No matching commands"),
    CmdMgrEmpty => ("暂无命令 · 点上方 + 或右键新建", "No commands yet · click +"),

    // Main menu
    MenuFile => ("文件", "File"),
    MenuSession => ("会话", "Session"),
    MenuView => ("视图", "View"),
    MenuTools => ("工具", "Tools"),
    MenuQuickConnect => ("快速连接", "Quick Connect"),
    MenuReconnect => ("重新连接", "Reconnect"),
    MenuDisconnect => ("断开连接", "Disconnect"),
    MenuExit => ("退出", "Exit"),
    MenuNewSession => ("新建会话", "New Session"),
    MenuNewFolder => ("新建文件夹", "New Folder"),
    MenuEdit => ("编辑", "Edit"),
    MenuDelete => ("删除", "Delete"),
    MenuLog => ("会话日志...", "Log..."),
    MenuToggleSidebar => ("显示/隐藏侧栏", "Toggle Sidebar"),
    MenuToggleTimestamps => ("显示/隐藏时间戳", "Toggle Timestamps"),
    MenuToggleCmdBar => ("显示/隐藏命令框", "Toggle Command Bar"),
    MenuLanguage => ("语言 / Language", "语言 / Language"),
    MenuLangAutoOn => ("✓ 跟随系统 / Follow system", "✓ 跟随系统 / Follow system"),
    MenuLangAutoOff => ("   跟随系统 / Follow system", "   跟随系统 / Follow system"),
    MenuLangZhOn => ("✓ 中文", "✓ 中文"),
    MenuLangZhOff => ("   中文", "   中文"),
    MenuLangEnOn => ("✓ English", "✓ English"),
    MenuLangEnOff => ("   English", "   English"),
    MenuScriptRunner => ("脚本运行器", "Script Runner"),
    MenuDataSource => ("数据源设置", "Data Source"),
    MenuTftpServer => ("TFTP 服务器", "TFTP Server"),
    MenuTelnetCreds => ("Telnet 密码提取", "Telnet Creds"),
    MenuOnuVault => ("ONU 密码管理...", "ONU Password Manager..."),
    MenuOnuVaultToggleOn => ("✓ 自动保存并填充 ONU 密码", "✓ Auto-save and fill ONU passwords"),
    MenuOnuVaultToggleOff => ("   自动保存并填充 ONU 密码", "   Auto-save and fill ONU passwords"),
    MenuNotes => ("命令笔记", "Command Notes"),
    MenuExtTools => ("管理外部工具...", "External Tools..."),
    MenuAi => ("AI 助手", "AI Assistant"),
    MenuAppLogOpen => ("打开诊断日志文件夹", "Open Diagnostic Log Folder"),
    MenuAppLogToggleOn => ("✓ 记录诊断日志 (app.log)", "✓ Diagnostic Log (app.log)"),
    MenuAppLogToggleOff => ("   记录诊断日志 (app.log)", "   Diagnostic Log (app.log)"),
    MenuNewQuickBtn => ("新建快捷按钮", "New Quick Button"),

    // Context menus
    CtxCopy => ("复制", "Copy"),
    CtxAiParse => ("AI 解析选中内容", "AI Parse Selection"),
    CtxAiFill => ("填入 AI 输入框", "Send to AI Input"),
    CtxPaste => ("粘贴", "Paste"),
    CtxConnect => ("连接", "Connect"),
    CtxSend => ("发送到当前会话", "Send to Current Tab"),
    CtxSendAll => ("发送到所有已连接会话", "Send to All Connected Tabs"),
    CtxNewCmd => ("新建命令...", "New Command..."),
    CtxNewFolder => ("新建分组...", "New Folder..."),
    CtxCut => ("剪切", "Cut"),
    CtxCopyItem => ("复制", "Copy"),
    CtxPasteItem => ("粘贴", "Paste"),
    CtxDelete => ("删除", "Delete"),
    CtxRename => ("重命名...", "Rename..."),
    CtxProperties => ("属性...", "Properties..."),
    CtxCopyContent => ("复制命令内容", "Copy Command Text"),
    CtxFillCmdBar => ("填入底部命令框", "Fill Command Bar"),
    CtxRunBtn => ("执行", "Run"),

    // Sidebar icon tooltips
    TipSend => ("发送命令", "Send Command"),
    TipConnect => ("连接会话", "Connect Session"),
    TipNewCmd => ("新建命令", "New Command"),
    TipCut => ("剪切", "Cut"),
    TipCopy => ("复制", "Copy"),
    TipPaste => ("粘贴", "Paste"),
    TipDelete => ("删除", "Delete"),
    TipProps => ("属性", "Properties"),

    // Common dialog buttons
    BtnOk => ("确定", "OK"),
    BtnCancel => ("取消", "Cancel"),
    BtnSave => ("保存", "Save"),
    BtnClose => ("关闭", "Close"),
    BtnBrowse => ("浏览...", "Browse..."),
    BtnAdd => ("新增", "Add"),
    BtnEdit => ("编辑", "Edit"),
    BtnDelete => ("删除", "Delete"),
    BtnConnect => ("连接", "Connect"),
    BtnStart => ("启动", "Start"),
    BtnStop => ("停止", "Stop"),
    BtnRefresh => ("刷新", "Refresh"),
    BtnClear => ("清空", "Clear"),
    BtnCopy => ("复制", "Copy"),
    BtnImport => ("导入...", "Import..."),
    BtnExport => ("导出...", "Export..."),
    BtnTest => ("测试连接", "Test"),
    BtnSend => ("发送", "Send"),

    // Dialog titles
    DlgQuickConnect => ("快速连接", "Quick Connect"),
    DlgNewSession => ("新建会话", "New Session"),
    DlgEditSession => ("编辑会话", "Edit Session"),
    DlgNewFolder => ("新建文件夹", "New Folder"),
    DlgEditFolder => ("编辑文件夹", "Edit Folder"),
    DlgNewCmd => ("新建命令", "New Command"),
    DlgEditCmd => ("编辑命令", "Edit Command"),
    DlgNewCmdFolder => ("新建命令分组", "New Command Folder"),
    DlgEditCmdFolder => ("编辑命令分组", "Edit Command Folder"),
    DlgRename => ("重命名", "Rename"),
    DlgOnuVault => ("ONU 密码管理", "ONU Password Manager"),
    DlgCreds => ("Telnet 密码提取器", "Telnet Credential Extractor"),
    DlgExtTools => ("管理外部工具", "External Tools"),
    DlgNotes => ("命令笔记", "Command Notes"),
    DlgNewBtn => ("新建快捷按钮", "New Quick Button"),
    DlgEditBtn => ("编辑快捷按钮", "Edit Quick Button"),
    DlgScript => ("脚本运行器", "Script Runner"),
    DlgDataSource => ("数据源设置", "Data Source"),
    DlgTftp => ("TFTP 服务器", "TFTP Server"),
    DlgSessionLog => ("会话日志", "Session Log"),
    DlgAi => ("AI 助手", "AI Assistant"),
    DlgAiSafety => ("AI 数据安全说明", "AI Data Safety Notice"),
    DlgAiPreview => ("发送前预览", "Preview Before Sending"),
    DlgAiRedactWords => ("自定义脱敏词", "Custom Redaction Words"),
}

#[inline]
pub fn tr(key: Text) -> &'static str {
    text(key, current())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_pref_parsing_and_roundtrip() {
        assert_eq!(LangPref::from_config(None), LangPref::Auto);
        assert_eq!(LangPref::from_config(Some("")), LangPref::Auto);
        assert_eq!(LangPref::from_config(Some("auto")), LangPref::Auto);
        assert_eq!(LangPref::from_config(Some("zh")), LangPref::Zh);
        assert_eq!(LangPref::from_config(Some("ZH-CN")), LangPref::Zh);
        assert_eq!(LangPref::from_config(Some("en")), LangPref::En);
        assert_eq!(LangPref::from_config(Some("en-US")), LangPref::En);
        assert_eq!(LangPref::from_config(Some("unknown")), LangPref::Auto);
        assert_eq!(LangPref::Auto.as_config_str(), "auto");
        assert_eq!(LangPref::Zh.as_config_str(), "zh");
        assert_eq!(LangPref::En.as_config_str(), "en");
    }

    #[test]
    fn windows_langid_resolution() {
        // Chinese variants (primary language ID 0x04)
        assert_eq!(Lang::from_win_langid(0x0804), Lang::Zh); // zh-CN
        assert_eq!(Lang::from_win_langid(0x0404), Lang::Zh); // zh-TW
        assert_eq!(Lang::from_win_langid(0x0C04), Lang::Zh); // zh-HK
        assert_eq!(Lang::from_win_langid(0x1004), Lang::Zh); // zh-SG
        // Non-Chinese languages fall back to English
        assert_eq!(Lang::from_win_langid(0x0409), Lang::En); // en-US
        assert_eq!(Lang::from_win_langid(0x0809), Lang::En); // en-GB
        assert_eq!(Lang::from_win_langid(0x0411), Lang::En); // ja-JP
        assert_eq!(Lang::from_win_langid(0x0407), Lang::En); // de-DE
        assert_eq!(Lang::from_win_langid(0x0000), Lang::En);
    }

    #[test]
    fn resolve_with_respects_override_and_auto() {
        assert_eq!(resolve_with(LangPref::Auto, Lang::Zh), Lang::Zh);
        assert_eq!(resolve_with(LangPref::Auto, Lang::En), Lang::En);
        assert_eq!(resolve_with(LangPref::Zh, Lang::En), Lang::Zh);
        assert_eq!(resolve_with(LangPref::En, Lang::Zh), Lang::En);
    }

    #[test]
    fn every_text_key_has_both_translations() {
        assert!(!Text::ALL.is_empty());
        for &k in Text::ALL {
            let zh = text(k, Lang::Zh);
            let en = text(k, Lang::En);
            assert!(!zh.trim().is_empty(), "{k:?} has empty zh");
            assert!(!en.trim().is_empty(), "{k:?} has empty en");
        }
    }
}
