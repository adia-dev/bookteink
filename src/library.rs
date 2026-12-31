//! Books and manga on one shelf: what each tab holds and in which order.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::{Progress, Series, epub::Meta, file_name, folder_of, map_of, natural_cmp, push_number, seal, sort_by, unseal};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub path: String,
    /// To notice a changed file; 0 when it was not read.
    pub size: u32,
    /// Its blurb stays on the card, and is empty here once written: see `blurb`.
    pub meta: Meta,
    /// Where in the index file the blurb is.
    pub blurb: Range<u32>,
}

/// The name without its extension, for a book that does not tell its title.
pub fn title_from(path: &str) -> &str {
    let name = file_name(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Small letters without accents, to sort and search by: the reader's keyboard has none.
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
            'ì'..='ï' | 'ī' | 'į' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' | 'ş' | 'ș' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            '’' => '\'',
            'æ' => {
                out.push('a');
                'e'
            }
            'œ' => {
                out.push('o');
                'e'
            }
            c => c,
        };
        out.push(plain);
    }
    out
}

fn lower(text: &str) -> String {
    if text.is_ascii() { text.to_ascii_lowercase() } else { text.to_lowercase() }
}

const HEAD: &str = "books 2";
const HEAD_1: &str = "books 1\n";

/// The books, then all their blurbs: most of the bytes, and only one is shown at a time.
pub fn write_books(books: &mut [Book]) -> String {
    let mut out = String::new();
    for b in books.iter() {
        out.push_str(&b.path);
        for value in [b.size, b.meta.about.len() as u32] {
            out.push('\t');
            push_number(&mut out, value);
        }
        for text in [&b.meta.title, &b.meta.author, &b.meta.series, &b.meta.index] {
            out.push('\t');
            out.push_str(text);
        }
        out.push('\n');
    }
    let mut out = seal(HEAD, &out);
    for b in books {
        let from = out.len() as u32;
        out.push_str(&core::mem::take(&mut b.meta.about));
        b.blurb = from..out.len() as u32;
    }
    out
}

/// How much of the file `read_books` needs, going by its start.
pub fn list_len(data: &[u8]) -> Option<usize> {
    let end = data.iter().take(60).position(|&b| b == b'\n')?;
    let head = core::str::from_utf8(&data[..end]).ok()?.strip_prefix(HEAD)?;
    head.split(' ').nth(1)?.parse::<usize>().ok()?.checked_add(end + 1)
}

/// None when the list was not written whole: read the books again. The blurbs need not be in `data`.
pub fn read_books(data: &[u8]) -> Option<Vec<Book>> {
    let body = unseal(HEAD, data)?;
    let mut at = (body.as_ptr() as usize - data.as_ptr() as usize + body.len()) as u32;
    body.lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let mut value = || fields.next()?.parse::<u32>().ok();
            let (size, about) = (value()?, value()?);
            let mut text = || fields.next().map(String::from);
            let meta = Meta { title: text()?, author: text()?, series: text()?, index: text()?, about: String::new() };
            let blurb = at..at.checked_add(about)?;
            at = blurb.end;
            Some(Book { path: path.into(), size, meta, blurb })
        })
        .collect()
}

/// The books as 0.2 kept them, blurbs in place. True for those whose cover was made.
pub fn read_books_1(data: &[u8]) -> Option<Vec<(Book, bool)>> {
    let body = core::str::from_utf8(data).ok()?.strip_prefix(HEAD_1)?;
    if !body.is_empty() && !body.ends_with('\n') {
        return None;
    }
    body.lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let path = fields.next().filter(|p| p.starts_with('/'))?;
            let size = fields.next()?.parse().ok()?;
            let covered = fields.next()? == "1";
            let mut text = || fields.next().map(String::from);
            let meta = Meta { title: text()?, author: text()?, series: text()?, index: text()?, about: text()? };
            Some((Book { path: path.into(), size, meta, blurb: 0..0 }, covered))
        })
        .collect()
}

/// Bytes that sort like `natural_cmp` of the folded text, but in one go.
pub fn sort_key(text: &str) -> Vec<u8> {
    let text = fold(text);
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + 4);
    let mut at = 0;
    while at < bytes.len() {
        let len = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        if len == 0 {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        let digits = &bytes[at..at + len];
        out.push(b'0');
        if at >= 2 && bytes[at - 1] == b'.' && bytes[at - 2].is_ascii_digit() {
            out.extend_from_slice(digits); // after the point: digit by digit
            out.push(0);
        } else {
            let whole = &digits[digits.iter().take_while(|&&b| b == b'0').count()..];
            out.push(whole.len().min(255) as u8);
            out.extend_from_slice(whole);
        }
        at += len;
    }
    out
}

