//! The other two ways to look at a tab: piles of covers, and books standing on planks.
//! All of it is lines, boxes and turned text: a page costs no more than one of covers.

use super::*;
use shelf::planks::{self, Run, Want};

/// How the titles of a tab are shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Covers,
    Stacks,
    Shelf,
}

pub const LOOKS: [(&str, Look); 3] = [("Covers", Look::Covers), ("Stacks", Look::Stacks), ("Bookshelf", Look::Shelf)];

/// Between planks, at least: a cover, what stands out above it, and the plank.
const SHELF_H: i32 = 218;
const PLANK: i32 = 12;
/// The pages seen above a book.
const PAGES: i32 = 7;
/// A spine with one line of text along it, and with two.
const THIN: i32 = 40;
const THICK: i32 = 58;
/// How far each cover of a pile sticks out from under the next.
pub const STEP: i32 = 6;

/// How far a book was read, as seen on its spine.
#[derive(Clone, Copy, PartialEq)]
enum Read {
    No,
    Some,
    All,
}

impl Shelf {
    pub fn look(&self) -> Look {
        let tab = TABS.iter().position(|(_, tab)| *tab == self.view.tab && *tab != Tab::Recent);
        tab.map_or(Look::Covers, |at| self.view.looks[at])
    }

    // ---- piles ----

    /// The covers below the first in a pile: as many more as there are files, by and large.
    pub fn below(&self, item: &Item) -> usize {
        match self.lib.count(item, &self.progress).0 {
            _ if matches!(item, Item::Book(_)) => 0,
            0..=1 => 1,
            2..=9 => 2,
            10..=49 => 3,
            _ => 4,
        }
    }

    /// Draws the covers below the first, the lowest first. Those of a book series are its
    /// next volumes' own; chapters have none.
    pub fn draw_pile(&self, x: i32, y: i32, item: &Item, below: i32) {
        for k in (1..=below).rev() {
            let r = rect(x + k * STEP, y + k * STEP, COVER_W, COVER_H);
            let own = match item {
                Item::Set(books) => books.get(k as usize).and_then(|&at| self.cover(&self.lib.books[at].path)),
                _ => None,
            };
            blank(r);
            match own {
                Some(art) => {
                    // Only what shows: the strip at the right, and the one at the foot.
                    for (sx, sy, w, h) in [(r.x + r.w - STEP, r.y, STEP, r.h), (r.x, r.y + r.h - STEP, r.w - STEP, STEP)] {
                        dsn_set_clip(sx, sy, w, h);
                        picture(r.x + (r.w - art.width) / 2, r.y + (r.h - art.height) / 2, &art);
                    }
                    dsn_set_clip(0, 0, -1, -1);
                }
                None if k % 2 == 1 => dsn_fill(r.x, r.y, r.w, r.h, DSN_DARK_GRAY),
                None => {}
            }
            frame(r, 1, 0);
        }
    }

    // ---- planks ----

    pub fn planks(&self, area: Rect) -> usize {
        (area.h / SHELF_H).max(1) as usize
    }

    fn want(&self, item: &Item) -> Want {
        // About as much as fits along the lowest, below a mark.
        let long = |name: &str| if name.chars().count() > 12 && name.contains(' ') { THICK } else { THIN };
        match item {
            Item::Book(at) => Want { face: 0, spines: 1, spine: long(&self.lib.books[*at].meta.title) },
            Item::Manga(at) => {
                let s = &self.lib.manga[*at];
                Want { face: COVER_W + 4, spines: planks::volumes(s.files as usize), spine: long(s.name()) }
            }
            Item::Set(books) => {
                let spine = books.iter().map(|&at| long(&self.lib.books[at].meta.title)).max().unwrap_or(THIN);
                Want { face: COVER_W + 4, spines: books.len().min(if spine == THIN { 4 } else { 3 }), spine }
            }
        }
    }

    /// What stands on the planks of a page that starts with this title, and what is next.
    pub fn stand(&self, items: &[Item], from: usize, area: Rect) -> (Vec<Run>, usize) {
        planks::fill(from, items.len(), area.w - 2 * GUTTER, self.planks(area), |at| self.want(&items[at]))
    }

    /// The first volume of a set that has its spine out: the one to go on with is there.
    pub fn first_out(&self, item: &Item, spines: usize) -> usize {
        match item {
            Item::Set(books) => {
                let next = books.iter().position(|&at| self.progress.get(&self.lib.books[at].path) < 100).unwrap_or(0);
                next.saturating_sub((spines > 1) as usize).min(books.len() - spines.min(books.len()))
            }
            _ => 0,
        }
    }

