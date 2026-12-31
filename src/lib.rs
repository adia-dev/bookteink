//! Everything the app decides without a screen: which folders are series, how
//! chapters sort and read, and what is remembered between runs. No firmware
//! calls here, so `cargo test` runs it on the desktop.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod epub;
pub mod kept;
pub mod library;
pub mod planks;
pub mod stats;

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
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

/// Files CrossPoint opens as books. Its own crash reports are text files too.
pub fn is_book(name: &str) -> bool {
    let known = name.rsplit_once('.').is_some_and(|(_, ext)| ["epub", "txt", "md"].iter().any(|e| ext.eq_ignore_ascii_case(e)));
    known && !name.starts_with('.') && !name.starts_with("crash_report")
}

/// Folders that never hold books or manga.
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

/// The folder in a series that holds its chapters once more, made to be read panel by
/// panel, each under the name it has in the series.
const PANELS: &str = "Panels";

/// The series a folder belongs to: its own, or for a `Panels` folder the one it is in.
pub fn series_of(folder: &str) -> &str {
    let (above, name) = (parent(folder), file_name(folder));
    if name.eq_ignore_ascii_case(PANELS) && above != "/" { above } else { folder }
}

/// The folder of the series a manga file belongs to.
pub fn folder_of(path: &str) -> &str {
    series_of(parent(path))
}

/// The chapter a file is a version of, by its path in the series' own folder: all that is
/// remembered goes by that.
pub fn chapter_of(path: &str) -> Cow<'_, str> {
    let (own, folder) = (parent(path), folder_of(path));
    if own != folder && is_manga(file_name(path)) { Cow::Owned(join(folder, file_name(path))) } else { Cow::Borrowed(path) }
}

/// Where the app kept its files as Manga Shelf, going by where it is now. None when it
/// still runs from that folder.
pub fn old_home(home: &str) -> Option<String> {
    let old = "manga-shelf";
    (home.starts_with('/') && !file_name(home).eq_ignore_ascii_case(old)).then(|| join(parent(home), old))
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
    /// The name of its `Panels` folder as the card has it, when there are chapters in it.
    pub panels: String,
    /// It is read in whole pages all the same.
    pub whole: bool,
}

impl Series {
    pub fn name(&self) -> &str {
        match file_name(&self.path) {
            "" => "Loose Files",
            name => name,
        }
    }
}

/// What a folder holds, in the card's order.
#[derive(Default)]
pub struct Listing<'a> {
    pub manga: Vec<&'a str>,
    pub books: Vec<&'a str>,
    /// Those worth looking into.
    pub folders: Vec<&'a str>,
}

/// Reads one folder's listing: `name\n`, folders end in `/`.
pub fn read_listing(listing: &str) -> Listing<'_> {
    let mut found = Listing::default();
    for name in listing.lines() {
        match name.strip_suffix('/') {
            Some(folder) if !folder.is_empty() && !skip_folder(folder) => found.folders.push(folder),
            None if is_manga(name) => found.manga.push(name),
            None if is_book(name) => found.books.push(name),
            _ => {}
        }
    }
    found
}

/// One chapter of a series, and which versions of it there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    pub file: String,
    pub pages: bool,
    pub panels: bool,
}

impl Chapter {
    /// Whether it opens as panels. `whole`: whole pages are wanted, where there are any.
    pub fn as_panels(&self, whole: bool) -> bool {
        self.panels && !(whole && self.pages)
    }
}

/// The chapters of a series in reading order, and the name of its `Panels` folder when it
/// has chapters. `names` is the listing of its folder, and then `Panels/name` for each
/// file in that one.
pub fn chapters(names: &str) -> (Vec<Chapter>, String) {
    let mut panels = String::new();
    let mut all: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for line in names.lines().filter(|l| is_manga(file_name(l))) {
        match line.split_once('/') {
            Some((folder, name)) => {
                all.entry(name).or_default().1 = true;
                panels = folder.into();
            }
            None => all.entry(line).or_default().0 = true,
        }
    }
    let mut all: Vec<Chapter> = all.into_iter().map(|(name, (pages, panels))| Chapter { file: name.into(), pages, panels }).collect();
    sort_by(&mut all, |a, b| file_cmp(&a.file, &b.file));
    (all, panels)
}

