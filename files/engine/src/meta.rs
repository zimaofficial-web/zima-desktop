//! Everything about one item: the Properties window.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use parking_lot::Mutex;
use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
use serde::Serialize;

use crate::error::{Error, Kind, Result};
use crate::job::{Ctl, Outcome, with_retry};
use crate::sys::{self, FileKind};
use crate::{guard, kinds, mounts, paths};

static USERS: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(Default::default);
static GROUPS: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(Default::default);

pub fn user_name(id: u32) -> String {
    USERS.lock().entry(id).or_insert_with(|| nix::unistd::User::from_uid(id.into()).ok().flatten().map_or_else(|| id.to_string(), |u| u.name)).clone()
}
pub fn group_name(id: u32) -> String {
    GROUPS.lock().entry(id).or_insert_with(|| nix::unistd::Group::from_gid(id.into()).ok().flatten().map_or_else(|| id.to_string(), |g| g.name)).clone()
}

pub fn may_run(_name: &[u8], mode: u32) -> bool {
    mode & 0o111 != 0
}

/// `drwxr-xr-x`
pub fn mode_text(kind: FileKind, mode: u32) -> String {
    let mut s = String::with_capacity(10);
    s.push(match kind {
        FileKind::Folder => 'd',
        FileKind::Link => 'l',
        FileKind::Pipe => 'p',
        FileKind::Socket => 's',
        FileKind::CharDevice => 'c',
        FileKind::BlockDevice => 'b',
        _ => '-',
    });
    for (i, who) in [6, 3, 0].into_iter().enumerate() {
        let b = mode >> who & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        let special = mode >> (11 - i) & 1 == 1;
        s.push(match (b & 1 != 0, special, i) {
            (true, false, _) => 'x',
            (false, false, _) => '-',
            (true, true, 2) => 't',
            (false, true, 2) => 'T',
            (true, true, _) => 's',
            (false, true, _) => 'S',
        });
    }
    s
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Properties {
    pub path: String,
    pub name: String,
    pub folder_path: String,
    pub kind: FileKind,
    pub family: kinds::Family,
    pub ext: String,
    pub size: u64,
    pub disk: u64,
    pub modified: i64,
    pub accessed: i64,
    pub created: Option<i64>,
    pub mode: u32,
    pub mode_text: String,
    pub owner: String,
    pub group: String,
    pub inode: u64,
    pub links: u64,
    pub target: Option<String>,
    pub broken: bool,
    pub file_system: String,
    pub drive: String,
    /// The person may change the permissions (they own it).
    pub can_chmod: bool,
    /// Groups the file may be given to.
    pub groups: Vec<(u32, String)>,
    pub group_id: u32,
    pub access_list: bool,
    pub protected: bool,
}

pub fn properties(path: &Path) -> Result<Properties> {
    let m = sys::lstat(path)?;
    let name = path.file_name().map(|n| n.as_bytes()).unwrap_or_default();
    let link = m.kind == FileKind::Link;
    let target = link.then(|| sys::readlink_at(CWD, path.as_os_str()).ok()).flatten();
    let broken = link && sys::stat(path).is_err();
    let created = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::BTIME).ok().filter(|s| StatxFlags::from_bits_retain(s.stx_mask).contains(StatxFlags::BTIME)).map(|s| s.stx_btime.tv_sec as i64);
    let mount = mounts::holding(path.parent().unwrap_or(path));
    let me = sys::euid();
    let mut acl = [0u8; 4];
    let access_list = !link && !matches!(rustix::fs::getxattr(path, c"system.posix_acl_access", &mut acl), Err(rustix::io::Errno::NODATA | rustix::io::Errno::NOTSUP));
    let mut groups: Vec<(u32, String)> = Vec::new();
    if me == 0 || me == m.uid {
        let mut ids: Vec<u32> = rustix::process::getgroups().unwrap_or_default().into_iter().map(|g| g.as_raw()).collect();
        ids.push(rustix::process::getegid().as_raw());
        ids.push(m.gid);
        ids.sort_unstable();
        ids.dedup();
        groups = ids.into_iter().map(|g| (g, group_name(g))).collect();
    }
    Ok(Properties {
        name: path.file_name().map(paths::display_os).unwrap_or_else(|| "/".into()),
        folder_path: path.parent().map(paths::display).unwrap_or_default(),
        path: paths::encode(path),
        kind: m.kind,
        family: kinds::family(name),
        ext: kinds::extension(name),
        size: m.size,
        disk: m.disk,
        modified: m.mtime,
        accessed: m.atime,
        created,
        mode: m.mode,
        mode_text: mode_text(m.kind, m.mode),
        owner: user_name(m.uid),
        group: group_name(m.gid),
        inode: m.ino,
        links: m.links,
        target: target.map(|t| paths::display_os(&t)),
        broken,
        file_system: mount.as_ref().map(|m| m.fs.clone()).unwrap_or_default(),
        drive: mount.map(|m| m.source).unwrap_or_default(),
        can_chmod: !link && (me == 0 || me == m.uid),
        groups,
        group_id: m.gid,
        access_list,
        protected: guard::verdict(path) != guard::Verdict::Free,
    })
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeChange {
    /// Bits to switch on and off (0o777 only).
    pub set: u32,
    pub clear: u32,
    /// Also everything inside. "May run" then only touches folders and files that already run (chmod's `X`).
    pub recursive: bool,
    pub group: Option<u32>,
}

/// Changes permissions. Links are left alone: on Linux they have none of their own.
pub fn change_mode(ctl: &Ctl, list: &[PathBuf], c: ModeChange, confirmed: bool) -> Result<Outcome> {
    if (c.set | c.clear) & !0o777 != 0 {
        return Err(Error::invalid("Special permission bits can't be changed here"));
    }
    let mut out = Outcome::default();
    for p in list {
        // Permission changes on system files break logins and programs as surely as deleting them.
        guard::check(p, confirmed)?;
        let (dir, name) = sys::parent_of(p)?;
        change_one(ctl, &dir, &name, p, c, true, &mut out)?;
        out.touched.push(paths::encode(p.parent().unwrap_or(p)));
    }
    Ok(out)
}

fn change_one(ctl: &Ctl, dir: &std::os::fd::OwnedFd, name: &OsStr, path: &Path, c: ModeChange, top: bool, out: &mut Outcome) -> Result<()> {
    ctl.check()?;
    ctl.now(path);
    let r = with_retry(ctl, path, out, |_| {
        let m = sys::lstat_at(dir, name).map_err(|e| Error::from(e).at(path))?;
        if m.kind == FileKind::Link {
            return Ok(None);
        }
        let mut set = c.set;
        if !top && !m.is_dir() && m.mode & 0o111 == 0 {
            set &= !0o111;
        }
        let mode = (m.mode | set) & !c.clear;
        // Opened without following a link, then changed through that handle: nothing can be swapped in between.
        let fd = rustix::fs::openat(dir, name, rustix::fs::OFlags::PATH | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC, rustix::fs::Mode::empty()).map_err(|e| Error::from(e).at(path))?;
        use std::os::fd::AsRawFd;
        let through = format!("/proc/self/fd/{}", fd.as_raw_fd());
        if let Some(g) = c.group.filter(|g| *g != m.gid) {
            rustix::fs::chown(&through, None, Some(rustix::fs::Gid::from_raw(g))).map_err(|e| Error::from(e).at(path))?;
        }
        if mode != m.mode {
            rustix::fs::chmod(&through, rustix::fs::Mode::from_raw_mode(mode)).map_err(|e| match e {
                rustix::io::Errno::PERM => Error::new(Kind::PermissionDenied, "Only the owner can change its permissions").at(path),
                e => Error::from(e).at(path),
            })?;
        }
        ctl.add_item();
        Ok(Some(m))
    })?;
    if let (true, Some(Some(m))) = (c.recursive, r) {
        if m.is_dir() {
            let inside = with_retry(ctl, path, out, |_| {
                let fd = sys::open_dir_at(dir, name).map_err(|e| Error::from(e).at(path))?;
                let n = sys::names(&fd).map_err(|e| Error::from(e).at(path))?;
                Ok((fd, n))
            })?;
            if let Some((fd, names)) = inside {
                for (n, _) in names {
                    change_one(ctl, &fd, &n, &path.join(&n), c, false, out)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn mode_strings() {
        assert_eq!(mode_text(FileKind::File, 0o644), "-rw-r--r--");
        assert_eq!(mode_text(FileKind::Folder, 0o1777), "drwxrwxrwt");
        assert_eq!(mode_text(FileKind::File, 0o4755), "-rwsr-xr-x");
        assert_eq!(mode_text(FileKind::File, 0o2644), "-rw-r-Sr--");
    }

    #[test]
    fn permissions_inside_a_folder() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("d");
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("plain"), "").unwrap();
        std::fs::write(d.join("tool"), "").unwrap();
        let outside = t.path().join("outside");
        std::fs::write(&outside, "").unwrap();
        for (p, m) in [("plain", 0o600), ("tool", 0o700)] {
            std::fs::set_permissions(d.join(p), PermissionsExt::from_mode(m)).unwrap();
        }
        std::fs::set_permissions(&outside, PermissionsExt::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&outside, d.join("link")).unwrap();
        change_mode(&Ctl::default(), &[d.clone()], ModeChange { set: 0o055, clear: 0, recursive: true, group: None }, false).unwrap();
        let m = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((m(d.join("plain")), m(d.join("tool"))), (0o644, 0o755), "“may run” isn't given to plain files");
        assert_eq!(m(outside), 0o600, "a link must not carry the change outside");
        assert!(change_mode(&Ctl::default(), &[d], ModeChange { set: 0o4000, clear: 0, recursive: false, group: None }, false).is_err());
    }
}
