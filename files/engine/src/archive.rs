//! ZIP, TAR (gzip, bzip2, xz, zstd) and 7z. Reading archives means reading files from strangers, so extraction
//! trusts nothing in them: no absolute paths, no `..`, no writing through a link the archive itself created, no
//! special permission bits, no devices, and a stop when the content would fill the drive.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use rustix::fs::{self as rfs, AtFlags, Mode, OFlags, Timespec, Timestamps};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};

use crate::checksum::open_file;
use crate::error::{Error, Kind, Result};
use crate::job::{Ctl, Outcome, Problem};
use crate::sys::{self, FileKind};
use crate::undo::Undo;
use crate::{paths, query};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    SevenZ,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub folder: bool,
}

impl Format {
    pub fn of(name: &OsStr) -> Option<Format> {
        let n = name.to_string_lossy().to_lowercase();
        let e = |x: &[&str]| x.iter().any(|x| n.ends_with(x));
        Some(if e(&[".zip", ".jar", ".war", ".apk"]) {
            Format::Zip
        } else if e(&[".tar.gz", ".tgz"]) {
            Format::TarGz
        } else if e(&[".tar.bz2", ".tbz2", ".tbz"]) {
            Format::TarBz2
        } else if e(&[".tar.xz", ".txz"]) {
            Format::TarXz
        } else if e(&[".tar.zst", ".tzst"]) {
            Format::TarZst
        } else if e(&[".tar"]) {
            Format::Tar
        } else if e(&[".7z"]) {
            Format::SevenZ
        } else {
            return None;
        })
    }
    pub fn ending(self) -> &'static str {
        match self {
            Format::Zip => ".zip",
            Format::Tar => ".tar",
            Format::TarGz => ".tar.gz",
            Format::TarBz2 => ".tar.bz2",
            Format::TarXz => ".tar.xz",
            Format::TarZst => ".tar.zst",
            Format::SevenZ => ".7z",
        }
    }
}

fn damaged(e: impl std::fmt::Display) -> Error {
    let t = e.to_string();
    if t.to_lowercase().contains("password") {
        return Error::new(Kind::Unsupported, "This archive is locked with a password. Zima Files can't open those yet");
    }
    Error::invalid(format!("The archive is damaged or uses something Zima Files doesn't know ({t})"))
}

/// A refusal raised inside a `Read` comes back as itself; anything else means a bad archive.
fn from_io(e: io::Error) -> Error {
    match e.get_ref().and_then(|i| i.downcast_ref::<Error>()) {
        Some(i) => i.clone(),
        None if e.raw_os_error().is_some() => e.into(),
        None => damaged(e),
    }
}

/// Counts what is read and lets the job stop.
struct Watched<'a, R> {
    inner: R,
    ctl: &'a Ctl,
    count: bool,
}
impl<R: Read> Read for Watched<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.ctl.check()?;
        let n = self.inner.read(b)?;
        if self.count {
            self.ctl.add_bytes(n as u64);
        }
        Ok(n)
    }
}
impl<R: Seek> Seek for Watched<'_, R> {
    fn seek(&mut self, p: io::SeekFrom) -> io::Result<u64> {
        self.inner.seek(p)
    }
}

/// Exactly the size an entry promised. Reads on to the entry's end, because that is where its checksum is compared.
struct Promised<R> {
    inner: R,
    left: u64,
}
impl<R: Read> Read for Promised<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return match self.inner.read(&mut [0u8; 1])? {
                0 => Ok(0),
                _ => Err(Error::invalid("The archive is damaged: a file in it is bigger than it says").into()),
            };
        }
        let max = b.len().min(self.left.min(usize::MAX as u64) as usize);
        let n = self.inner.read(&mut b[..max])?;
        self.left -= n as u64;
        Ok(n)
    }
}

fn tar_reader<'a, R: Read + 'a>(f: R, format: Format) -> Result<Box<dyn Read + 'a>> {
    Ok(match format {
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(f)),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(f)),
        Format::TarXz => {
            // Memory a crafted file may ask for.
            let s = liblzma::stream::Stream::new_stream_decoder(512 << 20, liblzma::stream::CONCATENATED).map_err(damaged)?;
            Box::new(liblzma::read::XzDecoder::new_stream(f, s))
        }
        Format::TarZst => {
            let mut d = zstd::stream::read::Decoder::new(f)?;
            d.window_log_max(29)?;
            Box::new(d)
        }
        _ => Box::new(f),
    })
}

