//! Tells open windows when their folder changes, through the kernel's own notices (inotify). Network and some FUSE
//! drives send none: there, Zima Files re-reads a folder after its own operations and when asked.

use std::collections::HashMap;
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};

use crate::error::Result;

/// Changes are gathered this long before one refresh.
const QUIET: Duration = Duration::from_millis(180);
/// A folder that never stops changing (a download) still refreshes this often.
const LONGEST: Duration = Duration::from_millis(1200);

struct Inner {
    fd: std::os::fd::OwnedFd,
    /// watch number -> folder and how many windows show it.
    dirs: Mutex<HashMap<i32, (PathBuf, usize)>>,
}

#[derive(Clone)]
pub struct Watcher(Arc<Inner>);

impl Watcher {
    /// `changed(folder, gone)`; `gone`: the folder itself was removed, moved or its drive unmounted.
    pub fn new(changed: impl Fn(&Path, bool) + Send + 'static) -> Result<Watcher> {
        let inner = Arc::new(Inner { fd: inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?, dirs: Mutex::default() });
        let me = inner.clone();
        std::thread::Builder::new().name("watch".into()).spawn(move || run(&me, changed))?;
        Ok(Watcher(inner))
    }

    pub fn add(&self, dir: &Path) {
        let flags = WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::MOVE | WatchFlags::CLOSE_WRITE | WatchFlags::ATTRIB | WatchFlags::MODIFY | WatchFlags::DELETE_SELF | WatchFlags::MOVE_SELF | WatchFlags::ONLYDIR;
        let mut dirs = self.0.dirs.lock();
        // No watch left or an unsupported drive: the folder still works, it just needs a manual refresh.
        if let Ok(wd) = inotify::add_watch(&self.0.fd, dir, flags) {
            dirs.entry(wd).or_insert_with(|| (dir.to_path_buf(), 0)).1 += 1;
        }
    }

    pub fn remove(&self, dir: &Path) {
        let mut dirs = self.0.dirs.lock();
        let Some(wd) = dirs.iter().find(|(_, (p, _))| p == dir).map(|(wd, _)| *wd) else { return };
        let left = dirs.get_mut(&wd).map(|e| {
            e.1 -= 1;
            e.1
        });
        if left == Some(0) {
            dirs.remove(&wd);
            let _ = inotify::remove_watch(&self.0.fd, wd);
        }
    }
}

fn run(inner: &Inner, changed: impl Fn(&Path, bool)) {
    let mut buf = [MaybeUninit::<u8>::uninit(); 16 << 10];
    // folder -> (first change, last change, gone)
    let mut waiting: HashMap<PathBuf, (Instant, Instant, bool)> = HashMap::new();
    loop {
        let timeout = if waiting.is_empty() { None } else { Some(Timespec { tv_sec: 0, tv_nsec: 40_000_000 }) };
        let _ = poll(&mut [PollFd::new(&inner.fd, PollFlags::IN)], timeout.as_ref());
        let mut reader = inotify::Reader::new(&inner.fd, &mut buf);
        while let Ok(ev) = reader.next() {
            let dirs = inner.dirs.lock();
            let flags = ev.events();
            let now = Instant::now();
            if flags.contains(ReadFlags::QUEUE_OVERFLOW) {
                // Too much happened to be told one by one: refresh everything on screen.
                for (p, _) in dirs.values() {
                    waiting.entry(p.clone()).or_insert((now, now, false)).1 = now;
                }
                continue;
            }
            // Our own unfinished copies would refresh the folder for every block written.
            if ev.file_name().is_some_and(|n| crate::sys::is_part_name(n.to_bytes())) && !flags.contains(ReadFlags::MOVED_FROM) {
                continue;
            }
            if let Some((p, _)) = dirs.get(&ev.wd()) {
                let gone = flags.intersects(ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT);
                let e = waiting.entry(p.clone()).or_insert((now, now, false));
                e.1 = now;
                e.2 |= gone;
            }
        }
        let now = Instant::now();
        waiting.retain(|p, (first, last, gone)| {
            if now - *last < QUIET && now - *first < LONGEST {
                return true;
            }
            changed(p, *gone);
            false
        });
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
        let w = Watcher::new(move |p, g| tx.send((p.to_path_buf(), g)).unwrap()).unwrap();
        w.add(&d);
        w.add(&d);
        for i in 0..200 {
            std::fs::write(d.join(format!("{i}")), "x").unwrap();
        }
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), (d.clone(), false));
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "200 files are one refresh");
        w.remove(&d);
        std::fs::write(d.join("still watched"), "x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "the second window still watches");
        std::fs::remove_dir_all(&d).unwrap();
        assert!(std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(3)).ok()).any(|(_, g)| g));
    }
}
