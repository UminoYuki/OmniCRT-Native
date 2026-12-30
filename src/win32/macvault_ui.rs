//! Windows integration helpers for the ONU MAC password vault:
//! direct-link ARP resolution, DPAPI cipher wiring, per-tab state, and display formatting.

use chrono::{Local, TimeZone};
use omnicrt_native::encoding::StreamDecoder;
use omnicrt_native::macvault::{
    format_mac, same_subnet, Action, CipherFns, LoginSession, Record, StartupBuffer, Vault,
};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetBestInterface, GetIpAddrTable, SendARP, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
};

pub(super) const VAULT_FILE_NAME: &str = "onu-credentials.json";

pub(super) enum VaultState {
    Unloaded,
    Loaded(Vault),
    /// Decryption, format, or version error. Never overwrite the damaged file.
    Broken(String),
}

pub(super) struct ArpResult {
    pub tab_id: u64,
    pub generation: u64,
    pub mac: Option<String>,
}

pub(super) struct PendingVaultUpdate {
    pub old: Record,
    pub new: Record,
    pub vault_path: PathBuf,
}

pub(super) struct TabVault {
    pub generation: u64,
    pub session: LoginSession,
    pub startup: Option<StartupBuffer>,
    pub mac: Option<String>,
    pub port: u16,
    pub vault_path: PathBuf,
    pub input_decoder: StreamDecoder,
}

impl TabVault {
    pub fn new(encoding: &str) -> Self {
        Self {
            generation: 0,
            session: LoginSession::inactive(),
            startup: None,
            mac: None,
            port: 0,
            vault_path: PathBuf::new(),
            input_decoder: StreamDecoder::new(encoding),
        }
    }

    /// Stop capturing/autofilling and invalidate any in-flight ARP result.
    pub fn reset(&mut self, encoding: &str) {
        self.generation = self.generation.wrapping_add(1);
        self.session.disable();
        self.startup = None;
        self.mac = None;
        self.port = 0;
        self.vault_path.clear();
        self.input_decoder = StreamDecoder::new(encoding);
    }

    pub fn feed_output(&mut self, text: &str) -> Vec<Action> {
        if let Some(buf) = self.startup.as_mut() {
            buf.feed_output(text);
            Vec::new()
        } else {
            self.session.feed_output(text)
        }
    }

    pub fn feed_input_bytes(&mut self, data: &[u8]) -> Vec<Action> {
        if self.startup.is_none() && !self.session.is_active() {
            return Vec::new();
        }
        let text = self.input_decoder.decode(data, false);
        if text.is_empty() {
            return Vec::new();
        }
        if let Some(buf) = self.startup.as_mut() {
            buf.feed_input(&text);
            Vec::new()
        } else {
            self.session.feed_input(&text)
        }
    }
}

pub(super) fn onu_cipher() -> CipherFns<fn(&[u8]) -> Option<Vec<u8>>, fn(&[u8]) -> Option<Vec<u8>>> {
    CipherFns::new(
        super::ai_net::protect_onu_vault,
        super::ai_net::unprotect_onu_vault,
    )
}

pub(super) fn to_ipv4(ip: IpAddr) -> Option<Ipv4Addr> {
    match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    }
}

/// Resolve the peer MAC only when `local` and `peer` are on the same directly
/// connected IPv4 subnet. Routed peers return `None` (never the gateway MAC).
pub(super) fn resolve_on_link(local: Ipv4Addr, peer: Ipv4Addr) -> Option<String> {
    let to_ip = |v: u32| Ipv4Addr::from(v.to_ne_bytes());
    let to_raw = |ip: Ipv4Addr| u32::from_ne_bytes(ip.octets());
    unsafe {
        let mut size = 0u32;
        GetIpAddrTable(std::ptr::null_mut(), &mut size, 0);
        if size == 0 {
            return None;
        }
        // u32 backing guarantees struct alignment.
        let mut buf = vec![0u32; (size as usize + 3) / 4];
        let table = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
        if GetIpAddrTable(table, &mut size, 0) != 0 {
            return None;
        }
        let count = (*table).dwNumEntries as usize;
        let rows = std::ptr::addr_of!((*table).table) as *const MIB_IPADDRROW_XP;
        let mut index = None;
        for i in 0..count {
            let row = &*rows.add(i);
            if to_ip(row.dwAddr) != local {
                continue;
            }
            let prefix = u32::from_be(row.dwMask).leading_zeros();
            if same_subnet(local, peer, prefix as u8) {
                index = Some(row.dwIndex);
                break;
            }
        }
        let index = index?;
        let mut best = 0u32;
        if GetBestInterface(to_raw(peer), &mut best) != 0 || best != index {
            return None;
        }
        let mut mac = [0u8; 8];
        let mut len = 6u32;
        if SendARP(
            to_raw(peer),
            to_raw(local),
            mac.as_mut_ptr() as *mut _,
            &mut len,
        ) != 0
            || len != 6
        {
            return None;
        }
        format_mac(mac[..6].try_into().ok()?).ok()
    }
}

/// Build a Yes/No confirmation prompt that never discloses passwords in clear text.
pub(super) fn format_update_prompt(old: &Record, new: &Record) -> String {
    let mut parts = Vec::new();
    if old.username != new.username {
        parts.push("用户名");
    }
    if old.password != new.password {
        parts.push("一级登录密码");
    }
    if old.enable_password != new.enable_password {
        parts.push("二级密码 (enable)");
    }
    let what = if parts.is_empty() {
        "凭据".to_string()
    } else {
        parts.join("、")
    };
    format!(
        "设备 {}（端口 {}）的{}已变化，是否更新已保存的记录？",
        new.mac, new.port, what
    )
}

pub(super) fn format_unix_time(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "-".to_string())
}

/// Format a list row without ever including plaintext passwords.
pub(super) fn format_record_row(r: &Record) -> String {
    let en = if r.enable_password.is_some() {
        "二级:有"
    } else {
        "二级:无"
    };
    let note = r
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let ts = format_unix_time(r.updated);
    if note.is_empty() {
        format!("{}  |  :{}  |  {}  |  {}  |  {}", r.mac, r.port, r.username, en, ts)
    } else {
        format!(
            "{}  |  :{}  |  {}  |  {}  |  {}  |  {}",
            r.mac, r.port, r.username, en, note, ts
        )
    }
}
