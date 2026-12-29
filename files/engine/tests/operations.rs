//! Real files, real folders: every operation as the app uses it. Everything happens inside temporary folders.

mod common;

use std::ffi::OsStr;
use std::fs;
#[cfg(target_os = "linux")]
use std::os::unix::{ffi::OsStrExt, fs::{MetadataExt, PermissionsExt}};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::sync::{Mutex, MutexGuard};

use common::{meta, symlink};
use zima_files_engine::job::{AskKind as A, Choice as C, Ctl};
use zima_files_engine::ops::{self, New};
use zima_files_engine::Kind;
#[cfg(target_os = "linux")]
use zima_files_engine::trash;

struct Place {
    _t: tempfile::TempDir,
    d: PathBuf,
}
impl Place {
    fn new() -> Place {
        common::ordinary_account();
        let t = tempfile::tempdir().unwrap();
        let d = common::real(t.path());
        Place { _t: t, d }
    }
    /// Another file system, when this computer has one to offer: /dev/shm, or the folder named for it on Windows.
    fn elsewhere(&self) -> Option<tempfile::TempDir> {
        let at = std::env::var_os("ZIMA_TEST_OTHER_DRIVE").unwrap_or("/dev/shm".into());
        let t = tempfile::tempdir_in(at).ok()?;
        (meta(t.path()).dev != meta(&self.d).dev).then_some(t)
    }
    fn p(&self, s: &str) -> PathBuf {
        self.d.join(s)
    }
    fn file(&self, s: &str, text: &str) -> PathBuf {
        let p = self.p(s);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }
    fn dir(&self, s: &str) -> PathBuf {
        fs::create_dir_all(self.p(s)).unwrap();
        self.p(s)
    }
    fn read(&self, s: &str) -> String {
        fs::read_to_string(self.p(s)).unwrap_or_else(|e| panic!("{s}: {e}"))
    }
}

/// Every path below `d`, sorted.
fn tree(d: &Path) -> Vec<String> {
    fn go(d: &Path, base: &Path, v: &mut Vec<String>) {
        for e in fs::read_dir(d).unwrap().flatten() {
            v.push(e.path().strip_prefix(base).unwrap().display().to_string().replace('\\', "/"));
            if e.file_type().unwrap().is_dir() {
                go(&e.path(), base, v);
            }
        }
    }
    let mut v = Vec::new();
    go(d, d, &mut v);
    v.sort();
    v
}

#[cfg(target_os = "linux")]
/// The home folder belongs to the whole process: tests that use it take turns, each with its own.
static HOME: Mutex<()> = Mutex::new(());
#[cfg(target_os = "linux")]
fn own_home(p: &Place) -> MutexGuard<'static, ()> {
    let g = HOME.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        std::env::set_var("HOME", p.dir("home"));
        std::env::set_var("XDG_DATA_HOME", p.p("home/.local/share"));
    }
    g
}

#[test]
fn copies_everything_about_a_folder() {
    let t = Place::new();
    t.file("src/a.txt", "hello");
    t.file("src/deep/er/b", "x");
    #[cfg(target_os = "linux")]
    fs::set_permissions(t.p("src/a.txt"), PermissionsExt::from_mode(0o4750)).unwrap();
    common::set_time(t.p("src/a.txt"), 1_500_000_000_123_456_700);
    symlink("a.txt", t.p("src/link"));
    symlink("/nowhere/at/all", t.p("src/broken"));
    fs::hard_link(t.p("src/a.txt"), t.p("src/deep/twin")).unwrap();
    #[cfg(target_os = "linux")]
    fs::write(t.d.join("src").join(OsStr::from_bytes(b"caf\xe9")), "bytes").unwrap();
    #[cfg(windows)]
    fs::write(t.d.join("src").join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0x61, 0xD800])), "half a character").unwrap();
    #[cfg(target_os = "linux")]
    rustix::fs::mknodat(rustix::fs::CWD, t.p("src/pipe"), rustix::fs::FileType::Fifo, rustix::fs::Mode::RUSR, 0).unwrap();
    common::set_time(t.p("src/deep"), 1_400_000_000_000_000_000);
    let to = t.dir("dst");
    let ctl = Ctl::default();
    let r = ops::copy(&ctl, &[t.p("src")], &to).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(tree(&t.p("src")), tree(&t.p("dst/src")));
    let m = meta(t.p("dst/src/a.txt"));
    #[cfg(target_os = "linux")]
    assert_eq!(m.mode & 0o7777, 0o750, "permissions kept, set-user-ID dropped");
    assert_eq!((m.mtime, m.mtime_ns), (1_500_000_000, 123_456_700));
    assert_eq!(meta(t.p("dst/src/deep")).mtime, 1_400_000_000);
    assert!(m.ino != 0);
    assert_eq!(m.ino, meta(t.p("dst/src/deep/twin")).ino, "two names stay one file");
    assert_eq!(fs::read_link(t.p("dst/src/broken")).unwrap(), Path::new("/nowhere/at/all"));
    use std::sync::atomic::Ordering::Relaxed;
    assert_eq!(ctl.bytes.load(Relaxed), ctl.bytes_total.load(Relaxed));
    assert_eq!(ctl.items.load(Relaxed), ctl.items_total.load(Relaxed));
}

