//! Archives: what goes in comes out, and hostile ones can't reach outside their folder.

mod common;

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;

use zima_files_engine::archive::{Format, create, extract, list};
use zima_files_engine::job::Ctl;

fn place() -> tempfile::TempDir {
    common::ordinary_account();
    tempfile::tempdir().unwrap()
}

#[test]
fn round_trips() {
    let t = place();
    let d = t.path();
    fs::create_dir_all(d.join("trip/empty")).unwrap();
    fs::write(d.join("trip/run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(d.join("trip/run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
    fs::write(d.join("trip/été.txt"), "long ".repeat(100_000)).unwrap();
    symlink("run.sh", d.join("trip/link")).unwrap();
    fs::File::open(d.join("trip/run.sh")).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000)).unwrap();
    for f in [Format::Zip, Format::Tar, Format::TarGz, Format::TarBz2, Format::TarXz, Format::TarZst] {
        let name = format!("t{}", f.ending());
        let r = create(&Ctl::default(), &[d.join("trip")], d, OsStr::new(&name), f).unwrap();
        assert!(r.problems.is_empty(), "{f:?} {:?}", r.problems);
        assert_eq!(Format::of(OsStr::new(&name)), Some(f));
        let (_, n, size) = list(&d.join(&name), 100).unwrap();
        assert_eq!(n, 5, "{f:?}");
        assert!(size >= 500_000);
        let out = d.join(format!("out-{f:?}"));
        fs::create_dir(&out).unwrap();
        let r = extract(&Ctl::default(), &d.join(&name), &out).unwrap();
        assert_eq!((r.created, r.problems.len()), (vec!["trip".to_string()], 0), "{f:?}: a single folder comes out as itself");
        assert_eq!(fs::read_to_string(out.join("trip/été.txt")).unwrap().len(), 500_000);
        let m = fs::metadata(out.join("trip/run.sh")).unwrap();
        assert_eq!((m.mode() & 0o777, m.mtime()), (0o755, 1_600_000_000), "{f:?}");
        assert_eq!(fs::read_link(out.join("trip/link")).unwrap(), Path::new("run.sh"));
        assert!(out.join("trip/empty").is_dir());
        // Again: beside, not over.
        assert_eq!(extract(&Ctl::default(), &d.join(&name), &out).unwrap().created, ["trip (2)"]);
    }
}

/// A tar with exactly these entries: (name, type, link target or content).
fn raw_tar(path: &Path, entries: &[(&str, u8, &str)]) {
    let mut out = fs::File::create(path).unwrap();
    for (name, ty, data) in entries {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0006777");
        h[108..115].copy_from_slice(b"0000000");
        h[116..123].copy_from_slice(b"0000000");
        let body = if *ty == b'0' { data.as_bytes() } else { b"" };
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h[136..147].copy_from_slice(b"00000000000");
        h[156] = *ty;
        if *ty != b'0' {
            h[157..157 + data.len()].copy_from_slice(data.as_bytes());
        }
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.write_all(&h).unwrap();
        let mut b = body.to_vec();
        b.resize(body.len().div_ceil(512) * 512, 0);
        out.write_all(&b).unwrap();
    }
    out.write_all(&[0u8; 1024]).unwrap();
}

#[test]
fn hostile_tar_stays_inside() {
    let t = place();
    let d = t.path();
    let victim = d.join("victim");
    fs::create_dir(&victim).unwrap();
    fs::write(victim.join("file"), "safe").unwrap();
    let out = d.join("a/b/out");
    fs::create_dir_all(&out).unwrap();
    let v = victim.to_str().unwrap().to_string();
    // "Absolute" names point into this test's own folder, so even a broken extractor harms nothing else.
    let absolute = d.join("absolute").to_str().unwrap().to_string();
    raw_tar(
        &d.join("evil.tar"),
        &[
            ("good.txt", b'0', "fine"),
            ("../../../victim/up", b'0', "bad"),
            (&absolute, b'0', "bad"),
            // A link to outside, then a file through it.
            ("door", b'2', &v),
            ("door/through", b'0', "bad"),
            ("rel", b'2', "../../../../victim"),
            ("rel/file", b'0', "bad"),
            ("sub/ok", b'2', "../good.txt"),
            ("steal", b'1', "../../../victim/file"),
            ("dev", b'3', ""),
            ("suid", b'0', "x"),
        ],
    );
    let r = extract(&Ctl::default(), &d.join("evil.tar"), &out).unwrap();
    let e = out.join("evil");
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(victim.join("file")).unwrap(), "safe");
    assert!(!Path::new(&absolute).exists());
    assert_eq!(fs::read_to_string(e.join("sub/ok")).unwrap(), "fine", "an honest link works");
    assert!(!e.join("door").is_symlink() && !e.join("rel").is_symlink() && !e.join("dev").exists() && !e.join("steal").exists());
    assert_eq!(fs::metadata(e.join("suid")).unwrap().mode() & 0o7000, 0, "no set-user-ID");
    assert!(r.problems.len() >= 5, "and says what it left out: {:?}", r.problems);
}

