//! What is remembered between runs, but for the list of books: one file, because each file
//! opened costs the reader more than what is in it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{Progress, hash, sort_by, sum};

const HEAD: &[u8; 4] = b"BKS1";

/// `parts` behind their lengths. Each says itself whether it is whole.
pub fn join(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + parts.iter().map(|p| p.len() + 4).sum::<usize>());
    out.extend_from_slice(HEAD);
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    for part in parts {
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
    }
    parts.iter().for_each(|part| out.extend_from_slice(part));
    out
}

/// None when it is not such a file. A part that was cut off is empty, and so is one that
/// an earlier version did not write.
pub fn split<const N: usize>(data: &[u8]) -> Option<[&[u8]; N]> {
    let long = |at: usize| Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?) as usize);
    let count = data.starts_with(HEAD).then(|| long(4))??;
    let mut at = count.checked_mul(4)?.checked_add(8)?;
    let mut out = [&data[..0]; N];
    for i in 0..count {
        let end = at.checked_add(long(8 + 4 * i)?)?;
        if let (Some(part), Some(slot)) = (data.get(at..end), out.get_mut(i)) {
            *slot = part;
        }
        at = end;
    }
    Some(out)
}

// ---- marks ----

/// In place of what CrossPoint said, for reading it never knew of.
const AT_LEAST: u8 = 255;

/// What was marked read or unread by hand. CrossPoint cannot be told, so each mark keeps
/// what CrossPoint said then: once it says something else, the file was read on since.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Marks {
    /// Hash of the path, percent to show, and what CrossPoint said.
    entries: Vec<(u32, u8, u8)>,
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn has(&self, path: &str) -> bool {
        !self.is_empty() && self.entries.binary_search_by_key(&hash(path), |e| e.0).is_ok()
    }

    /// How far a file was read, when CrossPoint says `theirs`.
    pub fn apply(&self, path: &str, theirs: i32) -> i32 {
        if self.entries.is_empty() {
            return theirs;
        }
        match self.entries.binary_search_by_key(&hash(path), |e| e.0).map(|at| self.entries[at]) {
            Ok((_, shown, AT_LEAST)) => theirs.max(shown as i32),
            Ok((_, shown, then)) if then == said(theirs) => shown as i32,
            _ => theirs,
        }
    }

    /// Shows a file as read this far until CrossPoint says something else than `theirs`.
    pub fn set(&mut self, path: &str, shown: u8, theirs: i32) {
        let key = hash(path);
        if shown != said(theirs) {
            self.put(key, shown, said(theirs));
        } else if let Ok(at) = self.entries.binary_search_by_key(&key, |e| e.0) {
            self.entries.remove(at);
        }
    }

    /// What CrossPoint says of a file, when this is known here; None: ask. `shown` is
    /// how far it was read, with the marks counted in.
    pub fn theirs(&self, path: &str, shown: u8) -> Option<i32> {
        match self.entries.binary_search_by_key(&hash(path), |e| e.0).map(|at| self.entries[at]) {
            Ok((_, _, AT_LEAST)) => None,
            Ok((_, mark, then)) if mark == shown => Some(then as i32),
            _ => Some(shown as i32),
        }
    }

    /// Read this far, whatever CrossPoint says. Whether that is news.
    pub fn at_least(&mut self, path: &str, shown: u8) -> bool {
        self.at_least_by(hash(path), shown)
    }

    fn at_least_by(&mut self, key: u32, shown: u8) -> bool {
        let known = self.entries.binary_search_by_key(&key, |e| e.0).is_ok_and(|at| self.entries[at].2 != AT_LEAST || self.entries[at].1 >= shown);
        if shown > 0 && !known {
            self.put(key, shown, AT_LEAST);
        }
        shown > 0 && !known
    }

    /// Counts in, by the same hashes, what CrossPoint never knew of. Whether any was news.
    pub fn raise(&self, progress: &mut Progress) -> bool {
        let mut news = false;
        for (key, shown, _) in self.entries.iter().filter(|e| e.2 == AT_LEAST) {
            news |= progress.raise(*key, *shown);
        }
        news
    }

    fn put(&mut self, key: u32, shown: u8, then: u8) {
        match self.entries.binary_search_by_key(&key, |e| e.0) {
            Ok(at) => self.entries[at] = (key, shown, then),
            Err(at) => self.entries.insert(at, (key, shown, then)),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.entries.len() * 6);
        out.extend_from_slice(b"BKM1");
        for (key, shown, then) in &self.entries {
            out.extend_from_slice(&key.to_le_bytes());
            out.extend_from_slice(&[*shown, *then]);
        }
        out.extend_from_slice(&sum(&out).to_le_bytes());
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Marks> {
        let body = whole(data, b"BKM1", 6)?;
        let entries: Vec<_> = body.chunks_exact(6).map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4].min(100), c[5])).collect();
        entries.is_sorted_by_key(|e| e.0).then_some(Marks { entries })
    }

    /// Takes in `read.bin`, how far chapters were read inside the app in 0.4 and 0.5.
    /// Whether it was whole.
    pub fn take_places(&mut self, data: &[u8]) -> bool {
        let places = whole(data, b"BKR1", 8);
        for c in places.unwrap_or_default().chunks_exact(8) {
            self.at_least_by(u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[7].min(100));
        }
        places.is_some()
    }
}

