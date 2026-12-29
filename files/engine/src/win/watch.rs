//! Tells open windows when their folder changes, through Windows' own notices. Each folder on screen has one sleeping
//! thread. Most network drives send notices too; where none come, Zima Files re-reads a folder after its own work and
//! when asked.
//!
//! Windows refuses to rename a folder while anything inside it is open, and watching counts. So before a rename, the
//! watchers below that folder let go for a moment (`let_go`), then look whether their folder is still there.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects};

use crate::error::Result;
use crate::sys::{self, Errno};

/// Changes are gathered this long before one refresh.
const QUIET: Duration = Duration::from_millis(180);
/// A folder that never stops changing (a download) still refreshes this often.
const LONGEST: Duration = Duration::from_millis(1200);
/// A folder that is itself renamed sends no notice: look now and then.
const LOOK: Duration = Duration::from_millis(1500);

type Changed = dyn Fn(&Path, bool) + Send + Sync;

struct Event(OwnedHandle);
impl Event {
    fn new() -> Result<Event> {
        let h = unsafe { CreateEventW(null(), 1, 0, null()) };
        if h.is_null() { Err(std::io::Error::last_os_error().into()) } else { Ok(Event(unsafe { OwnedHandle::from_raw_handle(h) })) }
    }
    fn set(&self) {
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }
    fn reset(&self) {
        unsafe { ResetEvent(self.0.as_raw_handle()) };
    }
}

struct One {
    dir: PathBuf,
    /// The same folder without short names or links on the way, in lower case: how `let_go` recognises it.
    real: PathBuf,
    windows: AtomicUsize,
    /// Wakes the thread, to end or to let go.
    wake: Event,
    ended: AtomicBool,
    let_go: AtomicBool,
    /// The folder is held open right now.
    holds: Mutex<bool>,
    freed: Condvar,
}

/// Every folder being watched, whichever window asked.
static ALL: LazyLock<Mutex<Vec<Arc<One>>>> = LazyLock::new(Default::default);

#[derive(Clone)]
pub struct Watcher {
    mine: Arc<Mutex<Vec<Arc<One>>>>,
    changed: Arc<Changed>,
}

impl Watcher {
    /// `changed(folder, gone)`; `gone`: the folder itself was removed, moved or its drive taken out.
    pub fn new(changed: impl Fn(&Path, bool) + Send + Sync + 'static) -> Result<Watcher> {
        Ok(Watcher { mine: Arc::default(), changed: Arc::new(changed) })
    }

    pub fn add(&self, dir: &Path) {
        let mut mine = self.mine.lock();
        if let Some(o) = mine.iter().find(|o| o.dir == dir) {
            o.windows.fetch_add(1, SeqCst);
            return;
        }
        let Ok(wake) = Event::new() else { return };
        let one = Arc::new(One { dir: dir.to_path_buf(), real: lower(&crate::paths::real(dir).unwrap_or_else(|_| dir.to_path_buf())), windows: AtomicUsize::new(1), wake, ended: AtomicBool::new(false), let_go: AtomicBool::new(false), holds: Mutex::new(false), freed: Condvar::new() });
        // Opened before returning: a change made right after must be noticed.
        let first = hold(&one);
        let (o, changed) = (one.clone(), self.changed.clone());
        if std::thread::Builder::new().name("watch".into()).stack_size(256 << 10).spawn(move || run(&o, first, &*changed)).is_ok() {
            mine.push(one.clone());
            ALL.lock().push(one);
        }
    }

    pub fn remove(&self, dir: &Path) {
        let mut mine = self.mine.lock();
        let Some(i) = mine.iter().position(|o| o.dir == dir) else { return };
        if mine[i].windows.fetch_sub(1, SeqCst) == 1 {
            let o = mine.remove(i);
            o.ended.store(true, SeqCst);
            o.wake.set();
            ALL.lock().retain(|x| !Arc::ptr_eq(x, &o));
        }
    }
}

