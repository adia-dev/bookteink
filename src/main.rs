//! Bookteink: the screens. A home with the book being read, tabs and covers, and a
//! list for each series. Reading itself is the firmware's: a book opens in it.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate alloc;

mod card;
mod looks;
mod series;
mod stats_screen;
mod widgets;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use dessen::app::{Need, has, require};
use dessen::*;
use shelf::kept::{List, Marks, Slots};
use shelf::library::{self, Book, Item, Library, Sort, Tab};
use shelf::stats::{Heard, Opened, Stats};
use looks::{LOOKS, Look};
use shelf::{Cover, Progress, file_name, folder_of, is_book, is_manga};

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
const TAB_H: i32 = 48;
const FOOT_H: i32 = 48;
const BUTTON_H: i32 = 52;
/// A confirm key that was held, where the firmware tells.
const HELD: u32 = 0x200;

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
    marks: Marks,
    recents: Vec<Recent>,
    covers: BTreeMap<String, Vec<u8>>,
    slots: Slots,
    /// Path of the book being read, and below it what that is about.
    blurb: String,
    stats: Stats,
    /// CrossPoint keeps a log of reading here.
    logged: bool,
    /// Something of all this is not on the card yet.
    dirty: bool,
    view: View,
    /// The view as it is on the card.
    kept_view: String,
    /// The file opened from here last time.
    opened: String,
    /// CrossPoint's list of what was opened last, until it is looked at.
    latest: Option<Vec<Opened>>,
    /// How far these files were read: asked for since the start.
    asked: Vec<(String, i32)>,
    /// What CrossPoint said of those on its list.
    heard: Vec<Heard>,
    /// All that is kept was read. Back from a chapter, its list is shown without it.
    loaded: bool,
    /// What was opened last is still on the card, to be forgotten.
    back: bool,
    /// The list it was chosen from, until all else that is kept was read.
    left: Option<List>,
    query: String,
}

struct Recent {
    /// The chapter or book.
    path: String,
    /// The version of it that was opened last.
    file: String,
    /// What CrossPoint says of the version that got furthest.
    said: i32,
    /// That is not what it said last time.
    new: bool,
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
    sort: Sort,
    /// Leave out what is read to the end.
    unread: bool,
    /// Minutes a day; 0 for none.
    goal: u32,
    /// How each of `TABS` shows its titles.
    looks: [Look; 5],
    /// The cards on the page of widgets, in their order, and which are shown.
    cards: Vec<(usize, bool)>,
}

const SORTS: [(&str, Sort); 3] = [("Sort by title", Sort::Title), ("Sort by author", Sort::Author), ("Last read first", Sort::LastRead)];

impl View {
    fn line(&self) -> String {
        let tab = TABS.iter().position(|(_, tab)| *tab == self.tab).unwrap_or(0);
        let sort = SORTS.iter().position(|(_, sort)| *sort == self.sort).unwrap_or(0);
        let mut out = String::new();
        // As digits of one number, the first tab's the lowest.
        let looks = self.looks.iter().rev().fold(0, |all, look| all * LOOKS.len() + LOOKS.iter().position(|(_, l)| l == look).unwrap_or(0));
        let cards = self.cards.iter().map(|&(card, on)| 2 * card + on as usize);
        for value in [tab, self.page, self.full as usize, self.goal as usize, sort, self.unread as usize, looks].into_iter().chain(cards) {
            if !out.is_empty() {
                out.push(' ');
            }
            shelf::push_number(&mut out, value as u32);
        }
        out
    }

    fn read(line: &str) -> Option<View> {
        let mut fields = line.trim().split(' ').map(|f| f.parse::<usize>().ok());
        let tab = TABS.get(fields.next()??)?.1;
        let (page, full) = (fields.next()??, fields.next()?? == 1);
        let mut more = || fields.next().flatten().unwrap_or(0);
        let goal = more().min(24 * 60) as u32;
        let (sort, unread, mut look) = (SORTS.get(more())?.1, more() == 1, more());
        let looks = [0; 5].map(|_| {
            let this = LOOKS[look % LOOKS.len()].1;
            look /= LOOKS.len();
            this
        });
        let mut cards: Vec<(usize, bool)> = Vec::new();
        // Those it does not know of yet come last.
        for (card, on) in fields.flatten().map(|f| (f / 2, f % 2 == 1)).chain(widgets::all_cards()) {
            if card < widgets::CARDS.len() && !cards.iter().any(|c| c.0 == card) {
                cards.push((card, on));
            }
        }
        Some(View { tab, page, full, goal, sort, unread, looks, cards })
    }