// ---- the shelf ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// Everything, last read first.
    Home,
    /// The last books and chapters opened.
    Recent,
    /// Manga series and book series.
    Series,
    /// Every book by itself.
    Books,
    Manga,
    Search,
}

/// One tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Index of a manga series.
    Manga(usize),
    /// Index of a book.
    Book(usize),
    /// Books of one series, in reading order.
    Set(Vec<usize>),
}

#[derive(Default)]
pub struct Library {
    pub manga: Vec<Series>,
    pub books: Vec<Book>,
    /// Folders of manga and paths of books, last read first.
    pub order: Vec<String>,
    /// On the Books tab, the books of a series are one tile.
    pub bundle: bool,
    /// Every tile of the Home tab by name, made by `arrange`.
    tiles: Vec<Item>,
}

/// How the Series, Books and Manga tabs are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Title,
    Author,
    LastRead,
}

/// The name an author is sorted by: `Orla Fenwick` and `Fenwick, Orla` are both under F.
fn surname(author: &str) -> String {
    let first = author.split([';', '&']).next().unwrap_or(author).trim();
    match first.rsplit_once(' ') {
        Some((rest, last)) if !first.contains(',') => String::from(last) + " " + rest,
        _ => first.into(),
    }
}

/// How many last read titles are remembered. After them, by name.
const ORDER_MAX: usize = 200;

impl Library {
    /// Sorts manga and books by name, as they are then written: later starts need not.
    pub fn sort(&mut self) {
        by_name(&mut self.manga, |s| (s.name(), &s.path));
        by_name(&mut self.books, |b| (&b.meta.title, &b.path));
    }

    /// Once the shelf is complete, and after each change to it: puts books of a series
    /// on one tile, and all tiles in the order of their names.
    pub fn arrange(&mut self) {
        let (sets, single) = self.sets();
        // Three lists: manga and single books are in order already.
        let mut sets: Vec<(Vec<u8>, Item)> = sets.into_iter().map(|item| (sort_key(self.name(&item)), item)).collect();
        sort_by(&mut sets, |a, b| a.0.cmp(&b.0));
        let manga = (0..self.manga.len()).map(|at| (sort_key(self.manga[at].name()), Item::Manga(at)));
        let single = single.into_iter().map(|item| (sort_key(self.name(&item)), item));
        self.tiles = merge(merge(manga, sets.into_iter()), single).map(|(_, item)| item).collect();
    }

    pub fn name(&self, item: &Item) -> &str {
        match item {
            Item::Manga(at) => self.manga[*at].name(),
            Item::Book(at) => &self.books[*at].meta.title,
            Item::Set(books) => &self.books[books[0]].meta.series,
        }
    }

    /// Files in it, and how many of them are read.
    pub fn count(&self, item: &Item, progress: &Progress) -> (usize, usize) {
        let read = |at: &usize| progress.get(&self.books[*at].path) == 100;
        match item {
            Item::Manga(at) => (self.manga[*at].files as usize, self.manga[*at].read as usize),
            Item::Book(at) => (1, read(at) as usize),
            Item::Set(books) => (books.len(), books.iter().filter(|at| read(at)).count()),
        }
    }

    /// Book series of two books or more, and the books in none.
    fn sets(&self) -> (Vec<Item>, Vec<Item>) {
        let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut single = Vec::new();
        for (at, book) in self.books.iter().enumerate() {
            match book.meta.series.as_str() {
                "" => single.push(Item::Book(at)),
                name => by_name.entry(lower(name)).or_default().push(at),
            }
        }
        let alone = |books: &Vec<usize>| books.len() == 1;
        if by_name.values().any(alone) {
            single.extend(by_name.values().filter(|b| alone(b)).map(|b| Item::Book(b[0])));
            let place = |item: &Item| if let Item::Book(at) = item { *at } else { 0 };
            sort_by(&mut single, |a, b| place(a).cmp(&place(b)));
        }
        let mut sets = Vec::new();
        for (_, mut books) in by_name {
            if alone(&books) {
                continue;
            }
            sort_by(&mut books, |&a, &b| {
                let (a, b) = (&self.books[a], &self.books[b]);
                // Books without a number come last.
                let number = |b: &Book| (b.meta.index.is_empty(), b.meta.index.clone());
                let ((no_a, a_index), (no_b, b_index)) = (number(a), number(b));
                no_a.cmp(&no_b).then_with(|| natural_cmp(&a_index, &b_index)).then_with(|| natural_cmp(&a.meta.title, &b.meta.title))
            });
            sets.push(Item::Set(books));
        }
        (sets, single)
    }

