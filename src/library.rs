//! Books and manga on one shelf: what each tab holds and in which order.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;


use crate::{Progress, Series, epub::Meta, file_name, natural_cmp, parent, push_number};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub path: String,
    /// To notice a changed file; 0 when it was not read.
    pub size: u32,
    /// CrossPoint has made its cover before, so asking again is quick.
    pub covered: bool,
    pub meta: Meta,
}

/// The name without its extension, for a book that does not tell its title.
pub fn title_from(path: &str) -> &str {
    let name = file_name(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Small letters without accents, to sort and search by: the reader's keyboard has none.
pub fn fold(text: &str) -> String {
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

const HEAD: &str = "books 1\n";

pub fn write_books(books: &[Book]) -> String {
    let mut out = String::from(HEAD);
    for b in books {
        out.push_str(&b.path);
        out.push('\t');
        push_number(&mut out, b.size);
        out.push_str(if b.covered { "\t1" } else { "\t0" });
        for text in [&b.meta.title, &b.meta.author, &b.meta.series, &b.meta.index, &b.meta.about] {
            out.push('\t');
            out.push_str(text);
        }
        out.push('\n');
    }
    out
}

/// None when it was not written whole by this version: read the books again.
pub fn read_books(text: &str) -> Option<Vec<Book>> {
    let body = text.strip_prefix(HEAD)?;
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
            Some(Book { path: path.into(), size, covered, meta })
        })
        .collect()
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
}

/// How many last read titles are remembered. After them, by name.
const ORDER_MAX: usize = 200;

impl Library {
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
                name => by_name.entry(name.to_lowercase()).or_default().push(at),
            }
        }
        let mut sets = Vec::new();
        for (_, mut books) in by_name {
            if let [at] = books[..] {
                single.push(Item::Book(at));
                continue;
            }
            books.sort_by(|&a, &b| {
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

    /// A tab's tiles in order. `Recent` has none here: it lists files, not titles.
    pub fn items(&self, tab: Tab, query: &str) -> Vec<Item> {
        let manga = (0..self.manga.len()).map(Item::Manga);
        let every_book = (0..self.books.len()).map(Item::Book);
        let mut items: Vec<Item> = match tab {
            Tab::Recent => return Vec::new(),
            Tab::Manga => manga.collect(),
            Tab::Books => every_book.collect(),
            Tab::Series => manga.chain(self.sets().0).collect(),
            Tab::Home => {
                let (sets, single) = self.sets();
                manga.chain(sets).chain(single).collect()
            }
            Tab::Search => {
                let query = fold(query.trim());
                let hit = |text: &str| fold(text).contains(&query);
                let book = |item: &Item| match item {
                    Item::Book(at) => {
                        let meta = &self.books[*at].meta;
                        hit(&meta.title) || hit(&meta.author) || hit(&meta.series)
                    }
                    _ => false,
                };
                let stacks = manga.chain(self.sets().0).filter(|item| hit(self.name(item)));
                stacks.chain(every_book.filter(book)).collect()
            }
        };
        // Each key once: sorting asks for them again and again.
        let mut keyed: Vec<(usize, String, Item)> = items
            .drain(..)
            .map(|item| (if tab == Tab::Home { self.rank(&item) } else { 0 }, fold(self.name(&item)), item))
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| natural_cmp(&a.1, &b.1)));
        keyed.into_iter().map(|(_, _, item)| item).collect()
    }

    /// How recently it was read: 0 is last. MAX when that is not known.
    fn rank(&self, item: &Item) -> usize {
        let place = |path: &str| self.order.iter().position(|p| p == path).unwrap_or(usize::MAX);
        match item {
            Item::Manga(at) => place(&self.manga[*at].path),
            Item::Book(at) => place(&self.books[*at].path),
            Item::Set(books) => books.iter().map(|&at| place(&self.books[at].path)).min().unwrap_or(usize::MAX),
        }
    }

    /// Puts what the firmware says was read, newest first, before what was known.
    /// Whether that changed anything.
    pub fn read_lately<'a>(&mut self, paths: impl Iterator<Item = &'a str>) -> bool {
        let mut order: Vec<String> = Vec::new();
        let titles = paths.map(|path| if crate::is_manga(file_name(path)) { parent(path) } else { path });
        for path in titles.chain(self.order.iter().map(String::as_str)) {
            if order.len() < ORDER_MAX && !order.iter().any(|p| p == path) {
                order.push(path.into());
            }
        }
        let changed = order != self.order;
        self.order = order;
        changed
    }

    /// The book series that holds this file.
    pub fn set_of(&self, path: &str) -> Option<Item> {
        self.sets().0.into_iter().find(|item| matches!(item, Item::Set(books) if books.iter().any(|&at| self.books[at].path == path)))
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


#[cfg(test)]
mod tests {
    use super::*;

    fn book(path: &str, title: &str, series: &str, index: &str) -> Book {
        let meta = Meta { title: title.into(), author: "Ann".into(), series: series.into(), index: index.into(), about: "x".into() };
        Book { path: path.into(), size: 9, covered: true, meta }
    }

    fn library() -> Library {
        let series = |path: &str| Series { path: path.into(), files: 3, read: 1, grouped: false, checked: true };
        Library {
            manga: vec![series("/m/Alpha"), series("/m/Zeta")],
            books: vec![
                book("/b/1.epub", "Tenth", "Saga", "10"),
                book("/b/2.epub", "Second", "saga", "2"),
                book("/b/3.epub", "Extra", "Saga", ""),
                book("/b/4.epub", "Lonely", "One of one", "1"),
                book("/b/5.epub", "Mango", "", ""),
            ],
            order: vec![],
        }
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
        accents.books[3].meta.title = "Été à l’Œuvre".into();
        assert_eq!(names(&accents, Tab::Books, ""), ["Été à l’Œuvre", "Extra", "Mango", "Second", "Tenth"]);
        assert_eq!(names(&accents, Tab::Search, "a l'oe"), ["Été à l’Œuvre"]);
        assert!(names(&Library::default(), Tab::Home, "").is_empty());
        let set = l.set_of("/b/3.epub").unwrap();
        assert_eq!(set, Item::Set(vec![1, 0, 2]));
        assert_eq!((l.volume_label(1), l.volume_label(2)), ("2. Second".into(), "Extra".into()));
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
    fn counts() {
        let l = library();
        let mut progress = Progress::default();
        progress.set("/b/2.epub", 100);
        progress.set("/b/1.epub", 99);
        assert_eq!(l.count(&l.set_of("/b/1.epub").unwrap(), &progress), (3, 1));
        assert_eq!(l.count(&Item::Manga(0), &progress), (3, 1));
        assert_eq!(l.count(&Item::Book(1), &progress), (1, 1));
    }

    #[test]
    fn books_round_trip() {
        let books = library().books;
        let text = write_books(&books);
        assert_eq!(read_books(&text), Some(books));
        assert_eq!(read_books(&text[..text.len() - 1]), None);
        assert_eq!(read_books("books 1\n"), Some(vec![]));
        assert_eq!(read_books("books 1\n/a\t1\n"), None);
        assert_eq!(title_from("/b/Some Book.v2.epub"), "Some Book.v2");
    }
}