#[cfg(target_os = "linux")]
#[test]
fn big_and_sparse_files_arrive_whole() {
    let t = Place::new();
    let mut data = vec![0u8; 21 << 20];
    data.iter_mut().enumerate().for_each(|(i, b)| *b = (i * 7 + i / 1000) as u8);
    fs::write(t.p("big"), &data).unwrap();
    let f = fs::File::create(t.p("sparse")).unwrap();
    f.set_len(300 << 20).unwrap();
    use std::os::unix::fs::FileExt;
    f.write_all_at(b"middle", 150 << 20).unwrap();
    f.write_all_at(b"end", (300 << 20) - 3).unwrap();
    let far = t.elsewhere();
    for to in [Some(t.dir("dst")), far.as_ref().map(|f| f.path().to_path_buf())].into_iter().flatten() {
        ops::copy(&Ctl::default(), &[t.p("big"), t.p("sparse")], &to).unwrap();
        assert!(fs::read(to.join("big")).unwrap() == data);
        let m = fs::metadata(to.join("sparse")).unwrap();
        assert_eq!(m.len(), 300 << 20);
        assert!(m.blocks() * 512 < 10 << 20, "holes stay holes: {} blocks", m.blocks());
        let mut b = [0u8; 6];
        fs::File::open(to.join("sparse")).unwrap().read_exact_at(&mut b, 150 << 20).unwrap();
        assert_eq!(&b, b"middle");
    }
    // Files whose size says 0 but that have content.
    ops::copy(&Ctl::default(), &["/proc/self/status".into()], &t.p("dst")).unwrap();
    assert!(t.read("dst/status").contains("Name:"));
}

#[test]
fn what_happens_when_a_name_is_taken() {
    let t = Place::new();
    t.file("src/f/one", "new");
    t.file("src/f/two", "new");
    t.file("dst/f/one", "old");
    t.file("dst/f/three", "old");
    let go = |answers: &[(A, C)]| ops::copy(&Ctl::unattended(answers), &[t.p("src/f")], &t.p("dst"));
    assert_eq!(go(&[]).unwrap_err().kind, Kind::Exists, "never replaces unasked");
    assert_eq!(t.read("dst/f/one"), "old");
    go(&[(A::FolderExists, C::Merge), (A::FileExists, C::Skip)]).unwrap();
    assert_eq!((t.read("dst/f/one"), t.read("dst/f/two"), t.read("dst/f/three")), ("old".into(), "new".into(), "old".into()));
    go(&[(A::FolderExists, C::Merge), (A::FileExists, C::KeepBoth)]).unwrap();
    assert_eq!((t.read("dst/f/one"), t.read("dst/f/one (2)")), ("old".into(), "new".into()));
    let r = go(&[(A::FolderExists, C::Merge), (A::FileExists, C::Replace)]).unwrap();
    assert_eq!(t.read("dst/f/one"), "new");
    assert!(r.undo.is_none(), "a merge can't be undone, so it isn't offered");
    go(&[(A::FolderExists, C::KeepBoth)]).unwrap();
    assert_eq!(t.read("dst/f (2)/one"), "new");
    // Copying next to itself makes a second copy without a question.
    ops::copy(&Ctl::unattended(&[]), &[t.p("src/f")], &t.p("src")).unwrap();
    assert_eq!(t.read("src/f (2)/two"), "new");
    // A file never replaces a folder.
    t.file("dst2/f", "file");
    assert!(ops::copy(&Ctl::unattended(&[(A::DifferentType, C::Replace), (A::FileExists, C::Replace)]), &[t.p("src/f")], &t.p("dst2")).is_err());
    assert_eq!(t.read("dst2/f"), "file");
}

