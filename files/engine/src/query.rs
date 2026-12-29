//! What the person typed in the search box, understood once and used by the folder filter, the live search and the
//! index. Plain words match the name in any order; filters narrow it. Everything also works in a sentence:
//! "photos from last week", "pdf bigger than 10 mb", "videos older than 2 years".

use memchr::memmem;
use serde::Serialize;

use crate::kinds::{self, Family};

const DAY: i64 = 86_400;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    /// Folded words that must all be in the name.
    pub words: Vec<String>,
    /// `*.pdf`, `img_??.jpg`: the whole name.
    pub globs: Vec<String>,
    pub families: Vec<Family>,
    pub exts: Vec<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Unix seconds.
    pub after: Option<i64>,
    pub before: Option<i64>,
    /// `contents:word`: read inside text files (live search only).
    pub contents: Option<String>,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        *self == Query::default()
    }
    pub fn needs_meta(&self) -> bool {
        self.min_size.is_some() || self.max_size.is_some() || self.after.is_some() || self.before.is_some()
    }
    /// A plain name filter: the fast path.
    pub fn only_words(&self) -> bool {
        self.globs.is_empty() && self.families.is_empty() && self.exts.is_empty() && self.contents.is_none() && !self.needs_meta()
    }

    /// In a few words, so the person sees how their sentence was understood.
    pub fn explain(&self) -> Vec<String> {
        let mut v = Vec::new();
        if !self.words.is_empty() {
            v.push(format!("name has {}", self.words.iter().map(|w| format!("“{w}”")).collect::<Vec<_>>().join(" and ")));
        }
        v.extend(self.globs.iter().map(|g| format!("name is {g}")));
        if !self.families.is_empty() {
            v.push(self.families.iter().map(|f| format!("{f:?}").to_lowercase()).collect::<Vec<_>>().join(" or "));
        }
        if !self.exts.is_empty() {
            v.push(self.exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" or "));
        }
        if let Some(s) = self.min_size {
            v.push(format!("at least {}", human(s)));
        }
        if let Some(s) = self.max_size {
            v.push(format!("at most {}", human(s)));
        }
        if let Some(c) = &self.contents {
            v.push(format!("contains “{c}”"));
        }
        v
    }

    pub fn matches_name(&self, name: &[u8], folder: bool) -> bool {
        let folded = fold(&String::from_utf8_lossy(name));
        self.matches_folded(folded.as_bytes(), name, folder)
    }

    pub fn matches_folded(&self, folded: &[u8], name: &[u8], folder: bool) -> bool {
        self.words.iter().all(|w| memmem::find(folded, w.as_bytes()).is_some())
            && (self.globs.is_empty() || self.globs.iter().any(|g| glob(g.as_bytes(), folded)))
            && self.matches_type(name, folder)
    }

    pub fn matches_type(&self, name: &[u8], folder: bool) -> bool {
        (self.families.is_empty() || self.families.contains(&if folder { Family::Folder } else { kinds::family(name) }))
            && (self.exts.is_empty() || (!folder && self.exts.contains(&kinds::extension(name))))
            && (self.contents.is_none() || !folder)
    }

    pub fn matches_meta(&self, size: u64, mtime: i64, folder: bool) -> bool {
        // A folder's own size means nothing: size filters are about files.
        let sized = self.min_size.is_some() || self.max_size.is_some();
        (!sized || !folder)
            && self.min_size.is_none_or(|s| size >= s)
            && self.max_size.is_none_or(|s| size <= s)
            && self.after.is_none_or(|t| mtime >= t)
            && self.before.is_none_or(|t| mtime < t)
    }
}

pub fn human(n: u64) -> String {
    let mut v = n as f64;
    for u in ["bytes", "KB", "MB", "GB", "TB"] {
        if v < 1000.0 || u == "TB" {
            return if u == "bytes" || v.fract() < 0.05 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}") };
        }
        v /= 1000.0;
    }
    unreachable!()
}

