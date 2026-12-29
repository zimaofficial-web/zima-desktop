//! Windows: the same functions over Win32. A folder is held open without letting others rename or delete it, so the
//! paths used below it can't be redirected while a job runs. Every path goes in its `\\?\` form: long paths work, and
//! names such as `aux` or `x.` mean the file and not a device.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::core::BOOL;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
use windows_sys::Win32::System::Time::{SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};

use super::{Entry, FileKind, Local, Meta};
use crate::error::{Error, Kind, Result};
use crate::job::Ctl;

/// A Win32 error number; the ones the engine decides on are folded together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Errno(pub u32);
pub type SysResult<T> = std::result::Result<T, Errno>;

impl Errno {
    pub const NOENT: Errno = Errno(ERROR_FILE_NOT_FOUND);
    pub const EXIST: Errno = Errno(ERROR_ALREADY_EXISTS);
    pub const XDEV: Errno = Errno(ERROR_NOT_SAME_DEVICE);
    /// "Your account may not do this kind of thing at all": links without Developer Mode, hard links to folders.
    pub const PERM: Errno = Errno(ERROR_PRIVILEGE_NOT_HELD);
    pub const INVAL: Errno = Errno(ERROR_INVALID_NAME);
    pub const LOOP: Errno = Errno(ERROR_STOPPED_ON_SYMLINK);
    pub const NOTDIR: Errno = Errno(ERROR_DIRECTORY);
    pub const ISDIR: Errno = Errno(ERROR_DIRECTORY_NOT_SUPPORTED);

    pub fn of(code: u32) -> Errno {
        Errno(match code {
            ERROR_PATH_NOT_FOUND => ERROR_FILE_NOT_FOUND,
            ERROR_FILE_EXISTS => ERROR_ALREADY_EXISTS,
            c => c,
        })
    }
    fn last() -> Errno {
        Errno::of(unsafe { GetLastError() })
    }
    fn in_use(self) -> bool {
        matches!(self.0, ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    }
}

fn check(ok: BOOL) -> SysResult<()> {
    if ok != 0 { Ok(()) } else { Err(Errno::last()) }
}

/// The `\\?\` form, NUL-terminated.
pub fn wide(p: &Path) -> SysResult<Vec<u16>> {
    const SEP: u16 = b'\\' as u16;
    let mut raw: Vec<u16> = p.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { SEP } else { c }).collect();
    if raw.contains(&0) {
        return Err(Errno::INVAL);
    }
    let start = |t: &str| raw.starts_with(&t.encode_utf16().collect::<Vec<_>>());
    let mut out: Vec<u16> = if start(r"\\?\") || start(r"\\.\") {
        std::mem::take(&mut raw)
    } else if start(r"\\") {
        r"\\?\UNC\".encode_utf16().chain(raw[2..].iter().copied()).collect()
    } else {
        r"\\?\".encode_utf16().chain(raw.iter().copied()).collect()
    };
    out.push(0);
    Ok(out)
}

/// `\\?\C:\x` -> `C:\x`, `\\?\UNC\server\share` -> `\\server\share`.
pub fn plain(p: &Path) -> PathBuf {
    let w: Vec<u16> = p.as_os_str().encode_wide().collect();
    let strip = |t: &str| w.strip_prefix(t.encode_utf16().collect::<Vec<_>>().as_slice()).map(<[u16]>::to_vec);
    if let Some(rest) = strip(r"\\?\UNC\") {
        return PathBuf::from(OsString::from_wide(&r"\\".encode_utf16().chain(rest).collect::<Vec<_>>()));
    }
    strip(r"\\?\").map_or_else(|| p.to_path_buf(), |r| PathBuf::from(OsString::from_wide(&r)))
}

const ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const HELD: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
const SELF: u32 = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;

pub(crate) fn open(path: &Path, access: u32, share: u32, how: u32, flags: u32) -> SysResult<OwnedHandle> {
    let w = wide(path)?;
    let h = unsafe { CreateFileW(w.as_ptr(), access, share, null(), how, flags, null_mut()) };
    if h == INVALID_HANDLE_VALUE { Err(Errno::last()) } else { Ok(unsafe { OwnedHandle::from_raw_handle(h) }) }
}

/// Virus scanners and the search indexer hold new files for a moment: a short wait beats an error.
fn patient<T>(mut f: impl FnMut() -> SysResult<T>) -> SysResult<T> {
    for wait in [15, 30, 60, 120] {
        match f() {
            Err(e) if e.in_use() => std::thread::sleep(Duration::from_millis(wait)),
            r => return r,
        }
    }
    f()
}

fn info<T>(h: &OwnedHandle, class: FILE_INFO_BY_HANDLE_CLASS) -> SysResult<T> {
    let mut t: T = unsafe { std::mem::zeroed() };
    check(unsafe { GetFileInformationByHandleEx(h.as_raw_handle(), class, (&raw mut t).cast(), size_of::<T>() as u32) })?;
    Ok(t)
}

// ------------------------------------------------------------------------------------------------------- details

/// 100 ns steps since 1601 -> seconds since 1970, and the rest in nanoseconds.
fn unix(t: i64) -> (i64, i64) {
    if t <= 0 {
        return (0, 0);
    }
    let t = t - 116_444_736_000_000_000;
    (t.div_euclid(10_000_000), t.rem_euclid(10_000_000) * 100)
}
fn ticks(secs: i64, ns: i64) -> i64 {
    secs.saturating_mul(10_000_000).saturating_add(ns / 100).saturating_add(116_444_736_000_000_000)
}
fn join(t: FILETIME) -> i64 {
    ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as i64
}
fn split(t: i64) -> FILETIME {
    FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }
}