/// The `Panels` folder among a series' folders.
pub fn panels_folder<'a>(folder: &str, listing: &'a str) -> Option<&'a str> {
    if folder == "/" { None } else { listing.lines().find_map(|line| line.strip_suffix('/').filter(|n| n.eq_ignore_ascii_case(PANELS))) }
}

/// Every manga series on the card, and the path of every book. `list` gives a folder's
/// listing, or None when it cannot be read (that folder is left out, the rest still counts).
pub fn scan(mut list: impl FnMut(&str) -> Option<String>) -> (Vec<Series>, Vec<String>) {
    let (mut found, mut books) = (Vec::new(), Vec::new());
    let mut todo = Vec::new();
    todo.push((String::from("/"), 0));
    while let Some((path, depth)) = todo.pop() {
        let Some(listing) = list(&path) else { continue };
        let Listing { manga: files, books: here, folders } = read_listing(&listing);
        books.extend(here.iter().map(|name| join(&path, name)));
        // Its chapters made for panels are the series' own, not a series beside it.
        let within = panels_folder(&path, &listing).filter(|_| depth < MAX_DEPTH);
        let more = within.and_then(|name| list(&join(&path, name))).unwrap_or_default();
        let more = read_listing(&more);
        if depth < MAX_DEPTH {
            todo.extend(folders.iter().filter(|&&name| within != Some(name)).map(|name| (join(&path, name), depth + 1)));
        }
        if let Some(name) = within {
            let inside = join(&path, name);
            books.extend(more.books.iter().map(|book| join(&inside, book)));
            todo.extend(more.folders.iter().filter(|_| depth + 1 < MAX_DEPTH).map(|name| (join(&inside, name), depth + 2)));
        }
        if let Some(first) = files.first().or(more.manga.first()) {
            let grouped = is_group(file_name(&path), first);
            let own: BTreeMap<&str, ()> = map_of(files.iter().filter(|_| !more.manga.is_empty()).map(|&f| (f, ())));
            let count = files.len() + more.manga.iter().filter(|f| !own.contains_key(*f)).count();
            let panels = String::from(within.filter(|_| !more.manga.is_empty()).unwrap_or_default());
            found.push(Series { path, files: count.min(u16::MAX as usize) as u16, read: 0, grouped, checked: false, panels, whole: false });
        }
    }
    (found, books)
}

// ---- sorting ----

/// Like `sort_by`, but all lists share one copy of the sorting code: each kind of list
/// would add 4 KB to the app, which is read from the card whenever it opens.
pub fn sort_by<T>(list: &mut Vec<T>, cmp: impl Fn(&T, &T) -> Ordering) {
    let order = order_of(list.len(), &|a, b| cmp(&list[a], &list[b]));
    let mut from: Vec<Option<T>> = core::mem::take(list).into_iter().map(Some).collect();
    list.extend(order.into_iter().filter_map(|at| from[at].take()));
}

fn order_of(len: usize, cmp: &dyn Fn(usize, usize) -> Ordering) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_by(|&a, &b| cmp(a, b));
    order
}

/// Like `collect`, which would bring its own sorting code too.
pub fn map_of<K: Ord, V>(pairs: impl Iterator<Item = (K, V)>) -> BTreeMap<K, V> {
    let mut map = BTreeMap::new();
    pairs.for_each(|(key, value)| _ = map.insert(key, value));
    map
}

// ---- files of the app's own ----

/// Of what is written, a power cut may keep only part. So a file says how long it is and
/// what its bytes add up to: `kind length sum`, then the text.
pub fn seal(kind: &str, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 40);
    out.push_str(kind);
    for value in [body.len() as u32, sum(body.as_bytes())] {
        out.push(' ');
        push_number(&mut out, value);
    }
    out.push('\n');
    out.push_str(body);
    out
}

