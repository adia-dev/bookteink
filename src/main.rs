//! Bookteink: the screens. A home with the book being read, tabs and covers, and a
//! list for each series. Reading itself is the firmware's: a book opens in it.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate alloc;

mod stats_screen;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use dessen::app::{Need, has, require};
use dessen::*;
use shelf::epub::{self, Meta, ReadAt};
use shelf::library::{self, Book, Item, Library, Tab};
use shelf::stats::{self, Stats};
use shelf::{Cover, Progress, file_name, is_book, is_manga, parent};

dessen::heap!(1600 * 1024);
dessen::stack!(24 * 1024);
dessen::main!(run);

/// Room for one folder's listing: 284 chapters take about 12 KB.
const LIST_MAX: usize = 256 * 1024;
const GUTTER: i32 = 12;
/// Manga covers are drawn as they are, never scaled: that would break their dots up.
const COVER_W: i32 = 116;
const COVER_H: i32 = 160;
/// Covers kept in memory, about 2.5 KB each.
const COVERS_MAX: usize = 64;

const TABS: [(&str, Tab); 5] =
    [("Home", Tab::Home), ("Recent", Tab::Recent), ("Series", Tab::Series), ("Books", Tab::Books), ("Manga", Tab::Manga)];
const TAB_H: i32 = 44;
const FOOT_H: i32 = 48;

const MENU: [&str; 7] = ["Reading Stats", "Files", "Library", "Plugins", "File Transfer", "Refresh", "Settings"];

struct Shelf {
    w: i32,
    h: i32,
    /// Line heights of the firmware's fonts.
    small: i32,
    body: i32,
    /// A touch board turns pages with its keys; one without moves a selection.
    touch: bool,
    /// The app's own folder.
    home: String,
    /// The folder beside it from when the app was called Manga Shelf. Only ever read.
    old: String,
    buf: Vec<u8>,
    lib: Library,
    progress: Progress,
    recents: Vec<Recent>,
    covers: BTreeMap<String, Vec<u8>>,
    /// Books whose cover CrossPoint has made before, so asking again is quick.
    made: Progress,
    /// What the book being read is about.
    blurb: String,
    stats: Stats,
    /// CrossPoint keeps a log of reading here.
    logged: bool,
    /// Minutes a day; 0 for none.
    goal: u32,
    view: View,
    /// `view.txt` as it is on the card.
    kept_view: String,
    query: String,
}

struct Recent {
    path: String,
    title: String,
    author: String,
    percent: i32,
}

/// What comes back when the app is opened again.
#[derive(Clone, PartialEq)]
struct View {
    tab: Tab,
    page: usize,
    /// Covers over the whole screen, without the panel.
    full: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// What can be tapped, or focused with keys.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Panel,
    Tab(Tab),
    Search,
    Entry(usize),
    Menu,
    Before,
    After,
    Size,
}

type Spots = Vec<(Rect, Act)>;

fn run() -> i32 {
    require(Need::Psram);
    let screen = dsn_screen();
    let mut shelf = Shelf {
        w: (screen >> 16) as i32,
        h: (screen & 0xffff) as i32,
        small: dsn_line_height(DSN_FONT_SMALL),
        body: dsn_line_height(DSN_FONT_BODY),
        touch: has(Need::Touch),
        home: String::new(),
        old: String::new(),
        buf: vec![0; LIST_MAX],
        lib: Library::default(),
        progress: Progress::default(),
        recents: Vec::new(),
        covers: BTreeMap::new(),
        made: Progress::default(),
        blurb: String::new(),
        stats: Stats::default(),
        logged: false,
        goal: 0,
        kept_view: String::new(),
        view: View { tab: Tab::Home, page: 0, full: false },
        query: String::new(),
    };
    shelf.load();
    // Back from a chapter opened here: on to its series, for the next one.
    if let Some(item) = shelf.returning() {
        shelf.series(&item);
    }
    shelf.browse();
    0
}

// ---- drawing ----

fn text(r: Rect, s: &str, font: i32, align: i32, lines: i32, flags: i32) {
    dsn_text_box(r.x, r.y, r.w, r.h, shelf::clip(s).as_bytes(), font, align, lines, flags);
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

fn number(value: usize) -> String {
    let mut out = String::new();
    shelf::push_number(&mut out, value as u32);
    out
}

fn width(s: &str, font: i32) -> i32 {
    (dsn_measure_text(shelf::clip(s).as_bytes(), font, 0) >> 16) as i32
}

fn frame(r: Rect, thick: i32, radius: i32) {
    dsn_stroke(r.x, r.y, r.w, r.h, DSN_BLACK, thick, radius, DSN_CORNERS_ALL);
}

fn blank(r: Rect) {
    dsn_fill(r.x, r.y, r.w, r.h, DSN_WHITE);
}

fn picture(x: i32, y: i32, art: &Cover) {
    blank(rect(x, y, art.width, art.height));
    dsn_bitmap(x, y, art.width, art.height, art.rows, art.width, art.height, DSN_BITMAP_BW, DSN_BITMAP_CENTER, DSN_BLACK, 0);
    frame(rect(x - 1, y - 1, art.width + 2, art.height + 2), 1, 0);
}

/// A rounded bar, filled to `percent`.
fn bar(r: Rect, percent: i32) {
    dsn_fill_round(r.x, r.y, r.w, r.h, DSN_WHITE, r.h / 2, DSN_CORNERS_ALL);
    frame(r, 1, r.h / 2);
    let full = (r.w - 4) * percent.clamp(0, 100) / 100;
    if full > 0 {
        dsn_fill_round(r.x + 2, r.y + 2, full.max(r.h - 4), r.h - 4, DSN_BLACK, (r.h - 4) / 2, DSN_CORNERS_ALL);
    }
}

/// A black ribbon with a tick: read to the end.
fn ribbon(x: i32, y: i32) {
    dsn_fill(x - 1, y - 1, 24, 32, DSN_WHITE);
    dsn_fill(x, y, 22, 30, DSN_BLACK);
    dsn_triangle(x, y + 30, x + 22, y + 30, x + 11, y + 22, DSN_WHITE);
    dsn_line(x + 5, y + 11, x + 9, y + 15, 2, DSN_WHITE);
    dsn_line(x + 9, y + 15, x + 17, y + 6, 2, DSN_WHITE);
}

/// A `<`, or a `>`, in the middle of `r`.
fn chevron(r: Rect, right: bool) {
    let (x, y, d) = (r.x + r.w / 2, r.y + r.h / 2, if right { -5 } else { 5 });
    dsn_line(x + d, y - 10, x - d, y, 3, DSN_BLACK);
    dsn_line(x - d, y, x + d, y + 10, 3, DSN_BLACK);
}

impl Shelf {
    /// One sentence in the middle of an empty screen.
    fn say(&self, message: &str) {
        dsn_clear();
        text(rect(GUTTER, self.h / 2 - 2 * self.body, self.w - 2 * GUTTER, 4 * self.body), message, DSN_FONT_BODY, DSN_ALIGN_CENTER, 4, 0);
        dsn_refresh();
    }

    /// `message 12/80`, four times at most: each one is a flash on the paper.
    fn say_step(&self, message: &str, done: usize, all: usize) {
        if done.is_multiple_of((all / 4).max(25)) && all > 10 {
            self.say(&(String::from(message) + " " + &number(done) + "/" + &number(all)));
        }
    }

    fn cover(&self, key: &str) -> Option<Cover<'_>> {
        shelf::read_cover(self.covers.get(key)?)
    }

    /// The cover for a tile, or its title in a frame.
    fn art(&self, x: i32, y: i32, key: &str, name: &str) -> Rect {
        match self.cover(key) {
            Some(art) => {
                let (cx, cy) = (x + (COVER_W - art.width) / 2, y + (COVER_H - art.height) / 2);
                picture(cx, cy, &art);
                rect(cx, cy, art.width, art.height)
            }
            None => {
                let r = rect(x, y, COVER_W, COVER_H);
                blank(r);
                frame(r, 2, 0);
                let lines = (COVER_H - 16) / self.small;
                text(rect(x + 4, y + 8, COVER_W - 8, COVER_H - 16), name, DSN_FONT_SMALL, DSN_ALIGN_CENTER, lines, DSN_TEXT_BOLD);
                r
            }
        }
    }
}

