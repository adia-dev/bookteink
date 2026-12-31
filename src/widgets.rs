//! A page of cards: the time, today's reading, the week, the month, what to read next.
//! The app only runs while something is tapped, so all of it is as of that moment.

use super::*;
use shelf::planks::{self, Place};
use shelf::stats::{date_of, weekday};
use stats_screen::{MONTHS, days_of, now, plural, span, today};

/// What the cards are called, and the columns and rows each takes.
pub const CARDS: [(&str, (i32, i32)); 10] = [
    ("Continue reading", (2, 1)),
    ("Today", (1, 1)),
    ("This week", (1, 1)),
    ("This month", (1, 2)),
    ("Something unread", (1, 2)),
    ("Time and date", (1, 1)),
    ("Streak", (1, 1)),
    ("Last read", (2, 1)),
    ("Library", (1, 1)),
    ("Battery", (1, 1)),
];
const GO_ON: usize = 0;
const TODAY: usize = 1;
const WEEK: usize = 2;
const MONTH: usize = 3;
const UNREAD: usize = 4;
const CLOCK: usize = 5;
const STREAK: usize = 6;
const LAST: usize = 7;
const LIBRARY: usize = 8;

/// All cards, in the order above.
pub fn all_cards() -> Vec<(usize, bool)> {
    (0..CARDS.len()).map(|card| (card, true)).collect()
}

/// What can be tapped.
#[derive(Clone, Copy, PartialEq)]
enum Tap {
    Edit,
    Card(usize),
    /// Another unread title.
    Roll,
    /// A file in the list of recent ones.
    File(usize),
}

type Taps = Vec<(Rect, Tap)>;

const DIGIT_W: i32 = 23;
const DIGIT_H: i32 = 38;

/// Numbers larger than any of CrossPoint's fonts, drawn stroke by stroke; what else is in
/// `s` follows them in small letters.
fn large(x: i32, y: i32, s: &str, small: i32) {
    // The strokes of each digit: top, upper left and right, middle, lower left and right, foot.
    const STROKES: [u8; 10] = [0b1110111, 0b0100100, 0b1011101, 0b1101101, 0b0101110, 0b1101011, 0b1111011, 0b0100101, 0b1111111, 0b1101111];
    const T: i32 = 6;
    let (mid, half) = ((DIGIT_H - T) / 2, (DIGIT_H + T) / 2);
    let mut x = x;
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(digit) = c.to_digit(10) {
            // A one is only as wide as it is.
            let left = if digit == 1 { x - DIGIT_W + T + 3 } else { x };
            let right = left + DIGIT_W - T;
            let parts = [(left, 0, DIGIT_W, T), (left, 0, T, half), (right, 0, T, half), (left, mid, DIGIT_W, T), (left, mid, T, half), (right, mid, T, half), (left, DIGIT_H - T, DIGIT_W, T)];
            for (i, (px, dy, w, h)) in parts.into_iter().enumerate() {
                if STROKES[digit as usize] >> i & 1 == 1 {
                    dsn_fill_round(px, y + dy, w, h, DSN_BLACK, 2, DSN_CORNERS_ALL);
                }
            }
            x = left + DIGIT_W + 5;
            rest = &rest[1..];
        } else if c == ':' {
            for dy in [10, 23] {
                dsn_fill_round(x, y + dy, 6, 6, DSN_BLACK, 2, DSN_CORNERS_ALL);
            }
            x += 11;
            rest = &rest[1..];
        } else {
            let end = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
            let word = rest[..end].trim();
            let w = width(word, DSN_FONT_SMALL) + 6;
            text(rect(x, y + DIGIT_H - small + 3, w + 8, small), word, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
            x += w + 4;
            rest = &rest[end..];
        }
    }
}

