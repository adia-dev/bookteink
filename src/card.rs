//! What the app keeps on the card, and what it learns from CrossPoint: progress, the log
//! of reading, covers. Each file opened costs the reader more than what is read of it, so
//! nearly all is in one file, and covers are sixteen to a file.

use super::*;
use shelf::epub::{self, Meta, ReadAt};
use shelf::kept::{self, COVER, COVERS, Kept, List, Marks, Slots};
use shelf::stats::{self, Heard, Stats};
use shelf::{chapter_of, folder_of};

/// All but the list of books, the covers and the last visit.
const KEPT: &str = "kept.bin";
const PARTS: usize = 8;
/// Room for most answers. A folder with more files in it than this holds is listed again.
const ROOM: usize = 32 * 1024;
/// The tab and page shown last, and what was opened from here.
const SESSION: &str = "session.txt";
/// Another copy of what was marked by hand: nothing else knows of it.
const MARKS: &str = "marks.bin";
/// The covers of so many new books are made at once when they are found; those of more,
/// when they are first shown.
const NEW_COVERS: usize = 12;
/// Of versions before 0.6. `read.bin` and `mine.bin`, reading that only the app itself
/// knew of, stay.
const EARLIER: [&str; 10] =
    ["progress.bin", "order.txt", "view.txt", "covers.bin", "stats.bin", "shelf.idx", "opened", "modes.bin", "recent.txt", "now"];

/// A file on the card.
pub struct OnCard<'a>(pub &'a str);

impl ReadAt for OnCard<'_> {
    fn read_at(&mut self, offset: u32, buf: &mut [u8]) -> usize {
        usize::try_from(dsn_fs_read_at(self.0.as_bytes(), offset, buf)).unwrap_or(0)
    }
}

/// What `KEPT` holds; None for what was damaged.
#[derive(Default)]
struct Known {
    marks: Option<Marks>,
    progress: Option<Progress>,
    order: Vec<String>,
    manga: Option<Vec<shelf::Series>>,
    stats: Option<Stats>,
    slots: Option<Slots>,
    blurb: String,
    heard: Vec<Heard>,
}

fn lines(data: &[u8]) -> Vec<String> {
    core::str::from_utf8(data).unwrap_or_default().lines().filter(|l| l.starts_with('/')).map(String::from).collect()
}

impl Known {
    fn read(data: &[u8]) -> Option<Known> {
        let [marks, progress, order, manga, stats, slots, blurb, heard] = kept::split::<PARTS>(data)?;
        Some(Known {
            marks: Marks::from_bytes(marks),
            progress: Progress::from_bytes(progress, false),
            order: lines(order),
            manga: shelf::read_index(manga),
            stats: Stats::from_bytes(stats),
            slots: Slots::from_bytes(slots),
            blurb: String::from_utf8_lossy(blurb).into_owned(),
            heard: stats::read_heard(heard),
        })
    }
}

impl Shelf {
    pub fn own(&self, name: &str) -> String {
        shelf::join(&self.home, name)
    }

    /// Makes the buffer this long. It starts empty: to clear it is work too.
    fn room(&mut self, len: usize) {
        if self.buf.len() < len {
            self.buf = Vec::new();
            self.buf = vec![0; len];
        }
    }

    fn read(&mut self, path: &str) -> Option<&[u8]> {
        self.room(LIST_MAX);
        let n = dsn_fs_read(path.as_bytes(), &mut self.buf);
        self.buf.get(..usize::try_from(n).ok()?)
    }

    /// The list of books; its blurbs, most of the file, stay where they are.
    fn read_books(&self) -> Vec<u8> {
        let path = self.own("books.idx");
        let mut data = vec![0; ROOM];
        let n = OnCard(&path).read_at(0, &mut data);
        data.truncate(n);
        match library::list_len(&data) {
            Some(len) if len <= n => data.truncate(len),
            _ if n < ROOM => {}
            _ => return self.read_all(&path),
        }
        data
    }

    /// A file of any length; empty when it is not there.
    fn read_all(&self, path: &str) -> Vec<u8> {
        let (mut data, mut had) = (vec![0; ROOM / 2], 0);
        loop {
            let n = OnCard(path).read_at(had as u32, &mut data[had..]);
            had += n;
            if had < data.len() {
                data.truncate(had);
                return data;
            }
            data.resize(4 * had, 0);
        }
    }

