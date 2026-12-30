//! Direct-link peer MAC lookup through the Windows IP Helper API.
//!
//! Shared by the app (`win32/macvault_ui.rs`) and the standalone `macprobe`
//! example, so a probe run on a real PC exercises exactly the shipped code.

use crate::macvault::MacLookupFailure;
use std::net::Ipv4Addr;

/// Outcome of resolving the peer MAC, with a reason when it failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacLookup {
    pub mac: Option<String>,
    pub failure: Option<MacLookupFailure>,
    pub local: Ipv4Addr,
    pub peer: Ipv4Addr,
}

impl MacLookup {
    /// Stable text for app.log.
    pub fn describe(&self) -> String {
        match (&self.mac, self.failure) {
            (Some(mac), _) => format!("{} -> {}, MAC {}", self.local, self.peer, mac),
            (None, Some(f)) => format!("{} -> {}, {:?}", self.local, self.peer, f),
            (None, None) => format!("{} -> {}, MAC not resolved", self.local, self.peer),
        }
    }

    /// Localized short text for the password manager's status line.
    pub fn describe_ui(&self) -> String {
        if crate::i18n::is_zh() {
            match (&self.mac, self.failure) {
                (Some(mac), _) => format!("{} → {}，设备 MAC {}", self.local, self.peer, mac),
                (None, Some(f)) => format!("{} → {}，{}", self.local, self.peer, f.message()),
                (None, None) => format!("{} → {}，未识别到设备 MAC", self.local, self.peer),
            }
        } else {
            match (&self.mac, self.failure) {
                (Some(mac), _) => format!("{} -> {}, device MAC {}", self.local, self.peer, mac),
                (None, Some(f)) => format!("{} -> {}, {}", self.local, self.peer, f.message()),
                (None, None) => format!("{} -> {}, device MAC not resolved", self.local, self.peer),
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        MIB_IPNET_ROW2, MIB_IPNET_TABLE2, MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE,
    };

    // The MIB tables are NumEntries followed by a flexible array. The rows
    // contain a u64 NET_LUID, so the array starts at offset 8, not 4.
    const _: () = {
        assert!(std::mem::offset_of!(MIB_UNICASTIPADDRESS_TABLE, Table) == 8);
        assert!(std::mem::offset_of!(MIB_IPNET_TABLE2, Table) == 8);
        assert!(std::mem::align_of::<MIB_UNICASTIPADDRESS_ROW>() == 8);
        assert!(std::mem::align_of::<MIB_IPNET_ROW2>() == 8);
    };

fn sockaddr_v4(ip: Ipv4Addr) -> windows_sys::Win32::Networking::WinSock::SOCKADDR_INET {
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_INET};
    let mut sa: SOCKADDR_INET = unsafe { std::mem::zeroed() };
    sa.Ipv4.sin_family = AF_INET;
    // S_addr holds the address in network byte order, i.e. the octets in memory order.
    sa.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip.octets());
    sa
}

fn local_ipv4_addresses() -> Option<Vec<crate::macvault::LocalAddress>> {
    use crate::macvault::LocalAddress;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetUnicastIpAddressTable, MIB_UNICASTIPADDRESS_TABLE,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    unsafe {
        let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = std::ptr::null_mut();
        let rc = GetUnicastIpAddressTable(AF_INET, &mut table);
        if rc != 0 || table.is_null() {
            if !table.is_null() {
                FreeMibTable(table as *const _);
            }
            return None;
        }
        let count = (*table).NumEntries as usize;
        let rows = std::ptr::addr_of!((*table).Table) as *const _;
        let rows: &[windows_sys::Win32::NetworkManagement::IpHelper::MIB_UNICASTIPADDRESS_ROW] =
            std::slice::from_raw_parts(rows, count);
        let out = rows
            .iter()
            .filter(|r| r.Address.si_family == AF_INET)
            .map(|r| LocalAddress {
                addr: Ipv4Addr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()),
                prefix_len: r.OnLinkPrefixLength,
                if_index: r.InterfaceIndex,
            })
            .collect();
        FreeMibTable(table as *const _);
        Some(out)
    }
}