impl Shelf {
    /// The cards, until Back.
    pub fn widgets(&mut self) {
        let head = self.head();
        let cols = (self.w / 230).max(2);
        let rows = ((self.h - head - 6) / 104).max(1);
        let area = rect(GUTTER - 4, head + 4, self.w - 2 * GUTTER + 8, self.h - head - 6);
        let mut pick = self.roll(None);
        let (mut page, mut focus) = (0, 0);
        loop {
            let sizes: Vec<_> = self.view.cards.iter().filter(|(_, on)| *on).map(|&(card, _)| (card, CARDS[card].1)).collect();
            let places = planks::cards(&sizes, cols, rows);
            let pages = places.iter().map(|p| p.page + 1).max().unwrap_or(1);
            page = page.min(pages - 1);
            let shown: Vec<Place> = places.into_iter().filter(|p| p.page == page).collect();
            let has = |card| shown.iter().any(|p| p.card == card);
            let last = self.last_ones(area.w);
            let mut keys: Vec<String> = Vec::new();
            if has(LAST) {
                keys.extend(last.iter().map(|&at| Self::face_of_file(&self.recents[at].path)));
            }
            if has(GO_ON) {
                keys.extend(self.recents.first().map(|r| Self::face_of_file(&r.path)));
            }
            self.fetch(&keys, false); // those CrossPoint would have to make stay plain
            if let Some(item) = pick.as_ref().filter(|_| has(UNREAD)) {
                self.fetch(&[self.face(item)], true);
            }

            let mut taps = Taps::new();
            dsn_back_button(0, 0, self.w - 100, head);
            dsn_clear();
            self.top_bar("At a glance", head, 0, 1);
            let edit = rect(self.w - 100, 0, 100, head);
            if pages > 1 {
                let mark = number(page + 1) + "/" + &number(pages);
                text(rect(edit.x - 60, 0, 60, head), &mark, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
            }
            text(rect(edit.x, 0, edit.w - GUTTER, head), "Edit", DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, DSN_TEXT_BOLD);
            let (w, h) = (area.w / cols, area.h / rows);
            for p in &shown {
                let size = CARDS[p.card].1;
                let r = rect(area.x + p.col * w + 4, area.y + p.row * h + 3, size.0.min(cols) * w - 8, size.1.min(rows) * h - 6);
                frame(r, 2, 10);
                self.draw_card(p.card, r, pick.as_ref(), &last, &mut taps);
                taps.push((r, Tap::Card(p.card)));
            }
            if shown.is_empty() {
                text(area, "No cards chosen. Tap Edit at the top.", DSN_FONT_BODY, DSN_ALIGN_CENTER, 3, 0);
            }
            taps.push((edit, Tap::Edit));
            focus = focus.min(taps.len() - 1);
            if !self.touch {
                let r = taps[focus].0;
                frame(rect(r.x + 4, r.y + 4, r.w - 8, r.h - 8), 2, 7);
            }
            dsn_refresh();

            let tap = loop {
                let event = dsn_wait_event();
                match ev_type(event) {
                    DSN_EV_BACK => {
                        dsn_back_button(0, 0, 0, 0);
                        return;
                    }
                    DSN_EV_NEXT | DSN_EV_PREV if !self.touch => {
                        let step = if ev_type(event) == DSN_EV_NEXT { 1 } else { taps.len() - 1 };
                        // On from the last card is the next page.
                        if focus + step == taps.len() && pages > 1 {
                            page = (page + 1) % pages;
                        }
                        focus = (focus + step) % taps.len();
                        break None;
                    }
                    DSN_EV_CONFIRM => break Some(if self.touch { Tap::Card(GO_ON) } else { taps[focus].1 }),
                    DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT | DSN_EV_NEXT if pages > 1 => {
                        page = (page + 1) % pages;
                        break None;
                    }
                    DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT | DSN_EV_PREV if pages > 1 => {
                        page = (page + pages - 1) % pages;
                        break None;
                    }
                    DSN_EV_TAP => {
                        if let Some((_, tap)) = taps.iter().find(|(r, _)| r.has(ev_x(event), ev_y(event))) {
                            break Some(*tap);
                        }
                    }
                    _ => {}
                }
            };
            match tap {
                None => {}
                Some(Tap::Edit) => self.edit_cards(),
                Some(Tap::Roll) => pick = self.roll(pick),
                Some(Tap::File(at)) => self.open(&self.recents[at].path.clone(), None),
                Some(Tap::Card(TODAY | MONTH | STREAK)) => self.stats_screen(0),
                Some(Tap::Card(WEEK)) => self.stats_screen(1),
                Some(Tap::Card(GO_ON)) => self.read_on(),
                Some(Tap::Card(UNREAD)) => match &pick {
                    Some(Item::Book(at)) => self.open(&self.lib.books[*at].path.clone(), None),
                    Some(item) => {
                        dsn_back_button(0, 0, 0, 0);
                        self.series(item);
                        pick = self.roll(None); // the series may be gone
                    }
                    None => {}
                },
                Some(Tap::Card(LIBRARY)) => {
                    dsn_back_button(0, 0, 0, 0);
                    return;
                }
                // The time and the battery as they are now.
                Some(Tap::Card(_)) => {}
            }
        }
    }

    /// Something not begun yet, by chance; other than `not`, if there is more.
    fn roll(&self, not: Option<Item>) -> Option<Item> {
        let lately: Vec<Item> = self.recents.iter().filter_map(|r| self.item_of(&r.path)).collect();
        let begun = |item: &Item| {
            let one = |at: &usize| self.progress.get(&self.lib.books[*at].path) > 0;
            lately.contains(item)
                || match item {
                    Item::Manga(at) => self.lib.manga[*at].read > 0,
                    Item::Book(at) => one(at),
                    Item::Set(books) => books.iter().any(one),
                }
        };
        let mut items = self.lib.items(Tab::Home, "");
        items.retain(|item| !begun(item));
        if items.len() > 1 {
            items.retain(|item| Some(item) != not.as_ref());
        }
        (!items.is_empty()).then(|| items.swap_remove(dsn_random() as usize % items.len()))
    }

    /// The recent files whose covers fit in a row, one for each title.
    fn last_ones(&self, w: i32) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let most = ((w - 16) / (COVER_W / 2 + 12)) as usize;
        for (at, r) in self.recents.iter().enumerate().skip(1) {
            let face = |at: usize| Self::face_of_file(&self.recents[at].path);
            let new = Self::face_of_file(&r.path);
            if out.len() < most && new != face(0) && !out.iter().any(|&o| face(o) == new) {
                out.push(at);
            }
        }
        out
    }

