//! Linux: thin helpers over the kernel's calls, everything relative to an open folder, never following the last link.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{self as rfs, AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, SeekFrom, Timespec, Timestamps, XattrFlags};
pub use rustix::io::Errno;

use super::{Entry, FileKind, Local, Meta};
use crate::error::{Error, Kind, Result};
use crate::job::Ctl;

/// An open folder.
pub type Dir = OwnedFd;
pub type SysResult<T> = std::result::Result<T, Errno>;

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

/// The same, for looking only. (On Windows this doesn't stop anyone from renaming the folder meanwhile.)
pub fn view_dir(path: &Path) -> Result<Dir> {
    open_dir(path)
}

/// A folder found while walking: refuses a link that took its place.
pub fn open_dir_at(dir: impl AsFd, name: &OsStr) -> SysResult<OwnedFd> {
    rfs::openat(dir, name, DIR | OFlags::NOFOLLOW, Mode::empty())
}

/// The folder holding `path`, and its last name.
pub fn parent_of(path: &Path) -> Result<(OwnedFd, OsString)> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Error::invalid("This is the top of the file system").at(path));
    };
    Ok((open_dir(parent)?, name.to_os_string()))
}

pub fn lstat_at(dir: impl AsFd, name: &OsStr) -> SysResult<Meta> {
    rfs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map(Meta::from)
}
pub fn stat_at(dir: impl AsFd, name: &OsStr) -> SysResult<Meta> {
    rfs::statat(dir, name, AtFlags::empty()).map(Meta::from)
}
pub fn lstat(path: &Path) -> Result<Meta> {
    lstat_at(CWD, path.as_os_str()).map_err(|e| Error::from(e).at(path))
}
pub fn stat(path: &Path) -> Result<Meta> {
    stat_at(CWD, path.as_os_str()).map_err(|e| Error::from(e).at(path))
}
/// Calls `each` with every item in the folder (without `.` and `..`). `each` returns false to stop.
pub fn read_names(dir: impl AsFd, mut each: impl FnMut(Entry) -> bool) -> SysResult<()> {
    // Its own handle: reading moves the folder's position, which the caller's handle shares.
    let fd = rfs::openat(dir, c".", DIR, Mode::empty())?;
    let mut buf: Vec<u8> = Vec::with_capacity(256 << 10);
    let mut iter = rfs::RawDir::new(fd, buf.spare_capacity_mut());
    while let Some(entry) = iter.next() {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." && !each(Entry { name, kind: entry.file_type().into(), hidden: name[0] == b'.', meta: None }) {
            break;
        }
    }
    Ok(())
}

/// Moves without ever replacing something. File systems that can't promise it in one step (some network and FUSE
/// drives) get a check just before.
pub fn rename_new(from: impl AsFd, a: &OsStr, to: impl AsFd, b: &OsStr) -> SysResult<()> {
    match rfs::renameat_with(&from, a, &to, b, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if rfs::statat(&to, b, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
                return Err(Errno::EXIST);
            }
            rfs::renameat(from, a, to, b)
        }
        r => r,
    }
}

pub fn readlink_at(dir: impl AsFd, name: &OsStr) -> SysResult<OsString> {
    use std::os::unix::ffi::OsStringExt;
    rfs::readlinkat(dir, name, Vec::new()).map(|c| OsString::from_vec(c.into_bytes()))
}

pub fn free_space(dir: impl AsFd) -> Option<u64> {
    let s = rfs::fstatvfs(dir).ok()?;
    // Drives without a real answer (some FUSE ones) report 0 blocks in total: unknown, not full.
    (s.f_blocks > 0).then(|| s.f_bavail.saturating_mul(s.f_frsize))
}

