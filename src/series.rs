//! One title: the chapters or volumes of a series, and the page about a title that
//! holding its cover opens.

use super::*;
use shelf::kept::Row;

/// The button that chooses between panels and pages.
const SWITCH_W: i32 = 116;
/// Space between things on the page about a title.
const GAP: i32 = 16;

/// What can be done with a title.
#[derive(Clone, Copy, PartialEq)]
enum Do {
    GoOn,
    List,
    Mark(bool),
}

impl Shelf {
    /// The files of a series, in reading order. None once it said that they are gone.
    fn files_of(&mut self, item: &Item) -> Option<List> {
        let at = match item {
            Item::Manga(at) => *at,
            Item::Set(_) | Item::Book(_) => {
                let books: &[usize] = match item {
                    Item::Set(set) => set,
                    Item::Book(at) => core::slice::from_ref(at),
                    Item::Manga(_) => &[],
                };
                let row = |&at: &usize| Row {
                    file: self.lib.books[at].path.clone(),
                    pages: false,
                    panels: false,
                    marked: false,
                    percent: 0,
                    label: self.lib.volume_label(at),
                };
                let rows = books.iter().map(row).collect();
                let mut list = List { name: self.lib.name(item).into(), rows, ..List::default() };
                self.fill(&mut list);
                return Some(list);
            }
        };
        let path = self.lib.manga[at].path.clone();
        let (versions, panels) = shelf::chapters(&self.names(&path));
        if versions.is_empty() {
            self.say("These chapters are not on the card any more.\nTap to go back.");
            dsn_wait_event();
            self.lib.manga.remove(at);
            self.lib.arrange();
            self.dirty = true;
            self.flush();
            return None;
        }
        let known = &mut self.lib.manga[at];
        let more = !panels.is_empty() && known.panels != panels;
        if known.panels != panels {
            known.panels = panels.clone();
            self.dirty = true;
        }
        let known = &self.lib.manga[at];
        let rows = versions.into_iter().map(|c| Row { file: c.file, pages: c.pages, panels: c.panels, marked: false, percent: 0, label: String::new() }).collect();
        let mut list = List { name: known.name().into(), path, panels, whole: known.whole, rows };
        let full = || (0..list.rows.len()).map(|i| list.full(i)).collect::<Vec<_>>();
        if !known.checked || more {
            if list.rows.len() > 40 {
                self.say("Checking what you have read…");
            }
            self.check(at, &full());
        } else if known.files as usize != list.rows.len() {
            self.count(at, &full()); // new chapters: nothing of them can be read yet
        }
        self.fill(&mut list);
        Some(list)
    }

    /// Puts in how far each file was read.
    fn fill(&self, list: &mut List) {
        for i in 0..list.rows.len() {
            let path = list.full(i);
            let row = &mut list.rows[i];
            (row.percent, row.marked) = (self.progress.get(&path), self.marks.has(&path));
        }
    }

    /// Opens the file a series goes on with; the list when all are read.
    pub fn go_on(&mut self, item: &Item) {
        if let Some(mut list) = self.files_of(item) {
            match list.next() {
                Some(next) => self.open(&list.file(next, list.whole), Some(&list)),
                None => self.chapters(&mut list),
            }
        }
    }

    /// The chapters or volumes of a series, from where the reader left off, until Back.
    pub fn series(&mut self, item: &Item) {
        if let Some(mut list) = self.files_of(item) {
            self.chapters(&mut list);
        }
    }

    /// What a spine beside a cover stands for: that volume, or the list where its chapters are.
    pub fn volume(&mut self, item: &Item, spines: usize, k: usize) {
        let first = self.first_out(item, spines);
        if let Some(mut list) = self.files_of(item) {
            let count = list.rows.len();
            if matches!(item, Item::Manga(_)) {
                let from = shelf::planks::share(count, spines, k).0;
                self.chapters_from(&mut list, Some(from));
            } else if first + k < count {
                self.open(&list.file(first + k, false), Some(&list));
            }
        }
    }

    pub fn chapters(&mut self, list: &mut List) {
        self.chapters_from(list, None);
    }