    pub fn list(&mut self, path: &str) -> Option<String> {
        self.room(ROOM);
        let mut n = dsn_fs_list(path.as_bytes(), &mut self.buf);
        if n == DSN_ERR_TOO_BIG {
            self.room(LIST_MAX);
            n = dsn_fs_list(path.as_bytes(), &mut self.buf);
        }
        let bytes = self.buf.get(..usize::try_from(n).ok()?)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }

    /// Kept for speed mostly, so a card that cannot be written to is no error.
    fn write(&self, name: &str, data: &[u8]) -> bool {
        dsn_fs_write(self.own(name).as_bytes(), data) >= 0
    }

    // ---- the start ----

    /// What the last visit left, and what was opened since. When that is a chapter of the
    /// series it was opened from here, its list: that needs nothing else, and comes back
    /// before all else is read.
    pub fn start(&mut self) -> Option<List> {
        let mut dir = [0; 256];
        let n = dsn_fs_app_dir(&mut dir);
        self.home = usize::try_from(n).ok().and_then(|n| dir.get(..n)).map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
        self.old = shelf::old_home(&self.home).unwrap_or_default();

        let mut list = None;
        let session = self.read_all(&self.own(SESSION));
        if let Some((view, opened, rows)) = kept::read_session(&session) {
            self.kept_view = view.into();
            if let Some(view) = View::read(view) {
                self.view = view;
            }
            (self.opened, list) = (opened.into(), rows);
        }
        self.latest = core::str::from_utf8(&self.read_all(stats::OPENED)).ok().and_then(stats::read_opened);

        // Whatever happens next, how far its chapters were read is not lost.
        self.left = list;
        let latest = self.latest.clone().filter(|_| !self.opened.is_empty())?;
        let mut list = self.left.clone()?;
        list.find(&latest.first()?.path)?;
        // Or later chapters: the reader offers the next one at the end of each.
        let since = latest.iter().position(|o| o.path == self.opened).unwrap_or(0) + 1;
        for one in latest.iter().take(since) {
            let Some(at) = list.find(&one.path) else { continue };
            if list.rows[at].marked {
                return None; // what counts then is not in the list
            }
            let mut percent = -1;
            for file in [list.file(at, false), list.file(at, true)].iter().take(1 + (list.rows[at].pages && list.rows[at].panels) as usize) {
                let said = dsn_book_progress(file.as_bytes());
                self.asked.push((file.clone(), said));
                percent = percent.max(said);
            }
            list.rows[at].percent = percent.clamp(0, 100) as u8;
        }
        self.opened.clear();
        // Only this once: the Home key starts the app again, and then it is the library's
        // turn. Written first, as nothing may come between a refresh and the wait for a tap.
        self.write(SESSION, kept::session(&self.kept_view, "", Some(&list)).as_bytes());
        Some(list)
    }

    /// Reads all the rest, if the start did without, and takes in what `list` knows.
    pub fn ready(&mut self, list: &List) {
        if !self.loaded {
            self.left = Some(list.clone());
            self.load();
        }
    }

    pub fn load(&mut self) {
        self.loaded = true;
        let path = self.own(KEPT);
        let data = self.read_all(&path);
        let known = Known::read(&data);
        let update = known.is_none() && dsn_fs_read_at(path.as_bytes(), 0, &mut [0]) < 0;
        let mut panels = Vec::new();
        let known = if update { self.earlier(&mut panels) } else { known.unwrap_or_default() };
        self.marks = known.marks.unwrap_or_else(|| self.marks_elsewhere());
        let no_stats = known.stats.is_none();
        self.stats = known.stats.unwrap_or_else(|| self.stats_elsewhere());
        self.slots = known.slots.unwrap_or_default();
        self.blurb = known.blurb;
        self.lib.order = known.order;
        let data = self.read_books();
        let mut books = library::read_books(&data);
        let mut resort = false;
        if let Some(old) = library::read_books_1(&data) {
            books = Some(old.into_iter().map(|(book, _)| book).collect());
            resort = true;
        }
        let long = no_stats || known.progress.is_none() || known.manga.is_none() || update;
        let (first_time, uncounted, whole) = (known.progress.is_none(), known.manga.is_none(), books.is_some() && known.manga.as_ref().is_some_and(|m| m.iter().all(|s| shelf::series_of(&s.path) == s.path)));
        self.progress = known.progress.unwrap_or_default();
        self.lib.manga = known.manga.unwrap_or_default();
        self.lib.books = books.unwrap_or_default();

        // Learned at quick starts, and not in there yet. What was marked since counts more.
        if let Some(list) = self.left.take() {
            for (i, row) in list.rows.iter().enumerate().filter(|(_, row)| row.percent > 0 && !row.marked) {
                let path = list.full(i);
                if row.percent > self.progress.get(&path) && !self.marks.has(&path) {
                    self.note(&path, row.percent as i32);
                }
            }
        }

        let lately = self.history();
        self.recents(&lately, known.heard);
        if !whole {
            self.rescan();
        } else if resort {
            self.lib.sort();
            self.save_books();
        }
        if update {
            self.count_panels(panels);
            if self.marks.raise(&mut self.progress) {
                for at in 0..self.lib.manga.len() {
                    let path = self.lib.manga[at].path.clone();
                    let files = shelf::chapters(&self.names(&path)).0;
                    let read = files.iter().filter(|c| self.progress.get(&shelf::join(&path, &c.file)) == 100).count();
                    self.lib.manga[at].read = read.min(u16::MAX as usize) as u16;
                }
            }
        }
        if first_time || uncounted {
            self.check_all(&lately);
        } else {
            self.look_up(&lately);
        }
        self.lib.arrange();
        self.catch_up();
        if update && whole {
            self.gather_covers();
        }
        self.dirty |= update;
        // What took long is kept at once. The rest waits until the first screen is there.
        if (long || !whole) && self.flush() && update {
            self.save_view();
            for name in EARLIER {
                dsn_fs_delete(self.own(name).as_bytes());
            }
        }
    }

