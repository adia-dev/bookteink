//! What a book says about itself: title, author, series and blurb, out of an EPUB's
//! package file. Files come from anywhere, so every read is bounded and anything that
//! does not add up just means "nothing known".

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub title: String,
    pub author: String,
    pub series: String,
    /// The book's place in its series, as written: `2`, `2.5`.
    pub index: String,
    pub about: String,
}

/// Reads part of a file: up to the buffer's length from an offset, 0 at its end.
pub trait ReadAt {
    fn read_at(&mut self, offset: u32, buf: &mut [u8]) -> usize;
}

/// A blurb is shown with one text call, which takes 200 bytes.
const ABOUT_MAX: usize = 200;
const CHUNK: usize = 32 * 1024;
const WINDOW: u32 = 16 * 1024;
/// The list of a book's files; 1,000 of them take about 100 KB.
const LIST_MAX: usize = 512 * 1024;
/// Of the package file only its start is needed: the metadata comes first.
const PACKAGE_MAX: usize = 192 * 1024;

/// The end of a file: how long it is, which apps are not told, and its last part.
#[derive(Default)]
pub struct End {
    pub size: u32,
    start: u32,
    tail: Vec<u8>,
}

/// Finds a file's end. Each step opens the file again, so there are few, and the last
/// one brings the part that says what is in an EPUB.
pub fn end(file: &mut impl ReadAt) -> End {
    let mut there = |at| file.read_at(at, &mut [0; 1]) == 1;
    let (mut low, mut high) = (0u32, 4 * WINDOW);
    if !there(0) {
        return End::default();
    }
    while there(high) {
        low = high;
        match high.checked_mul(2) {
            Some(next) => high = next,
            None => return End::default(), // over 2 GB: no book
        }
    }
    while high - low > WINDOW {
        let middle = low + (high - low) / 2;
        if there(middle) { low = middle } else { high = middle }
    }
    let start = low.saturating_sub(WINDOW);
    let mut tail = vec![0; (high - start) as usize];
    let n = file.read_at(start, &mut tail);
    tail.truncate(n);
    End { size: start + n as u32, start, tail }
}

/// Whether the file still ends where it did.
pub fn same_size(file: &mut impl ReadAt, size: u32) -> bool {
    size > 0 && file.read_at(size - 1, &mut [0; 2]) == 1
}

pub fn read(file: &mut impl ReadAt, end: &End) -> Option<Meta> {
    let list = file_list(file, end)?;
    let container = unpack(file, find(&list, b"META-INF/container.xml")?, CHUNK)?;
    let container = String::from_utf8_lossy(&container);
    let package = tags(&container).find(|t| t.name == "rootfile")?.get("full-path")?;
    let package = unpack(file, find(&list, package.as_bytes())?, PACKAGE_MAX)?;
    Some(parse(&String::from_utf8_lossy(&package)))
}

// ---- the zip file ----

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn read_exact(file: &mut impl ReadAt, offset: u32, len: usize) -> Option<Vec<u8>> {
    let mut buf = vec![0; len];
    (file.read_at(offset, &mut buf) == len).then_some(buf)
}

fn file_list(file: &mut impl ReadAt, end: &End) -> Option<Vec<u8>> {
    let at = end.tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (len, offset) = (u32_at(&end.tail, at + 12)?, u32_at(&end.tail, at + 16)?);
    if len as usize > LIST_MAX || offset.checked_add(len)? > end.size {
        return None;
    }
    match offset.checked_sub(end.start) {
        Some(from) => end.tail.get(from as usize..(from + len) as usize).map(<[u8]>::to_vec),
        None => read_exact(file, offset, len as usize),
    }
}

struct Entry {
    method: usize,
    packed: usize,
    offset: u32,
}

fn find(list: &[u8], name: &[u8]) -> Option<Entry> {
    let mut at = 0;
    while list.get(at..at + 4)? == b"PK\x01\x02" {
        let (name_len, extra, comment) = (u16_at(list, at + 28)?, u16_at(list, at + 30)?, u16_at(list, at + 32)?);
        if list.get(at + 46..at + 46 + name_len)?.eq_ignore_ascii_case(name) {
            let (method, packed) = (u16_at(list, at + 10)?, u32_at(list, at + 20)? as usize);
            return Some(Entry { method, packed, offset: u32_at(list, at + 42)? });
        }
        at += 46 + name_len + extra + comment;
    }
    None
}

/// The first `limit` bytes of a file in the zip.
fn unpack(file: &mut impl ReadAt, entry: Entry, limit: usize) -> Option<Vec<u8>> {
    let packed = entry.packed.min(limit);
    // Its own header comes first; how long that is, only it says. One read is nearly always enough.
    let mut data = vec![0; packed + 512];
    let n = file.read_at(entry.offset, &mut data);
    data.truncate(n);
    if !data.starts_with(b"PK\x03\x04") {
        return None;
    }
    let skip = 30 + u16_at(&data, 26)? + u16_at(&data, 28)?;
    if skip > 512 {
        data = vec![0; packed];
        let n = file.read_at(entry.offset.checked_add(skip as u32)?, &mut data);
        data.truncate(n);
    } else {
        data.drain(..skip.min(n));
        data.truncate(packed);
    }
    match entry.method {
        0 => Some(data),
        // Cut short, by the limit or by damage, what came out so far still counts.
        8 => Some(decompress_to_vec_with_limit(&data, limit).unwrap_or_else(|e| e.output)),
        _ => None,
    }
}

