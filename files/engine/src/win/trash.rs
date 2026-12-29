//! The Windows Recycle Bin (called the Trash in Zima Files, as on every system). Windows itself moves things in, so
//! they show up on the desktop's Recycle Bin and can be restored from there too. Reading, putting back and emptying work
//! on the bin's own files: `$R…` is the item, `$I…` beside it notes its old place, size and time of deletion.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;
use serde::Serialize;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName,
    SHEmptyRecycleBinW, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};
use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK};

use crate::error::{Error, Kind, Result};
use crate::job::{Ctl, Outcome, with_retry};
use crate::sys::{self, Errno};
use crate::undo::Undo;
use crate::{guard, kinds, mounts, ops, paths};

#[derive(Debug, Clone)]
pub struct Trashed {
    /// `C:\$Recycle.Bin\S-1-5-…`
    pub can: PathBuf,
    /// `$RAB12CD.txt`
    pub name: OsString,
    pub original: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Where it lies now.
    pub path: String,
    pub name: String,
    pub original: String,
    pub original_folder: String,
    /// `2026-12-29T10:00:00`, local time.
    pub deleted: String,
    pub size: u64,
    pub folder: bool,
    pub family: kinds::Family,
}

/// This account's number: everyone has their own bin on each drive.
static SID: LazyLock<Option<String>> = LazyLock::new(|| unsafe {
    let mut t: HANDLE = std::ptr::null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
        return None;
    }
    let _close = OwnedHandle::from_raw_handle(t);
    let mut b = [0u64; 32];
    let mut n = 0;
    if GetTokenInformation(t, TokenUser, b.as_mut_ptr().cast(), size_of_val(&b) as u32, &mut n) == 0 {
        return None;
    }
    let mut p = std::ptr::null_mut();
    if ConvertSidToStringSidW((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut p) == 0 {
        return None;
    }
    let len = (0..).take_while(|i| *p.add(*i) != 0).count();
    let s = OsString::from_wide(std::slice::from_raw_parts(p, len)).to_string_lossy().into_owned();
    LocalFree(p.cast());
    Some(s)
});

/// This person's bins, one per built-in drive that has one.
fn cans() -> Vec<PathBuf> {
    let Some(sid) = SID.as_deref() else { return vec![] };
    mounts::roots()
        .into_iter()
        .filter(|r| matches!(mounts::drive_type(r), DRIVE_FIXED | DRIVE_RAMDISK))
        .map(|r| r.join("$Recycle.Bin").join(sid))
        .filter(|c| sys::lstat(c).is_ok_and(|m| m.is_dir()))
        .collect()
}

fn note_of(name: &OsStr) -> Option<OsString> {
    let rest = paths::bytes(name).strip_prefix(b"$R")?;
    let mut n = OsString::from("$I");
    n.push(paths::name_from(rest));
    Some(n)
}

/// (old place, size, seconds since 1970) from the note beside a deleted item.
fn read_note(b: &[u8]) -> Option<(PathBuf, u64, i64)> {
    let num = |at: usize| b.get(at..at + 8).map(|x| i64::from_le_bytes(x.try_into().unwrap_or_default()));
    let text = match num(0)? {
        // Windows Vista to 8.1: a fixed space for the path.
        1 => b.get(24..)?,
        2 => b.get(28..)?,
        _ => return None,
    };
    let w: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    // The same checks as for a path typed by hand: a crafted note must not lead to a device or through `..`.
    let original = paths::decode(&paths::encode(&PathBuf::from(OsString::from_wide(&w)))).ok()?;
    Some((original, num(8)? as u64, (num(16)? - 116_444_736_000_000_000) / 10_000_000))
}

fn note(can: &Path, name: &OsStr) -> Option<(PathBuf, u64, i64)> {
    use std::io::Read;
    let mut b = Vec::new();
    sys::open_file(&can.join(note_of(name)?)).ok()?.take(70 << 10).read_to_end(&mut b).ok()?;
    let n = read_note(&b)?;
    // Each bin only ever holds things from its own drive.
    (n.0.components().next() == can.components().next() || !n.0.has_root()).then_some(n)
}

fn everything() -> Vec<(Trashed, u64, i64, bool)> {
    let mut v = Vec::new();
    for can in cans() {
        let Ok(d) = sys::view_dir(&can) else { continue };
        for e in sys::entries(&d).unwrap_or_default() {
            if !paths::bytes(&e.name).starts_with(b"$R") {
                continue;
            }
            if let Some((original, size, when)) = note(&can, &e.name) {
                v.push((Trashed { can: can.clone(), name: e.name, original }, size, when, e.kind == sys::FileKind::Folder));
            }
        }
    }
    v
}