    /// What versions before 0.6 kept, each in a file of its own; or before 0.3 beside the
    /// app, in the folder it had as Manga Shelf. That one is only ever read.
    fn earlier(&mut self, panels: &mut Vec<String>) -> Known {
        let moved = !self.old.is_empty() && self.read_all(&self.own("progress.bin")).is_empty();
        let find = |name: &str| {
            let own = self.read_all(&self.own(name));
            if own.is_empty() && moved { self.read_all(&shelf::join(&self.old, name)) } else { own }
        };
        let books = find("books.idx");
        let (progress, order, index) = (find("progress.bin"), find("order.txt"), find("shelf.idx"));
        let (stats, view) = (find("stats.bin"), find("view.txt"));
        if library::read_books_1(&books).is_some() && moved {
            self.write("books.idx", &books);
        }
        if let Some(view) = core::str::from_utf8(&view).ok().and_then(View::read_earlier) {
            self.view = view;
        }
        *panels = shelf::panels_in(&index);
        let mut seen: Vec<String> = Vec::new();
        if order.ends_with(b"\n") {
            for path in lines(&order).iter().map(|p| shelf::series_of(p)) {
                if !seen.iter().any(|p| p == path) {
                    seen.push(path.into());
                }
            }
        }
        // Without a sum in it, as up to 0.2, it is taken as it is.
        let progress = Progress::from_bytes(&progress, library::read_books(&books).is_none());
        let mine = self.stats_elsewhere();
        let stats = Stats::from_bytes(&stats).map(|s| {
            let mut s = s.joined();
            s.absorb(&mine);
            s
        });
        Known { progress, order: seen, manga: shelf::read_index(&index), stats, ..Known::default() }
    }

    /// The other copy of what was marked by hand, and what 0.4 and 0.5 knew of chapters
    /// read inside the app.
    fn marks_elsewhere(&mut self) -> Marks {
        let mut marks = Marks::from_bytes(&self.read_all(&self.own(MARKS))).unwrap_or_default();
        let _ = marks.take_places(&self.read_all(&self.own("read.bin"))) || marks.take_places(&self.read_all(&self.own("read.bak")));
        marks
    }

    /// Without CrossPoint's log: only the time chapters were read inside the app in 0.4 and 0.5.
    fn stats_elsewhere(&mut self) -> Stats {
        let mut stats = Stats::default();
        for name in ["mine.bin", "mine.bak"] {
            if let Some(mine) = Stats::from_bytes(&self.read_all(&self.own(name))) {
                stats.absorb(&mine);
                break;
            }
        }
        stats
    }

    /// The files in a series' folder, and those in its `Panels` folder as `Panels/name`.
    pub fn names(&mut self, path: &str) -> String {
        let mut names = self.list(path).unwrap_or_default();
        if let Some(folder) = shelf::panels_folder(path, &names).map(String::from) {
            let more = self.list(&shelf::join(path, &folder)).unwrap_or_default();
            for name in shelf::read_listing(&more).manga {
                names = names + "\n" + &folder + "/" + name;
            }
        }
        names
    }