/// Name, type and size of up to `max` entries, the count of all, and their total size.
pub fn list(path: &Path, max: usize) -> Result<(Vec<Entry>, usize, u64)> {
    let format = Format::of(path.file_name().unwrap_or_default()).ok_or_else(|| Error::new(Kind::Unsupported, "Zima Files can't read this kind of archive"))?;
    let f = open_file(path)?;
    let mut v = Vec::new();
    let (mut count, mut size) = (0, 0u64);
    let mut add = |name: String, s: u64, folder: bool| {
        count += 1;
        size = size.saturating_add(s);
        if v.len() < max {
            v.push(Entry { name: paths::display_os(OsStr::new(&name)), size: s, folder });
        }
    };
    match format {
        Format::Zip => {
            let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(damaged)?;
            for i in 0..z.len() {
                let e = z.by_index_raw(i).map_err(damaged)?;
                add(String::from_utf8_lossy(&entry_name(&e)).into_owned(), e.size(), e.is_dir());
            }
        }
        Format::SevenZ => {
            let r = sevenz_rust2::ArchiveReader::new(BufReader::new(f), sevenz_rust2::Password::empty()).map_err(damaged)?;
            for e in &r.archive().files {
                add(e.name().to_string(), e.size(), e.is_directory());
            }
        }
        _ => {
            // Compressed tars have no index: reading one to the end for a preview would take minutes on a big file.
            let cap = 64 << 20;
            let mut t = tar::Archive::new(tar_reader(BufReader::new(f), format)?.take(cap));
            for e in t.entries().map_err(from_io)? {
                let Ok(e) = e else { break };
                add(String::from_utf8_lossy(&e.path_bytes()).into_owned(), e.size(), e.header().entry_type().is_dir());
            }
        }
    }
    Ok((v, count, size))
}

/// Writes entries below one open folder.
struct Sink<'a> {
    ctl: &'a Ctl,
    root: OwnedFd,
    written: u64,
    room: u64,
    problems: Vec<Problem>,
    /// Folder times are set last: writing inside changes them.
    folders: Vec<(PathBuf, u32, i64)>,
    /// Links are made last too: nothing in the archive can be written through them.
    links: Vec<(PathBuf, PathBuf)>,
}

/// The entry's place below the root, or a refusal.
fn inside(name: &[u8]) -> Result<PathBuf> {
    let p = PathBuf::from(paths::name_from(name));
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(n) => {
                paths::valid_name(n)?;
                out.push(n);
            }
            Component::CurDir => {}
            // An absolute path or `..`: the archive wants to write somewhere it wasn't sent.
            _ => return Err(Error::invalid("It tries to write outside the folder, so it was left out")),
        }
    }
    Ok(out)
}

