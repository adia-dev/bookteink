//! Everything the app decides without a screen: which folders are series, how
//! chapters sort and read, and what is remembered between runs. No firmware
//! calls here, so `cargo test` runs it on the desktop.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// The longest text one firmware call takes, in bytes.
pub const TEXT_MAX: usize = 200;
/// How far below the card's root series are looked for.
pub const MAX_DEPTH: usize = 6;

// ---- names ----

/// Chapter 2 before chapter 10, and 0.09, 0.1, 0.11 as decimals; capitals ignored.
/// Equal only when identical.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let (m, n) = (digits(&x[i..]), digits(&y[j..]));
            let order = if is_fraction(x, i) && is_fraction(y, j) {
                x[i..i + m].cmp(&y[j..j + n])
            } else {
                let (p, q) = (trim_zeros(&x[i..i + m]), trim_zeros(&y[j..j + n]));
                p.len().cmp(&q.len()).then_with(|| p.cmp(q))
            };
            if order != Ordering::Equal {
                return order;
            }
            (i, j) = (i + m, j + n);
        } else {
            let order = x[i].to_ascii_lowercase().cmp(&y[j].to_ascii_lowercase());
            if order != Ordering::Equal {
                return order;
            }
            (i, j) = (i + 1, j + 1);
        }
    }
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

/// Files by name without the extension, or `10.5.xtch` would come before `10.xtch`.
pub fn file_cmp(a: &str, b: &str) -> Ordering {
    let name = |f| stem(f).unwrap_or(f);
    natural_cmp(name(a), name(b)).then_with(|| a.cmp(b))
}

/// Whether the digits at `at` follow a number's decimal point.
fn is_fraction(s: &[u8], at: usize) -> bool {
    at >= 2 && s[at - 1] == b'.' && s[at - 2].is_ascii_digit()
}

fn digits(s: &[u8]) -> usize {
    s.iter().take_while(|c| c.is_ascii_digit()).count()
}

fn trim_zeros(s: &[u8]) -> &[u8] {
    &s[s.iter().take_while(|&&c| c == b'0').count()..]
}

/// `.xtc` and `.xtch` files, but not the `._x.xtch` ones macOS leaves on a card.
pub fn is_manga(name: &str) -> bool {
    !name.starts_with('.') && stem(name).is_some()
}

/// The name without its .xtc/.xtch extension; None for any other file.
fn stem(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    (ext.eq_ignore_ascii_case("xtc") || ext.eq_ignore_ascii_case("xtch")).then_some(stem)
}

/// Folders that never hold manga.
pub fn skip_folder(name: &str) -> bool {
    name.starts_with('.')
        || ["plugins", "fonts", "dictionaries", "screenshots", "sleep", "System Volume Information"]
            .iter()
            .any(|skip| name.eq_ignore_ascii_case(skip))
}

pub fn join(dir: &str, name: &str) -> String {
    let mut path = String::from(dir.trim_end_matches('/'));
    path.push('/');
    path.push_str(name);
    path
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(at) => &path[..at],
    }
}

/// At most `TEXT_MAX` bytes, cut between characters.
pub fn clip(text: &str) -> &str {
    let mut end = text.len().min(TEXT_MAX);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A chapter's name inside its series: `Berserk 014 - Wounds.xtch` in `Berserk` is
/// `Chapter 14 - Wounds`, and `Berserk 001-025.xtch` is `Chapters 1-25`.
pub fn chapter_label(series: &str, file: &str) -> String {
    let stem = stem(file).unwrap_or(file);
    let rest = match stem.get(..series.len()) {
        Some(head) if head.eq_ignore_ascii_case(series) => stem[series.len()..].trim_start(),
        _ => return String::from(stem),
    };
    if !rest.starts_with(|c: char| c.is_ascii_digit()) {
        return String::from(if rest.is_empty() { stem } else { rest });
    }
    let (first, after) = number(rest);
    let mut label = String::new();
    match range_end(after) {
        Some((last, tail)) => {
            label.push_str("Chapters ");
            label.push_str(first);
            label.push('-');
            label.push_str(last);
            label.push_str(tail);
        }
        None => {
            label.push_str("Chapter ");
            label.push_str(first);
            label.push_str(after);
        }
    }
    label
}

/// Splits `014.5 - x` into `14.5` and ` - x`.
fn number(s: &str) -> (&str, &str) {
    let whole = digits(s.as_bytes());
    let mut end = whole;
    if s.as_bytes().get(whole) == Some(&b'.') {
        let part = digits(&s.as_bytes()[whole + 1..]);
        if part > 0 {
            end = whole + 1 + part;
        }
    }
    let zeros = s[..whole].bytes().take_while(|&c| c == b'0').count().min(whole.saturating_sub(1));
    (&s[zeros..end], &s[end..])
}

/// `-025…` right after a number: the end of a grouped file's range.
fn range_end(after: &str) -> Option<(&str, &str)> {
    let rest = after.strip_prefix('-')?;
    rest.starts_with(|c: char| c.is_ascii_digit()).then(|| number(rest))
}

/// Whether a file holds several chapters, going by its name.
pub fn is_group(series: &str, file: &str) -> bool {
    chapter_label(series, file).starts_with("Chapters ")
}

// ---- the shelf ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    /// The folder, `/Mangas/Berserk`.
    pub path: String,
    pub files: u16,
    /// Files read to the end, as far as known.
    pub read: u16,
    /// Files hold several chapters each.
    pub grouped: bool,
    /// Every file's progress was asked for once.
    pub checked: bool,
}