    /// Chapters read as the versions in these `Panels` folders count as read.
    fn count_panels(&mut self, folders: Vec<String>) {
        for folder in folders {
            let listing = self.list(&folder).unwrap_or_default();
            for name in shelf::read_listing(&listing).manga {
                let path = shelf::join(&folder, name);
                self.learn(&path, self.ask(&path).0);
            }
        }
        if !self.marks.is_empty() {
            self.write(MARKS, &self.marks.to_bytes());
        }
    }

    /// What was opened last; none is added while the app runs. CrossPoint opens three files
    /// to tell how far a book was read, so it is asked only for those opened since the app
    /// last heard of them, and for those the log names.
    fn recents(&mut self, lately: &[String], mut before: Vec<Heard>) {
        let mut asked: Vec<Heard> = Vec::new();
        let latest = match self.latest.take() {
            Some(latest) => latest,
            None => {
                // Its list is not where it was. Then it is asked for with how far each was read.
                self.room(ROOM);
                let n = dsn_recents(&mut self.buf);
                let bytes = usize::try_from(n).ok().and_then(|n| self.buf.get(..n)).unwrap_or_default();
                let list = String::from_utf8_lossy(bytes).into_owned();
                before.clear();
                shelf::read_recents(&list)
                    .into_iter()
                    .map(|b| {
                        self.asked.push((b.path.into(), b.percent));
                        stats::Opened { path: b.path.into(), title: b.title.into(), author: b.author.into() }
                    })
                    .collect()
            }
        };
        let new = stats::news(&latest, &before);
        for (at, one) in latest.iter().enumerate() {
            let known = before.iter().find(|b| b.path == one.path).filter(|_| at >= new && !lately.contains(&one.path));
            asked.push(known.cloned().unwrap_or_else(|| {
                let percent = self.progress_of(&one.path);
                let other = self.other(&one.path).filter(|_| percent < 100);
                let most = other.map_or(-1, |file| self.progress_of(&file)).max(percent);
                Heard { path: one.path.clone(), percent, most }
            }));
        }
        let mut recents: Vec<Recent> = Vec::new();
        for (one, heard) in latest.into_iter().zip(&asked) {
            let path = chapter_of(&one.path).into_owned();
            if recents.iter().any(|r| r.path == path) {
                continue; // another version of it was opened later
            }
            let said = heard.most;
            // Of the version being read, also when another one was read to the end.
            let shown = self.marks.apply(&path, said);
            let percent = if shown == said { heard.percent } else { shown };
            let new = !before.contains(heard);
            recents.push(Recent { path, file: one.path, said, new, title: one.title, author: one.author, percent });
        }
        self.recents = recents;
        self.dirty |= asked != before;
        self.heard = asked;
    }

    /// How far CrossPoint says one file was read; -1 when it never was opened.
    fn progress_of(&self, file: &str) -> i32 {
        let known = self.asked.iter().find(|a| a.0 == file);
        known.map_or_else(|| dsn_book_progress(file.as_bytes()), |a| a.1)
    }

    /// The other version of a manga file: the chapter's own, or the one in `Panels`.
    fn other(&self, path: &str) -> Option<String> {
        if !is_manga(file_name(path)) {
            return None;
        }
        let chapter = chapter_of(path);
        if *chapter != *path {
            return Some(chapter.into_owned());
        }
        let s = self.lib.manga.iter().find(|s| !s.panels.is_empty() && s.path == folder_of(path))?;
        Some(shelf::join(&shelf::join(&s.path, &s.panels), file_name(path)))
    }

    /// How far CrossPoint says a file was read, in the version that got furthest, and how
    /// many versions of it were ever opened.
    fn ask(&self, path: &str) -> (i32, usize) {
        let one = self.progress_of(path);
        let two = self.other(path).map_or(-1, |file| self.progress_of(&file));
        (one.max(two), (one >= 0) as usize + (two >= 0) as usize)
    }