// ---- the package file ----

struct Tag<'a> {
    /// Without its prefix: `title` for `dc:title`.
    name: &'a str,
    attributes: &'a str,
    /// What follows it, up to the next tag.
    text: &'a str,
    rest: &'a str,
}

fn tags(xml: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut rest = xml;
    core::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find('<')? + 1..];
            if let Some(comment) = rest.strip_prefix("!--") {
                rest = &comment[comment.find("-->")?..];
                continue;
            }
            let end = rest.find('>')?;
            let tag = &rest[..end];
            rest = &rest[end + 1..];
            let split = tag.find(|c: char| c.is_ascii_whitespace() || c == '/').filter(|&at| at > 0).unwrap_or(tag.len());
            let (name, attributes) = tag.split_at(split);
            let closing = name.starts_with('/');
            let name = name.rsplit(':').next().unwrap_or(name);
            let name = if closing && !name.starts_with('/') { "/" } else { name };
            let text = &rest[..rest.find('<').unwrap_or(rest.len())];
            return Some(Tag { name, attributes, text, rest });
        }
    })
}

impl<'a> Tag<'a> {
    fn get(&self, wanted: &str) -> Option<&'a str> {
        let mut rest = self.attributes;
        loop {
            let equals = rest.find('=')?;
            let name = rest[..equals].trim().trim_start_matches('/').trim();
            let value = rest[equals + 1..].trim_start();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let end = value[1..].find(quote)? + 1;
            if name == wanted {
                return Some(&value[1..end]);
            }
            rest = &value[end + 1..];
        }
    }

    /// The tag's text, also when it is wrapped as CDATA.
    fn content(&self) -> &'a str {
        match self.rest.trim_start().strip_prefix("<![CDATA[") {
            Some(raw) => &raw[..raw.find("]]>").unwrap_or(raw.len())],
            None => self.text,
        }
    }
}

fn parse(package: &str) -> Meta {
    let mut meta = Meta::default();
    // EPUB 3: a collection has an id, and later tags refine it.
    let (mut collection, mut position) = ("", "");
    for tag in tags(package) {
        let first = |field: &mut String, text: &str, max| {
            if field.is_empty() {
                *field = plain(text, max);
            }
        };
        match tag.name {
            "title" => first(&mut meta.title, tag.content(), 200),
            "creator" => first(&mut meta.author, tag.content(), 120),
            "description" => first(&mut meta.about, tag.content(), 400), // shortened below
            "meta" => match (tag.get("name"), tag.get("property")) {
                (Some("calibre:series"), _) => meta.series = plain(tag.get("content").unwrap_or(""), 120),
                (Some("calibre:series_index"), _) => meta.index = plain(tag.get("content").unwrap_or(""), 12),
                (_, Some("belongs-to-collection")) if collection.is_empty() && meta.series.is_empty() => {
                    collection = tag.get("id").unwrap_or("");
                    meta.series = plain(tag.content(), 120);
                }
                (_, Some("group-position")) if position.is_empty() => {
                    if !collection.is_empty() && tag.get("refines").and_then(|r| r.strip_prefix('#')) == Some(collection) {
                        position = tag.content();
                    }
                }
                _ => {}
            },
            "manifest" => break,
            _ => {}
        }
    }
    if meta.index.is_empty() {
        meta.index = plain(position, 12);
    }
    if meta.about.len() > ABOUT_MAX {
        let short = cut(&meta.about, ABOUT_MAX - '…'.len_utf8());
        let short = short.rsplit_once(' ').map_or(short, |(words, _)| words);
        meta.about = String::from(short) + "…";
    }
    if let Some(whole) = meta.index.strip_suffix(".0") {
        meta.index = String::from(whole);
    }
    meta
}

/// Text to show, from XML text that may hold escaped HTML: no tags, no entities, single
/// spaces, at most `max` bytes.
fn plain(text: &str, max: usize) -> String {
    // Bounded first: what is cut off here is far past anything shown.
    let text = unescape(cut(text, max * 8 + 1024));
    let mut bare = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find('<') {
        bare.push_str(&rest[..at]);
        bare.push(' ');
        rest = match rest[at..].find('>') {
            Some(end) => &rest[at + end + 1..],
            None => "",
        };
    }
    bare.push_str(rest);
    let mut out = String::new();
    for word in unescape(&bare).split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > max {
            break;
        }
    }
    out.truncate(cut(&out, max).len());
    out
}

