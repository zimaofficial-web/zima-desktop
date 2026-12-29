//! Previews. Pictures become small PNGs in the desktop's shared thumbnail cache (freedesktop.org Thumbnail specification),
//! decoded by memory-safe Rust with limits on size and memory. Text is shown as text, never as a page. Nothing here
//! starts another program.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use md5::Digest;
use parking_lot::Mutex;
use serde::Serialize;

use crate::checksum::{hex, open_file};
use crate::error::{Error, Kind, Result};
use crate::kinds::{self, Family};
use crate::{paths, sys};

const MAX_FILE: u64 = 200_000_000;
const TEXT_SHOWN: usize = 256 << 10;

/// (folder name, longest side)
fn bucket(size: u32) -> (&'static str, u32) {
    match size {
        0..=128 => ("normal", 128),
        129..=256 => ("large", 256),
        257..=512 => ("x-large", 512),
        _ => ("xx-large", 1024),
    }
}

fn cached(dir: &Path, key: &str, mtime: i64) -> bool {
    // The specification's own test: the picture inside remembers the original's date.
    let Ok(f) = std::fs::File::open(dir.join(key)) else { return false };
    let Ok(r) = png::Decoder::new(BufReader::new(f)).read_info() else { return false };
    r.info().uncompressed_latin1_text.iter().any(|t| t.keyword == "Thumb::MTime" && t.text.trim() == mtime.to_string())
}

/// One picture decoded per core at most: a folder of 50-megapixel photos must not eat the memory.
static BUSY: LazyLock<(Mutex<usize>, parking_lot::Condvar)> = LazyLock::new(Default::default);
struct Slot;
impl Slot {
    fn take() -> Slot {
        let max = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
        let mut n = BUSY.0.lock();
        while *n >= max {
            BUSY.1.wait(&mut n);
        }
        *n += 1;
        Slot
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        *BUSY.0.lock() -= 1;
        BUSY.1.notify_one();
    }
}

fn decode(path: &Path) -> Result<DynamicImage> {
    let f = open_file(path)?;
    if f.metadata()?.len() > MAX_FILE {
        return Err(Error::new(Kind::Unsupported, "This picture is too big to preview"));
    }
    let mut r = ImageReader::new(BufReader::new(f)).with_guessed_format()?;
    let mut l = Limits::default();
    l.max_image_width = Some(40_000);
    l.max_image_height = Some(40_000);
    l.max_alloc = Some(512 << 20);
    r.limits(l);
    let bad = |_| Error::new(Kind::Unsupported, "This picture can't be shown");
    let mut d = r.into_decoder().map_err(bad)?;
    let turn = d.orientation().map_err(bad)?;
    let mut i = DynamicImage::from_decoder(d).map_err(bad)?;
    i.apply_orientation(turn);
    Ok(i)
}

/// A picture as a PNG file: width, height, and red, green, blue, solidity for each point.
pub fn png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let bad = |e: png::EncodingError| Error::new(Kind::Other, e.to_string());
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    e.write_header().map_err(bad)?.write_image_data(rgba).map_err(bad)?;
    Ok(out)
}

/// The path of a PNG at most `size` pixels wide or high. Also uses thumbnails other programs made (videos, PDFs).
pub fn thumbnail(path: &Path, size: u32) -> Result<PathBuf> {
    let m = sys::stat(path)?;
    let (folder, side) = bucket(size);
    let base = paths::cache_home().join("thumbnails");
    let real = paths::real(path)?;
    // A thumbnail of a thumbnail would grow the cache for ever.
    if real.starts_with(&base) {
        return Ok(real);
    }
    let uri = paths::file_uri(&real);
    let key = format!("{}.png", hex(md5::Md5::digest(uri.as_bytes())));
    for (f, s) in [("normal", 128), ("large", 256), ("x-large", 512), ("xx-large", 1024)] {
        if s >= side && cached(&base.join(f), &key, m.mtime) {
            return Ok(base.join(f).join(&key));
        }
    }
    if kinds::family(paths::bytes(path.file_name().unwrap_or_default())) != Family::Image {
        return Err(Error::new(Kind::Unsupported, "No preview for this kind of file"));
    }
    let _slot = Slot::take();
    let img = decode(&real)?;
    let img = if img.width().max(img.height()) > side { img.thumbnail(side, side) } else { img }.into_rgba8();
    let dir = base.join(folder);
    std::fs::create_dir_all(&dir)?;
    for d in [&base, &dir] {
        // Others on this computer must not see what this person's pictures look like.
        sys::make_private(d);
    }
    let tmp = dir.join(sys::part_name());
    let r = (|| -> Result<()> {
        let f = sys::private_file(&tmp)?;
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), img.width(), img.height());
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        let bad = |e: png::EncodingError| Error::new(Kind::Other, e.to_string());
        for (k, v) in [("Thumb::URI", uri.clone()), ("Thumb::MTime", m.mtime.to_string()), ("Thumb::Size", m.size.to_string()), ("Software", "Zima Files".into())] {
            e.add_text_chunk(k.into(), v).map_err(bad)?;
        }
        e.write_header().and_then(|mut w| w.write_image_data(&img)).map_err(bad)?;
        std::fs::rename(&tmp, dir.join(&key))?;
        Ok(())
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map(|_| dir.join(key))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Preview {
    Image { width: u32, height: u32 },
    Text { text: String, cut: bool },
    Archive { entries: Vec<crate::archive::Entry>, count: usize, size: u64 },
    Folder { items: usize, sample: Vec<String> },
    None { reason: String },
}

/// Text if it reads as text: no NUL bytes, and few characters that aren't.
fn as_text(b: &[u8]) -> Option<String> {
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let big = b[0] == 0xFE;
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        return Some(String::from_utf16_lossy(&u));
    }
    if memchr::memchr(0, b).is_some() {
        return None;
    }
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => Some(s.to_string()),
        // Cut in the middle of a character at the end of what was read.
        Err(e) if e.error_len().is_none() => Some(String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned()),
        // Older files: Latin-1, if nearly everything is printable.
        Err(_) => (b.iter().filter(|c| **c < 32 && !b"\n\r\t\x0c".contains(c)).count() * 50 < b.len().max(1)).then(|| b.iter().map(|&c| c as char).collect()),
    }
}