/// Only real links are links: OneDrive files, deduplicated and compressed ones are "reparse points" too.
fn kind_of(attributes: u32, tag: u32) -> FileKind {
    const NAME_SURROGATE: u32 = 0x2000_0000;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && tag & NAME_SURROGATE != 0 {
        FileKind::Link
    } else if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        FileKind::Folder
    } else {
        FileKind::File
    }
}

/// ReFS uses 128-bit numbers; folded to 64 they still tell files apart.
fn fold_id(id: [u8; 16]) -> u64 {
    let (a, b) = id.split_at(8);
    let n = |x: &[u8]| u64::from_le_bytes(x.try_into().unwrap_or_default());
    n(a) ^ n(b).rotate_left(23).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn tag(h: &OwnedHandle, attributes: u32) -> u32 {
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return 0;
    }
    info::<FILE_ATTRIBUTE_TAG_INFO>(h, FileAttributeTagInfo).map_or(0, |t| t.ReparseTag)
}

fn meta_from(h: &OwnedHandle) -> SysResult<Meta> {
    let mut b: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    check(unsafe { GetFileInformationByHandle(h.as_raw_handle(), &mut b) })?;
    let size = (b.nFileSizeHigh as u64) << 32 | b.nFileSizeLow as u64;
    let disk = if b.dwFileAttributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0 {
        info::<FILE_COMPRESSION_INFO>(h, FileCompressionInfo).map_or(size, |c| c.CompressedFileSize as u64)
    } else {
        info::<FILE_STANDARD_INFO>(h, FileStandardInfo).map_or(size, |s| s.AllocationSize as u64)
    };
    let (dev, ino) = match info::<FILE_ID_INFO>(h, FileIdInfo) {
        Ok(i) => (i.VolumeSerialNumber, fold_id(i.FileId.Identifier)),
        Err(_) => (b.dwVolumeSerialNumber as u64, (b.nFileIndexHigh as u64) << 32 | b.nFileIndexLow as u64),
    };
    let kind = kind_of(b.dwFileAttributes, tag(h, b.dwFileAttributes));
    let ((mtime, mtime_ns), (atime, atime_ns)) = (unix(join(b.ftLastWriteTime)), unix(join(b.ftLastAccessTime)));
    Ok(Meta { kind, size: if kind == FileKind::File { size } else { 0 }, disk, mtime, mtime_ns, atime, atime_ns, mode: b.dwFileAttributes, uid: 0, gid: 0, links: b.nNumberOfLinks as u64, dev, ino })
}

/// What the folder says about a file nobody may open (the page file).
fn found(path: &Path) -> SysResult<WIN32_FIND_DATAW> {
    if path.file_name().is_none_or(|n| n.encode_wide().any(|c| c == b'*' as u16 || c == b'?' as u16)) {
        return Err(Errno::INVAL);
    }
    let w = wide(path)?;
    let mut d: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    let h = unsafe { FindFirstFileW(w.as_ptr(), &mut d) };
    if h == INVALID_HANDLE_VALUE {
        return Err(Errno::last());
    }
    unsafe { FindClose(h) };
    Ok(d)
}