    /// `from`: the first to show, if not the one to go on with.
    fn chapters_from(&mut self, list: &mut List, from: Option<usize>) {
        let count = list.rows.len();
        let choice = list.choice();
        let mut next = list.next();
        let head = self.head();
        let foot = if self.touch { BUTTON_H + 12 } else { 0 };
        let row_h = (self.body + 14).max(48);
        let per = ((self.h - head - 8 - foot) / row_h).max(1) as usize;
        let pages = count.div_ceil(per);
        let mut focus = from.or(next).unwrap_or(0);
        let mut page = focus / per;
        let mut drawn = None;
        // With a choice between panels and pages, a switch at the bottom left.
        let switch = rect(GUTTER, self.h - BUTTON_H - 6, if choice && self.touch { SWITCH_W } else { 0 }, BUTTON_H);
        let jump = if pages > 2 { self.w / 3 } else { 0 };
        loop {
            let whole = list.whole;
            dsn_back_button(0, 0, self.w - jump, head);
            if drawn != Some((page, focus, whole)) {
                dsn_clear();
                self.top_bar(&list.name, head, page, pages);
                for (row, i) in (page * per..count.min((page + 1) * per)).enumerate() {
                    let y = head + 4 + row as i32 * row_h;
                    if i == if self.touch { next.unwrap_or(usize::MAX) } else { focus } {
                        // An outline: grey is a dot pattern here, and text on it reads badly.
                        frame(rect(6, y + 1, self.w - 12, row_h - 2), 2, 10);
                    }
                    let state = match list.rows[i].percent {
                        0 => String::new(),
                        100 => String::from("Read"),
                        p => number(p as usize) + "%",
                    };
                    let mut side = if state.is_empty() { 0 } else { width(&state, DSN_FONT_SMALL) + 8 };
                    text(rect(self.w - 16 - side, y, side, row_h), &state, DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
                    if list.as_panels(i, whole) {
                        panel_mark(self.w - 16 - side - 20, y + row_h / 2 - 9);
                        side += 28;
                    }
                    let bold = if Some(i) == next { DSN_TEXT_BOLD } else { 0 };
                    text(rect(16, y, self.w - 40 - side, row_h), &list.label(i), DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, bold);
                }
                if switch.w > 0 {
                    // What chapters open as; a tap changes it.
                    button(switch, if whole { "Pages" } else { "Panels" }, false, false);
                }
                if foot > 0
                    && let Some(next) = next
                {
                    let label = String::from(if list.rows.iter().all(|r| r.percent == 0) { "Start: " } else { "Continue: " }) + &list.label(next);
                    let left = if switch.w > 0 { GUTTER + switch.w + 8 } else { GUTTER };
                    button(rect(left, switch.y, self.w - GUTTER - left, BUTTON_H), &label, true, false);
                }
                dsn_refresh();
                drawn = Some((page, focus, whole));
            }

            let event = dsn_wait_event();
            let mut chosen = None;
            let mut held = event & HELD != 0;
            match ev_type(event) {
                DSN_EV_BACK => break,
                DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT => page = (page + 1).min(pages - 1),
                DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT => page = page.saturating_sub(1),
                DSN_EV_NEXT if self.touch => page = (page + 1).min(pages - 1),
                DSN_EV_PREV if self.touch => page = page.saturating_sub(1),
                DSN_EV_NEXT => focus = (focus + 1).min(count - 1),
                DSN_EV_PREV => focus = focus.saturating_sub(1),
                DSN_EV_CONFIRM => chosen = if self.touch { next } else { Some(focus) },
                kind @ (DSN_EV_TAP | DSN_EV_LONG_PRESS) => {
                    held = kind == DSN_EV_LONG_PRESS;
                    let y = ev_y(event);
                    if y < head {
                        if !held && jump > 0 {
                            // Each page by the number of its first chapter.
                            let first = |page: usize| short_number(&list.label(page * per)).unwrap_or_else(|| number(page + 1));
                            let (step, names) = some_of(pages, first);
                            if let Some(at) = self.pick_from(&names, page / step) {
                                page = at * step;
                            }
                            drawn = None;
                        }
                    } else if switch.has(ev_x(event), y) {
                        if !held {
                            self.switch(list);
                        }
                    } else if foot > 0 && y >= self.h - foot {
                        chosen = next.filter(|_| !held);
                    } else {
                        let row = ((y - head - 4).max(0) / row_h) as usize;
                        chosen = Some(page * per + row).filter(|&i| i < count && row < per);
                    }
                }
                _ => {}
            }
            if !self.touch {
                page = focus / per;
            }
            match chosen {
                Some(at) if held => {
                    let read = list.rows[at].percent == 100;
                    let earlier = list.rows[..at].iter().any(|r| r.percent < 100);
                    let mut lines = vec![if read { "Mark as unread" } else { "Mark as read" }];
                    if earlier {
                        lines.push("Mark all up to here as read");
                    }
                    // The other version, for this once; without touch, there is no switch.
                    let marks = lines.len();
                    if list.rows[at].pages && list.rows[at].panels {
                        lines.push(if whole { "Open as panels" } else { "Open as whole pages" });
                    }
                    if choice && !self.touch {
                        lines.push(if whole { "Read the series as panels" } else { "Read the series as pages" });
                    }
                    match self.pick(self.dialog(lines.len()), &lines, None) {
                        Some(0) => self.mark_list(list, at..at + 1, !read),
                        Some(i) if i < marks => self.mark_list(list, 0..at + 1, true),
                        Some(i) if lines[i].starts_with("Open") => self.open(&list.file(at, !whole), Some(list)),
                        Some(_) => self.switch(list),
                        None => {}
                    }
                    next = list.next();
                    drawn = None;
                }
                Some(at) => {
                    self.open(&list.file(at, whole), Some(list));
                    drawn = None;
                }
                None => {}
            }
        }
        dsn_back_button(0, 0, 0, 0);
    }

    /// Shows some of these files as read, or as unread.
    fn mark_list(&mut self, list: &mut List, which: core::ops::Range<usize>, read: bool) {
        self.ready(list);
        let files: Vec<String> = which.map(|i| list.full(i)).collect();
        self.mark(&files, read);
        self.fill(list);
    }

    /// From panels to whole pages for this series, and back.
    fn switch(&mut self, list: &mut List) {
        self.ready(list);
        list.whole = !list.whole;
        if let Some(s) = self.lib.manga.iter_mut().find(|s| s.path == list.path) {
            s.whole = list.whole;
            self.dirty = true;
            self.flush();
        }
    }

    // ---- about one title ----

    /// Cover, author, what it is about, how far it was read, and what can be done with it.
    pub fn details(&mut self, item: &Item) {
        let single = matches!(item, Item::Book(_));
        let mut focus = 0;
        let about = match item {
            Item::Manga(_) => String::new(),
            Item::Book(at) => self.about_book(&self.lib.books[*at].clone()),
            Item::Set(books) => self.about_book(&self.lib.books[books[0]].clone()),
        };
        let head = self.head();
        loop {
            let (files, read) = self.lib.count(item, &self.progress);
            let percent = match item {
                Item::Book(at) => self.progress.get(&self.lib.books[*at].path) as usize,
                _ => read * 100 / files.max(1),
            };
            let begun = percent > 0 || self.recents.iter().any(|r| self.item_of(&r.path).as_ref() == Some(item) && r.percent > 0);
            let mut can = Vec::new();
            if single || read < files {
                can.push((Do::GoOn, if single && percent == 100 { "Open" } else if begun { "Continue reading" } else { "Start reading" }));
            }
            if !single {
                can.push((Do::List, if matches!(item, Item::Manga(_)) { "All chapters" } else { "All volumes" }));
            }
            if read < files {
                can.push((Do::Mark(true), if single { "Mark as read" } else { "Mark all as read" }));
            }
            if begun || read > 0 {
                can.push((Do::Mark(false), if single { "Mark as unread" } else { "Mark all as unread" }));
            }

            dsn_back_button(0, 0, self.w, head);
            dsn_clear();
            self.top_bar("Details", head, 0, 1);
            self.draw_about(item, head + GAP, &about, percent, files, read);
            let top = self.h - can.len() as i32 * (BUTTON_H + 8) - 4;
            let place = |i: usize| rect(GUTTER, top + i as i32 * (BUTTON_H + 8), self.w - 2 * GUTTER, BUTTON_H);
            for (i, (what, label)) in can.iter().enumerate() {
                button(place(i), label, *what == Do::GoOn, !self.touch && i == focus);
            }
            dsn_refresh();

            let chosen = loop {
                let event = dsn_wait_event();
                match ev_type(event) {
                    DSN_EV_BACK => {
                        dsn_back_button(0, 0, 0, 0);
                        return;
                    }
                    DSN_EV_NEXT if !self.touch => {
                        focus = (focus + 1) % can.len();
                        break None;
                    }
                    DSN_EV_PREV if !self.touch => {
                        focus = (focus + can.len() - 1) % can.len();
                        break None;
                    }
                    DSN_EV_CONFIRM => break Some(can[if self.touch { 0 } else { focus }].0),
                    DSN_EV_TAP => {
                        if let Some(i) = (0..can.len()).find(|&i| place(i).has(ev_x(event), ev_y(event))) {
                            break Some(can[i].0);
                        }
                    }
                    _ => {}
                }
            };
            match chosen {
                Some(Do::GoOn) => match item {
                    Item::Book(at) => self.open(&self.lib.books[*at].path.clone(), None),
                    _ => self.go_on(item),
                },
                Some(Do::List) => {
                    dsn_back_button(0, 0, 0, 0);
                    return self.series(item);
                }
                Some(Do::Mark(read)) => match self.files_of(item) {
                    Some(mut list) => {
                        let all = 0..list.rows.len();
                        self.mark_list(&mut list, all, read);
                    }
                    None => return,
                },
                None => {}
            }
            // A folder found empty is no longer on the shelf, and all others moved up.
            if let Item::Manga(at) = item
                && self.lib.manga.len() <= *at
            {
                return;
            }
        }
    }

    fn draw_about(&self, item: &Item, y: i32, about: &str, percent: usize, files: usize, read: usize) {
        let name = self.lib.name(item);
        let face = self.face(item);
        self.art(GUTTER + 1, y, &face, name);
        let x = GUTTER + COVER_W + GAP;
        let w = self.w - x - GUTTER;
        let mut at = y;
        let mut put = |s: &str, font: i32, line: i32, most: i32, flags: i32| {
            if !s.is_empty() {
                let lines = lines_of(s, w, font, most);
                text(rect(x, at, w, lines * line), s, font, DSN_ALIGN_LEFT, lines, flags);
                at += lines * line + 4;
            }
        };
        put(name, DSN_FONT_BODY, self.body, 3, DSN_TEXT_BOLD);
        put(self.lib.author(item), DSN_FONT_SMALL, self.small, 1, 0);
        if let Item::Book(at) = item {
            let meta = &self.lib.books[*at].meta;
            if !meta.series.is_empty() {
                put(&(meta.series.clone() + " " + &meta.index), DSN_FONT_SMALL, self.small, 1, 0);
            }
        }
        let grouped = matches!(item, Item::Manga(at) if self.lib.manga[*at].grouped);
        let state = match item {
            Item::Book(_) if percent == 100 => String::from("Finished"),
            Item::Book(_) if percent == 0 => String::from("Not read yet"),
            Item::Book(_) => number(percent) + "% read",
            Item::Set(_) => number(read) + " of " + &number(files) + " volumes read",
            Item::Manga(_) => number(read) + " of " + &number(files) + if grouped { " files read" } else { " chapters read" },
        };
        put(&state, DSN_FONT_SMALL, self.small, 2, 0);
        let secs = match item {
            Item::Set(books) => books.iter().map(|&at| self.stats.time_on(&self.lib.books[at].path)).sum(),
            _ => self.stats.time_on(&face),
        };
        if secs > 0 {
            put(&(stats_screen::span(secs) + " of reading"), DSN_FONT_SMALL, self.small, 1, 0);
        }
        bar(rect(x, y + COVER_H - 14, w, 14), percent as i32);
        let (y, w) = (y + COVER_H + GAP, self.w - 2 * GUTTER);
        // What is left above the four buttons there are at most.
        let room = (self.h - y - 4 * (BUTTON_H + 8) - 8) / self.small;
        if room > 0 && !about.is_empty() {
            let lines = lines_of(about, w, DSN_FONT_SMALL, room);
            text(rect(GUTTER, y, w, lines * self.small), about, DSN_FONT_SMALL, DSN_ALIGN_LEFT, lines, 0);
        }
    }

    // ---- shared by these screens ----

    pub fn head(&self) -> i32 {
        (self.body + 20).max(48)
    }

    /// The back arrow, a title, and which page this is.
    pub fn top_bar(&self, title: &str, h: i32, page: usize, pages: usize) {
        let room = self.page_mark(h, page, pages);
        // Three strokes, a line of text tall.
        let (ax, mid) = (GUTTER + 4, h / 2);
        dsn_line(ax, mid, ax + 24, mid, 3, DSN_BLACK);
        dsn_line(ax, mid, ax + 10, mid - 10, 3, DSN_BLACK);
        dsn_line(ax, mid, ax + 10, mid + 10, 3, DSN_BLACK);
        text(rect(ax + 36, 0, room - ax - 36, h), title, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        dsn_line(0, h, self.w, h, 1, DSN_BLACK);
    }

    /// `2/5` at the right of the top bar, framed where a tap on it jumps. Returns where
    /// the room before it ends.
    fn page_mark(&self, h: i32, page: usize, pages: usize) -> i32 {
        if pages < 2 {
            return self.w - GUTTER;
        }
        let mark = number(page + 1) + "/" + &number(pages);
        let w = width(&mark, DSN_FONT_SMALL) + 20;
        let r = rect(self.w - GUTTER - w, 6, w, h - 12);
        if pages > 2 && self.touch {
            frame(r, 1, 8);
        }
        text(r, &mark, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        r.x - 12
    }
}

/// The number a chapter's or volume's label starts with: `Chapter 14 - Wounds` is `14`.
fn short_number(label: &str) -> Option<String> {
    let rest = label.trim_start_matches("Chapters ").trim_start_matches("Chapter ");
    let end = rest.bytes().position(|b| !(b.is_ascii_digit() || b == b'.')).unwrap_or(rest.len());
    let number = rest[..end].trim_end_matches('.');
    (!number.is_empty() && number.len() <= 5).then(|| number.into())
}
