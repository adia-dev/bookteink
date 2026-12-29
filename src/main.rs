//! Manga Shelf: the screens. A cover grid of the series on the card, and each
//! series' chapters. Reading itself is the firmware's: a chapter opens in it.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use dessen::app::{Need, has, require};
use dessen::*;
use shelf::{Progress, Series};

dessen::heap!(900 * 1024);
dessen::stack!(16 * 1024);
dessen::main!(run);

/// Room for one folder's listing: 284 chapters take about 12 KB.
const LIST_MAX: usize = 256 * 1024;
const GUTTER: i32 = 16;
/// Covers are drawn as they are, never scaled: that would break their dots up.
const COVER_W: i32 = 116;
const COVER_H: i32 = 160;

const NAV: [&str; 5] = ["Files", "Library", "Plugins", "Refresh", "Settings"];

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
    buf: Vec<u8>,
    series: Vec<Series>,
    progress: Progress,
    recent: Option<Recent>,
}

/// The last opened book.
struct Recent {
    path: String,
    title: String,
    percent: i32,
}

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
        buf: vec![0; LIST_MAX],
        series: Vec::new(),
        progress: Progress::default(),
        recent: None,
    };
    shelf.load();
    // Back from a chapter opened here: on to its series, for the next one.
    if let Some(at) = shelf.returning() {
        shelf.chapters(at);
    }
    shelf.grid();
    0
}

// ---- drawing ----

fn text(x: i32, y: i32, w: i32, h: i32, s: &str, font: i32, align: i32, lines: i32, flags: i32) {
    dsn_text_box(x, y, w, h, shelf::clip(s).as_bytes(), font, align, lines, flags);
}

fn number(value: usize) -> String {
    let mut out = String::new();
    shelf::push_number(&mut out, value as u32);
    out
}

fn width(s: &str, font: i32) -> i32 {
    (dsn_measure_text(shelf::clip(s).as_bytes(), font, 0) >> 16) as i32
}

impl Shelf {
    /// One sentence in the middle of an empty screen.
    fn say(&self, message: &str) {
        dsn_clear();
        text(GUTTER, self.h / 2 - 2 * self.body, self.w - 2 * GUTTER, 4 * self.body, message, DSN_FONT_BODY, DSN_ALIGN_CENTER, 4, 0);
        dsn_refresh();
    }

    /// `2/5` at the right of the top bar. Returns the width it leaves.
    fn page_mark(&self, y: i32, h: i32, page: usize, pages: usize) -> i32 {
        if pages < 2 {
            return self.w - 2 * GUTTER;
        }
        let mark = number(page + 1) + "/" + &number(pages);
        let w = width(&mark, DSN_FONT_SMALL) + 8;
        text(self.w - GUTTER - w, y, w, h, &mark, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
        self.w - 2 * GUTTER - w - 12
    }

    fn rule(&self, y: i32) {
        dsn_line(0, y, self.w, y, 1, DSN_BLACK);
    }
}

// ---- files ----

impl Shelf {
    fn own(&self, name: &str) -> String {
        shelf::join(&self.home, name)
    }

    fn read(&mut self, path: &str) -> Option<&[u8]> {
        let n = dsn_fs_read(path.as_bytes(), &mut self.buf);
        self.buf.get(..usize::try_from(n).ok()?)
    }