    fn draw_card(&self, card: usize, r: Rect, pick: Option<&Item>, last: &[usize], taps: &mut Taps) {
        let (x, w) = (r.x + 12, r.w - 24);
        let label = |s: &str| text(rect(x, r.y + 5, w, self.small), s, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
        // Between the label and a line of small text at the foot.
        let high = r.y + 9 + self.small;
        let big = |s: &str| large(x, high, s, self.small);
        let none = |s: &str| text(rect(x, high, w, DIGIT_H), s, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        let beside = |s: &str| text(rect(x, high + DIGIT_H - self.small, w, self.small), s, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
        let foot = r.y + r.h - 17;
        let clock = today();
        let unknown = || {
            text(rect(x, r.y + 5 + self.small, w, r.h - self.small - 10), "The clock is not set.", DSN_FONT_SMALL, DSN_ALIGN_LEFT, 2, 0);
        };
        match card {
            GO_ON => {
                let Some(book) = self.recents.first() else {
                    label("Continue reading");
                    return none("Nothing opened yet");
                };
                self.small_cover(x - 2, r.y + (r.h - COVER_H / 2) / 2, &book.path);
                let (left, right) = (x + COVER_W / 2 + 10, x + w);
                let (name, by) = self.about(book);
                text(rect(left, r.y + 6, right - left, self.body), &name, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                text(rect(left, r.y + 6 + self.body, right - left, self.small), &by, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
                if self.next_of_lead().is_some() {
                    text(rect(left, foot - 7, right - left, self.small), "Read. Tap for the next one", DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                } else {
                    let percent = number(book.percent.clamp(0, 100) as usize) + "%";
                    let side = width("100%", DSN_FONT_SMALL) + 10;
                    text(rect(left, foot + 2 - self.small / 2, side, self.small), &percent, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                    bar(rect(left + side, foot - 3, right - left - side, 11), book.percent);
                }
            }
            TODAY => {
                label("Today");
                let Some(day) = clock else { return unknown() };
                let secs = self.time(day, day);
                big(&if secs == 0 { String::from("0m") } else { span(secs) });
                if self.view.goal > 0 {
                    beside(&(String::from("of ") + &number(self.view.goal as usize) + "m"));
                    bar(rect(x, foot, w, 11), (secs * 100 / (self.view.goal * 60)).min(100) as i32);
                }
            }
            WEEK => {
                let Some(day) = clock else {
                    label("This week");
                    return unknown();
                };
                let monday = day - weekday(day);
                let secs = self.by_day(monday, monday + 6);
                label("This week");
                text(rect(x, r.y + 5, w, self.small), &span(secs.iter().sum()), DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, DSN_TEXT_BOLD);
                let most = secs.iter().copied().max().unwrap_or(0).max(60);
                let (top, floor) = (r.y + self.small + 12, r.y + r.h - 12);
                let step = w / 7;
                for (i, &secs) in secs.iter().enumerate() {
                    let left = x + i as i32 * step + 2;
                    let h = (secs as i64 * (floor - top) as i64 / most as i64) as i32;
                    if secs > 0 {
                        dsn_fill(left, floor - h.max(3), step - 6, h.max(3), DSN_BLACK);
                    }
                    let now = monday + i as i32 == day;
                    dsn_fill(left, floor + 1, step - 6, if now { 4 } else { 1 }, DSN_BLACK);
                }
            }
            MONTH => {
                let Some(day) = clock else {
                    label("This month");
                    return unknown();
                };
                let (year, month, _) = date_of(day);
                let (from, to) = days_of((year, month));
                let secs = self.by_day(from, to);
                label(MONTHS[month as usize - 1]);
                text(rect(x, r.y + 5, w, self.small), &span(secs.iter().sum()), DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, DSN_TEXT_BOLD);
                let (top, first) = (r.y + self.small + 8, weekday(from));
                let weeks = (first + to - from) / 7 + 1;
                let (cw, ch) = (w / 7, (r.y + r.h - 8 - top) / weeks);
                for (i, &secs) in secs.iter().enumerate() {
                    let at = first + i as i32;
                    let c = rect(x + at % 7 * cw, top + at / 7 * ch, cw, ch);
                    let inner = rect(c.x + 1, c.y + (ch - 26).max(2) / 2, cw - 2, ch.min(26) - 1);
                    if secs > 0 {
                        dsn_fill_round(inner.x, inner.y, inner.w, inner.h, DSN_BLACK, 6, DSN_CORNERS_ALL);
                    } else if from + i as i32 == day {
                        frame(inner, 2, 6);
                    }
                    let flags = if secs > 0 { DSN_TEXT_INVERTED | DSN_TEXT_BOLD } else { 0 };
                    text(c, &number(i + 1), DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, flags);
                }
            }
            UNREAD => {
                label("Not begun yet");
                let Some(item) = pick else {
                    text(rect(x, r.y + 5 + self.small, w, r.h - self.small - 10), "Nothing: you have begun everything here.", DSN_FONT_SMALL, DSN_ALIGN_LEFT, 4, 0);
                    return;
                };
                let y = r.y + self.small + 8;
                self.art(x - 2, y, &self.face(item), self.lib.name(item));
                let left = x + COVER_W + 8;
                let side = r.x + r.w - 6 - left;
                let button = rect(left, r.y + r.h - 54, side, 46);
                let room = (button.y - y) / self.small;
                let lines = lines_of(self.lib.name(item), side, DSN_FONT_SMALL, room);
                text(rect(left, y, side, lines * self.small), self.lib.name(item), DSN_FONT_SMALL, DSN_ALIGN_LEFT, lines, DSN_TEXT_BOLD);
                // Another one: two arrows that go round.
                frame(button, 2, 10);
                let (mx, my) = (button.x + button.w / 2, button.y + button.h / 2);
                for d in [1, -1] {
                    dsn_line(mx - 13 * d, my - 6 * d, mx + 11 * d, my - 6 * d, 3, DSN_BLACK);
                    dsn_triangle(mx + 8 * d, my - 13 * d, mx + 8 * d, my + d, mx + 17 * d, my - 6 * d, DSN_BLACK);
                }
                taps.push((rect(button.x - 4, button.y - 4, button.w + 8, button.h + 8), Tap::Roll));
            }
            CLOCK => {
                let Some(([hour, minute], day)) = now() else {
                    label("Time and date");
                    return unknown();
                };
                big(&(number(hour as usize) + if minute < 10 { ":0" } else { ":" } + &number(minute as usize)));
                let (_, month, date) = date_of(day);
                let name = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][weekday(day) as usize];
                label(&(String::from(name) + " " + &number(date as usize) + " " + MONTHS[month as usize - 1]));
                // It stands still: nothing wakes the app but a tap.
                text(rect(x, r.y + r.h - self.small - 2, w, self.small), "time of opening", DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
            }
            STREAK => {
                label("Streak");
                let Some(day) = clock else { return unknown() };
                let (streak, best) = self.stats.streaks(day as u16);
                big(&plural(streak as usize, "day", "days"));
                text(rect(x, r.y + 5, w, self.small), &(String::from("best ") + &number(best as usize)), DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
            }
            LAST => {
                if last.is_empty() {
                    label("Last read");
                    return none("Nothing else yet");
                }
                let step = COVER_W / 2 + 12;
                for (i, &at) in last.iter().enumerate() {
                    let left = r.x + 14 + i as i32 * step;
                    self.small_cover(left, r.y + (r.h - COVER_H / 2) / 2, &self.recents[at].path);
                    taps.push((rect(left - 6, r.y, step, r.h), Tap::File(at)));
                }
            }
            LIBRARY => {
                label("Finished");
                let chapters: usize = self.lib.manga.iter().map(|s| s.read as usize).sum();
                let books = self.lib.books.iter().filter(|b| self.progress.get(&b.path) == 100).count();
                big(&number(chapters + books));
                let beside = |y: i32, s: &str| text(rect(x, y, w, self.small), s, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
                beside(r.y + 5, &(number(self.lib.manga.len()) + " manga"));
                beside(r.y + 5 + self.small, &plural(self.lib.books.len(), "book", "books"));
            }
            _ => {
                label("Battery");
                let Some(level) = battery() else { return none("Not known") };
                big(&(number(level as usize) + "%"));
                bar(rect(x, foot, w, 11), level);
            }
        }
    }

    /// Seconds read on each day from `from` to `to`.
    fn by_day(&self, from: i32, to: i32) -> Vec<u32> {
        let mut out = vec![0; (to - from + 1).max(0) as usize];
        for e in &self.stats.entries {
            if let Some(day) = usize::try_from(e.day as i32 - from).ok().and_then(|at| out.get_mut(at)) {
                *day += e.secs;
            }
        }
        out
    }

    /// A cover at half its size, or a frame with the title's first letter.
    pub fn small_cover(&self, x: i32, y: i32, path: &str) {
        let (w, h) = (COVER_W / 2, COVER_H / 2);
        let small = self.cover(&Self::face_of_file(path)).map(|art| shelf::half_cover(&art));
        match small.as_deref().and_then(shelf::read_cover) {
            Some(art) => picture(x + (w - art.width) / 2, y, &art),
            None => {
                frame(rect(x, y, w, h), 1, 0);
                let face = Self::face_of_file(path);
                let name = self.lib.book(path).map_or_else(|| file_name(&face), |b| &b.meta.title);
                let first = name.chars().next().map(String::from).unwrap_or_default();
                text(rect(x, y, w, h), &first, DSN_FONT_BODY, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
            }
        }
    }

    // ---- which cards, and their order ----

    fn edit_cards(&mut self) {
        let head = self.head();
        let row = ((self.h - head - 8) / CARDS.len() as i32).min(72);
        let up = self.w - GUTTER - 64;
        // Three things to a line: the card itself, and one place up.
        let mut focus = 0;
        dsn_back_button(0, 0, self.w, head);
        loop {
            dsn_clear();
            self.top_bar("Choose cards", head, 0, 1);
            for (i, &(card, on)) in self.view.cards.iter().enumerate() {
                let r = rect(GUTTER, head + 4 + i as i32 * row, self.w - 2 * GUTTER, row);
                let mark = rect(r.x + 4, r.y + (row - 26) / 2, 26, 26);
                frame(mark, 2, 5);
                if on {
                    tick(mark.x + 6, mark.y + 8, DSN_BLACK);
                }
                text(rect(r.x + 46, r.y, up - r.x - 50, row), CARDS[card].0, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, if on { DSN_TEXT_BOLD } else { 0 });
                if i > 0 {
                    let (x, y) = (up + 32, r.y + row / 2);
                    dsn_line(x, y - 10, x, y + 11, 3, DSN_BLACK);
                    dsn_line(x, y - 10, x - 9, y - 1, 3, DSN_BLACK);
                    dsn_line(x, y - 10, x + 9, y - 1, 3, DSN_BLACK);
                    dsn_line(r.x, r.y, r.x + r.w, r.y, 1, DSN_LIGHT_GRAY);
                }
                if !self.touch && focus / 2 == i {
                    let r = if focus % 2 == 0 { rect(r.x, r.y + 2, up - r.x, row - 4) } else { rect(up + 4, r.y + 2, 56, row - 4) };
                    frame(r, 2, 8);
                }
            }
            dsn_refresh();
            let event = dsn_wait_event();
            let all = 2 * CARDS.len();
            let hit = match ev_type(event) {
                DSN_EV_BACK => break,
                DSN_EV_NEXT if !self.touch => {
                    focus = (focus + 1) % all;
                    None
                }
                DSN_EV_PREV if !self.touch => {
                    focus = (focus + all - 1) % all;
                    None
                }
                DSN_EV_CONFIRM if !self.touch => Some((focus / 2, focus % 2 == 1)),
                DSN_EV_TAP if ev_y(event) >= head + 4 => Some((((ev_y(event) - head - 4) / row) as usize, ev_x(event) >= up)),
                _ => None,
            };
            match hit {
                Some((at, true)) if at > 0 && at < CARDS.len() => {
                    self.view.cards.swap(at - 1, at);
                    focus -= if self.touch { 0 } else { 2 };
                }
                Some((at, false)) if at < CARDS.len() => self.view.cards[at].1 ^= true,
                _ => {}
            }
        }
        self.save_view();
    }
}