    /// Who wrote it; nobody is known for manga.
    pub fn author(&self, item: &Item) -> &str {
        match item {
            Item::Manga(_) => "",
            Item::Book(at) => &self.books[*at].meta.author,
            Item::Set(books) => &self.books[books[0]].meta.author,
        }
    }

    /// The letter a tile is found under: `#` for all that is none.
    pub fn letter(&self, item: &Item, sort: Sort) -> char {
        let name = match sort {
            Sort::Author => surname(self.author(item)),
            _ => self.name(item).into(),
        };
        match fold(&name).chars().next() {
            Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or(c),
            _ => '#',
        }
    }

    /// A tab's tiles as they were asked for.
    pub fn sorted(&self, tab: Tab, query: &str, sort: Sort) -> Vec<Item> {
        let items = self.items(tab, query);
        match (tab, sort) {
            (Tab::Series | Tab::Books | Tab::Manga, Sort::LastRead) => self.lately(items),
            (Tab::Series | Tab::Books, Sort::Author) => {
                // Those without an author last; all in the order of their names already.
                let key = |item: &Item| (self.author(item).is_empty(), sort_key(&surname(self.author(item))));
                let mut keyed: Vec<_> = items.into_iter().map(|item| (key(&item), item)).collect();
                sort_by(&mut keyed, |a, b| a.0.cmp(&b.0));
                keyed.into_iter().map(|(_, item)| item).collect()
            }
            _ => items,
        }
    }

    /// Last read first, and the rest as it was.
    fn lately(&self, items: Vec<Item>) -> Vec<Item> {
        let place: BTreeMap<&str, usize> = map_of(self.order.iter().enumerate().map(|(at, path)| (path.as_str(), at)));
        let find = |path: &str| place.get(path).copied();
        let mut lately = Vec::new();
        let mut rest = Vec::with_capacity(items.len());
        for item in items {
            let at = match &item {
                Item::Manga(at) => find(&self.manga[*at].path),
                Item::Book(at) => find(&self.books[*at].path),
                Item::Set(books) => books.iter().filter_map(|&at| find(&self.books[at].path)).min(),
            };
            match at {
                Some(at) => lately.push((at, item)),
                None => rest.push(item),
            }
        }
        sort_by(&mut lately, |a, b| a.0.cmp(&b.0));
        lately.into_iter().map(|(_, item)| item).chain(rest).collect()
    }

    /// A tab's tiles in order. `Recent` has none here: it lists files, not titles.
    pub fn items(&self, tab: Tab, query: &str) -> Vec<Item> {
        let stacks = || self.tiles.iter().filter(|item| !matches!(item, Item::Book(_))).cloned();
        match tab {
            Tab::Recent => Vec::new(),
            Tab::Manga => (0..self.manga.len()).map(Item::Manga).collect(),
            Tab::Books if self.bundle => self.tiles.iter().filter(|item| !matches!(item, Item::Manga(_))).cloned().collect(),
            Tab::Books => (0..self.books.len()).map(Item::Book).collect(),
            Tab::Series => stacks().collect(),
            Tab::Home => self.lately(self.tiles.clone()),
            Tab::Search => {
                let query = fold(query.trim());
                let hit = |text: &str| fold(text).contains(&query);
                let books = (0..self.books.len()).filter(|&at| {
                    let meta = &self.books[at].meta;
                    hit(&meta.title) || hit(&meta.author) || hit(&meta.series)
                });
                let found = stacks().filter(|item| hit(self.name(item))).chain(books.map(Item::Book));
                let mut keyed: Vec<_> = found.map(|item| (sort_key(self.name(&item)), item)).collect();
                sort_by(&mut keyed, |a, b| a.0.cmp(&b.0));
                keyed.into_iter().map(|(_, item)| item).collect()
            }
        }
    }