    fn list(&mut self, path: &str) -> Option<String> {
        let n = dsn_fs_list(path.as_bytes(), &mut self.buf);
        let bytes = self.buf.get(..usize::try_from(n).ok()?)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    fn load(&mut self) {
        let mut dir = [0; 256];
        let n = dsn_fs_app_dir(&mut dir);
        self.home = usize::try_from(n).ok().and_then(|n| dir.get(..n)).map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();

        let path = self.own("progress.bin");
        self.progress = self.read(&path).map(Progress::from_bytes).unwrap_or_default();
        let path = self.own("shelf.idx");
        let index = self.read(&path).and_then(|data| core::str::from_utf8(data).ok()).and_then(shelf::read_index);
        match index {
            Some(series) => self.series = series,
            None => self.rescan(),
        }
        self.catch_up();
    }

    /// Kept for speed only, so a card that cannot be written to is no error.
    fn save(&self) {
        dsn_fs_write(self.own("shelf.idx").as_bytes(), shelf::write_index(&self.series).as_bytes());
        dsn_fs_write(self.own("progress.bin").as_bytes(), &self.progress.to_bytes());
    }

    fn rescan(&mut self) {
        self.say("Looking for manga on the card…");
        let old = core::mem::take(&mut self.series);
        let mut found = shelf::scan(|path| self.list(path));
        for s in &mut found {
            // What was read stays; each file is asked for again when its series opens.
            s.read = old.iter().find(|o| o.path == s.path).map_or(0, |o| o.read.min(s.files));
        }
        self.series = found;
        self.save();
    }

    /// Takes in what was read since last time: the firmware's recent books come
    /// with their progress.
    fn catch_up(&mut self) {
        let n = dsn_recents(&mut self.buf);
        let Some(bytes) = usize::try_from(n).ok().and_then(|n| self.buf.get(..n)) else { return };
        let list = String::from_utf8_lossy(bytes).into_owned();
        let recents = shelf::read_recents(&list);
        let mut changed = false;
        for book in recents.iter().filter(|b| shelf::is_manga(shelf::file_name(b.path))) {
            changed |= self.note(book.path, book.percent);
        }
        if changed {
            self.save();
        }
        self.recent = recents.first().map(|b| Recent { path: b.path.into(), title: b.title.into(), percent: b.percent });
    }

    /// Records one file's progress and keeps its series' count right.
    fn note(&mut self, path: &str, percent: i32) -> bool {
        let was = self.progress.set(path, percent);
        let now = self.progress.get(path);
        if (was == 100) != (now == 100)
            && let Some(s) = self.series.iter_mut().find(|s| s.path == shelf::parent(path))
        {
            s.read = if now == 100 { (s.read + 1).min(s.files) } else { s.read.saturating_sub(1) };
        }
        was != now
    }

    fn open(&mut self, path: &str) {
        dsn_fs_write(self.own("opened").as_bytes(), path.as_bytes());
        dsn_open_book(path.as_bytes()); // ends the app, unless it is refused
        self.say("This chapter could not be opened.");
        dsn_wait_event();
    }

    /// The series of the chapter this app opened last, once, and only if
    /// nothing outside it was opened since.
    fn returning(&mut self) -> Option<usize> {
        let path = self.own("opened");
        let opened = String::from_utf8_lossy(self.read(&path)?).into_owned();
        dsn_fs_delete(path.as_bytes());
        // Or a later chapter: the reader offers the next one at the end of each.
        let folder = shelf::parent(&opened);
        if shelf::parent(&self.recent.as_ref()?.path) != folder {
            return None;
        }
        self.series.iter().position(|s| s.path == folder)
    }

    /// `.cover.x4` in the series folder, or the copy that came with the app.
    fn cover(&mut self, at: usize) -> Vec<u8> {
        let own = self.own("covers");
        let s = &self.series[at];
        let places = [shelf::join(&s.path, ".cover.x4"), shelf::join(&own, &(String::from(s.name()) + ".x4"))];
        for path in places {
            if let Some(data) = self.read(&path)
                && shelf::read_cover(data).is_some()
            {
                return data.to_vec();
            }
        }
        Vec::new()
    }
}

// ---- the grid ----

struct Grid {
    top: i32,
    cols: usize,
    rows: usize,
    cell_w: i32,
    cell_h: i32,
}

impl Grid {
    fn per_page(&self) -> usize {
        self.cols * self.rows
    }

    /// Which tile of the page a tap is on.
    fn tile(&self, x: i32, y: i32) -> Option<usize> {
        let (dx, dy) = (x - GUTTER / 2, y - self.top);
        if dx < 0 || dy < 0 {
            return None;
        }
        let (col, row) = ((dx / self.cell_w) as usize, (dy / self.cell_h) as usize);
        (col < self.cols && row < self.rows).then_some(row * self.cols + col)
    }
}

impl Shelf {
    fn head_h(&self) -> i32 {
        self.small + self.body + 8
    }

    fn nav_h(&self) -> i32 {
        self.small + 28
    }

    fn layout(&self) -> Grid {
        let top = self.head_h() + 8;
        let (w, h) = (self.w - GUTTER, self.h - self.nav_h() - top);
        let cols = (w / (COVER_W + 20)).max(1);
        let rows = (h / (COVER_H + 2 * self.small + 2)).max(1);
        Grid { top, cols: cols as usize, rows: rows as usize, cell_w: w / cols, cell_h: h / rows }
    }

