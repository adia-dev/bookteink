//! Reading time by day and title, out of the log CrossPoint keeps of every session:
//! `/.crosspoint/reading_sessions.jsonl`, one JSON object a line, only ever added to.
//! What was read of it is kept as totals, so each start reads only what is new.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{file_name, folder_of, is_manga, seal, series_of, sort_by, sum, unseal};

pub const LOG: &str = "/.crosspoint/reading_sessions.jsonl";
/// So much of the log before `read_to` is looked at again, to notice another log.
pub const MARK: usize = 64;
/// CrossPoint writes lines of up to 512 bytes; longer ones are damage.
const LINE_MAX: usize = 4096;
const HEAD: &[u8; 4] = b"BKT1";
/// Where CrossPoint keeps the list of what was opened last.
pub const OPENED: &str = "/.crosspoint/recent.json";
const DAY: i64 = 86_400;

/// One title's reading on one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Days since 1970, where the reader was.
    pub day: u16,
    pub title: u16,
    pub secs: u32,
    /// Files read to the end.
    pub done: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    /// A manga folder, or a book's path. Empty when the log did not say.
    pub path: String,
    pub name: String,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Stats {
    pub entries: Vec<Entry>,
    pub titles: Vec<Title>,
    /// How far into the log this goes.
    pub read_to: u32,
    /// The sum of the `MARK` bytes before that.
    mark: u32,
}

/// One line of the log.
#[derive(Default)]
struct Session {
    start: i64,
    secs: i64,
    zone: i64,
    from: i64,
    to: i64,
    path: String,
    title: String,
}

impl Stats {
    /// Whether `before`, the bytes that end at `read_to`, are the ones read last time.
    pub fn continues(&self, before: &[u8]) -> bool {
        before.len() == MARK.min(self.read_to as usize) && sum(before) == self.mark
    }

    /// Takes in the next part of the log, from `read_to` on. Returns how much of it was
    /// used: all whole lines. `seen` is told each file read.
    pub fn take(&mut self, part: &[u8], mut seen: impl FnMut(&str)) -> usize {
        let mut used = 0;
        while let Some(len) = part[used..].iter().position(|&b| b == b'\n') {
            let line = &part[used..used + len];
            if let Some(session) = core::str::from_utf8(line).ok().and_then(read_line) {
                if session.path.starts_with('/') {
                    seen(&session.path);
                }
                self.add(&session);
            }
            used += len + 1;
        }
        if used == 0 && part.len() >= LINE_MAX {
            used = part.len(); // no line is so long: skip to the end of it
        }
        self.read_to += used as u32;
        used
    }

    /// Remembers the bytes that end at `read_to`.
    pub fn set_mark(&mut self, before: &[u8]) {
        self.mark = sum(before);
    }

    fn add(&mut self, s: &Session) {
        let (path, name) = match (s.path.as_str(), is_manga(file_name(&s.path))) {
            ("", _) => ("", s.title.as_str()),
            (path, true) if folder_of(path) != "/" => (folder_of(path), file_name(folder_of(path))),
            (path, _) if s.title.is_empty() => (path, crate::library::title_from(path)),
            (path, _) => (path, s.title.as_str()),
        };
        let known = |t: &Title| if path.is_empty() { t.path.is_empty() && t.name == name } else { t.path == path };
        let title = match self.titles.iter().rposition(known) {
            Some(at) => at,
            None if self.titles.len() < u16::MAX as usize => {
                self.titles.push(Title { path: path.into(), name: name.into() });
                self.titles.len() - 1
            }
            None => return,
        } as u16;
        // A session past midnight counts for both days.
        let (mut at, mut left) = (s.start + s.zone * 60, s.secs);
        while left > 0 {
            let day = at.div_euclid(DAY);
            let here = left.min((day + 1) * DAY - at);
            (at, left) = (at + here, left - here);
            let done = (left == 0 && s.to >= 10_000 && s.from < 10_000) as u16;
            let Ok(day) = u16::try_from(day) else { return };
            // The log is in order, so it is among the last ones.
            match self.entries.iter_mut().rev().take(64).find(|e| e.day == day && e.title == title) {
                Some(e) => (e.secs, e.done) = (e.secs.saturating_add(here as u32), e.done.saturating_add(done)),
                None => self.entries.push(Entry { day, title, secs: here as u32, done }),
            }
        }
    }