#[test]
fn never_into_itself() {
    let t = Place::new();
    t.file("a/b/c", "x");
    symlink(t.p("a/b"), t.p("door"));
    for to in ["a", "a/b", "door"] {
        assert!(ops::copy(&Ctl::unattended(&[]), &[t.p("a")], &t.p(to)).is_err(), "{to}");
        assert!(ops::mv(&Ctl::unattended(&[]), &[t.p("a")], &t.p(to), false).is_err(), "{to}");
    }
    assert_eq!(tree(&t.p("a")), ["b", "b/c"]);
}

#[test]
fn moves_on_one_drive_and_between_two() {
    let t = Place::new();
    t.file("src/f/x", "1");
    symlink("x", t.p("src/f/l"));
    t.dir("dst");
    let ino = meta(t.p("src/f/x")).ino;
    let r = ops::mv(&Ctl::default(), &[t.p("src/f")], &t.p("dst"), false).unwrap();
    assert_eq!(meta(t.p("dst/f/x")).ino, ino, "only the name moved");
    assert!(!t.p("src/f").exists());
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert_eq!((t.read("src/f/x"), t.p("dst/f").exists()), ("1".into(), false));
    let Some(far) = t.elsewhere() else { return };
    let r = ops::mv(&Ctl::default(), &[t.p("src/f")], far.path(), false).unwrap();
    assert_eq!((fs::read_to_string(far.path().join("f/l")).unwrap(), t.p("src/f").exists()), ("1".into(), false));
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert_eq!(t.read("src/f/x"), "1");
    // Something skipped on the way keeps the original.
    fs::create_dir(far.path().join("f")).unwrap();
    fs::write(far.path().join("f/x"), "theirs").unwrap();
    ops::mv(&Ctl::unattended(&[(A::FolderExists, C::Merge), (A::FileExists, C::Skip)]), &[t.p("src/f")], far.path(), false).unwrap();
    assert_eq!((t.read("src/f/x"), fs::read_to_string(far.path().join("f/x")).unwrap()), ("1".into(), "theirs".into()));
    assert!(!t.p("src/f/l").exists() && far.path().join("f/l").is_symlink());
}

#[test]
fn stopping_leaves_no_half_files() {
    let t = Place::new();
    fs::write(t.p("big"), vec![1u8; 200 << 20]).unwrap();
    let Some(to) = t.elsewhere() else { return };
    let jobs = zima_files_engine::job::Jobs::new(|_| {});
    let (src, dst) = (t.p("big"), to.path().to_path_buf());
    let id = jobs.start("copy", "c".into(), move |c| ops::copy(c, &[src], &dst));
    while jobs.snapshot(id).unwrap().bytes == 0 {
        std::thread::yield_now();
    }
    jobs.cancel(id).unwrap();
    while !jobs.active().is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(jobs.snapshot(id).unwrap().state, zima_files_engine::job::State::Stopped);
    assert!(tree(to.path()).is_empty(), "{:?}", tree(to.path()));
    assert_eq!(fs::metadata(t.p("big")).unwrap().len(), 200 << 20);
}

#[test]
fn deletes_the_link_not_what_it_points_to() {
    let t = Place::new();
    t.file("keep/precious", "p");
    t.file("gone/a/b", "x");
    symlink(t.p("keep"), t.p("gone/door"));
    symlink(t.p("keep"), t.p("door"));
    // Neither stops a delete the person asked for.
    #[cfg(target_os = "linux")]
    fs::set_permissions(t.p("gone/a/b"), PermissionsExt::from_mode(0o000)).unwrap();
    #[cfg(windows)]
    zima_files_engine::sys::set_attributes(&t.p("gone/a/b"), 1).unwrap();
    ops::delete(&Ctl::default(), &[t.p("gone"), t.p("door")], false).unwrap();
    assert_eq!(tree(&t.d), ["keep", "keep/precious"]);
}