fn look(path: &Path, flags: u32) -> SysResult<Meta> {
    match open(path, FILE_READ_ATTRIBUTES, ALL, OPEN_EXISTING, flags) {
        Ok(h) => meta_from(&h),
        Err(e) if e.0 == ERROR_ACCESS_DENIED || e.in_use() => {
            let d = found(path).map_err(|_| e)?;
            let kind = kind_of(d.dwFileAttributes, d.dwReserved0);
            if kind == FileKind::Link && flags & FILE_FLAG_OPEN_REPARSE_POINT == 0 {
                return Err(e);
            }
            let size = (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64;
            let ((mtime, mtime_ns), (atime, atime_ns)) = (unix(join(d.ftLastWriteTime)), unix(join(d.ftLastAccessTime)));
            let dev = path.parent().and_then(|p| look(p, FILE_FLAG_BACKUP_SEMANTICS).ok()).map_or(0, |m| m.dev);
            Ok(Meta { kind, size, disk: size, mtime, mtime_ns, atime, atime_ns, mode: d.dwFileAttributes, uid: 0, gid: 0, links: 0, dev, ino: 0 })
        }
        Err(e) => Err(e),
    }
}

pub fn created(path: &Path) -> Option<i64> {
    let h = open(path, FILE_READ_ATTRIBUTES, ALL, OPEN_EXISTING, SELF).ok()?;
    let b: FILE_BASIC_INFO = info(&h, FileBasicInfo).ok()?;
    Some(unix(b.CreationTime).0).filter(|t| *t > 0)
}

pub fn lstat(path: &Path) -> Result<Meta> {
    look(path, SELF).map_err(|e| Error::from(e).at(path))
}
pub fn stat(path: &Path) -> Result<Meta> {
    look(path, FILE_FLAG_BACKUP_SEMANTICS).map_err(|e| Error::from(e).at(path))
}
/// May this person delete it? Opening it for that asks Windows the very question, and changes nothing.
pub fn may_delete(path: &Path) -> Result<()> {
    open(path, DELETE | FILE_READ_ATTRIBUTES, ALL, OPEN_EXISTING, SELF).map(drop).map_err(|e| Error::from(e).at(path))
}

// ------------------------------------------------------------------------------------------------------- folders

/// An open folder, and where it really is.
#[derive(Debug)]
pub struct Dir {
    h: OwnedHandle,
    path: PathBuf,
}

impl Dir {
    fn at(&self, name: &OsStr) -> PathBuf {
        // A name with a separator would leave the folder: never joined, so it just isn't found.
        if name.encode_wide().any(|c| c == b'\\' as u16 || c == b'/' as u16 || c == b':' as u16) || name == ".." {
            return PathBuf::from("\0");
        }
        self.path.join(name)
    }
}

fn final_path(h: &OwnedHandle) -> Option<PathBuf> {
    let mut b = vec![0u16; 1024];
    loop {
        let n = unsafe { GetFinalPathNameByHandleW(h.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) } as usize;
        if n == 0 {
            return None;
        }
        if n < b.len() {
            return Some(PathBuf::from(OsString::from_wide(&b[..n])));
        }
        b.resize(n + 1, 0);
    }
}

const LIST: u32 = FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES;

fn open_folder(path: &Path, share: u32) -> SysResult<Dir> {
    let h = patient(|| open(path, LIST, share, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS))?;
    if meta_from(&h)?.mode & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(Errno::NOTDIR);
    }
    let path = final_path(&h).unwrap_or_else(|| path.to_path_buf());
    Ok(Dir { h, path })
}

/// A folder the person navigated to: links in its path are followed, as everywhere on Windows. While it is held,
/// nobody can rename or remove it.
pub fn open_dir(path: &Path) -> Result<Dir> {
    open_folder(path, HELD).map_err(|e| Error::from(e).at(path))
}

/// The same, for looking only: other programs may rename or delete the folder meanwhile.
pub fn view_dir(path: &Path) -> Result<Dir> {
    open_folder(path, ALL).map_err(|e| Error::from(e).at(path))
}

/// A folder found while walking: refuses a link that took its place.
pub fn open_dir_at(dir: &Dir, name: &OsStr) -> SysResult<Dir> {
    let path = dir.at(name);
    let h = patient(|| open(&path, LIST, HELD, OPEN_EXISTING, SELF))?;
    let m = meta_from(&h)?;
    match m.kind {
        FileKind::Folder => {}
        FileKind::Link => return Err(Errno::LOOP),
        _ => return Err(Errno::NOTDIR),
    }
    if m.mode & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        // A OneDrive folder: opened again so its own driver fills it in. `h` keeps it in place meanwhile.
        let h2 = open(&path, LIST, HELD, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS)?;
        return Ok(Dir { h: h2, path });
    }
    Ok(Dir { h, path })
}

/// The folder holding `path`, and its last name.
pub fn parent_of(path: &Path) -> Result<(Dir, OsString)> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Error::invalid("This is the top of the drive").at(path));
    };
    Ok((open_dir(parent)?, name.to_os_string()))
}

pub fn dup(dir: &Dir) -> SysResult<Dir> {
    let h = dir.h.try_clone().map_err(|e| Errno::of(e.raw_os_error().unwrap_or(0) as u32))?;
    Ok(Dir { h, path: dir.path.clone() })
}
pub fn meta_of(dir: &Dir) -> SysResult<Meta> {
    meta_from(&dir.h)
}
pub fn lstat_at(dir: &Dir, name: &OsStr) -> SysResult<Meta> {
    look(&dir.at(name), SELF)
}
pub fn stat_at(dir: &Dir, name: &OsStr) -> SysResult<Meta> {
    look(&dir.at(name), FILE_FLAG_BACKUP_SEMANTICS)
}