#[test]
fn hostile_zip_stays_inside() {
    let t = place();
    let d = t.path();
    let mut z = zip::ZipWriter::new(fs::File::create(d.join("evil.zip")).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    let absolute = d.join("absolute").to_str().unwrap().to_string();
    for n in ["ok.txt", "../up.txt", &absolute, "a/../../b.txt"] {
        z.start_file(n, o).unwrap();
        z.write_all(b"x").unwrap();
    }
    z.add_symlink("door", "../..", o).unwrap();
    z.finish().unwrap();
    fs::create_dir(d.join("out")).unwrap();
    let r = extract(&Ctl::default(), &d.join("evil.zip"), &d.join("out")).unwrap();
    assert_eq!(r.created, ["ok.txt"]);
    assert_eq!(fs::read_dir(d).unwrap().count(), 2);
    assert_eq!(fs::read_dir(d.join("out")).unwrap().count(), 1, "no leftovers");
    assert_eq!(r.problems.len(), 4, "{:?}", r.problems);
}

#[test]
fn broken_archives_fail_cleanly() {
    let t = place();
    let d = t.path();
    fs::write(d.join("data"), (0..300_000u32).flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()).collect::<Vec<_>>()).unwrap();
    fs::create_dir(d.join("out")).unwrap();
    for f in [Format::Zip, Format::TarGz, Format::TarXz, Format::TarZst, Format::TarBz2] {
        let n = d.join(format!("x{}", f.ending()));
        create(&Ctl::default(), &[d.join("data")], d, n.file_name().unwrap(), f).unwrap();
        let mut b = fs::read(&n).unwrap();
        let half = b.len() / 2;
        b[half..half + 64].fill(0xAA);
        fs::write(&n, &b).unwrap();
        assert!(extract(&Ctl::default(), &n, &d.join("out")).is_err(), "{f:?}: damage must be noticed");
        b.truncate(half);
        fs::write(&n, &b).unwrap();
        assert!(extract(&Ctl::default(), &n, &d.join("out")).is_err(), "{f:?} cut short");
        assert_eq!(fs::read_dir(d.join("out")).unwrap().count(), 0, "{f:?}: nothing half-extracted stays");
    }
    fs::write(d.join("nota.7z"), "hello").unwrap();
    assert!(extract(&Ctl::default(), &d.join("nota.7z"), &d.join("out")).is_err());
}

#[test]
fn does_not_pack_itself() {
    let t = place();
    let d = t.path().join("f");
    fs::create_dir(&d).unwrap();
    fs::write(d.join("a"), "a").unwrap();
    create(&Ctl::default(), &[d.clone()], &d, OsStr::new("self.tar"), Format::Tar).unwrap();
    assert_eq!(list(&d.join("self.tar"), 10).unwrap().1, 2);
}

#[test]
fn opens_7z() {
    let t = place();
    let d = t.path();
    fs::create_dir(d.join("in")).unwrap();
    fs::write(d.join("in/hello.txt"), "seven").unwrap();
    let mut w = sevenz_rust2::ArchiveWriter::create(d.join("x.7z")).unwrap();
    w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file("in/hello.txt"), Some(&b"seven"[..])).unwrap();
    w.finish().unwrap();
    fs::create_dir(d.join("out")).unwrap();
    let r = extract(&Ctl::default(), &d.join("x.7z"), &d.join("out")).unwrap();
    assert!(r.problems.is_empty() && r.created.len() == 1, "{r:?}");
    let out = d.join("out").join(&r.created[0]);
    let f = if out.is_dir() { out.join("hello.txt") } else { out };
    assert_eq!(fs::read_to_string(f).unwrap(), "seven");
}
