//! Measures the engine on this computer: `cargo run --release -p zima-files-engine --example bench [files] [folder]`.
//! Makes its own files in a temporary folder and removes them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use zima_files_engine::job::Ctl;
use zima_files_engine::listing::{Listing, SortBy, View};
use zima_files_engine::{archive, checksum, duplicates, index, ops, query, search, usage};

fn memory() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let g = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok()).unwrap_or(0) / 1024;
    (g("VmRSS"), g("VmHWM"))
}
fn show(what: &str, t: Duration, note: String) {
    println!("| {what} | {:.1} ms | {note} |", t.as_secs_f64() * 1000.0);
}
fn wait(l: &Arc<Listing>) {
    while l.rows(0, 1).loading {
        std::thread::sleep(Duration::from_micros(200));
    }
}
fn cold() -> bool {
    std::process::Command::new("sync").status().is_ok() && std::fs::write("/proc/sys/vm/drop_caches", "3").is_ok()
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1_000_000);
    let base = std::env::args().nth(2).map_or_else(std::env::temp_dir, PathBuf::from);
    let tmp = tempfile::tempdir_in(&base).unwrap();
    let d = tmp.path();
    println!("{} cores, {n} files, in {}\n\n| What | Time | |\n|---|---|---|", std::thread::available_parallelism().unwrap(), base.display());

    let flat = d.join("flat");
    std::fs::create_dir(&flat).unwrap();
    let t = Instant::now();
    use rayon::prelude::*;
    (0..n).into_par_iter().for_each(|i| {
        let e = ["jpg", "pdf", "txt", "mp4"][i % 4];
        std::fs::File::create(flat.join(format!("Holiday photo {i}.{e}"))).unwrap();
    });
    show("(making the files)", t.elapsed(), String::new());

    let is_cold = cold();
    let before = memory().0;
    let t = Instant::now();
    let l = Listing::open(1, flat.clone(), View::default(), |_| {});
    let first = loop {
        let r = l.rows(0, 60);
        if !r.rows.is_empty() {
            break t.elapsed();
        }
        std::thread::sleep(Duration::from_micros(200));
    };
    show("Open the folder: first names on screen", first, if is_cold { "disk cache empty".into() } else { "disk cache warm".into() });
    wait(&l);
    show("Open the folder: everything sorted", t.elapsed(), format!("{} files, +{} MB of memory", l.rows(0, 1).total, memory().0.saturating_sub(before)));
    let t = Instant::now();
    for i in 0..1000 {
        l.rows(i * (n / 1000), 60);
    }
    show("Scroll: one screen of 60 rows", t.elapsed() / 1000, "average of 1000 jumps".into());
    for (name, sort) in [("size (reads details of every file)", SortBy::Size), ("date", SortBy::Modified), ("name", SortBy::Name)] {
        let t = Instant::now();
        l.set_view(View { sort, ..Default::default() });
        wait(&l);
        show(&format!("Sort by {name}"), t.elapsed(), String::new());
    }
    let t = Instant::now();
    l.set_view(View { filter: query::parse("photo 777", 0, 0), ..Default::default() });
    wait(&l);
    show("Filter while typing", t.elapsed(), format!("{} left", l.rows(0, 1).total));
    l.close();
    drop(l);

    // A tree shaped like a home folder: 100 files to a folder.
    let tree = d.join("tree");
    let folders = n / 100;
    (0..folders).into_par_iter().for_each(|i| {
        let f = tree.join(format!("area {}/project {i}", i % 100));
        std::fs::create_dir_all(&f).unwrap();
        for k in 0..100 {
            std::fs::File::create(f.join(format!("report {i} {k}.pdf"))).unwrap();
        }
    });
    let file = d.join("index");
    let s = index::Service::new(file.clone(), vec![tree.clone()]);
    cold();
    let t = Instant::now();
    s.refresh().unwrap();
    show("Search index: first build", t.elapsed(), format!("{} items, {} MB on disk", s.entries(), std::fs::metadata(&file).unwrap().len() >> 20));
    let t = Instant::now();
    s.refresh().unwrap();
    show("Search index: refresh, nothing new", t.elapsed(), String::new());
    let i = s.get().unwrap();
    for text in ["report 777", "zzz not there", "kind:pdf 42"] {
        let q = query::parse(text, 0, 0);
        let t = Instant::now();
        let f = i.search(&q, 200, false, None);
        show(&format!("Search everything for “{text}”"), t.elapsed(), format!("{} found", f.total));
    }
    let t = Instant::now();
    let r = search::run(&Ctl::default(), &tree, &query::parse("report 777", 0, 0), &search::Options { hidden: false, one_drive: true }, &|_| {}).unwrap();
    show("The same without the index", t.elapsed(), r.result["hits"].to_string());
    let t = Instant::now();
    usage::scan(&Ctl::default(), &tree).unwrap();
    show("Storage view of the whole tree", t.elapsed(), String::new());

    let small = tree.join("area 1");
    let to = d.join("to");
    std::fs::create_dir(&to).unwrap();
    let count = folders / 100 * 101;
    let t = Instant::now();
    ops::copy(&Ctl::default(), &[small], &to).unwrap();
    let e = t.elapsed();
    show("Copy a folder of small files", e, format!("{count} items, {:.0} a second", count as f64 / e.as_secs_f64()));
    let t = Instant::now();
    ops::delete(&Ctl::default(), &[to.join("area 1")], false).unwrap();
    show("Delete it", t.elapsed(), String::new());

    let gb = 1u64 << 30;
    let mut block = vec![0u8; 1 << 20];
    let mut x = 88172645463325252u64;
    for c in block.chunks_exact_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        c.copy_from_slice(&x.to_le_bytes());
    }
    {
        use std::io::Write;
        let mut f = std::fs::File::create(d.join("big")).unwrap();
        for i in 0..1024u64 {
            block[..8].copy_from_slice(&i.to_le_bytes());
            f.write_all(&block).unwrap();
        }
        f.sync_all().unwrap();
    }
    let speed = |t: Duration, b: u64| format!("{:.0} MB a second", b as f64 / 1e6 / t.as_secs_f64());
    let big = d.join("big");
    let run = |what: &str, bytes: u64, f: &dyn Fn(&Path)| {
        let t = Instant::now();
        f(&big);
        show(what, t.elapsed(), speed(t.elapsed(), bytes));
    };
    run("Copy a 1 GB file (into memory; Linux writes it out after)", gb, &|b| drop(ops::copy(&Ctl::default(), &[b.into()], &to).unwrap()));
    run("Five checksums of 1 GB", gb, &|b| drop(checksum::compute(&Ctl::default(), &[b.into()]).unwrap()));
    run("Find the duplicate among them", 2 * gb, &|_| drop(duplicates::find(&Ctl::default(), &[d.join("to"), d.to_path_buf()], 1 << 20, false).unwrap()));
    run("Pack 1 GB as tar.zst", gb, &|b| drop(archive::create(&Ctl::default(), &[b.into()], &to, "b.tar.zst".as_ref(), archive::Format::TarZst).unwrap()));
    run("Unpack it", gb, &|_| drop(archive::extract(&Ctl::default(), &to.join("b.tar.zst"), &d.join("tree")).unwrap()));
    let (now, peak) = memory();
    println!("\nMemory: {now} MB at the end, {peak} MB at the highest point.");
}