    /// Adds all of another's days.
    pub fn absorb(&mut self, other: &Stats) {
        let mut at = Vec::with_capacity(other.titles.len());
        for t in &other.titles {
            let t = Title { path: series_of(&t.path).into(), name: if series_of(&t.path) == t.path { &t.name } else { file_name(series_of(&t.path)) }.into() };
            let same = |o: &Title| o.path == t.path && (!t.path.is_empty() || o.name == t.name);
            at.push(self.titles.iter().position(same).unwrap_or_else(|| {
                self.titles.push(t);
                self.titles.len() - 1
            }));
        }
        for e in &other.entries {
            if let Ok(title) = u16::try_from(at[e.title as usize]) {
                self.entries.push(Entry { title, ..e.clone() });
            }
        }
    }

    /// The same days, with what was read in `Panels` folders added to their series.
    pub fn joined(self) -> Stats {
        if self.titles.iter().all(|t| series_of(&t.path) == t.path) {
            return self;
        }
        let mut out = Stats { read_to: self.read_to, mark: self.mark, ..Stats::default() };
        out.absorb(&self);
        out
    }

    /// Seconds spent on a title, by its path.
    pub fn time_on(&self, path: &str) -> u32 {
        let Some(at) = self.titles.iter().position(|t| t.path == path) else { return 0 };
        self.entries.iter().filter(|e| e.title as usize == at).fold(0, |sum, e| sum.saturating_add(e.secs))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.entries.len() * 10 + self.titles.len() * 80);
        out.extend_from_slice(HEAD);
        for value in [self.read_to, self.mark, self.entries.len() as u32, self.titles.len() as u32] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for e in &self.entries {
            out.extend_from_slice(&e.day.to_le_bytes());
            out.extend_from_slice(&e.title.to_le_bytes());
            out.extend_from_slice(&e.secs.to_le_bytes());
            out.extend_from_slice(&e.done.to_le_bytes());
        }
        for t in &self.titles {
            for text in [&t.path, &t.name] {
                out.extend_from_slice(&(text.len() as u16).to_le_bytes());
                out.extend_from_slice(text.as_bytes());
            }
        }
        out.extend_from_slice(&sum(&out).to_le_bytes());
        out
    }

    /// None when it is not whole: the log is then read again from its start.
    pub fn from_bytes(data: &[u8]) -> Option<Stats> {
        let (body, sum_then) = data.split_last_chunk::<4>()?;
        if sum(body) != u32::from_le_bytes(*sum_then) {
            return None;
        }
        let mut rest = body.strip_prefix(HEAD)?;
        let mut next = |n: usize| {
            let (head, tail) = rest.split_at_checked(n)?;
            rest = tail;
            Some(head)
        };
        let short = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        let long = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let (read_to, mark, entries, titles) = (long(next(4)?), long(next(4)?), long(next(4)?), long(next(4)?));
        let entries: Vec<Entry> = next((entries as usize).checked_mul(10)?)?
            .chunks_exact(10)
            .map(|c| Entry { day: short(c), title: short(&c[2..]), secs: long(&c[4..]), done: short(&c[8..]) })
            .collect();
        let mut text = || {
            let len = short(next(2)?) as usize;
            core::str::from_utf8(next(len)?).ok().map(String::from)
        };
        let titles: Vec<Title> = (0..titles).map(|_| Some(Title { path: text()?, name: text()? })).collect::<Option<_>>()?;
        entries.iter().all(|e| (e.title as usize) < titles.len()).then_some(Stats { entries, titles, read_to, mark })
    }

    // ---- what the screens show ----

    /// Seconds read from day `first` to day `last`.
    pub fn time(&self, first: u16, last: u16) -> u32 {
        self.entries.iter().filter(|e| (first..=last).contains(&e.day)).fold(0, |sum, e| sum.saturating_add(e.secs))
    }

    /// Each title read from `first` to `last`: which, seconds, files finished. Most first.
    pub fn titles_read(&self, first: u16, last: u16) -> Vec<(usize, u32, u32)> {
        let mut all: Vec<(usize, u32, u32)> = (0..self.titles.len()).map(|at| (at, 0, 0)).collect();
        for e in self.entries.iter().filter(|e| (first..=last).contains(&e.day)) {
            let t = &mut all[e.title as usize];
            (t.1, t.2) = (t.1.saturating_add(e.secs), t.2 + e.done as u32);
        }
        all.retain(|t| t.1 > 0);
        sort_by(&mut all, |a, b| b.1.cmp(&a.1));
        all
    }

    /// Days in a row with any reading: up to `today`, and the most there were. A day that
    /// is not over does not break it.
    pub fn streaks(&self, today: u16) -> (u16, u16) {
        let days = self.days(today);
        let (mut best, mut row, mut last) = (0, 0, None);
        for day in days {
            row = if last == Some(day.wrapping_sub(1)) { row + 1 } else { 1 };
            best = best.max(row);
            last = Some(day);
        }
        let now = last.is_some_and(|last| last >= today.saturating_sub(1));
        (if now { row } else { 0 }, best)
    }

    /// The days with any reading.
    pub fn days(&self, today: u16) -> Vec<u16> {
        let mut days: Vec<u16> = self.entries.iter().map(|e| e.day).filter(|&d| d <= today).collect();
        if !days.is_sorted() {
            sort_by(&mut days, |a, b| a.cmp(b));
        }
        days.dedup();
        days
    }
}

