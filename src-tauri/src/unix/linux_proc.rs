//! The system meter on Linux, read from /proc and /sys: processor, memory, network, battery, disk and radios.
//! The parsing is separate from the reading, so it is tested on every system.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use super::telemetry::{DriveSpace, ProcessCpu, ProcessMemory};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Memory pages on every PC Zima is built for.
const PAGE: f64 = 4096.0;

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// `(busy, total)` ticks per line of /proc/stat: the whole processor first, then each core.
pub fn cpu_ticks(stat: &str) -> Vec<(u64, u64)> {
    stat.lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            // user nice system idle iowait irq softirq steal (guest time is already in user).
            let n: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|v| v.parse().ok()).collect();
            let total: u64 = n.iter().sum();
            let idle = n.get(3).unwrap_or(&0) + n.get(4).unwrap_or(&0);
            (total - idle, total)
        })
        .collect()
}

pub fn load(before: (u64, u64), now: (u64, u64)) -> f64 {
    let total = now.1.saturating_sub(before.1);
    if total == 0 { 0.0 } else { (now.0.saturating_sub(before.0) as f64 / total as f64 * 100.0).clamp(0.0, 100.0) }
}

/// `(used GB, total GB, percent)`. "Available" counts the cache Linux gives back on demand, as system monitors do.
pub fn memory_in(meminfo: &str) -> (f64, f64, f64) {
    let kb = |key: &str| meminfo.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<f64>().ok());
    let total = kb("MemTotal:").unwrap_or(0.0) * 1024.0;
    let used = (total - kb("MemAvailable:").unwrap_or(0.0) * 1024.0).max(0.0);
    (used / GIB, total / GIB, if total > 0.0 { used / total * 100.0 } else { 0.0 })
}

pub fn memory() -> (f64, f64, f64) {
    memory_in(&read("/proc/meminfo"))
}

/// The interface that carries the default route (/proc/net/route), the lowest metric first.
pub fn default_interface(route: &str) -> Option<String> {
    route
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() > 7 && f[1] == "00000000" && f[7] == "00000000").then(|| (f[6].parse::<u32>().unwrap_or(u32::MAX), f[0].to_string()))
        })
        .min()
        .map(|(_, name)| name)
}

/// `(received, sent)` bytes of one interface in /proc/net/dev.
pub fn bytes_of(dev: &str, interface: &str) -> Option<(u64, u64)> {
    let line = dev.lines().find_map(|l| l.trim().strip_prefix(interface)?.strip_prefix(':'))?;
    let n: Vec<u64> = line.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    Some((*n.first()?, *n.get(8)?))
}

/// "wifi" | "ethernet" | "disconnected", and the interface.
pub fn connection() -> (&'static str, Option<String>) {
    match default_interface(&read("/proc/net/route")) {
        None => ("disconnected", None),
        Some(name) if Path::new("/sys/class/net").join(&name).join("wireless").exists() => ("wifi", Some(name)),
        Some(name) => ("ethernet", Some(name)),
    }
}

/// `(has a battery, percent, charging)`. A mouse or headset's own battery (scope "Device") is not the computer's.
pub fn battery() -> (bool, Option<u8>, bool) {
    for dir in std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|e| e.path()) {
        if read(dir.join("type")).trim() != "Battery" || read(dir.join("scope")).trim() == "Device" {
            continue;
        }
        let percent = read(dir.join("capacity")).trim().parse::<u8>().ok().map(|p| p.min(100));
        return (true, percent, matches!(read(dir.join("status")).trim(), "Charging" | "Full" | "Not charging"));
    }
    (false, None, false)
}

/// Whether the "wlan" or "bluetooth" radio is on; None without one.
pub fn radio(kind: &str) -> Option<bool> {
    std::fs::read_dir("/sys/class/rfkill").ok()?.flatten().map(|e| e.path()).find(|p| read(p.join("type")).trim() == kind)
        .map(|p| read(p.join("soft")).trim() == "0" && read(p.join("hard")).trim() == "0")
}

