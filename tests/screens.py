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
        books = [{"path": path, "title": path.rsplit("/", 1)[1], "author": "", "coverBmpPath": ""} for path, _ in filter(None, rows)]
        (self.root / ".crosspoint").mkdir(exist_ok=True)
        (self.root / ".crosspoint/recent.json").write_text(json.dumps({"books": books}, ensure_ascii=False, separators=(",", ":")))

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
                   DESSEN_BOARD="touch" if touch else "buttons", DESSEN_SNAPSHOT=str(self.root / "last.png"), DESSEN_SEED="7")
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
HOLD = "T80,300;"
JUMP = "t240,776;"
RECENT, SERIES, BOOKS, MANGA, SEARCH = (f"t{x},206;" for x in (122, 196, 270, 343, 402))
PANEL = "t300,60;"
LIST = "t300,125;"  # the chapters of the series in the panel
CONTINUE = "t240,770;"
MENU = "t30,776;"
VIEW, WIDGETS = "t446,206;", "t440,776;"
# In the dialog that opens, line by line: looks, orders, and what to leave out.
FULL, UNFULL = VIEW + "t330,607;", "t446,30;t330,432;"  # its last line on a tab with books: without the current book


def chapters(name, first, last):
    return [f"{name} {n:03}.xtch" for n in range(first, last + 1)]


def total(data):
    """The app's own sum of bytes."""
    words = len(data) // 4
    h = len(data)
    for v in [*data[words * 4:], *struct.unpack(f"<{words}I", data[:words * 4])]:
        h = (h ^ v) * 0x01000193 & 0xffffffff
        h = (h << 5 | h >> 27) & 0xffffffff
    return h


def summed(data):
    return data + struct.pack("<I", total(data))


def path_hash(path):
    h = 0x811c9dc5
    for b in path.encode():
        h = (h ^ b) * 0x01000193 & 0xffffffff
    return h


def parts(folder):
    """What kept.bin holds: marks, progress, order, series, stats, covers, blurb."""
    data = (folder / "kept.bin").read_bytes()
    count = struct.unpack_from("<I", data, 4)[0]
    at, out = 8 + 4 * count, []
    for length in struct.unpack_from(f"<{count}I", data, 8):
        out.append(data[at:at + length])
        at += length
    return out