/// Lowercase without accents, so "resume" finds "Résumé.pdf" (as Zima's own app search does).
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ẹ' => 'e',
            'ì'..='ï' | 'ī' | 'į' | 'ı' | 'ị' => 'i',
            'ñ' | 'ń' | 'ň' | 'ṅ' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' | 'ọ' => 'o',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ụ' => 'u',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' | 'ş' | 'ș' | 'ṣ' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            'ğ' => 'g',
            // Combining marks of names stored in decomposed form (from a Mac).
            '\u{0300}'..='\u{036F}' => continue,
            c => c,
        };
        out.push(plain);
    }
    out
}

/// `*` and `?`, over the whole name. Linear in practice: only the last `*` is ever retried.
pub fn glob(pat: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pat.len() && pat[p] == b'*' {
            star = Some((p + 1, t));
            p += 1;
        } else if p < pat.len() && (pat[p] == b'?' || pat[p] == text[t]) {
            p += 1;
            t += 1;
            // `?` stands for one character, not one byte.
            if pat[p - 1] == b'?' {
                while t < text.len() && text[t] & 0xC0 == 0x80 {
                    t += 1;
                }
            }
        } else if let Some((sp, st)) = star {
            p = sp;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pat[p..].iter().all(|&c| c == b'*')
}

/// "10mb", "1.5gb", "500 k". Decimal units, as the interface shows them.
fn size(s: &str) -> Option<u64> {
    let s = s.trim();
    let cut = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(s.len());
    let n: f64 = s[..cut].replace(',', ".").parse().ok()?;
    let m = match s[cut..].trim() {
        "" | "b" | "byte" | "bytes" => 1.0,
        "k" | "kb" => 1e3,
        "m" | "mb" | "meg" | "megs" | "megabytes" => 1e6,
        "g" | "gb" | "gig" | "gigs" | "gigabytes" => 1e9,
        "t" | "tb" | "terabytes" => 1e12,
        _ => return None,
    };
    (n.is_finite() && n >= 0.0).then_some((n * m) as u64)
}

fn unit_days(u: &str) -> Option<i64> {
    Some(match u {
        "day" | "days" | "d" => 1,
        "week" | "weeks" | "w" => 7,
        "month" | "months" => 30,
        "year" | "years" | "y" => 365,
        _ => return None,
    })
}

/// "7d", "2w", "3 weeks": seconds.
fn span(n: &str, unit: Option<&str>) -> Option<(i64, bool)> {
    let cut = n.find(|c: char| !c.is_ascii_digit()).unwrap_or(n.len());
    if cut == 0 {
        return None;
    }
    let count: i64 = n[..cut].parse().ok()?;
    let (u, used) = if cut < n.len() { (&n[cut..], false) } else { (unit?, true) };
    let days = if u == "h" || u == "hours" || u == "hour" { return Some((count.checked_mul(3600)?, used)) } else { unit_days(u)? };
    Some((count.checked_mul(days * DAY)?, used))
}

/// Splits on spaces, keeping "quoted parts" whole.
fn pieces(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut was) = (false, false);
    for c in text.chars() {
        match c {
            '"' | '“' | '”' => {
                quoted = !quoted;
                was = true;
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), was));
                }
                was = false;
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push((cur, was));
    }
    out
}

