//! OmniCRT Native core library.
//!
//! Protocol, encoding, logging, scripting, and data-file compatibility live
//! here so they can be unit-tested without opening a GUI window.

pub mod ai;
pub mod applog;
pub mod diagexport;
pub mod linestamps;
pub mod anti_idle;
pub mod cmdmgr;
pub mod backend;
pub mod config;
pub mod creds;
pub mod data;
pub mod encoding;
pub mod i18n;
pub mod keymap;
pub mod logger;
pub mod maclookup;
pub mod macvault;
pub mod script;
pub mod sendbar;
pub mod serial;
pub mod sidebar;
pub mod ssh;
pub mod telnet;
pub mod tftp;
pub mod theme;
pub mod unescape;

pub use config::AppConfig;
pub use cmdmgr::{CommandAction, CommandNode, CommandStore};
pub use data::{FolderConfig, QuickButton, SessionConfig, Store};