    /// `view.txt` of versions before 0.6: up to the goal it is the same.
    fn read_earlier(line: &str) -> Option<View> {
        let end = line.trim().match_indices(' ').nth(3).map_or(line.trim().len(), |(at, _)| at);
        View::read(&line.trim()[..end])
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    fn touches(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// What can be tapped, or focused with keys.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    /// The chapters of the series in the panel.
    Chapters,
    Panel,
    Tab(Tab),
    Search,
    Entry(usize),
    /// Of the title on a plank, one of its spines.
    Volume(usize, usize),
    Menu,
    Before,
    /// To a letter, or a page further off.
    Jump,
    After,
    View,
    Widgets,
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
        buf: Vec::new(),
        lib: Library::default(),
        progress: Progress::default(),
        marks: Marks::default(),
        recents: Vec::new(),
        covers: BTreeMap::new(),
        slots: Slots::default(),
        blurb: String::new(),
        stats: Stats::default(),
        logged: false,
        dirty: false,
        kept_view: String::new(),
        view: View { tab: Tab::Home, page: 0, full: false, sort: Sort::Title, unread: false, goal: 0, looks: [Look::Covers; 5], cards: widgets::all_cards() },
        opened: String::new(),
        latest: None,
        asked: Vec::new(),
        heard: Vec::new(),
        loaded: false,
        back: false,
        left: None,
        query: String::new(),
    };
    // Back from a chapter opened here: on to its series, for the next one.
    match shelf.start() {
        Some(mut list) => {
            shelf.chapters(&mut list);
            shelf.ready(&list);
            shelf.back = true;
        }
        None => {
            shelf.back = !shelf.opened.is_empty();
            shelf.load();
            if let Some(item) = shelf.returning() {
                shelf.flush();
                shelf.write_view();
                shelf.series(&item);
            }
        }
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

/// How many lines this takes: a text box puts what is shorter in its middle.
fn lines_of(s: &str, w: i32, font: i32, most: i32) -> i32 {
    let s = shelf::clip(s);
    if most < 2 || width(s, font) <= w {
        return 1;
    }
    let (mut lines, mut line) = (1, 0);
    let gap = width(" ", font);
    for word in s.split(' ') {
        let word = width(word, font);
        if line > 0 && line + gap + word > w {
            (lines, line) = (lines + 1, word);
        } else {
            line += word + if line > 0 { gap } else { 0 };
        }
    }
    // Bold and kerning may still break it earlier.
    lines.max(if width(s, font) > w { 2 } else { 1 }).min(most)
}

fn button(r: Rect, label: &str, main: bool, focus: bool) {
    if main {
        dsn_fill_round(r.x, r.y, r.w, r.h, DSN_BLACK, 10, DSN_CORNERS_ALL);
    } else {
        frame(r, 2, 10);
    }
    if focus {
        dsn_stroke(r.x + 5, r.y + 5, r.w - 10, r.h - 10, if main { DSN_WHITE } else { DSN_BLACK }, 2, 7, DSN_CORNERS_ALL);
    }
    let flags = DSN_TEXT_BOLD | if main { DSN_TEXT_INVERTED } else { 0 };
    text(rect(r.x + 14, r.y, r.w - 28, r.h), label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, flags);
}

/// A tick from the top left of a 14 by 11 box.
fn tick(x: i32, y: i32, ink: i32) {
    dsn_line(x, y + 6, x + 5, y + 10, 3, ink);
    dsn_line(x + 5, y + 10, x + 14, y, 3, ink);
}

/// At most 48 of `count` places to jump to, each so many further, by their names.
fn some_of(count: usize, name: impl Fn(usize) -> String) -> (usize, Vec<String>) {
    let step = count.div_ceil(48).max(1);
    (step, (0..count).step_by(step).map(name).collect())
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

/// Panels on a page, 18 wide and high: this opens panel by panel.
fn panel_mark(x: i32, y: i32) {
    frame(rect(x, y, 18, 18), 2, 2);
    dsn_line(x + 1, y + 9, x + 17, y + 9, 2, DSN_BLACK);
    dsn_line(x + 10, y + 1, x + 10, y + 9, 2, DSN_BLACK);
}

/// How full it is, in percent, where the reader can tell. Above that is whether it charges.
fn battery() -> Option<i32> {
    let level = dsn_battery();
    (level >= 0).then_some((level & 0xff).min(100))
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
    /// Places in the list of recent files.
    Files(Vec<usize>),
}

impl Entries {
    fn len(&self) -> usize {
        match self {
            Entries::Items(items) => items.len(),
            Entries::Files(files) => files.len(),
        }
    }
}

/// The page an entry is on, by the first entry of each.
fn page_of(starts: &[usize], at: usize) -> usize {
    starts.partition_point(|&first| first <= at).saturating_sub(1)
}

/// How much of the screen is out of date.
#[derive(Clone, Copy, PartialEq)]
enum Redraw {
    No,
    /// Only what a dialog was over.
    Part(Rect),
    All,
}

impl Shelf {
    fn panel_h(&self) -> i32 {
        COVER_H + 20
    }

    fn tabs_y(&self) -> i32 {
        if self.view.full { 4 } else { self.panel_h() }
    }

    fn grid(&self) -> Grid {
        let top = self.tabs_y() + TAB_H + 4;
        let area = rect(0, top, self.w, self.h - FOOT_H - top);
        if self.view.tab == Tab::Recent {
            let area = rect(GUTTER / 2, top, self.w - GUTTER, area.h);
            return Grid { area, cols: 1, rows: (area.h / (COVER_H / 2 + 14)).max(1) };
        }
        let cols = (area.w / (COVER_W + 20)).max(1);
        Grid { area, cols, rows: (area.h / (COVER_H + 2 * self.small + 16)).max(1) }
    }

    /// The title in the panel, which the grid below then leaves out.
    fn lead(&self) -> Option<Item> {
        let first = self.recents.first().filter(|_| !self.view.full)?;
        self.item_of(&first.path)
    }

    fn entries(&mut self) -> Entries {
        let tab = self.view.tab;
        self.lib.bundle = self.look() != Look::Covers;
        if tab == Tab::Recent {
            return Entries::Files((!self.view.full as usize..self.recents.len()).collect());
        }
        let mut items = self.lib.sorted(tab, &self.query, self.view.sort);
        if tab == Tab::Home
            && let Some(lead) = self.lead()
        {
            items.retain(|item| *item != lead);
        }
        if self.view.unread && tab != Tab::Search {
            items.retain(|item| {
                let (files, read) = self.lib.count(item, &self.progress);
                read < files
            });
        }
        Entries::Items(items)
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
        String::from(if is_manga(file_name(path)) { folder_of(path) } else { path })
    }

    /// The files whose covers these entries show.
    fn faces(&self, entries: &Entries, which: core::ops::Range<usize>) -> Vec<String> {
        match entries {
            Entries::Items(items) => {
                let mut keys: Vec<String> = Vec::new();
                for item in &items[which] {
                    match (self.look(), item) {
                        (Look::Shelf, Item::Book(_)) => {} // only its spine
                        (Look::Stacks, Item::Set(books)) => {
                            let some = books.iter().take(1 + self.below(item));
                            keys.extend(some.map(|&at| self.lib.books[at].path.clone()));
                        }
                        _ => keys.push(self.face(item)),
                    }
                }
                keys
            }
            Entries::Files(files) => files[which].iter().map(|&at| Self::face_of_file(&self.recents[at].path)).collect(),
        }
    }

    /// The first entry on each page: as many as fit, which on planks is not always the same.
    fn starts(&self, entries: &Entries) -> Vec<usize> {
        let grid = self.grid();
        match entries {
            Entries::Items(items) if self.look() == Look::Shelf => {
                let mut out = vec![0];
                loop {
                    let next = self.stand(items, out[out.len() - 1], grid.area).1;
                    if next >= items.len() {
                        return out;
                    }
                    out.push(next);
                }
            }
            _ => (0..entries.len().max(1)).step_by(grid.per_page()).collect(),
        }
    }

    /// Goes on with what is in the panel: that book, or the next chapter or volume.
    fn read_on(&mut self) {
        if let Some(path) = self.recents.first().map(|book| book.file.clone()) {
            match self.next_of_lead() {
                Some(item) => self.go_on(&item),
                None => self.open(&path, None),
            }
        }
    }

    /// The home screen. Returns when the reader leaves the app.
    fn browse(&mut self) {
        let mut entries = self.entries();
        let mut starts = self.starts(&entries);
        let mut focus = Act::Entry(starts.get(self.view.page).copied().unwrap_or(0));
        // The entry to stay at when pages turn out longer or shorter.
        let mut stay = None;
        let mut redraw = Redraw::All;
        let mut spots = Spots::new();
        let mut keep_view = false;
        // Nothing is written before the first screen: at the next start all of it could be
        // found out again.
        let mut shown_once = false;
        loop {
            let grid = self.grid();
            if redraw == Redraw::All {
                starts = self.starts(&entries);
                if let Some(at) = stay.take() {
                    self.view.page = page_of(&starts, at);
                }
            }
            let pages = starts.len();
            self.view.page = self.view.page.min(pages - 1);
            let shown = starts[self.view.page]..starts.get(self.view.page + 1).copied().unwrap_or(entries.len());
            if matches!(focus, Act::Entry(at) | Act::Volume(at, _) if !shown.contains(&at)) {
                focus = Act::Entry(shown.start);
            }
            if redraw == Redraw::All {
                let mut keys = self.faces(&entries, shown.clone());
                if !self.view.full {
                    keys.extend(self.recents.first().map(|r| Self::face_of_file(&r.path)));
                }
                // CrossPoint takes a moment for each new book's cover. For one or two that
                // is less than another flash of the paper; else show the page first.
                match self.fetch(&keys, false) {
                    0 => {}
                    some => {
                        if some > 2 {
                            self.draw(&grid, &entries, shown.clone(), pages, focus, None);
                        }
                        self.fetch(&keys, true);
                    }
                }
            }
            // The reader may be switched off from here.
            if shown_once {
                self.keep(core::mem::take(&mut keep_view));
            } else if self.kept_view.is_empty() {
                self.save_view();
            }
            shown_once = true;
            // Last: the firmware drops every tap until the app waits for one.
            match core::mem::replace(&mut redraw, Redraw::No) {
                Redraw::No => {}
                Redraw::Part(r) => _ = self.draw(&grid, &entries, shown.clone(), pages, focus, Some(r)),
                Redraw::All => spots = self.draw(&grid, &entries, shown.clone(), pages, focus, None),
            }

            let event = dsn_wait_event();
            let mut act = None;
            let mut turn = 0;
            let mut held = event & HELD != 0;
            match ev_type(event) {
                // CrossPoint reads a right swipe from the left edge as Back, so
                // one meant to turn a page back must not leave the app.
                DSN_EV_BACK if self.touch && self.view.page > 0 => turn = -1,
                DSN_EV_BACK if self.view.tab == Tab::Search => act = Some(Act::Tab(Tab::Home)),
                DSN_EV_BACK => {
                    self.keep(true);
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
                    redraw = Redraw::All;
                }
                DSN_EV_CONFIRM => act = Some(if self.touch { Act::Panel } else { focus }),
                kind @ (DSN_EV_TAP | DSN_EV_LONG_PRESS) => {
                    held = kind == DSN_EV_LONG_PRESS;
                    act = spots.iter().find(|(r, _)| r.has(ev_x(event), ev_y(event))).map(|(_, a)| *a);
                }
                _ => {}
            }
            if held {
                let item = match act {
                    Some(Act::Panel | Act::Chapters) => self.recents.first().and_then(|r| self.item_of(&r.path)),
                    Some(Act::Entry(at) | Act::Volume(at, _)) => match &entries {
                        Entries::Items(items) => items.get(at).cloned(),
                        Entries::Files(files) => files.get(at).and_then(|&at| self.item_of(&self.recents[at].path)),
                    },
                    _ => None,
                };
                if let Some(item) = item {
                    self.fetch(&[self.face(&item)], true);
                    self.details(&item);
                    entries = self.entries();
                    redraw = Redraw::All;
                }
                continue;
            }
            match act {
                Some(Act::Before) => turn = -1,
                Some(Act::After) => turn = 1,
                _ => {}
            }
            if turn != 0 && pages > 1 {
                self.view.page = (self.view.page + pages).wrapping_add_signed(turn) % pages;
                redraw = Redraw::All;
            }
            match act {
                Some(Act::Panel) => {
                    if !self.recents.is_empty() {
                        self.read_on();
                        entries = self.entries();
                        redraw = Redraw::All;
                    }
                }
                Some(Act::Chapters) => {
                    if let Some(item) = self.lead() {
                        self.series(&item);
                        entries = self.entries();
                        redraw = Redraw::All;
                    }
                }
                Some(Act::Tab(tab)) if tab != self.view.tab => {
                    (self.view.tab, self.view.page) = (tab, 0);
                    entries = self.entries();
                    (keep_view, redraw) = (true, Redraw::All);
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
                    redraw = Redraw::All; // the keyboard was over it
                }
                Some(Act::Entry(at)) => {
                    let item = match &entries {
                        Entries::Files(files) => {
                            if let Some(path) = files.get(at).map(|&at| self.recents[at].file.clone()) {
                                self.open(&path, None);
                            }
                            None
                        }
                        Entries::Items(items) => items.get(at).cloned(),
                    };
                    match item {
                        Some(Item::Book(book)) => self.open(&self.lib.books[book].path.clone(), None),
                        Some(item) => self.series(&item),
                        None => {}
                    }
                    entries = self.entries(); // the series may be gone
                    redraw = Redraw::All;
                }
                Some(Act::Volume(at, k)) => {
                    if let Entries::Items(items) = &entries {
                        let (runs, _) = self.stand(items, starts[self.view.page], grid.area);
                        if let Some(run) = runs.iter().find(|run| run.at == at) {
                            self.volume(&items[at], run.want.spines, k);
                        }
                    }
                    entries = self.entries();
                    redraw = Redraw::All;
                }
                Some(Act::Widgets) => {
                    self.widgets();
                    entries = self.entries();
                    redraw = Redraw::All;
                }
                Some(Act::Menu) => {
                    redraw = self.menu();
                    if redraw == Redraw::All {
                        entries = self.entries();
                    }
                }
                Some(Act::View) => {
                    let first = starts[self.view.page];
                    let same;
                    (redraw, same) = self.pick_view();
                    if redraw == Redraw::All {
                        stay = same.then_some(first);
                        entries = self.entries();
                        keep_view = true;
                    }
                }
                Some(Act::Jump) => {
                    let (names, places) = self.jumps(&entries, &starts);
                    let here = places.iter().rposition(|&page| page <= self.view.page).unwrap_or(0);
                    match self.pick_from(&names, here) {
                        Some(at) if places[at] != self.view.page => {
                            self.view.page = places[at];
                            redraw = Redraw::All;
                        }
                        _ => redraw = Redraw::Part(self.jump_box(names.len())),
                    }
                }
                _ => {}
            }
        }
    }

    /// The series in the panel, when its chapter or volume is read and there are more.
    fn next_of_lead(&self) -> Option<Item> {
        let finished = self.recents.first()?.percent >= 100;
        let item = self.lead().filter(|item| finished && !matches!(item, Item::Book(_)))?;
        let (files, read) = self.lib.count(&item, &self.progress);
        (read < files).then_some(item)
    }

    /// Where to jump in a long list: to letters when it is sorted by them, else to pages.
    /// Their names, and the page of each.
    fn jumps(&self, entries: &Entries, starts: &[usize]) -> (Vec<String>, Vec<usize>) {
        let sort = if self.view.tab == Tab::Manga && self.view.sort == Sort::Author { Sort::Title } else { self.view.sort };
        if let Entries::Items(items) = entries
            && matches!(self.view.tab, Tab::Series | Tab::Books | Tab::Manga)
            && sort != Sort::LastRead
        {
            let mut found: Vec<(char, usize)> = Vec::new();
            for (at, item) in items.iter().enumerate() {
                let letter = self.lib.letter(item, sort);
                if !found.iter().any(|f| f.0 == letter) {
                    found.push((letter, page_of(starts, at)));
                }
            }
            if (4..=60).contains(&found.len()) {
                return found.into_iter().map(|(letter, page)| (String::from(letter), page)).unzip();
            }
        }
        let (step, names) = some_of(starts.len(), |page| number(page + 1));
        let places = (0..names.len()).map(|at| at * step).collect();
        (names, places)
    }

    /// Everything, or what `only` touches.
    fn draw(&self, grid: &Grid, entries: &Entries, mut shown: core::ops::Range<usize>, pages: usize, focus: Act, only: Option<Rect>) -> Spots {
        let mut spots = Spots::new();
        let all = rect(0, 0, self.w, self.h);
        let within = only.unwrap_or(all);
        if only.is_some() {
            dsn_set_clip(within.x, within.y, within.w, within.h);
        }
        dsn_clear();
        if !self.view.full {
            let r = rect(0, 0, self.w, self.panel_h() - 4);
            self.draw_panel(r.touches(&within), &mut spots);
            spots.push((r, Act::Panel));
        }
        self.draw_tabs(&mut spots);
        if shown.is_empty() {
            let r = grid.area;
            text(rect(r.x + 2 * GUTTER, r.y + r.h / 2 - 3 * self.body, r.w - 4 * GUTTER, 6 * self.body), &self.nothing_here(), DSN_FONT_BODY, DSN_ALIGN_CENTER, 6, 0);
        }
        if let (Look::Shelf, Entries::Items(items)) = (self.look(), entries)
            && !shown.is_empty()
        {
            if grid.area.touches(&within) {
                self.draw_planks(grid.area, items, shown.start, &mut spots);
            }
            shown = 0..0;
        }
        for (slot, at) in shown.enumerate() {
            let cell = grid.cell(slot);
            if cell.touches(&within) {
                match entries {
                    Entries::Items(items) => self.draw_tile(cell, &items[at]),
                    Entries::Files(files) => self.draw_row(cell, &self.recents[files[at]]),
                }
            }
            spots.push((cell, Act::Entry(at)));
        }
        self.draw_foot(entries.len(), pages, &mut spots);
        if !self.touch
            && let Some((r, _)) = spots.iter().find(|(_, a)| *a == focus)
        {
            frame(rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2), 3, 8);
        }
        if only.is_some() {
            dsn_set_clip(0, 0, -1, -1);
        }
        dsn_refresh();
        spots
    }

    /// Why a tab is empty, and what to do about it.
    fn nothing_here(&self) -> String {
        let (books, manga) = (!self.lib.books.is_empty(), !self.lib.manga.is_empty());
        let has = match self.view.tab {
            Tab::Search => return String::from("Nothing found for “") + &self.query + "”.\nTap the magnifier to search again.",
            Tab::Recent if self.recents.is_empty() => return "Nothing opened yet.".into(),
            Tab::Recent => return "Nothing else opened yet.".into(),
            Tab::Books => books,
            Tab::Manga => manga,
            Tab::Series => !self.lib.items(Tab::Series, "").is_empty(),
            Tab::Home => books || manga,
        };
        let why = match self.view.tab {
            _ if has && self.view.unread => "You have finished everything here. The button beside the magnifier shows finished titles again.",
            Tab::Home if has => "Nothing else on this card yet.",
            Tab::Series => "No series yet: a folder of manga, or two books of one series.",
            Tab::Books if manga => "No books on this card.",
            Tab::Manga if books => "No manga on this card.",
            _ => "Nothing to read yet. Copy books or manga folders to the card, then choose Refresh in the menu.",
        };
        why.into()
    }

    /// The book being read: cover, title, what it is about or which chapter, how far.
    fn draw_panel(&self, visible: bool, spots: &mut Spots) {
        let (x, right) = (GUTTER + COVER_W + 16, self.w - GUTTER);
        let w = right - x;
        let top = 14 + self.small;
        let foot = 10 + COVER_H - 16;
        let series = self.recents.first().and_then(|_| self.lead()).filter(|item| !matches!(item, Item::Book(_)));
        let list = rect(x, foot - 8 - 44, w, 44);
        if series.is_some() {
            spots.push((rect(x, list.y - 2, w + GUTTER, list.h + 6), Act::Chapters));
        }
        if !visible {
            return;
        }
        if let Some(level) = battery() {
            let (left, full) = (number(level as usize) + "%", level);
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
        let (title, by) = self.about(book);
        let shown = match &series {
            Some(item) => self.lib.name(item),
            None => &title,
        };
        self.art(GUTTER, 10, &Self::face_of_file(&book.path), shown);

        let most = if series.is_some() { ((list.y - top) / self.body).clamp(1, 2) } else { 2 };
        let lines = lines_of(shown, w - 4, DSN_FONT_BODY, most);
        text(rect(x, top, w, lines * self.body), shown, DSN_FONT_BODY, DSN_ALIGN_LEFT, lines, DSN_TEXT_BOLD);
        let mut y = top + lines * self.body;
        match &series {
            // All its chapters or volumes are behind this one's name.
            Some(item) => {
                let (files, read) = self.lib.count(item, &self.progress);
                frame(list, 1, 8);
                let count = number(read) + "/" + &number(files);
                let side = width(&count, DSN_FONT_SMALL) + 8;
                let this = if matches!(item, Item::Set(_)) { &title } else { &by };
                text(rect(list.x + 10, list.y, w - side - 44, list.h), this, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                text(rect(right - 28 - side, list.y, side, list.h), &count, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
                chevron(rect(right - 26, list.y, 24, list.h), true);
            }
            None => {
                if !by.is_empty() {
                    text(rect(x, y, w, self.small), &by, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                    y += self.small + 2;
                }
                let about = self.blurb.split_once('\n').filter(|(path, _)| *path == book.path).map_or("", |b| b.1);
                let room = (foot - 4 - y) / self.small;
                if room > 0 && !about.is_empty() {
                    let lines = lines_of(about, w, DSN_FONT_SMALL, room);
                    text(rect(x, y, w, lines * self.small), about, DSN_FONT_SMALL, DSN_ALIGN_LEFT, lines, 0);
                }
            }
        }
        let low = rect(x, foot + 8 - self.small / 2, w, self.small);
        if let Some(item) = self.next_of_lead() {
            let next = if matches!(item, Item::Manga(_)) { "Read. Tap for the next chapter" } else { "Read. Tap for the next volume" };
            return text(low, next, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        }
        let percent = number(book.percent.clamp(0, 100) as usize) + "%";
        let side = width("100%", DSN_FONT_SMALL) + 10;
        text(rect(x, low.y, side, low.h), &percent, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        bar(rect(x + side, foot + 1, w - side, 14), book.percent);
    }

    /// Title, and author or chapter, of a recent file.
    fn about(&self, book: &Recent) -> (String, String) {
        let name = file_name(&book.path);
        if is_manga(name)
            && let Some(s) = self.lib.manga.iter().find(|s| s.path == folder_of(&book.path))
        {
            return (s.name().into(), shelf::chapter_label(s.name(), name));
        }
        match self.lib.book(&book.path) {
            Some(known) => {
                let meta = &known.meta;
                let mut by = meta.author.clone();
                if !meta.series.is_empty() {
                    let gap = if by.is_empty() { "" } else { ", " };
                    by = by + gap + &meta.series + if meta.index.is_empty() { "" } else { " " } + &meta.index;
                }
                (meta.title.clone(), by)
            }
            None => (book.title.clone(), book.author.clone()),
        }
    }

    fn draw_tabs(&self, spots: &mut Spots) {
        let (y, left, find) = (self.tabs_y(), GUTTER, 88);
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
        let r = rect(left + all - find, y, find / 2, TAB_H);
        let here = self.view.tab == Tab::Search;
        if here {
            dsn_fill(r.x, r.y, r.w, r.h, DSN_BLACK);
        }
        let ink = if here { DSN_WHITE } else { DSN_BLACK };
        dsn_stroke(r.x + 11, r.y + 13, 16, 16, ink, 2, 8, DSN_CORNERS_ALL);
        dsn_line(r.x + 25, r.y + 27, r.x + 32, r.y + 34, 3, ink);
        spots.push((r, Act::Search));
        // Two sliders: what is shown, and how.
        let r = rect(r.x + r.w, y, find / 2, TAB_H);
        dsn_line(r.x, y, r.x, y + TAB_H - 1, 1, DSN_BLACK);
        let (from, mid) = (r.x + 8, r.y + TAB_H / 2);
        for (line, knob) in [(-7, 5), (7, 16)] {
            dsn_line(from, mid + line, from + 28, mid + line, 2, DSN_BLACK);
            dsn_fill_round(from + knob, mid + line - 5, 10, 11, DSN_WHITE, 5, DSN_CORNERS_ALL);
            dsn_stroke(from + knob, mid + line - 5, 10, 11, DSN_BLACK, 2, 5, DSN_CORNERS_ALL);
        }
        spots.push((r, Act::View));
    }

    fn draw_tile(&self, cell: Rect, item: &Item) {
        let stack = !matches!(item, Item::Book(_));
        // No deeper than leaves the name a line, where rows are low.
        let most = ((cell.h - COVER_H - self.small * 3 / 2 - 4) / looks::STEP).max(1);
        let below = if self.look() == Look::Stacks { most.min(self.below(item) as i32) } else { 0 };
        let pile = looks::STEP * below;
        let (x, y) = (cell.x + (cell.w - COVER_W) / 2 - if pile > 0 { pile / 2 } else if stack { 4 } else { 0 }, cell.y + 1);
        let name = self.lib.name(item);
        if pile > 0 {
            self.draw_pile(x, y, item, below);
        } else if stack {
            // The edges of the volumes below.
            for off in [8, 4] {
                let r = rect(x + off, y + off, COVER_W, COVER_H);
                blank(r);
                frame(r, 1, 0);
            }
        }
        let art = self.art(x, y, &self.face(item), name);
        // How far, over the lower edge: the title on a cover is mostly at its top.
        self.badge(item, art.x + art.w + if pile > 0 { pile + 2 } else if stack { 10 } else { 4 }, y + COVER_H + pile - self.small / 2 + 3);
        // A short title stays right under its cover instead of centred in two lines.
        let top = y + COVER_H + pile + self.small / 2 + 3;
        let room = ((cell.y + cell.h - top) / self.small).clamp(1, 3);
        let lines = lines_of(name, cell.w - 4, DSN_FONT_SMALL, room);
        text(rect(cell.x + 2, top, cell.w - 4, lines * self.small), name, DSN_FONT_SMALL, DSN_ALIGN_CENTER, lines, 0);
    }

    /// How far a title was read, in a box that ends at `right`.
    fn badge(&self, item: &Item, right: i32, y: i32) {
        let (files, read) = self.lib.count(item, &self.progress);
        let state = match item {
            Item::Book(at) => match self.progress.get(&self.lib.books[*at].path) {
                0 => String::new(),
                percent => number(percent as usize) + "%",
            },
            _ if read == 0 => number(files),
            _ => number(read) + "/" + &number(files),
        };
        let done = files > 0 && read == files;
        if done || !state.is_empty() {
            let w = if done { 36 } else { width(&state, DSN_FONT_SMALL) + 14 };
            let r = rect(right - w, y, w, self.small);
            blank(rect(r.x - 1, r.y - 1, r.w + 2, r.h + 2));
            if done {
                dsn_fill_round(r.x, r.y, r.w, r.h, DSN_BLACK, 5, DSN_CORNERS_ALL);
                tick(r.x + 11, r.y + r.h / 2 - 5, DSN_WHITE);
            } else {
                frame(r, 2, 5);
                text(r, &state, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
            }
        }
    }

    /// One line of the recent list: small cover, title, author, progress.
    fn draw_row(&self, cell: Rect, book: &Recent) {
        let (w, h) = (COVER_W / 2, COVER_H / 2);
        let (x, y) = (cell.x + GUTTER / 2, cell.y + (cell.h - h) / 2);
        let (title, by) = self.about(book);
        self.small_cover(x, y, &book.path);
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

    fn draw_foot(&self, count: usize, pages: usize, spots: &mut Spots) {
        let (y, side) = (self.h - FOOT_H, 76);
        let mid = y + FOOT_H / 2;
        for line in [-8, 0, 8] {
            dsn_line(GUTTER + 4, mid + line, GUTTER + 32, mid + line, 2, DSN_BLACK);
        }
        spots.push((rect(0, y, side, FOOT_H), Act::Menu));
        let place = rect(2 * side, y, self.w - 4 * side, FOOT_H);
        let mut page = String::from("Page ") + &number(self.view.page + 1) + " of " + &number(pages);
        if self.view.tab == Tab::Search {
            page = number(count) + if count == 1 { " title" } else { " titles" } + &if pages > 1 { String::from(", ") + &number(self.view.page + 1) + "/" + &number(pages) } else { String::new() };
        }
        if pages > 1 {
            let (before, after) = (rect(side, y, side, FOOT_H), rect(self.w - 2 * side, y, side, FOOT_H));
            chevron(before, false);
            chevron(after, true);
            spots.push((before, Act::Before));
            if pages > 2 {
                frame(rect(place.x, y + 4, place.w, FOOT_H - 8), 1, 8);
                spots.push((place, Act::Jump));
            }
            spots.push((after, Act::After));
        }
        text(place, &page, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
        // Four cards: the page of widgets.
        let right = self.w - GUTTER - 4;
        for (dx, dy) in [(24, -12), (11, -12), (24, 1), (11, 1)] {
            frame(rect(right - dx, mid + dy, 11, 11), 2, 2);
        }
        spots.push((rect(self.w - side, y, side, FOOT_H), Act::Widgets));
    }

    // ---- dialogs ----

    fn line_h(&self) -> i32 {
        (self.small + 24).max(48)
    }

    /// Room for so many lines in the middle of the screen.
    fn dialog(&self, lines: usize) -> Rect {
        let (w, h) = (330.min(self.w - 2 * GUTTER), self.line_h() * lines as i32);
        rect((self.w - w) / 2, (self.h - h) / 2, w, h)
    }

    /// Lets one of these lines be chosen, over what is on the screen. `ticked`: those
    /// that are on.
    fn pick(&self, all: Rect, labels: &[&str], ticked: Option<&[bool]>) -> Option<usize> {
        let row = all.h / labels.len() as i32;
        let mut focus = 0;
        dsn_back_button(0, 0, 0, 0); // a tap beside it only closes it
        loop {
            blank(all);
            frame(all, 2, 8);
            for (i, label) in labels.iter().enumerate() {
                let r = rect(all.x, all.y + i as i32 * row, all.w, row);
                if i > 0 {
                    dsn_line(r.x + 12, r.y, r.x + r.w - 12, r.y, 1, DSN_LIGHT_GRAY);
                }
                if ticked.is_some_and(|t| t[i]) {
                    tick(r.x + r.w - 32, r.y + r.h / 2 - 5, DSN_BLACK);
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
                    let (x, y) = (ev_x(event), ev_y(event));
                    return all.has(x, y).then(|| ((y - all.y) / row) as usize).filter(|&at| at < labels.len());
                }
                _ => return None,
            }
        }
    }

    /// Where `pick_from` shows so many short names.
    fn jump_box(&self, count: usize) -> Rect {
        let w = (self.w - 2 * GUTTER).min(480);
        let rows = count.div_ceil(6) as i32;
        let cell = 58.min((self.h - FOOT_H - 24) / rows.max(1));
        let h = rows * cell + 12;
        rect((self.w - w) / 2, self.h - FOOT_H - 14 - h, w, h)
    }

    /// Lets one of these letters or numbers be chosen; `here` is where the reader is.
    fn pick_from(&self, names: &[String], here: usize) -> Option<usize> {
        let all = self.jump_box(names.len());
        let (w, h) = ((all.w - 12) / 6, (all.h - 12) / names.len().div_ceil(6) as i32);
        let place = |at: usize| rect(all.x + 6 + at as i32 % 6 * w, all.y + 6 + at as i32 / 6 * h, w, h);
        let mut focus = here;
        dsn_back_button(0, 0, 0, 0);
        loop {
            blank(all);
            frame(all, 2, 8);
            for (at, name) in names.iter().enumerate() {
                let r = place(at);
                let inner = rect(r.x + 3, r.y + 3, r.w - 6, r.h - 6);
                let on = at == focus;
                if on {
                    dsn_fill_round(inner.x, inner.y, inner.w, inner.h, DSN_BLACK, 8, DSN_CORNERS_ALL);
                } else {
                    frame(inner, 1, 8);
                }
                text(inner, name, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD | if on { DSN_TEXT_INVERTED } else { 0 });
            }
            dsn_refresh();
            let event = dsn_wait_event();
            match ev_type(event) {
                DSN_EV_NEXT if !self.touch => focus = (focus + 1) % names.len(),
                DSN_EV_PREV if !self.touch => focus = (focus + names.len() - 1) % names.len(),
                DSN_EV_CONFIRM if !self.touch => return Some(focus),
                DSN_EV_TAP => return (0..names.len()).find(|&at| place(at).has(ev_x(event), ev_y(event))),
                _ => return None,
            }
        }
    }

    /// How the tab looks and is sorted, and what it leaves out. Also whether the page is to
    /// go on with the same titles.
    fn pick_view(&mut self) -> (Redraw, bool) {
        let mut lines: Vec<(&str, bool)> = Vec::new();
        let look = self.look();
        let tab = TABS.iter().position(|(_, tab)| *tab == self.view.tab && *tab != Tab::Recent);
        let looks = if tab.is_some() { LOOKS.len() } else { 0 };
        lines.extend(LOOKS[..looks].iter().map(|(label, l)| (*label, *l == look)));
        let sorts: &[(&str, Sort)] = match self.view.tab {
            Tab::Series | Tab::Books => &SORTS,
            Tab::Manga => &[SORTS[0], SORTS[2]],
            _ => &[],
        };
        let sort = if self.view.tab == Tab::Manga && self.view.sort == Sort::Author { Sort::Title } else { self.view.sort };
        lines.extend(sorts.iter().map(|(label, s)| (*label, *s == sort)));
        let hides = !matches!(self.view.tab, Tab::Recent | Tab::Search);
        if hides {
            lines.push(("Hide finished", self.view.unread));
        }
        lines.push(("Show current book", !self.view.full));
        let top = self.tabs_y() + TAB_H + 4;
        let h = self.line_h().min((self.h - 8) / lines.len() as i32) * lines.len() as i32;
        let all = rect(self.w - GUTTER - 260, top.min(self.h - h - 4), 260, h);
        let (labels, ticked): (Vec<&str>, Vec<bool>) = lines.into_iter().unzip();
        let Some(at) = self.pick(all, &labels, Some(&ticked)) else {
            return (Redraw::Part(all), true);
        };
        if at < looks + sorts.len() && ticked[at] {
            return (Redraw::Part(all), true);
        }
        if let Some(tab) = tab.filter(|_| at < looks) {
            // Books of a series are apart in one look, together in the other.
            let same = self.view.tab != Tab::Books || (look == Look::Covers) == (LOOKS[at].1 == Look::Covers);
            self.view.looks[tab] = LOOKS[at].1;
            if !same {
                self.view.page = 0;
            }
            return (Redraw::All, same);
        }
        match at - looks {
            at if at < sorts.len() => (self.view.sort, self.view.page) = (sorts[at].1, 0),
            at if hides && at == sorts.len() => (self.view.unread, self.view.page) = (!self.view.unread, 0),
            _ => {
                self.view.full = !self.view.full;
                return (Redraw::All, true);
            }
        }
        (Redraw::All, false)
    }

    /// The menu over the bottom left corner.
    fn menu(&mut self) -> Redraw {
        let h = self.line_h() * MENU.len() as i32;
        let all = rect(GUTTER, self.h - FOOT_H - h - 4, 220, h);
        let place = match self.pick(all, &MENU, None) {
            Some(0) => {
                self.stats_screen(0);
                return Redraw::All;
            }
            Some(1) => DSN_HOME_FILES,
            Some(2) => DSN_HOME_LIBRARY,
            Some(3) => DSN_HOME_PLUGINS,
            Some(4) => DSN_HOME_TRANSFER,
            Some(5) => {
                self.rescan();
                self.catch_up();
                self.view.page = 0;
                return Redraw::All;
            }
            Some(_) => DSN_HOME_SETTINGS,
            None => return Redraw::Part(all),
        };
        self.save_view();
        dsn_open_home(place);
        Redraw::All
    }
}