impl Series {
    pub fn name(&self) -> &str {
        match file_name(&self.path) {
            "" => "Loose Files",
            name => name,
        }
    }
}

/// One folder's listing (`name\n`, folders end in `/`): its manga files, in the
/// card's order, and the folders worth looking into.
pub fn read_listing(listing: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for name in listing.lines() {
        match name.strip_suffix('/') {
            Some(folder) if !folder.is_empty() && !skip_folder(folder) => folders.push(folder),
            None if is_manga(name) => files.push(name),
            _ => {}
        }
    }
    (files, folders)
}

/// Every series on the card. `list` gives a folder's listing, or None when it
/// cannot be read (that folder is left out, the rest still counts).
pub fn scan(mut list: impl FnMut(&str) -> Option<String>) -> Vec<Series> {
    let mut found = Vec::new();
    let mut todo = Vec::new();
    todo.push((String::from("/"), 0));
    while let Some((path, depth)) = todo.pop() {
        let Some(listing) = list(&path) else { continue };
        let (files, folders) = read_listing(&listing);
        if depth < MAX_DEPTH {
            todo.extend(folders.iter().map(|name| (join(&path, name), depth + 1)));
        }
        if let Some(first) = files.first() {
            let grouped = is_group(file_name(&path), first);
            let files = files.len().min(u16::MAX as usize) as u16;
            found.push(Series { path, files, read: 0, grouped, checked: false });
        }
    }
    found.sort_by(|a, b| natural_cmp(a.name(), b.name()).then_with(|| a.path.cmp(&b.path)));
    found
}

const INDEX_HEAD: &str = "manga-shelf 1";

pub fn write_index(shelf: &[Series]) -> String {
    let mut out = String::from(INDEX_HEAD);
    out.push('\n');
    for s in shelf {
        out.push_str(&s.path);
        for value in [s.files, s.read, s.grouped as u16, s.checked as u16] {
            out.push('\t');
            push_number(&mut out, value as u32);
        }
        out.push('\n');
    }
    out
}

/// None when it is not an index this version wrote whole: scan again.
pub fn read_index(text: &str) -> Option<Vec<Series>> {
    let body = text.strip_prefix(INDEX_HEAD)?.strip_prefix('\n')?;
    if !body.is_empty() && !body.ends_with('\n') {
        return None;
    }
    body.lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let mut value = || fields.next()?.parse::<u16>().ok();
            Some(Series {
                path: String::from(path),
                files: value()?,
                read: value()?,
                grouped: value()? != 0,
                checked: value()? != 0,
            })
        })
        .collect()
}

pub fn push_number(out: &mut String, value: u32) {
    if value >= 10 {
        push_number(out, value / 10);
    }
    out.push((b'0' + (value % 10) as u8) as char);
}

// ---- progress ----

/// Percent read per file, kept by a hash of its path: asking the firmware for
/// 2,000 files each time the shelf opens would take far too long.
#[derive(Default)]
pub struct Progress {
    entries: Vec<(u32, u8)>,
}