fn said(theirs: i32) -> u8 {
    theirs.clamp(0, 100) as u8
}

/// Entries of `size` bytes between a head and their sum.
fn whole<'a>(data: &'a [u8], head: &[u8], size: usize) -> Option<&'a [u8]> {
    let (all, sum_then) = data.split_last_chunk::<4>()?;
    all.strip_prefix(head).filter(|b| b.len() % size == 0 && sum(all) == u32::from_le_bytes(*sum_then))
}

// ---- covers ----

/// Bytes for one cover, `COVERS` of them in a file.
pub const COVER: usize = 8 + 15 * 160;
pub const COVERS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Not asked for yet.
    Unknown,
    There,
    /// It has none.
    None,
}

/// Where each cover is in the app's own `covers-N.pak` files.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Slots {
    /// Hash of the folder or book; 0 is free.
    entries: Vec<(u32, Kept)>,
}

impl Slots {
    pub fn find(&self, key: &str) -> Option<(usize, Kept)> {
        let key = hash(key).max(1);
        self.entries.iter().position(|e| e.0 == key).map(|at| (at, self.entries[at].1))
    }

    pub fn set(&mut self, at: usize, kept: Kept) {
        self.entries[at].1 = kept;
    }

    /// Makes room for these, and lets go of all others. Those known stay where they are.
    pub fn keep<'a>(&mut self, keys: impl Iterator<Item = &'a str>) {
        let mut wanted: Vec<(u32, u32)> = keys.enumerate().map(|(n, k)| (hash(k).max(1), n as u32)).collect();
        let order = |a: &(u32, u32), b: &(u32, u32)| a.0.cmp(&b.0);
        sort_by(&mut wanted, order);
        wanted.dedup_by_key(|w| w.0); // the first of each
        for e in &mut self.entries {
            match wanted.binary_search_by_key(&e.0, |w| w.0) {
                Ok(at) => wanted[at].1 = u32::MAX,
                Err(_) => *e = (0, Kept::Unknown),
            }
        }
        wanted.retain(|w| w.1 != u32::MAX);
        sort_by(&mut wanted, |a, b| a.1.cmp(&b.1)); // beside each other on the shelf, and here
        let mut free = 0;
        for (key, _) in wanted {
            while free < self.entries.len() && self.entries[free].0 != 0 {
                free += 1;
            }
            if free == self.entries.len() {
                self.entries.push((0, Kept::Unknown));
            }
            self.entries[free] = (key, Kept::Unknown);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.entries.len() * 5);
        out.extend_from_slice(b"BKC1");
        for (key, kept) in &self.entries {
            out.extend_from_slice(&key.to_le_bytes());
            out.push(*kept as u8);
        }
        out.extend_from_slice(&sum(&out).to_le_bytes());
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Slots> {
        let kept = |b: u8| [Kept::Unknown, Kept::There, Kept::None].get(b as usize).copied();
        let entry = |c: &[u8]| Some((u32::from_le_bytes([c[0], c[1], c[2], c[3]]), kept(c[4])?));
        Some(Slots { entries: whole(data, b"BKC1", 5)?.chunks_exact(5).map(entry).collect::<Option<_>>()? })
    }
}