pub fn list() -> Vec<Item> {
    let mut v = everything();
    v.sort_by_key(|x| std::cmp::Reverse(x.2));
    v.into_iter()
        .map(|(t, size, when, folder)| {
            let l = sys::local(when);
            let shown = t.original.file_name().unwrap_or(&t.name);
            Item {
                path: paths::encode(&t.can.join(&t.name)),
                name: paths::display_os(shown),
                original: paths::display(&t.original),
                original_folder: t.original.parent().map(paths::display).unwrap_or_default(),
                deleted: format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", l.year, l.month, l.day, l.hour, l.minute, l.second),
                size: if folder { 0 } else { size },
                folder,
                family: if folder { kinds::Family::Folder } else { kinds::family(paths::bytes(shown)) },
            }
        })
        .collect()
}

// --------------------------------------------------------------------------------------------------- putting in

enum Fate {
    Gone(Option<PathBuf>),
    Failed(HRESULT),
    /// Windows would have deleted it for good instead: refused.
    WouldVanish,
}

struct Told {
    /// Lives as long as the call that uses it: the work is done before that call returns.
    ctl: *const Ctl,
    fates: Mutex<HashMap<PathBuf, Fate>>,
}

#[implement(IFileOperationProgressSink)]
struct Sink(Arc<Told>);

fn path_of(i: &Ref<IShellItem>) -> Option<PathBuf> {
    unsafe {
        let p = i.as_ref()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = PathBuf::from(OsString::from_wide(p.as_wide()));
        CoTaskMemFree(Some(p.0.cast()));
        Some(s)
    }
}
fn key(p: &Path) -> PathBuf {
    PathBuf::from(sys::plain(p).to_string_lossy().to_lowercase())
}
const E_ABORT: HRESULT = HRESULT(0x8000_4004u32 as i32);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        if unsafe { &*self.0.ctl }.check().is_err() {
            return Err(E_ABORT.into());
        }
        // Too big for the bin, or the bin is switched off on this drive: Windows would delete for good, silently.
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            if let Some(p) = path_of(&item) {
                self.0.fates.lock().insert(key(&p), Fate::WouldVanish);
            }
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, item: Ref<IShellItem>, result: HRESULT, new: Ref<IShellItem>) -> windows::core::Result<()> {
        if let Some(p) = path_of(&item) {
            self.0.fates.lock().entry(key(&p)).or_insert(if result.is_ok() { Fate::Gone(path_of(&new)) } else { Fate::Failed(result) });
        }
        if result.is_ok() {
            unsafe { &*self.0.ctl }.add_item();
        }
        Ok(())
    }
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Hands these to Windows' own delete, which stops at the first one it can't put in the bin.
fn send(ctl: &Ctl, list: &[PathBuf]) -> HashMap<PathBuf, Fate> {
    let told = Arc::new(Told { ctl, fates: Mutex::default() });
    let run = || -> windows::core::Result<()> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // No boxes from Windows: Zima Files asks and reports in its own window. Never asks for administrator rights.
            op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
            let sink: IFileOperationProgressSink = Sink(told.clone()).into();
            let cookie = op.Advise(&sink)?;
            for p in list {
                let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
                match SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) {
                    Ok(i) => op.DeleteItem(&i, None)?,
                    Err(e) => {
                        told.fates.lock().insert(key(p), Fate::Failed(e.code()));
                    }
                }
            }
            let r = op.PerformOperations();
            op.Unadvise(cookie)?;
            r
        }
    };
    let r = run();
    if let Err(e) = &r {
        // Nothing was said about any of them: the whole request failed.
        let mut f = told.fates.lock();
        if f.is_empty() && e.code() != E_ABORT {
            f.extend(list.iter().map(|p| (key(p), Fate::Failed(e.code()))));
        }
    }
    std::mem::take(&mut *told.fates.lock())
}

fn from_windows(c: HRESULT, path: &Path) -> Error {
    let code = c.0 as u32;
    // 0x8007xxxx carries an ordinary error number; the shell's own copy engine has numbers of its own.
    let e = match code {
        c if c >> 16 == 0x8007 => Errno::of(c & 0xFFFF).into(),
        0x8027_0021 | 0x8027_0022 => Errno(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED).into(),
        0x8027_0024 | 0x8027_0027 => Errno(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION).into(),
        _ => Error::new(Kind::Other, format!("Windows couldn't move it to the Recycle Bin ({code:#010x})")),
    };
    e.at(path)
}

fn no_bin(path: &Path) -> Error {
    Error::new(Kind::Unsupported, "It can't go to the Recycle Bin (none on this drive, or it's too big for it), so it can only be deleted for good").at(path)
}

