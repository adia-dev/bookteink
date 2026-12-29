#!/usr/bin/env python3
"""A stand-in card with invented series and drawn covers, for trying the app and for
the pictures in the README.

    demo_card.py <new folder>
"""
import math
import pathlib
import struct
import sys

W, H = 116, 160
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]

# title, chapters, chapters read, pattern (brightness 0..1 at x, y)
SERIES = [
    ("Ash Lantern", 48, 48, lambda x, y: 1.1 - math.hypot(x - 58, y - 60) / 70),
    ("Blue Harbour", 112, 31, lambda x, y: 0.5 + 0.5 * math.sin(y / 7 + 2 * math.sin(x / 18)) * (y > 70) + 0.4 * (y <= 70)),
    ("Cinder Road", 25, 0, lambda x, y: 0.95 if abs(x - 58) < (y - 40) / 3 else y / 220),
    ("Clockwork Orchard", 73, 12, lambda x, y: 0.5 + 0.5 * math.sin(math.atan2(y - 80, x - 58) * 12) * (math.hypot(x - 58, y - 80) < 48)),
    ("Dune Runners", 9, 0, lambda x, y: 0.9 - 0.7 * (y > 90 + 18 * math.sin(x / 20)) + 0.3 * (y > 125 + 9 * math.sin(x / 11))),
    ("Eleven Moons", 201, 140, lambda x, y: 0.95 if any(math.hypot(x - 58 - 38 * math.cos(k * 0.571), y - 80 - 52 * math.sin(k * 0.571)) < 9 for k in range(11)) else 0.12),
    ("Fox and Paper", 34, 0, lambda x, y: ((x // 14 + y // 14) % 2) * 0.6 + y / 420),
    ("Glass Mountain", 58, 5, lambda x, y: 0.25 + 0.6 * (y > 40 + abs(x - 58) * 1.4) * (0.4 + (x > 58) * 0.6)),
    ("Hollow Tide", 16, 16, lambda x, y: 0.5 + 0.5 * math.sin(math.hypot(x - 20, y - 140) / 5)),
    ("Iron Sparrow", 87, 0, lambda x, y: 0.5 + 0.5 * math.sin((x + y) / 9)),
    ("Juniper Street", 22, 3, lambda x, y: 0.9 * ((x // 20) % 2) * ((y // 26) % 2) + 0.1),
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


def main(target):
    target = pathlib.Path(target)
    rows = []
    for title, count, read, shade in SERIES:
        folder = target / "Mangas" / title
        folder.mkdir(parents=True)
        (folder / ".cover.x4").write_bytes(cover(shade))
        for n in range(1, count + 1):
            (folder / f"{title} {n:03}.xtch").touch()
            percent = 100 if n <= read else 45 if n == read + 1 and read else None
            if percent:
                rows.append(f"/Mangas/{title}/{title} {n:03}.xtch\t{title} {n:03}\t\t{percent}\n")
    (target / ".dessen").mkdir()
    (target / ".dessen/shelf.tsv").write_text("".join(reversed(rows)))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
