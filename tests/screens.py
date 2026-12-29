#!/usr/bin/env python3
"""Runs the built app on dessen's desktop runner against made-up cards, and checks what
it draws, opens and remembers. No real manga: covers here are plain patterns.

    make test        (or: python3 tests/screens.py [name of one test])
"""
import os
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
RUNNER = ROOT / "vendor/dessen/build/dessen"
APP = ROOT / "dist/manga-shelf/app.bin"
COVER = b"MSC1" + struct.pack("<HH", 116, 160) + b"\xaa" * (15 * 160)


class Card:
    def __init__(self, folder):
        self.root = pathlib.Path(folder)
        (self.root / ".dessen").mkdir()
        self.opened("")

    def series(self, path, names, cover=False):
        folder = self.root / path.strip("/")
        folder.mkdir(parents=True, exist_ok=True)
        for name in names:
            (folder / name).write_bytes(b"")
        if cover:
            (folder / ".cover.x4").write_bytes(COVER)

    def opened(self, *rows):
        """What the firmware says was opened: (path, percent), newest first."""
        lines = [f"{path}\t{path.rsplit('/', 1)[1]}\t\t{percent}\n" for path, percent in filter(None, rows)]
        (self.root / ".dessen/shelf.tsv").write_text("".join(lines) or "\n")

    def run(self, keys="", touch=True, screen="480x800"):
        env = dict(os.environ, DESSEN_FS_ROOT=str(self.root), DESSEN_SCREEN=screen, DESSEN_PSRAM="1",
                   DESSEN_BOARD="touch" if touch else "buttons", DESSEN_SNAPSHOT=str(self.root / "last.png"))
        done = subprocess.run([RUNNER, APP], input=keys.encode(), env=env, capture_output=True, timeout=30)
        self.out, self.err = done.stdout.decode(), done.stderr.decode()
        assert "panicked" not in self.err and "fault" not in self.err, self.err
        frames = self.out.split("\nrefresh")
        self.last = frames[-2] if len(frames) > 1 else ""
        return self

    def texts(self):
        return re.findall(r"^text -?\d+,-?\d+ (.*)$", self.last, re.M)

    def launched(self):
        return re.findall(r"\[launch ([^\]]*)\]", self.out)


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
        self.shows("0 series on this card", "Manga Shelf", "Refresh")
        self.assertTrue(any("No manga found" in t for t in self.card.texts()))
        self.card.run("^v<>npct240,300;t240,20;")  # nothing to turn, open or tap

    def test_one_series_no_cover(self):
        self.card.series("/Mangas/Solo", chapters("Solo", 1, 1))
        self.card.run()
        self.shows("1 series", "Solo", "1")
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
        self.card.series("/Books", ["novel.epub"])
        self.card.run()
        self.shows("2 series on this card", "Deep", "3", "Real", "1")

    def test_many_series_and_paging(self):
        for n in range(1, 47):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 3), cover=True)
        self.card.run()
        self.shows("1/6", "S1", "S9")
        self.shows_after("^", "2/6", "S10", "S18")
        self.shows_after("^^^^^", "6/6", "S46")
        self.shows_after("^^^^^^", "1/6")
        self.shows_after("v", "6/6")
        self.shows_after("n", "2/6")  # side keys turn pages too

    def shows_after(self, keys, *wanted):
        self.card.run(keys)
        self.shows(*wanted)

    def test_long_series(self):
        path = "/Mangas/Long Runner"
        self.card.series(path, chapters("Long Runner", 1, 300))
        self.card.opened((f"{path}/Long Runner 150.xtch", 30), (f"{path}/Long Runner 149.xtch", 100))
        self.card.run("t80,200;")
        self.shows("Long Runner", "Chapter 150", "30%", "Chapter 149", "Read")
        self.assertEqual(self.card.run("t80,200;" + "^" * 40).texts()[-1], "Chapter 300")
        self.card.run("t80,200;" + "v" * 40)
        self.shows("Chapter 1")

    def test_opens_what_was_tapped(self):
        self.card.series("/Mangas/A", chapters("A", 1, 12))
        self.card.run("t80,200;")
        y = int(re.search(r"text \d+,(\d+) Chapter 3$", self.card.last, re.M)[1])
        self.card.run(f"t80,200;t100,{y + 5};")
        self.assertEqual(self.card.launched(), ["reader /Mangas/A/A 003.xtch"])

    def test_reading_on(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.series("/Mangas/B", chapters("B", 1, 5))
        self.card.run("t80,200;t100,70;")
        self.assertEqual(self.card.launched(), ["reader /Mangas/A/A 001.xtch"])
        # Finished it: back in the series, at the next chapter.
        self.card.opened(("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("A", "Read", "Chapter 2")
        self.assertNotIn("Refresh", self.card.texts())
        # Only that once; the grid counts it.
        self.card.run()
        self.shows("1/5", "5", "Continue Reading  100%", "A, Chapter 1")
        # The top bar reopens it, and starting it again makes it unread.
        self.assertEqual(self.card.run("t100,20;").launched(), ["reader /Mangas/A/A 001.xtch"])
        self.card.opened(("/Mangas/A/A 001.xtch", 10))
        self.card.run("b")
        self.card.run()
        self.assertNotIn("1/5", self.card.texts())

    def test_reading_on_in_the_reader(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run("t80,200;t100,70;")
        self.card.opened(("/Mangas/A/A 002.xtch", 20), ("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("A", "Read", "20%", "Chapter 2")

    def test_a_book_read_elsewhere(self):
        self.card.series("/Mangas/A", chapters("A", 1, 5))
        self.card.run("t80,200;t100,70;")
        self.card.opened(("/Books/Dune.epub", 12), ("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.shows("Continue Reading  12%", "Dune.epub", "1/5")
        self.assertEqual(self.card.run("t100,20;").launched(), ["reader /Books/Dune.epub"])

    def test_grouped_files(self):
        self.card.series("/Mangas/G", ["G 026-050.xtch", "G 001-025.xtch"])
        self.card.run()
        self.shows("2")
        self.card.run("t80,200;")
        self.shows("Chapters 1-25", "Chapters 26-50")

    def test_names(self):
        long = "The Extraordinarily Long And Winding Title Of A Story That Never Seems To End " * 2
        self.card.series(f"/Mangas/{long.strip()}", [f"{long.strip()} 001.xtch"])
        self.card.series("/Mangas/Pokémon Évoli", ["Pokémon Évoli 001 - Ça.xtch"])
        self.card.series("/Mangas/東京喰種", ["東京喰種 001.xtch"])
        self.card.run()
        self.shows("Pokémon Évoli", "東京喰種")
        self.card.run("t80,200;")
        self.shows("Pokémon Évoli", "Chapter 1 - Ça")
        self.card.run("t240,200;")
        self.shows("Chapter 1")

    def test_refresh(self):
        self.card.series("/Mangas/A", chapters("A", 1, 2))
        self.card.opened(("/Mangas/A/A 001.xtch", 100))
        self.card.run()
        self.card.series("/Mangas/New", chapters("New", 1, 2))
        self.assertNotIn("New", self.card.run().texts())
        self.card.run("t336,780;")
        self.shows("New", "A", "1/2")
        self.card.run()
        self.shows("New", "1/2")

    def test_series_removed(self):
        self.card.series("/Mangas/A", chapters("A", 1, 1))
        self.card.series("/Mangas/B", chapters("B", 1, 1))
        self.card.run()
        (self.card.root / "Mangas/A/A 001.xtch").unlink()
        self.card.run("t80,200;")
        self.assertTrue(any("not on the card" in t for t in self.card.texts()))
        self.card.run("t80,200;c")  # looked again, then back on the grid without it
        self.shows("B")

    def test_damaged_memory(self):
        self.card.series("/Mangas/A", chapters("A", 1, 2))
        self.card.run()
        for name in ("shelf.idx", "progress.bin", "opened"):
            (self.card.root / "app" / name).write_bytes(b"\xff\x00junk")
        self.card.run()
        self.shows("A", "2")

    def test_bottom_bar(self):
        for x, place in ((48, 0), (144, 1), (240, 2), (432, 5)):
            self.assertEqual(self.card.run(f"t{x},780;").launched(), [f"home {place}"])

    def test_buttons_only(self):
        for name in "AB":
            self.card.series(f"/Mangas/{name}", chapters(name, 1, 3))
        self.assertEqual(self.card.run("ncnc", touch=False).launched(), ["reader /Mangas/B/B 002.xtch"])
        self.assertEqual(self.card.run("nnc", touch=False).launched(), ["home 0"])

    def test_back(self):
        self.card.series("/Mangas/A", chapters("A", 1, 3))
        for back in ("b", "t20,20;"):
            self.card.run("t80,200;" + back)
            self.shows("Refresh")

    def test_no_needless_refresh(self):
        self.card.series("/Mangas/A", chapters("A", 1, 3))
        self.card.run()
        for keys in ("", "t80,200;"):
            quiet = self.card.run(keys).out.count("\nrefresh")
            self.assertEqual(self.card.run(keys + "^vnpt240,730;").out.count("\nrefresh"), quiet)

    def test_back_turns_pages_before_leaving(self):
        for n in range(20):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 1))
        self.card.run("^^b")
        self.shows("2/3")
        self.assertEqual(self.card.run("^bbt240,20;").texts(), self.card.run().texts())

    def test_never_touches_manga(self):
        self.card.series("/Mangas/A", chapters("A", 1, 30), cover=True)
        def state():
            return sorted((str(p), p.stat().st_mtime_ns) for p in (self.card.root / "Mangas").rglob("*"))
        before = state()
        self.card.run("t80,200;^vbt336,780;t80,200;t100,70;")
        self.assertEqual(state(), before)

    def test_other_screens(self):
        for n in range(20):
            self.card.series(f"/Mangas/S{n}", chapters(f"S{n}", 1, 3), cover=True)
        for screen in ("528x792", "800x480", "1448x1072"):
            self.shows_on(screen)

    def shows_on(self, screen):
        self.card.run(screen=screen)
        self.shows("S0", "3", "Settings")
        width, height = map(int, screen.split("x"))
        for x, y in re.findall(r"^text (-?\d+),(-?\d+)", self.card.last, re.M):
            self.assertTrue(0 <= int(x) < width and 0 <= int(y) < height)


if __name__ == "__main__":
    unittest.main()
