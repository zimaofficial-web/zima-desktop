//! The only place that talks to the operating system about files. The engine above it is the same everywhere; each
//! system has its own file here with the same functions.
//!
//! Both keep one promise: work happens relative to an open folder (`Dir`), and a link that takes an item's place while
//! a job runs is never followed. Linux does it with `openat`-style calls. Windows refuses to rename or remove a folder
//! that is held open, so holding it does the same job.

use std::ffi::OsString;

use serde::Serialize;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum FileKind {
    File,
    Folder,
    /// A symbolic link, or a Windows junction.
    Link,
    Pipe,
    Socket,
    CharDevice,
    BlockDevice,
    /// The file system didn't say; look it up before relying on it.
    Unknown,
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
    /// Linux: permission bits. Windows: file attributes.
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// How many names the file has; 0 when that wasn't asked (a Windows folder listing doesn't say).
    pub links: u64,
    pub dev: u64,
    pub ino: u64,
}

impl Meta {
    pub fn is_dir(&self) -> bool {
        self.kind == FileKind::Folder
    }
    pub fn same_file(&self, o: &Meta) -> bool {
        self.dev == o.dev && self.ino == o.ino && self.ino != 0
    }
}

/// One item as the folder itself records it.
pub struct Entry<'a> {
    pub name: &'a [u8],
    pub kind: FileKind,
    pub hidden: bool,
    /// Windows hands these over with the name; Linux needs one more call per file.
    pub meta: Option<Meta>,
}

pub struct Listed {
    pub name: OsString,
    pub kind: FileKind,
    pub hidden: bool,
    pub meta: Option<Meta>,
}

/// Everything in the folder, with whatever details came for free.
pub fn entries(dir: &Dir) -> SysResult<Vec<Listed>> {
    let mut v = Vec::new();
    read_names(dir, |e| {
        v.push(Listed { name: crate::paths::name_from(e.name), kind: e.kind, hidden: e.hidden, meta: e.meta });
        true
    })?;
    Ok(v)
}

pub fn names(dir: &Dir) -> SysResult<Vec<(OsString, FileKind)>> {
    let mut v = Vec::new();
    read_names(dir, |e| {
        v.push((crate::paths::name_from(e.name), e.kind));
        true
    })?;
    Ok(v)
}

pub fn exists_at(dir: &Dir, name: &std::ffi::OsStr) -> SysResult<bool> {
    match lstat_at(dir, name) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn random_tag() -> String {
    let mut b = [0u8; 8];
    // Only uniqueness matters: the name is created exclusively.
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

/// For tests: a file's or folder's time, whatever kind it is.
#[doc(hidden)]
pub fn set_time_of(path: &std::path::Path, t: std::time::SystemTime) {
    let mut o = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Only the times; the second number lets a folder be opened at all.
        o.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(target_os = "linux")]
    o.read(true);
    o.open(path).and_then(|f| f.set_modified(t)).unwrap();
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A moment on this computer's clock.
#[derive(Debug, Clone, Copy)]
pub struct Local {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}