pub fn is_hidden(_: &[u8], m: &Meta) -> bool {
    m.mode & FILE_ATTRIBUTE_HIDDEN != 0
}

/// Calls `each` with every item in the folder (without `.` and `..`), details included. `each` returns false to stop.
pub fn read_names(dir: &Dir, mut each: impl FnMut(Entry) -> bool) -> SysResult<()> {
    // The richest form a drive offers: with 128-bit numbers, with 64-bit ones, or with none.
    const FORMS: [(FILE_INFO_BY_HANDLE_CLASS, FILE_INFO_BY_HANDLE_CLASS); 3] =
        [(FileIdExtdDirectoryRestartInfo, FileIdExtdDirectoryInfo), (FileIdBothDirectoryRestartInfo, FileIdBothDirectoryInfo), (FileFullDirectoryRestartInfo, FileFullDirectoryInfo)];
    let dev = meta_from(&dir.h).map_or(0, |m| m.dev);
    // u64s: the records are 8-byte aligned.
    let mut buf = vec![0u64; 32 << 10];
    let bytes = (buf.len() * 8) as u32;
    let mut form = 0;
    let mut first = true;
    loop {
        let class = if first { FORMS[form].0 } else { FORMS[form].1 };
        if unsafe { GetFileInformationByHandleEx(dir.h.as_raw_handle(), class, buf.as_mut_ptr().cast(), bytes) } == 0 {
            match Errno::last() {
                Errno(ERROR_NO_MORE_FILES) => return Ok(()),
                Errno::NOENT if first => return Ok(()),
                Errno(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_LEVEL | ERROR_INVALID_FUNCTION) if first && form < 2 => {
                    form += 1;
                    continue;
                }
                e => return Err(e),
            }
        }
        first = false;
        let mut at = buf.as_ptr().cast::<u8>();
        loop {
            // The three records start alike.
            let d = unsafe { &*at.cast::<FILE_FULL_DIR_INFO>() };
            let (name, ino, tag) = unsafe {
                match form {
                    0 => {
                        let d = &*at.cast::<FILE_ID_EXTD_DIR_INFO>();
                        ((&raw const d.FileName).cast::<u16>(), fold_id(d.FileId.Identifier), d.ReparsePointTag)
                    }
                    1 => {
                        let d = &*at.cast::<FILE_ID_BOTH_DIR_INFO>();
                        ((&raw const d.FileName).cast::<u16>(), d.FileId as u64, d.EaSize)
                    }
                    _ => ((&raw const d.FileName).cast::<u16>(), 0, d.EaSize),
                }
            };
            let name = unsafe { std::slice::from_raw_parts(name, d.FileNameLength as usize / 2) };
            if name != [b'.' as u16] && name != [b'.' as u16; 2] {
                let os = OsString::from_wide(name);
                let kind = kind_of(d.FileAttributes, tag);
                let ((mtime, mtime_ns), (atime, atime_ns)) = (unix(d.LastWriteTime), unix(d.LastAccessTime));
                let size = if kind == FileKind::File { d.EndOfFile as u64 } else { 0 };
                let meta = Meta { kind, size, disk: d.AllocationSize as u64, mtime, mtime_ns, atime, atime_ns, mode: d.FileAttributes, uid: 0, gid: 0, links: 0, dev, ino };
                if !each(Entry { name: crate::paths::bytes(&os), kind, hidden: d.FileAttributes & FILE_ATTRIBUTE_HIDDEN != 0, meta: Some(meta) }) {
                    return Ok(());
                }
            }
            if d.NextEntryOffset == 0 {
                break;
            }
            at = unsafe { at.add(d.NextEntryOffset as usize) };
        }
    }
}

/// The path with every link in its *parent* resolved. The last name stays the item's own (which may be a link), in the
/// spelling the drive has: `PROGRA~1` must not pass for something else than `Program Files`.
pub fn resolve_parent(path: &Path) -> PathBuf {
    let (Some(p), Some(n)) = (path.parent(), path.file_name()) else { return path.to_path_buf() };
    let parent = crate::paths::real(p).unwrap_or_else(|_| p.to_path_buf());
    let own = found(&parent.join(n)).ok().map(|d| {
        let len = d.cFileName.iter().position(|c| *c == 0).unwrap_or(d.cFileName.len());
        OsString::from_wide(&d.cFileName[..len])
    });
    parent.join(own.as_deref().unwrap_or(n))
}

