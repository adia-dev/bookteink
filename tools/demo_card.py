#!/usr/bin/env python3
"""A stand-in card with invented books and manga and drawn covers, for trying the app
and for the pictures in the README. Needs Pillow.

    demo_card.py <new folder>
"""
import io
import json
import math
import pathlib
import random
import struct
import sys
import time
import zipfile
from html import escape

from PIL import Image, ImageDraw, ImageFont

W, H = 116, 160
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]


def wave(x, y):
    return 0.5 + 0.5 * math.sin(y / 7 + 2 * math.sin(x / 18)) * (y > 70) + 0.4 * (y <= 70)


def moons(x, y):
    near = any(math.hypot(x - 58 - 38 * math.cos(k * 0.571), y - 80 - 52 * math.sin(k * 0.571)) < 9 for k in range(11))
    return 0.95 if near else 0.12


# title, chapters, chapters read, pattern (brightness 0..1 at x, y)
MANGA = [
    ("Ash Lantern", 48, 48, lambda x, y: 1.1 - math.hypot(x - 58, y - 60) / 70),
    ("Blue Harbour", 112, 31, wave),
    ("Cinder Road", 25, 0, lambda x, y: 0.95 if abs(x - 58) < (y - 40) / 3 else y / 220),
    ("Clockwork Orchard", 73, 12, lambda x, y: 0.5 + 0.5 * math.sin(math.atan2(y - 80, x - 58) * 12) * (math.hypot(x - 58, y - 80) < 48)),
    ("Dune Runners", 9, 0, lambda x, y: 0.9 - 0.7 * (y > 90 + 18 * math.sin(x / 20)) + 0.3 * (y > 125 + 9 * math.sin(x / 11))),
    ("Eleven Moons", 201, 140, moons),
    ("Fox and Paper", 34, 0, lambda x, y: ((x // 14 + y // 14) % 2) * 0.6 + y / 420),
    ("Glass Mountain", 58, 5, lambda x, y: 0.25 + 0.6 * (y > 40 + abs(x - 58) * 1.4) * (0.4 + (x > 58) * 0.6)),
    ("Hollow Tide", 16, 16, lambda x, y: 0.5 + 0.5 * math.sin(math.hypot(x - 20, y - 140) / 5)),
]

# The first 20 chapters of this one are there as panels too.
PANELS = "Clockwork Orchard"

# title, author, series, number, blurb, percent read (None: never opened), look
BOOKS = [
    ("The Lighthouse Ledger", "Orla Fenwick", "", "", "A bookkeeper inherits a lighthouse and a ledger that lists ships before they sink. The next line is already written.", 42, "sea"),
    ("Salt and Cedar", "Ivo Marchetti", "The Tidewater Letters", "1", "Two sisters keep a ferry running through the last winter of the war.", 100, "stripes"),
    ("The Far Landing", "Ivo Marchetti", "The Tidewater Letters", "2", "The ferry is gone, the letters keep coming.", 63, "stripes"),
    ("A Harbour in Snow", "Ivo Marchetti", "The Tidewater Letters", "3", "", None, "stripes"),
    ("The Ninth Lamp", "Maren Quill", "Lamps of Asker", "1", "Every lamp in Asker burns for someone. The ninth has gone out.", 100, "lamp"),
    ("Oil and Ember", "Maren Quill", "Lamps of Asker", "2", "", 100, "lamp"),
    ("Gardens for Beginners", "Tobias Rell", "", "", "What to plant, when, and what to say to it.", 8, "leaf"),
    ("A Short History of Fog", "Lena Osei", "", "", "", None, "fog"),
    ("Été à Montrésor", "Hélène Dübois", "", "", "Un village, un puits, un été.", None, "sea"),
    ("The Extraordinary and Entirely Truthful Travels of Captain Percival Thistlewood", "P. Thistlewood", "", "", "", 77, "fog"),
]


def cover(shade):
    out = bytearray(b"MSC1" + struct.pack("<HH", W, H))
    for y in range(H):
        row = bytearray((W + 7) // 8)
        for x in range(W):
            if shade(x, y) * 16 <= BAYER[y % 4][x % 4] + 0.5:
                row[x // 8] |= 0x80 >> (x % 8)
        out += row
    return bytes(out)


def chapter(title, pages=100):
    """A manga file with a page list but no pictures: enough for the firmware to know it."""
    name = title.encode()[:127].ljust(128, b"\0")
    head = struct.pack("<4sHHIIQQQQ", b"XTCH", 1, pages, 0x01000100, 1, 56, 408, 408 + 16 * pages, 0)
    return head + struct.pack("<Q", 312) + name + bytes(408 - 56 - 128) + struct.pack("<QIHH", 0, 0, 480, 800) * pages


def book_cover(title, author, look, number):
    image = Image.new("L", (400, 600), 235)
    draw = ImageDraw.Draw(image)
    if look == "sea":
        for y in range(330, 600, 18):
            points = [(x, y + 9 * math.sin(x / 25 + y)) for x in range(0, 401, 5)]
            draw.line(points, fill=40, width=5)
        draw.polygon([(180, 330), (220, 330), (212, 210), (188, 210)], fill=60)
        draw.ellipse((184, 186, 216, 214), fill=0)
    elif look == "stripes":
        image.paste(70, (0, 0, 400, 600))
        for k in range(int(number) * 3):
            draw.line((0, 330 + 30 * k, 400, 290 + 30 * k), fill=215, width=10)
    elif look == "lamp":
        image.paste(20, (0, 0, 400, 600))
        for r in range(170, 0, -10):
            draw.ellipse((200 - r, 420 - r, 200 + r, 420 + r), fill=255 - r - (int(number) - 1) * 30)
    elif look == "leaf":
        for k in range(9):
            x, y = 60 + 140 * (k % 3), 310 + 95 * (k // 3)
            draw.ellipse((x - 25, y - 38, x + 25, y + 38), fill=90)
            draw.line((x, y - 38, x, y + 52), fill=230, width=4)
    else:
        for y in range(260, 600):
            draw.line((0, y, 400, y), fill=235 - (y - 260) // 2)
    ink = 245 if look in ("stripes", "lamp") else 10
    size = 62 if len(title) < 40 else 36
    font = ImageFont.load_default(size)
    lines, line = [], ""
    for word in title.split():
        if line and draw.textlength(f"{line} {word}", font) > 350:
            lines.append(line)
            line = word
        else:
            line = f"{line} {word}".strip()
    draw.multiline_text((200, 30), "\n".join([*lines, line]), ink, font, "ma", align="center")
    draw.text((200, 575), author, 245 if look != "leaf" else 10, ImageFont.load_default(30), "ms")
    out = io.BytesIO()
    image.save(out, "JPEG", quality=85)
    return out.getvalue()


def epub(path, title, author, series="", number="", about="", picture=None, chapters=10):
    """A small but complete EPUB."""
    meta = f"<dc:title>{escape(title)}</dc:title><dc:creator>{escape(author)}</dc:creator><dc:language>en</dc:language>"
    meta += f'<dc:identifier id="id">{escape(title)}</dc:identifier>'
    if about:
        meta += f"<dc:description>{escape(f'<p>{escape(about)}</p>')}</dc:description>"
    if series:
        meta += f'<meta name="calibre:series" content="{escape(series)}"/><meta name="calibre:series_index" content="{number}"/>'
    items = "".join(f'<item id="c{n}" href="c{n}.xhtml" media-type="application/xhtml+xml"/>' for n in range(chapters))
    if picture:
        meta += '<meta name="cover" content="cover"/>'
        items += '<item id="cover" href="cover.jpg" media-type="image/jpeg"/>'
    items += '<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>'
    spine = "".join(f'<itemref idref="c{n}"/>' for n in range(chapters))
    points = "".join(f'<navPoint id="n{n}" playOrder="{n + 1}"><navLabel><text>Chapter {n + 1}</text></navLabel><content src="c{n}.xhtml"/></navPoint>' for n in range(chapters))
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
        z.writestr("OEBPS/content.opf", f'<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">{meta}</metadata><manifest>{items}</manifest><spine toc="ncx">{spine}</spine></package>')
        z.writestr("OEBPS/toc.ncx", f'<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head/><docTitle><text>{escape(title)}</text></docTitle><navMap>{points}</navMap></ncx>')
        for n in range(chapters):
            words = f"Chapter {n + 1} of {escape(title)}. " + "The rain went on and nobody minded. " * 120
            z.writestr(f"OEBPS/c{n}.xhtml", f'<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{n}</title></head><body><p>{words}</p></body></html>')
        if picture:
            z.writestr("OEBPS/cover.jpg", picture, zipfile.ZIP_STORED)


def reading_log(now):
    """Half a year of evenings, as CrossPoint notes them. The same each time, but for the dates."""
    pick = random.Random(7)
    manga = [(title, n) for title, count, read, _ in MANGA for n in range(1, read + 1)]
    manga.sort(key=lambda row: (row[1] // 9, row[0]))
    books = [(f"/Books/{title[:60]} - {author}.epub", title, percent) for title, author, _, _, _, percent, _ in BOOKS if percent]
    evening = now // 86400 * 86400 - 12 * 3600
    for ago in range(170, -1, -1):
        if ago > 11 and pick.random() < 0.3:
            continue
        at = evening - ago * 86400 + 86400 // 2 + pick.randrange(3600)
        for _ in range(pick.choice([0, 1, 1, 2, 3, 5])):
            if manga:
                title, n = manga.pop(0)
                yield at, pick.randrange(240, 560), 0, 10000, f"{title} {n:03}", f"/Mangas/{title}/{title} {n:03}.xtch"
                at += 600
        path, title, percent = books[(ago // 18 + (ago % 5 == 0)) % len(books)]
        yield at, pick.randrange(300, 2700), 1000, 10000 if ago % 18 == 1 and percent == 100 else 5000, title, path


def main(target):
    target = pathlib.Path(target)
    manga, books = [], []
    for title, count, read, shade in MANGA:
        folder = target / "Mangas" / title
        folder.mkdir(parents=True)
        (folder / ".cover.x4").write_bytes(cover(shade))
        if title == PANELS:
            (folder / "Panels").mkdir()
            for n in range(1, 21):
                (folder / "Panels" / f"{title} {n:03}.xtch").write_bytes(chapter(f"{title} {n:03}", 260))
        for n in range(1, count + 1):
            (folder / f"{title} {n:03}.xtch").write_bytes(chapter(f"{title} {n:03}"))
            percent = 100 if n <= read else 45 if n == read + 1 and read else None
            if percent:
                manga.append((n <= read, f"/Mangas/{title}/{title} {n:03}.xtch\t{title} {n:03}\t\t{percent}\n"))
    (target / "Books").mkdir()
    for title, author, series, number, about, percent, look in BOOKS:
        name = f"{title[:60]} - {author}.epub"
        epub(target / "Books" / name, title, author, series, number, about, book_cover(title, author, look, number))
        if percent is not None:
            books.append((percent == 100, f"/Books/{name}\t{title}\t{author}\t{percent}\n"))
    (target / "Books/packing list.txt").write_text("Socks. " * 400)
    # Books and manga by turns, what is unfinished first; as the firmware lists what was opened.
    manga.sort(key=lambda row: row[0]), books.sort(key=lambda row: row[0])
    order = []
    while manga or books:
        order += books[:1] + manga[:1]
        manga, books = manga[1:], books[1:]
    (target / ".crosspoint").mkdir()
    with open(target / ".crosspoint/reading_sessions.jsonl", "w") as log:
        for start, secs, begin, end, title, path in reading_log(int(time.time())):
            row = {"doc": "0" * 32, "start": start, "secs": secs, "tz": 0, "from": begin, "to": end, "title": title, "path": path, "clk": 1}
            log.write(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n")
    books = [dict(zip(("path", "title", "author"), row.split("\t"))) | {"coverBmpPath": ""} for _, row in order[:10]]
    (target / ".crosspoint/recent.json").write_text(json.dumps({"books": books}, ensure_ascii=False))
    (target / ".dessen").mkdir()
    (target / ".dessen/shelf.tsv").write_text("".join(row for _, row in order))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