    /// The home screen. Returns when the reader leaves the app.
    fn grid(&mut self) {
        let grid = self.layout();
        let per = grid.per_page();
        let mut page = 0;
        // Without touch: 0 is the top bar, then the tiles, then the bottom bar.
        let mut focus = 1;
        let mut covers: Vec<Vec<u8>> = Vec::new();
        let mut loaded = usize::MAX;
        let mut drawn = None;
        loop {
            let count = self.series.len();
            let pages = count.div_ceil(per).max(1);
            page = page.min(pages - 1);
            if loaded != page {
                covers = (page * per..count.min((page + 1) * per)).map(|at| self.cover(at)).collect();
                loaded = page;
            }
            // Only when something changed: each refresh is a flash on the paper.
            if drawn != Some((page, focus)) {
                self.draw_grid(&grid, page, pages, &covers, (!self.touch).then_some(focus));
                drawn = Some((page, focus));
            }

            let event = dsn_wait_event();
            let last = count + NAV.len();
            let mut act = None;
            match ev_type(event) {
                // CrossPoint reads a right swipe from the left edge as Back, so
                // one meant to turn a page back must not leave the app.
                DSN_EV_BACK if self.touch && page > 0 => page -= 1,
                DSN_EV_BACK => return,
                DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT => page = (page + 1) % pages,
                DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT => page = (page + pages - 1) % pages,
                DSN_EV_NEXT if self.touch => page = (page + 1) % pages,
                DSN_EV_PREV if self.touch => page = (page + pages - 1) % pages,
                DSN_EV_NEXT => focus = (focus + 1).min(last),
                DSN_EV_PREV => focus = focus.saturating_sub(1),
                DSN_EV_CONFIRM => act = Some(if self.touch { 0 } else { focus }),
                DSN_EV_TAP => act = self.tapped(&grid, page, ev_x(event), ev_y(event)),
                _ => {}
            }
            if !self.touch && (1..=count).contains(&focus) {
                page = (focus - 1) / per;
            }
            if act.is_some() {
                drawn = None;
            }
            match act {
                None => {}
                Some(0) => {
                    if let Some(book) = &self.recent {
                        let path = book.path.clone();
                        self.open(&path);
                    }
                }
                Some(at) if at <= count => {
                    self.chapters(at - 1);
                    loaded = usize::MAX; // the series may be gone
                }
                Some(at) => match at - count - 1 {
                    0 => _ = dsn_open_home(DSN_HOME_FILES),
                    1 => _ = dsn_open_home(DSN_HOME_LIBRARY),
                    2 => _ = dsn_open_home(DSN_HOME_PLUGINS),
                    3 => {
                        self.rescan();
                        self.catch_up();
                        (loaded, page, focus) = (usize::MAX, 0, 1);
                    }
                    _ => _ = dsn_open_home(DSN_HOME_SETTINGS),
                },
            }
        }
    }

    /// The focus number of what is at x, y.
    fn tapped(&self, grid: &Grid, page: usize, x: i32, y: i32) -> Option<usize> {
        if y < self.head_h() {
            return Some(0);
        }
        if y >= self.h - self.nav_h() {
            let cell = (x * NAV.len() as i32 / self.w).clamp(0, NAV.len() as i32 - 1);
            return Some(self.series.len() + 1 + cell as usize);
        }
        let at = page * grid.per_page() + grid.tile(x, y)?;
        (at < self.series.len()).then_some(at + 1)
    }

    fn draw_grid(&self, grid: &Grid, page: usize, pages: usize, covers: &[Vec<u8>], focus: Option<usize>) {
        dsn_clear();
        self.draw_head(page, pages, focus == Some(0));
        if self.series.is_empty() {
            let message = "No manga found. Copy your series folders to the card, then choose Refresh.";
            text(GUTTER, self.h / 2 - 2 * self.body, self.w - 2 * GUTTER, 4 * self.body, message, DSN_FONT_BODY, DSN_ALIGN_CENTER, 4, 0);
        }
        for (slot, cover) in covers.iter().enumerate() {
            let at = page * grid.per_page() + slot;
            let x = GUTTER / 2 + (slot % grid.cols) as i32 * grid.cell_w;
            let y = grid.top + (slot / grid.cols) as i32 * grid.cell_h;
            self.draw_tile(x, y, grid, &self.series[at], cover, focus == Some(at + 1));
        }
        self.draw_nav(focus);
        dsn_refresh();
    }