pub fn free_space(dir: &Dir) -> Option<u64> {
    let mut w = wide(&dir.path).ok()?;
    if w.get(w.len().wrapping_sub(2)) != Some(&(b'\\' as u16)) {
        w.insert(w.len() - 1, b'\\' as u16);
    }
    let mut free = 0;
    check(unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, null_mut(), null_mut()) }).ok().map(|_| free)
}

/// May this person add files here? The drive is asked, not the permission list: groups and policies count too.
pub fn can_write(dir: &Dir) -> bool {
    open(&dir.path, FILE_ADD_FILE, ALL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS).is_ok()
}

/// Windows writes to removable drives at once unless someone turned that off, and flushing a whole drive needs an
/// administrator: there is nothing to do here.
pub fn sync(_: &Dir) -> SysResult<()> {
    Ok(())
}

// ------------------------------------------------------------------------------------------- making and removing

pub fn mkdir(dir: &Dir, name: &OsStr, _private: bool) -> SysResult<()> {
    let w = wide(&dir.at(name))?;
    check(unsafe { CreateDirectoryW(w.as_ptr(), null()) })
}
/// A new, empty file; an existing one is an error, whatever it is.
pub fn create_file(dir: &Dir, name: &OsStr, _private: bool) -> SysResult<File> {
    open(&dir.at(name), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, CREATE_NEW, FILE_ATTRIBUTE_NORMAL).map(File::from)
}
/// For reading, never through a link.
pub fn open_file_at(dir: &Dir, name: &OsStr) -> SysResult<File> {
    let path = dir.at(name);
    let h = patient(|| open(&path, GENERIC_READ, ALL, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN))?;
    let m = meta_from(&h)?;
    if m.kind == FileKind::Link {
        return Err(Errno::LOOP);
    }
    if m.mode & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return Ok(File::from(h));
    }
    // Kept online, compressed by the system or deduplicated: its driver supplies the content. Same file, or nothing.
    let again = open(&path, GENERIC_READ, ALL, OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN)?;
    if !meta_from(&again)?.same_file(&m) {
        return Err(Errno::LOOP);
    }
    Ok(File::from(again))
}
/// For reading, following links: the person chose this file.
pub fn open_file(path: &Path) -> SysResult<File> {
    let h = patient(|| open(path, GENERIC_READ, ALL, OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN))?;
    // Another computer's pipe can look like a file; waiting on it would hang.
    if unsafe { GetFileType(h.as_raw_handle()) } != FILE_TYPE_DISK {
        return Err(Errno::INVAL);
    }
    Ok(File::from(h))
}
/// A new file for Zima Files' own data. It lies in the person's profile, which only they (and administrators) may read.
pub fn private_file(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)
}
pub fn make_private(_: &Path) {}

pub fn set_attributes(path: &Path, a: u32) -> SysResult<()> {
    let w = wide(path)?;
    // 0 would mean "leave as is".
    check(unsafe { SetFileAttributesW(w.as_ptr(), if a == 0 { FILE_ATTRIBUTE_NORMAL } else { a }) })
}

fn remove(path: &Path, folder: bool) -> SysResult<()> {
    let h = patient(|| open(path, DELETE | FILE_READ_ATTRIBUTES, ALL, OPEN_EXISTING, SELF))?;
    let m = meta_from(&h)?;
    match (folder, m.kind == FileKind::Folder) {
        (true, false) => return Err(Errno::NOTDIR),
        (false, true) => return Err(Errno::ISDIR),
        _ => {}
    }
    // Gone at once even if a viewer still has it open, "read-only" or not: the person has already said yes.
    let now = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE };
    let r = check(unsafe { SetFileInformationByHandle(h.as_raw_handle(), FileDispositionInfoEx, (&raw const now).cast(), size_of_val(&now) as u32) });
    match r {
        Err(Errno(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION | ERROR_INVALID_LEVEL)) => {}
        r => return r,
    }
    // FAT, network drives and older Windows: the plain way.
    if m.mode & FILE_ATTRIBUTE_READONLY != 0 {
        set_attributes(path, m.mode & 0xFFFF & !FILE_ATTRIBUTE_READONLY & !FILE_ATTRIBUTE_DIRECTORY & !FILE_ATTRIBUTE_REPARSE_POINT)?;
    }
    let old = FILE_DISPOSITION_INFO { DeleteFile: true };
    check(unsafe { SetFileInformationByHandle(h.as_raw_handle(), FileDispositionInfo, (&raw const old).cast(), size_of_val(&old) as u32) })
}

pub fn unlink(dir: &Dir, name: &OsStr) -> SysResult<()> {
    remove(&dir.at(name), false)
}
/// Only ever an empty folder: Windows itself refuses the others.
pub fn rmdir(dir: &Dir, name: &OsStr) -> SysResult<()> {
    let p = dir.at(name);
    match remove(&p, true) {
        Err(Errno(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)) => {
            crate::watch::let_go(&p);
            remove(&p, true)
        }
        r => r,
    }
}

