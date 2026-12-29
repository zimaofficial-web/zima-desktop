//! What only Windows has: the Recycle Bin, drive letters, access lists, junctions, long and odd names.
#![cfg(windows)]

mod common;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use zima_files_engine::job::{AskKind as A, Choice as C, Ctl};
use zima_files_engine::ops::{self, New};
use zima_files_engine::{Kind, meta, paths, sys, trash};

fn place() -> (tempfile::TempDir, PathBuf) {
    common::ordinary_account();
    let t = tempfile::tempdir().unwrap();
    let d = common::real(t.path());
    (t, d)
}
fn wine() -> bool {
    std::env::var_os("ZIMA_TEST_WINE").is_some()
}
fn run(program: &str, args: &[&OsStr]) {
    let o = Command::new(program).args(args).output().unwrap();
    assert!(o.status.success(), "{program} {args:?}: {}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}
fn lying(original: &Path) -> Option<trash::Item> {
    trash::list().into_iter().find(|i| i.original == paths::display(original))
}

#[test]
fn recycle_bin_and_back() {
    let (_t, d) = place();
    if wine() {
        return;
    }
    fs::create_dir_all(d.join("docs/sub")).unwrap();
    let (a, b) = (d.join("docs").join("a b%.txt"), d.join("docs").join("sub"));
    fs::write(&a, "1").unwrap();
    fs::write(b.join("x"), "22").unwrap();
    let r = trash::put(&Ctl::default(), &[a.clone(), b.clone()], false).unwrap();
    assert!(r.problems.is_empty() && !a.exists() && !b.exists(), "{:?}", r.problems);
    let (ia, ib) = (lying(&a).expect("in the bin"), lying(&b).unwrap());
    assert_eq!((ia.name.as_str(), ia.size, ia.folder, ib.folder), ("a b%.txt", 1, false, true));
    // Its old place is taken: nothing is overwritten.
    fs::write(&a, "newer").unwrap();
    let at = |i: &trash::Item| paths::decode(&i.path).unwrap();
    assert!(trash::restore_all(&Ctl::unattended(&[]), &[at(&ia)]).is_err());
    assert_eq!(fs::read_to_string(&a).unwrap(), "newer");
    fs::remove_dir_all(d.join("docs")).unwrap();
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert_eq!((fs::read_to_string(&a).unwrap(), fs::read_to_string(b.join("x")).unwrap()), ("1".into(), "22".into()));
    assert!(lying(&a).is_none() && lying(&b).is_none());
    // For good, one by one (emptying would reach everything in the bin).
    trash::put(&Ctl::default(), &[a.clone()], false).unwrap();
    let i = lying(&a).unwrap();
    assert!(trash::erase(&Ctl::default(), Some(&[d.join("docs")])).is_err(), "only things in the bin can be erased this way");
    assert!(trash::put(&Ctl::unattended(&[]), &[at(&i)], false).is_err());
    trash::erase(&Ctl::default(), Some(&[at(&i)])).unwrap();
    assert!(lying(&a).is_none() && sys::lstat(&at(&i)).is_err());
}

#[test]
fn undo_of_a_copy_goes_to_the_bin() {
    let (_t, d) = place();
    if wine() {
        return;
    }
    fs::write(d.join("a"), "1").unwrap();
    fs::create_dir(d.join("to")).unwrap();
    let r = ops::copy(&Ctl::default(), &[d.join("a")], &d.join("to")).unwrap();
    r.undo.unwrap().run(&Ctl::default()).unwrap();
    assert!(!d.join("to").join("a").exists() && d.join("a").exists());
    let i = lying(&d.join("to").join("a")).unwrap();
    trash::erase(&Ctl::default(), Some(&[paths::decode(&i.path).unwrap()])).unwrap();
}

#[test]
fn junctions_are_links() {
    let (_t, d) = place();
    if wine() {
        return;
    }
    fs::create_dir_all(d.join("keep")).unwrap();
    fs::write(d.join("keep").join("precious"), "p").unwrap();
    fs::create_dir(d.join("gone")).unwrap();
    run("cmd", &["/c".as_ref(), "mklink".as_ref(), "/J".as_ref(), d.join("gone").join("door").as_os_str(), d.join("keep").as_os_str()]);
    assert_eq!(sys::lstat(&d.join("gone").join("door")).unwrap().kind, sys::FileKind::Link);
    ops::copy(&Ctl::default(), &[d.join("gone")], &d.join("keep")).unwrap();
    assert_eq!(sys::lstat(&d.join("keep").join("gone").join("door")).unwrap().kind, sys::FileKind::Link, "copied as a junction, not what is behind it");
    ops::delete(&Ctl::default(), &[d.join("gone")], false).unwrap();
    assert_eq!(fs::read_to_string(d.join("keep").join("precious")).unwrap(), "p");
}

#[test]
fn long_and_odd_names() {
    let (_t, d) = place();
    // 40 levels of 20 letters: far beyond the old limit of 260.
    let mut p = d.clone();
    for i in 0..40 {
        ops::create(&p, OsStr::new(&format!("{i:02}{}", "x".repeat(18))), New::Folder, None, false).unwrap();
        p.push(format!("{i:02}{}", "x".repeat(18)));
    }
    ops::create(&p, OsStr::new("f.txt"), New::File, None, false).unwrap();
    fs::create_dir(d.join("to")).unwrap();
    let top = d.join(format!("00{}", "x".repeat(18)));
    let r = ops::copy(&Ctl::default(), &[top.clone()], &d.join("to")).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
    assert!(sys::stat(&d.join("to").join(p.strip_prefix(&d).unwrap()).join("f.txt")).is_ok());
    ops::delete(&Ctl::default(), &[top, d.join("to")], false).unwrap();
    assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
    if wine() {
        return;
    }
    // Names other programs left that Windows' own tools can't handle: visible, and they can be renamed and deleted.
    let odd = |n: &str| PathBuf::from(format!(r"\\?\{}\{n}", d.display()));
    for n in ["aux", "dot.", "space "] {
        fs::write(odd(n), n).unwrap();
    }
    fs::write(d.join("dot"), "the neighbour").unwrap();
    ops::rename(&d.join("aux"), OsStr::new("fine"), false).unwrap();
    assert_eq!(fs::read_to_string(d.join("fine")).unwrap(), "aux");
    assert_eq!(trash::put(&Ctl::unattended(&[]), &[d.join("dot.")], false).unwrap_err().kind, Kind::Unsupported);
    ops::delete(&Ctl::default(), &[d.join("dot."), d.join("space ")], false).unwrap();
    assert_eq!(fs::read_to_string(d.join("dot")).unwrap(), "the neighbour");
    assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
}

#[test]
fn respects_permissions() {
    let (_t, d) = place();
    if wine() {
        return;
    }
    for f in ["locked", "mine", "mixed"] {
        fs::create_dir(d.join(f)).unwrap();
    }
    for (f, t) in [("locked/secret", "s"), ("mine/x", "x"), ("mixed/ok", "ok"), ("mixed/no", "no")] {
        fs::write(d.join(f.replace('/', r"\")), t).unwrap();
    }
    let me = OsString::from(std::env::var("USERNAME").unwrap());
    let rule = |r: &str| {
        let mut m = me.clone();
        m.push(r);
        m
    };
    let locked = d.join("locked");
    // Nobody may write, add, delete or rename here.
    run("icacls", &[locked.as_os_str(), "/deny".as_ref(), &rule(":(OI)(CI)(WD,AD,WEA,WA,DE,DC)")]);
    run("icacls", &[d.join("mixed").join("no").as_os_str(), "/deny".as_ref(), &rule(":(R)")]);
    let c = || Ctl::unattended(&[]);
    let secret = locked.join("secret");
    assert_eq!(ops::delete(&c(), &[secret.clone()], false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(trash::put(&c(), &[secret.clone()], false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::rename(&secret, OsStr::new("open"), false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::create(&locked, OsStr::new("n"), New::File, None, false).unwrap_err().kind, Kind::PermissionDenied);
    assert_eq!(ops::copy(&c(), &[d.join("mine").join("x")], &locked).unwrap_err().kind, Kind::PermissionDenied);
    let r = ops::copy(&Ctl::unattended(&[(A::Problem, C::Skip)]), &[d.join("mixed")], &d.join("mine")).unwrap();
    assert_eq!((r.problems.len(), fs::read_to_string(d.join("mine").join("mixed").join("ok")).unwrap().as_str()), (1, "ok"), "what can't be read is reported, not hidden");
    assert_eq!(fs::read_to_string(&secret).unwrap(), "s");
    assert!(meta::properties(&locked).unwrap().access.iter().any(|a| !a.allow), "the Properties window shows the refusal");
    run("icacls", &[locked.as_os_str(), "/remove:d".as_ref(), &me]);
    run("icacls", &[d.join("mixed").join("no").as_os_str(), "/remove:d".as_ref(), &me]);
}

/// A program that holds a file is named as the reason, and nothing is lost.
#[test]
fn files_in_use() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_t, d) = place();
    fs::write(d.join("open.doc"), "x").unwrap();
    let held = fs::OpenOptions::new().read(true).write(true).share_mode(1).open(d.join("open.doc")).unwrap();
    let c = || Ctl::unattended(&[]);
    assert_eq!(ops::rename(&d.join("open.doc"), OsStr::new("b"), false).unwrap_err().kind, Kind::Busy);
    assert_eq!(ops::delete(&c(), &[d.join("open.doc")], false).unwrap_err().kind, Kind::Busy);
    if !wine() {
        assert_eq!(trash::put(&c(), &[d.join("open.doc")], false).unwrap_err().kind, Kind::Busy);
    }
    drop(held);
    ops::delete(&c(), &[d.join("open.doc")], false).unwrap();
}

/// Hidden streams travel with a copy, and "came from the internet" reaches what is unpacked.
#[test]
fn the_internet_mark_survives() {
    let (_t, d) = place();
    if wine() {
        return;
    }
    let mark = |p: &Path| {
        let mut s = p.as_os_str().to_os_string();
        s.push(":Zone.Identifier");
        PathBuf::from(s)
    };
    fs::write(d.join("setup.txt"), "x").unwrap();
    zima_files_engine::archive::create(&Ctl::default(), &[d.join("setup.txt")], &d, OsStr::new("got.zip"), zima_files_engine::archive::Format::Zip).unwrap();
    fs::write(mark(&d.join("got.zip")), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    fs::create_dir(d.join("to")).unwrap();
    ops::copy(&Ctl::default(), &[d.join("got.zip")], &d.join("to")).unwrap();
    assert!(fs::read_to_string(mark(&d.join("to").join("got.zip"))).unwrap().contains("ZoneId=3"));
    zima_files_engine::archive::extract(&Ctl::default(), &d.join("to").join("got.zip"), &d.join("to")).unwrap();
    assert!(fs::read_to_string(mark(&d.join("to").join("setup.txt"))).unwrap().contains("ZoneId=3"));
    assert!(meta::properties(&d.join("to").join("setup.txt")).unwrap().downloaded);
}