    /// Reads what CrossPoint has logged since last time. Returns the files read then.
    fn history(&mut self) -> Vec<String> {
        let mut seen = BTreeMap::new();
        let mut changed = false;
        // Most times there is little new. Nearly all of what was read before is not looked at.
        let mut room = if self.stats.read_to == 0 { LIST_MAX } else { ROOM / 2 };
        loop {
            // From a little before, to see that it is still the same log.
            let lead = stats::MARK.min(self.stats.read_to as usize);
            self.room(room);
            let n = OnCard(stats::LOG).read_at(self.stats.read_to - lead as u32, &mut self.buf);
            // Nothing there: the log is gone, and what is known stays, or it is a shorter one.
            self.logged = n > 0 || (lead > 0 && OnCard(stats::LOG).read_at(0, &mut self.buf[..1]) > 0);
            if !self.logged {
                break;
            }
            if !self.buf.get(..lead).is_some_and(|before| n >= lead && self.stats.continues(before)) {
                self.stats = self.stats_elsewhere();
                continue;
            }
            if n == self.buf.len() && room < LIST_MAX {
                room = LIST_MAX; // more than there was room for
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
        self.dirty |= changed;
        seen.into_keys().collect()
    }

    /// How far a file was read, as CrossPoint and the marks have it.
    fn far(&self, path: &str) -> i32 {
        self.marks.apply(path, self.ask(path).0)
    }

    /// Asks how far these files were read. The recent books come with that already, but
    /// they are only ten: a long evening of chapters is more.
    fn look_up(&mut self, files: &[String]) {
        for path in files {
            if !self.recents.iter().any(|r| *r.path == *chapter_of(path)) {
                self.learn(path, self.ask(path).0);
            }
        }
    }

    /// What was read before the app came, or before its list of series was lost. `lately`
    /// is what the log says was read.
    fn check_all(&mut self, lately: &[String]) {
        // CrossPoint makes a folder for each manga file it opens. Once as many files have
        // progress, no other can have any: on most cards that saves asking for thousands.
        let caches = self.list("/.crosspoint").map(|l| l.lines().filter(|n| n.starts_with("xtc_")).count());
        let limit = caches.filter(|&n| n > 0).unwrap_or(usize::MAX);
        let mut asked = BTreeMap::new();
        let mut opened = 0;
        let first: Vec<String> = self.recents.iter().map(|r| r.path.clone()).chain(lately.iter().map(|p| chapter_of(p).into_owned())).collect();
        for path in first {
            if !asked.contains_key(&path) {
                let (percent, versions) = self.ask(&path);
                self.learn(&path, percent);
                opened += if is_manga(file_name(&path)) { versions } else { 0 };
                asked.insert(path, ());
            }
        }
        let mut done = 0;
        let all: usize = self.lib.manga.iter().map(|s| s.files as usize).sum();
        for at in 0..self.lib.manga.len() {
            let path = self.lib.manga[at].path.clone();
            let files: Vec<String> = shelf::chapters(&self.names(&path)).0.iter().map(|c| shelf::join(&path, &c.file)).collect();
            if opened < limit && (done == 0 || done / 1000 != (done + files.len()) / 1000) {
                self.say(&(String::from("Checking what you have read… ") + &number(done) + "/" + &number(all)));
            }
            done += files.len();
            for file in files.iter().filter(|f| !asked.contains_key(f.as_str())) {
                let (percent, versions) = if opened < limit { self.ask(file) } else { (-1, 0) };
                self.progress.set(file, self.marks.apply(file, percent));
                opened += versions;
            }
            self.count(at, &files);
        }
    }

    /// Takes in what was read since last time.
    pub fn catch_up(&mut self) {
        for at in 0..self.recents.len() {
            if !self.recents[at].new {
                continue;
            }
            let (path, said) = (self.recents[at].path.clone(), self.recents[at].said);
            self.learn(&path, said);
        }
        if self.lib.read_lately(self.recents.iter().map(|b| b.path.as_str())) {
            self.dirty = true;
            if self.view.tab == Tab::Recent || self.view.tab == Tab::Home || self.view.sort == Sort::LastRead {
                self.view.page = 0; // what was just read is there now
            }
        }
        // What the book being read is about, behind its path.
        let book = self.recents.first().and_then(|r| self.lib.book(&r.path));
        let same = |b: &Book| self.blurb.split_once('\n').is_some_and(|(path, _)| path == b.path);
        if !book.is_none_or(same) {
            let book = book.cloned().unwrap_or_default();
            self.blurb = book.path.clone() + "\n" + &self.about_book(&book);
            self.dirty = true;
        }
    }

    pub fn about_book(&mut self, book: &Book) -> String {
        let mut text = vec![0; book.blurb.len().min(shelf::TEXT_MAX)];
        if text.is_empty() {
            return String::new();
        }
        let n = OnCard(&self.own("books.idx")).read_at(book.blurb.start, &mut text);
        if n < text.len() {
            self.write("books.idx", b""); // cut off: made again at the next start
        }
        String::from_utf8_lossy(&text[..n]).into_owned()
    }

    /// Takes in how far CrossPoint says that the chapter this is a version of was read, in
    /// any version.
    fn learn(&mut self, path: &str, theirs: i32) {
        let chapter = chapter_of(path);
        self.note(&chapter, self.marks.apply(&chapter, theirs));
    }

    /// Records one file's progress and keeps its series' count right.
    fn note(&mut self, path: &str, percent: i32) {
        let was = self.progress.set(path, percent);
        let now = self.progress.get(path);
        if (was == 100) != (now == 100)
            && is_manga(file_name(path))
            && let Some(s) = self.lib.manga.iter_mut().find(|s| s.path == folder_of(path))
        {
            s.read = if now == 100 { (s.read + 1).min(s.files) } else { s.read.saturating_sub(1) };
        }
        self.dirty |= was != now;
    }

    /// Shows these files as read, or as unread. CrossPoint still opens each where it was left.
    pub fn mark(&mut self, files: &[String], read: bool) {
        let percent = if read { 100 } else { 0 };
        for path in files {
            let shown = self.progress.get(path);
            if shown != percent {
                let theirs = self.marks.theirs(path, shown).unwrap_or_else(|| self.ask(path).0);
                self.marks.set(path, percent, theirs);
                self.note(path, percent as i32);
                for r in self.recents.iter_mut().filter(|r| r.path == *path) {
                    r.percent = percent as i32;
                }
            }
        }
        self.write(MARKS, &self.marks.to_bytes());
        self.dirty = true;
        self.flush();
    }

    /// Asks the firmware how far each file of a manga series was read. After that the
    /// recent books and the log keep it up to date.
    pub fn check(&mut self, at: usize, files: &[String]) {
        for path in files {
            self.progress.set(path, self.far(path));
        }
        self.count(at, files);
    }

    /// Counts a series' read files, going by what is known of each.
    pub fn count(&mut self, at: usize, files: &[String]) {
        let read = files.iter().filter(|path| self.progress.get(path) == 100).count().min(u16::MAX as usize) as u16;
        let s = &mut self.lib.manga[at];
        (s.files, s.read, s.checked) = (files.len().min(u16::MAX as usize) as u16, read, true);
        self.dirty = true;
    }

    // ---- writing ----

    /// Writes what changed, all in one go. Whether it is on the card.
    pub fn flush(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        self.dirty = false;
        let (order, index) = (self.lib.order.join("\n"), shelf::write_index(&self.lib.manga));
        let heard = stats::write_heard(&self.heard);
        let parts: [&[u8]; PARTS] = [
            &self.marks.to_bytes()[..],
            &self.progress.to_bytes(),
            order.as_bytes(),
            index.as_bytes(),
            &self.stats.to_bytes(),
            &self.slots.to_bytes(),
            self.blurb.as_bytes(),
            heard.as_bytes(),
        ];
        self.write(KEPT, &kept::join(&parts))
    }

    fn save_books(&mut self) {
        let data = library::write_books(&mut self.lib.books);
        self.write("books.idx", data.as_bytes());
    }

    /// When the app is left, or the tab or a setting changes; and only if it is not the same.
    pub fn save_view(&mut self) {
        let line = self.view.line();
        if line != self.kept_view {
            self.kept_view = line;
            self.write_view();
        }
    }

    /// Writes what changed. The list of the last visit goes last: it may know of chapters
    /// read that are nowhere else yet.
    pub fn keep(&mut self, view: bool) {
        self.flush();
        if view {
            self.save_view();
        }
        if self.back {
            self.write_view();
        }
    }

    pub fn write_view(&mut self) {
        self.write(SESSION, kept::session(&self.kept_view, "", None).as_bytes());
        self.back = false;
    }

    /// Opens a book. `list`: the one it was chosen from, to show it again at once.
    pub fn open(&mut self, path: &str, list: Option<&List>) {
        self.flush();
        let line = self.view.line();
        self.write(SESSION, kept::session(&line, path, list).as_bytes());
        dsn_open_book(path.as_bytes()); // ends the app, unless it is refused
        self.kept_view.clear();
        self.say("This could not be opened. Is it still on the card? Refresh, in the menu, looks again.\nTap to go back.");
        dsn_wait_event();
    }

    /// The series of the chapter or volume this app opened last, once, and only if
    /// nothing outside it was opened since.
    pub fn returning(&mut self) -> Option<Item> {
        let opened = core::mem::take(&mut self.opened);
        if opened.is_empty() {
            return None;
        }
        // Or a later chapter: the reader offers the next one at the end of each.
        let last = &self.recents.first()?.path;
        self.item_of(&opened).filter(|item| !matches!(item, Item::Book(_)) && self.item_of(last).as_ref() == Some(item))
    }

    /// The tile a folder of manga or a file is on.
    fn tile_of(&self, path: &str) -> Option<Item> {
        self.item_of(path).or_else(|| self.lib.manga.iter().position(|s| s.path == path).map(Item::Manga))
    }

    /// The tile that stands for a file.
    pub fn item_of(&self, path: &str) -> Option<Item> {
        if is_manga(file_name(path)) {
            return self.lib.manga.iter().position(|s| s.path == folder_of(path)).map(Item::Manga);
        }
        self.lib.set_of(path).or_else(|| self.lib.books.iter().position(|b| b.path == path).map(Item::Book))
    }

    // ---- looking through the card ----

    /// Looks through the whole card, but reads only books that are new or changed.
    pub fn rescan(&mut self) {
        self.say("Looking for books and manga on the card…");
        let old = core::mem::take(&mut self.lib.manga);
        let (mut manga, paths) = shelf::scan(|path| if path == self.home { None } else { self.list(path) });
        // Chapters made for panels since: some may be read already.
        let mut fresh = Vec::new();
        for s in &mut manga {
            let o = old.iter().find(|o| o.path == s.path);
            if !s.panels.is_empty() && o.is_none_or(|o| o.panels != s.panels) {
                fresh.push(shelf::join(&s.path, &s.panels));
            }
            if let Some(o) = o {
                (s.read, s.whole) = (o.read.min(s.files), o.whole);
                // Asked again when it opens: CrossPoint logs nothing while its clock is not set.
            }
        }
        self.lib.manga = manga;
        self.count_panels(fresh);

        let mut old = core::mem::take(&mut self.lib.books);
        let sizes: BTreeMap<&str, u32> = shelf::map_of(old.iter().map(|b| (b.path.as_str(), b.size)));
        let fresh = paths.iter().filter(|p| !sizes.contains_key(p.as_str())).count();
        let mut changed: Vec<Book> = Vec::new();
        for path in &paths {
            let same = sizes.get(path.as_str()).is_some_and(|&size| epub::same_size(&mut OnCard(path), size));
            if !same || !self.logged {
                self.progress.set(path, self.far(path));
            }
            if !same {
                self.say_step("Reading your books…", changed.len() + 1, fresh);
                changed.push(read_book(path));
                if let Some((at, _)) = self.slots.find(path) {
                    self.slots.set(at, Kept::Unknown);
                }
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
            self.blurb.clear();
        }
        library::by_name(&mut self.lib.manga, |s| (s.name(), &s.path));
        self.lib.arrange();
        self.gather_covers();
        self.dirty = true;
    }

    // ---- covers ----

    /// Puts the covers of all manga beside each other in a few files, and those of new
    /// books when they are few. What was read last comes first: the home screen shows that.
    fn gather_covers(&mut self) {
        let manga: Vec<String> = self.lib.manga.iter().map(|s| s.path.clone()).collect();
        let books: Vec<String> = self.lib.books.iter().map(|b| b.path.clone()).collect();
        let lately = self.recents.iter().map(|r| &r.path).chain(&self.lib.order);
        let lately: Vec<String> = lately.filter_map(|path| self.tile_of(path)).map(|item| self.face(&item)).collect();
        self.slots.keep(lately.iter().chain(&manga).chain(&books).map(String::as_str));
        let mut new = Vec::new();
        for path in books {
            if let Some((at, kept)) = self.slots.find(&path)
                && kept != Kept::There
            {
                self.slots.set(at, Kept::Unknown);
                new.push(path);
            }
        }
        let (epubs, plain): (Vec<String>, Vec<String>) = new.into_iter().partition(|p| is_epub(p));
        let now = if epubs.len() <= NEW_COVERS { epubs } else { Vec::new() };
        for keys in [manga, now, plain] {
            for some in keys.chunks(COVERS) {
                let made = some.iter().filter_map(|key| Some((self.slots.find(key)?.0, self.make_cover(key)))).collect();
                self.store(made);
            }
        }
        self.dirty = true;
    }

    /// Writes covers to their places, in files where any of them changed.
    fn store(&mut self, mut made: Vec<(usize, Vec<u8>)>) {
        shelf::sort_by(&mut made, |a, b| a.0.cmp(&b.0));
        for some in made.chunk_by(|a, b| a.0 / COVERS == b.0 / COVERS) {
            let name = pak(some[0].0);
            let before = self.read_all(&self.own(&name));
            let mut data = before.clone();
            for (at, cover) in some.iter().filter(|(_, cover)| !cover.is_empty()) {
                let from = at % COVERS * COVER;
                data.resize(data.len().max(from + COVER), 0);
                data[from..from + COVER].fill(0);
                data[from..from + cover.len()].copy_from_slice(cover);
            }
            if data == before || self.write(&name, &data) {
                for (at, cover) in some {
                    self.slots.set(*at, if cover.is_empty() { Kept::None } else { Kept::There });
                }
                self.dirty = true;
            }
        }
    }

    /// Gets the covers of a page. Without `slow`, leaves out those CrossPoint would have
    /// to make first, and returns how many these are.
    pub fn fetch(&mut self, keys: &[String], slow: bool) -> usize {
        if self.covers.len() > COVERS_MAX {
            self.covers.retain(|key, _| keys.contains(key));
        }
        let (mut there, mut make) = (Vec::new(), Vec::new());
        for (i, key) in keys.iter().enumerate() {
            if self.covers.contains_key(key) || keys[..i].contains(key) {
                continue;
            }
            match self.slots.find(key) {
                Some((at, Kept::There)) => there.push((at, key)),
                Some((_, Kept::None)) => _ = self.covers.insert(key.clone(), Vec::new()),
                found => make.push((found.map(|f| f.0), key)),
            }
        }
        for (from, to) in kept::runs(there.iter().map(|t| t.0).collect()) {
            let len = (to - from + 1) * COVER;
            self.room(len);
            let n = OnCard(&self.own(&pak(from))).read_at((from % COVERS * COVER) as u32, &mut self.buf[..len]);
            for (at, key) in there.iter().filter(|(at, _)| (from..=to).contains(at)) {
                let slot = (at - from) * COVER;
                match self.buf[..n].get(slot..(slot + COVER).min(n)).and_then(kept::cover_in) {
                    Some(cover) => _ = self.covers.insert((*key).clone(), cover.to_vec()),
                    None => make.push((Some(*at), key)),
                }
            }
        }
        let mut waiting = 0;
        let mut made = Vec::new();
        for (at, key) in make {
            if !slow && is_epub(key) {
                waiting += 1;
                continue;
            }
            let cover = self.make_cover(key);
            made.extend(at.map(|at| (at, cover.clone())));
            self.covers.insert(key.clone(), cover);
        }
        self.store(made);
        waiting
    }

    /// The cover of a manga folder or a book from where it comes from; empty without one.
    fn make_cover(&mut self, key: &str) -> Vec<u8> {
        let cover = if !is_book(file_name(key)) || self.lib.manga.iter().any(|s| s.path == *key) { self.manga_cover(key) } else { self.book_cover(key) };
        // Only covers made by others are ever larger.
        if cover.len() > COVER { shelf::fit_cover(&cover[4..], COVER_W as usize, COVER_H as usize).unwrap_or_default() } else { cover }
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
        if !is_epub(path) {
            return Vec::new();
        }
        self.room(LIST_MAX);
        let n = dsn_book_cover(path.as_bytes(), COVER_H, &mut self.buf);
        let data = usize::try_from(n).ok().and_then(|n| self.buf.get(..n));
        data.and_then(|d| shelf::fit_cover(d, COVER_W as usize, COVER_H as usize)).unwrap_or_default()
    }
}

/// The file a cover is in.
fn pak(slot: usize) -> String {
    String::from("covers-") + &number(slot / COVERS) + ".pak"
}

fn is_epub(path: &str) -> bool {
    file_name(path).to_ascii_lowercase().ends_with(".epub")
}

fn read_book(path: &str) -> Book {
    let mut file = OnCard(path);
    let end = epub::end(&mut file);
    let known = is_epub(path).then(|| epub::read(&mut file, &end)).flatten();
    let mut meta: Meta = known.unwrap_or_default();
    if meta.title.is_empty() {
        meta.title = library::title_from(path).into();
    }
    Book { path: path.into(), size: end.size, meta, blurb: 0..0 }
}
