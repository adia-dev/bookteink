#!/usr/bin/env python3
"""Runs the built app on dessen's desktop runner against made-up cards, and checks what
it draws, opens and remembers. No real books: covers here are plain patterns.

    make test        (or: python3 tests/screens.py [name of one test])
"""
import json
import os
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
RUNNER = ROOT / "target/runner/build/dessen"
APP = ROOT / "dist/bookteink/app.bin"
COVER = b"MSC1" + struct.pack("<HH", 116, 160) + b"\xaa" * (15 * 160)

NOW = 1_798_545_600  # Tuesday 29 December 2026, noon
LOG = ".crosspoint/reading_sessions.jsonl"


class Card:
    def __init__(self, folder):
        self.root = pathlib.Path(folder)
        self.now = NOW
        (self.root / ".dessen").mkdir()
        self.opened("")

    def series(self, path, names, cover=False):
        folder = self.root / path.strip("/")
        folder.mkdir(parents=True, exist_ok=True)
        for name in names:
            (folder / name).write_bytes(b"")
        if cover:
            (folder / ".cover.x4").write_bytes(COVER)

    def book(self, path, title=None, author="", series="", number="", about=""):
        """An EPUB that says this about itself; without a title, a damaged one."""
        file = self.root / path.strip("/")
        file.parent.mkdir(parents=True, exist_ok=True)
        if title is None:
            return file.write_bytes(b"PK\x03\x04 not a book" * 99)
        with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("META-INF/container.xml", '<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>')
            z.writestr("book.opf", f"""<package><metadata><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator>
                <dc:description>{about}</dc:description><meta name="calibre:series" content="{series}"/>
                <meta name="calibre:series_index" content="{number}"/></metadata></package>""")

    def opened(self, *rows):
        """What the firmware says was opened: (path, percent), newest first."""
        lines = [f"{path}\t{path.rsplit('/', 1)[1]}\t\t{percent}\n" for path, percent in filter(None, rows)]
        (self.root / ".dessen/shelf.tsv").write_text("".join(lines) or "\n")

    def read(self, *sessions, zone=0):
        """Adds to CrossPoint's log: (path, title, days ago, minutes, finished)."""
        log = self.root / LOG
        log.parent.mkdir(exist_ok=True)
        with log.open("a") as f:
            for path, title, ago, minutes, *done in sessions:
                f.write(json.dumps({"doc": "0" * 32, "start": NOW - ago * 86400, "secs": minutes * 60, "tz": zone, "from": 100,
                                    "to": 10000 if done else 5000, "title": title, "path": path, "clk": 1}, ensure_ascii=False, separators=(",", ":")) + "\n")

    def run(self, keys="", touch=True, screen="480x800", covers=False):
        env = dict(os.environ, DESSEN_FS_ROOT=str(self.root), DESSEN_SCREEN=screen, DESSEN_PSRAM="1", TZ="UTC", DESSEN_NOW=str(self.now),
                   DESSEN_BOARD="touch" if touch else "buttons", DESSEN_SNAPSHOT=str(self.root / "last.png"))
        if covers:
            env["DESSEN_COVERS"] = "1"
        done = subprocess.run([RUNNER, APP], input=keys.encode(), env=env, capture_output=True, timeout=30)
        self.out, self.err = done.stdout.decode(), done.stderr.decode()
        assert "panicked" not in self.err and "fault" not in self.err, self.err
        frames = self.out.split("\nrefresh")
        self.last = frames[-2] if len(frames) > 1 else ""
        return self

    def texts(self):
        return re.findall(r"^text -?\d+,-?\d+ (.*)$", self.last, re.M)

    def at(self, label):
        """Where to tap to hit this text."""
        x, y = re.search(rf"^text (-?\d+),(-?\d+) {re.escape(label)}$", self.last, re.M).groups()
        return f"t{int(x) + 5},{int(y) + 5};"

    def launched(self):
        return re.findall(r"\[launch ([^\]]*)\]", self.out)