    pub fn draw_planks(&self, area: Rect, items: &[Item], from: usize, spots: &mut Spots) {
        let rows = self.planks(area);
        let h = area.h / rows as i32;
        let (runs, _) = self.stand(items, from, area);
        for row in 0..rows {
            let floor = area.y + (row as i32 + 1) * h - PLANK - 2;
            dsn_fill(area.x + 4, floor, area.w - 8, 3, DSN_BLACK);
            dsn_fill(area.x + 4, floor + 3, area.w - 8, PLANK - 5, DSN_LIGHT_GRAY);
            dsn_fill(area.x + 4, floor + PLANK - 2, area.w - 8, 1, DSN_BLACK);
            let mut end = GUTTER;
            for run in runs.iter().filter(|run| run.row == row) {
                self.draw_run(area.x + GUTTER + run.x, floor, h - PLANK - PAGES - 8, run, &items[run.at], spots);
                end = GUTTER + run.x + run.want.width() + planks::GAP;
            }
            // Something nice where no book fits.
            let hole = area.w - GUTTER - end;
            let seed = shelf::hash(items.get(from).map_or("", |item| self.lib.name(item))).wrapping_add(row as u32);
            let some = if hole >= 150 { 2 } else { (hole >= 48) as i32 };
            for k in 0..some {
                ornament(seed.wrapping_add(k as u32 * 2) % 5, area.x + end + hole * (2 * k + 1) / (2 * some), floor);
            }
        }
    }

    fn draw_run(&self, x: i32, floor: i32, room: i32, run: &Run, item: &Item, spots: &mut Spots) {
        let name = self.lib.name(item);
        let key = shelf::hash(&self.face(item));
        let want = run.want;
        // A series is bound alike, and is of one height.
        let tall = (room - key as i32 % 4 * 9).clamp(COVER_H.min(room), 214);
        let mut left = x;
        if want.face > 0 {
            let y = floor - COVER_H - 1;
            let art = self.art(x + 1, y, &self.face(item), name);
            self.badge(item, art.x + art.w + 2, y + COVER_H - self.small - 4);
            spots.push((rect(x, floor - tall, want.face, tall), Act::Entry(run.at)));
            left += want.face;
        }
        let (files, read) = self.lib.count(item, &self.progress);
        let first = self.first_out(item, want.spines);
        for k in 0..want.spines {
            let r = rect(left + k as i32 * want.spine, floor - tall, want.spine, tall);
            let of = |percent: u8| match percent {
                0 => Read::No,
                100 => Read::All,
                _ => Read::Some,
            };
            let (title, foot, state) = match item {
                Item::Book(at) => {
                    let book = &self.lib.books[*at];
                    (book.meta.title.clone(), book.meta.index.clone(), of(self.progress.get(&book.path)))
                }
                Item::Set(books) => {
                    let book = &self.lib.books[books[first + k]];
                    let index = if book.meta.index.is_empty() { number(first + k + 1) } else { book.meta.index.clone() };
                    (book.meta.title.clone(), index, of(self.progress.get(&book.path)))
                }
                Item::Manga(_) => {
                    // Chapters are read in their order, by and large.
                    let (from, to) = planks::share(files, want.spines, k);
                    let state = if read >= to { Read::All } else if read > from { Read::Some } else { Read::No };
                    (String::from(name), number(from + 1), state)
                }
            };
            self.draw_spine(r, &title, if want.face == 0 { self.surname(item) } else { "" }, &foot, key / 7 % 4, state);
            spots.push((r, if want.face == 0 { Act::Entry(run.at) } else { Act::Volume(run.at, k) }));
        }
    }

    /// The author's last name, for the end of a book's spine.
    fn surname(&self, item: &Item) -> &str {
        self.lib.author(item).split([',', '&']).next().unwrap_or_default().trim().rsplit(' ').next().unwrap_or_default()
    }