// ---- files ----

/// A file on the card.
struct OnCard<'a>(&'a str);

impl ReadAt for OnCard<'_> {
    fn read_at(&mut self, offset: u32, buf: &mut [u8]) -> usize {
        usize::try_from(dsn_fs_read_at(self.0.as_bytes(), offset, buf)).unwrap_or(0)
    }
}

impl Shelf {
    fn own(&self, name: &str) -> String {
        shelf::join(&self.home, name)
    }

    fn read(&mut self, path: &str) -> Option<&[u8]> {
        let n = dsn_fs_read(path.as_bytes(), &mut self.buf);
        self.buf.get(..usize::try_from(n).ok()?)
    }

    /// A text file of the app's own.
    fn read_text(&mut self, name: &str) -> Option<String> {
        let data = self.read_all(&self.own(name));
        String::from_utf8(data).ok().filter(|text| !text.is_empty())
    }

    /// The list of books; its blurbs, most of the file, stay where they are.
    fn read_books(&mut self) -> Vec<u8> {
        let path = self.own("books.idx");
        let first = self.buf.len().min(32 * 1024);
        let n = OnCard(&path).read_at(0, &mut self.buf[..first]);
        match library::list_len(&self.buf[..n]) {
            Some(len) if len <= n => self.buf[..len].to_vec(),
            _ => self.read_all(&path),
        }
    }

    /// A file of any length; empty when it is not there.
    fn read_all(&mut self, path: &str) -> Vec<u8> {
        let mut data = Vec::new();
        loop {
            let n = OnCard(path).read_at(data.len() as u32, &mut self.buf);
            data.extend_from_slice(&self.buf[..n]);
            if n < self.buf.len() {
                return data;
            }
        }
    }