fn hash(path: &str) -> u32 {
    path.bytes().fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

impl Progress {
    pub fn get(&self, path: &str) -> u8 {
        let key = hash(path);
        self.entries.binary_search_by_key(&key, |e| e.0).map_or(0, |at| self.entries[at].1)
    }

    /// Remembers `percent` (the firmware's -1, never opened, is 0). Returns what it was.
    pub fn set(&mut self, path: &str, percent: i32) -> u8 {
        let (key, percent) = (hash(path), percent.clamp(0, 100) as u8);
        match self.entries.binary_search_by_key(&key, |e| e.0) {
            Ok(at) if percent == 0 => self.entries.remove(at).1,
            Ok(at) => core::mem::replace(&mut self.entries[at].1, percent),
            Err(_) if percent == 0 => 0,
            Err(at) => {
                self.entries.insert(at, (key, percent));
                0
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.entries.len() * 5);
        out.extend_from_slice(b"MSP1");
        for (key, percent) in &self.entries {
            out.extend_from_slice(&key.to_le_bytes());
            out.push(*percent);
        }
        out
    }

    /// Anything unreadable starts empty: it is only a copy of what the firmware knows.
    pub fn from_bytes(data: &[u8]) -> Progress {
        let mut entries: Vec<(u32, u8)> = match data.strip_prefix(b"MSP1") {
            Some(body) => body
                .chunks_exact(5)
                .map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4].min(100)))
                .collect(),
            None => Vec::new(),
        };
        entries.sort_unstable_by_key(|e| e.0);
        entries.dedup_by_key(|e| e.0);
        Progress { entries }
    }
}

/// Where to go on in a series: the furthest file opened, or the one after it
/// when that is finished.
pub fn next_up(percents: &[u8]) -> usize {
    match percents.iter().rposition(|&p| p > 0) {
        Some(at) if percents[at] >= 100 => (at + 1).min(percents.len() - 1),
        Some(at) => at,
        None => 0,
    }
}

// ---- recently opened books ----

#[derive(Debug, PartialEq, Eq)]
pub struct Recent<'a> {
    pub path: &'a str,
    pub title: &'a str,
    pub percent: i32,
}

/// The firmware's list: `path\ttitle\tauthor\tpercent` a line, newest first.
pub fn read_recents(text: &str) -> Vec<Recent<'_>> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let title = fields.next()?;
            let percent = fields.nth(1)?.parse().ok()?;
            Some(Recent { path, title, percent })
        })
        .collect()
}

// ---- covers ----

/// A cover as mangaproc writes it: `MSC1`, width, height (u16, little-endian),
/// then 1-bit rows, most significant bit first, 1 = black.
pub struct Cover<'a> {
    pub width: i32,
    pub height: i32,
    pub rows: &'a [u8],
}