    fn draw_spine(&self, r: Rect, title: &str, by: &str, foot: &str, style: u32, state: Read) {
        // The pages, seen a little from above.
        let top = rect(r.x + 3, r.y - PAGES, r.w - 5, PAGES + 1);
        blank(top);
        frame(top, 1, 0);
        for x in (top.x + 4..top.x + top.w - 2).step_by(4) {
            dsn_line(x, top.y, x, r.y, 1, DSN_BLACK);
        }
        let dark = style == 1;
        dsn_fill(r.x, r.y, r.w, r.h, if dark { DSN_BLACK } else { DSN_WHITE });
        frame(r, 2, 0);
        if dark {
            dsn_line(r.x + r.w - 1, r.y, r.x + r.w - 1, r.y + r.h - 1, 1, DSN_WHITE); // from the next one
        }
        let low = r.y + r.h - 12 - self.small;
        match style {
            2 => {
                dsn_fill(r.x, r.y, r.w, 9, DSN_BLACK);
                dsn_fill(r.x, r.y + r.h - 7, r.w, 7, DSN_BLACK);
            }
            3 => {
                dsn_fill(r.x + 2, r.y + 5, r.w - 4, 6, DSN_DARK_GRAY);
                dsn_fill(r.x + 2, r.y + r.h - 9, r.w - 4, 5, DSN_DARK_GRAY);
            }
            _ => {
                let ink = if dark { DSN_WHITE } else { DSN_BLACK };
                for y in [r.y + 5, r.y + 8, r.y + r.h - 7] {
                    dsn_line(r.x + 3, y, r.x + r.w - 4, y, 1, ink);
                }
            }
        }
        let ink = DSN_TEXT_BOLD | if dark { DSN_TEXT_INVERTED } else { 0 };
        let mut from = r.y + 14;
        match state {
            Read::No => {}
            Read::All => {
                tick(r.x + r.w / 2 - 7, from + 1, if dark { DSN_WHITE } else { DSN_BLACK });
                from += 17;
            }
            // A ribbon hangs out.
            Read::Some => {
                let (x, h) = (r.x + r.w / 2 - 6, 26);
                let (fill, edge) = if dark { (DSN_WHITE, DSN_BLACK) } else { (DSN_BLACK, DSN_WHITE) };
                dsn_fill(x, r.y - PAGES, 12, h, fill);
                dsn_triangle(x, r.y - PAGES + h, x + 12, r.y - PAGES + h, x + 6, r.y - PAGES + h - 7, edge);
                from = r.y - PAGES + h + 2;
            }
        }
        let mut to = r.y + r.h - 12;
        if !foot.is_empty() {
            text(rect(r.x + 1, low, r.w - 2, self.small), foot, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, ink);
            to = low - 2;
        }
        // CrossPoint turns text to read upwards, and one line of it only: a long title is
        // broken in two here, the first line at the left.
        let turned = |x: i32, w: i32, s: &str, align: i32, flags: i32| text(rect(x, from, w, to - from), s, DSN_FONT_SMALL, align, 1, flags | DSN_TEXT_ROT_CW90);
        let long = |s: &str| (dsn_measure_text(shelf::clip(s).as_bytes(), DSN_FONT_SMALL, DSN_TEXT_BOLD) >> 16) as i32;
        let whole = long(title);
        if r.w >= THICK && whole > to - from {
            // As much as fits in the first.
            let end = title.match_indices(' ').map(|(at, _)| at).take_while(|&at| long(&title[..at]) <= to - from).last();
            if let Some(end) = end {
                let half = (r.w - 6) / 2;
                turned(r.x + 3, half, &title[..end], DSN_ALIGN_CENTER, ink);
                return turned(r.x + 3 + half, half, title[end..].trim_start(), DSN_ALIGN_CENTER, ink);
            }
        }
        if !by.is_empty() && whole + width(by, DSN_FONT_SMALL) + 18 <= to - from {
            turned(r.x, r.w, by, DSN_ALIGN_LEFT, ink - DSN_TEXT_BOLD);
            return turned(r.x, r.w, title, DSN_ALIGN_RIGHT, ink);
        }
        turned(r.x, r.w, title, DSN_ALIGN_CENTER, ink);
    }
}

/// A trapezium standing on its narrow side.
fn pot(x: i32, y: i32, top: i32, foot: i32, h: i32, ink: i32) {
    dsn_fill(x - foot / 2, y - h, foot, h, ink);
    dsn_triangle(x - top / 2, y - h, x - foot / 2, y - h, x - foot / 2, y, ink);
    dsn_triangle(x + top / 2, y - h, x + foot / 2, y - h, x + foot / 2, y, ink);
}