/// Running with an administrator's powers.
pub fn elevated() -> bool {
    euid() == 0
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

// ------------------------------------------------------------------------------------------- making and removing

const NEW_FILE: OFlags = OFlags::RDWR.union(OFlags::CREATE).union(OFlags::EXCL).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const OWNER: Mode = Mode::RUSR.union(Mode::WUSR);

/// `private`: only this person can enter it.
pub fn mkdir(dir: impl AsFd, name: &OsStr, private: bool) -> SysResult<()> {
    rfs::mkdirat(dir, name, if private { Mode::RWXU } else { Mode::from_raw_mode(0o777) })
}
/// A new, empty file; an existing one is an error, whatever it is.
pub fn create_file(dir: impl AsFd, name: &OsStr, private: bool) -> SysResult<File> {
    rfs::openat(dir, name, NEW_FILE, if private { OWNER } else { Mode::from_raw_mode(0o666) }).map(File::from)
}
/// For reading, never through a link. NONBLOCK: if the file was swapped for a pipe, opening must not hang.
pub fn open_file_at(dir: impl AsFd, name: &OsStr) -> SysResult<File> {
    rfs::openat(dir, name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()).map(File::from)
}
/// For reading, following links: the person chose this file.
pub fn open_file(path: &Path) -> SysResult<File> {
    rfs::openat(CWD, path, OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()).map(File::from)
}
/// A new file only this person can read, for Zima Files' own data.
pub fn private_file(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}
pub fn make_private(dir: &Path) {
    let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
}
pub fn unlink(dir: impl AsFd, name: &OsStr) -> SysResult<()> {
    rfs::unlinkat(dir, name, AtFlags::empty())
}
/// Only ever an empty folder.
pub fn rmdir(dir: impl AsFd, name: &OsStr) -> SysResult<()> {
    rfs::unlinkat(dir, name, AtFlags::REMOVEDIR)
}
pub fn rename_over(from: impl AsFd, a: &OsStr, to: impl AsFd, b: &OsStr) -> SysResult<()> {
    rfs::renameat(from, a, to, b)
}
pub fn symlink(target: &Path, dir: impl AsFd, name: &OsStr) -> SysResult<()> {
    rfs::symlinkat(target, dir, name)
}
/// A link the person asked for.
pub fn make_link(target: &Path, dir: impl AsFd, name: &OsStr) -> SysResult<()> {
    symlink(target, dir, name)
}
/// Where a download came from: only Windows notes that in a way that must travel with extracted files.
pub fn origin_mark(_: &Path) -> Option<Vec<u8>> {
    None
}
pub fn set_origin_mark(_: &Dir, _: &OsStr, _: &[u8]) {}
/// A second name for the item itself; a link is not followed.
pub fn hard_link(from: impl AsFd, a: &OsStr, to: impl AsFd, b: &OsStr) -> SysResult<()> {
    rfs::linkat(from, a, to, b, AtFlags::empty())
}
pub fn hard_link_path(from: &Path, to: impl AsFd, b: &OsStr) -> SysResult<()> {
    rfs::linkat(CWD, from, to, b, AtFlags::empty())
}
pub fn dup(dir: &Dir) -> SysResult<Dir> {
    rustix::io::fcntl_dupfd_cloexec(dir, 0)
}
pub fn meta_of(f: impl AsFd) -> SysResult<Meta> {
    rfs::fstat(f).map(Meta::from)
}
pub fn can_write(dir: impl AsFd) -> bool {
    rfs::accessat(dir, c".", rfs::Access::WRITE_OK, AtFlags::EACCESS).is_ok()
}
/// Everything written to this drive is really on it.
pub fn sync(dir: impl AsFd) -> SysResult<()> {
    rfs::syncfs(dir)
}
/// Best effort: some drives (FAT, network) keep neither permissions nor times.
pub fn set_mode(f: impl AsFd, mode: u32) {
    let _ = rfs::fchmod(f, Mode::from_raw_mode(mode));
}
pub fn set_mtime(f: impl AsFd, mtime: i64) {
    let t = Timespec { tv_sec: mtime, tv_nsec: 0 };
    let _ = rfs::futimens(f, &Timestamps { last_access: t, last_modification: t });
}
pub fn is_hidden(name: &[u8], _: &Meta) -> bool {
    name.first() == Some(&b'.')
}
/// Permissions for an archive that may be opened anywhere.
pub fn portable_mode(m: &Meta) -> u32 {
    m.mode & 0o777
}
/// The content is kept online and reading it would download it (OneDrive on Windows).
pub fn is_away(_: &Meta) -> bool {
    false
}
pub fn read_at(f: &File, b: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, b, at)
}