/// The text of a sealed file. None when it is another kind of file, or not whole.
pub fn unseal<'a>(kind: &str, data: &'a [u8]) -> Option<&'a str> {
    let end = data.iter().take(60).position(|&b| b == b'\n')?;
    let head = core::str::from_utf8(&data[..end]).ok()?;
    let mut numbers = head.strip_prefix(kind)?.strip_prefix(' ')?.split(' ').map(|n| n.parse::<u32>().ok());
    let (len, sum_then) = (numbers.next()??, numbers.next()??);
    let body = data[end + 1..].get(..len as usize)?;
    (sum(body) == sum_then).then(|| core::str::from_utf8(body).ok())?
}

/// Four bytes at a time: this runs over all the app remembers at every start.
pub fn sum(data: &[u8]) -> u32 {
    let mix = |h: u32, v: u32| (h ^ v).wrapping_mul(0x0100_0193).rotate_left(5);
    let words = data.chunks_exact(4);
    let rest = words.remainder().iter().fold(data.len() as u32, |h, &b| mix(h, b as u32));
    words.fold(rest, |h, w| mix(h, u32::from_le_bytes([w[0], w[1], w[2], w[3]])))
}

/// The kind of file up to 0.2, under the app's first name and not sealed.
const INDEX_1: &str = "manga-shelf 1\n";
const INDEX: &str = "manga 2";

pub fn write_index(shelf: &[Series]) -> String {
    let mut out = String::new();
    for s in shelf {
        out.push_str(&s.path);
        for value in [s.files, s.read, s.grouped as u16, s.checked as u16] {
            out.push('\t');
            push_number(&mut out, value as u32);
        }
        if !s.panels.is_empty() {
            out.push('\t'); // 0.6 does not look this far
            out.push_str(&s.panels);
            out.push_str(if s.whole { "\t1" } else { "\t0" });
        }
        out.push('\n');
    }
    seal(INDEX, &out)
}

/// None when it was not written whole: scan again.
pub fn read_index(data: &[u8]) -> Option<Vec<Series>> {
    let body = match data.strip_prefix(INDEX_1.as_bytes()) {
        Some(old) => core::str::from_utf8(old).ok().filter(|t| t.is_empty() || t.ends_with('\n'))?,
        None => unseal(INDEX, data)?,
    };
    body.lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let mut value = || fields.next()?.parse::<u16>().ok();
            let (files, read, grouped, checked) = (value()?, value()?, value()? != 0, value()? != 0);
            let panels = String::from(fields.next().unwrap_or_default());
            Some(Series { path: String::from(path), files, read, grouped, checked, panels, whole: fields.next() == Some("1") })
        })
        .collect()
}

/// The `Panels` folders 0.5 knew of: it kept their names at the end of the lines.
pub fn panels_in(index: &[u8]) -> Vec<String> {
    let folder = |line: &str| {
        let mut fields = line.split('\t');
        let path = fields.next().filter(|p| p.starts_with('/'))?;
        fields.nth(4).filter(|name| !name.is_empty()).map(|name| join(path, name))
    };
    unseal(INDEX, index).unwrap_or_default().lines().filter_map(folder).collect()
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

pub fn hash(path: &str) -> u32 {
    path.bytes().fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

impl Progress {
    pub fn get(&self, path: &str) -> u8 {
        let key = hash(path);
        self.entries.binary_search_by_key(&key, |e| e.0).map_or(0, |at| self.entries[at].1)
    }

    /// Makes it no less than this, by the hash of a path. Whether it was.
    pub fn raise(&mut self, key: u32, percent: u8) -> bool {
        match self.entries.binary_search_by_key(&key, |e| e.0) {
            Ok(at) if self.entries[at].1 >= percent => return false,
            Ok(at) => self.entries[at].1 = percent,
            Err(at) => self.entries.insert(at, (key, percent)),
        }
        true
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

    /// The marker, five bytes an entry, and their sum. Up to 0.2 there was no sum, and
    /// that version still reads this.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.entries.len() * 5);
        out.extend_from_slice(b"MSP1");
        for (key, percent) in &self.entries {
            out.extend_from_slice(&key.to_le_bytes());
            out.push(*percent);
        }
        out.extend_from_slice(&sum(&out).to_le_bytes());
        out
    }

    /// None when it is not whole: ask the firmware again. `old`: it may be from 0.2 or before.
    pub fn from_bytes(data: &[u8], old: bool) -> Option<Progress> {
        let body = data.strip_prefix(b"MSP1")?;
        let body = match body.len() % 5 {
            0 if old => body,
            4 => {
                let (_, sum_then) = data.split_last_chunk::<4>()?;
                let whole = sum(&data[..data.len() - 4]) == u32::from_le_bytes(*sum_then);
                whole.then(|| &body[..body.len() - 4])?
            }
            _ => return None,
        };
        let mut entries: Vec<(u32, u8)> =
            body.chunks_exact(5).map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), c[4].min(100))).collect();
        if !entries.is_sorted_by_key(|e| e.0) {
            sort_by(&mut entries, |a, b| a.0.cmp(&b.0));
        }
        entries.dedup_by_key(|e| e.0);
        Some(Progress { entries })
    }
}