impl Sink<'_> {
    /// Opens (creating) the folder `rel`, refusing links at every step.
    fn folder(&self, rel: &Path) -> Result<OwnedFd> {
        let mut fd = rustix::io::fcntl_dupfd_cloexec(&self.root, 0)?;
        for c in rel.components() {
            let n = c.as_os_str();
            match rfs::mkdirat(&fd, n, Mode::from_raw_mode(0o777)) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(e) => return Err(e.into()),
            }
            fd = sys::open_dir_at(&fd, n)?;
        }
        Ok(fd)
    }

    fn skip(&mut self, name: &[u8], why: impl Into<String>) {
        if self.problems.len() < 1000 {
            self.problems.push(Problem { path: String::from_utf8_lossy(name).into_owned(), message: why.into() });
        }
    }

    fn put(&mut self, name: &[u8], kind: What, data: &mut dyn Read, mode: Option<u32>, mtime: i64) -> Result<()> {
        self.ctl.check()?;
        let rel = match inside(name) {
            Ok(r) if r.as_os_str().is_empty() => return Ok(()),
            Ok(r) => r,
            Err(e) => {
                self.skip(name, e.message);
                return Ok(());
            }
        };
        self.ctl.now(&rel);
        self.ctl.add_item();
        let r = match kind {
            What::Folder => self.folder(&rel).map(|_| self.folders.push((rel.clone(), mode.unwrap_or(0o755) & 0o777, mtime))),
            What::Link(t) => {
                self.links.push((rel.clone(), t));
                Ok(())
            }
            What::File => self.file(&rel, data, mode, mtime),
            What::Other => {
                self.skip(name, "It's a device or a special file, so it was left out");
                Ok(())
            }
        };
        match r {
            // One bad name doesn't spoil the rest; a full drive or a damaged archive does.
            Err(e) if matches!(e.kind, Kind::Exists | Kind::PermissionDenied | Kind::NotFound) || e.message.contains("link") => {
                self.skip(name, e.message);
                Ok(())
            }
            r => r,
        }
    }

    fn file(&mut self, rel: &Path, data: &mut dyn Read, mode: Option<u32>, mtime: i64) -> Result<()> {
        let dir = self.folder(rel.parent().unwrap_or(Path::new("")))?;
        let name = rel.file_name().unwrap_or_default();
        // Read and write for the owner always; "may run" is kept, set-user-ID never.
        let mode = mode.unwrap_or(0o644) & 0o777 | 0o600;
        let fd = rfs::openat(&dir, name, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR)?;
        let mut f = File::from(fd);
        let mut buf = vec![0u8; 256 << 10];
        let r = loop {
            let n = match data.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(from_io(e)),
            };
            self.written += n as u64;
            if self.written > self.room {
                break Err(Error::new(Kind::NoSpace, format!("Its content is bigger than the free space (over {})", query::human(self.room))));
            }
            if let Err(e) = f.write_all(&buf[..n]) {
                break Err(e.into());
            }
        };
        if let Err(e) = r {
            let _ = rfs::unlinkat(&dir, name, AtFlags::empty());
            return Err(e);
        }
        let _ = rfs::fchmod(&f, Mode::from_raw_mode(mode));
        let _ = rfs::futimens(&f, &at(mtime));
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        for (rel, target) in std::mem::take(&mut self.links) {
            // Where the link leads, seen from its own folder, must stay inside.
            let mut depth = rel.parent().map_or(0, |p| p.components().count()) as i64;
            let safe = target.components().all(|c| match c {
                Component::Normal(_) => {
                    depth += 1;
                    true
                }
                Component::CurDir => true,
                Component::ParentDir => {
                    depth -= 1;
                    depth >= 0
                }
                _ => false,
            });
            let name = paths::bytes(rel.as_os_str()).to_vec();
            if !safe {
                self.skip(&name, "This link leads outside the folder, so it was left out");
                continue;
            }
            let r = self.folder(rel.parent().unwrap_or(Path::new(""))).and_then(|d| rfs::symlinkat(&target, &d, rel.file_name().unwrap_or_default()).map_err(Error::from));
            if let Err(e) = r {
                self.skip(&name, e.message);
            }
        }
        for (rel, mode, mtime) in std::mem::take(&mut self.folders).into_iter().rev() {
            if let Ok(d) = self.folder(&rel) {
                let _ = rfs::fchmod(&d, Mode::from_raw_mode(mode | 0o700));
                let _ = rfs::futimens(&d, &at(mtime));
            }
        }
        Ok(())
    }
}

enum What {
    File,
    Folder,
    Link(PathBuf),
    Other,
}

fn at(mtime: i64) -> Timestamps {
    let t = Timespec { tv_sec: mtime, tv_nsec: 0 };
    Timestamps { last_access: t, last_modification: t }
}

/// The name as text, or its bytes as they are when it isn't valid text.
fn entry_name<R: Read + ?Sized>(e: &zip::read::ZipFile<'_, R>) -> Vec<u8> {
    e.name().map(|n| n.as_bytes().to_vec()).unwrap_or_else(|_| e.name_raw().to_vec())
}