pub fn local(t: i64) -> Local {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&(t as libc::time_t), &mut tm) };
    Local { year: tm.tm_year + 1900, month: tm.tm_mon as u32 + 1, day: tm.tm_mday as u32, hour: tm.tm_hour as u32, minute: tm.tm_min as u32, second: tm.tm_sec.min(59) as u32 }
}
pub fn from_local(l: Local) -> i64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (tm.tm_year, tm.tm_mon, tm.tm_mday) = (l.year - 1900, l.month as i32 - 1, l.day as i32);
    (tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (l.hour as i32, l.minute as i32, l.second as i32, -1);
    unsafe { libc::mktime(&mut tm) as i64 }
}

// ------------------------------------------------------------------------------------------------------- copying

fn e_at(path: &Path) -> impl Fn(Errno) -> Error + '_ {
    move |e| Error::from(e).at(path)
}

const CHUNK: usize = 8 << 20;

/// Copies the content of files, by the fastest way this pair of drives allows.
pub struct DataCopier<'a> {
    ctl: &'a Ctl,
    /// Cloning (same data, no copying) worked or not on this pair of drives.
    clone_ok: bool,
    range_ok: bool,
}

impl<'a> DataCopier<'a> {
    pub fn new(ctl: &'a Ctl) -> Self {
        DataCopier { ctl, clone_ok: true, range_ok: true }
    }

    /// A regular file, into the new name `tmp`, with its permissions, notes and times.
    pub fn file(&mut self, src: (&Dir, &OsStr, &Path), dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        self.data(src, dir, tmp, to)
    }

    pub fn link(&mut self, src: (&Dir, &OsStr, &Path), dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        let target = readlink_at(src.0, src.1).map_err(e_at(src.2))?;
        rfs::symlinkat(&target, dir, tmp).map_err(|e| match e {
            Errno::PERM | Errno::NOTSUP | Errno::NOSYS => Error::new(Kind::Unsupported, "This drive can't hold links").at(to),
            e => Error::from(e).at(to),
        })
    }

    pub fn pipe(&mut self, m: &Meta, dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        rfs::mknodat(dir, tmp, FileType::Fifo, Mode::from_raw_mode(m.mode & 0o777), 0).map_err(e_at(to))
    }

    fn data(&mut self, src: (&Dir, &OsStr, &Path), dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        // NONBLOCK: if the file was swapped for a pipe, opening must not hang.
        let from = rfs::openat(src.0, src.1, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()).map_err(e_at(src.2))?;
        let now = Meta::from(rfs::fstat(&from).map_err(e_at(src.2))?);
        if now.kind != FileKind::File {
            return Err(Error::invalid("It changed while it was being copied").at(src.2));
        }
        let into = rfs::openat(dir, tmp, NEW_FILE, Mode::RUSR | Mode::WUSR).map_err(e_at(to))?;
        if self.clone_ok && now.size > 0 {
            match rfs::ioctl_ficlone(&into, &from) {
                Ok(()) => {
                    self.ctl.add_bytes(now.size);
                    return keep(&from, &into, &now);
                }
                Err(_) => self.clone_ok = false,
            }
        }
        let _ = rfs::fadvise(&from, 0, None, rfs::Advice::Sequential);
        let sparse = now.disk < now.size && now.size > 1 << 20;
        if sparse {
            // Holes stay holes: a 100 GB virtual disk using 5 GB copies as 5 GB.
            rfs::ftruncate(&into, now.size).map_err(e_at(to))?;
            let mut pos = 0;
            while pos < now.size {
                let start = match rfs::seek(&from, SeekFrom::Data(pos)) {
                    Ok(s) => s,
                    Err(Errno::NXIO) => now.size,
                    Err(_) => pos,
                };
                let end = if start < now.size { rfs::seek(&from, SeekFrom::Hole(start)).unwrap_or(now.size).clamp(start, now.size) } else { now.size };
                self.ctl.add_bytes(start.min(now.size) - pos);
                self.range(&from, &into, start, Some(end), src.2, to)?;
                pos = end.max(start).max(pos + 1);
            }
        } else {
            // To the real end, not the size seen before: a growing file is copied as far as it goes.
            self.range(&from, &into, 0, None, src.2, to)?;
        }
        keep(&from, &into, &now)
    }