/// The processor's own sensor, in °C.
pub fn cpu_temp() -> Option<f64> {
    let dirs = std::fs::read_dir("/sys/class/hwmon").ok()?;
    let dir = dirs.flatten().map(|e| e.path()).find(|p| matches!(read(p.join("name")).trim(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"))?;
    read(dir.join("temp1_input")).trim().parse::<f64>().ok().map(|m| m / 1000.0).filter(|c| (1.0..150.0).contains(c))
}

/// `(size, free)` bytes from `df -kP`.
pub fn disk_in(df: &str) -> Option<(f64, f64)> {
    let line = df.lines().nth(1)?;
    let f: Vec<&str> = line.split_whitespace().collect();
    // The device name can hold spaces: count from the end (… size used available capacity mount).
    let at = |back: usize| f.len().checked_sub(back).and_then(|i| f[i].parse::<f64>().ok()).map(|kb| kb * 1024.0);
    Some((at(5)?, at(3)?))
}

pub fn drives() -> Vec<DriveSpace> {
    let out = std::process::Command::new("df").args(["-kP", "/"]).output();
    out.ok()
        .and_then(|o| disk_in(&String::from_utf8_lossy(&o.stdout)))
        .map(|(total, free)| vec![DriveSpace { root: "/".into(), free_gb: free / GIB, total_gb: total / GIB }])
        .unwrap_or_default()
}

/// Rates between two readings.
#[derive(Default)]
pub struct Meter {
    cpu: Vec<(u64, u64)>,
    net: Option<(String, u64, u64, Instant)>,
}

impl Meter {
    /// The whole processor's load, and each core's.
    pub fn cpu(&mut self) -> (f64, Vec<f64>) {
        let now = cpu_ticks(&read("/proc/stat"));
        let loads: Vec<f64> = if self.cpu.len() == now.len() { self.cpu.iter().zip(&now).map(|(a, b)| load(*a, *b)).collect() } else { vec![0.0; now.len()] };
        self.cpu = now;
        (loads.first().copied().unwrap_or(0.0), loads.into_iter().skip(1).collect())
    }

    /// `(sent, received)` bytes per second on `interface`.
    pub fn net(&mut self, interface: Option<&str>) -> (f64, f64) {
        let now = interface.and_then(|i| bytes_of(&read("/proc/net/dev"), i).map(|(rx, tx)| (i.to_string(), rx, tx, Instant::now())));
        let rates = match (&self.net, &now) {
            (Some(a), Some(b)) if a.0 == b.0 => {
                let secs = b.3.duration_since(a.3).as_secs_f64().max(0.001);
                (b.2.saturating_sub(a.2) as f64 / secs, b.1.saturating_sub(a.1) as f64 / secs)
            }
            _ => (0.0, 0.0),
        };
        self.net = now;
        rates
    }
}

/// `(name, ticks)` from /proc/<pid>/stat. The name is in brackets and can hold spaces and brackets itself.
pub fn process_in(stat: &str) -> Option<(String, u64)> {
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    let f: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    Some((stat.get(open + 1..close)?.to_string(), f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?))
}

/// Every process: `(pid, name, ticks, private bytes)`.
fn processes() -> Vec<(u32, String, u64, f64)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Some((name, ticks)) = process_in(&read(entry.path().join("stat"))) else { continue };
        let statm: Vec<f64> = read(entry.path().join("statm")).split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let private = statm.get(1).unwrap_or(&0.0) - statm.get(2).unwrap_or(&0.0);
        out.push((pid, name, ticks, private.max(0.0) * PAGE));
    }
    out
}

pub fn top_memory(top: usize) -> Vec<ProcessMemory> {
    let mut by_name: HashMap<String, (f64, u32)> = HashMap::new();
    for (_, name, _, bytes) in processes() {
        let e = by_name.entry(name).or_default();
        e.0 += bytes;
        e.1 += 1;
    }
    let mut list: Vec<ProcessMemory> = by_name.into_iter().filter(|(_, (b, _))| *b > 0.0).map(|(name, (bytes, processes))| ProcessMemory { name, bytes, processes }).collect();
    list.sort_by(|a, b| b.bytes.total_cmp(&a.bytes));
    list.truncate(top);
    list
}

/// Busiest apps over half a second.
pub fn top_cpu(top: usize) -> Vec<ProcessCpu> {
    let ticks = || cpu_ticks(&read("/proc/stat")).first().map_or(0, |t| t.1);
    let (total, before) = (ticks(), processes().into_iter().map(|p| (p.0, p.2)).collect::<HashMap<_, _>>());
    std::thread::sleep(std::time::Duration::from_millis(500));
    let total = ticks().saturating_sub(total).max(1) as f64;
    let mut by_name: HashMap<String, (u64, u32)> = HashMap::new();
    for (pid, name, now, _) in processes() {
        let e = by_name.entry(name).or_default();
        e.0 += now.saturating_sub(*before.get(&pid).unwrap_or(&now));
        e.1 += 1;
    }
    let mut list: Vec<ProcessCpu> = by_name.into_iter().filter(|(_, (t, _))| *t > 0).map(|(name, (t, processes))| ProcessCpu { name, percent: (t as f64 / total * 100.0).min(100.0), processes }).collect();
    list.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    list.truncate(top);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_load_between_two_readings() {
        let a = cpu_ticks("cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 100 0 100 800 0 0 0 0 0 0\nintr 5\n");
        assert_eq!(a, vec![(200, 1000), (200, 1000)]);
        assert_eq!(load(a[0], (250, 1100)), 50.0);
        assert_eq!(load(a[0], a[0]), 0.0);
    }

    #[test]
    fn memory_leaves_out_the_cache() {
        let (used, total, percent) = memory_in("MemTotal:       8388608 kB\nMemFree: 100 kB\nMemAvailable:   6291456 kB\n");
        assert_eq!((used, total, percent), (2.0, 8.0, 25.0));
        assert_eq!(memory_in(""), (0.0, 0.0, 0.0));
    }

    #[test]
    fn the_default_route_with_the_lowest_metric_wins() {
        let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
                     wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                     eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
                     eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(default_interface(route).as_deref(), Some("eth0"));
        assert_eq!(default_interface("Iface\tDestination\n"), None);
    }

    #[test]
    fn bytes_of_the_right_interface() {
        let dev = "Inter-| Receive\n face |bytes\n  eth0: 1000 1 0 0 0 0 0 0 2000 2 0 0 0 0 0 0\n eth01:5 1 0 0 0 0 0 0 6 2 0 0 0 0 0 0\n";
        assert_eq!(bytes_of(dev, "eth0"), Some((1000, 2000)));
        assert_eq!(bytes_of(dev, "eth01"), Some((5, 6)));
        assert_eq!(bytes_of(dev, "wlan0"), None);
    }

    #[test]
    fn disk_and_process_lines_with_spaces() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/my disk 1000 400 600 40% /\n";
        assert_eq!(disk_in(df), Some((1_024_000.0, 614_400.0)));
        assert_eq!(process_in("42 (Web (Content)) S 1 1 1 0 -1 0 0 0 0 0 30 12 0 0 20").unwrap(), ("Web (Content)".to_string(), 42));
        assert!(process_in("").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_this_computer() {
        let (used, total, _) = memory();
        assert!(total > 0.0 && used > 0.0 && used <= total);
        assert!(!top_memory(5).is_empty());
        assert_eq!(drives().len(), 1);
    }
}