/// The cover in one slot's bytes, without what follows it.
pub fn cover_in(slot: &[u8]) -> Option<&[u8]> {
    let head: &[u8; 4] = slot.strip_prefix(b"MSC1")?.first_chunk()?;
    let (w, h) = (u16::from_le_bytes([head[0], head[1]]) as usize, u16::from_le_bytes([head[2], head[3]]) as usize);
    slot.get(..8 + w.div_ceil(8) * h).filter(|data| crate::read_cover(data).is_some())
}

/// Which stretches of slots to read for these: close ones in one go, never across files.
pub fn runs(mut slots: Vec<usize>) -> Vec<(usize, usize)> {
    sort_by(&mut slots, |a, b| a.cmp(b));
    let mut out: Vec<(usize, usize)> = Vec::new();
    for at in slots {
        match out.last_mut() {
            Some((from, to)) if *from / COVERS == at / COVERS && at - *to <= 6 => *to = at,
            _ => out.push((at, at)),
        }
    }
    out
}

// ---- the last visit ----

const SESSION: &str = "session 1";

/// The files of a series as they are listed, with all that listing them again takes: back
/// from a chapter, nothing else need be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// The series' folder; empty for books, which may lie anywhere.
    pub path: String,
    pub name: String,
    /// The name of the `Panels` folder, if any.
    pub panels: String,
    /// Read in whole pages, though there are panels.
    pub whole: bool,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A chapter's name, or a book's path.
    pub file: String,
    pub pages: bool,
    pub panels: bool,
    /// Marked by hand: what CrossPoint says of it is not all there is.
    pub marked: bool,
    pub percent: u8,
    /// Of a book; a chapter's comes from its name.
    pub label: String,
}

impl List {
    pub fn label(&self, i: usize) -> String {
        let row = &self.rows[i];
        if self.path.is_empty() { row.label.clone() } else { crate::chapter_label(&self.name, &row.file) }
    }

    /// The path a file is known by.
    pub fn full(&self, i: usize) -> String {
        let file = &self.rows[i].file;
        if self.path.is_empty() { file.clone() } else { crate::join(&self.path, file) }
    }

    pub fn as_panels(&self, i: usize, whole: bool) -> bool {
        let row = &self.rows[i];
        row.panels && !(whole && row.pages)
    }

    /// The file one opens as.
    pub fn file(&self, i: usize, whole: bool) -> String {
        if self.as_panels(i, whole) { crate::join(&crate::join(&self.path, &self.panels), &self.rows[i].file) } else { self.full(i) }
    }

    /// Whether both versions of some chapter are there.
    pub fn choice(&self) -> bool {
        self.rows.iter().any(|r| r.pages && r.panels)
    }

    /// Which one a file is, in either version.
    pub fn find(&self, file: &str) -> Option<usize> {
        let of_series = self.path.is_empty() || crate::folder_of(file) == self.path;
        let name = if self.path.is_empty() { file } else { crate::file_name(file) };
        self.rows.iter().position(|r| of_series && r.file == name)
    }

    /// Where to go on.
    pub fn next(&self) -> Option<usize> {
        crate::next_up(&self.rows.iter().map(|r| r.percent).collect::<Vec<_>>())
    }

