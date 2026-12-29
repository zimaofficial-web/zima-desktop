//! Every operation asks the guard, shown on a home folder made for this test. In a program of its own, because the
//! guard learns once where home is. The rules themselves are tested in guard.rs without touching anything.
#![cfg(windows)]

mod common;

use std::ffi::OsStr;
use std::fs;

use zima_files_engine::job::Ctl;
use zima_files_engine::{Kind, ops, trash};

#[test]
fn every_operation_asks_the_guard() {
    common::ordinary_account();
    let t = tempfile::tempdir().unwrap();
    let d = common::real(t.path());
    let home = d.join("users").join("home");
    fs::create_dir_all(home.join(".ssh")).unwrap();
    fs::create_dir_all(home.join("AppData").join("Local")).unwrap();
    fs::create_dir(d.join("to")).unwrap();
    fs::write(home.join(".ssh").join("id"), "key").unwrap();
    unsafe { std::env::set_var("USERPROFILE", &home) };
    let c = || Ctl::unattended(&[]);
    for (p, sure, want) in [(home.clone(), true, Kind::Protected), (home.join("AppData").join("Local"), true, Kind::Protected), (home.join(".ssh"), false, Kind::NeedsConfirmation)] {
        let list = vec![p];
        assert_eq!(ops::delete(&c(), &list, sure).unwrap_err().kind, want);
        assert_eq!(ops::mv(&c(), &list, &d.join("to"), sure).unwrap_err().kind, want);
        assert_eq!(trash::put(&c(), &list, sure).unwrap_err().kind, want);
        assert_eq!(ops::rename(&list[0], OsStr::new("x"), sure).unwrap_err().kind, want);
    }
    assert_eq!(fs::read_to_string(home.join(".ssh").join("id")).unwrap(), "key");
}