/// At most `max` bytes, cut between characters.
pub fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.bytes().take(12).position(|b| b == b';').and_then(|end| Some((entity(&rest[1..end])?, end)));
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl ReadAt for &[u8] {
        fn read_at(&mut self, offset: u32, buf: &mut [u8]) -> usize {
            let from = self.get(offset as usize..).unwrap_or(&[]);
            let n = from.len().min(buf.len());
            buf[..n].copy_from_slice(&from[..n]);
            n
        }
    }

    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, data, deflate) in files {
            let packed = if *deflate { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
            let offset = out.len() as u32;
            let mut common = Vec::new();
            common.extend([20, 0, 0, 0, if *deflate { 8 } else { 0 }, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            common.extend((packed.len() as u32).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(&packed);
            list.extend(b"PK\x01\x02\x14\x00");
            list.extend(&common);
            list.extend([0; 10]);
            list.extend(offset.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend([files.len() as u8, 0, files.len() as u8, 0]);
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/book.opf" media-type="x"/></rootfiles></container>"#;

    fn book(package: &str) -> Vec<u8> {
        zip(&[
            ("mimetype", b"application/epub+zip", false),
            ("META-INF/container.xml", CONTAINER.as_bytes(), true),
            ("OEBPS/book.opf", package.as_bytes(), true),
        ])
    }

    fn meta(package: &str) -> Meta {
        let data = book(package);
        let mut file = data.as_slice();
        let end = end(&mut file);
        assert_eq!(end.size as usize, data.len());
        read(&mut file, &end).unwrap()
    }

    #[test]
    fn calibre_book() {
        let got = meta(r#"<package><metadata xmlns:dc="x"><!-- <dc:title>no</dc:title> -->
            <dc:title id="t">Tom &amp; J&#233;r&#xF4;me</dc:title><dc:title>Second</dc:title>
            <dc:creator opf:role="aut">Ann Author</dc:creator>
            <dc:description>&lt;p&gt;One &lt;b&gt;fine&lt;/b&gt;&amp;nbsp;day.&lt;/p&gt;
              &lt;p&gt;Two&lt;/p&gt;</dc:description>
            <meta name="calibre:series" content="The &quot;Set&quot;"/><meta content="2.0" name="calibre:series_index"/>
            </metadata><manifest><item title="x"/></manifest></package>"#);
        assert_eq!(got.title, "Tom & Jérôme");
        assert_eq!(got.author, "Ann Author");
        assert_eq!(got.about, "One fine day. Two");
        assert_eq!((got.series.as_str(), got.index.as_str()), ("The \"Set\"", "2"));
    }

    #[test]
    fn epub3_collection() {
        let got = meta(r##"<package><metadata><dc:title><![CDATA[A <b> C]]></dc:title>
            <meta property="belongs-to-collection" id="c1">Saga</meta>
            <meta refines="#other" property="group-position">9</meta>
            <meta refines='#c1' property='group-position'>3</meta></metadata></package>"##);
        assert_eq!((got.title.as_str(), got.series.as_str(), got.index.as_str()), ("A C", "Saga", "3"));
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let got = meta(&format!("<dc:title>{}</dc:title><dc:description>{}</dc:description>", "é".repeat(5000), "word ".repeat(90_000)));
        assert!(got.title.len() <= 200 && got.title.chars().all(|c| c == 'é'));
        assert!(got.about.len() <= 200 && got.about.ends_with("word…"));
    }

    #[test]
    fn sizes() {
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 2 * CHUNK + 1, 3 * CHUNK, 1_000_003] {
            let data = vec![7u8; len];
            assert_eq!(end(&mut data.as_slice()).size as usize, len);
            assert_eq!(same_size(&mut data.as_slice(), len as u32), len > 0);
            assert!(!same_size(&mut data.as_slice(), len as u32 + 1));
        }
        assert!(!same_size(&mut [0u8; 9].as_slice(), 8));
    }

    /// Cut anywhere and changed anywhere, a book gives something or nothing, never a panic.
    #[test]
    fn damaged_books() {
        let whole = book("<package><metadata><dc:title>T&amp;</dc:title><meta name=\"calibre:series\" content='S'/></metadata></package>");
        for end in 0..whole.len() {
            let part = &whole[..end];
            read(&mut &*part, &super::end(&mut &*part));
        }
        for at in 0..whole.len() {
            for value in [0, 0x7f, 0xff, whole[at] ^ 1] {
                let mut bad = whole.clone();
                bad[at] = value;
                let end = end(&mut bad.as_slice());
                read(&mut bad.as_slice(), &end);
            }
        }
        assert_eq!(read(&mut b"".as_slice(), &End::default()), None);
        for xml in ["<", "<>", "</", "<a", "<!--", "<meta name=", "<meta name='x", "<dc:title><![CDATA[x", "<é a=\"é\">", "&#xffffffff;", "<title>&#0;&é;</title>"] {
            meta(xml);
        }
    }
}
