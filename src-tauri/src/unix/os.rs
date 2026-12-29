//! Stand-in for `win32/os.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use once_cell::sync::Lazy;
use serde::Serialize;

/// A PC that gets « Mode économie » on by default: 8 GB of RAM or less, or 4 logical processors or fewer.
pub fn low_end_pc() -> bool { Default::default() }

pub fn set_eco_setting(on: bool) {}

pub fn version() -> OsVersion { Default::default() }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}
impl OsVersion {
    /// `WDA_EXCLUDEFROMCAPTURE` exists from Windows 10 2004 (build 19041). Earlier builds apply it as
    /// `WDA_MONITOR`: the window turns *black* in captures, so the live glass would refract a black pill.
    pub fn capture_exclusion(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= 19041)
    }

    pub fn name(&self) -> &'static str {
        match (self.major, self.minor) {
            (10, _) if self.build >= 22000 => "Windows 11",
            (10, _) => "Windows 10",
            (6, 3) => "Windows 8.1",
            (6, 2) => "Windows 8",
            _ => "Windows",
        }
    }
}


/// The routers of the networks in use (Linux; elsewhere none is found this way).
pub fn routers() -> Vec<std::net::IpAddr> {
    let table = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    routers_in(&table)
}

fn routers_in(table: &str) -> Vec<std::net::IpAddr> {
    let mut found: Vec<std::net::IpAddr> = Vec::new();
    for line in table.lines().skip(1) {
        let mut cols = line.split_whitespace().skip(1);
        let (Some("00000000"), Some(gateway)) = (cols.next(), cols.next()) else { continue };
        // Written as the number the address makes in memory.
        let Ok(n) = u32::from_str_radix(gateway, 16) else { continue };
        let ip = std::net::IpAddr::from(n.to_ne_bytes());
        if n != 0 && !found.contains(&ip) {
            found.push(ip);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_router_is_read_from_the_route_table() {
        let table = "Iface\tDestination\tGateway \tFlags\nwlan0\t00000000\t012BA8C0\t0003\nwlan0\t002BA8C0\t00000000\t0001\nusb0\t00000000\t012BA8C0\t0003\n";
        assert_eq!(super::routers_in(table), ["192.168.43.1".parse::<std::net::IpAddr>().unwrap()]);
        assert!(super::routers_in("").is_empty());
    }
}