// ---- the log's lines ----

fn read_line(line: &str) -> Option<Session> {
    let mut s = Session::default();
    let mut json = Json(line.trim().strip_prefix('{')?);
    loop {
        let key = json.name()?;
        json.sign(':')?;
        match key {
            "start" => s.start = json.number()?,
            "secs" => s.secs = json.number()?,
            "tz" => s.zone = json.number()?,
            "from" => s.from = json.number()?,
            "to" => s.to = json.number()?,
            "path" => s.path = json.text()?,
            "title" => s.title = json.text()?,
            _ => json.skip()?,
        }
        if json.sign(',').is_none() {
            json.sign('}')?;
            break;
        }
    }
    // What CrossPoint itself takes for a session: after 2000, at most a week long.
    // A line feed in a name would break up the lines it is kept and shown in.
    if s.title.bytes().chain(s.path.bytes()).any(|b| b < b' ') {
        return None;
    }
    let fits = json.0.is_empty() && s.start >= 946_684_800 && (1..=7 * DAY).contains(&s.secs) && s.zone.abs() <= 14 * 60;
    (fits && !(s.path.is_empty() && s.title.is_empty())).then_some(s)
}

/// A file CrossPoint lists as opened lately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub path: String,
    pub title: String,
    pub author: String,
}

/// CrossPoint's own list of them, newest first: `{"books":[{"path":"…",…},…]}`. None when
/// it is not that.
pub fn read_opened(text: &str) -> Option<Vec<Opened>> {
    let mut json = Json(text.trim());
    json.sign('{')?;
    if json.name()? != "books" {
        return None;
    }
    json.sign(':')?;
    json.sign('[')?;
    let mut out = Vec::new();
    while json.sign(']').is_none() {
        if !out.is_empty() {
            json.sign(',')?;
        }
        json.sign('{')?;
        let mut one = Opened { path: String::new(), title: String::new(), author: String::new() };
        loop {
            let key = json.name()?;
            json.sign(':')?;
            match key {
                "path" => one.path = json.text()?,
                "title" => one.title = json.text()?,
                "author" => one.author = json.text()?,
                _ => json.skip()?,
            }
            if json.sign(',').is_none() {
                json.sign('}')?;
                break;
            }
        }
        out.push(one);
    }
    json.sign('}')?;
    out.retain(|o| o.path.starts_with('/'));
    Some(out)
}

/// How many of the files opened last have to be asked for anew, when `before` are those
/// known, newest first: all up to the one that was the last then, and any that moved up.
pub fn news(now: &[Opened], before: &[Heard]) -> usize {
    let place = |o: &Opened| before.iter().position(|b| b.path == o.path);
    let mut least = usize::MAX;
    for (at, one) in now.iter().enumerate().rev() {
        match place(one) {
            Some(was) if was > 0 && was < least => least = was,
            _ => return at + 1,
        }
    }
    0
}

/// What CrossPoint said of a file it listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub path: String,
    pub percent: i32,
    /// The same, or that of the chapter's other version when it got further.
    pub most: i32,
}

pub fn write_heard(list: &[Heard]) -> String {
    let mut out = String::new();
    for h in list {
        out.push_str(&h.path);
        for value in [h.percent, h.most] {
            out.push('\t');
            crate::push_number(&mut out, (value + 1).max(0) as u32);
        }
        out.push('\n');
    }
    seal(HEARD, &out)
}