# On a 480 by 800 screen.
FIRST = "t80,300;"  # the first tile
SECOND = "t240,300;"
RECENT, SERIES, BOOKS, MANGA, SEARCH = (f"t{x},206;" for x in (140, 220, 300, 380, 440))
PANEL = "t300,60;"
MENU = "t30,776;"
FULL = "t440,776;"


def chapters(name, first, last):
    return [f"{name} {n:03}.xtch" for n in range(first, last + 1)]


class Screens(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.card = Card(tmp.name)

    def shows(self, *wanted):
        for text in wanted:
            self.assertIn(text, self.card.texts())

    def test_empty_card(self):
        self.card.run()
        self.shows("0 books, 0 manga series", "Page 1 of 1")
        self.assertTrue(any("Nothing to read yet" in t for t in self.card.texts()))
        self.card.run("^v<>npct240,300;t240,20;" + RECENT + SERIES + BOOKS + MANGA + FULL + MENU + "t400,20;")  # nothing to turn, open or tap

    def test_one_series_no_cover(self):
        self.card.series("/Mangas/Solo", chapters("Solo", 1, 1))
        self.card.run()
        self.shows("0 books, 1 manga series", "Solo", "1")
        self.assertNotIn("bitmap", self.card.last)

    def test_covers(self):
        self.card.series("/Mangas/A", chapters("A", 1, 2), cover=True)
        self.card.series("/Mangas/B", chapters("B", 1, 2))
        covers = self.card.root / "app/covers"
        covers.mkdir(parents=True)
        (covers / "B.x4").write_bytes(COVER)
        self.assertEqual(self.card.run().last.count("bitmap"), 2)
        (covers / "B.x4").write_bytes(COVER[:-1])  # damaged: the plain tile
        self.assertEqual(self.card.run().last.count("bitmap"), 1)

    def test_other_folders_and_nesting(self):
        self.card.series("/Reading/Manga/Shonen/Deep", chapters("Deep", 1, 3))
        self.card.series("/mangas/Real", ["Real 001.xtc", "._Real 001.xtc", "notes.txt"])
        self.card.series("/plugins/x", ["y.xtch"])
        self.card.series("/crash", ["crash_report_1.txt"])
        self.card.run()
        self.shows("1 book, 2 manga series", "notes", "Deep", "3", "Real", "1")

    def test_many_series_and_paging(self):
        for n in range(1, 47):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 3), cover=True)
        self.card.run()
        self.shows("Page 1 of 8", "S1", "S6")
        for keys in ("^", "n", "t340,776;"):  # swipes, side keys and arrows turn pages
            self.shows_after(keys, "Page 2 of 8", "S7", "S12")
            self.card.run("v" if keys != "v" else "")
            self.card.run("b")
            (self.card.root / "app/view.txt").unlink(missing_ok=True)
        self.shows_after("^^^^^^^", "Page 8 of 8", "S46")
        self.shows_after("^^^^^^^^", "Page 1 of 8")
        self.shows_after("v", "Page 8 of 8")
        self.shows_after(FULL, "Page 1 of 6", "S9")

    def shows_after(self, keys, *wanted):
        self.card.run(keys)
        self.shows(*wanted)

    def test_long_series(self):
        path = "/Mangas/Long Runner"
        self.card.series(path, chapters("Long Runner", 1, 300))
        self.card.opened((f"{path}/Long Runner 150.xtch", 30), (f"{path}/Long Runner 149.xtch", 100))
        self.card.run(FIRST)
        self.shows("Long Runner", "Chapter 150", "30%", "Chapter 149", "Read")
        self.assertEqual(self.card.run(FIRST + "^" * 40).texts()[-1], "Chapter 300")
        self.card.run(FIRST + "v" * 40)
        self.shows("Chapter 1")

    def test_opens_what_was_tapped(self):
        self.card.series("/Mangas/A", chapters("A", 1, 12))
        self.card.run(FIRST)
        y = int(re.search(r"text \d+,(\d+) Chapter 3$", self.card.last, re.M)[1])
        self.card.run(f"{FIRST}t100,{y + 5};")
        self.assertEqual(self.card.launched(), ["reader /Mangas/A/A 003.xtch"])

    def test_reading_on(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.series("/Mangas/B", chapters("B", 1, 5))
        self.card.run(FIRST + "t100,70;")
        self.assertEqual(self.card.launched(), ["reader /Mangas/A/A 001.xtch"])
        # Finished it: back in the series, at the next chapter.
        self.card.opened(("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("A", "Read", "Chapter 2")
        self.assertNotIn("Refresh", self.card.texts())
        # Only that once; the grid counts it.
        self.card.run()
        self.shows("1/5", "5", "Finished", "100%", "A", "Chapter 1", "1 of 5 chapters read")
        # The top bar reopens it, and starting it again makes it unread.
        self.assertEqual(self.card.run(PANEL).launched(), ["reader /Mangas/A/A 001.xtch"])
        self.card.opened(("/Mangas/A/A 001.xtch", 10))
        self.card.run("b")
        self.card.run()
        self.assertNotIn("1/5", self.card.texts())

    def test_reading_on_in_the_reader(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run(FIRST + "t100,70;")
        self.card.opened(("/Mangas/A/A 002.xtch", 20), ("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("A", "Read", "20%", "Chapter 2")

    def test_a_book_read_elsewhere(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run(FIRST + "t100,70;")
        self.card.opened(("/Books/Dune.epub", 12), ("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("Reading", "12%", "Dune.epub", "1/5")
        self.assertEqual(self.card.run(PANEL).launched(), ["reader /Books/Dune.epub"])

    def test_grouped_files(self):
        self.card.series("/Mangas/G", ["G 026-050.xtch", "G 001-025.xtch"])
        self.card.run()
        self.shows("2")
        self.card.run(FIRST)
        self.shows("Chapters 1-25", "Chapters 26-50")

    def test_names(self):
        long = "The Extraordinarily Long And Winding Title Of A Story That Never Seems To End " * 2
        self.card.series(f"/Mangas/{long.strip()}", [f"{long.strip()} 001.xtch"])
        self.card.series("/Mangas/Pokémon Évoli", ["Pokémon Évoli 001 - Ça.xtch"])
        self.card.series("/Mangas/東京喰種", ["東京喰種 001.xtch"])
        self.card.run()
        self.shows("Pokémon Évoli", "東京喰種")
        self.card.run(FIRST)
        self.shows("Pokémon Évoli", "Chapter 1 - Ça")
        self.card.run(SECOND)
        self.shows("Chapter 1")

    def test_refresh(self):
        self.card.series("/Mangas/A", chapters("A", 1, 2))
        self.card.opened(("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.card.series("/Mangas/New", chapters("New", 1, 2))
        self.assertNotIn("New", self.card.run().texts())
        self.refresh()
        self.shows("New", "A", "1/2")
        self.card.run()
        self.shows("New", "1/2")

    def choose(self, label, before=""):
        """Opens the menu and taps one of its lines."""
        self.card.run(before + MENU)
        return self.card.run(before + MENU + self.card.at(label))

    def refresh(self):
        return self.choose("Refresh")

    def test_series_removed(self):
        self.card.series("/Mangas/A", chapters("A", 1, 1))
        self.card.series("/Mangas/B", chapters("B", 1, 1))
        self.card.run()
        (self.card.root / "Mangas/A/A 001.xtch").unlink()
        self.card.run(FIRST)
        self.assertTrue(any("not on the card" in t for t in self.card.texts()))
        self.card.run(FIRST + "c")  # looked again, then back on the grid without it
        self.shows("B")

    def test_damaged_memory(self):
        self.card.series("/Mangas/A", chapters("A", 1, 2))
        self.card.run()
        for name in ("shelf.idx", "books.idx", "progress.bin", "order.txt", "view.txt", "opened"):
            (self.card.root / "app" / name).write_bytes(b"\xff\x00junk")
        self.card.run()
        self.shows("A", "2")

    def test_menu(self):
        for label, place in (("Files", 0), ("Library", 1), ("Plugins", 2), ("File Transfer", 4), ("Settings", 5)):
            self.assertEqual(self.choose(label).launched(), [f"home {place}"])
        self.assertNotIn("Settings", self.card.run(MENU + "t400,500;").texts())  # a tap beside it closes it

    def test_buttons_only(self):
        for name in "AB":
            self.card.series(f"/Mangas/{name}", chapters(name, 1, 3))
        self.assertEqual(self.card.run("ncnc", touch=False).launched(), ["reader /Mangas/B/B 002.xtch"])
        # On from the last tile to the menu, and into it.
        self.assertEqual(self.card.run("nncnc", touch=False).launched(), ["home 0"])
        # Up from the first tile: search, then the tabs.
        self.card.run("ppc", touch=False)
        self.shows("A", "B")

    def test_back(self):
        self.card.series("/Mangas/A", chapters("A", 1, 3))
        for back in ("b", "t20,20;"):
            self.card.run(FIRST + back)
            self.shows("Home")

    def test_no_needless_refresh(self):
        self.card.series("/Mangas/A", chapters("A", 1, 3))
        self.card.run()
        for keys in ("", FIRST):
            quiet = self.card.run(keys).out.count("\nrefresh")
            self.assertEqual(self.card.run(keys + "^vnpt240,740;").out.count("\nrefresh"), quiet)

    def test_back_turns_pages_before_leaving(self):
        for n in range(20):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 1))
        self.card.run("^^b")
        self.shows("Page 2 of 4")
        (self.card.root / "app/view.txt").unlink(missing_ok=True)
        self.assertEqual(self.card.run("^bbt240,20;").texts(), self.card.run().texts())

    def test_never_touches_manga(self):
        self.card.series("/Mangas/A", chapters("A", 1, 30), cover=True)
        def state():
            return sorted((str(p), p.stat().st_mtime_ns) for p in (self.card.root / "Mangas").rglob("*"))
        before = state()
        self.card.run(FIRST + "^vb" + MENU + "t100,700;" + FIRST + "t100,70;")
        self.assertEqual(state(), before)

    def test_other_screens(self):
        for n in range(20):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 3), cover=True)
        for screen in ("528x792", "800x480", "1448x1072"):
            self.shows_on(screen)

    def shows_on(self, screen):
        self.card.run(screen=screen)
        self.shows("S0", "3", "Home")
        width, height = map(int, screen.split("x"))
        for x, y in re.findall(r"^text (-?\d+),(-?\d+)", self.card.last, re.M):
            self.assertTrue(0 <= int(x) < width and 0 <= int(y) < height)


class Books(Screens):
    """The same card, with books on it."""

    def library(self):
        self.card.book("/Books/b.epub", "The Second", "Ann Author", "The Set", "2", "What happens next.")
        self.card.book("/Books/a.epub", "Zero Hour", "Ann Author", "The Set", "1")
        self.card.book("/Books/deep/c.epub", "Alone", "Bo Writer")
        self.card.series("/Mangas/M", chapters("M", 1, 3), cover=True)

    def test_books_and_manga_together(self):
        self.library()
        self.card.run()
        self.shows("3 books, 1 manga series", "Alone", "M", "The Set", "2")
        self.assertNotIn("Zero Hour", self.card.texts())
        self.shows_after(BOOKS, "Alone", "The Second", "Zero Hour")
        self.assertNotIn("M", self.card.texts())
        self.shows_after(MANGA, "M")
        self.assertNotIn("Alone", self.card.texts())
        self.shows_after(SERIES, "M", "The Set")
        self.assertNotIn("Alone", self.card.texts())

    def test_volumes(self):
        self.library()
        self.card.opened(("/Books/a.epub", 100))
        self.card.run(FIRST)  # read last, so it comes first
        self.shows("The Set", "1. Zero Hour", "Read", "2. The Second")
        self.assertEqual(self.card.run(FIRST + self.card.at("2. The Second")).launched(), ["reader /Books/b.epub"])
        # Read some of it: back in the series, once.
        self.card.opened(("/Books/b.epub", 40), ("/Books/a.epub", 100))
        self.card.run()
        self.shows("2. The Second", "40%")
        self.card.run()
        self.shows("Reading", "The Second", "Ann Author, The Set 2", "What happens next.", "40%", "1/2")

    def test_a_single_book_comes_back_home(self):
        self.library()
        self.assertEqual(self.card.run(FIRST).launched(), ["reader /Books/deep/c.epub"])
        self.card.opened(("/Books/deep/c.epub", 7))
        self.card.run()
        self.shows("Home", "Alone", "Bo Writer", "7%")

    def test_recent(self):
        self.library()
        self.card.opened(("/Mangas/M/M 002.xtch", 30), ("/Books/a.epub", 100), ("/gone.epub", 5))
        self.card.run(RECENT)
        self.shows("Chapter 2", "30%", "Zero Hour", "100%", "gone.epub", "5%")
        self.assertEqual(self.card.run("t200,410;").launched(), ["reader /Books/a.epub"])

    def test_search(self):
        self.library()
        self.card.run(SEARCH + "\n")  # nothing typed: nothing changes
        self.shows("Alone", "The Set")
        for query, found, not_found in (("writer", "Alone", "The Set"), ("ZERO", "Zero Hour", "Alone"), ("set", "The Set", "Alone")):
            self.search(query)
            self.shows(found)
            self.assertNotIn(not_found, self.card.texts())
        self.search("xyzzy")
        self.shows("Nothing found.")
        self.search("zero", "b")  # Back leaves the search first
        self.shows("Alone", "The Set")

    def search(self, query, after=""):
        self.card.run(f"{SEARCH}{query}\n{after}")

    def test_view_is_remembered(self):
        self.library()
        self.card.run(BOOKS + FULL)
        self.card.run()
        self.shows("Alone", "Zero Hour")
        self.assertNotIn("3 books, 1 manga series", self.card.texts())
        self.card.run("t440,776;")
        self.shows("3 books, 1 manga series")

    def test_damaged_and_plain_files(self):
        self.card.book("/Books/Broken One.epub")
        self.card.series("/Books", ["Empty.epub", "Notes.md", "Story.TXT", "Paper.pdf"])
        self.card.run(covers=True)
        self.shows("4 books, 0 manga series", "Broken One", "Empty", "Notes", "Story")

    def test_covers_of_books(self):
        self.library()
        self.assertEqual(self.card.run(BOOKS, covers=True).last.count("bitmap"), 3)
        self.assertEqual(self.card.run(BOOKS).last.count("bitmap"), 0)

    def test_refresh_reads_changed_books(self):
        self.library()
        self.card.run()
        self.card.book("/Books/deep/c.epub", "Alone No More", "Bo Writer")
        self.card.book("/Books/new.epub", "Newcomer")
        self.assertIn("Alone", self.card.run().texts())
        self.refresh()
        self.shows("Alone No More", "Newcomer")
        (self.card.root / "Books/new.epub").unlink()
        self.refresh()
        self.assertNotIn("Newcomer", self.card.texts())

    def test_upgrade_from_0_1(self):
        """The first version's files: its progress and series stay, books are added."""
        self.library()
        (self.card.root / "Mangas/M/M 001.xtch").touch()
        self.card.opened(("/Mangas/M/M 001.xtch", 100))
        self.card.run()
        kept = (self.card.root / "app/progress.bin").read_bytes()
        for name in ("books.idx", "order.txt", "view.txt"):
            (self.card.root / "app" / name).unlink(missing_ok=True)
        self.card.opened()
        self.card.run()
        self.shows("1/3", "Alone")
        self.assertEqual((self.card.root / "app/progress.bin").read_bytes()[:4], kept[:4])

    # ---- the first start under the new name ----

    def from_manga_shelf(self, *leave_out):
        """A card where the app ran as Manga Shelf, and has not run as Bookteink yet."""
        self.library()
        self.card.opened(("/Mangas/M/M 001.xtch", 100), ("/Books/a.epub", 100), ("/Books/deep/c.epub", 40))
        self.card.run(BOOKS)
        (self.card.root / "Mangas/M/.cover.x4").unlink()
        old = (self.card.root / "app").rename(self.card.root / "manga-shelf")
        (old / "app.bin").write_bytes(b"the old app")
        (old / "covers").mkdir()
        (old / "covers/M.x4").write_bytes(COVER)
        self.as_0_2_wrote(old)
        for name in leave_out:
            (old / name).unlink()
        self.card.opened()  # the firmware no longer lists or knows any of it
        return old

    def as_0_2_wrote(self, folder):
        """Turns the app's files into those of 0.2: no lengths and sums, blurbs in the lines."""
        for name in ("stats.bin", "covers.bin"):
            (folder / name).unlink(missing_ok=True)
        body = (folder / "shelf.idx").read_text().split("\n", 1)[1]
        (folder / "shelf.idx").write_text("manga-shelf 1\n" + body)
        data = (folder / "books.idx").read_bytes()
        end = data.index(b"\n") + 1
        at = end + int(data[:end].split()[2])
        lines = []
        for line in data[end:at].decode().splitlines():
            path, size, about, *rest = line.split("\t")
            lines.append("\t".join([path, size, "1", *rest, data[at:at + int(about)].decode()]) + "\n")
            at += int(about)
        (folder / "books.idx").write_text("books 1\n" + "".join(lines))
        (folder / "progress.bin").write_bytes((folder / "progress.bin").read_bytes()[:-4])
        if (folder / "view.txt").exists():
            (folder / "view.txt").write_text((folder / "view.txt").read_text().rsplit(" ", 1)[0])

    def state(self, folder):
        return {p.relative_to(folder): (p.stat().st_mtime_ns, p.is_file() and p.read_bytes()) for p in folder.rglob("*")}

    def test_takes_over_from_manga_shelf(self):
        old = self.from_manga_shelf()
        before = self.state(old)
        out = self.card.run().out
        self.assertNotIn("Looking for books", out)  # no search of the card
        self.assertNotIn("Checking what you have read", out)
        self.shows("Alone", "Zero Hour")
        self.assertNotIn("M", self.card.texts())  # still on the tab that was open
        self.card.run("t60,206;")
        self.shows("1/3", "1/2")
        self.assertEqual(self.card.last.count("bitmap"), 1)  # the old folder's cover
        self.assertEqual(self.state(old), before)
        self.assertEqual((self.card.root / "app/progress.bin").read_bytes()[:-4], (old / "progress.bin").read_bytes())
        self.assertEqual((self.card.root / "app/order.txt").read_bytes(), (old / "order.txt").read_bytes())

    def test_takes_over_only_once(self):
        old = self.from_manga_shelf()
        self.card.run()
        self.card.opened(("/Mangas/M/M 002.xtch", 100), ("/Mangas/M/M 001.xtch", 100))
        self.card.run("t60,206;")
        self.shows("2/3")
        (old / "progress.bin").write_bytes(b"MSP1")
        self.card.opened()
        self.card.run()
        self.shows("2/3")
        # And without the old folder, all but its covers is still there.
        old.rename(self.card.root / "elsewhere")
        self.card.run()
        self.shows("2/3", "1/2")

    def test_takes_over_from_0_1(self):
        """The first version knew no books: they are read, manga progress stays."""
        old = self.from_manga_shelf("books.idx", "order.txt", "view.txt")
        before = self.state(old)
        self.card.run()
        self.shows("1/3", "Alone", "The Set")
        self.assertEqual(self.state(old), before)

    def test_damaged_manga_shelf_folder(self):
        old = self.from_manga_shelf()
        good = {p.name: p.read_bytes() for p in old.iterdir() if p.is_file()}
        for damage in (lambda d: b"", lambda d: b"\xff\x00junk", lambda d: d[:-1], lambda d: d + b"\xff"):
            for name in ("shelf.idx", "books.idx", "progress.bin", "order.txt", "view.txt"):
                (old / name).write_bytes(damage(good[name]))
            (old / "covers/M.x4").write_bytes(damage(COVER))
            before = self.state(old)
            for file in (self.card.root / "app").glob("*"):
                file.unlink()
            self.card.run("t60,206;")
            self.shows("Alone", "M", "The Set")
            self.assertEqual(self.card.last.count("bitmap"), 0)
            self.assertEqual(self.state(old), before)
        # One damaged file does not cost the others.
        for name, data in good.items():
            (old / name).write_bytes(data)
        (old / "shelf.idx").write_bytes(b"junk")
        for file in (self.card.root / "app").glob("*"):
            file.unlink()
        self.card.opened(("/Mangas/M/M 001.xtch", 100), ("/Books/a.epub", 100))
        self.card.run("t60,206;")
        self.shows("1/3", "1/2")

    def test_odd_manga_shelf_folder(self):
        self.library()
        old = self.card.root / "manga-shelf"
        old.mkdir()  # nothing in it
        self.card.run()
        self.shows("Alone", "M")
        old.rmdir()
        old.write_bytes(b"a file")
        for file in (self.card.root / "app").glob("*"):
            file.unlink()
        self.card.run()
        self.shows("Alone", "M")
        self.assertEqual(old.read_bytes(), b"a file")

    def test_own_memory_wins_over_manga_shelf(self):
        self.library()
        self.card.run()
        kept = (self.card.root / "app/progress.bin").read_bytes()
        (self.card.root / "manga-shelf").mkdir()
        (self.card.root / "manga-shelf/progress.bin").write_bytes(b"MSP1" + b"\x01\x02\x03\x04\x64")
        self.card.run()
        self.assertEqual((self.card.root / "app/progress.bin").read_bytes(), kept)

    def test_blurbs_cut_off(self):
        self.library()
        self.card.opened(("/Books/b.epub", 5))
        self.card.run()
        self.shows("What happens next.")
        file = self.card.root / "app/books.idx"
        file.write_bytes(file.read_bytes()[:-5])
        self.card.run()
        self.shows("The Second", "Alone")
        self.card.run()
        self.shows("What happens next.")

    def test_long_titles(self):
        self.card.book("/a.epub", "Extraordinary " * 30, "Someone " * 30, "Series " * 30, "1", "Words and " * 90)
        self.card.opened(("/a.epub", 50))
        for screen in ("480x800", "528x792", "800x480"):
            self.card.run(screen=screen)
            self.card.run(RECENT, screen=screen)

    def test_buttons_on_books(self):
        self.library()
        self.assertEqual(self.card.run("c", touch=False).launched(), ["reader /Books/deep/c.epub"])


class ReadingStats(Screens):
    def reading(self):
        self.card.series("/Mangas/Fox", chapters("Fox", 1, 3))
        self.card.read(("/Books/old.epub", "Old Book", 40, 90, True), ("/Books/a.epub", "Zero Hour", 2, 60), ("/Mangas/Fox/Fox 001.xtch", "Fox 001", 1, 10, True),
                       ("/Mangas/Fox/Fox 002.xtch", "Fox 002", 0, 15, True), ("/Books/a.epub", "Zero Hour", 0, 10))

    def stats(self, keys=""):
        self.card.run(MENU)
        self.open = MENU + self.card.at("Reading Stats")
        return self.card.run(self.open + keys)

    def then(self, label):
        """Taps something on the screen that is there now."""
        self.open += self.card.at(label)
        return self.card.run(self.open)

    def test_nothing_read_yet(self):
        self.stats()
        self.assertTrue(any("Nothing here yet" in t for t in self.card.texts()), self.card.texts())
        self.card.now = 5  # as after a flat battery
        self.stats()
        self.assertTrue(any("clock is not set" in t for t in self.card.texts()), self.card.texts())
        self.card.run(self.open + "b")
        self.shows("Home")

    def test_calendar(self):
        self.reading()
        self.stats()
        self.shows("25m", "35m", "3 days", "December 2026, 1h 35m", "29 December: 25m", "Fox, 1 chapter", "15m", "Zero Hour", "10m")
        self.then("27")
        self.shows("27 December: 1h 00m", "Zero Hour")
        self.then("28")
        self.shows("28 December: 10m", "Fox, 1 chapter")
        self.then("3")
        self.shows("3 December: nothing read")
        for swipe in "vv>":  # November, and no further: nothing was read before
            self.open += swipe
            self.card.run(self.open)
            self.shows("November 2026, 1h 30m", "19 November: 1h 30m", "Old Book, finished")
        self.card.run(self.open + "^^^")
        self.shows("December 2026, 1h 35m")

    def test_trend_and_titles(self):
        self.reading()
        self.stats()
        self.then("Trend")
        self.shows("Last 12 weeks: 3h 05m", "Last 12 months: 3h 05m", "Feb", "Dec", "2h")
        self.then("Titles")
        self.shows("3h 05m on 4 days, 3 titles", "Old Book", "Finished", "Zero Hour", "1h 10m", "Fox", "2 chapters finished", "25m")

    def test_goal_and_home_line(self):
        self.reading()
        self.card.opened(("/Mangas/Fox/Fox 002.xtch", 100))
        self.card.run()
        self.shows("25m today, 3-day streak")
        self.stats()
        self.then("Set a daily goal")
        self.then("30 minutes a day")
        self.shows("Daily goal 30m")
        self.card.run()
        self.shows("25/30m today, 3-day streak")
        self.card.now += 86400  # not read yet today: the streak still stands
        self.card.run()
        self.shows("0/30m today, 3-day streak")
        self.card.now += 86400
        self.card.run()
        self.shows("0/30m today")
        self.stats()
        self.shows("0 days", "3 days")

    def test_reads_only_what_is_new(self):
        self.reading()
        self.card.run()
        kept = (self.card.root / "app/stats.bin").read_bytes()
        self.card.run()
        self.assertEqual((self.card.root / "app/stats.bin").read_bytes(), kept)
        self.card.read(("/Books/b.epub", "Newer", 0, 5))
        self.stats()
        self.shows("29 December: 30m", "Newer")
        # Damaged, it is made again; and so it is for another log, longer or shorter.
        for damage in (b"", b"BKT1", kept[:-1], b"\xff" * 400):
            (self.card.root / "app/stats.bin").write_bytes(damage)
            self.stats()
            self.shows("29 December: 30m", "Newer")
        (self.card.root / LOG).unlink()
        self.card.read(("/Books/b.epub", "Alone", 0, 7))
        self.stats()
        self.shows("29 December: 7m", "Alone")
        # A log that is gone takes nothing with it.
        (self.card.root / LOG).unlink()
        self.stats()
        self.shows("29 December: 7m")

    def test_long_and_broken_logs(self):
        self.reading()
        with (self.card.root / LOG).open("ab") as f:
            f.write(b"x" * 600_000 + b"\n\xff\xfe{\n" + b'{"start":1}\n')
        self.card.read(*[(f"/Books/{n % 400}.epub", f"Book {n % 400}", n % 700, 1) for n in range(6000)])
        with (self.card.root / LOG).open("ab") as f:
            f.write(b'{"doc":"half a li')
        self.stats()
        self.then("Titles")
        self.shows("103h on 700 days, 403 titles")
        self.open += "^"
        self.card.run(self.open)
        self.assertTrue(any(t.startswith("2/") for t in self.card.texts()))

    def test_chapters_read_outside_the_app(self):
        """More than the ten the firmware remembers: the log knows the rest."""
        self.card.series("/Mangas/Fox", chapters("Fox", 1, 20))
        self.card.run()
        progress = [(f"/Mangas/Fox/Fox {n:03}.xtch", 100) for n in range(1, 16)]
        self.card.opened(*progress[::-1])
        self.card.read(*[(path, "", 0, 3, True) for path, _ in progress])
        self.card.run()
        self.shows("15/20")

    def test_buttons_and_screens(self):
        self.reading()
        for screen in ("480x800", "528x792", "800x480", "1448x1072"):
            for keys, wanted in (("", "Calendar"), ("p", "November 2026, 1h 30m"), ("pn", "December 2026, 1h 35m"), ("c", "Last 12 weeks: 3h 05m"),
                                 ("cc", "Old Book"), ("ccc", "December 2026, 1h 35m"), ("b", "Home")):
                self.card.run("ncc" + keys, touch=False, screen=screen)  # past the only series, to the menu
                self.shows(wanted)


# Not twice.
for name in [n for n in vars(Screens) if n.startswith("test_")]:
    for one in range(2):
        if name not in vars((Books, ReadingStats)[one]):
            setattr((Books, ReadingStats)[one], name, None)


if __name__ == "__main__":
    unittest.main()