pub fn preview(path: &Path) -> Result<Preview> {
    let m = sys::stat(path)?;
    let none = |r: &str| Ok(Preview::None { reason: r.into() });
    if m.is_dir() {
        let fd = sys::open_dir(path)?;
        let mut n: Vec<String> = sys::entries(&fd).map_err(|e| Error::from(e).at(path))?.into_iter().filter(|e| !e.hidden).map(|e| paths::display_os(&e.name)).collect();
        n.sort_unstable_by(|a, b| crate::listing::natural(a.as_bytes(), b.as_bytes()));
        let items = n.len();
        n.truncate(12);
        return Ok(Preview::Folder { items, sample: n });
    }
    if m.kind != sys::FileKind::File {
        return none("This is a device or a program's connection point");
    }
    let name = path.file_name().unwrap_or_default();
    match kinds::family(paths::bytes(name)) {
        Family::Image => {
            let r = ImageReader::new(BufReader::new(open_file(path)?)).with_guessed_format()?;
            if let Ok((width, height)) = r.into_dimensions() {
                return Ok(Preview::Image { width, height });
            }
        }
        Family::Archive | Family::Package if crate::archive::Format::of(name).is_some() => {
            return Ok(match crate::archive::list(path, 500) {
                Ok((entries, count, size)) => Preview::Archive { entries, count, size },
                Err(e) => Preview::None { reason: e.message },
            });
        }
        Family::Video | Family::Audio | Family::Disk | Family::Font | Family::Presentation => return none("Open it to see it"),
        _ => {}
    }
    let mut b = Vec::new();
    open_file(path)?.take(TEXT_SHOWN as u64).read_to_end(&mut b).map_err(|e| Error::from(e).at(path))?;
    match as_text(&b) {
        Some(text) => Ok(Preview::Text { text, cut: m.size > TEXT_SHOWN as u64 }),
        None => none("No preview for this kind of file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_or_not() {
        assert_eq!(as_text("héllo".as_bytes()).unwrap(), "héllo");
        assert_eq!(as_text(&"é".as_bytes()[..1]).unwrap(), "");
        assert_eq!(as_text(b"caf\xe9 au lait, un tr\xe8s long texte").unwrap(), "café au lait, un très long texte");
        assert_eq!(as_text(b"\xff\xfeh\0i\0").unwrap(), "hi");
        assert!(as_text(b"ELF\0\0").is_none());
    }

    #[test]
    fn makes_and_reuses_thumbnails() {
        let t = tempfile::tempdir().unwrap();
        // Only this test touches the cache folder.
        unsafe { std::env::set_var("XDG_CACHE_HOME", t.path().join("cache")) };
        let p = t.path().join("wide é.png");
        image::RgbImage::from_pixel(600, 300, image::Rgb([200, 30, 30])).save(&p).unwrap();
        let a = thumbnail(&p, 256).unwrap();
        assert_eq!(image::image_dimensions(&a).unwrap(), (256, 128));
        let first = std::fs::metadata(&a).unwrap().modified().unwrap();
        assert_eq!(thumbnail(&p, 200).unwrap(), a);
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), first, "reused");
        assert!(matches!(preview(&p).unwrap(), Preview::Image { width: 600, height: 300 }));
        std::fs::write(t.path().join("fake.jpg"), "not a picture").unwrap();
        assert!(thumbnail(&t.path().join("fake.jpg"), 128).is_err());
        // Claims 60000 x 60000 pixels: refused before any memory is taken.
        let mut bomb = vec![0x42, 0x4D];
        bomb.extend([0u8; 12]);
        bomb.extend(40u32.to_le_bytes());
        bomb.extend(60000i32.to_le_bytes());
        bomb.extend(60000i32.to_le_bytes());
        bomb.extend([1, 0, 24, 0]);
        bomb.extend([0u8; 24]);
        std::fs::write(t.path().join("bomb.bmp"), bomb).unwrap();
        assert!(thumbnail(&t.path().join("bomb.bmp"), 128).is_err());
    }
}