pub fn read_heard(data: &[u8]) -> Vec<Heard> {
    let line = |line: &str| {
        let mut fields = line.split('\t');
        let path = String::from(fields.next()?);
        let mut value = || Some(fields.next()?.parse::<i32>().ok()? - 1);
        Some(Heard { path, percent: value()?, most: value()? })
    };
    unseal(HEARD, data).unwrap_or_default().lines().filter_map(line).collect()
}

const HEARD: &str = "heard 1";

/// What is left of a line. Its values are flat: text, numbers and words.
struct Json<'a>(&'a str);

impl<'a> Json<'a> {
    fn name(&mut self) -> Option<&'a str> {
        let rest = self.0.strip_prefix('"')?;
        let end = rest.bytes().position(|b| b == b'"')?;
        self.0 = &rest[end + 1..];
        Some(&rest[..end])
    }

    fn sign(&mut self, sign: char) -> Option<()> {
        // CrossPoint writes no spaces, so there is rarely anything to trim.
        self.0 = self.0.trim_start_matches(' ').strip_prefix(sign)?.trim_start_matches(' ');
        Some(())
    }

    fn number(&mut self) -> Option<i64> {
        let end = self.0.bytes().position(|c| !(c.is_ascii_digit() || c == b'-')).unwrap_or(self.0.len());
        let (number, rest) = self.0.split_at(end);
        self.0 = rest;
        number.parse().ok()
    }

    fn text(&mut self) -> Option<String> {
        let mut out = String::new();
        let mut rest = self.0.trim_start().strip_prefix('"')?;
        loop {
            let at = rest.bytes().position(|b| b == b'"' || b == b'\\')?;
            out.push_str(&rest[..at]);
            let quote = rest[at..].starts_with('"');
            rest = &rest[at + 1..];
            if quote {
                self.0 = rest;
                return Some(out);
            }
            let sign = rest.chars().next()?;
            rest = &rest[sign.len_utf8()..];
            out.push(match sign {
                '"' | '\\' | '/' => sign,
                'b' | 'f' | 'n' | 'r' | 't' => ' ',
                'u' => {
                    let code = u32::from_str_radix(rest.get(..4)?, 16).ok()?;
                    rest = &rest[4..];
                    char::from_u32(code).filter(|c| !c.is_control()).unwrap_or(' ')
                }
                _ => return None,
            });
        }
    }

    fn skip(&mut self) -> Option<()> {
        if let Some(rest) = self.0.strip_prefix('"') {
            let at = rest.bytes().position(|b| b == b'"' || b == b'\\')?;
            if rest.as_bytes()[at] == b'"' {
                self.0 = &rest[at + 1..];
                return Some(());
            }
            return self.text().map(|_| ());
        }
        let end = self.0.bytes().position(|b| b == b',' || b == b'}')?;
        let plain = !self.0[..end].contains(['{', '[', '"']);
        self.0 = &self.0[end..];
        plain.then_some(())
    }
}

// ---- days ----

/// Days since 1970 of a date.
pub fn day_of(year: i32, month: i32, day: i32) -> i32 {
    // Years from March, so that a leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + day - 719_469
}

/// Year, month and day.
pub fn date_of(day: i32) -> (i32, i32, i32) {
    let mut year = 1970 + day.div_euclid(366);
    while day_of(year + 1, 1, 1) <= day {
        year += 1;
    }
    let mut month = 12;
    while day_of(year, month, 1) > day {
        month -= 1;
    }
    (year, month, day - day_of(year, month, 1) + 1)
}

/// 0 for Monday.
pub fn weekday(day: i32) -> i32 {
    (day + 3).rem_euclid(7)
}

