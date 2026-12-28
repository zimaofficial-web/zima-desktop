//! Thin helpers over the Linux calls: everything relative to an open folder, never following the last link.

use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{self as rfs, AtFlags, CWD, FileType, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use serde::Serialize;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum FileKind {
    File,
    Folder,
    Link,
    Pipe,
    Socket,
    CharDevice,
    BlockDevice,
    /// The file system didn't say; look it up before relying on it.
    Unknown,
}

impl From<FileType> for FileKind {
    fn from(t: FileType) -> Self {
        match t {
            FileType::RegularFile => FileKind::File,
            FileType::Directory => FileKind::Folder,
            FileType::Symlink => FileKind::Link,
            FileType::Fifo => FileKind::Pipe,
            FileType::Socket => FileKind::Socket,
            FileType::CharacterDevice => FileKind::CharDevice,
            FileType::BlockDevice => FileKind::BlockDevice,
            _ => FileKind::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Meta {
    pub kind: FileKind,
    pub size: u64,
    /// Space really used on the drive.
    pub disk: u64,
    pub mtime: i64,
    pub mtime_ns: i64,
    pub atime: i64,
    pub atime_ns: i64,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub links: u64,
    pub dev: u64,
    pub ino: u64,
}

impl Meta {
    pub fn is_dir(&self) -> bool {
        self.kind == FileKind::Folder
    }
    pub fn same_file(&self, o: &Meta) -> bool {
        self.dev == o.dev && self.ino == o.ino
    }
}

#[allow(clippy::unnecessary_cast)]
impl From<rfs::Stat> for Meta {
    fn from(s: rfs::Stat) -> Self {
        Meta {
            kind: FileType::from_raw_mode(s.st_mode as _).into(),
            size: s.st_size as u64,
            disk: s.st_blocks as u64 * 512,
            mtime: s.st_mtime as i64,
            mtime_ns: s.st_mtime_nsec as i64,
            atime: s.st_atime as i64,
            atime_ns: s.st_atime_nsec as i64,
            mode: s.st_mode as u32 & 0o7777,
            uid: s.st_uid,
            gid: s.st_gid,
            links: s.st_nlink as u64,
            dev: s.st_dev as u64,
            ino: s.st_ino as u64,
        }
    }
}

const DIR: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

/// A folder the person navigated to: links in its path are followed, as everywhere on Linux.
pub fn open_dir(path: &Path) -> Result<OwnedFd> {
    rfs::openat(CWD, path, DIR, Mode::empty()).map_err(|e| Error::from(e).at(path))
}

/// A folder found while walking: refuses a link that took its place.
pub fn open_dir_at(dir: impl AsFd, name: &OsStr) -> rustix::io::Result<OwnedFd> {
    rfs::openat(dir, name, DIR | OFlags::NOFOLLOW, Mode::empty())
}

/// The folder holding `path`, and its last name.
pub fn parent_of(path: &Path) -> Result<(OwnedFd, OsString)> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Error::invalid("This is the top of the file system").at(path));
    };
    Ok((open_dir(parent)?, name.to_os_string()))
}

pub fn lstat_at(dir: impl AsFd, name: &OsStr) -> rustix::io::Result<Meta> {
    rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map(Meta::from)
}
pub fn stat_at(dir: impl AsFd, name: &OsStr) -> rustix::io::Result<Meta> {
    rfs::statat(dir, name, AtFlags::empty()).map(Meta::from)
}
pub fn lstat(path: &Path) -> Result<Meta> {
    lstat_at(CWD, path.as_os_str()).map_err(|e| Error::from(e).at(path))
}
pub fn stat(path: &Path) -> Result<Meta> {
    stat_at(CWD, path.as_os_str()).map_err(|e| Error::from(e).at(path))
}
pub fn exists_at(dir: impl AsFd, name: &OsStr) -> rustix::io::Result<bool> {
    match lstat_at(dir, name) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Calls `each` with every name in the folder (without `.` and `..`) and the type the folder itself records.
/// `each` returns false to stop.
pub fn read_names(dir: impl AsFd, mut each: impl FnMut(&[u8], FileKind) -> bool) -> rustix::io::Result<()> {
    // Its own handle: reading moves the folder's position, which the caller's handle shares.
    let fd = rfs::openat(dir, c".", DIR, Mode::empty())?;
    let mut buf: Vec<u8> = Vec::with_capacity(256 << 10);
    let mut iter = rfs::RawDir::new(fd, buf.spare_capacity_mut());
    while let Some(entry) = iter.next() {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." && !each(name, entry.file_type().into()) {
            break;
        }
    }
    Ok(())
}

pub fn names(dir: impl AsFd) -> rustix::io::Result<Vec<(OsString, FileKind)>> {
    let mut v = Vec::new();
    read_names(dir, |n, k| {
        v.push((crate::paths::name_from(n), k));
        true
    })?;
    Ok(v)
}

/// Moves without ever replacing something. File systems that can't promise it in one step (some network and FUSE
/// drives) get a check just before.
pub fn rename_new(from: impl AsFd, a: &OsStr, to: impl AsFd, b: &OsStr) -> rustix::io::Result<()> {
    match rfs::renameat_with(&from, a, &to, b, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if exists_at(&to, b)? {
                return Err(Errno::EXIST);
            }
            rfs::renameat(from, a, to, b)
        }
        r => r,
    }
}

pub fn readlink_at(dir: impl AsFd, name: &OsStr) -> rustix::io::Result<OsString> {
    use std::os::unix::ffi::OsStringExt;
    rfs::readlinkat(dir, name, Vec::new()).map(|c| OsString::from_vec(c.into_bytes()))
}

pub fn free_space(dir: impl AsFd) -> Option<u64> {
    let s = rfs::fstatvfs(dir).ok()?;
    // Drives without a real answer (some FUSE ones) report 0 blocks in total: unknown, not full.
    (s.f_blocks > 0).then(|| s.f_bavail.saturating_mul(s.f_frsize))
}

pub fn random_tag() -> String {
    let mut b = [0u8; 8];
    // Only uniqueness matters: the name is opened with O_EXCL.
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The hidden name new data is written under until it is complete.
pub fn part_name() -> OsString {
    OsString::from(format!(".zima-part-{}", random_tag()))
}

pub fn is_part_name(name: &[u8]) -> bool {
    name.starts_with(b".zima-part-") && name.len() == 27
}

pub fn euid() -> u32 {
    rustix::process::geteuid().as_raw()
}
pub fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// The path with every link in its *parent* resolved, keeping the last name as it is (the item may itself be a link).
pub fn resolve_parent(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(p), Some(n)) => p.canonicalize().unwrap_or_else(|_| p.to_path_buf()).join(n),
        _ => PathBuf::from("/"),
    }
}

/// Deep trees keep one folder open per level: use all the open files the system allows this account.
pub fn raise_file_limit() {
    use nix::sys::resource::{Resource, getrlimit, setrlimit};
    if let Ok((soft, hard)) = getrlimit(Resource::RLIMIT_NOFILE) {
        if soft < hard {
            let _ = setrlimit(Resource::RLIMIT_NOFILE, hard.min(1 << 20), hard);
        }
    }
}

/// Background work steps aside for everything else: lowest CPU and disk priority, for this thread only.
pub fn lower_priority() {
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19);
        const IDLE: libc::c_long = 3 << 13;
        libc::syscall(libc::SYS_ioprio_set, 1 as libc::c_long, tid as libc::c_long, IDLE);
    }
}
