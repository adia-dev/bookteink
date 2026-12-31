//! The reading stats: a calendar, weeks and months, and the titles read most.

use super::*;
use shelf::stats::{date_of, day_of, next_month, weekday};

pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const PARTS: [&str; 3] = ["Calendar", "Trend", "Titles"];
const GOALS: [u32; 8] = [0, 10, 15, 20, 30, 45, 60, 90];

/// What can be tapped.
#[derive(Clone, Copy)]
enum Hit {
    Part(usize),
    Goal,
    Month(i32),
    Day(i32),
}

/// `25m`, `3h 05m`, `120h`.
pub fn span(secs: u32) -> String {
    let (hours, minutes) = (secs / 3600, secs / 60 % 60);
    match (hours, minutes) {
        (0, 0) if secs > 0 => String::from("<1m"),
        (0, _) => number(minutes as usize) + "m",
        (100.., _) => number(hours as usize) + "h",
        _ => number(hours as usize) + if minutes < 10 { "h 0" } else { "h " } + &number(minutes as usize) + "m",
    }
}

pub fn plural(count: usize, one: &str, more: &str) -> String {
    number(count) + " " + if count == 1 { one } else { more }
}

/// Today where the reader is; None while its clock is not set.
pub fn today() -> Option<i32> {
    now().map(|(_, day)| day)
}

/// The hour and minute there, and the day.
pub fn now() -> Option<([u8; 2], i32)> {
    let mut t = [0; 8];
    let year = |t: &[u8; 8]| u16::from_le_bytes([t[0], t[1]]) as i32;
    (dsn_clock(&mut t) >= 0 && year(&t) >= 2025).then(|| ([t[4], t[5]], day_of(year(&t), t[2] as i32, t[3] as i32)))
}

/// Which day, month and part are shown.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    part: usize,
    month: (i32, i32),
    day: i32,
    page: usize,
}

impl Shelf {
    pub fn time(&self, first: i32, last: i32) -> u32 {
        if last < 0 { 0 } else { self.stats.time(first.max(0) as u16, last as u16) }
    }

    /// Today's reading in a few words for the home screen, as long as `w` allows.
    pub fn stats_line(&self, w: i32) -> Option<String> {
        let today = today().filter(|_| !self.stats.entries.is_empty())?;
        let secs = self.time(today, today);
        let (streak, _) = self.stats.streaks(today as u16);
        let days = number(streak as usize) + "-day streak";
        let time = match self.view.goal {
            0 => span(secs) + " today",
            goal => number(secs as usize / 60) + "/" + &number(goal as usize) + "m today",
        };
        let both = time.clone() + ", " + &days;
        let short = time.replace(" today", ", ") + &days;
        let lines = match (secs, streak) {
            (0, 0 | 1) if self.view.goal == 0 => return None,
            (0, 2..) => [both, days.clone(), days],
            (_, 2..) => [both, short, time],
            _ => [time.clone(), time.clone(), time],
        };
        lines.into_iter().find(|line| width(line, DSN_FONT_SMALL) + 4 <= w)
    }