    /// Puts what the firmware says was read, newest first, before what was known.
    /// Whether that changed anything.
    pub fn read_lately<'a>(&mut self, paths: impl Iterator<Item = &'a str>) -> bool {
        let mut first: Vec<&str> = Vec::new();
        for path in paths.map(|path| if crate::is_manga(file_name(path)) { folder_of(path) } else { path }) {
            if !first.contains(&path) {
                first.push(path);
            }
        }
        if self.order.len() >= first.len() && first.iter().zip(&self.order).all(|(a, b)| a == b) {
            return false;
        }
        let rest = self.order.iter().filter(|p| !first.contains(&p.as_str()));
        self.order = first.iter().map(|&p| String::from(p)).chain(rest.cloned()).take(ORDER_MAX).collect();
        true
    }

    /// The book series that holds this file.
    pub fn set_of(&self, path: &str) -> Option<Item> {
        let at = self.books.iter().position(|b| b.path == path)?;
        self.tiles.iter().find(|item| matches!(item, Item::Set(books) if books.contains(&at))).cloned()
    }

    pub fn book(&self, path: &str) -> Option<&Book> {
        self.books.iter().find(|b| b.path == path)
    }

    /// `2. Title`, or just the title.
    pub fn volume_label(&self, at: usize) -> String {
        let meta = &self.books[at].meta;
        match meta.index.as_str() {
            "" => meta.title.clone(),
            index => String::from(index) + ". " + &meta.title,
        }
    }
}

/// By name, then path.
pub fn by_name<T>(list: &mut Vec<T>, of: impl Fn(&T) -> (&str, &String)) {
    let mut keyed: Vec<(Vec<u8>, T)> = core::mem::take(list).into_iter().map(|t| (sort_key(of(&t).0), t)).collect();
    sort_by(&mut keyed, |a, b| a.0.cmp(&b.0).then_with(|| of(&a.1).1.cmp(of(&b.1).1)));
    list.extend(keyed.into_iter().map(|(_, t)| t));
}