/// Small things to stand between books, about 44 wide; `x` is the middle, `y` the plank.
fn ornament(which: u32, x: i32, y: i32) {
    let round = |x, y, w, h, ink, r| dsn_fill_round(x, y, w, h, ink, r, DSN_CORNERS_ALL);
    match which {
        // A cactus.
        0 => {
            for (dx, top, h) in [(-22, 78, 24), (13, 90, 28)] {
                round(x + dx, y - top, 9, h, DSN_BLACK, 4);
                round(x + dx.min(0), y - top + h - 8, 22, 8, DSN_BLACK, 4);
            }
            round(x - 9, y - 108, 18, 84, DSN_BLACK, 9);
            for dy in (32..100).step_by(12) {
                dsn_line(x - 3, y - dy, x - 3, y - dy - 5, 1, DSN_WHITE);
                dsn_line(x + 3, y - dy - 5, x + 3, y - dy - 10, 1, DSN_WHITE);
            }
            blank(rect(x - 18, y - 32, 36, 32));
            pot(x, y, 32, 22, 26, DSN_DARK_GRAY);
            blank(rect(x - 19, y - 33, 38, 8));
            frame(rect(x - 19, y - 33, 38, 8), 2, 2);
        }
        // Leaves in a striped pot.
        1 => {
            for (dx, dy) in [(-21, 74), (21, 78), (-13, 96), (14, 100), (0, 110)] {
                dsn_line(x, y - 32, x + dx * 2 / 3, y - dy + 14, 2, DSN_BLACK);
                dsn_triangle(x + dx - 8, y - dy + 12, x + dx + 8, y - dy + 12, x + dx, y - dy - 8, DSN_BLACK);
                dsn_triangle(x + dx - 8, y - dy + 12, x + dx + 8, y - dy + 12, x + dx, y - dy + 24, DSN_BLACK);
            }
            pot(x, y, 38, 26, 34, DSN_BLACK);
            dsn_fill(x - 14, y - 24, 28, 3, DSN_WHITE);
            dsn_fill(x - 13, y - 16, 26, 3, DSN_WHITE);
        }
        // A lamp.
        2 => {
            dsn_fill(x - 2, y - 66, 4, 62, DSN_BLACK);
            round(x - 15, y - 6, 30, 6, DSN_BLACK, 3);
            dsn_fill(x - 11, y - 104, 22, 40, DSN_BLACK);
            dsn_triangle(x - 11, y - 104, x - 11, y - 64, x - 22, y - 64, DSN_BLACK);
            dsn_triangle(x + 11, y - 104, x + 11, y - 64, x + 22, y - 64, DSN_BLACK);
            dsn_line(x + 11, y - 64, x + 11, y - 46, 1, DSN_BLACK);
            round(x + 9, y - 47, 5, 5, DSN_BLACK, 2);
        }
        // An hourglass.
        3 => {
            for top in [78, 6] {
                round(x - 19, y - top, 38, 6, DSN_BLACK, 2);
            }
            dsn_triangle(x - 14, y - 70, x + 14, y - 70, x, y - 38, DSN_BLACK);
            dsn_triangle(x - 14, y - 8, x + 14, y - 8, x, y - 42, DSN_BLACK);
            dsn_triangle(x - 11, y - 68, x + 11, y - 68, x, y - 43, DSN_WHITE);
            dsn_triangle(x - 6, y - 55, x + 6, y - 55, x, y - 41, DSN_BLACK);
            dsn_triangle(x - 11, y - 16, x + 11, y - 16, x, y - 37, DSN_WHITE);
            for side in [-17, 16] {
                dsn_line(x + side, y - 72, x + side, y - 6, 2, DSN_BLACK);
            }
        }
        // A cup, still hot.
        _ => {
            dsn_stroke(x + 8, y - 34, 16, 20, DSN_BLACK, 3, 8, DSN_CORNERS_ALL);
            round(x - 20, y - 40, 34, 38, DSN_BLACK, 8);
            dsn_fill(x - 20, y - 40, 34, 14, DSN_BLACK);
            dsn_fill(x - 14, y - 28, 22, 3, DSN_WHITE);
            round(x - 23, y - 4, 42, 4, DSN_BLACK, 2);
            for dx in [-11, 0] {
                for (a, b) in [(0, 5), (5, 0), (0, 5)].iter().enumerate().map(|(i, (a, b))| ((*a, i as i32), *b)) {
                    dsn_line(x + dx + a.0, y - 48 - 8 * a.1, x + dx + b, y - 56 - 8 * a.1, 2, DSN_BLACK);
                }
            }
        }
    }
}