/// Can this one be left to Windows' delete at all?
fn suits(path: &Path) -> Result<()> {
    let name = paths::bytes(path.file_name().unwrap_or_default());
    // Windows' own programs drop a final dot or space and would delete the neighbour called the same without it.
    if name.ends_with(b".") || name.ends_with(b" ") {
        return Err(no_bin(path));
    }
    let real = sys::resolve_parent(path);
    if cans().iter().any(|c| key(&real).starts_with(key(c))) {
        return Err(Error::invalid("It's already in the Recycle Bin").at(path));
    }
    let top = mounts::holding(path.parent().unwrap_or(path));
    if top.is_none_or(|m| m.network || !matches!(mounts::drive_type(&m.point), DRIVE_FIXED | DRIVE_RAMDISK)) {
        return Err(no_bin(path));
    }
    sys::lstat(path).map(drop)
}

fn trashed(at: Option<PathBuf>, path: &Path) -> Option<Trashed> {
    let original = sys::resolve_parent(path);
    if let Some(p) = at {
        if let (Some(can), Some(name)) = (p.parent(), p.file_name()) {
            if note(can, name).is_some() {
                return Some(Trashed { can: can.into(), name: name.into(), original });
            }
        }
    }
    // Windows didn't say where it went: the newest one that came from here.
    everything().into_iter().filter(|(t, ..)| key(&t.original) == key(&original)).max_by_key(|x| x.2).map(|x| x.0)
}

pub fn put(ctl: &Ctl, list: &[PathBuf], confirmed: bool) -> Result<Outcome> {
    guard::check_all(list, confirmed)?;
    ctl.items_total.store(list.len() as u64, std::sync::atomic::Ordering::Relaxed);
    // Said once, before anything moves, instead of once per item.
    if let Some(Err(e)) = list.first().map(|p| suits(p)) {
        if e.kind == Kind::Unsupported {
            return Err(e);
        }
    }
    // The shell wants a thread of its own kind; this one may belong to a pool.
    std::thread::scope(|s| {
        s.spawn(|| {
            let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let r = put_here(ctl, list);
            if ready.is_ok() {
                unsafe { CoUninitialize() };
            }
            r
        })
        .join()
        .unwrap_or_else(|_| Err(Error::new(Kind::Other, "Something went wrong inside Zima Files")))
    })
}

fn put_here(ctl: &Ctl, list: &[PathBuf]) -> Result<Outcome> {
    let mut out = Outcome::default();
    let mut done: Vec<Trashed> = Vec::new();
    let mut gone = |p: &Path, at: Option<PathBuf>, out: &mut Outcome| {
        done.extend(trashed(at, p));
        let from = paths::encode(p.parent().unwrap_or(p));
        if !out.touched.contains(&from) {
            out.touched.push(from);
        }
    };
    let mut again: Vec<&PathBuf> = Vec::new();
    // Open tabs below these folders would make Windows say "in use".
    for p in list {
        crate::watch::let_go(p);
    }
    // Many at once is far quicker; whatever goes wrong is then handled one by one, with questions.
    for part in list.chunks(200) {
        if ctl.check().is_err() {
            break;
        }
        ctl.now(&part[0]);
        let good: Vec<PathBuf> = part.iter().filter(|p| suits(p).is_ok()).cloned().collect();
        let mut fates = if good.is_empty() { HashMap::new() } else { send(ctl, &good) };
        for p in part {
            match fates.remove(&key(p)) {
                Some(Fate::Gone(at)) => gone(p, at, &mut out),
                _ => again.push(p),
            }
        }
    }
    let mut stopped = None;
    for p in again {
        let r = with_retry(ctl, p, &mut out, |_| {
            ctl.check()?;
            ctl.now(p);
            suits(p)?;
            match send(ctl, std::slice::from_ref(p)).remove(&key(p)) {
                Some(Fate::Gone(at)) => Ok(at),
                // Windows also leaves the bin aside for something this person may not delete: then « for good » is no way
                // out either, and the real reason is said.
                Some(Fate::WouldVanish) => Err(sys::may_delete(p).err().unwrap_or_else(|| no_bin(p))),
                Some(Fate::Failed(c)) => Err(from_windows(c, p)),
                None => {
                    ctl.check()?;
                    Err(Error::new(Kind::Other, "Windows couldn't move it to the Recycle Bin").at(p))
                }
            }
        });
        match r {
            Ok(Some(at)) => gone(p, at, &mut out),
            Ok(None) => ctl.add_item(),
            Err(e) => {
                stopped = Some(e);
                break;
            }
        }
    }
    if let Some(e) = stopped {
        // Stopped halfway: what already went can still be undone.
        if done.is_empty() || !e.is_cancelled() {
            return Err(e);
        }
    } else if done.is_empty() {
        ctl.check()?;
    }
    out.undo = (!done.is_empty()).then_some(Undo::Trashed(done));
    Ok(out)
}