fn dos_time(t: Option<zip::DateTime>) -> i64 {
    let Some(t) = t else { return unsafe { libc::time(std::ptr::null_mut()) } as i64 };
    // ZIP stores local time without saying where.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (tm.tm_year, tm.tm_mon, tm.tm_mday) = (t.year() as i32 - 1900, t.month() as i32 - 1, t.day() as i32);
    (tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (t.hour() as i32, t.minute() as i32, t.second() as i32, -1);
    unsafe { libc::mktime(&mut tm) as i64 }
}

/// Extracts into a new folder inside `dest`, named after the archive. An archive holding a single folder or file gives
/// just that. Stopping or failing removes what was written.
pub fn extract(ctl: &Ctl, archive: &Path, dest: &Path) -> Result<Outcome> {
    let name = archive.file_name().unwrap_or_default();
    let format = Format::of(name).ok_or_else(|| Error::new(Kind::Unsupported, "Zima Files can't open this kind of archive"))?;
    let f = open_file(archive)?;
    let size = f.metadata()?.len();
    let dir = sys::open_dir(dest)?;
    let tmp = sys::part_name();
    rfs::mkdirat(&dir, &tmp, Mode::RWXU).map_err(|e| Error::from(e).at(dest))?;
    let work = (|| {
        let root = sys::open_dir_at(&dir, &tmp)?;
        // Leaves the system some air: filling a drive to the last byte breaks other programs.
        let room = sys::free_space(&dir).map_or(u64::MAX, |r| r.saturating_sub(64 << 20));
        let mut s = Sink { ctl, root, written: 0, room, problems: vec![], folders: vec![], links: vec![] };
        match format {
            Format::Zip => unzip(ctl, f, &mut s)?,
            Format::SevenZ => un7z(ctl, f, &mut s)?,
            _ => {
                ctl.bytes_total.store(size, Relaxed);
                untar(ctl, f, format, &mut s)?;
            }
        }
        s.finish()?;
        Ok(s)
    })();
    let clean = |e: Error| {
        let mut o = Outcome::default();
        if let Ok(m) = sys::lstat_at(&dir, &tmp) {
            let _ = crate::ops::delete_tree(&Ctl::default(), &dir, &tmp, &dest.join(&tmp), m.dev, &mut o);
        }
        e.at(archive)
    };
    let s = work.map_err(clean)?;
    let top = sys::names(&s.root)?;
    if top.is_empty() {
        let why = s.problems.first().map_or("The archive is empty".into(), |p| p.message.clone());
        return Err(clean(Error::invalid(why)));
    }
    // One thing inside: no extra folder around it.
    let (from_dir, from, wanted) = if top.len() == 1 { (&s.root, top[0].0.clone(), top[0].0.clone()) } else { (&dir, tmp.clone(), paths::split_ext(name).0.to_os_string()) };
    let mut to = wanted.clone();
    for n in 2..100_000 {
        match sys::rename_new(from_dir, &from, &dir, &to) {
            Err(Errno::EXIST) => to = paths::numbered(&wanted, n),
            r => {
                r.map_err(|e| clean(e.into()))?;
                break;
            }
        }
    }
    if top.len() == 1 {
        let _ = rfs::unlinkat(&dir, &tmp, AtFlags::REMOVEDIR);
    } else {
        let _ = sys::open_dir_at(&dir, &to).map(|d| rfs::fchmod(&d, Mode::from_raw_mode(0o755)));
    }
    Ok(Outcome { problems: s.problems, created: vec![paths::encode_os(&to)], touched: vec![paths::encode(dest)], undo: Some(Undo::Created(vec![dest.join(to)])), ..Default::default() })
}

fn unzip(ctl: &Ctl, f: File, s: &mut Sink) -> Result<()> {
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(damaged)?;
    ctl.items_total.store(z.len() as u64, Relaxed);
    ctl.bytes_total.store((0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|e| e.size())).sum(), Relaxed);
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(damaged)?;
        let (raw, mode, time, limit) = (entry_name(&e), e.unix_mode(), dos_time(e.last_modified()), e.size());
        let kind = mode.map_or(0, |m| m & 0o170000);
        let mut data = Watched { inner: e, ctl, count: true };
        if data.inner.is_dir() {
            s.put(&raw, What::Folder, &mut io::empty(), mode, time)?;
        } else if kind == 0o120000 {
            let mut t = Vec::new();
            data.by_ref().take(4096).read_to_end(&mut t).map_err(from_io)?;
            s.put(&raw, What::Link(PathBuf::from(paths::name_from(&t))), &mut io::empty(), None, time)?;
        } else {
            // Never more than the entry promised: a lying header is a bomb.
            s.put(&raw, What::File, &mut Promised { inner: data, left: limit }, mode, time)?;
        }
    }
    Ok(())
}