fn rename(a: &Path, b: &Path, flags: u32) -> SysResult<()> {
    let (wa, wb) = (wide(a)?, wide(b)?);
    let go = || patient(|| check(unsafe { MoveFileExW(wa.as_ptr(), wb.as_ptr(), flags) }));
    match go() {
        // A folder can't be renamed while anything inside is open, our own watching included.
        Err(Errno(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)) if crate::watch::let_go(a) => go(),
        r => r,
    }
}
/// Moves without ever replacing something, and never by copying to another drive.
pub fn rename_new(from: &Dir, a: &OsStr, to: &Dir, b: &OsStr) -> SysResult<()> {
    rename(&from.at(a), &to.at(b), 0)
}
pub fn rename_over(from: &Dir, a: &OsStr, to: &Dir, b: &OsStr) -> SysResult<()> {
    let (pa, pb) = (from.at(a), to.at(b));
    match rename(&pa, &pb, MOVEFILE_REPLACE_EXISTING) {
        Err(Errno(ERROR_ACCESS_DENIED)) => {
            // "Read-only" protects from slips; the person was asked about exactly this file.
            let m = look(&pb, SELF)?;
            if m.mode & FILE_ATTRIBUTE_READONLY == 0 {
                return Err(Errno(ERROR_ACCESS_DENIED));
            }
            set_attributes(&pb, FILE_ATTRIBUTE_NORMAL)?;
            rename(&pa, &pb, MOVEFILE_REPLACE_EXISTING).inspect_err(|_| {
                let _ = set_attributes(&pb, m.mode & 0x7F);
            })
        }
        r => r,
    }
}

// --------------------------------------------------------------------------------------------------------- links

fn symbolic(target: &Path, link: &Path, folder: bool) -> SysResult<()> {
    // The target is stored as written, relative or not; only its separators must be Windows' own.
    let t: Vec<u16> = target.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).chain([0]).collect();
    let w = wide(link)?;
    let flags = SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE | if folder { SYMBOLIC_LINK_FLAG_DIRECTORY } else { 0 };
    if unsafe { CreateSymbolicLinkW(w.as_ptr(), t.as_ptr(), flags) } { Ok(()) } else { Err(Errno::last()) }
}

pub fn symlink(target: &Path, dir: &Dir, name: &OsStr) -> SysResult<()> {
    let folder = stat(&dir.path.join(target)).is_ok_and(|m| m.is_dir());
    symbolic(target, &dir.at(name), folder)
}

/// A link the person asked for. Without Developer Mode Windows allows no symbolic links, but a folder on this computer
/// can still have a junction, which does the same job.
pub fn make_link(target: &Path, dir: &Dir, name: &OsStr) -> SysResult<()> {
    match symlink(target, dir, name) {
        Err(Errno::PERM) if stat(target).is_ok_and(|m| m.is_dir()) && !plain(target).as_os_str().to_string_lossy().starts_with(r"\\") => {
            let shown: Vec<u16> = plain(target).as_os_str().encode_wide().collect();
            let real: Vec<u16> = r"\??\".encode_utf16().chain(shown.iter().copied()).collect();
            let (a, b) = (real.len() * 2, shown.len() * 2);
            let mut r: Vec<u8> = Vec::new();
            r.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
            // Length of what follows the first 8 bytes; then where the two names start and end.
            for v in [(8 + a + 2 + b + 2) as u16, 0, 0, a as u16, (a + 2) as u16, b as u16] {
                r.extend_from_slice(&v.to_le_bytes());
            }
            for c in real.iter().chain(&[0]).chain(&shown).chain(&[0]) {
                r.extend_from_slice(&c.to_le_bytes());
            }
            junction(&r, &dir.at(name))
        }
        r => r,
    }
}

/// Makes a new folder a junction with this content, or leaves nothing behind.
fn junction(content: &[u8], at: &Path) -> SysResult<()> {
    let w = wide(at)?;
    check(unsafe { CreateDirectoryW(w.as_ptr(), null()) })?;
    let r = open(at, GENERIC_WRITE, HELD, OPEN_EXISTING, SELF).and_then(|h| {
        let mut n = 0;
        check(unsafe { DeviceIoControl(h.as_raw_handle(), FSCTL_SET_REPARSE_POINT, content.as_ptr().cast(), content.len() as u32, null_mut(), 0, &mut n, null_mut()) })
    });
    r.inspect_err(|_| {
        let _ = remove(at, true);
    })
}