    fn list(&mut self, path: &str) -> Option<String> {
        let n = dsn_fs_list(path.as_bytes(), &mut self.buf);
        let bytes = self.buf.get(..usize::try_from(n).ok()?)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    /// The first start under the new name: copies what Manga Shelf remembered, as far
    /// as it is whole. Progress goes last: once it is here, this is never done again.
    fn inherit(&mut self) {
        let whole: [(&str, fn(&[u8]) -> bool); 5] = [
            ("shelf.idx", |d| shelf::read_index(d).is_some()),
            ("books.idx", |d| library::read_books_1(d).is_some()),
            ("order.txt", |d| d.starts_with(b"/") && d.ends_with(b"\n") && core::str::from_utf8(d).is_ok()),
            ("view.txt", |d| core::str::from_utf8(d).is_ok_and(|t| read_view(t).is_some())),
            ("progress.bin", |d| Progress::from_bytes(d, true).is_some()),
        ];
        for (name, whole) in whole {
            let data = self.read_all(&shelf::join(&self.old, name));
            if whole(&data) && self.read_all(&self.own(name)).is_empty() {
                self.write(name, &data);
            }
        }
    }

    fn load(&mut self) {
        let mut dir = [0; 256];
        let n = dsn_fs_app_dir(&mut dir);
        self.home = usize::try_from(n).ok().and_then(|n| dir.get(..n)).map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
        self.old = shelf::old_home(&self.home).unwrap_or_default();
        let mut progress = self.read_all(&self.own("progress.bin"));
        if progress.is_empty() && !self.old.is_empty() {
            self.inherit();
            progress = self.read_all(&self.own("progress.bin"));
        }

        self.lib.order = self.read_text("order.txt").map(|t| t.lines().map(String::from).collect()).unwrap_or_default();
        self.kept_view = self.read_text("view.txt").unwrap_or_default();
        if let Some((view, goal)) = read_view(&self.kept_view) {
            (self.view, self.goal) = (view, goal);
        }
        let covers = self.read_all(&self.own("covers.bin"));
        self.made = Progress::from_bytes(&covers, false).unwrap_or_default();
        self.stats = Stats::from_bytes(&self.read_all(&self.own("stats.bin"))).unwrap_or_default();

        let manga = shelf::read_index(&self.read_all(&self.own("shelf.idx")));
        let data = self.read_books();
        let mut books = library::read_books(&data);
        let before_0_3 = books.is_none();
        if let Some(old) = library::read_books_1(&data) {
            for (book, _) in old.iter().filter(|(_, covered)| *covered) {
                self.made.set(&book.path, 1);
            }
            self.write("covers.bin", &self.made.to_bytes());
            books = Some(old.into_iter().map(|(book, _)| book).collect());
        }
        let progress = Progress::from_bytes(&progress, before_0_3);
        let (first_time, uncounted, whole) = (progress.is_none(), manga.is_none(), manga.is_some() && books.is_some());
        self.progress = progress.unwrap_or_default();
        self.lib.manga = manga.unwrap_or_default();
        self.lib.books = books.unwrap_or_default();

        let lately = self.history();
        if !whole {
            self.rescan();
        } else if before_0_3 {
            self.lib.sort();
            self.save_books();
            self.save();
        }
        if first_time || uncounted {
            self.check_all(&lately);
        } else {
            self.look_up(&lately);
        }
        self.lib.arrange();
        self.catch_up();
    }

    /// Reads what CrossPoint has logged since last time. Returns the files read then.
    fn history(&mut self) -> Vec<String> {
        let mut seen = BTreeMap::new();
        let mut changed = false;
        loop {
            // From a little before, to see that it is still the same log.
            let lead = stats::MARK.min(self.stats.read_to as usize);
            let n = OnCard(stats::LOG).read_at(self.stats.read_to - lead as u32, &mut self.buf);
            // Nothing there: the log is gone, and what is known stays, or it is a shorter one.
            self.logged = n > 0 || (lead > 0 && OnCard(stats::LOG).read_at(0, &mut self.buf[..1]) > 0);
            if !self.logged {
                break;
            }
            if !self.buf.get(..lead).is_some_and(|before| n >= lead && self.stats.continues(before)) {
                self.stats = Stats::default();
                continue;
            }
            if n == self.buf.len() && !changed {
                self.say("Reading your history…");
            }
            let used = self.stats.take(&self.buf[lead..n], |path| _ = seen.insert(String::from(path), ()));
            if used == 0 {
                break;
            }
            self.stats.set_mark(&self.buf[(lead + used).saturating_sub(stats::MARK)..lead + used]);
            changed = true;
            if n < self.buf.len() {
                break;
            }
        }
        if changed {
            self.write("stats.bin", &self.stats.to_bytes());
        }
        seen.into_keys().collect()
    }

    /// Asks how far these files were read. The recent books come with that already, but
    /// they are only ten: a long evening of chapters is more.
    fn look_up(&mut self, files: &[String]) {
        let recent = self.recent_list();
        let known = shelf::read_recents(&recent);
        let mut changed = false;
        for path in files.iter().filter(|p| !known.iter().any(|r| r.path == p.as_str())) {
            changed |= self.note(path, dsn_book_progress(path.as_bytes()));
        }
        if changed {
            self.save();
        }
    }

    /// Kept for speed only, so a card that cannot be written to is no error.
    fn save(&self) {
        self.write("shelf.idx", shelf::write_index(&self.lib.manga).as_bytes());
        self.write("progress.bin", &self.progress.to_bytes());
    }

    fn save_books(&mut self) {
        let data = library::write_books(&mut self.lib.books);
        self.write("books.idx", data.as_bytes());
    }

    fn write(&self, name: &str, data: &[u8]) {
        dsn_fs_write(self.own(name).as_bytes(), data);
    }

    /// When the app is left, or a setting changes; and only if it is not the same.
    fn save_view(&mut self) {
        let tab = TABS.iter().position(|(_, tab)| *tab == self.view.tab).unwrap_or(0);
        let full = if self.view.full { " 1 " } else { " 0 " };
        let line = number(tab) + " " + &number(self.view.page) + full + &number(self.goal as usize);
        if line != self.kept_view {
            self.write("view.txt", line.as_bytes());
            self.kept_view = line;
        }
    }

    /// Looks through the whole card, but reads only books that are new or changed.
    fn rescan(&mut self) {
        self.say("Looking for books and manga on the card…");
        let old = core::mem::take(&mut self.lib.manga);
        let (mut manga, paths) = shelf::scan(|path| if path == self.home { None } else { self.list(path) });
        for s in &mut manga {
            if let Some(o) = old.iter().find(|o| o.path == s.path) {
                s.read = o.read.min(s.files);
                // Asked again when it opens: CrossPoint logs nothing while its clock is not set.
            }
        }
        self.lib.manga = manga;

        let mut old = core::mem::take(&mut self.lib.books);
        let sizes: BTreeMap<&str, u32> = shelf::map_of(old.iter().map(|b| (b.path.as_str(), b.size)));
        let fresh = paths.iter().filter(|p| !sizes.contains_key(p.as_str())).count();
        let mut changed: Vec<Book> = Vec::new();
        for path in &paths {
            let same = sizes.get(path.as_str()).is_some_and(|&size| epub::same_size(&mut OnCard(path), size));
            if !same || !self.logged {
                self.progress.set(path, dsn_book_progress(path.as_bytes()));
            }
            if !same {
                self.say_step("Reading your books…", changed.len() + 1, fresh);
                changed.push(read_book(path));
            }
        }
        self.covers.clear();
        if changed.is_empty() && old.len() == paths.len() && !old.is_empty() {
            self.lib.books = old; // as it was, blurbs and order too
        } else {
            let data = self.read_all(&self.own("books.idx"));
            let mut keep: BTreeMap<&str, ()> = shelf::map_of(paths.iter().map(|p| (p.as_str(), ())));
            for book in &changed {
                keep.remove(book.path.as_str());
            }
            old.retain(|b| keep.contains_key(b.path.as_str()));
            for b in old.iter_mut().filter(|b| !b.blurb.is_empty()) {
                let text = data.get(b.blurb.start as usize..b.blurb.end as usize).unwrap_or_default();
                b.meta.about = String::from_utf8_lossy(text).into_owned();
            }
            old.append(&mut changed);
            self.lib.books = old;
            self.lib.sort();
            self.save_books();
        }
        library::by_name(&mut self.lib.manga, |s| (s.name(), &s.path));
        self.lib.arrange();
        self.save();
    }

    /// What was read before the app came, or before its list of series was lost. `lately`
    /// is what the log says was read.
    fn check_all(&mut self, lately: &[String]) {
        // CrossPoint makes a folder for each manga file it opens. Once as many files have
        // progress, no other can have any: on most cards that saves asking for thousands.
        let caches = self.list("/.crosspoint").map(|l| l.lines().filter(|n| n.starts_with("xtc_")).count());
        let limit = caches.filter(|&n| n > 0).unwrap_or(usize::MAX);
        let recent = self.recent_list();
        let first = shelf::read_recents(&recent).iter().map(|r| String::from(r.path)).collect::<Vec<_>>();
        let mut asked = BTreeMap::new();
        let mut opened = 0;
        for path in first.iter().chain(lately) {
            if asked.insert(path.as_str(), ()).is_none() {
                let percent = dsn_book_progress(path.as_bytes());
                self.progress.set(path, percent);
                opened += (percent >= 0 && is_manga(file_name(path))) as usize;
            }
        }
        let mut done = 0;
        let all: usize = self.lib.manga.iter().map(|s| s.files as usize).sum();
        for at in 0..self.lib.manga.len() {
            let path = self.lib.manga[at].path.clone();
            let listing = self.list(&path).unwrap_or_default();
            let files: Vec<String> = shelf::read_listing(&listing).manga.iter().map(|f| shelf::join(&path, f)).collect();
            if opened < limit && (done == 0 || done / 1000 != (done + files.len()) / 1000) {
                self.say(&(String::from("Checking what you have read… ") + &number(done) + "/" + &number(all)));
            }
            done += files.len();
            for file in files.iter().filter(|f| !asked.contains_key(f.as_str())) {
                if opened >= limit {
                    break;
                }
                let percent = dsn_book_progress(file.as_bytes());
                self.progress.set(file, percent);
                opened += (percent >= 0) as usize;
            }
            self.count(at, &files);
        }
        self.save();
    }

    fn recent_list(&mut self) -> String {
        let n = dsn_recents(&mut self.buf);
        let bytes = usize::try_from(n).ok().and_then(|n| self.buf.get(..n)).unwrap_or_default();
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// Takes in what was read since last time: the firmware's recent books come
    /// with their progress.
    fn catch_up(&mut self) {
        let list = self.recent_list();
        self.recents = shelf::read_recents(&list)
            .iter()
            .map(|b| Recent { path: b.path.into(), title: b.title.into(), author: b.author.into(), percent: b.percent })
            .collect();
        let mut changed = false;
        for at in 0..self.recents.len() {
            let (path, percent) = (self.recents[at].path.clone(), self.recents[at].percent);
            changed |= self.note(&path, percent);
        }
        if changed {
            self.save();
        }
        if self.lib.read_lately(self.recents.iter().map(|b| b.path.as_str())) {
            self.write("order.txt", (self.lib.order.join("\n") + "\n").as_bytes());
            if matches!(self.view.tab, Tab::Home | Tab::Recent) {
                self.view.page = 0; // what was just read is there now
            }
        }
        self.blurb.clear();
        if let Some(book) = self.recents.first().and_then(|r| self.lib.book(&r.path)) {
            let mut text = vec![0; book.blurb.len().min(shelf::TEXT_MAX)];
            if !text.is_empty() {
                let n = OnCard(&self.own("books.idx")).read_at(book.blurb.start, &mut text);
                self.blurb = String::from_utf8_lossy(&text[..n]).into_owned();
                if n < text.len() {
                    self.write("books.idx", b""); // cut off: made again at the next start
                }
            }
        }
    }

    /// Records one file's progress and keeps its series' count right.
    fn note(&mut self, path: &str, percent: i32) -> bool {
        let was = self.progress.set(path, percent);
        let now = self.progress.get(path);
        if (was == 100) != (now == 100)
            && is_manga(file_name(path))
            && let Some(s) = self.lib.manga.iter_mut().find(|s| s.path == parent(path))
        {
            s.read = if now == 100 { (s.read + 1).min(s.files) } else { s.read.saturating_sub(1) };
        }
        was != now
    }

    /// Opens a book. `inside`: from its series, to come back to.
    fn open(&mut self, path: &str, inside: bool) {
        self.save_view();
        if inside || is_manga(file_name(path)) {
            self.write("opened", path.as_bytes());
        }
        dsn_open_book(path.as_bytes()); // ends the app, unless it is refused
        self.say("This could not be opened. Is it still on the card? Refresh, in the menu, looks again.");
        dsn_wait_event();
    }

    /// The series of the chapter or volume this app opened last, once, and only if
    /// nothing outside it was opened since.
    fn returning(&mut self) -> Option<Item> {
        let path = self.own("opened");
        let opened = String::from_utf8_lossy(self.read(&path)?).into_owned();
        dsn_fs_delete(path.as_bytes());
        // Or a later chapter: the reader offers the next one at the end of each.
        let last = &self.recents.first()?.path;
        let of = |path: &str| match is_manga(file_name(path)) {
            true => self.lib.manga.iter().position(|s| s.path == parent(path)).map(Item::Manga),
            false => self.lib.set_of(path),
        };
        of(&opened).filter(|item| of(last).as_ref() == Some(item))
    }

    /// The file whose cover stands for a tile: a manga folder, or a book.
    fn face(&self, item: &Item) -> String {
        match item {
            Item::Manga(at) => self.lib.manga[*at].path.clone(),
            Item::Book(at) => self.lib.books[*at].path.clone(),
            Item::Set(books) => self.lib.books[books[0]].path.clone(),
        }
    }

    fn face_of_file(path: &str) -> String {
        String::from(if is_manga(file_name(path)) { parent(path) } else { path })
    }

    /// Gets the covers of a page. Without `slow`, leaves out those CrossPoint would
    /// have to make first, and says whether there are any.
    fn fetch(&mut self, keys: &[String], slow: bool) -> bool {
        if self.covers.len() > COVERS_MAX {
            self.covers.retain(|key, _| keys.contains(key));
        }
        let (mut waiting, mut made) = (false, false);
        for key in keys {
            if self.covers.contains_key(key) {
                continue;
            }
            let data = if !is_book(file_name(key)) || self.lib.manga.iter().any(|s| s.path == *key) {
                self.manga_cover(key)
            } else {
                let book = self.lib.books.iter().position(|b| b.path == *key);
                let quick = book.is_none() || self.made.get(key) > 0;
                if !quick && !slow {
                    waiting = true;
                    continue;
                }
                if !quick {
                    self.made.set(key, 1);
                    made = true;
                }
                self.book_cover(key)
            };
            self.covers.insert(key.clone(), data);
        }
        if made {
            self.write("covers.bin", &self.made.to_bytes());
        }
        waiting
    }

    /// `.cover.x4` in the series folder, or the copy that came with the app, now or
    /// under its old name.
    fn manga_cover(&mut self, folder: &str) -> Vec<u8> {
        let name = String::from("covers/") + file_name(folder) + ".x4";
        let mut paths = vec![shelf::join(folder, ".cover.x4"), self.own(&name)];
        if !self.old.is_empty() {
            paths.push(shelf::join(&self.old, &name));
        }
        for path in paths {
            if let Some(data) = self.read(&path)
                && shelf::read_cover(data).is_some()
            {
                return data.to_vec();
            }
        }
        Vec::new()
    }

    fn book_cover(&mut self, path: &str) -> Vec<u8> {
        if !file_name(path).to_ascii_lowercase().ends_with(".epub") {
            return Vec::new();
        }
        let n = dsn_book_cover(path.as_bytes(), COVER_H, &mut self.buf);
        let data = usize::try_from(n).ok().and_then(|n| self.buf.get(..n));
        data.and_then(|d| shelf::fit_cover(d, COVER_W as usize, COVER_H as usize)).unwrap_or_default()
    }
}

fn read_book(path: &str) -> Book {
    let mut file = OnCard(path);
    let end = epub::end(&mut file);
    let known = file_name(path).to_ascii_lowercase().ends_with(".epub").then(|| epub::read(&mut file, &end)).flatten();
    let mut meta: Meta = known.unwrap_or_default();
    if meta.title.is_empty() {
        meta.title = library::title_from(path).into();
    }
    Book { path: path.into(), size: end.size, meta, blurb: 0..0 }
}

/// Tab, page, covers over the full screen, and since 0.3 the daily goal.
fn read_view(line: &str) -> Option<(View, u32)> {
    let mut fields = line.trim().split(' ').map(|f| f.parse::<usize>().ok());
    let tab = TABS.get(fields.next()??)?.1;
    let view = View { tab, page: fields.next()??, full: fields.next()?? == 1 };
    Some((view, fields.next().flatten().unwrap_or(0).min(24 * 60) as u32))
}

// ---- the home screen ----

/// Where the tiles or rows go.
struct Grid {
    area: Rect,
    cols: i32,
    rows: i32,
}

impl Grid {
    fn per_page(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    fn cell(&self, slot: usize) -> Rect {
        let (w, h) = (self.area.w / self.cols, self.area.h / self.rows);
        rect(self.area.x + slot as i32 % self.cols * w, self.area.y + slot as i32 / self.cols * h, w, h)
    }
}

/// The tiles of a tab, or the rows of the recent list.
enum Entries {
    Items(Vec<Item>),
    Files,
}

impl Shelf {
    fn panel_h(&self) -> i32 {
        COVER_H + 24
    }

    fn tabs_y(&self) -> i32 {
        if self.view.full { 6 } else { self.panel_h() }
    }

    fn grid(&self) -> Grid {
        let top = self.tabs_y() + TAB_H + 12;
        let area = rect(GUTTER / 2, top, self.w - GUTTER, self.h - FOOT_H - top);
        if self.view.tab == Tab::Recent {
            return Grid { area, cols: 1, rows: (area.h / (COVER_H / 2 + 14)).max(1) };
        }
        let cols = (area.w / (COVER_W + 20)).max(1);
        Grid { area, cols, rows: (area.h / (COVER_H + 2 * self.small + 10)).max(1) }
    }

    fn entries(&self) -> Entries {
        match self.view.tab {
            Tab::Recent => Entries::Files,
            tab => Entries::Items(self.lib.items(tab, &self.query)),
        }
    }

    /// The files whose covers these entries show.
    fn faces(&self, entries: &Entries, which: core::ops::Range<usize>) -> Vec<String> {
        match entries {
            Entries::Items(items) => items[which].iter().map(|item| self.face(item)).collect(),
            Entries::Files => self.recents[which].iter().map(|r| Self::face_of_file(&r.path)).collect(),
        }
    }

    /// The home screen. Returns when the reader leaves the app.
    fn browse(&mut self) {
        let mut entries = self.entries();
        let mut focus = Act::Entry(self.view.page * self.grid().per_page());
        let mut drawn: Option<(View, Act)> = None;
        let mut spots = Spots::new();
        let mut keep_view = false;
        loop {
            let grid = self.grid();
            let count = match &entries {
                Entries::Items(items) => items.len(),
                Entries::Files => self.recents.len(),
            };
            let per = grid.per_page();
            let pages = count.div_ceil(per).max(1);
            self.view.page = self.view.page.min(pages - 1);
            // Only when something changed: each refresh is a flash on the paper.
            if drawn.as_ref() != Some(&(self.view.clone(), focus)) {
                let shown = self.view.page * per..count.min((self.view.page + 1) * per);
                let mut keys = self.faces(&entries, shown.clone());
                if !self.view.full {
                    keys.extend(self.recents.first().map(|r| Self::face_of_file(&r.path)));
                }
                // A new book's cover takes a moment: show the page before making them.
                if self.fetch(&keys, false) {
                    self.draw(&grid, &entries, shown.clone(), pages, focus);
                    self.fetch(&keys, true);
                }
                spots = self.draw(&grid, &entries, shown.clone(), pages, focus);
                drawn = Some((self.view.clone(), focus));
                if keep_view {
                    self.save_view(); // the reader may be switched off from here
                    keep_view = false;
                }
                // While this page is being looked at: the covers of the next one.
                keys.extend(self.faces(&entries, shown.end..count.min(shown.end + per)));
                self.fetch(&keys, false);
            }

            let event = dsn_wait_event();
            let mut act = None;
            let mut turn = 0;
            match ev_type(event) {
                // CrossPoint reads a right swipe from the left edge as Back, so
                // one meant to turn a page back must not leave the app.
                DSN_EV_BACK if self.touch && self.view.page > 0 => turn = -1,
                DSN_EV_BACK if self.view.tab == Tab::Search => act = Some(Act::Tab(Tab::Home)),
                DSN_EV_BACK => {
                    self.save_view();
                    return;
                }
                DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT => turn = 1,
                DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT => turn = -1,
                DSN_EV_NEXT if self.touch => turn = 1,
                DSN_EV_PREV if self.touch => turn = -1,
                DSN_EV_NEXT | DSN_EV_PREV => {
                    let at = spots.iter().position(|(_, a)| *a == focus).unwrap_or(0);
                    let step = if ev_type(event) == DSN_EV_NEXT { 1 } else { spots.len() - 1 };
                    focus = spots[(at + step) % spots.len()].1;
                }
                DSN_EV_CONFIRM => act = Some(if self.touch { Act::Panel } else { focus }),
                DSN_EV_TAP => {
                    let (x, y) = (ev_x(event), ev_y(event));
                    let hit = |r: &Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
                    act = spots.iter().find(|(r, _)| hit(r)).map(|(_, a)| *a);
                }
                _ => {}
            }
            match act {
                Some(Act::Before) => turn = -1,
                Some(Act::After) => turn = 1,
                _ => {}
            }
            if turn != 0 && pages > 1 {
                self.view.page = (self.view.page + pages).wrapping_add_signed(turn) % pages;
                if matches!(focus, Act::Entry(_)) {
                    focus = Act::Entry(self.view.page * per);
                }
            }
            match act {
                Some(Act::Panel) => {
                    if let Some(book) = self.recents.first() {
                        let path = book.path.clone();
                        self.open(&path, false);
                        drawn = None;
                    }
                }
                Some(Act::Tab(tab)) if tab != self.view.tab => {
                    (self.view.tab, self.view.page) = (tab, 0);
                    entries = self.entries();
                    keep_view = true;
                }
                Some(Act::Search) => {
                    let mut typed = [0; 100];
                    let n = dsn_text_input("Title, author or series".as_bytes(), &mut typed);
                    let typed = usize::try_from(n).ok().and_then(|n| typed.get(..n)).map(String::from_utf8_lossy).unwrap_or_default();
                    if !typed.trim().is_empty() {
                        self.query = typed.trim().into();
                        (self.view.tab, self.view.page) = (Tab::Search, 0);
                        entries = self.entries();
                        focus = Act::Entry(0);
                    }
                    drawn = None; // the keyboard was over it
                }
                Some(Act::Entry(at)) => {
                    match &entries {
                        Entries::Files => {
                            if let Some(path) = self.recents.get(at).map(|r| r.path.clone()) {
                                self.open(&path, false);
                            }
                        }
                        Entries::Items(items) => match items.get(at).cloned() {
                            Some(Item::Book(book)) => {
                                let path = self.lib.books[book].path.clone();
                                self.open(&path, false);
                            }
                            Some(item) => {
                                self.series(&item);
                                entries = self.entries(); // the series may be gone
                            }
                            None => {}
                        },
                    }
                    drawn = None;
                }
                Some(Act::Menu) => {
                    self.menu();
                    entries = self.entries();
                    drawn = None;
                }
                Some(Act::Size) => {
                    // Stay at the first tile shown.
                    let first = self.view.page * per;
                    self.view.full = !self.view.full;
                    self.view.page = first / self.grid().per_page();
                    keep_view = true;
                }
                _ => {}
            }
        }
    }

    fn draw(&self, grid: &Grid, entries: &Entries, shown: core::ops::Range<usize>, pages: usize, focus: Act) -> Spots {
        let mut spots = Spots::new();
        dsn_clear();
        if !self.view.full {
            let r = rect(0, 0, self.w, self.panel_h() - 4);
            self.draw_panel();
            spots.push((r, Act::Panel));
        }
        self.draw_tabs(&mut spots);
        if shown.is_empty() {
            let message = match self.view.tab {
                Tab::Search => "Nothing found.",
                Tab::Recent => "Nothing opened yet.",
                Tab::Series => "No series yet: a folder of manga, or two books of one series.",
                Tab::Books if !self.lib.manga.is_empty() => "No books on this card.",
                Tab::Manga if !self.lib.books.is_empty() => "No manga on this card.",
                _ => "Nothing to read yet. Copy books or manga folders to the card, then choose Refresh in the menu.",
            };
            let r = grid.area;
            text(rect(r.x + GUTTER, r.y + r.h / 2 - 2 * self.body, r.w - 2 * GUTTER, 4 * self.body), message, DSN_FONT_BODY, DSN_ALIGN_CENTER, 4, 0);
        }
        for (slot, at) in shown.enumerate() {
            let cell = grid.cell(slot);
            match entries {
                Entries::Items(items) => self.draw_tile(cell, &items[at]),
                Entries::Files => self.draw_row(cell, &self.recents[at]),
            }
            spots.push((cell, Act::Entry(at)));
        }
        self.draw_foot(pages, &mut spots);
        if !self.touch
            && let Some((r, _)) = spots.iter().find(|(_, a)| *a == focus)
        {
            frame(rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2), 3, 8);
        }
        dsn_refresh();
        spots
    }

    /// The book being read: cover, title, what it is about, how far.
    fn draw_panel(&self) {
        let (x, right) = (GUTTER + COVER_W + 16, self.w - GUTTER);
        let w = right - x;
        let battery = dsn_battery();
        if battery >= 0 {
            let (left, full) = (number(battery.min(100) as usize) + "%", battery.min(100));
            text(rect(right - 80, 8, 80, self.small), &left, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
            // A battery beside it, or the number reads like the book's own.
            let (bx, by) = (right - width(&left, DSN_FONT_SMALL) - 36, 8 + self.small / 2 - 6);
            frame(rect(bx, by, 24, 12), 1, 2);
            dsn_fill(bx + 24, by + 4, 3, 4, DSN_BLACK);
            dsn_fill(bx + 3, by + 3, 18 * full / 100, 6, DSN_BLACK);
        }
        let status = |s: &str| {
            text(rect(x, 8, w - 100, self.small), s, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
            dsn_line(x, 10 + self.small, right, 10 + self.small, 1, DSN_BLACK);
        };
        let top = 14 + self.small;
        let Some(book) = self.recents.first() else {
            let (books, manga) = (self.lib.books.len(), self.lib.manga.len());
            status("Nothing opened yet");
            let r = rect(GUTTER, 10, COVER_W, COVER_H);
            frame(r, 2, 0);
            text(rect(x, top, w, self.body), "Bookteink", DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
            let count = number(books) + if books == 1 { " book, " } else { " books, " } + &number(manga) + " manga series";
            text(rect(x, top + self.body, w, 2 * self.small), &count, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 2, 0);
            return;
        };
        match self.stats_line(w - 100) {
            Some(line) => status(&line),
            None => status(if book.percent >= 100 { "Finished" } else { "Reading" }),
        }
        let (title, by, about) = self.about(book);
        self.art(GUTTER, 10, &Self::face_of_file(&book.path), &title);

        let lines = if width(&title, DSN_FONT_BODY) <= w - 4 { 1 } else { 2 };
        text(rect(x, top, w, lines * self.body), &title, DSN_FONT_BODY, DSN_ALIGN_LEFT, lines, DSN_TEXT_BOLD);
        let mut y = top + lines * self.body;
        if !by.is_empty() {
            text(rect(x, y, w, self.small), &by, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
            y += self.small + 2;
        }
        let foot = 10 + COVER_H - 16;
        // As many lines as fit and as it needs: a box centres what is shorter.
        let lines = ((foot - 4 - y) / self.small).min(width(&about, DSN_FONT_SMALL) * 21 / 20 / w + 1);
        if lines > 0 && !about.is_empty() {
            text(rect(x, y, w, lines * self.small), &about, DSN_FONT_SMALL, DSN_ALIGN_LEFT, lines, 0);
        }
        let percent = number(book.percent.clamp(0, 100) as usize) + "%";
        let side = width("100%", DSN_FONT_SMALL) + 10;
        text(rect(x, foot + 8 - self.small / 2, side, self.small), &percent, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        bar(rect(x + side, foot + 1, w - side, 14), book.percent);
    }

    /// Title, author or chapter, and blurb of a recent file.
    fn about(&self, book: &Recent) -> (String, String, String) {
        let name = file_name(&book.path);
        if is_manga(name)
            && let Some(at) = self.lib.manga.iter().position(|s| s.path == parent(&book.path))
        {
            let s = &self.lib.manga[at];
            let about = number(s.read as usize) + " of " + &number(s.files as usize) + if s.grouped { " files read" } else { " chapters read" };
            return (s.name().into(), shelf::chapter_label(s.name(), name), about);
        }
        match self.lib.book(&book.path) {
            Some(known) => {
                let meta = &known.meta;
                let mut by = meta.author.clone();
                if !meta.series.is_empty() {
                    let gap = if by.is_empty() { "" } else { ", " };
                    by = by + gap + &meta.series + if meta.index.is_empty() { "" } else { " " } + &meta.index;
                }
                (meta.title.clone(), by, self.blurb.clone())
            }
            None => (book.title.clone(), book.author.clone(), String::new()),
        }
    }

    fn draw_tabs(&self, spots: &mut Spots) {
        let (y, left, find) = (self.tabs_y(), GUTTER, 48);
        let all = self.w - 2 * GUTTER;
        frame(rect(left, y, all, TAB_H), 1, 0);
        let n = TABS.len() as i32;
        for (i, (label, tab)) in TABS.iter().enumerate() {
            let i = i as i32;
            let from = left + i * (all - find) / n;
            let r = rect(from, y, left + (i + 1) * (all - find) / n - from, TAB_H);
            let here = self.view.tab == *tab;
            if here {
                dsn_fill(r.x, r.y, r.w, r.h, DSN_BLACK);
            } else {
                dsn_line(r.x + r.w, y, r.x + r.w, y + TAB_H - 1, 1, DSN_BLACK);
            }
            text(r, label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD | if here { DSN_TEXT_INVERTED } else { 0 });
            spots.push((r, Act::Tab(*tab)));
        }
        let r = rect(left + all - find, y, find, TAB_H);
        let here = self.view.tab == Tab::Search;
        if here {
            dsn_fill(r.x, r.y, r.w, r.h, DSN_BLACK);
        }
        let ink = if here { DSN_WHITE } else { DSN_BLACK };
        dsn_stroke(r.x + 14, r.y + 11, 16, 16, ink, 2, 8, DSN_CORNERS_ALL);
        dsn_line(r.x + 28, r.y + 25, r.x + 35, r.y + 32, 3, ink);
        spots.push((r, Act::Search));
    }

    fn draw_tile(&self, cell: Rect, item: &Item) {
        let (x, y) = (cell.x + (cell.w - COVER_W) / 2, cell.y + 6);
        let name = self.lib.name(item);
        let stack = !matches!(item, Item::Book(_));
        if stack {
            // The edges of the volumes below.
            for off in [8, 4] {
                let r = rect(x + off, y + off, COVER_W, COVER_H);
                blank(r);
                frame(r, 1, 0);
            }
        }
        let art = self.art(x, y, &self.face(item), name);
        let (files, read) = self.lib.count(item, &self.progress);
        if stack {
            let count = if read == 0 || read == files { number(files) } else { number(read) + "/" + &number(files) };
            let (w, h) = (width(&count, DSN_FONT_SMALL) + 12, self.small + 2);
            let r = rect(x + COVER_W - w + 6, y - 4, w, h);
            blank(r);
            frame(r, 2, 4);
            text(r, &count, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        }
        if files > 0 && read == files {
            ribbon(art.x + 8, art.y + art.h - 26);
        } else if let Item::Book(at) = item {
            let percent = self.progress.get(&self.lib.books[*at].path) as i32;
            if percent > 0 {
                bar(rect(art.x + 6, art.y + art.h - 16, art.w - 12, 10), percent);
            }
        }
        // A short title stays right under its cover instead of centred in two lines.
        let lines = if width(name, DSN_FONT_SMALL) <= cell.w - 6 { 1 } else { 2 };
        let under = rect(cell.x + 3, y + COVER_H + 10, cell.w - 6, lines * self.small);
        text(under, name, DSN_FONT_SMALL, DSN_ALIGN_CENTER, lines, 0);
    }

    /// One line of the recent list: small cover, title, author, progress.
    fn draw_row(&self, cell: Rect, book: &Recent) {
        let (w, h) = (COVER_W / 2, COVER_H / 2);
        let (x, y) = (cell.x + GUTTER / 2, cell.y + (cell.h - h) / 2);
        match self.cover(&Self::face_of_file(&book.path)).map(|art| shelf::half_cover(&art)) {
            Some(small) => {
                if let Some(art) = shelf::read_cover(&small) {
                    picture(x + (w - art.width) / 2, y, &art);
                }
            }
            None => frame(rect(x, y, w, h), 1, 0),
        }
        let (title, by, _) = self.about(book);
        let left = x + w + 14;
        let right = cell.x + cell.w - GUTTER / 2;
        text(rect(left, y - 4, right - left, self.body), &title, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        text(rect(left, y - 4 + self.body, right - left, self.small), &by, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
        let percent = number(book.percent.clamp(0, 100) as usize) + "%";
        let side = width("100%", DSN_FONT_SMALL) + 10;
        let low = y + h - 6;
        text(rect(right - side, low - self.small / 2, side, self.small), &percent, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
        bar(rect(left, low - 5, right - left - side, 10), book.percent);
        dsn_line(cell.x + GUTTER / 2, cell.y + cell.h - 1, right, cell.y + cell.h - 1, 1, DSN_LIGHT_GRAY);
    }

    fn draw_foot(&self, pages: usize, spots: &mut Spots) {
        let (y, side) = (self.h - FOOT_H, 76);
        let menu = rect(0, y, side, FOOT_H);
        for line in [-8, 0, 8] {
            dsn_line(GUTTER + 4, y + FOOT_H / 2 + line, GUTTER + 32, y + FOOT_H / 2 + line, 2, DSN_BLACK);
        }
        spots.push((menu, Act::Menu));
        if pages > 1 {
            let (before, after) = (rect(side, y, side, FOOT_H), rect(self.w - 2 * side, y, side, FOOT_H));
            chevron(before, false);
            chevron(after, true);
            spots.push((before, Act::Before));
            spots.push((after, Act::After));
        }
        let page = String::from("Page ") + &number(self.view.page + 1) + " of " + &number(pages);
        text(rect(2 * side, y, self.w - 4 * side, FOOT_H), &page, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
        let size = rect(self.w - side, y, side, FOOT_H);
        for (dx, dy) in [(0, 0), (15, 0), (0, 13), (15, 13)] {
            frame(rect(self.w - GUTTER - 31 + dx, y + 12 + dy, 12, 10), 2, 0);
        }
        spots.push((size, Act::Size));
    }

    /// Lets one of these lines be chosen, over what is on the screen.
    fn pick(&self, all: Rect, labels: &[&str]) -> Option<usize> {
        let row = all.h / labels.len() as i32;
        let mut focus = 0;
        loop {
            blank(all);
            frame(all, 2, 8);
            for (i, label) in labels.iter().enumerate() {
                let r = rect(all.x, all.y + i as i32 * row, all.w, row);
                if i > 0 {
                    dsn_line(r.x + 12, r.y, r.x + r.w - 12, r.y, 1, DSN_LIGHT_GRAY);
                }
                text(rect(r.x + 18, r.y, r.w - 30, r.h), label, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                if !self.touch && i == focus {
                    frame(rect(r.x + 4, r.y + 4, r.w - 8, r.h - 8), 2, 8);
                }
            }
            dsn_refresh();
            let event = dsn_wait_event();
            match ev_type(event) {
                DSN_EV_NEXT if !self.touch => focus = (focus + 1) % labels.len(),
                DSN_EV_PREV if !self.touch => focus = (focus + labels.len() - 1) % labels.len(),
                DSN_EV_CONFIRM if !self.touch => return Some(focus),
                DSN_EV_TAP => {
                    let (x, y) = (ev_x(event) - all.x, ev_y(event) - all.y);
                    return (x >= 0 && x < all.w && y >= 0 && y < row * labels.len() as i32).then_some((y / row) as usize);
                }
                _ => return None,
            }
        }
    }

    /// The menu over the bottom left corner.
    fn menu(&mut self) {
        let h = (self.small + 24) * MENU.len() as i32;
        let place = match self.pick(rect(GUTTER, self.h - FOOT_H - h - 4, 220, h), &MENU) {
            Some(0) => return self.stats_screen(),
            Some(1) => DSN_HOME_FILES,
            Some(2) => DSN_HOME_LIBRARY,
            Some(3) => DSN_HOME_PLUGINS,
            Some(4) => DSN_HOME_TRANSFER,
            Some(5) => {
                self.rescan();
                self.catch_up();
                self.view.page = 0;
                return;
            }
            Some(_) => DSN_HOME_SETTINGS,
            None => return,
        };
        self.save_view();
        dsn_open_home(place);
    }
}

// ---- one series ----

impl Shelf {
    /// The chapters or volumes of a series, from where the reader left off, until Back.
    fn series(&mut self, item: &Item) {
        let name = String::from(self.lib.name(item));
        let (labels, full) = match item {
            Item::Manga(at) => {
                let path = self.lib.manga[*at].path.clone();
                let listing = self.list(&path).unwrap_or_default();
                let mut files = shelf::read_listing(&listing).manga;
                shelf::sort_by(&mut files, |a, b| shelf::file_cmp(a, b));
                if files.is_empty() {
                    self.say("These chapters are not on the card any more.");
                    dsn_wait_event();
                    self.lib.manga.remove(*at);
                    self.lib.arrange();
                    self.save();
                    return;
                }
                let labels: Vec<String> = files.iter().map(|f| shelf::chapter_label(&name, f)).collect();
                let full: Vec<String> = files.iter().map(|f| shelf::join(&path, f)).collect();
                let known = &self.lib.manga[*at];
                if !known.checked || known.files as usize != full.len() {
                    if full.len() > 40 {
                        self.say("Checking what you have read…");
                    }
                    self.check(*at, &full);
                    self.save();
                }
                (labels, full)
            }
            Item::Set(books) => (
                books.iter().map(|&at| self.lib.volume_label(at)).collect(),
                books.iter().map(|&at| self.lib.books[at].path.clone()).collect(),
            ),
            Item::Book(_) => return,
        };
        self.chapters(&name, &labels, &full);
    }

    fn chapters(&mut self, name: &str, labels: &[String], full: &[String]) {
        let percents: Vec<u8> = full.iter().map(|p| self.progress.get(p)).collect();
        let next = shelf::next_up(&percents);
        let head = self.body + 20;
        let row_h = self.body + 14;
        let per = ((self.h - head - 8) / row_h).max(1) as usize;
        let pages = full.len().div_ceil(per);
        let mut focus = next;
        let mut page = next / per;
        let mut drawn = None;
        dsn_back_button(0, 0, self.w, head);
        loop {
            let mark = if self.touch { next } else { focus };
            if drawn != Some((page, focus)) {
                dsn_clear();
                self.top_bar(name, head, page, pages);
                for (row, i) in (page * per..full.len().min((page + 1) * per)).enumerate() {
                    let y = head + 4 + row as i32 * row_h;
                    if i == mark {
                        // An outline: grey is a dot pattern here, and text on it reads badly.
                        frame(rect(6, y + 1, self.w - 12, row_h - 2), 2, 10);
                    }
                    let state = match percents[i] {
                        0 => String::new(),
                        100 => String::from("Read"),
                        p => number(p as usize) + "%",
                    };
                    let side = if state.is_empty() { 0 } else { width(&state, DSN_FONT_SMALL) + 8 };
                    text(rect(self.w - 16 - side, y, side, row_h), &state, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
                    let bold = if i == next { DSN_TEXT_BOLD } else { 0 };
                    text(rect(16, y, self.w - 40 - side, row_h), &labels[i], DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, bold);
                }
                dsn_refresh();
                drawn = Some((page, focus));
            }

            let event = dsn_wait_event();
            let mut chosen = None;
            match ev_type(event) {
                DSN_EV_BACK => break,
                DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT => page = (page + 1).min(pages - 1),
                DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT => page = page.saturating_sub(1),
                DSN_EV_NEXT if self.touch => page = (page + 1).min(pages - 1),
                DSN_EV_PREV if self.touch => page = page.saturating_sub(1),
                DSN_EV_NEXT => focus = (focus + 1).min(full.len() - 1),
                DSN_EV_PREV => focus = focus.saturating_sub(1),
                DSN_EV_CONFIRM => chosen = Some(mark),
                DSN_EV_TAP => {
                    let row = (ev_y(event) - head - 4).max(0) / row_h;
                    chosen = Some(page * per + row as usize).filter(|&i| i < full.len() && (row as usize) < per);
                }
                _ => {}
            }
            if !self.touch {
                page = focus / per;
            }
            if let Some(path) = chosen.and_then(|i| full.get(i)) {
                self.open(path, true);
                drawn = None;
            }
        }
        dsn_back_button(0, 0, 0, 0);
    }

    /// The back arrow, a title, and which page this is.
    fn top_bar(&self, title: &str, h: i32, page: usize, pages: usize) {
        let room = self.page_mark(h, page, pages);
        // Three strokes, a line of text tall.
        let (ax, mid) = (GUTTER + 4, h / 2);
        dsn_line(ax, mid, ax + 24, mid, 3, DSN_BLACK);
        dsn_line(ax, mid, ax + 10, mid - 10, 3, DSN_BLACK);
        dsn_line(ax, mid, ax + 10, mid + 10, 3, DSN_BLACK);
        text(rect(ax + 36, 0, room - ax - 36, h), title, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        dsn_line(0, h, self.w, h, 1, DSN_BLACK);
    }

    /// `2/5` at the right of the top bar. Returns where the room before it ends.
    fn page_mark(&self, h: i32, page: usize, pages: usize) -> i32 {
        if pages < 2 {
            return self.w - GUTTER;
        }
        let mark = number(page + 1) + "/" + &number(pages);
        let w = width(&mark, DSN_FONT_SMALL) + 8;
        text(rect(self.w - GUTTER - w, 0, w, h), &mark, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
        self.w - GUTTER - w - 12
    }

    /// Asks the firmware how far each file of a manga series was read. After that the
    /// recent books keep it up to date.
    fn check(&mut self, at: usize, files: &[String]) {
        for path in files {
            self.progress.set(path, dsn_book_progress(path.as_bytes()));
        }
        self.count(at, files);
    }

    /// Counts a series' read files, going by what is known of each.
    fn count(&mut self, at: usize, files: &[String]) {
        let read = files.iter().filter(|path| self.progress.get(path) == 100).count().min(u16::MAX as usize) as u16;
        let s = &mut self.lib.manga[at];
        (s.files, s.read, s.checked) = (files.len().min(u16::MAX as usize) as u16, read, true);
    }
}