fn un7z(ctl: &Ctl, f: File, s: &mut Sink) -> Result<()> {
    let mut r = sevenz_rust2::ArchiveReader::new(BufReader::new(f), sevenz_rust2::Password::empty()).map_err(damaged)?;
    ctl.items_total.store(r.archive().files.len() as u64, Relaxed);
    ctl.bytes_total.store(r.archive().files.iter().map(|e| e.size()).sum(), Relaxed);
    let mut failed = None;
    let done = r.for_each_entries(|e, data| {
        let kind = if e.is_directory() { What::Folder } else { What::File };
        let time = e.has_last_modified_date.then(|| std::time::SystemTime::from(e.last_modified_date()).duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs() as i64)).flatten().unwrap_or(0);
        let mut data = Watched { inner: data, ctl, count: true };
        match s.put(e.name().as_bytes(), kind, &mut data, None, time) {
            Ok(()) => {
                // A left-out entry's data must still be read past.
                Ok(io::copy(&mut data, &mut io::sink()).is_ok())
            }
            Err(e) => {
                failed = Some(e);
                Ok(false)
            }
        }
    });
    match failed {
        Some(e) => Err(e),
        None => {
            ctl.check()?;
            done.map_err(damaged)
        }
    }
}

fn untar(ctl: &Ctl, f: File, format: Format, s: &mut Sink) -> Result<()> {
    let r = tar_reader(BufReader::new(Watched { inner: f, ctl, count: true }), format)?;
    let mut t = tar::Archive::new(r);
    for e in t.entries().map_err(from_io)? {
        let mut e = e.map_err(from_io)?;
        let h = e.header();
        let (mode, time) = (h.mode().ok(), h.mtime().unwrap_or(0) as i64);
        let name = e.path_bytes().into_owned();
        let ty = h.entry_type();
        let kind = if ty.is_dir() {
            What::Folder
        } else if ty.is_file() || ty.is_contiguous() || ty.is_gnu_sparse() {
            What::File
        } else if ty.is_symlink() {
            What::Link(e.link_name_bytes().map(|l| PathBuf::from(paths::name_from(&l))).unwrap_or_default())
        } else if ty.is_hard_link() {
            // A second name for an earlier entry: made as one, if that entry is one of ours.
            let target = e.link_name_bytes().map(|l| l.into_owned()).unwrap_or_default();
            if let Err(why) = hard_link(s, &name, &target) {
                s.skip(&name, why.message);
            }
            continue;
        } else {
            What::Other
        };
        s.put(&name, kind, &mut e, mode, time)?;
    }
    // The compressed stream's checksum comes after the last file: read on to it, or damage would pass unnoticed.
    io::copy(&mut t.into_inner(), &mut io::sink()).map_err(from_io)?;
    Ok(())
}

fn hard_link(s: &Sink, name: &[u8], target: &[u8]) -> Result<()> {
    let (n, t) = (inside(name)?, inside(target)?);
    let from = s.folder(t.parent().unwrap_or(Path::new("")))?;
    let to = s.folder(n.parent().unwrap_or(Path::new("")))?;
    rfs::linkat(&from, t.file_name().unwrap_or_default(), &to, n.file_name().unwrap_or_default(), AtFlags::empty())?;
    Ok(())
}

// ------------------------------------------------------------------------------------------------ creating

enum Pack<'a> {
    Zip(Box<zip::ZipWriter<BufWriter<File>>>),
    Tar(tar::Builder<Box<dyn Finish + 'a>>),
}