fn reparse(path: &Path) -> SysResult<Vec<u8>> {
    let h = open(path, FILE_READ_ATTRIBUTES, ALL, OPEN_EXISTING, SELF)?;
    let mut b = vec![0u8; 16 << 10];
    let mut n = 0;
    check(unsafe { DeviceIoControl(h.as_raw_handle(), FSCTL_GET_REPARSE_POINT, null(), 0, b.as_mut_ptr().cast(), b.len() as u32, &mut n, null_mut()) })?;
    b.truncate(n as usize);
    Ok(b)
}

pub fn readlink(path: &Path) -> SysResult<OsString> {
    let p = std::fs::read_link(plain(path)).map_err(|e| Errno::of(e.raw_os_error().unwrap_or(ERROR_INVALID_FUNCTION as i32) as u32))?;
    Ok(plain(&p).into_os_string())
}
pub fn readlink_at(dir: &Dir, name: &OsStr) -> SysResult<OsString> {
    readlink(&dir.at(name))
}

pub fn hard_link(from: &Dir, a: &OsStr, to: &Dir, b: &OsStr) -> SysResult<()> {
    hard_link_path(&from.at(a), to, b)
}
pub fn hard_link_path(from: &Path, to: &Dir, b: &OsStr) -> SysResult<()> {
    if look(from, SELF)?.is_dir() {
        return Err(Errno::PERM);
    }
    let (new, old) = (wide(&to.at(b))?, wide(from)?);
    check(unsafe { CreateHardLinkW(new.as_ptr(), old.as_ptr(), null()) })
}

// --------------------------------------------------------------------------------------------- times and odds and ends

/// Something whose date can be set.
pub trait Timed {
    fn put(&self, access: i64, write: i64);
}
fn put_times(h: &OwnedHandle, access: i64, write: i64) {
    let (a, w) = (split(access), split(write));
    unsafe { SetFileTime(h.as_raw_handle(), null(), &a, &w) };
}
impl Timed for &File {
    fn put(&self, a: i64, w: i64) {
        let (a, w) = (split(a), split(w));
        unsafe { SetFileTime(self.as_raw_handle(), null(), &a, &w) };
    }
}
impl Timed for &Dir {
    fn put(&self, a: i64, w: i64) {
        if let Ok(h) = open(&self.path, FILE_WRITE_ATTRIBUTES, ALL, OPEN_EXISTING, SELF) {
            put_times(&h, a, w);
        }
    }
}
pub fn set_mtime(f: impl Timed, mtime: i64) {
    let t = ticks(mtime, 0);
    f.put(t, t);
}
/// Permission bits from an archive mean nothing here: new files inherit those of their folder.
pub fn set_mode<T>(_: T, _: u32) {}

pub fn portable_mode(m: &Meta) -> u32 {
    let w = if m.mode & FILE_ATTRIBUTE_READONLY != 0 && !m.is_dir() { 0o222 } else { 0 };
    (if m.is_dir() { 0o755 } else { 0o644 }) & !w
}
/// The content is kept online and reading it would download it (OneDrive).
pub fn is_away(m: &Meta) -> bool {
    m.mode & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}
pub fn read_at(f: &File, b: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, b, at)
}

/// Where a download came from, as Windows notes it beside the content. Files taken out of an archive get the archive's
/// note, so Windows still warns before running them.
pub fn origin_mark(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut s = path.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    let h = open(Path::new(&s), GENERIC_READ, ALL, OPEN_EXISTING, 0).ok()?;
    let mut b = Vec::new();
    File::from(h).take(4096).read_to_end(&mut b).ok()?;
    Some(b).filter(|b| !b.is_empty())
}
pub fn set_origin_mark(dir: &Dir, name: &OsStr, mark: &[u8]) {
    use std::io::Write;
    let mut s = dir.at(name).into_os_string();
    s.push(":Zone.Identifier");
    // FAT drives have no place for it.
    if let Ok(h) = open(Path::new(&s), GENERIC_WRITE, FILE_SHARE_READ, CREATE_ALWAYS, 0) {
        let _ = File::from(h).write_all(mark);
    }
}

pub fn local(t: i64) -> Local {
    let f = split(ticks(t, 0));
    let (mut u, mut l): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    unsafe {
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&f, &mut u);
        SystemTimeToTzSpecificLocalTime(null(), &u, &mut l);
    }
    Local { year: l.wYear.max(1601) as i32, month: l.wMonth.max(1) as u32, day: l.wDay.max(1) as u32, hour: l.wHour as u32, minute: l.wMinute as u32, second: l.wSecond.min(59) as u32 }
}
pub fn from_local(l: Local) -> i64 {
    let s = SYSTEMTIME { wYear: l.year as u16, wMonth: l.month as u16, wDayOfWeek: 0, wDay: l.day as u16, wHour: l.hour as u16, wMinute: l.minute as u16, wSecond: l.second as u16, wMilliseconds: 0 };
    let mut u: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut f = split(0);
    let ok = unsafe { TzSpecificLocalTimeToSystemTime(null(), &s, &mut u) != 0 && SystemTimeToFileTime(&u, &mut f) != 0 };
    if ok { unix(join(f)).0 } else { 0 }
}