/// Releases every watched folder at or below `path`, so it can be renamed or removed. False: there was none.
pub fn let_go(path: &Path) -> bool {
    let path = lower(&sys::resolve_parent(path));
    let list: Vec<Arc<One>> = ALL.lock().iter().filter(|o| o.real.starts_with(&path)).cloned().collect();
    for o in &list {
        o.let_go.store(true, SeqCst);
        o.wake.set();
    }
    for o in &list {
        let mut h = o.holds.lock();
        if *h {
            o.freed.wait_for(&mut h, Duration::from_millis(500));
        }
    }
    !list.is_empty()
}

fn lower(p: &Path) -> PathBuf {
    PathBuf::from(sys::plain(p).to_string_lossy().to_lowercase())
}

fn hold(o: &One) -> Option<OwnedHandle> {
    let h = sys::open(&o.dir, FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).ok();
    *o.holds.lock() = h.is_some();
    h
}
fn free(o: &One, h: Option<OwnedHandle>) {
    drop(h);
    *o.holds.lock() = false;
    o.freed.notify_all();
}

/// The folder that was opened is still the one at this address.
fn in_place(o: &One) -> bool {
    match sys::stat(&o.dir) {
        Ok(m) => m.is_dir(),
        // Not answering isn't the same as gone.
        Err(e) => !matches!(e.kind, crate::Kind::NotFound | crate::Kind::Invalid),
    }
}

/// Are all these changes about our own unfinished copies? They would refresh the folder for every block written.
fn only_parts(buf: &[u32], bytes: usize) -> bool {
    let base = buf.as_ptr().cast::<u8>();
    let mut at = 0;
    while at + 12 <= bytes {
        let r = unsafe { &*base.add(at).cast::<FILE_NOTIFY_INFORMATION>() };
        let name = unsafe { std::slice::from_raw_parts((&raw const r.FileName).cast::<u16>(), r.FileNameLength as usize / 2) };
        if r.Action == FILE_ACTION_RENAMED_OLD_NAME || !sys::is_part_name(String::from_utf16_lossy(name).as_bytes()) {
            return false;
        }
        if r.NextEntryOffset == 0 {
            return true;
        }
        at += r.NextEntryOffset as usize;
    }
    // Too much happened to be told one by one.
    false
}

