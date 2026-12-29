#!/usr/bin/env python3
"""Turns pictures into Manga Shelf covers.

    make_covers.py <manga folder>

Looks through every folder below it. One that holds manga (.xtc, .xtch) and a picture
named cover.jpg, cover.png or cover.webp gets a .cover.x4 beside it. Nothing else is
changed. Needs Pillow: python3 -m pip install Pillow
"""
import pathlib
import struct
import sys

from PIL import Image, ImageOps

SIZE = (116, 160)


def convert(picture):
    """The picture as .cover.x4 bytes: cut to shape, dithered to black and white."""
    with Image.open(picture) as image:
        grey = ImageOps.autocontrast(ImageOps.fit(ImageOps.exif_transpose(image).convert("L"), SIZE), cutoff=1)
    bits = ImageOps.invert(grey).convert("1")  # 1 = black in the file
    return b"MSC1" + struct.pack("<HH", *SIZE) + bits.tobytes()


def main(root):
    made = 0
    for folder in sorted({p.parent for p in pathlib.Path(root).rglob("*") if p.suffix.lower() in (".xtc", ".xtch")}):
        pictures = [folder / f"cover.{ext}" for ext in ("jpg", "jpeg", "png", "webp")]
        picture = next((p for p in pictures if p.is_file()), None)
        if picture is None:
            print(f"no cover picture in {folder}")
            continue
        (folder / ".cover.x4").write_bytes(convert(picture))
        made += 1
    print(f"{made} covers made")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not pathlib.Path(sys.argv[1]).is_dir():
        sys.exit(__doc__)
    main(sys.argv[1])