#[cfg(target_os = "linux")]
/// The rules themselves are tested in guard.rs without touching anything. Here: every operation asks them, shown on a
/// home folder made for this test.
#[test]
fn every_operation_asks_the_guard() {
    let t = Place::new();
    let _home = own_home(&t);
    t.file("home/.ssh/id", "key");
    t.dir("to");
    let (home, ssh) = (vec![t.p("home")], vec![t.p("home/.ssh")]);
    let c = || Ctl::unattended(&[]);
    for (list, sure, want) in [(&home, true, Kind::Protected), (&ssh, false, Kind::NeedsConfirmation)] {
        assert_eq!(ops::delete(&c(), list, sure).unwrap_err().kind, want);
        assert_eq!(ops::mv(&c(), list, &t.p("to"), sure).unwrap_err().kind, want);
        assert_eq!(trash::put(&c(), list, sure).unwrap_err().kind, want);
        assert_eq!(ops::rename(&list[0], OsStr::new("x"), sure).unwrap_err().kind, want);
    }
    assert_eq!(t.read("home/.ssh/id"), "key");
}

#[cfg(target_os = "linux")]
#[test]
fn trash_and_back() {
    let t = Place::new();
    let _home = own_home(&t);
    t.file("home/docs/a b%.txt", "1");
    t.file("home/docs/sub/a b%.txt", "2");
    let r = trash::put(&Ctl::default(), &[t.p("home/docs/a b%.txt"), t.p("home/docs/sub/a b%.txt")], false).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert_eq!(tree(&t.p("home/.local/share/Trash/files")), ["a b% (2).txt", "a b%.txt"]);
    let note = t.read("home/.local/share/Trash/info/a b%.txt.trashinfo");
    assert!(note.starts_with("[Trash Info]\nPath=/") && note.contains("a%20b%25.txt\nDeletionDate=20"), "{note}");
    assert_eq!(fs::metadata(t.p("home/.local/share/Trash")).unwrap().mode() & 0o777, 0o700);
    let l = trash::list();
    assert_eq!(l.len(), 2);
    assert!(l.iter().all(|i| i.name == "a b%.txt"), "the real name, not the numbered one");
    // Its old place is taken: nothing is overwritten.
    t.file("home/docs/a b%.txt", "newer");
    let first = l.iter().find(|i| i.original_folder.ends_with("docs")).unwrap();
    assert!(trash::restore_all(&Ctl::unattended(&[]), &[first.path.clone().into()]).is_err());
    assert_eq!(t.read("home/docs/a b%.txt"), "newer");
    fs::remove_dir_all(t.p("home/docs")).unwrap();
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert_eq!((t.read("home/docs/a b%.txt"), t.read("home/docs/sub/a b%.txt")), ("1".into(), "2".into()));
    assert!(trash::list().is_empty() && tree(&t.p("home/.local/share/Trash/info")).is_empty());
    // For good: only what is in the Trash, named one by one (emptying would reach every drive's Trash).
    trash::put(&Ctl::default(), &[t.p("home/docs")], false).unwrap();
    assert!(trash::erase(&Ctl::default(), Some(&[t.p("home")])).is_err(), "only things in the Trash can be erased this way");
    let lying = t.p("home/.local/share/Trash/files/docs");
    assert!(trash::put(&Ctl::unattended(&[]), &[lying.clone()], false).is_err());
    trash::erase(&Ctl::default(), Some(&[lying])).unwrap();
    assert_eq!(tree(&t.p("home/.local/share/Trash")), ["files", "info"]);
    // A note someone else wrote can't send a file through "..".
    t.file("home/.local/share/Trash/files/x", "");
    t.file("home/.local/share/Trash/info/x.trashinfo", "[Trash Info]\nPath=/tmp/../etc/x\nDeletionDate=2026-01-01T00:00:00\n");
    assert!(trash::list().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn undo_of_a_copy_goes_to_the_trash() {
    let t = Place::new();
    let _home = own_home(&t);
    t.file("home/a", "1");
    t.dir("home/to");
    let r = ops::copy(&Ctl::default(), &[t.p("home/a")], &t.p("home/to")).unwrap();
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert!(!t.p("home/to/a").exists() && t.p("home/a").exists());
    assert_eq!(trash::list().len(), 1);
}

#[test]
fn renames_one_and_many() {
    let t = Place::new();
    t.file("a.txt", "a");
    t.file("b.txt", "b");
    let r = |from: &str, to: &str| ops::rename(&t.p(from), OsStr::new(to), false);
    assert_eq!(r("a.txt", "b.txt").unwrap_err().kind, Kind::Exists);
    for bad in ["", ".", "..", "x/y", "a\0b", &"n".repeat(256)] {
        assert_eq!(r("a.txt", bad).unwrap_err().kind, Kind::Invalid, "{bad:?}");
    }
    r("a.txt", "A.txt").unwrap();
    assert_eq!(tree(&t.d), ["A.txt", "b.txt"]);
    // A chain that would trip over itself done one by one.
    for i in 1..=3 {
        t.file(&format!("n/{i}.jpg"), &i.to_string());
    }
    let list: Vec<PathBuf> = [2, 3, 1].iter().map(|i| t.p(&format!("n/{i}.jpg"))).collect();
    let out = ops::rename_many(&Ctl::default(), &list, "{n}", "", "").unwrap();
    assert_eq!((t.read("n/1.jpg"), t.read("n/2.jpg"), t.read("n/3.jpg")), ("2".into(), "3".into(), "1".into()));
    assert!(out.undo.is_some());
    ops::rename_many(&Ctl::default(), &[t.p("n/1.jpg")], "trip {name}{n}", "", "").unwrap();
    assert_eq!(t.read("n/trip 11.jpg"), "2");
    ops::rename_many(&Ctl::default(), &[t.p("n/2.jpg"), t.p("n/3.jpg")], "", ".jpg", ".jpeg").unwrap();
    assert_eq!(tree(&t.p("n")), ["2.jpeg", "3.jpeg", "trip 11.jpg"]);
    assert!(ops::rename_plan(&[t.p("n/2.jpeg"), t.p("n/3.jpeg")], "same", "", "").is_err());
    assert!(ops::rename_plan(&[t.p("n/2.jpeg")], "", "2", "3").is_err(), "3.jpeg is someone else's");
}

#[test]
fn creates_files_folders_and_links() {
    let t = Place::new();
    let c = |n: &str, w, target: Option<&Path>, number| ops::create(&t.d, OsStr::new(n), w, target, number);
    c("New folder", New::Folder, None, true).unwrap();
    assert!(c("New folder", New::Folder, None, true).unwrap().ends_with("New folder (2)"));
    c("f.txt", New::File, None, false).unwrap();
    assert_eq!(c("f.txt", New::File, None, false).unwrap_err().kind, Kind::Exists);
    c("s", New::SymbolicLink, Some(&t.p("f.txt")), false).unwrap();
    c("h", New::HardLink, Some(&t.p("f.txt")), false).unwrap();
    assert_eq!(zima_files_engine::meta::properties(&t.p("h")).unwrap().links, 2);
    assert_eq!(c("hd", New::HardLink, Some(&t.p("New folder")), false).unwrap_err().kind, Kind::Unsupported);
}

#[cfg(target_os = "linux")]
#[test]
fn respects_permissions() {
    let t = Place::new();
    t.file("locked/secret", "s");
    t.file("mine/x", "x");
    t.file("mixed/ok", "ok");
    let no = t.file("mixed/no", "no");
    fs::set_permissions(&no, PermissionsExt::from_mode(0o000)).unwrap();
    fs::set_permissions(t.p("locked"), PermissionsExt::from_mode(0o555)).unwrap();
    let c = || Ctl::unattended(&[]);
    assert_eq!(ops::delete(&c(), &[t.p("locked/secret")], false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::rename(&t.p("locked/secret"), OsStr::new("open"), false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::create(&t.p("locked"), OsStr::new("n"), New::File, None, false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::copy(&c(), &[t.p("mine/x")], &t.p("locked")).unwrap_err().kind, Kind::PermissionDenied);
    let r = ops::copy(&Ctl::unattended(&[(A::Problem, C::Skip)]), &[t.p("mixed")], &t.p("mine")).unwrap();
    assert_eq!((r.problems.len(), t.read("mine/mixed/ok").as_str()), (1, "ok"), "what can't be read is reported, not hidden");
    assert_eq!(t.read("locked/secret"), "s");
    fs::set_permissions(t.p("locked"), PermissionsExt::from_mode(0o755)).unwrap();
}