fn run(o: &One, mut handle: Option<OwnedHandle>, changed: &Changed) {
    let Ok(ready) = Event::new() else { return };
    let mut buf = vec![0u32; 16 << 10];
    let mut pending: Option<(Instant, Instant)> = None;
    let mut ov: Box<OVERLAPPED> = Box::new(unsafe { std::mem::zeroed() });
    let mut asked = false;
    let gone = |o: &One, h: Option<OwnedHandle>| {
        free(o, h);
        ALL.lock().retain(|x| !std::ptr::eq(&**x, o));
        if !o.ended.load(SeqCst) {
            changed(&o.dir, true);
        }
    };
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
    loop {
        if let (Some(h), false) = (&handle, asked) {
            ready.reset();
            *ov = unsafe { std::mem::zeroed() };
            ov.hEvent = ready.0.as_raw_handle();
            let ok = unsafe { ReadDirectoryChangesW(h.as_raw_handle(), buf.as_mut_ptr().cast(), (buf.len() * 4) as u32, 0, what, null_mut(), &mut *ov, None) };
            if ok == 0 {
                if !in_place(o) {
                    return gone(o, handle);
                }
                // This drive sends no notices: only looking now and then remains.
                free(o, handle.take());
            } else {
                asked = true;
            }
        }
        let wait = pending.map_or(LOOK, |_| Duration::from_millis(40)).as_millis() as u32;
        let on = [o.wake.0.as_raw_handle(), ready.0.as_raw_handle()];
        let r = unsafe { WaitForMultipleObjects(if asked { 2 } else { 1 }, on.as_ptr(), 0, wait) };
        let stop_asking = |handle: &Option<OwnedHandle>, ov: &OVERLAPPED| {
            // The buffer belongs to Windows until the cancelled request is really over.
            if let Some(h) = handle {
                let mut n = 0;
                unsafe {
                    CancelIoEx(h.as_raw_handle(), ov);
                    GetOverlappedResult(h.as_raw_handle(), ov, &mut n, 1);
                }
            }
        };
        if r == WAIT_OBJECT_0 {
            o.wake.reset();
            if asked {
                stop_asking(&handle, &ov);
                asked = false;
            }
            if o.ended.load(SeqCst) {
                free(o, handle);
                return;
            }
            if o.let_go.swap(false, SeqCst) {
                free(o, handle.take());
                // The rename or removal happens now. Afterwards: still here, or gone?
                std::thread::sleep(Duration::from_millis(400));
                if !in_place(o) {
                    return gone(o, None);
                }
                handle = hold(o);
                pending.get_or_insert((Instant::now(), Instant::now()));
            }
        } else if r == WAIT_OBJECT_0 + 1 {
            asked = false;
            let mut n = 0;
            let ok = handle.as_ref().is_some_and(|h| unsafe { GetOverlappedResult(h.as_raw_handle(), &*ov, &mut n, 0) } != 0);
            if !ok {
                let e = Errno::of(unsafe { GetLastError() });
                if !in_place(o) || matches!(e.0, ERROR_DELETE_PENDING) {
                    return gone(o, handle);
                }
                if e.0 != ERROR_NOTIFY_ENUM_DIR {
                    // Lost for now (a network that dropped): start again.
                    free(o, handle.take());
                    handle = hold(o);
                }
            }
            if !ok || n == 0 || !only_parts(&buf, n as usize) {
                let now = Instant::now();
                pending.get_or_insert((now, now)).1 = now;
            }
        } else if pending.is_none() && !in_place(o) {
            if asked {
                stop_asking(&handle, &ov);
            }
            return gone(o, handle);
        }
        if let Some((first, last)) = pending {
            let now = Instant::now();
            if now - last >= QUIET || now - first >= LONGEST {
                pending = None;
                changed(&o.dir, false);
            }
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if Arc::strong_count(&self.mine) == 1 {
            for o in self.mine.lock().drain(..) {
                o.ended.store(true, SeqCst);
                o.wake.set();
                ALL.lock().retain(|x| !Arc::ptr_eq(x, &o));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    #[test]
    fn notices_changes_once_and_the_end() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("d");
        std::fs::create_dir(&d).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let w = Watcher::new(move |p, g| tx.lock().send((p.to_path_buf(), g)).unwrap()).unwrap();
        w.add(&d);
        w.add(&d);
        for i in 0..200 {
            std::fs::write(d.join(format!("{i}")), "x").unwrap();
        }
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), (d.clone(), false));
        while rx.recv_timeout(Duration::from_millis(600)).is_ok() {}
        w.remove(&d);
        std::fs::write(d.join("still watched"), "x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "the second window still watches");
        std::fs::remove_dir_all(&d).unwrap();
        assert!(std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(4)).ok()).any(|(_, g)| g));
    }

    /// Two tabs: one shows `a\b`, the other renames `a`.
    #[test]
    fn a_folder_above_a_watched_one_can_be_renamed() {
        let t = tempfile::tempdir().unwrap();
        let b = t.path().join("a").join("b");
        std::fs::create_dir_all(&b).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let w = Watcher::new(move |p, g| tx.lock().send((p.to_path_buf(), g)).unwrap()).unwrap();
        w.add(&b);
        crate::ops::rename(&t.path().join("a"), "c".as_ref(), false).unwrap();
        assert!(t.path().join("c").join("b").is_dir());
        assert!(std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(4)).ok()).any(|(p, g)| g && p == b), "the tab learns its folder moved");
    }
}
