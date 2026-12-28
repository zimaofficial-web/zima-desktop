//! What a file is, from its name: icon family, `kind:` search filter, grouping. Fast and offline; the app asks the
//! system's own type database (which also reads the content) when it matters, such as choosing a program.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum Family {
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Spreadsheet,
    Presentation,
    Pdf,
    Text,
    Code,
    Archive,
    Disk,
    Package,
    Font,
    Program,
    Other,
}

pub const FAMILIES: [Family; 16] = [
    Family::Folder, Family::Image, Family::Video, Family::Audio, Family::Document, Family::Spreadsheet, Family::Presentation, Family::Pdf,
    Family::Text, Family::Code, Family::Archive, Family::Disk, Family::Package, Family::Font, Family::Program, Family::Other,
];

/// Lowercase extension without the dot ("" when there is none or the name only starts with a dot).
pub fn extension(name: &[u8]) -> String {
    match name.iter().rposition(|&c| c == b'.') {
        Some(i) if i > 0 && i + 1 < name.len() && name.len() - i <= 16 => String::from_utf8_lossy(&name[i + 1..]).to_lowercase(),
        _ => String::new(),
    }
}

pub fn family(name: &[u8]) -> Family {
    let ext = extension(name);
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "ico" | "avif" | "heic" | "heif" | "raw" | "cr2" | "nef" | "arw" | "dng" | "psd" | "xcf" | "kra" => Family::Image,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "mpg" | "mpeg" | "wmv" | "flv" | "3gp" | "ogv" | "mts" | "m2ts" => Family::Video,
        "mp3" | "flac" | "ogg" | "oga" | "opus" | "wav" | "m4a" | "aac" | "wma" | "aiff" | "mid" | "midi" | "ape" => Family::Audio,
        "pdf" => Family::Pdf,
        "doc" | "docx" | "odt" | "rtf" | "pages" | "epub" | "mobi" | "azw3" | "djvu" | "ps" | "tex" => Family::Document,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" | "numbers" => Family::Spreadsheet,
        "ppt" | "pptx" | "odp" | "key" => Family::Presentation,
        "txt" | "md" | "markdown" | "log" | "nfo" | "srt" | "vtt" | "org" | "rst" | "text" => Family::Text,
        "rs" | "py" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "java" | "kt" | "kts" | "go" | "rb" | "php" | "swift" | "lua" | "pl"
        | "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" | "html" | "htm" | "css" | "scss" | "json" | "json5" | "yaml" | "yml" | "toml" | "xml" | "ini" | "conf" | "cfg" | "sql"
        | "r" | "dart" | "vue" | "svelte" | "gradle" | "cmake" | "diff" | "patch" | "ipynb" | "service" | "env" => Family::Code,
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "tbz2" | "xz" | "txz" | "zst" | "tzst" | "7z" | "rar" | "lz4" | "lzma" | "cab" | "jar" | "war" => Family::Archive,
        "iso" | "img" | "vdi" | "vmdk" | "qcow2" | "vhd" | "vhdx" | "dmg" => Family::Disk,
        "deb" | "rpm" | "apk" | "flatpak" | "flatpakref" | "snap" | "msi" | "msix" | "appx" | "pkg" => Family::Package,
        "ttf" | "otf" | "woff" | "woff2" | "ttc" => Family::Font,
        "exe" | "appimage" | "desktop" | "com" | "scr" | "run" | "bin" | "dll" | "so" | "sys" => Family::Program,
        _ => Family::Other,
    }
}

/// The words people type after `kind:` or in a sentence ("photos from last week").
pub fn family_from_word(word: &str) -> Option<&'static [Family]> {
    Some(match word {
        "folder" | "folders" | "directory" | "directories" => &[Family::Folder],
        "image" | "images" | "photo" | "photos" | "picture" | "pictures" | "pics" | "screenshot" | "screenshots" => &[Family::Image],
        "video" | "videos" | "movie" | "movies" | "film" | "films" | "clip" | "clips" => &[Family::Video],
        "audio" | "music" | "song" | "songs" | "sound" | "sounds" | "recording" | "recordings" => &[Family::Audio],
        "document" | "documents" | "doc" | "docs" => &[Family::Document, Family::Pdf, Family::Spreadsheet, Family::Presentation, Family::Text],
        "pdf" | "pdfs" => &[Family::Pdf],
        "spreadsheet" | "spreadsheets" | "sheet" | "sheets" | "excel" => &[Family::Spreadsheet],
        "presentation" | "presentations" | "slides" | "powerpoint" => &[Family::Presentation],
        "text" | "note" | "notes" => &[Family::Text],
        "code" | "script" | "scripts" | "source" => &[Family::Code],
        "archive" | "archives" | "zip" | "zips" | "compressed" => &[Family::Archive],
        "disk" | "iso" | "isos" => &[Family::Disk],
        "package" | "packages" | "installer" | "installers" => &[Family::Package],
        "font" | "fonts" => &[Family::Font],
        "program" | "programs" | "app" | "apps" | "executable" | "executables" => &[Family::Program],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn families() {
        for (n, f) in [("A.JPG", Family::Image), ("x.tar.gz", Family::Archive), (".bashrc", Family::Other), ("no", Family::Other), ("a.rs", Family::Code), ("b.", Family::Other)] {
            assert_eq!(family(n.as_bytes()), f, "{n}");
        }
    }
}