    fn range(&mut self, from: &OwnedFd, into: &OwnedFd, start: u64, end: Option<u64>, sp: &Path, dp: &Path) -> Result<()> {
        let mut pos = start;
        let left = |pos: u64| end.map_or(CHUNK, |e| (e.saturating_sub(pos)).min(CHUNK as u64) as usize);
        while self.range_ok && left(pos) > 0 {
            self.ctl.check()?;
            let (mut a, mut b) = (pos, pos);
            match rfs::copy_file_range(from, Some(&mut a), into, Some(&mut b), left(pos)) {
                // Some file systems (/proc) say "nothing" for files that do have content: let plain reading decide.
                Ok(0) => break,
                Ok(n) => {
                    pos += n as u64;
                    self.ctl.add_bytes(n as u64);
                }
                Err(Errno::INTR) => {}
                Err(e @ (Errno::NOSPC | Errno::DQUOT | Errno::FBIG)) => return Err(Error::from(e).at(dp)),
                Err(_) => self.range_ok = false,
            }
        }
        let mut buf = Vec::new();
        while left(pos) > 0 {
            self.ctl.check()?;
            if buf.is_empty() {
                buf = vec![0u8; 1 << 20];
            }
            let want = left(pos).min(buf.len());
            let n = match rustix::io::pread(from, &mut buf[..want], pos) {
                Err(Errno::INTR) => continue,
                r => r.map_err(e_at(sp))?,
            };
            if n == 0 {
                break;
            }
            let mut done = 0;
            while done < n {
                match rustix::io::pwrite(into, &buf[done..n], pos + done as u64) {
                    Err(Errno::INTR) => continue,
                    r => done += r.map_err(e_at(dp))?,
                }
            }
            pos += n as u64;
            self.ctl.add_bytes(n as u64);
        }
        Ok(())
    }
}

/// Gives a copied folder the original's permissions, notes and times. Best effort: some drives keep none of them.
pub fn finish_folder(from: &Dir, into: &Dir, m: &Meta) {
    copy_attributes(from, into);
    let _ = rfs::fchmod(into, Mode::from_raw_mode(m.mode & 0o1777));
    let _ = rfs::futimens(into, &times(m));
}

fn times(m: &Meta) -> Timestamps {
    let t = |s: i64, ns: i64| Timespec { tv_sec: s, tv_nsec: ns as _ };
    Timestamps { last_access: t(m.atime, m.atime_ns), last_modification: t(m.mtime, m.mtime_ns) }
}

/// Permissions (never the set-user-ID bits: those must not travel with a copy), notes and times.
fn keep(from: &OwnedFd, into: &OwnedFd, m: &Meta) -> Result<()> {
    copy_attributes(from, into);
    let _ = rfs::fchmod(into, Mode::from_raw_mode(m.mode & 0o777));
    let _ = rfs::futimens(into, &times(m));
    Ok(())
}

/// Extended attributes (tags, comments, where a download came from) and access lists.
fn copy_attributes(from: &OwnedFd, into: &OwnedFd) {
    let mut list = vec![0u8; 64 << 10];
    let Ok(n) = rfs::flistxattr(from, &mut list) else { return };
    let mut value = vec![0u8; 64 << 10];
    for name in list[..n].split(|b| *b == 0).filter(|n| n.starts_with(b"user.") || *n == b"system.posix_acl_access" || *n == b"system.posix_acl_default") {
        let name = OsStr::new(std::str::from_utf8(name).unwrap_or(""));
        if let Ok(len) = rfs::fgetxattr(from, name, &mut value) {
            let _ = rfs::fsetxattr(into, name, &value[..len], XattrFlags::empty());
        }
    }
}