    fn write(&self, out: &mut String) {
        for field in ["\n", &self.path, "\t", &self.name, "\t", &self.panels, if self.whole { "\t1" } else { "\t0" }] {
            out.push_str(field);
        }
        for r in &self.rows {
            out.push('\n');
            out.push_str(&r.file);
            for value in [r.pages as u32 + 2 * r.panels as u32 + 4 * r.marked as u32, r.percent as u32] {
                out.push('\t');
                crate::push_number(out, value);
            }
            if !r.label.is_empty() {
                out.push('\t');
                out.push_str(&r.label);
            }
        }
    }

    /// None when there is none, or only the names of the files, as up to 0.7.
    fn read(text: &str) -> Option<List> {
        let mut lines = text.split('\n');
        let mut head = lines.next()?.split('\t');
        let (path, name, panels, whole) = (head.next()?, head.next()?, head.next()?, head.next()? == "1");
        let row = |line: &str| {
            let mut fields = line.split('\t');
            let file = fields.next()?.into();
            let (kind, percent) = (fields.next()?.parse::<u32>().ok()?, fields.next()?.parse::<u8>().ok()?.min(100));
            let label = fields.next().unwrap_or_default().into();
            Some(Row { file, pages: kind & 1 > 0, panels: kind & 2 > 0, marked: kind & 4 > 0, percent, label })
        };
        let rows: Vec<Row> = lines.map(row).collect::<Option<_>>()?;
        (!rows.is_empty()).then(|| List { path: path.into(), name: name.into(), panels: panels.into(), whole, rows })
    }
}

/// What the app showed, the file it opened, and the list that one is in.
pub fn session(view: &str, opened: &str, list: Option<&List>) -> String {
    let mut body = String::from(view);
    body.push('\n');
    body.push_str(opened);
    if let Some(list) = list {
        list.write(&mut body);
    }
    crate::seal(SESSION, &body)
}