/// Two sorted lists as one; from `a` first when equal.
fn merge<T>(a: impl Iterator<Item = (Vec<u8>, T)>, b: impl Iterator<Item = (Vec<u8>, T)>) -> impl Iterator<Item = (Vec<u8>, T)> {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    core::iter::from_fn(move || match (a.peek(), b.peek()) {
        (Some(x), Some(y)) if y.0 < x.0 => b.next(),
        (Some(_), _) => a.next(),
        _ => b.next(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(path: &str, title: &str, series: &str, index: &str) -> Book {
        let meta = Meta { title: title.into(), author: "Ann".into(), series: series.into(), index: index.into(), about: "x".into() };
        Book { path: path.into(), size: 9, meta, blurb: 0..0 }
    }

    fn library() -> Library {
        let series = |path: &str| Series { path: path.into(), files: 3, read: 1, grouped: false, checked: true, panels: String::new(), whole: false };
        let mut l = Library {
            manga: vec![series("/m/Alpha"), series("/m/Zeta")],
            books: vec![
                book("/b/1.epub", "Tenth", "Saga", "10"),
                book("/b/2.epub", "Second", "saga", "2"),
                book("/b/3.epub", "Extra", "Saga", ""),
                book("/b/4.epub", "Lonely", "One of one", "1"),
                book("/b/5.epub", "Mango", "", ""),
            ],
            ..Library::default()
        };
        l.sort();
        l.arrange();
        l
    }

    fn names(l: &Library, tab: Tab, query: &str) -> Vec<String> {
        l.items(tab, query).iter().map(|i| l.name(i).to_string()).collect()
    }

    #[test]
    fn tabs() {
        let l = library();
        assert_eq!(names(&l, Tab::Home, ""), ["Alpha", "Lonely", "Mango", "saga", "Zeta"]);
        assert_eq!(names(&l, Tab::Series, ""), ["Alpha", "saga", "Zeta"]);
        assert_eq!(names(&l, Tab::Manga, ""), ["Alpha", "Zeta"]);
        assert_eq!(names(&l, Tab::Books, ""), ["Extra", "Lonely", "Mango", "Second", "Tenth"]);
        assert_eq!(names(&l, Tab::Search, " SAG "), ["Extra", "saga", "Second", "Tenth"]);
        assert_eq!(names(&l, Tab::Search, "ann").len(), 5);
        let mut accents = library();
        accents.books[1].meta.title = "Été à l’Œuvre".into();
        accents.sort();
        accents.arrange();
        assert_eq!(names(&accents, Tab::Books, ""), ["Été à l’Œuvre", "Extra", "Mango", "Second", "Tenth"]);
        assert_eq!(names(&accents, Tab::Search, "a l'oe"), ["Été à l’Œuvre"]);
        assert!(names(&Library::default(), Tab::Home, "").is_empty());
        let set = l.set_of("/b/3.epub").unwrap();
        assert_eq!(set, Item::Set(vec![3, 4, 0]));
        assert_eq!((l.volume_label(3), l.volume_label(0)), ("2. Second".into(), "Extra".into()));
        assert_eq!(l.set_of("/b/4.epub"), None);
    }

    #[test]
    fn last_read_first() {
        let mut l = library();
        assert!(l.read_lately(["/m/Zeta/Zeta 2.xtch", "/b/1.epub", "/m/Zeta/Zeta 1.xtch"].into_iter()));
        assert_eq!(l.order, ["/m/Zeta", "/b/1.epub"]);
        assert_eq!(names(&l, Tab::Home, ""), ["Zeta", "saga", "Alpha", "Lonely", "Mango"]);
        assert!(!l.read_lately(["/m/Zeta/Zeta 2.xtch"].into_iter()));
        assert!(l.read_lately(["/b/5.epub"].into_iter()));
        assert_eq!(l.order, ["/b/5.epub", "/m/Zeta", "/b/1.epub"]);
    }

    #[test]
    fn sorted_by_choice() {
        let mut l = library();
        for (at, author) in ["Zoe Adams", "Bell, Al", "", "Ursula K. Moor; X Y", "Cy"].into_iter().enumerate() {
            l.books[at].meta.author = author.into();
        }
        l.read_lately(["/b/5.epub", "/m/Zeta/Zeta 1.xtch"].into_iter());
        let names = |tab, sort| l.sorted(tab, "", sort).iter().map(|i| l.name(i).to_string()).collect::<Vec<_>>();
        assert_eq!(names(Tab::Books, Sort::Author), ["Extra", "Lonely", "Tenth", "Second", "Mango"]);
        assert_eq!(names(Tab::Books, Sort::LastRead), ["Mango", "Extra", "Lonely", "Second", "Tenth"]);
        assert_eq!((names(Tab::Manga, Sort::LastRead), names(Tab::Manga, Sort::Author)), (vec!["Zeta".into(), "Alpha".to_string()], vec!["Alpha".into(), "Zeta".into()]));
        assert_eq!(names(Tab::Series, Sort::Author).len(), 3);
        assert_eq!((l.letter(&Item::Book(0), Sort::Author), l.letter(&Item::Book(0), Sort::Title), l.letter(&Item::Book(2), Sort::Author)), ('A', 'E', '#'));
    }

    #[test]
    fn counts() {
        let l = library();
        let mut progress = Progress::default();
        progress.set("/b/2.epub", 100);
        progress.set("/b/1.epub", 99);
        assert_eq!(l.count(&l.set_of("/b/1.epub").unwrap(), &progress), (3, 1));
        assert_eq!(l.count(&Item::Manga(0), &progress), (3, 1));
        assert_eq!(l.count(&Item::Book(3), &progress), (1, 1));
    }

    #[test]
    fn keys_sort_like_names() {
        let names = ["A 2", "a 10", "A 10.5", "A 10.05", "A 10.45", "a", "", "É 1", "e 1", "e 01", "Vol. 3", "Vol. 12", "A2B", "A02A", "9", "10", "/", ":", "2.5", "2.50", "2"];
        for a in names {
            for b in names {
                let plain = |s: &str| natural_cmp(&fold(a), s);
                let order = plain(&fold(b));
                let keys = sort_key(a).cmp(&sort_key(b));
                assert!(keys == order || keys.is_eq(), "{a} {b}");
                assert!(keys.is_ne() || fold(a).replace('0', "") == fold(b).replace('0', ""), "{a} {b}");
            }
        }
    }

    #[test]
    fn books_round_trip() {
        let mut books = library().books;
        books[1].meta.about = "Un été…".into();
        books[2].meta.about = String::new();
        let data = write_books(&mut books);
        let about = |b: &Book| &data[b.blurb.start as usize..b.blurb.end as usize];
        assert_eq!((about(&books[0]), about(&books[1]), about(&books[2])), ("x", "Un été…", ""));
        assert_eq!(books[1].meta.about, "");
        let list = data.len() - "xUn été…xx".len();
        for end in 0..data.len() {
            assert_eq!(read_books(&data.as_bytes()[..end]), (end >= list).then(|| books.clone()));
        }
        assert_eq!((list_len(data.as_bytes()), list_len(b"books 1\n"), list_len(b"")), (Some(list), None, None));
        assert_eq!(read_books(write_books(&mut []).as_bytes()), Some(vec![]));
        assert_eq!(read_books(b"books 1\n"), None);
        // As 0.2 wrote them.
        assert_eq!(read_books_1(b"books 1\n/a\t1\n"), None);
        assert_eq!(read_books_1(b"books 1\n"), Some(vec![]));
        let old = read_books_1(b"books 1\n/a.epub\t7\t1\tT\tA\tS\t2\tBlurb\n").unwrap();
        assert_eq!((old[0].0.size, old[0].1, old[0].0.meta.about.as_str()), (7, true, "Blurb"));
        assert_eq!(title_from("/b/Some Book.v2.epub"), "Some Book.v2");
    }
}