/// A resolved neighbor must be a real unicast Ethernet address.
fn is_unicast_mac(m: &[u8; 6]) -> bool {
    *m != [0; 6] && m[0] & 1 == 0
}

/// MAC of `peer` in the neighbor table of interface `if_index`, if already known.
fn neighbor_mac(if_index: u32, peer: Ipv4Addr) -> Option<[u8; 6]> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetIpNetTable2, MIB_IPNET_ROW2, MIB_IPNET_TABLE2,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, NlnsIncomplete, NlnsUnreachable};
    unsafe {
        let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
        let rc = GetIpNetTable2(AF_INET, &mut table);
        if rc != 0 || table.is_null() {
            if !table.is_null() {
                FreeMibTable(table as *const _);
            }
            return None;
        }
        let count = (*table).NumEntries as usize;
        let rows = std::ptr::addr_of!((*table).Table) as *const MIB_IPNET_ROW2;
        let rows = std::slice::from_raw_parts(rows, count);
        let found = rows.iter().find_map(|r| {
            if r.InterfaceIndex != if_index
                || r.Address.si_family != AF_INET
                || r.PhysicalAddressLength != 6
                || r.State == NlnsIncomplete
                || r.State == NlnsUnreachable
            {
                return None;
            }
            let addr = Ipv4Addr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            (addr == peer).then(|| {
                let mut m = [0u8; 6];
                m.copy_from_slice(&r.PhysicalAddress[..6]);
                m
            })
            .filter(|m| is_unicast_mac(m))
        });
        FreeMibTable(table as *const _);
        found
    }
}

/// Resolve the peer MAC on the adapter that owns `local`, and only when `peer`
/// is on that adapter's directly connected subnet. Routed peers return a failure
/// (never the gateway MAC).
pub fn resolve_on_link(local: Ipv4Addr, peer: Ipv4Addr) -> MacLookup {
    use crate::macvault::{format_mac, on_link_interface, MacLookupFailure};
    use windows_sys::Win32::NetworkManagement::IpHelper::{ResolveIpNetEntry2, MIB_IPNET_ROW2};
    let fail = |failure| MacLookup { mac: None, failure: Some(failure), local, peer };
    let Some(addresses) = local_ipv4_addresses() else {
        return fail(MacLookupFailure::SystemError);
    };
    let if_index = match on_link_interface(local, peer, &addresses) {
        Ok(i) => i,
        Err(e) => return fail(e),
    };
    let mut mac = unsafe {
        let mut row: MIB_IPNET_ROW2 = std::mem::zeroed();
        row.Address = sockaddr_v4(peer);
        row.InterfaceIndex = if_index;
        let src = sockaddr_v4(local);
        // Passing the connection's own local address makes Windows send the ARP
        // request from that address on this interface.
        if ResolveIpNetEntry2(&mut row, &src) == 0 && row.PhysicalAddressLength == 6 {
            let mut m = [0u8; 6];
            m.copy_from_slice(&row.PhysicalAddress[..6]);
            Some(m).filter(is_unicast_mac)
        } else {
            None
        }
    };
    if mac.is_none() {
        mac = neighbor_mac(if_index, peer);
    }
    match mac.and_then(|m| format_mac(m).ok()) {
        Some(mac) => MacLookup { mac: Some(mac), failure: None, local, peer },
        None => fail(MacLookupFailure::NoArpReply),
    }
}


}

#[cfg(windows)]
pub use imp::resolve_on_link;

/// Non-Windows stub so the library keeps building on the development box.
#[cfg(not(windows))]
pub fn resolve_on_link(local: Ipv4Addr, peer: Ipv4Addr) -> MacLookup {
    MacLookup {
        mac: None,
        failure: Some(MacLookupFailure::SystemError),
        local,
        peer,
    }
}