    fn draw_head(&self, page: usize, pages: usize, focused: bool) {
        let h = self.head_h();
        if focused {
            dsn_stroke(2, 2, self.w - 4, h - 4, DSN_BLACK, 2, 10, DSN_CORNERS_ALL);
        }
        let room = self.page_mark(0, h, page, pages);
        let (label, title) = match &self.recent {
            Some(book) => {
                let mut label = String::from("Continue Reading");
                if book.percent > 0 {
                    label = label + "  " + &number(book.percent as usize) + "%";
                }
                (label, self.recent_title(book))
            }
            None => {
                let n = self.series.len();
                (number(n) + if n == 1 { " series" } else { " series on this card" }, String::from("Manga Shelf"))
            }
        };
        text(GUTTER, 4, room, self.small, &label, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
        text(GUTTER, 4 + self.small, room, self.body, &title, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        self.rule(h);
    }

    /// `Berserk, Chapter 14` for a chapter on the shelf, else the book's title.
    fn recent_title(&self, book: &Recent) -> String {
        match self.series.iter().find(|s| s.path == shelf::parent(&book.path)) {
            Some(s) if shelf::is_manga(shelf::file_name(&book.path)) => {
                String::from(s.name()) + ", " + &shelf::chapter_label(s.name(), shelf::file_name(&book.path))
            }
            _ => book.title.clone(),
        }
    }

    fn draw_tile(&self, x: i32, y: i32, grid: &Grid, s: &Series, cover: &[u8], focused: bool) {
        let w = grid.cell_w;
        if focused {
            dsn_stroke(x + 2, y - 6, w - 4, COVER_H + 2 * self.small + 10, DSN_BLACK, 3, 10, DSN_CORNERS_ALL);
        }
        let left = x + (w - COVER_W) / 2;
        match shelf::read_cover(cover) {
            Some(art) => {
                let (cx, cy) = (x + (w - art.width) / 2, y + (COVER_H - art.height) / 2);
                dsn_fill(cx, cy, art.width, art.height, DSN_WHITE);
                dsn_bitmap(cx, cy, art.width, art.height, art.rows, art.width, art.height, DSN_BITMAP_BW, DSN_BITMAP_CENTER, DSN_BLACK, 0);
                dsn_stroke(cx - 1, cy - 1, art.width + 2, art.height + 2, DSN_BLACK, 1, 0, 0);
            }
            None => {
                dsn_fill(left, y, COVER_W, COVER_H, DSN_WHITE);
                dsn_stroke(left, y, COVER_W, COVER_H, DSN_BLACK, 2, 0, 0);
                let lines = (COVER_H - 16) / self.small;
                text(left + 8, y + 8, COVER_W - 16, COVER_H - 16, s.name(), DSN_FONT_SMALL, DSN_ALIGN_CENTER, lines, DSN_TEXT_BOLD);
            }
        }
        // How far along, in the cover's corner.
        let count = status(s);
        let (bw, bh) = (width(&count, DSN_FONT_SMALL) + 12, self.small + 2);
        let (bx, by) = (left + COVER_W - bw, y + COVER_H - bh);
        dsn_fill(bx, by, bw, bh, DSN_WHITE);
        dsn_stroke(bx, by, bw + 1, bh + 1, DSN_BLACK, 1, 0, 0);
        text(bx, by, bw, bh, &count, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        // A short title stays right under its cover instead of centred in two lines.
        let lines = if width(s.name(), DSN_FONT_SMALL) <= w - 8 { 1 } else { 2 };
        text(x + 4, y + COVER_H + 2, w - 8, lines * self.small, s.name(), DSN_FONT_SMALL, DSN_ALIGN_CENTER, lines, 0);
    }

    fn draw_nav(&self, focus: Option<usize>) {
        let (h, n) = (self.nav_h(), NAV.len() as i32);
        let top = self.h - h;
        self.rule(top);
        for (i, label) in NAV.iter().enumerate() {
            let left = i as i32 * self.w / n;
            let w = (i as i32 + 1) * self.w / n - left;
            if focus == Some(self.series.len() + 1 + i) {
                dsn_stroke(left + 2, top + 6, w - 4, h - 12, DSN_BLACK, 2, 10, DSN_CORNERS_ALL);
            }
            text(left, top, w, h, label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
        }
    }
}

/// `25` chapters, `4/25` read, or `Read`.
fn status(s: &Series) -> String {
    let files = number(s.files as usize);
    match s.read {
        0 => files,
        read if read == s.files => String::from("Read"),
        read => number(read as usize) + "/" + &files,
    }
}

// ---- one series ----

impl Shelf {
    /// A series' chapters, from where the reader left off, until Back.
    fn chapters(&mut self, at: usize) {
        let (path, name) = (self.series[at].path.clone(), String::from(self.series[at].name()));
        let listing = self.list(&path).unwrap_or_default();
        let (mut files, _) = shelf::read_listing(&listing);
        files.sort_by(|a, b| shelf::file_cmp(a, b));
        if files.is_empty() {
            self.say("These chapters are not on the card any more.");
            dsn_wait_event();
            self.series.remove(at);
            self.save();
            return;
        }
        let full: Vec<String> = files.iter().map(|f| shelf::join(&path, f)).collect();
        self.check(at, &full);
        let percents: Vec<u8> = full.iter().map(|p| self.progress.get(p)).collect();
        let next = shelf::next_up(&percents);

        let head = self.body + 20;
        let row_h = self.body + 14;
        let per = ((self.h - head - 8) / row_h).max(1) as usize;
        let pages = files.len().div_ceil(per);
        let mut focus = next;
        let mut page = next / per;
        let mut drawn = None;
        dsn_back_button(0, 0, self.w, head);
        loop {
            let mark = if self.touch { next } else { focus };
            if drawn != Some((page, focus)) {
                dsn_clear();
                let room = self.page_mark(0, head, page, pages);
                // The back arrow: three strokes, a line of text tall.
                let (ax, mid) = (GUTTER, head / 2);
                dsn_line(ax, mid, ax + 24, mid, 3, DSN_BLACK);
                dsn_line(ax, mid, ax + 10, mid - 10, 3, DSN_BLACK);
                dsn_line(ax, mid, ax + 10, mid + 10, 3, DSN_BLACK);
                text(ax + 36, 0, room - 36, head, &name, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                self.rule(head);
                for (row, i) in (page * per..files.len().min((page + 1) * per)).enumerate() {
                    let y = head + 4 + row as i32 * row_h;
                    if i == mark {
                        // An outline: grey is a dot pattern here, and text on it reads badly.
                        dsn_stroke(6, y + 1, self.w - 12, row_h - 2, DSN_BLACK, 2, 10, DSN_CORNERS_ALL);
                    }
                    let state = match percents[i] {
                        0 => String::new(),
                        100 => String::from("Read"),
                        p => number(p as usize) + "%",
                    };
                    let side = if state.is_empty() { 0 } else { width(&state, DSN_FONT_SMALL) + 8 };
                    text(self.w - GUTTER - side, y, side, row_h, &state, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
                    let bold = if i == next { DSN_TEXT_BOLD } else { 0 };
                    let label = shelf::chapter_label(&name, files[i]);
                    text(GUTTER, y, self.w - 2 * GUTTER - side - 8, row_h, &label, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, bold);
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
                DSN_EV_NEXT => focus = (focus + 1).min(files.len() - 1),
                DSN_EV_PREV => focus = focus.saturating_sub(1),
                DSN_EV_CONFIRM => chosen = Some(mark),
                DSN_EV_TAP => {
                    let row = (ev_y(event) - head - 4).max(0) / row_h;
                    chosen = Some(page * per + row as usize).filter(|&i| i < files.len() && (row as usize) < per);
                }
                _ => {}
            }
            if !self.touch {
                page = focus / per;
            }
            if let Some(path) = chosen.and_then(|i| full.get(i)) {
                self.open(path);
                drawn = None;
            }
        }
        dsn_back_button(0, 0, 0, 0);
    }

    /// Asks the firmware how far each file was read, the first time a series is
    /// opened after a scan; later the recent books keep it up to date.
    fn check(&mut self, at: usize, files: &[String]) {
        let s = &self.series[at];
        if s.checked && s.files as usize == files.len() {
            return;
        }
        if files.len() > 40 {
            self.say("Checking what you have read…");
        }
        let mut read = 0;
        for path in files {
            self.progress.set(path, dsn_book_progress(path.as_bytes()));
            read += (self.progress.get(path) == 100) as u16;
        }
        let s = &mut self.series[at];
        (s.files, s.read, s.checked) = (files.len().min(u16::MAX as usize) as u16, read, true);
        self.save();
    }
}