// ----------------------------------------------------------------------------------------- putting back, emptying

/// Turns the interface's path back into an entry, accepting only this person's own bins.
fn find(path: &Path) -> Result<Trashed> {
    let bad = || Error::new(Kind::NotFound, "It isn't in the Recycle Bin any more").at(path);
    let (can, name) = (path.parent().ok_or_else(bad)?, path.file_name().ok_or_else(bad)?);
    let can = cans().into_iter().find(|c| key(c) == key(can)).ok_or_else(bad)?;
    let (original, ..) = note(&can, name).ok_or_else(bad)?;
    sys::lstat(&can.join(name)).map_err(|_| bad())?;
    Ok(Trashed { can, name: name.into(), original })
}

pub fn restore(t: &Trashed) -> Result<()> {
    let can = sys::open_dir(&t.can)?;
    let parent = t.original.parent().ok_or_else(|| Error::invalid("Its old place isn't known"))?;
    if !parent.is_dir() {
        std::fs::create_dir_all(parent).map_err(|e| Error::from(e).at(parent))?;
    }
    let to = sys::open_dir(parent)?;
    let name = t.original.file_name().ok_or_else(|| Error::invalid("Its old place isn't known"))?;
    sys::rename_new(&can, &t.name, &to, name).map_err(|e| match e {
        Errno::EXIST => Error::new(Kind::Exists, "Something with this name is in its old place. Move that first, then restore").at(&t.original),
        e => Error::from(e).at(&t.original),
    })?;
    if let Some(n) = note_of(&t.name) {
        let _ = sys::unlink(&can, &n);
    }
    Ok(())
}

pub fn restore_all(ctl: &Ctl, list: &[PathBuf]) -> Result<Outcome> {
    let mut out = Outcome::default();
    ctl.items_total.store(list.len() as u64, std::sync::atomic::Ordering::Relaxed);
    for p in list {
        ctl.check()?;
        if let Some(t) = with_retry(ctl, p, &mut out, |_| {
            let t = find(p)?;
            restore(&t)?;
            Ok(t)
        })? {
            out.touched.push(paths::encode(t.original.parent().unwrap_or(&t.original)));
        }
        ctl.add_item();
    }
    Ok(out)
}

/// Deletes for good: these items, or everything when `list` is None.
pub fn erase(ctl: &Ctl, list: Option<&[PathBuf]>) -> Result<Outcome> {
    let mut out = Outcome::default();
    let todo: Vec<Trashed> = match list {
        Some(l) => l.iter().map(|p| find(p)).collect::<Result<_>>()?,
        None => everything().into_iter().map(|x| x.0).collect(),
    };
    ctl.items_total.store(todo.len() as u64, std::sync::atomic::Ordering::Relaxed);
    for t in todo {
        let can = sys::open_dir(&t.can)?;
        let path = t.can.join(&t.name);
        let Ok(m) = sys::lstat_at(&can, &t.name) else { continue };
        if ops::delete_tree(ctl, &can, &t.name, &path, m.dev, &mut out)? {
            if let Some(n) = note_of(&t.name) {
                let _ = sys::unlink(&can, &n);
            }
        }
    }
    if list.is_none() && out.problems.is_empty() {
        // Nothing is left to delete; this lets the desktop's Recycle Bin show itself empty. 7: no questions, box or sound.
        let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 7) };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_are_read_and_checked() {
        let note = |version: i64, path: &str| {
            let mut b = Vec::new();
            for v in [version, 5, 116_444_736_000_000_000 + 1_700_000_000 * 10_000_000] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            if version == 2 {
                b.extend_from_slice(&(path.encode_utf16().count() as u32 + 1).to_le_bytes());
            }
            b.extend(path.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
            b
        };
        for v in [1, 2] {
            assert_eq!(read_note(&note(v, r"C:\a\b.txt")).unwrap(), (PathBuf::from(r"C:\a\b.txt"), 5, 1_700_000_000));
        }
        for bad in [r"C:\a\..\b", r"\\.\C:", "b.txt", r"C:\a:b"] {
            assert!(read_note(&note(2, bad)).is_none(), "{bad}");
        }
        assert!(read_note(&note(3, r"C:\a")).is_none() && read_note(b"").is_none() && read_note(&[2; 20]).is_none());
        assert_eq!(note_of(OsStr::new("$RAB.txt")).unwrap(), "$IAB.txt");
    }
}
