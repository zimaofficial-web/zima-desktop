//! Mounted drives, from the kernel's own list (`/proc/self/mountinfo`).

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;

use crate::paths;

#[derive(Debug, Clone)]
pub struct Mount {
    pub point: PathBuf,
    pub root: PathBuf,
    pub fs: String,
    pub source: String,
    pub read_only: bool,
    pub network: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub path: String,
    pub name: String,
    pub fs: String,
    pub source: String,
    pub read_only: bool,
    pub network: bool,
    pub removable: bool,
    /// None: the drive didn't answer in time (a network location that is away).
    pub total: Option<u64>,
    pub free: Option<u64>,
}

/// `\040` style escapes of mountinfo.
fn unescape(s: &str) -> PathBuf {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() + 0 && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            out.push((b[i + 1] - b'0').wrapping_mul(64) + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

pub fn parse(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let l: Vec<&str> = left.split(' ').collect();
            let r: Vec<&str> = right.split(' ').collect();
            Some(Mount {
                root: unescape(l.get(3)?),
                point: unescape(l.get(4)?),
                read_only: l.get(5)?.split(',').any(|o| o == "ro") || r.get(2).is_some_and(|o| o.split(',').any(|o| o == "ro")),
                fs: r.first()?.to_string(),
                network: is_network(r.first()?),
                source: unescape(r.get(1)?).to_string_lossy().into_owned(),
            })
        })
        .collect()
}

pub fn all() -> Vec<Mount> {
    parse(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
}

pub fn points() -> Vec<PathBuf> {
    all().into_iter().map(|m| m.point).collect()
}

/// The mounted file system `path` lives on (the deepest mount point above it; a later mount hides an earlier one).
pub fn holding(path: &Path) -> Option<Mount> {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut best: Option<Mount> = None;
    for m in all() {
        if real.starts_with(&m.point) && best.as_ref().is_none_or(|b| m.point.components().count() >= b.point.components().count()) {
            best = Some(m);
        }
    }
    best
}

const PSEUDO: &[&str] = &[
    "proc", "sysfs", "devtmpfs", "devpts", "tmpfs", "cgroup", "cgroup2", "securityfs", "debugfs", "tracefs", "pstore", "bpf", "configfs", "fusectl", "mqueue", "hugetlbfs", "autofs",
    "binfmt_misc", "efivarfs", "rpc_pipefs", "nsfs", "ramfs", "overlay", "squashfs", "fuse.portal", "fuse.gvfsd-fuse", "fuse.lxcfs", "fuse.snapfuse", "selinuxfs",
];
const NETWORK: &[&str] = &["nfs", "nfs4", "cifs", "smb3", "smbfs", "fuse.sshfs", "9p", "ceph", "glusterfs", "afs", "davfs", "fuse.davfs2", "fuse.rclone", "fuse.gvfsd-fuse", "fuse.curlftpfs"];

pub fn is_network(fs: &str) -> bool {
    NETWORK.contains(&fs)
}
pub fn is_pseudo(fs: &str) -> bool {
    PSEUDO.contains(&fs)
}

/// Total and free bytes, or None when the drive doesn't answer within `wait` (a dead network mount blocks forever).
pub fn space(path: &Path, wait: Duration) -> Option<(u64, u64)> {
    let (tx, rx) = mpsc::channel();
    let p = path.to_path_buf();
    std::thread::spawn(move || {
        let r = rustix::fs::statvfs(&p).ok().map(|s| (s.f_blocks * s.f_frsize, s.f_bavail * s.f_frsize));
        let _ = tx.send(r);
    });
    rx.recv_timeout(wait).ok().flatten().filter(|(total, _)| *total > 0)
}

fn removable(source: &str) -> bool {
    let Some(dev) = Path::new(source).canonicalize().ok().and_then(|p| p.file_name().map(|n| n.to_owned())) else { return false };
    let sys = Path::new("/sys/class/block").join(dev);
    let Ok(real) = sys.canonicalize() else { return false };
    // A partition's own folder sits inside its disk's.
    [real.join("removable"), real.join("../removable")].iter().any(|f| std::fs::read_to_string(f).is_ok_and(|s| s.trim() == "1")) || real.to_string_lossy().contains("/usb")
}

/// The drives worth showing: real storage and network mounts, the system's own plumbing left out.
pub fn drives() -> Vec<Drive> {
    let mut seen = std::collections::HashSet::new();
    let list: Vec<Mount> = all()
        .into_iter()
        .filter(|m| !is_pseudo(&m.fs) || m.point == Path::new("/"))
        // A folder of a drive mounted elsewhere (btrfs subvolumes, containers' /etc/hosts) isn't another drive.
        .filter(|m| m.point == Path::new("/") || !["/boot", "/efi", "/snap", "/var/lib", "/etc", "/proc", "/sys", "/dev", "/run/credentials"].iter().any(|p| m.point.starts_with(p)))
        // A read-only piece of the system (an app image, a vendor partition), not a disc someone put in.
        .filter(|m| !m.read_only || is_network(&m.fs) || ["/media", "/mnt", "/run/media", "/home"].iter().any(|p| m.point.starts_with(p)) || m.point == Path::new("/") || removable(&m.source))
        .filter(|m| m.point.is_dir())
        .filter(|m| m.point == Path::new("/") || seen.insert(m.source.clone()))
        .collect();
    std::thread::scope(|s| {
        let jobs: Vec<_> = list
            .iter()
            .map(|m| {
                s.spawn(move || {
                    let sp = space(&m.point, Duration::from_millis(800));
                    Drive {
                        path: paths::encode(&m.point),
                        name: if m.point == Path::new("/") { "System".into() } else { m.point.file_name().map(paths::display_os).unwrap_or_default() },
                        fs: m.fs.clone(),
                        source: m.source.clone(),
                        read_only: m.read_only,
                        network: is_network(&m.fs),
                        removable: removable(&m.source),
                        total: sp.map(|s| s.0),
                        free: sp.map(|s| s.1),
                    }
                })
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mountinfo() {
        let t = "36 35 98:0 / /mnt/my\\040disk rw,noatime master:1 - ext4 /dev/sda1 rw\n40 1 0:5 / /ro ro,nosuid - tmpfs tmpfs rw\nbroken line\n";
        let m = parse(t);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].point, Path::new("/mnt/my disk"));
        assert!(!m[0].read_only && m[1].read_only && m[0].fs == "ext4");
        assert!(holding(Path::new("/proc/self")).is_some_and(|m| m.fs == "proc"));
        assert!(drives().iter().any(|d| d.path == "/" && d.total.is_some()));
    }
}