pub fn read_session(data: &[u8]) -> Option<(&str, &str, Option<List>)> {
    let (view, rest) = crate::unseal(SESSION, data)?.split_once('\n')?;
    let (opened, list) = rest.split_once('\n').unwrap_or((rest, ""));
    Some((view, opened, List::read(list)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts() {
        let data = join(&[b"one", b"", b"three"]);
        assert_eq!(split::<3>(&data), Some([&b"one"[..], b"", b"three"]));
        assert_eq!(split::<2>(&data), Some([&b"one"[..], b""]));
        assert_eq!(split::<4>(&data), Some([&b"one"[..], b"", b"three", b""]));
        assert_eq!(split::<3>(&data[..data.len() - 1]), Some([&b"one"[..], b"", b""]));
        for end in 0..data.len() {
            split::<3>(&data[..end]);
        }
        assert_eq!(split::<3>(b"BKS1\xff\xff\xff\xff\xff\xff\xff\xff"), None);
        assert_eq!(split::<3>(b"BKR1"), None);
    }

    #[test]
    fn marked_by_hand() {
        let mut m = Marks::default();
        assert_eq!((m.apply("/a", -1), m.apply("/a", 40)), (-1, 40));
        m.set("/a", 100, -1);
        m.set("/b", 0, 100);
        assert!(m.at_least("/c", 60) && !m.at_least("/c", 50) && !m.at_least("/d", 0));
        let m = Marks::from_bytes(&m.to_bytes()).unwrap();
        assert_eq!((m.apply("/a", -1), m.apply("/a", 3)), (100, 3), "until it is opened");
        assert_eq!((m.apply("/b", 100), m.apply("/b", 5)), (0, 5));
        assert_eq!((m.apply("/c", -1), m.apply("/c", 90)), (60, 90));
        assert_eq!((m.theirs("/a", 100), m.theirs("/a", 3), m.theirs("/b", 0)), (Some(0), Some(3), Some(100)));
        assert_eq!((m.theirs("/c", 60), m.theirs("/new", 7)), (None, Some(7)));
        let data = m.to_bytes();
        assert!((0..data.len()).all(|end| Marks::from_bytes(&data[..end]).is_none()));
    }

    #[test]
    fn what_0_4_read() {
        let mut data = b"BKR1".to_vec();
        data.extend_from_slice(&hash("/a").to_le_bytes());
        data.extend_from_slice(&[9, 0, 2, 55]);
        data.extend_from_slice(&sum(&data).to_le_bytes());
        let mut m = Marks::default();
        assert!(!m.take_places(&data[1..]) && m.is_empty());
        assert!(m.take_places(&data));
        assert_eq!((m.apply("/a", -1), m.apply("/a", 70)), (55, 70));
        let mut p = Progress::default();
        assert!(m.raise(&mut p) && !m.raise(&mut p));
        assert_eq!(p.get("/a"), 55);
    }

    #[test]
    fn last_visit() {
        let row = |file: &str, percent, label: &str| Row { file: file.into(), pages: true, panels: percent > 0, marked: percent > 50, percent, label: label.into() };
        let list = List { path: "/a/b".into(), name: "b".into(), panels: "Panels".into(), whole: true, rows: vec![row("b 1.xtch", 100, ""), row("b 2.xtch", 0, "")] };
        let data = session("1 2", "/a/b/b 1.xtch", Some(&list));
        assert_eq!(read_session(data.as_bytes()), Some(("1 2", "/a/b/b 1.xtch", Some(list.clone()))));
        assert_eq!((list.label(0).as_str(), list.file(0, false).as_str(), list.file(0, true).as_str()), ("Chapter 1", "/a/b/Panels/b 1.xtch", "/a/b/b 1.xtch"));
        assert_eq!((list.find("/a/b/Panels/b 2.xtch"), list.find("/a/b 2.xtch"), list.next(), list.choice()), (Some(1), None, Some(1), true));
        let books = List { rows: vec![row("/x/1.epub", 7, "1. One")], ..List::default() };
        let data = session("1", "/x/1.epub", Some(&books));
        assert_eq!(read_session(data.as_bytes()), Some(("1", "/x/1.epub", Some(books.clone()))));
        assert_eq!((books.find("/x/1.epub"), books.full(0).as_str(), books.label(0).as_str()), (Some(0), "/x/1.epub", "1. One"));
        assert_eq!(read_session(session("1", "", None).as_bytes()), Some(("1", "", None)));
        assert_eq!(read_session(&data.as_bytes()[..data.len() - 1]), None);
        let old = crate::seal("session 1", "1\n/a/b 1.xtch\nb 1.xtch\nb 2.xtch"); // up to 0.7
        assert_eq!(read_session(old.as_bytes()), Some(("1", "/a/b 1.xtch", None)));
    }

    #[test]
    fn cover_slots() {
        let mut s = Slots::default();
        s.keep(["/a", "/b", "/a", "/c"].into_iter());
        assert_eq!((s.find("/b"), s.find("/d")), (Some((1, Kept::Unknown)), None));
        s.set(1, Kept::There);
        s.set(2, Kept::None);
        s.keep(["/x", "/b", "/c", "/y"].into_iter());
        assert_eq!((s.find("/a"), s.find("/x"), s.find("/y")), (None, Some((0, Kept::Unknown)), Some((3, Kept::Unknown))));
        assert_eq!((s.find("/b"), s.find("/c")), (Some((1, Kept::There)), Some((2, Kept::None))));
        assert_eq!(Slots::from_bytes(&s.to_bytes()), Some(s));
        assert_eq!(runs(vec![9, 1, 2, 15, 16, 17]), [(1, 2), (9, 15), (16, 17)]);
        assert_eq!(runs(vec![]), []);
        let mut slot = b"MSC1\x09\x00\x02\x00abcd".to_vec();
        assert_eq!(cover_in(&slot), Some(&slot.clone()[..]));
        slot.extend_from_slice(&[0; 9]);
        assert_eq!((cover_in(&slot).map(|c| c.len()), cover_in(&slot[..11]), cover_in(&[0; COVER])), (Some(12), None, None));
    }
}