/// Where to go on in a series: the furthest file opened, or the one after it when that
/// is finished. After the last one, the first that was skipped; None when all are read.
pub fn next_up(percents: &[u8]) -> Option<usize> {
    let unread = |from: usize| percents[from..].iter().position(|&p| p < 100).map(|at| from + at);
    unread(percents.iter().rposition(|&p| p > 0).unwrap_or(0)).or_else(|| unread(0))
}

// ---- recently opened books ----

#[derive(Debug, PartialEq, Eq)]
pub struct Recent<'a> {
    pub path: &'a str,
    pub title: &'a str,
    pub author: &'a str,
    pub percent: i32,
}

/// The firmware's list: `path\ttitle\tauthor\tpercent` a line, newest first.
pub fn read_recents(text: &str) -> Vec<Recent<'_>> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let title = fields.next()?;
            let author = fields.next()?;
            let percent = fields.next()?.parse().ok()?;
            Some(Recent { path, title, author, percent })
        })
        .collect()
}

// ---- covers ----

/// A `.cover.x4` file: `MSC1`, width, height (u16, little-endian),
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

/// The part of a 1-bit picture that fits in `w` by `h`, cut evenly from both sides,
/// as a `.cover.x4` file's bytes. None when it is not whole, or is the stand-in
/// CrossPoint gives a book without a cover: white on top, all black below.
pub fn fit_cover(data: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let (head, rows) = data.split_at_checked(4)?;
    let (from_w, from_h) = (u16::from_le_bytes([head[0], head[1]]) as usize, u16::from_le_bytes([head[2], head[3]]) as usize);
    let stride = from_w.div_ceil(8);
    if from_w == 0 || from_h == 0 || rows.len() != stride * from_h {
        return None;
    }
    let dark = |x: usize, y: usize| rows[y * stride + x / 8] & (0x80 >> (x % 8)) != 0;
    let stand_in = from_w == from_h * 2 / 3 && (from_h / 3..from_h).all(|y| (0..from_w).all(|x| dark(x, y)));
    if stand_in {
        return None;
    }
    let (left, top) = (from_w.saturating_sub(w) / 2, from_h.saturating_sub(h) / 2);
    let (w, h) = (from_w.min(w), from_h.min(h));
    let mut out = blank_cover(w, h);
    // A byte at a time: a pixel at a time is most of what a page costs.
    let (skip, shift) = (left / 8, left % 8);
    for (y, line) in out[8..].chunks_exact_mut(w.div_ceil(8)).enumerate() {
        let row = &rows[(top + y) * stride..][..stride];
        for (at, byte) in line.iter_mut().enumerate() {
            let next = row.get(skip + at + 1).copied().unwrap_or(0);
            *byte = (u16::from_be_bytes([row[skip + at], next]) << shift >> 8) as u8;
        }
        if w % 8 > 0 && let Some(last) = line.last_mut() {
            *last &= 0xff << (8 - w % 8);
        }
    }
    Some(out)
}

/// A cover at half its size, its greys kept as well as one bit allows.
pub fn half_cover(cover: &Cover) -> Vec<u8> {
    let stride = (cover.width as usize).div_ceil(8);
    let dark = |x: usize, y: usize| (cover.rows[y * stride + x / 8] >> (7 - x % 8)) & 1;
    paint(cover.width as usize / 2, cover.height as usize / 2, |x, y| {
        let ink = dark(2 * x, 2 * y) + dark(2 * x + 1, 2 * y) + dark(2 * x, 2 * y + 1) + dark(2 * x + 1, 2 * y + 1);
        ink > [[0, 2], [3, 1]][y % 2][x % 2]
    })
}