/// Running with an administrator's powers ("Run as administrator").
pub fn elevated() -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut t: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let t = OwnedHandle::from_raw_handle(t);
        let (mut e, mut n) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0);
        GetTokenInformation(t.as_raw_handle(), TokenElevation, (&raw mut e).cast(), size_of_val(&e) as u32, &mut n) != 0 && e.TokenIsElevated != 0
    }
}

pub fn raise_file_limit() {}

/// Background work steps aside for everything else: lowest CPU, disk and memory priority, for this thread only.
pub fn lower_priority() {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

// ------------------------------------------------------------------------------------------------------- copying

fn e_at(path: &Path) -> impl Fn(Errno) -> Error + '_ {
    move |e| Error::from(e).at(path)
}

/// Copies content through Windows' own copy call: it keeps notes, attributes and dates, copies on the server when both
/// ends are there, and shares the data instead of copying it where the drive can.
pub struct DataCopier<'a> {
    ctl: &'a Ctl,
}

struct Progress<'a> {
    ctl: &'a Ctl,
    told: u64,
    stopped: bool,
}

unsafe extern "system" fn progress(_: i64, done: i64, _: i64, _: i64, _: u32, _: u32, _: HANDLE, _: HANDLE, data: *const c_void) -> u32 {
    let p = unsafe { &mut *data.cast_mut().cast::<Progress>() };
    let done = done.max(0) as u64;
    p.ctl.add_bytes(done.saturating_sub(p.told));
    p.told = p.told.max(done);
    // Also where "pause" waits.
    if p.ctl.check().is_err() {
        p.stopped = true;
        return PROGRESS_CANCEL;
    }
    PROGRESS_CONTINUE
}

impl<'a> DataCopier<'a> {
    pub fn new(ctl: &'a Ctl) -> Self {
        DataCopier { ctl }
    }

    pub fn file(&mut self, src: (&Dir, &OsStr, &Path), dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        let m = lstat_at(src.0, src.1).map_err(e_at(src.2))?;
        if m.kind != FileKind::File {
            return Err(Error::invalid("It changed while it was being copied").at(src.2));
        }
        let (a, b) = (wide(&src.0.at(src.1)).map_err(e_at(src.2))?, wide(&dir.at(tmp)).map_err(e_at(to))?);
        let mut p = Progress { ctl: self.ctl, told: 0, stopped: false };
        // COPY_SYMLINK: a link that takes the file's place now is copied as a link, not followed.
        let r = patient(|| {
            let mut stop = 0;
            check(unsafe { CopyFileExW(a.as_ptr(), b.as_ptr(), Some(progress), (&raw mut p).cast(), &mut stop, COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK) })
        });
        if p.stopped {
            return Err(Error::cancelled());
        }
        r.map_err(|e| {
            // One error for two files: say which.
            let about = if matches!(e.0, ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL | ERROR_WRITE_PROTECT | ERROR_FILE_TOO_LARGE) || open_file_at(src.0, src.1).is_ok() { to } else { src.2 };
            Error::from(e).at(about)
        })?;
        self.ctl.add_bytes(m.size.saturating_sub(p.told));
        Ok(())
    }

    pub fn link(&mut self, src: (&Dir, &OsStr, &Path), dir: &Dir, tmp: &OsStr, to: &Path) -> Result<()> {
        let from = src.0.at(src.1);
        let raw = reparse(&from).map_err(e_at(src.2))?;
        if raw.starts_with(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes()) {
            return junction(&raw, &dir.at(tmp)).map_err(e_at(to));
        }
        let folder = look(&from, SELF).map_err(e_at(src.2))?.mode & FILE_ATTRIBUTE_DIRECTORY != 0;
        let target = readlink(&from).map_err(e_at(src.2))?;
        symbolic(Path::new(&target), &dir.at(tmp), folder).map_err(e_at(to))
    }

    pub fn pipe(&mut self, _: &Meta, _: &Dir, _: &OsStr, to: &Path) -> Result<()> {
        Err(Error::new(Kind::Unsupported, "This can't be copied").at(to))
    }
}

/// Gives a copied folder the original's attributes (a custom icon needs them) and dates.
pub fn finish_folder(_: &Dir, into: &Dir, m: &Meta) {
    let keep = m.mode & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
    if keep != 0 {
        let _ = set_attributes(&into.path, keep);
    }
    into.put(ticks(m.atime, m.atime_ns), ticks(m.mtime, m.mtime_ns));
}