def as_0_5_wrote(folder):
    """Turns the app's files into the many that 0.3 to 0.5 kept."""
    _, progress, order, series, stats, *_ = parts(folder)
    (folder / "progress.bin").write_bytes(progress)
    (folder / "order.txt").write_bytes(order + b"\n" if order else b"")
    (folder / "shelf.idx").write_bytes(series)
    (folder / "stats.bin").write_bytes(stats)
    view = (folder / "session.txt").read_text().split("\n")[1] if (folder / "session.txt").exists() else "0 0 0 0"
    (folder / "view.txt").write_text(" ".join(view.split()[:4]))
    for file in ("kept.bin", "session.txt", "marks.bin", *(p.name for p in folder.glob("covers-*.pak"))):
        (folder / file).unlink(missing_ok=True)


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
        self.card.run("^v<>npct240,300;t240,20;" + RECENT + SERIES + BOOKS + MANGA + VIEW + "t20,700;" + MENU + "t400,20;")  # nothing to turn, open or tap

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
        (covers / "B.x4").write_bytes(COVER[:-1])  # damaged: the plain tile, once it is looked at again
        self.assertEqual(self.card.run().last.count("bitmap"), 2)
        self.refresh()
        self.assertEqual(self.card.last.count("bitmap"), 1)
        self.assertEqual(self.card.run().last.count("bitmap"), 1)
        # A cover's own copy that is lost or damaged is made again.
        pak = self.card.root / "app/covers-0.pak"
        for damage in (b"", b"\xff" * 999, pak.read_bytes()[:-1]):
            pak.write_bytes(damage)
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
            (self.card.root / "app/session.txt").unlink(missing_ok=True)
        self.shows_after("^^^^^^^", "Page 8 of 8", "S46")
        self.shows_after("^^^^^^^^", "Page 1 of 8")
        self.shows_after("v", "Page 8 of 8")
        self.shows_after(VIEW + "t330,452;", "Page 1 of 6", "S9")

    def shows_after(self, keys, *wanted):
        self.card.run(keys)
        self.shows(*wanted)

    def test_long_series(self):
        path = "/Mangas/Long Runner"
        self.card.series(path, chapters("Long Runner", 1, 300))
        self.card.opened((f"{path}/Long Runner 150.xtch", 30), (f"{path}/Long Runner 149.xtch", 100))
        self.card.run(LIST)
        self.shows("Long Runner", "Chapter 150", "30%", "Chapter 149", "Read", "Continue: Chapter 150")
        self.card.run(LIST + "^" * 40)
        self.shows("Chapter 300", "Continue: Chapter 150")
        self.card.run(LIST + "v" * 40)
        self.shows("Chapter 1")
        self.assertEqual(self.card.run(LIST + "vv" + CONTINUE).launched(), [f"reader {path}/Long Runner 150.xtch"])
        (self.card.root / "app/session.txt").unlink()
        # The page mark leads to any page, by the number of its first chapter.
        jump = LIST + "t440,20;"
        self.card.run(jump)
        self.shows("1", "15")
        self.card.run(jump + self.card.at("15"))
        self.shows("Chapter 15")
        self.assertNotIn("Chapter 14", self.card.texts())
        self.card.run(jump + "t20,20;")  # beside it: nothing happens
        self.shows("Chapter 150")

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
        self.shows("1/5", "5", "Finished", "A", "Chapter 1", "Read. Tap for the next chapter")
        self.assertEqual(self.card.run(PANEL).launched(), ["reader /Mangas/A/A 002.xtch"])
        self.card.opened(("/Mangas/A/A 001.xtch", 10))
        self.card.run("b")
        self.card.run()
        self.shows("0/5", "10%")
        self.assertEqual(self.card.run(PANEL).launched(), ["reader /Mangas/A/A 001.xtch"])

    def test_reading_on_in_the_reader(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run(FIRST + "t100,70;")
        self.card.opened(("/Mangas/A/A 002.xtch", 20), ("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("A", "Read", "20%", "Chapter 2")

    def test_home_key_leaves_the_series(self):
        """It starts the app again: the first time in the series, then in the library."""
        self.card.series("/Mangas/A", chapters("A", 1, 30))
        self.card.series("/Mangas/B", chapters("B", 1, 2))
        self.card.run(FIRST + "t100,70;")
        # Chapter after chapter, each from the list and back: more than CrossPoint lists.
        read = []
        for n in range(1, 14):
            read.insert(0, (f"/Mangas/A/A {n:03}.xtch", 100))
            self.card.opened(*read[:10])
            self.assertEqual(self.card.run(CONTINUE).launched(), [f"reader /Mangas/A/A {n + 1:03}.xtch"])
        self.card.opened(("/Mangas/A/A 014.xtch", 50), *read[:9])
        self.card.run()
        self.shows("50%", "Continue: Chapter 14")
        self.card.run()
        self.shows("13/30", "50%", "Home")
        self.card.run("b")  # out of the app; what was learned is kept
        self.card.opened(("/Mangas/B/B 001.xtch", 100))
        self.card.run()
        self.shows("13/30", "1/2")

    def test_series_left_for_a_book(self):
        """What the quick starts learned is there too when something else was opened since."""
        self.card.series("/Mangas/A", chapters("A", 1, 30))
        self.card.run(FIRST + "t100,70;")
        for n in range(1, 14):
            self.card.opened((f"/Mangas/A/A {n:03}.xtch", 100))
            self.card.run(CONTINUE)
        self.card.opened(("/x.epub", 3))
        self.card.run()
        self.shows("13/30")

    def test_without_the_list_of_recent_files(self):
        """Should CrossPoint keep it elsewhere one day, it is asked for."""
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        for text in (None, "", "[]", '{"books":[{"path":"/Mangas/A/A 0'):
            self.card.run(MANGA + FIRST + "t100,70;")
            self.card.opened(("/Mangas/A/A 002.xtch", 30), ("/Mangas/A/A 001.xtch", 100))
            file = self.card.root / ".crosspoint/recent.json"
            file.unlink() if text is None else file.write_text(text)
            self.card.run()
            self.shows("Read", "30%", "Continue: Chapter 2")
            self.card.run("t49,206;")
            self.shows("Chapter 2", "1/5")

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

    def test_held(self):
        """Holding a cover: what is known of a title, and marking it."""
        path = "/Mangas/A"
        self.card.series(path, chapters("A", 1, 5), cover=True)
        self.card.series("/Mangas/B", chapters("B", 1, 2))
        self.card.run(HOLD)
        self.shows("Details", "A", "0 of 5 chapters read", "Start reading", "All chapters", "Mark all as read")
        self.assertNotIn("Mark all as unread", self.card.texts())
        self.assertEqual(self.card.run(HOLD + self.card.at("Start reading")).launched(), [f"reader {path}/A 001.xtch"])
        (self.card.root / "app/session.txt").unlink()
        self.card.run(HOLD)
        self.card.run(HOLD + self.card.at("All chapters"))
        self.shows("Chapter 5")
        self.card.run(HOLD)
        self.card.run(HOLD + self.card.at("Mark all as read"))
        self.shows("5 of 5 chapters read", "Mark all as unread")
        self.assertNotIn("Continue reading", self.card.texts())
        for _ in range(2):  # also after the memory of all else is gone
            self.card.run()
            self.shows("A", "B")
            self.assertNotIn("5", self.card.texts())  # a tick instead
            (self.card.root / "app/kept.bin").write_bytes(b"BKS1")
        # Read on after that, in CrossPoint: that counts again.
        self.card.opened((f"{path}/A 003.xtch", 20))
        self.card.run()
        self.shows("4/5", "20%", "Chapter 3")
        self.card.run("T300,60;")
        self.card.run("T300,60;" + self.card.at("Mark all as unread"))
        self.shows("0 of 5 chapters read", "Start reading")
        self.card.run()
        self.shows("0/5", "0%")
        self.card.opened((f"{path}/A 003.xtch", 30))
        self.card.run()
        self.shows("0/5", "30%")

    def test_hold_a_chapter(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run(FIRST)
        third = self.card.at("Chapter 3").replace("t", "T")
        self.card.run(FIRST + third)
        self.shows("Mark as read", "Mark all up to here as read")
        self.card.run(FIRST + third + self.card.at("Mark all up to here as read"))
        self.shows("Read", "Continue: Chapter 4")
        self.card.run()
        self.shows("3/5")
        self.card.run(FIRST + third)
        self.card.run(FIRST + third + self.card.at("Mark as unread") + "b")
        self.shows("2/5")
        self.card.run(FIRST + third + "t5,5;")  # beside it: nothing happens, and Back is Back again
        self.shows("Chapter 3")
        self.card.run(FIRST + third + "t5,5;t5,20;")
        self.shows("Home")

    def test_view(self):
        for n, name in enumerate("ABCDEFGH"):
            self.card.series(f"/Mangas/{name}x", chapters(f"{name}x", 1, 1), cover=True)
        self.card.opened(("/Mangas/Hx/Hx 001.xtch", 50), ("/Mangas/Cx/Cx 001.xtch", 100))
        self.card.run(MANGA + VIEW)
        self.shows("Sort by title", "Last read first", "Hide finished", "Show current book")
        self.assertNotIn("Sort by author", self.card.texts())
        self.card.run(MANGA + VIEW + self.card.at("Last read first"))
        tiles = [t for t in self.card.texts() if t.endswith("x")]
        self.assertEqual(tiles[1:4], ["Hx", "Cx", "Ax"])
        self.card.run(VIEW)
        self.card.run(VIEW + self.card.at("Hide finished"))
        self.assertNotIn("Cx", self.card.texts())
        self.card.run("t49,206;")
        self.assertNotIn("Cx", self.card.texts())
        self.assertEqual(self.card.texts().count("Hx"), 1)  # in the panel, so not below it too
        # Closing a dialog draws only what it was over.
        self.assertLess(self.card.run(VIEW + "t20,300;").last.count("bitmap"), 6)

    def test_jump_to_a_letter(self):
        for n in range(40):
            self.card.series(f"/Mangas/{'ABCDEFGHIJKLMNOPQRST'[n // 2]}{n}", chapters("x", 1, 1))
        self.card.run(MANGA + JUMP)
        self.shows("A", "M", "T")
        self.card.run(MANGA + JUMP + self.card.at("M"))
        self.shows("Page 5 of 7", "M24", "M25")
        self.card.run(MANGA + JUMP + "t5,300;t5,776;")  # beside it, then the menu
        self.shows("Settings")
        self.card.run(MANGA)
        self.shows("Page 1 of 7")
        self.card.run("t49,206;" + JUMP)
        self.shows("1", "7")
        self.card.run("t49,206;" + JUMP)
        self.card.run("t49,206;" + JUMP + self.card.at("7"))
        self.shows("Page 7 of 7")

    def test_left_from_0_5(self):
        """Its chapters made for panels count for the chapters, and are not on the shelf."""
        path = "/Mangas/Fox"
        self.card.series(path, chapters("Fox", 1, 6) + ["Fox 005.panels"], cover=True)
        self.card.series(path + "/Panels", chapters("Fox", 1, 3))
        self.card.series("/Mangas/Other", chapters("Other", 1, 2))
        self.card.opened((f"{path}/Panels/Fox 002.xtch", 100), (f"{path}/Panels/Fox 003.xtch", 40), (f"{path}/Fox 001.xtch", 100))
        self.card.read((f"{path}/Panels/Fox 002.xtch", "Fox 002", 0, 10, True), (f"{path}/Fox 001.xtch", "Fox 001", 1, 5, True))
        self.card.run()
        self.shows("2/6", "Chapter 2")
        self.assertNotIn("Panels", self.card.texts())
        app = self.card.root / "app"
        as_0_5_wrote(app)
        body = (app / "shelf.idx").read_bytes().split(b"\n", 1)[1].replace(b"/Mangas/Fox\t6\t2\t0\t1\n", b"/Mangas/Fox\t6\t0\t0\t1\tPanels\n")
        self.assertIn(b"Panels", body)
        (app / "shelf.idx").write_bytes(b"manga 2 %d %d\n" % (len(body), total(body)) + body)
        (app / "progress.bin").write_bytes(summed(b"MSP1"))
        # Chapter 5 was read inside the app, with 20 minutes of reading.
        place = struct.pack("<IHBB", path_hash(f"{path}/Fox 005.xtch"), 9, 0, 100)
        (app / "read.bin").write_bytes(summed(b"BKR1" + place))
        day = NOW // 86400
        folder = path.encode()
        title = struct.pack("<H", len(folder)) + folder + struct.pack("<H", 3) + b"Fox"
        (app / "mine.bin").write_bytes(summed(b"BKT1" + struct.pack("<IIIIHHIH", 0, 0, 1, 1, day, 0, 1200, 1) + title))
        for name in ("modes.bin", "recent.txt", "now"):
            (app / name).write_bytes(b"old")
        (app / "view.txt").write_text("4 0 0 30 1")
        self.card.opened((f"{path}/Fox 001.xtch", 100))
        recent = self.card.root / ".dessen/shelf.tsv"
        recent.write_text(recent.read_text() + "".join(f"{path}/Panels/Fox {n:03}.xtch\tx\t\t{p}\n" for n, p in ((2, 100), (3, 40))))
        self.card.run()
        self.shows("3/6", "30/30m today, 2-day streak")
        self.assertEqual(self.card.last.count("text"), self.card.run().last.count("text"))
        for name in ("modes.bin", "recent.txt", "now", "progress.bin", "shelf.idx", "stats.bin", "view.txt", "order.txt"):
            self.assertFalse((app / name).exists(), name)
        self.card.run(LIST)
        self.shows("40%", "Read", "Chapter 5", "Chapter 6", "Continue: Chapter 6")
        self.assertEqual(self.card.texts().count("Read"), 3)
        # And it stays so when the rest is forgotten.
        (app / "kept.bin").write_bytes(b"")
        self.card.run()
        self.shows("3/6", "30/30m today, 2-day streak")
        (self.card.root / "Mangas/Fox/Panels/Fox 001.xtch").unlink()
        self.refresh()
        self.assertNotIn("Panels", self.card.texts())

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
        for name in ("kept.bin", "books.idx", "session.txt", "marks.bin", "covers-0.pak"):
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
            self.assertEqual(self.card.run(keys + "^vnpt240,700;").out.count("\nrefresh"), quiet)

    def test_back_turns_pages_before_leaving(self):
        for n in range(20):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 1))
        self.card.run("^^b")
        self.shows("Page 2 of 4")
        (self.card.root / "app/session.txt").unlink(missing_ok=True)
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
        self.card.run(LIST)
        self.shows("The Set", "1. Zero Hour", "Read", "2. The Second")
        self.assertEqual(self.card.run(LIST + self.card.at("2. The Second")).launched(), ["reader /Books/b.epub"])
        # Read some of it: back in the series, once.
        self.card.opened(("/Books/b.epub", 40), ("/Books/a.epub", 100))
        self.card.run()
        self.shows("2. The Second", "40%")
        self.card.run()
        self.shows("Reading", "The Set", "The Second", "40%", "1/2")
        self.card.run(BOOKS + SECOND.replace("t", "T"))
        self.shows("Details", "The Second", "Ann Author", "The Set 2", "What happens next.", "40% read", "Continue reading", "Mark as read", "Mark as unread")
        self.card.run("T300,60;")
        self.shows("The Set", "1 of 2 volumes read", "All volumes")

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
        self.assertEqual(self.card.run("t200,270;").launched(), ["reader /Books/a.epub"])

    def test_search(self):
        self.library()
        self.card.run(SEARCH + "\n")  # nothing typed: nothing changes
        self.shows("Alone", "The Set")
        for query, found, not_found in (("writer", "Alone", "The Set"), ("ZERO", "Zero Hour", "Alone"), ("set", "The Set", "Alone")):
            self.search(query)
            self.shows(found)
            self.assertNotIn(not_found, self.card.texts())
        self.search("xyzzy")
        self.shows("0 titles")
        self.assertTrue(any("Nothing found for “xyzzy”" in t for t in self.card.texts()))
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
        self.card.run(UNFULL)
        self.shows("3 books, 1 manga series")

    def test_damaged_and_plain_files(self):
        self.card.book("/Books/Broken One.epub")
        self.card.series("/Books", ["Empty.epub", "Notes.md", "Story.TXT", "Paper.pdf"])
        self.card.run(covers=True)
        self.shows("4 books, 0 manga series", "Broken One", "Empty", "Notes", "Story")

    def test_covers_of_books(self):
        self.library()
        self.assertEqual(self.card.run(BOOKS, covers=True).last.count("bitmap"), 3)
        self.assertEqual(self.card.run(BOOKS).last.count("bitmap"), 3)  # kept, CrossPoint is not asked again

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
        app = self.card.root / "app"
        as_0_5_wrote(app)
        self.as_0_2_wrote(app)
        for name in ("books.idx", "order.txt", "view.txt"):
            (app / name).unlink(missing_ok=True)
        self.card.opened()
        self.card.run()
        self.shows("1/3", "Alone")
        self.assertEqual({p.name for p in app.iterdir()}, {"kept.bin", "books.idx", "covers-0.pak", "session.txt"})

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
        as_0_5_wrote(old)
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
        self.card.run("t49,206;")
        self.shows("1/3", "1/2")
        self.assertEqual(self.card.last.count("bitmap"), 1)  # the old folder's cover
        self.assertEqual(self.state(old), before)
        _, progress, order, *_ = parts(self.card.root / "app")
        self.assertEqual(progress[:-4], (old / "progress.bin").read_bytes())
        self.assertEqual(order + b"\n", (old / "order.txt").read_bytes())

    def test_takes_over_only_once(self):
        old = self.from_manga_shelf()
        self.card.run()
        self.card.opened(("/Mangas/M/M 002.xtch", 100), ("/Mangas/M/M 001.xtch", 100))
        self.card.run("t49,206;")
        self.shows("2/3")
        (old / "progress.bin").write_bytes(b"MSP1")
        self.card.opened()
        self.card.run()
        self.shows("2/3")
        # And without the old folder, all is still there.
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
            self.card.run("t49,206;")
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
        self.card.run("t49,206;")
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
        kept = (self.card.root / "app/kept.bin").read_bytes()
        (self.card.root / "manga-shelf").mkdir()
        (self.card.root / "manga-shelf/progress.bin").write_bytes(b"MSP1" + b"\x01\x02\x03\x04\x64")
        self.card.run()
        self.assertEqual((self.card.root / "app/kept.bin").read_bytes(), kept)

    def test_blurbs_cut_off(self):
        self.library()
        self.card.book("/Books/z.epub", "Lone", "Cy", about="What happens then.")
        self.card.opened(("/Books/z.epub", 5))
        self.card.run()
        self.shows("What happens then.")
        file = self.card.root / "app/books.idx"
        file.write_bytes(file.read_bytes()[:-5])
        self.card.run()
        self.shows("What happens then.", "Alone")  # that one is kept twice
        self.card.run("T300,60;b")  # asked for, it is missed
        self.card.run()
        self.card.run("T300,60;")
        self.shows("What happens then.", "Details")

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
        kept = (self.card.root / "app/kept.bin").read_bytes()
        self.card.run()
        self.assertEqual((self.card.root / "app/kept.bin").read_bytes(), kept)
        self.card.read(("/Books/b.epub", "Newer", 0, 5))
        self.stats()
        self.shows("29 December: 30m", "Newer")
        # Damaged, it is made again; and so it is for another log, longer or shorter.
        for damage in (b"", b"BKS1", kept[:-1], kept[:len(kept) // 2], b"\xff" * 400):
            (self.card.root / "app/kept.bin").write_bytes(damage)
            self.stats()
            self.shows("29 December: 30m", "Newer")
        (self.card.root / LOG).unlink()
        self.card.read(("/Books/b.epub", "Alone", 0, 7))
        self.stats()
        self.shows("29 December: 7m", "Alone")
        self.card.run(self.open + "b")  # kept once the library was shown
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


class Panels(Screens):
    """Chapters made to be read panel by panel, in a `Panels` folder of their series."""

    OWN, MADE = "/Mangas/Ash/Ash 00%d.xtch", "/Mangas/Ash/Panels/Ash 00%d.xtch"
    LIST, SWITCH = MANGA + FIRST, "t60,770;"

    def ash(self, own=(1, 4), made=(1, 2)):
        if own:
            self.card.series("/Mangas/Ash", chapters("Ash", *own))
        self.card.series("/Mangas/Ash/Panels", chapters("Ash", *made))

    def launches(self, keys, *files, **how):
        self.assertEqual(self.card.run(keys, **how).launched(), [f"reader {file}" for file in files])
        for path in (self.card.root / "app").glob("session*"):
            path.unlink()  # not back in the series at the next start

    def tap(self, label, before=LIST, held=False):
        self.card.run(before)
        at = self.card.at(label)
        return before + (at.upper() if held else at)

    def test_one_series(self):
        self.ash(made=(1, 5))
        self.card.run(MANGA)
        self.shows("Ash", "5")
        self.assertNotIn("Panels", self.card.texts())
        self.card.run(self.LIST)
        self.shows("Chapter 5", "Panels")
        self.assertEqual(self.card.texts().count("Chapter 1"), 1)
        self.launches(self.tap("Chapter 1"), self.MADE % 1)
        self.launches(self.tap("Chapter 5"), self.MADE % 5)
        self.launches(self.LIST + CONTINUE, self.MADE % 1)

    def test_switch_is_kept_for_the_series(self):
        self.ash()
        self.card.series("/Mangas/Bay", chapters("Bay", 1, 2))
        self.card.series("/Mangas/Bay/Panels", chapters("Bay", 1, 2))
        self.launches(self.tap("Chapter 3"), self.OWN % 3)
        self.card.run(self.LIST + self.SWITCH)
        self.shows("Pages")
        self.launches(self.tap("Chapter 1"), self.OWN % 1)
        self.launches(self.LIST + CONTINUE, self.OWN % 1)
        self.refresh()
        self.launches(self.LIST + CONTINUE, self.OWN % 1)
        self.card.run(MANGA + SECOND)
        self.shows("Bay", "Panels")
        self.launches(self.LIST + self.SWITCH + CONTINUE, self.MADE % 1)

    def test_no_switch_without_a_choice(self):
        self.ash(own=None)
        self.card.run(self.LIST + self.SWITCH)  # there, it goes on with the next chapter
        self.assertEqual(self.card.launched(), [f"reader {self.MADE % 1}"])
        self.launches(self.tap("Chapter 2"), self.MADE % 2)
        self.card.run(self.LIST)
        self.assertNotIn("Panels", self.card.texts())
        self.card.run(self.tap("Chapter 2", held=True))
        self.shows("Mark as read")
        self.assertNotIn("Open as whole pages", self.card.texts())

    def test_held_for_once(self):
        self.ash()
        self.launches(self.tap("Open as whole pages", self.tap("Chapter 1", held=True)), self.OWN % 1)
        self.launches(self.tap("Chapter 1"), self.MADE % 1)
        self.card.run(self.LIST + self.SWITCH)
        self.launches(self.tap("Open as panels", self.tap("Chapter 2", held=True)), self.MADE % 2)
        self.launches(self.tap("Chapter 2"), self.OWN % 2)

    def test_marks_are_for_both(self):
        self.ash()
        self.card.run(self.tap("Mark as read", self.tap("Chapter 1", held=True)))
        self.assertEqual(self.card.texts().count("Read"), 1)
        self.card.run()
        self.card.run(MANGA)
        self.shows("1/4")

    def test_counts_once(self):
        self.ash()
        self.card.opened((self.MADE % 1, 100), (self.OWN % 1, 40), (self.OWN % 2, 100))
        self.card.run()
        self.shows("Ash", "Chapter 1", "2/4")
        self.card.run(RECENT)
        self.assertEqual((self.card.texts().count("Chapter 1"), self.card.texts().count("Chapter 2")), (1, 1), "at the top, and one row")
        self.card.run(self.LIST)
        self.assertEqual(self.card.texts().count("Read"), 2)
        # Read again in pages: still read, and the panel shows where that is.
        self.card.opened((self.OWN % 1, 10), (self.MADE % 1, 100), (self.OWN % 2, 100))
        self.card.run()
        self.shows("2/4", "10%")
        self.launches(PANEL, self.OWN % 1)

    def test_resumes_the_version_read(self):
        self.ash()
        self.card.opened((self.MADE % 2, 30))
        self.launches(PANEL, self.MADE % 2)
        self.card.run(LIST)
        self.shows("30%")
        # Read: the next one is as the switch says.
        self.card.opened((self.OWN % 1, 100))
        self.launches(PANEL, self.MADE % 2)

    def test_comes_back_to_the_series(self):
        self.ash()
        self.card.run(self.tap("Chapter 1"))
        self.card.opened((self.MADE % 1, 100))
        self.card.run()
        self.shows("Ash", "Read", "Continue: Chapter 2", "Panels")
        self.card.run(self.tap("Chapter 1"))
        self.card.opened((self.MADE % 2, 100), (self.MADE % 1, 100))
        self.card.run()
        self.assertEqual(self.card.texts().count("Read"), 2)

    def test_added_later(self):
        self.card.series("/Mangas/Ash", chapters("Ash", 1, 3))
        self.card.opened((self.OWN % 1, 100))
        self.card.run()
        self.card.series("/Mangas/Ash/Panels", chapters("Ash", 1, 2))
        self.card.opened((self.MADE % 2, 100), (self.OWN % 1, 100))
        self.card.run()  # without Refresh: opening the series is enough
        self.shows("Ash", "Chapter 2", "2/3")
        self.card.run(self.LIST)
        self.shows("Panels")
        self.assertEqual(self.card.texts().count("Read"), 2)
        self.refresh()
        self.shows("2/3")
        # And gone again: the chapters stay.
        for file in (self.card.root / "Mangas/Ash/Panels").iterdir():
            file.unlink()
        self.card.run(self.LIST)
        self.assertNotIn("Panels", self.card.texts())
        self.launches(self.tap("Chapter 1"), self.OWN % 1)

    def test_buttons_only(self):
        self.ash()
        self.card.run("cn", touch=False)
        self.shows("Chapter 1", "Chapter 2")
        self.assertNotIn("Panels", self.card.texts())
        self.launches("cnc", self.MADE % 2, touch=False)

    def test_stats(self):
        self.ash()
        self.card.read((self.MADE % 1, "x", 0, 20, True), (self.OWN % 2, "x", 0, 10, True))
        self.card.run(MENU)
        self.card.run(MENU + self.card.at("Reading Stats"))
        self.assertNotIn("Panels", " ".join(self.card.texts()))
        self.assertTrue(any("30m" in t for t in self.card.texts()), self.card.texts())


PLANK = "x7 c2\n"  # the grey edge of one


class Looks(Screens):
    """Piles, planks, and the page of cards."""

    COVERS, STACKS, SHELF = (VIEW + f"t330,{y};" for y in (257, 305, 354))

    def library(self):
        self.card.series("/Mangas/Ash", chapters("Ash", 1, 90), cover=True)
        self.card.series("/Mangas/Bay", chapters("Bay", 1, 8), cover=True)
        for n, title in enumerate(("One", "Two", "Three", "Four", "Five", "Six"), 1):
            self.card.book(f"/Books/{n}.epub", title, "Ann Author", "Set", str(n))
        self.card.book("/Books/z.epub", "Lone", "Cy Writer")

    def test_remembered_for_each_tab(self):
        self.library()
        self.card.run(self.SHELF)
        self.card.run()
        self.assertIn(PLANK, self.card.last)
        self.card.run(BOOKS)
        self.assertNotIn(PLANK, self.card.last)
        self.shows("One", "Six", "Lone")
        self.card.run(self.STACKS)
        self.shows("Set", "6", "Lone")  # one tile for the series
        self.assertNotIn("Two", self.card.texts())
        self.card.run("t49,206;")
        self.assertIn(PLANK, self.card.last)
        self.card.run(self.COVERS)
        self.assertNotIn(PLANK, self.card.last)

    def spine(self, title, before="", nth=0):
        """Taps the nth spine with this title."""
        self.card.run(before)
        found = re.findall(rf"^text (-?\d+),(-?\d+) {re.escape(title)}$", self.card.last, re.M)
        x, y = found[nth]
        return before + f"t{int(x) + 8},{int(y) + 8};"

    def test_what_spines_open(self):
        self.library()
        self.card.run(MANGA + self.SHELF)
        self.card.run(self.spine("Ash", nth=0))
        self.shows("Chapter 1")
        self.card.run(self.spine("Ash", nth=1))
        self.shows("Chapter 31")  # the second of three
        self.card.run(self.spine("Ash", nth=2))
        self.shows("Chapter 61")
        self.card.run(FIRST)
        self.shows("Chapter 1")  # the cover: the series
        self.card.run(BOOKS + self.SHELF)
        self.assertEqual(self.card.run(self.spine("Lone")).launched(), ["reader /Books/z.epub"])
        self.assertEqual(self.card.run(self.spine("Three", BOOKS)).launched(), ["reader /Books/3.epub"])
        # Back from it: the volumes. And then those out are the ones around it.
        self.card.opened(("/Books/3.epub", 100), ("/Books/2.epub", 100), ("/Books/1.epub", 100))
        self.card.run()
        self.shows("Set", "3. Three", "Continue: 4. Four")
        self.card.run("b")
        self.shows("Three", "Four", "Five", "Six")
        self.assertNotIn("One", self.card.texts())

    def test_nothing_is_left_out_on_planks(self):
        for n in range(30):
            self.card.series(f"/Mangas/Tale{n:02}", chapters("x", 1, (n * 37) % 130 + 1))
            self.card.book(f"/Books/{n}.epub", f"Book{n:02}", "Ann", f"Set{n // 4}" if n % 3 else "", str(n))
        for screen in ("480x800", "528x792", "800x480"):
            self.card.run("t49,206;" if screen != "800x480" else "", screen=screen)
            seen = set()
            for path in (self.card.root / "app").glob("session.txt"):
                path.unlink()
            tap = {"480x800": self.SHELF, "528x792": "t494,206;t400,354;", "800x480": "t766,206;t650,352;"}[screen]
            self.card.run(tap, screen=screen)
            self.assertIn(PLANK, self.card.last, screen)
            pages = int(next(t for t in self.card.texts() if t.startswith("Page 1 of ")).split()[-1])
            for page in range(pages):
                self.card.run("^" * page, screen=screen)
                seen |= set(self.card.texts())
                for x, y in re.findall(r"^text (-?\d+),(-?\d+)", self.card.last, re.M):
                    self.assertTrue(0 <= int(x) < int(screen[:3]) and 0 <= int(y))
            for n in range(30):
                self.assertIn(f"Tale{n:02}", seen)
                if n % 3 == 0:
                    self.assertIn(f"Book{n:02}", seen)

    def test_letters_and_filters_on_planks(self):
        for n in range(26):
            self.card.series(f"/Mangas/{chr(65 + n)}x", chapters("x", 1, 90))
        self.card.opened(("/Mangas/Ax/x 001.xtch", 5))
        self.card.run(MANGA + self.SHELF)
        self.card.run(JUMP)
        there = JUMP + self.card.at("T")
        self.card.run(there)
        self.shows("Tx")
        page = lambda: next(t for t in self.card.texts() if t.startswith("Page "))
        self.assertNotEqual(page()[:7], "Page 1 ")
        # In another look, the page goes on with the same titles.
        texts = self.card.texts()
        first = texts[texts.index("Manga") + 1]
        self.card.run(there + self.COVERS)
        self.shows(first)
        self.card.run(self.SHELF)
        self.card.run(VIEW + "t330,501;")  # Hide finished: nothing is, but it starts over
        self.assertEqual(page()[:7], "Page 1 ")

    def test_card_page(self):
        self.library()
        self.card.series("/Mangas/Cat", chapters("Cat", 1, 3))
        self.card.opened(("/Mangas/Bay/Bay 002.xtch", 40), ("/Mangas/Bay/Bay 001.xtch", 100), ("/Books/z.epub", 100), ("/Books/1.epub", 10))
        self.card.read(("/Books/z.epub", "Lone", 3, 60), ("/Mangas/Bay/Bay 001.xtch", "Bay 001", 1, 12, True), ("/Mangas/Bay/Bay 002.xtch", "Bay 002", 0, 25))
        self.card.run(WIDGETS)
        self.shows("At a glance", "Bay", "Chapter 2", "40%", "Today", "This week", "37m", "December", "1h 37m", "Not begun yet", "Tue 29 December", "Streak",
                   "best 2", "Finished", "3 manga", "7 books", "Battery")
        self.assertTrue({"Ash", "Cat"} & set(self.card.texts()))  # by chance
        self.assertEqual(self.card.run(WIDGETS + "t240,100;").launched(), ["reader /Mangas/Bay/Bay 002.xtch"])
        (self.card.root / "app/session.txt").unlink()
        for label, wanted in (("Today", "Calendar"), ("This week", "Last 12 weeks: 1h 37m"), ("December", "29 December: 25m"), ("Streak", "Calendar")):
            self.card.run(WIDGETS)
            keys = WIDGETS + self.card.at(label)
            self.card.run(keys)
            self.shows("Reading Stats", wanted)
            self.card.run(keys + "b")
            self.shows("At a glance")
        self.card.run(WIDGETS)
        self.card.run(WIDGETS + self.card.at("Finished"))
        self.shows("Home")
        self.card.run(WIDGETS + "b")
        self.shows("Home")

    def test_another_unread_title(self):
        self.library()
        self.card.series("/Mangas/Cat", chapters("Cat", 1, 3))
        names = {"Ash", "Bay", "Cat", "Set", "Lone"}
        seen, before = set(), None
        for n in range(9):
            keys = WIDGETS + "t410,440;" * n
            this = (names & set(self.card.run(keys).texts())).pop()
            self.assertNotEqual(this, before)  # never the same one again
            seen.add(this)
            before = this
        self.assertGreater(len(seen), 2)
        self.card.run(WIDGETS + "t410,440;" * 8 + "t300,360;")  # opened
        self.assertTrue(self.card.launched() if before == "Lone" else before in self.card.texts())

    def test_cards_on_an_empty_reader(self):
        self.card.run(WIDGETS)
        self.shows("Nothing opened yet", "Nothing else yet", "Nothing: you have begun everything here.")
        self.card.run(WIDGETS + "t240,100;t300,400;t410,440;t100,640;c")
        self.shows("At a glance")
        self.card.now = 5
        self.card.run(WIDGETS)
        self.assertEqual(self.card.texts().count("The clock is not set."), 5)

    def test_choosing_cards(self):
        self.library()
        edit = WIDGETS + "t450,20;"
        self.card.run(edit)
        self.shows("Choose cards", "Continue reading", "Battery")
        self.card.run(edit + self.card.at("Battery") + self.card.at("Streak") + "t440,160;" + "b")
        self.assertNotIn("Battery", self.card.texts())
        self.card.run(WIDGETS)  # kept
        self.assertNotIn("Streak", self.card.texts())
        self.assertLess(self.card.texts().index("Today"), self.card.texts().index("Nothing opened yet"))
        for label in ("Continue reading", "Today", "This week", "This month", "Something unread", "Time and date", "Last read", "Library"):
            self.card.run(edit)
            self.card.run(edit + self.card.at(label) + "b")
        self.shows("No cards chosen. Tap Edit at the top.")
        self.card.run("")
        self.shows("Home")

    def test_buttons_and_screens(self):
        self.library()
        for screen in ("480x800", "528x792", "800x480", "1448x1072"):
            for look in (0, 1, 2):
                self.card.run("p" * 9, touch=False, screen=screen)
            for keys in ("npn", "nnnnnnnnnnnnc", "c", "cb"):
                self.card.run(keys, touch=False, screen=screen)

    def test_view_of_before(self):
        """0.7 kept six numbers; and what a later version may add is left alone."""
        self.library()
        self.card.run(BOOKS)
        file = self.card.root / "app/session.txt"
        for line, wanted in (("3 0 0 30 1 0", "One"), ("3 0 0 30 1 0 27 3 5 99 99 1", "Set"), ("3 0 0 30 1 0 999999", "Set")):
            body = (line + "\n").encode()
            file.write_bytes(b"session 1 %d %d\n" % (len(body), total(body)) + body)
            self.card.run()
            self.shows("Books", wanted)
            self.card.run(WIDGETS)
            self.shows("At a glance", "Streak", "Battery")


# Not twice.
for name in [n for n in vars(Screens) if n.startswith("test_")]:
    for one in range(4):
        if name not in vars((Books, ReadingStats, Panels, Looks)[one]):
            setattr((Books, ReadingStats, Panels, Looks)[one], name, None)


if __name__ == "__main__":
    unittest.main()