pub fn next_month(year: i32, month: i32, step: i32) -> (i32, i32) {
    let at = year * 12 + month - 1 + step;
    (at.div_euclid(12), at.rem_euclid(12) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_798_545_600; // 29 December 2026, 12:00
    const TODAY: u16 = 20_816;

    fn line(path: &str, title: &str, start: i64, secs: i64, zone: i64, to: i64) -> String {
        format!("{{\"doc\":\"0123\",\"start\":{start},\"secs\":{secs},\"tz\":{zone},\"from\":100,\"to\":{to},\"title\":\"{title}\",\"path\":\"{path}\",\"clk\":1}}\n")
    }

    fn stats(log: &str) -> (Stats, Vec<String>) {
        let (mut s, mut seen) = (Stats::default(), vec![]);
        assert_eq!(s.take(log.as_bytes(), |p| seen.push(p.into())), log.rfind('\n').map_or(0, |at| at + 1));
        (s, seen)
    }

    #[test]
    fn opened_lately() {
        let text = r#"{"books":[{"path":"/a/b \"1\".xtch","title":"B 1","author":"","coverBmpPath":""},{"path":"/c.epub","title":"C","author":"Ann","x":3}]}"#;
        let list = read_opened(text).unwrap();
        assert_eq!((list.len(), list[0].path.as_str(), list[1].author.as_str()), (2, "/a/b \"1\".xtch", "Ann"));
        assert_eq!(read_opened(r#"{"books":[]}"#), Some(vec![]));
        for cut in 0..text.len() {
            assert_eq!(read_opened(&text[..cut]), None);
        }
    }

    #[test]
    fn only_what_was_opened_since_is_asked_for() {
        let opened = |paths: &str| paths.split(' ').map(|p| Opened { path: p.into(), title: String::new(), author: String::new() }).collect::<Vec<_>>();
        let heard = |paths: &str| paths.split(' ').map(|p| Heard { path: p.into(), percent: -1, most: 7 }).collect::<Vec<_>>();
        let cases =
            [("a b c", "a b c", 1), ("x a b c", "a b c", 2), ("b a c", "a b c", 2), ("b c a", "a b c", 3), ("x y", "a b", 2), ("a c", "a b c", 1), ("a c b", "a b c", 2)];
        for (now, before, asked) in cases {
            assert_eq!(news(&opened(now), &heard(before)), asked, "{now}");
        }
        assert_eq!((news(&opened("a b"), &[]), news(&[], &heard("a"))), (2, 0));
        let list = heard("/a /b");
        assert_eq!(read_heard(write_heard(&list).as_bytes()), list);
        assert_eq!(read_heard(b""), []);
    }

    #[test]
    fn dates() {
        assert_eq!((day_of(1970, 1, 1), day_of(2000, 3, 1), day_of(2026, 12, 29)), (0, 11_017, TODAY as i32));
        assert_eq!(NOON / DAY, TODAY as i64);
        for day in 0..60_000 {
            let (y, m, d) = date_of(day);
            assert_eq!(day_of(y, m, d), day);
            assert!((1..=12).contains(&m) && (1..=31).contains(&d));
        }
        assert_eq!((date_of(day_of(2028, 2, 29)), date_of(day_of(2028, 2, 28) + 2)), ((2028, 2, 29), (2028, 3, 1)));
        assert_eq!((weekday(0), weekday(TODAY as i32)), (3, 1)); // a Thursday, a Tuesday
        assert_eq!((next_month(2026, 12, 1), next_month(2026, 1, -1), next_month(2026, 5, 0)), ((2027, 1), (2025, 12), (2026, 5)));
    }

    #[test]
    fn days_and_titles() {
        let log = line("/Mangas/Fox/Fox 001.xtch", "Fox 001", NOON, 600, 0, 10_000)
            + &line("/Mangas/Fox/Fox 002.xtch", "Fox 002", NOON + 900, 300, 0, 4000)
            + &line("/b/x.epub", "A \\\"B\\\" \\u00e9\\\\", NOON + 2000, 1200, 0, 900)
            + &line("/b/x.epub", "A", NOON - DAY, 60, 0, 900)
            + &line("/loose.xtch", "", NOON - 3 * DAY, 60, 0, 900);
        let (s, seen) = stats(&log);
        assert_eq!(seen.len(), 5);
        assert_eq!((s.time(TODAY, TODAY), s.time(0, u16::MAX)), (2100, 2220));
        let names: Vec<_> = s.titles.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Fox", "A \"B\" é\\", "loose"]);
        assert_eq!(s.titles_read(TODAY, TODAY), [(1, 1200, 0), (0, 900, 1)]);
        assert_eq!((s.streaks(TODAY), s.streaks(TODAY + 1), s.streaks(TODAY + 2), s.days(TODAY).len()), ((2, 2), (2, 2), (0, 2), 3));
        assert_eq!(s.streaks(TODAY - 1), (1, 1)); // what is ahead of the clock does not count
        assert_eq!(Stats::default().streaks(TODAY), (0, 0));
    }

    #[test]
    fn read_in_two_places() {
        let entry = |title, secs| Entry { day: 5, title, secs, done: 0 };
        let title = |path: &str| Title { path: path.into(), name: file_name(path).into() };
        let s = Stats { entries: vec![entry(0, 10), entry(1, 5)], titles: vec![title("/m/Fox/Panels"), title("/m/Fox")], read_to: 9, mark: 3 }.joined();
        assert_eq!((s.titles.len(), s.titles[0].name.as_str(), s.time_on("/m/Fox"), s.time_on("/x"), s.read_to, s.mark), (1, "Fox", 15, 0, 9, 3));
        let mut more = s.clone();
        more.absorb(&Stats { entries: vec![entry(0, 7), entry(1, 1)], titles: vec![title("/new"), title("/m/Fox")], ..Stats::default() });
        assert_eq!((more.time_on("/m/Fox"), more.time_on("/new"), more.titles_read(5, 5).len()), (16, 7, 2));
        assert_eq!(stats(&line("/m/Fox/Panels/Fox 001.xtch", "x", NOON, 60, 0, 0)).0.titles[0].path, "/m/Fox");
    }

    #[test]
    fn midnight_and_time_zones() {
        let midnight = NOON + DAY / 2;
        let (s, _) = stats(&line("/a.epub", "A", midnight - 60, 100, 0, 10_000));
        assert_eq!((s.time(TODAY, TODAY), s.time(TODAY + 1, TODAY + 1)), (60, 40));
        assert_eq!(s.entries.iter().map(|e| e.done).collect::<Vec<_>>(), [0, 1]);
        // The same moment is another day further east, or west.
        assert_eq!(stats(&line("/a.epub", "A", midnight - 60, 50, 60, 0)).0.entries[0].day, TODAY + 1);
        assert_eq!(stats(&line("/a.epub", "A", midnight + 60, 50, -60, 0)).0.entries[0].day, TODAY);
        let (s, _) = stats(&line("/a.epub", "A", NOON, 3 * DAY, 0, 0));
        assert_eq!(s.days(u16::MAX).len(), 4);
    }

    #[test]
    fn damaged_lines() {
        let good = line("/a.epub", "A", NOON, 100, 0, 0);
        for bad in ["", "{", "{}", "null", "{\"start\":1}", "{\"start\":\"x\",\"secs\":5}", "[1,2]", "\u{fffd}é{\"", "{\"title\":\"\\", "{\"title\":\"\\u12"] {
            let (s, _) = stats(&(good.clone() + bad + "\n" + &good));
            assert_eq!(s.time(0, u16::MAX), 200, "{bad}");
        }
        for (secs, zone, start) in [(0, 0, NOON), (-5, 0, NOON), (8 * DAY, 0, NOON), (5, 9999, NOON), (5, 0, 5)] {
            assert!(stats(&line("/a.epub", "A", start, secs, zone, 0)).0.entries.is_empty());
        }
        for at in 0..good.len() - 1 {
            for byte in [b' ', b'"', b'\\', b'{', 0xff] {
                let mut bad = good.clone().into_bytes();
                bad[at] = byte;
                Stats::default().take(&bad, |_| {});
            }
            // Cut short by a power cut, then the next line: only the cut one is lost.
            assert!(stats(&(good[..at].to_string() + "\n" + &good)).0.time(0, u16::MAX) == 100);
        }
        let mut s = Stats::default();
        assert_eq!(s.take(&good.as_bytes()[..50], |_| {}), 0); // not finished yet
        assert_eq!(s.take(&vec![b'x'; LINE_MAX], |_| {}), LINE_MAX);
    }

    #[test]
    fn goes_on_where_it_was() {
        let log = line("/a.epub", "A", NOON, 100, 0, 0);
        let (mut s, _) = stats(&log);
        s.set_mark(&log.as_bytes()[log.len() - MARK..]);
        let data = s.to_bytes();
        for end in 0..data.len() {
            assert_eq!(Stats::from_bytes(&data[..end]), None);
        }
        let again = Stats::from_bytes(&data).unwrap();
        assert_eq!(again, s);
        assert!(again.continues(&log.as_bytes()[log.len() - MARK..]));
        assert!(!again.continues(&log.as_bytes()[..MARK]) && !again.continues(b""));
        assert_eq!(Stats::from_bytes(&Stats::default().to_bytes()), Some(Stats::default()));
        assert!(Stats::default().continues(b""));
    }
}