/// Compressors need an explicit end; dropping one would hide a full drive.
trait Finish: Write {
    fn end(self: Box<Self>) -> io::Result<()>;
}
struct Plain(BufWriter<File>);
impl Write for Plain {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl Finish for Plain {
    fn end(mut self: Box<Self>) -> io::Result<()> {
        self.0.flush()
    }
}
macro_rules! finish {
    ($t:ty) => {
        impl Finish for $t {
            fn end(self: Box<Self>) -> io::Result<()> {
                (*self).finish()?.flush()
            }
        }
    };
}
finish!(flate2::write::GzEncoder<BufWriter<File>>);
finish!(bzip2::write::BzEncoder<BufWriter<File>>);
finish!(liblzma::write::XzEncoder<BufWriter<File>>);
finish!(zstd::stream::write::Encoder<'static, BufWriter<File>>);

pub fn create(ctl: &Ctl, sources: &[PathBuf], dest: &Path, name: &OsStr, format: Format) -> Result<Outcome> {
    paths::valid_name(name)?;
    if sources.is_empty() {
        return Err(Error::invalid("Choose what to compress"));
    }
    let dir = sys::open_dir(dest)?;
    let tmp = sys::part_name();
    let fd = rfs::openat(&dir, &tmp, OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::from_raw_mode(0o666)).map_err(|e| Error::from(e).at(dest))?;
    let mut out = Outcome::default();
    let work = (|| -> Result<()> {
        let f = BufWriter::with_capacity(1 << 20, File::from(fd));
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()) as u32;
        let mut p = match format {
            Format::Zip => Pack::Zip(Box::new(zip::ZipWriter::new(f))),
            Format::SevenZ => return Err(Error::new(Kind::Unsupported, "Zima Files opens 7z but doesn't create it. Choose ZIP or tar.xz")),
            _ => {
                let w: Box<dyn Finish> = match format {
                    Format::TarGz => Box::new(flate2::write::GzEncoder::new(f, flate2::Compression::default())),
                    Format::TarBz2 => Box::new(bzip2::write::BzEncoder::new(f, bzip2::Compression::default())),
                    Format::TarXz => {
                        let s = liblzma::stream::MtStreamBuilder::new().threads(threads).preset(6).check(liblzma::stream::Check::Crc64).encoder().map_err(damaged)?;
                        Box::new(liblzma::write::XzEncoder::new_stream(f, s))
                    }
                    Format::TarZst => {
                        let mut e = zstd::stream::write::Encoder::new(f, 9)?;
                        let _ = e.multithread(threads);
                        e.include_checksum(true)?;
                        Box::new(e)
                    }
                    _ => Box::new(Plain(f)),
                };
                Pack::Tar(tar::Builder::new(w))
            }
        };
        let me = sys::lstat_at(&dir, &tmp)?;
        for s in sources {
            let (d, n) = sys::parent_of(s)?;
            count(ctl, &d, &n)?;
        }
        for s in sources {
            let (d, n) = sys::parent_of(s)?;
            add(ctl, &mut p, &d, &n, s, Path::new(&n), &me, &mut out)?;
        }
        match p {
            Pack::Zip(z) => z.finish().map_err(damaged)?.flush()?,
            Pack::Tar(t) => t.into_inner()?.end()?,
        }
        Ok(())
    })();
    let mut to = name.to_os_string();
    let placed = work.and_then(|_| {
        for n in 2..100_000 {
            match sys::rename_new(&dir, &tmp, &dir, &to) {
                Err(Errno::EXIST) => to = paths::numbered(name, n),
                r => return r.map_err(Error::from),
            }
        }
        Err(Errno::EXIST.into())
    });
    if let Err(e) = placed {
        let _ = rfs::unlinkat(&dir, &tmp, AtFlags::empty());
        return Err(e);
    }
    out.created.push(paths::encode_os(&to));
    out.touched.push(paths::encode(dest));
    out.undo = Some(Undo::Created(vec![dest.join(to)]));
    Ok(out)
}

fn count(ctl: &Ctl, dir: &OwnedFd, name: &OsStr) -> Result<()> {
    ctl.check()?;
    let Ok(m) = sys::lstat_at(dir, name) else { return Ok(()) };
    ctl.items_total.fetch_add(1, Relaxed);
    if m.kind == FileKind::File {
        ctl.bytes_total.fetch_add(m.size, Relaxed);
    } else if m.is_dir() {
        if let Ok(fd) = sys::open_dir_at(dir, name) {
            for (n, _) in sys::names(&fd).unwrap_or_default() {
                count(ctl, &fd, &n)?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add(ctl: &Ctl, p: &mut Pack, dir: &OwnedFd, name: &OsStr, path: &Path, rel: &Path, me: &sys::Meta, out: &mut Outcome) -> Result<()> {
    ctl.check()?;
    ctl.now(path);
    let m = match sys::lstat_at(dir, name) {
        Ok(m) => m,
        Err(e) => {
            out.problems.push(Problem { path: paths::display(path), message: Error::from(e).message });
            return Ok(());
        }
    };
    // The archive being written, when it is made inside the folder it packs.
    if m.same_file(me) {
        return Ok(());
    }
    let unreadable = |out: &mut Outcome, e: Error| {
        out.problems.push(Problem { path: paths::display(path), message: e.message });
        out.skipped += 1;
    };
    match m.kind {
        FileKind::Folder => {
            put_header(p, rel, &m, None)?;
            match sys::open_dir_at(dir, name).and_then(|fd| sys::names(&fd).map(|n| (fd, n))) {
                Ok((fd, mut names)) => {
                    names.sort_by(|a, b| a.0.cmp(&b.0));
                    for (n, _) in names {
                        add(ctl, p, &fd, &n, &path.join(&n), &rel.join(&n), me, out)?;
                    }
                }
                Err(e) => unreadable(out, e.into()),
            }
        }
        FileKind::Link => {
            let t = sys::readlink_at(dir, name)?;
            put_header(p, rel, &m, Some(&t))?;
        }
        FileKind::File => {
            let fd = match rfs::openat(dir, name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()) {
                Ok(f) => f,
                Err(e) => {
                    unreadable(out, e.into());
                    return Ok(());
                }
            };
            let mut data = Watched { inner: BufReader::with_capacity(256 << 10, File::from(fd)), ctl, count: true };
            match p {
                Pack::Zip(z) => {
                    z.start_file(zip_name(rel)?, zip_options(&m)).map_err(damaged)?;
                    io::copy(&mut data, z).map_err(from_io)?;
                }
                Pack::Tar(t) => {
                    let mut h = header(&m);
                    h.set_size(m.size);
                    // Exactly the promised size, or the rest of the archive is unreadable: a file that shrank is filled
                    // up with zeros and one that grew is cut (as tar itself does).
                    let mut fixed = data.chain(io::repeat(0)).take(m.size);
                    t.append_data(&mut h, rel, &mut fixed).map_err(from_io)?;
                }
            }
        }
        _ => {
            out.problems.push(Problem { path: paths::display(path), message: "It's a device or a program's connection point, so it was left out".into() });
        }
    }
    ctl.add_item();
    Ok(())
}

fn header(m: &sys::Meta) -> tar::Header {
    let mut h = tar::Header::new_gnu();
    h.set_mode(m.mode & 0o777);
    h.set_mtime(m.mtime.max(0) as u64);
    // The account's number and name stay out: an archive gets shared.
    h.set_uid(0);
    h.set_gid(0);
    h
}

fn put_header(p: &mut Pack, rel: &Path, m: &sys::Meta, link: Option<&OsStr>) -> Result<()> {
    match (p, link) {
        (Pack::Zip(z), None) => z.add_directory(zip_name(rel)?, zip_options(m)).map_err(damaged)?,
        (Pack::Zip(z), Some(t)) => z.add_symlink(zip_name(rel)?, t.to_string_lossy(), zip_options(m)).map_err(damaged)?,
        (Pack::Tar(b), None) => {
            let mut h = header(m);
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            b.append_data(&mut h, rel, io::empty()).map_err(from_io)?;
        }
        (Pack::Tar(b), Some(t)) => {
            let mut h = header(m);
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_size(0);
            b.append_link(&mut h, rel, t).map_err(from_io)?;
        }
    }
    Ok(())
}

/// ZIP names are text: anything else becomes its readable form.
fn zip_name(rel: &Path) -> Result<String> {
    Ok(rel.to_string_lossy().into_owned())
}

fn zip_options(m: &sys::Meta) -> zip::write::SimpleFileOptions {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = m.mtime as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    let when = zip::DateTime::from_date_and_time((tm.tm_year + 1900).clamp(1980, 2107) as u16, (tm.tm_mon + 1) as u8, tm.tm_mday as u8, tm.tm_hour as u8, tm.tm_min as u8, tm.tm_sec.min(59) as u8).unwrap_or_default();
    zip::write::SimpleFileOptions::default().unix_permissions(m.mode & 0o777).last_modified_time(when).large_file(m.size >= u32::MAX as u64).compression_method(zip::CompressionMethod::Deflated)
}