/// `now` in unix seconds and `midnight` = the start of today in the person's own time zone.
pub fn parse(text: &str, now: i64, midnight: i64) -> Query {
    let mut q = Query::default();
    let raw = pieces(text);
    let low: Vec<String> = raw.iter().map(|(p, _)| fold(p)).collect();
    let at = |i: usize| low.get(i).map(String::as_str).unwrap_or("");
    let mut i = 0;
    while i < raw.len() {
        let (piece, quoted) = (&low[i], raw[i].1);
        // `key:value`
        if let Some((k, v)) = piece.split_once(':').filter(|(_, v)| !v.is_empty()) {
            let known = match k {
                "kind" | "type" => kinds::family_from_word(v).map(|f| q.families.extend_from_slice(f)).is_some(),
                "ext" => {
                    q.exts.extend(v.split(',').map(|e| e.trim_start_matches('.').to_string()).filter(|e| !e.is_empty()));
                    true
                }
                "size" => match v.strip_prefix('<') {
                    Some(s) => size(s.trim_start_matches('=')).map(|s| q.max_size = Some(s)).is_some(),
                    None => size(v.trim_start_matches(['>', '='])).map(|s| q.min_size = Some(s)).is_some(),
                },
                "modified" | "date" => {
                    let (older, v) = match v.strip_prefix('>') {
                        Some(r) => (true, r),
                        None => (false, v.trim_start_matches('<')),
                    };
                    match v {
                        "today" => {
                            q.after = Some(midnight);
                            true
                        }
                        "yesterday" => {
                            q.after = Some(midnight - DAY);
                            q.before = Some(midnight);
                            true
                        }
                        _ => span(v, None).map(|(s, _)| if older { q.before = Some(now - s) } else { q.after = Some(now - s) }).is_some(),
                    }
                }
                "contents" | "content" | "contains" => {
                    // As typed: the search itself ignores case.
                    q.contents = raw[i].0.split_once(':').map(|(_, v)| v.to_string());
                    true
                }
                _ => false,
            };
            if known {
                i += 1;
                continue;
            }
        }
        if !quoted {
            // Sentences. Each arm says how many pieces it used.
            let used = match piece.as_str() {
                "today" => {
                    q.after = Some(midnight);
                    1
                }
                "yesterday" => {
                    q.after = Some(midnight - DAY);
                    q.before = Some(midnight);
                    1
                }
                "this" | "last" | "past" if unit_days(at(i + 1)).is_some() => {
                    q.after = Some(midnight - unit_days(at(i + 1)).unwrap() * DAY);
                    2
                }
                "last" | "past" => match span(at(i + 1), low.get(i + 2).map(String::as_str)) {
                    Some((s, two)) => {
                        q.after = Some(now - s);
                        if two { 3 } else { 2 }
                    }
                    None => 0,
                },
                "older" | "newer" if at(i + 1) == "than" => match span(at(i + 2), low.get(i + 3).map(String::as_str)) {
                    Some((s, two)) => {
                        *(if piece == "older" { &mut q.before } else { &mut q.after }) = Some(now - s);
                        if two { 4 } else { 3 }
                    }
                    None => 0,
                },
                "bigger" | "larger" | "over" | "above" | "smaller" | "under" | "below" => {
                    let v = i + 1 + usize::from(at(i + 1) == "than");
                    let big = matches!(piece.as_str(), "bigger" | "larger" | "over" | "above");
                    // "10 mb" or "10mb"; the unit must be there, or "over 9000.txt" would vanish.
                    let two = size(&format!("{}{}", at(v), at(v + 1))).filter(|_| at(v).bytes().all(|c| c.is_ascii_digit() || c == b'.') && !at(v + 1).is_empty());
                    let one = size(at(v)).filter(|_| at(v).ends_with(|c: char| c.is_ascii_alphabetic()));
                    match two.map(|s| (s, 2)).or(one.map(|s| (s, 1))) {
                        Some((s, n)) => {
                            *(if big { &mut q.min_size } else { &mut q.max_size }) = Some(s);
                            v + n - i
                        }
                        None => 0,
                    }
                }
                _ => 0,
            };
            if used > 0 {
                i += used;
                continue;
            }
            if piece.contains(['*', '?']) {
                q.globs.push(piece.clone());
                i += 1;
                continue;
            }
        }
        q.words.push(piece.clone());
        i += 1;
    }
    // "photos from last week": a kind word counts as a kind only beside another filter; alone it may be a name.
    let filtered = !q.only_words();
    if filtered && q.families.is_empty() {
        let before = q.words.len();
        let mut fam = Vec::new();
        q.words.retain(|w| match kinds::family_from_word(w) {
            Some(f) => {
                fam.extend_from_slice(f);
                false
            }
            None => true,
        });
        q.families = fam;
        if q.words.len() != before || q.needs_meta() {
            q.words.retain(|w| !matches!(w.as_str(), "from" | "files" | "file" | "the" | "my" | "all" | "and" | "that" | "are" | "is" | "in" | "than" | "of" | "with" | "find" | "show" | "me" | "changed" | "modified"));
        }
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000;
    const MID: i64 = NOW - 36_000;
    fn p(s: &str) -> Query {
        parse(s, NOW, MID)
    }

    #[test]
    fn words_and_filters() {
        assert_eq!(p("Résumé  2024").words, ["resume", "2024"]);
        assert_eq!(p("\"annual report\" x").words, ["annual report", "x"]);
        assert_eq!(p("*.PDF").globs, ["*.pdf"]);
        let q = p("kind:image size:>10mb modified:7d trip");
        assert_eq!((q.words.as_slice(), q.families.as_slice(), q.min_size, q.after), (["trip".to_string()].as_slice(), [Family::Image].as_slice(), Some(10_000_000), Some(NOW - 7 * DAY)));
        assert_eq!(p("ext:jpg,.png").exts, ["jpg", "png"]);
        assert_eq!(p("size:<5k").max_size, Some(5000));
        assert_eq!(p("contents:Hello").contents.as_deref(), Some("Hello"));
        // Not a filter: just a name with a colon.
        assert_eq!(p("foo:bar").words, ["foo:bar"]);
    }

    #[test]
    fn sentences() {
        let q = p("photos from last week");
        assert_eq!((q.families.as_slice(), q.after, q.words.len()), ([Family::Image].as_slice(), Some(MID - 7 * DAY), 0));
        let q = p("videos bigger than 1.5 gb");
        assert_eq!((q.families.as_slice(), q.min_size, q.words.len()), ([Family::Video].as_slice(), Some(1_500_000_000), 0));
        let q = p("show me pdfs older than 2 years");
        assert_eq!((q.families.as_slice(), q.before, q.words.len()), ([Family::Pdf].as_slice(), Some(NOW - 730 * DAY), 0));
        let q = p("invoice pdf last 3 months");
        assert_eq!((q.words.as_slice(), q.after), (["invoice".to_string()].as_slice(), Some(NOW - 90 * DAY)));
        // A kind word alone stays a name.
        assert_eq!(p("music").words, ["music"]);
        assert_eq!(p("over 9000").words, ["over", "9000"]);
        assert_eq!(p("last christmas").words, ["last", "christmas"]);
        assert!(!p("size:>10mb").explain().is_empty());
    }

    #[test]
    fn matching() {
        assert!(p("resume").matches_name("Résumé.pdf".as_bytes(), false));
        assert!(p("cafe").matches_name("Cafe\u{301}.txt".as_bytes(), false));
        for (g, t, want) in [("*.pdf", "a.pdf", true), ("*.pdf", "a.pdf.txt", false), ("img_??.jpg", "img_01.jpg", true), ("a*b*c", "axxbyybc", true), ("?", "é", true), ("*", "", true), ("a", "", false)] {
            assert_eq!(glob(g.as_bytes(), t.as_bytes()), want, "{g} {t}");
        }
        // Must not take exponential time.
        assert!(!glob("*a*a*a*a*a*a*a*b".as_bytes(), "a".repeat(5000).as_bytes()));
        assert!(p("kind:folder").matches_name(b"x", true) && !p("kind:folder").matches_name(b"x", false));
        assert!(!p("size:>1").matches_meta(4096, 0, true));
    }
}