fn blank_cover(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0; 8 + w.div_ceil(8) * h];
    out[..4].copy_from_slice(b"MSC1");
    out[4..6].copy_from_slice(&(w as u16).to_le_bytes());
    out[6..8].copy_from_slice(&(h as u16).to_le_bytes());
    out
}

fn paint(w: usize, h: usize, dark: impl Fn(usize, usize) -> bool) -> Vec<u8> {
    let stride = w.div_ceil(8);
    let mut out = blank_cover(w, h);
    for y in 0..h {
        for x in (0..w).filter(|&x| dark(x, y)) {
            out[8 + y * stride + x / 8] |= 0x80 >> (x % 8);
        }
    }
    out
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
        scan(|path| map.get(path).map(|s| s.to_string())).0
    }

    #[test]
    fn panels_folders() {
        let map: HashMap<&str, &str> = [("/", "m/\nPanels/\n"), ("/m", "Fox/\n"), ("/m/Fox", "Fox 1.xtch\npanels/\nExtra/\n"), ("/m/Fox/panels", "Fox 1.xtch\n"), ("/m/Fox/Extra", "a.xtch\n"), ("/Panels", "b.xtch\n")].into();
        let (found, _) = scan(|path| map.get(path).map(|s| s.to_string()));
        let mut names: Vec<&str> = found.iter().map(|s| s.path.as_str()).collect();
        names.sort();
        assert_eq!(names, ["/Panels", "/m/Fox", "/m/Fox/Extra"]);
        assert_eq!(chapter_of("/m/Fox/Panels/Fox 1.xtch"), "/m/Fox/Fox 1.xtch");
        for own in ["/m/A/A 1.xtch", "/Panels/A 1.xtch", "/A 1.xtch", "/m/A/Panels/notes.txt"] {
            assert_eq!(chapter_of(own), own);
        }
        // The list as 0.5 kept it.
        let index = seal(INDEX, "/m/Fox\t1\t0\t0\t1\tpanels\n/m/Cat\t1\t0\t0\t1\n");
        assert_eq!(panels_in(index.as_bytes()), ["/m/Fox/panels"]);
        assert_eq!(read_index(index.as_bytes()).unwrap().len(), 2);
    }

    #[test]
    fn panel_versions() {
        let (all, folder) = chapters("A 2.xtch\nA 10.xtch\nPanels/\nA 1.xtch\nnotes.txt\nPanels/A 10.xtch\nPanels/A 3.xtch\nPanels/._A 1.xtch\nPanels/A 1.xtch\n");
        let seen: Vec<_> = all.iter().map(|c| (c.file.as_str(), c.as_panels(false), c.as_panels(true))).collect();
        assert_eq!(seen, [("A 1.xtch", true, false), ("A 2.xtch", false, false), ("A 3.xtch", true, true), ("A 10.xtch", true, false)]);
        assert_eq!(folder, "Panels");
        assert_eq!(chapters("Panels/\n"), (vec![], String::new()));

        let mut found = card(&[
            ("/", "m/\n"),
            ("/m", "A/\nB/\nC/\n"),
            ("/m/A", "A 1.xtch\nA 2.xtch\nPanels/\n"),
            ("/m/A/Panels", "A 2.xtch\nA 3.xtch\nextra/\n"),
            ("/m/A/Panels/extra", "x.xtch\n"),
            ("/m/B", "panels/\n"),
            ("/m/B/panels", "B 1.xtch\n"),
            ("/m/C", "Panels/\nC 1.xtch\n"),
            ("/m/C/Panels", ""),
        ]);
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let seen: Vec<_> = found.iter().map(|s| (s.path.as_str(), s.files, s.panels.as_str())).collect();
        assert_eq!(seen, [("/m/A", 3, "Panels"), ("/m/A/Panels/extra", 1, ""), ("/m/B", 1, "panels"), ("/m/C", 1, "")]);
        found[0].whole = true;
        assert_eq!(read_index(write_index(&found).as_bytes()).unwrap(), found);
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
        assert_eq!(read_index(text.as_bytes()), Some(shelf));
        for end in 0..text.len() {
            assert_eq!(read_index(&text.as_bytes()[..end]), None); // cut short
        }
        assert_eq!(read_index(text.replace("1.xtch", "2.xtch").replace("\t1\t", "\t2\t").as_bytes()), None);
        assert_eq!(read_index(b"something else"), None);
        // As 0.1 and 0.2 wrote it.
        assert_eq!(read_index(b"manga-shelf 1\n"), Some(vec![]));
        assert_eq!(read_index(b"manga-shelf 1\n/a\t1\n"), None);
        assert_eq!(read_index("manga-shelf 1\n/É\t1\t0\t0\t1\n".as_bytes()).unwrap()[0].name(), "É");
    }

    #[test]
    fn progress_round_trip() {
        let mut p = Progress::default();
        assert_eq!((p.set("/a", 40), p.set("/b", 100), p.set("/c", -1)), (0, 0, 0));
        assert_eq!(p.set("/a", 60), 40);
        let data = p.to_bytes();
        for end in 0..data.len() {
            assert!(Progress::from_bytes(&data[..end], false).is_none());
        }
        let mut p = Progress::from_bytes(&data, false).unwrap();
        assert_eq!((p.get("/a"), p.get("/b"), p.get("/c")), (60, 100, 0));
        assert_eq!(p.set("/a", -1), 60);
        assert_eq!(p.get("/a"), 0);
        // As 0.1 and 0.2 wrote it, and as they read what is written now.
        let old = &data[..data.len() - 4];
        assert_eq!(Progress::from_bytes(old, true).unwrap().get("/a"), 60);
        assert!(Progress::from_bytes(old, false).is_none() && Progress::from_bytes(&old[..old.len() - 1], true).is_none());
        assert_eq!(data[4..].chunks_exact(5).count(), 2);
        assert!(Progress::from_bytes(b"junk", true).is_none() && Progress::from_bytes(b"", true).is_none());
    }

    #[test]
    fn the_folder_it_had_before() {
        assert_eq!(old_home("/plugins/bookteink").as_deref(), Some("/plugins/manga-shelf"));
        assert_eq!(old_home("/app").as_deref(), Some("/manga-shelf"));
        assert_eq!(old_home("/plugins/Manga-Shelf"), None);
        assert_eq!(old_home(""), None);
    }

    #[test]
    fn where_to_go_on() {
        assert_eq!(next_up(&[]), None);
        assert_eq!(next_up(&[0, 0]), Some(0));
        assert_eq!(next_up(&[100, 30, 0]), Some(1));
        assert_eq!(next_up(&[100, 100, 0]), Some(2));
        assert_eq!(next_up(&[100, 100]), None);
        assert_eq!(next_up(&[100, 0, 100]), Some(1));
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

        // a wide picture, dark in its middle column block
        let wide = paint(200, 160, |x, _| (90..110).contains(&x));
        let cut = fit_cover(&wide[4..], 116, 160).unwrap();
        let cut = read_cover(&cut).unwrap();
        assert_eq!((cut.width, cut.height), (116, 160));
        assert_eq!((cut.rows[0], cut.rows[7] != 0), (0, true));
        // Cropped from any width, it is the same picture.
        for from in 100..140 {
            let ink = |x: usize, y: usize| (x * 7 + y * 3) % 5 < 2;
            let (whole, left) = (paint(from, 170, ink), from.saturating_sub(116) / 2);
            assert_eq!(fit_cover(&whole[4..], 116, 160).unwrap(), paint(from.min(116), 160, |x, y| ink(x + left, y + 5)));
        }
        let small = half_cover(&cut);
        let small = read_cover(&small).unwrap();
        assert_eq!((small.width, small.height, small.rows[0]), (58, 80, 0));
        assert!(small.rows[3] != 0);
        let stand_in = paint(106, 160, |_, y| y >= 53);
        assert!(fit_cover(&stand_in[4..], 116, 160).is_none());
        assert!(fit_cover(&wide[4..900], 116, 160).is_none() && fit_cover(b"", 1, 1).is_none());
    }
}
