#!/usr/bin/env python3
"""Builds docs/hero.png, docs/series.png, docs/stats.png and docs/social-preview.png from the
simulator screenshots in docs/. Needs Pillow.

    make_images.py <a .ttf or .ttc font for the title>
"""
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

DOCS = pathlib.Path(__file__).resolve().parent.parent / "docs"
PAPER, INK, DESK = "#f4f1ea", "#1d1c1a", "#d9d2c3"


def reader(name, height):
    """A screenshot in a plain dark frame."""
    shot = Image.open(DOCS / name).convert("L").convert("RGB")
    shot = shot.resize((round(shot.width * height / shot.height), height), Image.LANCZOS)
    edge = height // 28
    frame = Image.new("RGBA", (shot.width + 2 * edge, height + 2 * edge))
    ImageDraw.Draw(frame).rounded_rectangle((0, 0, frame.width - 1, frame.height - 1), edge * 1.4, fill=INK)
    frame.paste(shot, (edge, edge))
    return frame


def place(canvas, picture, x, y):
    canvas.paste(picture, (x, y), picture)


def row(target, *names):
    canvas = Image.new("RGB", (1500, 780), DESK)
    shots = [reader(name, 640) for name in names]
    gap = (canvas.width - sum(shot.width for shot in shots)) // (len(shots) + 1)
    x = gap
    for shot in shots:
        place(canvas, shot, x, (canvas.height - shot.height) // 2)
        x += shot.width + gap
    canvas.convert("P", palette=Image.ADAPTIVE, colors=64).save(DOCS / target, optimize=True)


def main(font):
    row("hero.png", "home.png", "shelf.png", "widgets.png")
    row("series.png", "stacks.png", "details.png", "chapters.png")
    row("stats.png", "calendar.png", "trend.png", "titles.png")

    social = Image.new("RGB", (1280, 640), PAPER)
    draw = ImageDraw.Draw(social)
    draw.rectangle((760, 0, 1280, 640), fill=DESK)
    shot = reader("home.png", 540)
    place(social, shot, 760 + (520 - shot.width) // 2, (640 - shot.height) // 2)
    draw.text((72, 200), "Bookteink", font=ImageFont.truetype(font, 92), fill=INK)
    body = ImageFont.truetype(font, 36)
    draw.multiline_text((76, 330), "Books and manga on the\nXteink X4 Pro, with\nCrossPoint Reader", font=body, fill=INK, spacing=14)
    social.save(DOCS / "social-preview.png", optimize=True)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