    /// `part`: which of `PARTS` comes first.
    pub fn stats_screen(&mut self, part: usize) {
        let head = self.head();
        let clock = today();
        let Some(last) = clock.or_else(|| self.stats.entries.iter().map(|e| e.day as i32).max()) else {
            return self.nothing_read(head);
        };
        if self.stats.entries.is_empty() {
            return self.nothing_read(head);
        }
        let first = self.stats.entries.iter().map(|e| e.day as i32).min().unwrap_or(last).min(last);
        let titles = self.stats.titles_read(0, last as u16);
        let month_of = |day| {
            let (y, m, _) = date_of(day);
            (y, m)
        };
        let mut at = Place { part, month: month_of(last), day: last, page: 0 };
        let mut drawn = None;
        let mut spots = Vec::new();
        dsn_back_button(0, 0, self.w, head);
        loop {
            let per = self.titles_per_page(head);
            let pages = if at.part == 2 { titles.len().div_ceil(per).max(1) } else { 1 };
            if drawn != Some((at, self.view.goal)) {
                spots.clear();
                dsn_clear();
                self.top_bar("Reading Stats", head, at.page, pages);
                let top = self.draw_totals(head + 8, clock, last, &mut spots);
                let top = self.draw_parts(top, at.part, &mut spots);
                let area = rect(GUTTER, top, self.w - 2 * GUTTER, self.h - top - 6);
                match at.part {
                    0 => self.draw_month(area, &at, first, last, clock.is_some(), &mut spots),
                    1 => self.draw_trend(area, last),
                    _ => {
                        let shown = &titles[at.page * per..titles.len().min((at.page + 1) * per)];
                        let total = span(self.time(0, last)) + " on " + &plural(self.stats.days(last as u16).len(), "day", "days") + ", " + &plural(titles.len(), "title", "titles");
                        text(rect(area.x, area.y, area.w, self.small + 8), &total, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
                        self.draw_titles(rect(area.x, area.y + self.small + 8, area.w, area.h - self.small - 8), shown, titles[0].1);
                    }
                }
                dsn_refresh();
                drawn = Some((at, self.view.goal));
            }

            let event = dsn_wait_event();
            let mut step = 0;
            let mut hit = None;
            match ev_type(event) {
                DSN_EV_BACK => break,
                DSN_EV_SWIPE_UP | DSN_EV_SWIPE_LEFT | DSN_EV_NEXT => step = 1,
                DSN_EV_SWIPE_DOWN | DSN_EV_SWIPE_RIGHT | DSN_EV_PREV => step = -1,
                DSN_EV_CONFIRM => hit = Some(Hit::Part((at.part + 1) % PARTS.len())),
                DSN_EV_TAP => {
                    let (x, y) = (ev_x(event), ev_y(event));
                    let on = |r: &Rect| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
                    hit = spots.iter().find(|(r, _)| on(r)).map(|(_, hit)| *hit);
                }
                _ => {}
            }
            match hit {
                Some(Hit::Part(part)) => (at.part, at.page) = (part, 0),
                Some(Hit::Month(by)) => step = by,
                Some(Hit::Day(day)) => at.day = day,
                Some(Hit::Goal) => {
                    self.pick_goal(head);
                    dsn_back_button(0, 0, self.w, head);
                    drawn = None;
                }
                None => {}
            }
            if step != 0 && at.part == 0 {
                // An earlier month is an earlier page, whichever way it is turned to.
                let month = next_month(at.month.0, at.month.1, step);
                if (month_of(first)..=month_of(last)).contains(&month) {
                    let (from, to) = days_of(month);
                    at.month = month;
                    at.day = (from..=to.min(last)).rev().find(|&d| self.time(d, d) > 0).unwrap_or(from);
                }
            }
            if step != 0 && at.part == 2 {
                at.page = at.page.saturating_add_signed(step as isize).min(pages - 1);
            }
        }
        dsn_back_button(0, 0, 0, 0);
    }

    fn nothing_read(&self, head: i32) {
        dsn_clear();
        self.top_bar("Reading Stats", head, 0, 1);
        let message = if today().is_none() {
            "The reader's clock is not set. CrossPoint notes your reading only while it knows the time: connect to Wi-Fi once, then read a few pages."
        } else {
            "Nothing here yet. CrossPoint notes your reading by itself: read a few pages of a book or manga, then come back."
        };
        text(rect(2 * GUTTER, head, self.w - 4 * GUTTER, self.h - 2 * head), message, DSN_FONT_BODY, DSN_ALIGN_CENTER, 6, 0);
        dsn_back_button(0, 0, self.w, head);
        dsn_refresh();
        dsn_wait_event();
        dsn_back_button(0, 0, 0, 0);
    }

    fn pick_goal(&mut self, head: i32) {
        let labels: Vec<String> =
            GOALS.iter().map(|&m| if m == 0 { "No daily goal".into() } else { number(m as usize) + " minutes a day" }).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let ticked: Vec<bool> = GOALS.iter().map(|&m| m == self.view.goal).collect();
        let h = (self.small + 24).min((self.h - head - 8) / GOALS.len() as i32) * GOALS.len() as i32;
        let w = 280;
        if let Some(chosen) = self.pick(rect((self.w - w) / 2, head + (self.h - head - h) / 2, w, h), &labels, Some(&ticked)) {
            self.view.goal = GOALS[chosen];
            self.save_view();
        }
    }

    /// Today, this week and the streaks; then the goal. Returns where the next part starts.
    fn draw_totals(&self, y: i32, clock: Option<i32>, last: i32, spots: &mut Vec<(Rect, Hit)>) -> i32 {
        let (streak, best) = self.stats.streaks(last as u16);
        let known = |value: String| if clock.is_some() { value } else { String::from("-") };
        let secs = self.time(last, last);
        let tiles = [
            ("Today", known(span(secs))),
            ("This week", known(span(self.time(last - weekday(last), last)))),
            ("Streak", known(plural(streak as usize, "day", "days"))),
            ("Best", plural(best as usize, "day", "days")),
        ];
        let w = (self.w - 2 * GUTTER) / tiles.len() as i32;
        for (i, (label, value)) in tiles.iter().enumerate() {
            let x = GUTTER + i as i32 * w;
            text(rect(x, y, w, self.body), value, DSN_FONT_BODY, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
            text(rect(x, y + self.body, w, self.small), label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        }
        let y = y + self.body + self.small + 6;
        let row = rect(GUTTER, y, self.w - 2 * GUTTER, self.small + 14);
        let label = match self.view.goal {
            0 => String::from("Set a daily goal"),
            goal => String::from("Daily goal ") + &number(goal as usize) + "m",
        };
        let side = width(&label, DSN_FONT_SMALL) + 4;
        text(rect(row.x, row.y, side, row.h), &label, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
        if self.view.goal > 0 && clock.is_some() {
            bar(rect(row.x + side + 12, row.y + row.h / 2 - 7, row.w - side - 12, 14), (secs / 60 * 100 / self.view.goal).min(100) as i32);
        } else {
            chevron(rect(row.x + side, row.y, 24, row.h), true);
        }
        spots.push((row, Hit::Goal));
        row.y + row.h + 6
    }

    fn draw_parts(&self, y: i32, part: usize, spots: &mut Vec<(Rect, Hit)>) -> i32 {
        let all = rect(GUTTER, y, self.w - 2 * GUTTER, TAB_H);
        frame(all, 1, 0);
        let w = all.w / PARTS.len() as i32;
        for (i, label) in PARTS.iter().enumerate() {
            let r = rect(all.x + i as i32 * w, y, w, TAB_H);
            let here = i == part;
            if here {
                dsn_fill(r.x, r.y, r.w, r.h, DSN_BLACK);
            } else if i > 0 {
                dsn_line(r.x, y, r.x, y + TAB_H - 1, 1, DSN_BLACK);
            }
            text(r, label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD | if here { DSN_TEXT_INVERTED } else { 0 });
            spots.push((r, Hit::Part(i)));
        }
        y + TAB_H + 6
    }

    /// A month, each day darker the longer it was read, and what was read on one of them:
    /// below it, or beside it on a wide screen.
    fn draw_month(&self, area: Rect, at: &Place, first: i32, last: i32, clock: bool, spots: &mut Vec<(Rect, Hit)>) {
        let wide = area.w > area.h * 3 / 2;
        let (left, list) = if wide { (area.w / 2 - 10, 0) } else { (area.w, area.h * 3 / 10) };
        let (from, to) = days_of(at.month);
        let bar_h = self.small + 14;
        let title = String::from(MONTHS[at.month.1 as usize - 1]) + " " + &number(at.month.0 as usize) + ", " + &span(self.time(from, to.min(last)));
        text(rect(area.x + 48, area.y, left - 96, bar_h), &title, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, DSN_TEXT_BOLD);
        if from > first {
            let r = rect(area.x, area.y, 48, bar_h);
            chevron(r, false);
            spots.push((r, Hit::Month(-1)));
        }
        if to < last {
            let r = rect(area.x + left - 48, area.y, 48, bar_h);
            chevron(r, true);
            spots.push((r, Hit::Month(1)));
        }

        let days_y = area.y + bar_h;
        let w = left / 7;
        for (i, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
            text(rect(area.x + i as i32 * w, days_y, w, self.small), name, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        }
        let grid_y = days_y + self.small + 4;
        let h = ((area.y + area.h - list - grid_y) / 6).min(w);
        for day in from..=to {
            let slot = weekday(from) + day - from;
            let r = rect(area.x + slot % 7 * w, grid_y + slot / 7 * h, w, h);
            let secs = if day > last { 0 } else { self.time(day, day) };
            let bold = if clock && day == last { DSN_TEXT_BOLD } else { 0 };
            let inner = rect(r.x + 3, r.y + 2, r.w - 6, r.h - 4);
            // Text on a dotted grey reads badly, so the shade goes below the number.
            text(rect(r.x, inner.y, r.w, self.small), &number((day - from + 1) as usize), DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, bold);
            let shade = rect(inner.x + 5, inner.y + self.small, inner.w - 10, inner.h - self.small - 5);
            if secs > 0 && shade.h > 2 {
                let (some, plenty) = if self.view.goal > 0 { (self.view.goal * 30, self.view.goal * 60) } else { (15 * 60, 45 * 60) };
                let ink = if secs >= plenty { DSN_BLACK } else if secs >= some { DSN_DARK_GRAY } else { DSN_LIGHT_GRAY };
                dsn_fill(shade.x, shade.y, shade.w, shade.h, ink);
                frame(shade, 1, 0);
            }
            if day == at.day {
                frame(inner, 2, 6);
            }
            if day <= last {
                spots.push((r, Hit::Day(day)));
            }
        }

        let list = match wide {
            true => rect(area.x + left + 20, area.y, area.w - left - 20, area.h),
            false => rect(area.x, area.y + area.h - list, area.w, list),
        };
        if !wide {
            dsn_line(list.x, list.y, list.x + list.w, list.y, 1, DSN_LIGHT_GRAY);
        }
        let (_, month, day) = date_of(at.day);
        let time = self.time(at.day, at.day);
        let head = number(day as usize) + " " + MONTHS[month as usize - 1] + if time == 0 { ": nothing read" } else { ": " } + &if time == 0 { String::new() } else { span(time) };
        text(rect(list.x, list.y + 4, list.w, self.small + 4), &head, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        let read = if at.day < 0 { Vec::new() } else { self.stats.titles_read(at.day as u16, at.day as u16) };
        let row_h = self.small + 4;
        let rows = ((list.h - row_h - 6) / row_h).max(0) as usize;
        for (i, (title, secs, done)) in read.iter().take(rows).enumerate() {
            let y = list.y + 6 + (i as i32 + 1) * row_h;
            if i + 1 == rows && read.len() > rows {
                text(rect(list.x, y, list.w, row_h), &(String::from("and ") + &number(read.len() - i) + " more"), DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
                break;
            }
            let side = 96;
            text(rect(list.x + list.w - side, y, side, row_h), &span(*secs), DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
            let name = self.stats.titles[*title].name.clone() + &self.finished(*title, *done, true);
            text(rect(list.x, y, list.w - side - 8, row_h), &name, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
        }
    }

    /// What was read to the end of a title: chapters of manga, or the book itself.
    fn finished(&self, title: usize, done: u32, short: bool) -> String {
        let path = &self.stats.titles[title].path;
        let manga = !path.is_empty() && !is_book(file_name(path)) && !is_manga(file_name(path));
        match (done, manga, short) {
            (0, ..) => String::new(),
            (_, true, true) => String::from(", ") + &plural(done as usize, "chapter", "chapters"),
            (_, true, false) => plural(done as usize, "chapter finished", "chapters finished"),
            (_, false, true) => String::from(", finished"),
            (_, false, false) => String::from("Finished"),
        }
    }

    /// Twelve weeks, and twelve months.
    fn draw_trend(&self, area: Rect, last: i32) {
        let monday = last - weekday(last);
        let (year, month, _) = date_of(last);
        let mut weeks = Vec::new();
        let mut months = Vec::new();
        for back in (0..12).rev() {
            let from = monday - 7 * back;
            let (_, m, d) = date_of(from);
            // Every third has room for its date, every second month for its name.
            let label = if back % 3 == 2 { number(d as usize) + " " + &MONTHS[m as usize - 1][..3] } else { String::new() };
            weeks.push((label, self.time(from, (from + 6).min(last))));
            let of = next_month(year, month, -back);
            let (from, to) = days_of(of);
            let label = if back % 2 == 0 { &MONTHS[of.1 as usize - 1][..3] } else { "" };
            months.push((String::from(label), self.time(from, to.min(last))));
        }
        let h = area.h / 2;
        self.draw_bars(rect(area.x, area.y, area.w, h - 8), "Last 12 weeks", &weeks);
        self.draw_bars(rect(area.x, area.y + h, area.w, h - 8), "Last 12 months", &months);
    }

    fn draw_bars(&self, area: Rect, title: &str, bars: &[(String, u32)]) {
        let total: u32 = bars.iter().map(|b| b.1).sum();
        let most = bars.iter().map(|b| b.1).max().unwrap_or(0).max(1);
        let title = String::from(title) + ": " + &span(total);
        text(rect(area.x, area.y, area.w, self.small + 4), &title, DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
        let foot = area.y + area.h - self.small - 6;
        let room = foot - area.y - 2 * self.small - 10;
        let w = area.w / bars.len() as i32;
        for (i, (label, secs)) in bars.iter().enumerate() {
            let x = area.x + i as i32 * w;
            if *secs > 0 {
                let h = ((*secs as i64 * room as i64 / most as i64) as i32).max(3);
                dsn_fill(x + 5, foot - h, w - 10, h, DSN_BLACK);
                // Whole hours, or minutes: there is no room for both.
                let value = if *secs >= 3600 { number((*secs as usize + 1800) / 3600) + "h" } else { span(*secs) };
                text(rect(x - 6, foot - h - self.small - 2, w + 12, self.small), &value, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
            }
            // A week's date is wider than its bar.
            let side = width(label, DSN_FONT_SMALL).max(w) + 2;
            text(rect((x + (w - side) / 2).max(area.x), foot + 4, side, self.small), label, DSN_FONT_SMALL, DSN_ALIGN_CENTER, 1, 0);
        }
        dsn_line(area.x, foot, area.x + area.w, foot, 1, DSN_BLACK);
    }

    fn title_row(&self) -> i32 {
        self.body + self.small + 22
    }

    fn titles_per_page(&self, head: i32) -> usize {
        // As `draw_totals` and `draw_parts` add up, and the line above the titles.
        let top = head + 8 + self.body + self.small + 6 + self.small + 14 + 6 + TAB_H + 6 + self.small + 8;
        ((self.h - top - 6) / self.title_row()).max(1) as usize
    }

    fn draw_titles(&self, area: Rect, titles: &[(usize, u32, u32)], most: u32) {
        let row = self.title_row();
        for (i, (title, secs, done)) in titles.iter().enumerate() {
            let y = area.y + i as i32 * row;
            let side = 110;
            text(rect(area.x, y + 2, area.w - side - 8, self.body), &self.stats.titles[*title].name, DSN_FONT_BODY, DSN_ALIGN_LEFT, 1, DSN_TEXT_BOLD);
            text(rect(area.x + area.w - side, y + 2, side, self.body), &span(*secs), DSN_FONT_SMALL, DSN_ALIGN_RIGHT, 1, 0);
            text(rect(area.x, y + 2 + self.body, area.w / 2, self.small), &self.finished(*title, *done, false), DSN_FONT_SMALL, DSN_ALIGN_LEFT, 1, 0);
            bar(rect(area.x + area.w / 2, y + 2 + self.body + self.small / 2 - 5, area.w / 2, 10), (*secs as u64 * 100 / most.max(1) as u64) as i32);
            dsn_line(area.x, y + row - 6, area.x + area.w, y + row - 6, 1, DSN_LIGHT_GRAY);
        }
    }
}

/// First and last day of a month.
pub fn days_of((year, month): (i32, i32)) -> (i32, i32) {
    let next = next_month(year, month, 1);
    (day_of(year, month, 1), day_of(next.0, next.1, 1) - 1)
}