pub fn read_cover(data: &[u8]) -> Option<Cover<'_>> {
    let body = data.strip_prefix(b"MSC1")?;
    let (head, rows) = body.split_at_checked(4)?;
    let width = u16::from_le_bytes([head[0], head[1]]) as usize;
    let height = u16::from_le_bytes([head[2], head[3]]) as usize;
    let whole = width > 0 && height > 0 && rows.len() == width.div_ceil(8) * height;
    whole.then_some(Cover { width: width as i32, height: height as i32, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn chapters_sort_by_number() {
        let mut names = vec!["A 10.xtch", "A 2.xtch", "a 001.xtch", "A 10.5.xtch", "A 100.xtch"];
        names.sort_by(|a, b| file_cmp(a, b));
        assert_eq!(names, ["a 001.xtch", "A 2.xtch", "A 10.xtch", "A 10.5.xtch", "A 100.xtch"]);
        let mut names = vec!["B 001", "B 000.2 - x", "B 000.11 - x", "B 000.1 - x", "B 000.09 - x", "B 000.01 - x"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["B 000.01 - x", "B 000.09 - x", "B 000.1 - x", "B 000.11 - x", "B 000.2 - x", "B 001"]);
        assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
        assert_ne!(natural_cmp("a 01", "a 1"), Ordering::Equal);
    }

    #[test]
    fn labels() {
        let label = |file| chapter_label("Berserk", file);
        assert_eq!(label("Berserk 014.xtch"), "Chapter 14");
        assert_eq!(label("Berserk 000.01 - Prologue 11.xtch"), "Chapter 0.01 - Prologue 11");
        assert_eq!(label("Berserk 001-025.xtc"), "Chapters 1-25");
        assert_eq!(label("Berserk 000.xtch"), "Chapter 0");
        assert_eq!(label("Berserk Extra.xtch"), "Extra");
        assert_eq!(label("Berserk.xtch"), "Berserk");
        assert_eq!(label("Other 3.xtch"), "Other 3");
        assert_eq!(chapter_label("Pokémon", "Pokémon 003 - Évoli.xtch"), "Chapter 3 - Évoli");
        assert_eq!(chapter_label("abcdé", "abcdef 1.xtch"), "abcdef 1"); // not cut inside é
        assert!(is_group("Berserk", "Berserk 001-025.xtch"));
        assert!(!is_group("Berserk", "Berserk 001 - 025.xtch"));
    }

    fn card(folders: &[(&str, &str)]) -> Vec<Series> {
        let map: HashMap<&str, &str> = folders.iter().copied().collect();
        scan(|path| map.get(path).map(|s| s.to_string()))
    }

    #[test]
    fn finds_series_anywhere() {
        let shelf = card(&[
            ("/", "Mangas/\nplugins/\n.crosspoint/\nbook.epub\n"),
            ("/plugins", "x.xtch\n"),
            ("/Mangas", "Vagabond/\nBerserk/\nEmpty/\nBroken/\n"),
            ("/Mangas/Vagabond", "Vagabond 2.xtch\n._Vagabond 1.xtch\nVagabond 1.xtch\n.cover.x4\n"),
            ("/Mangas/Berserk", "Berserk 001-025.xtc\n"),
            ("/Mangas/Empty", ""),
        ]);
        let got: Vec<_> = shelf.iter().map(|s| (s.name(), s.files, s.grouped)).collect();
        assert_eq!(got, [("Berserk", 1, true), ("Vagabond", 2, false)]);
        assert_eq!(card(&[]), []);
        assert_eq!(card(&[("/", "a.xtch\n")])[0].name(), "Loose Files");
    }

    #[test]
    fn stops_at_the_depth_limit() {
        let mut calls = 0;
        scan(|_| {
            calls += 1;
            Some("again/\n".into())
        });
        assert_eq!(calls, MAX_DEPTH + 1);
    }

    #[test]
    fn index_round_trip() {
        let shelf = card(&[("/", "É/\n"), ("/É", "É 1.xtch\n")]);
        let text = write_index(&shelf);
        assert_eq!(read_index(&text), Some(shelf));
        assert_eq!(read_index(&text[..text.len() - 1]), None); // cut short
        assert_eq!(read_index("something else"), None);
        assert_eq!(read_index("manga-shelf 1\n"), Some(vec![]));
        assert_eq!(read_index("manga-shelf 1\n/a\t1\n"), None);
    }

    #[test]
    fn progress_round_trip() {
        let mut p = Progress::default();
        assert_eq!((p.set("/a", 40), p.set("/b", 100), p.set("/c", -1)), (0, 0, 0));
        assert_eq!(p.set("/a", 60), 40);
        let mut p = Progress::from_bytes(&p.to_bytes());
        assert_eq!((p.get("/a"), p.get("/b"), p.get("/c")), (60, 100, 0));
        assert_eq!(p.set("/a", -1), 60);
        assert_eq!(p.get("/a"), 0);
        assert_eq!(Progress::from_bytes(b"junk").get("/a"), 0);
    }

    #[test]
    fn where_to_go_on() {
        assert_eq!(next_up(&[]), 0);
        assert_eq!(next_up(&[0, 0]), 0);
        assert_eq!(next_up(&[100, 30, 0]), 1);
        assert_eq!(next_up(&[100, 100, 0]), 2);
        assert_eq!(next_up(&[100, 100]), 1);
    }

    #[test]
    fn recents_and_text() {
        let text = "/a.epub\tA\tMe\t12\nbad\n/b.xtch\tB\t\t-1\n";
        let got = read_recents(text);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].title, got[0].percent, got[1].percent), ("A", 12, -1));
        let long = "é".repeat(150);
        assert_eq!(clip(&long).len(), 200);
        assert_eq!(clip(&format!("x{long}")).len(), 199);
        assert_eq!((parent("/a/b.x"), parent("/b.x"), join("/", "a").as_str()), ("/a", "/", "/a"));
    }

    #[test]
    fn covers() {
        let mut data = b"MSC1\x09\x00\x02\x00".to_vec();
        data.extend([0; 4]);
        let cover = read_cover(&data).unwrap();
        assert_eq!((cover.width, cover.height, cover.rows.len()), (9, 2, 4));
        assert!(read_cover(&data[..11]).is_none());
        assert!(read_cover(b"MSC1").is_none());
        assert!(read_cover(b"").is_none());
    }
}
