#!/usr/bin/env python3
"""Draws "The Lighthouse Cat", three comic pages of our own, to try and show reading panel by
panel without anyone else's pages. Needs Pillow.

    demo_comic.py <file.cbz>
"""
import io
import math
import random
import sys
import zipfile

from PIL import Image, ImageDraw, ImageFont

K = 2  # drawn at twice the size, then made smaller
W, H, EDGE, GAP = 1200, 1800, 50, 34
INK, PAPER = 15, 255


class Panel:
    """One picture. Lengths are in page pixels, from its own top left corner."""

    def __init__(self, w, h, back):
        self.w, self.h = w, h
        self.image = Image.new("L", (w * K, h * K), back)
        self.pen = ImageDraw.Draw(self.image)

    def shape(self, points, fill, line=0):
        points = [(x * K, y * K) for x, y in points]
        self.pen.polygon(points, fill=fill)
        if line:
            self.pen.line(points + points[:2], fill=INK, width=line * K, joint="curve")

    def oval(self, x, y, rx, ry, fill, line=0):
        self.pen.ellipse(((x - rx) * K, (y - ry) * K, (x + rx) * K, (y + ry) * K), fill=fill, outline=INK if line else None, width=line * K)

    def box(self, x, y, w, h, fill, line=0):
        self.pen.rectangle((x * K, y * K, (x + w) * K, (y + h) * K), fill=fill, outline=INK if line else None, width=line * K)

    def stroke(self, points, width, fill=INK):
        self.pen.line([(x * K, y * K) for x, y in points], fill=fill, width=int(width * K), joint="curve")
        for x, y in (points[0], points[-1]):
            self.oval(x, y, width / 2, width / 2, fill)

    def curve(self, start, bend, end, width, fill=INK):
        at = [(1 - t) ** 2 for t in (i / 20 for i in range(21))]
        out = []
        for i, a in enumerate(at):
            t = i / 20
            out.append(tuple(a * start[k] + 2 * t * (1 - t) * bend[k] + t * t * end[k] for k in (0, 1)))
        self.stroke(out, width, fill)

    def text(self, x, y, words, size, fill=INK):
        font = ImageFont.load_default(size * K)
        self.pen.multiline_text((x * K, y * K), words, font=font, fill=fill, anchor="mm", align="center", spacing=8 * K, stroke_width=K, stroke_fill=fill)

    def says(self, x, y, words, size=34, to=None):
        font = ImageFont.load_default(size * K)
        l, t, r, b = self.pen.multiline_textbbox((0, 0), words, font=font, spacing=8 * K)
        rx, ry = (r - l) / K * 0.68 + 24, (b - t) / K * 0.72 + 26
        self.oval(x, y, rx, ry, PAPER, 5)
        if to:
            side = math.copysign(18, to[0] - x)
            root = y + ry * 0.8
            self.shape([(x + side, root), (x + 3 * side, root - 8), to], PAPER)
            self.stroke([(x + side, root + ry * 0.17), to], 5)
            self.stroke([(x + 3 * side, root + 2), to], 5)
        self.text(x, y, words, size)

    def caption(self, x, y, words, size=32):
        font = ImageFont.load_default(size * K)
        l, t, r, b = self.pen.multiline_textbbox((0, 0), words, font=font, spacing=8 * K)
        w, h = (r - l) / K + 44, (b - t) / K + 40
        self.box(x, y, w, h, PAPER, 5)
        self.text(x + w / 2, y + h / 2, words, size)

    # What the story needs.
    def stars(self, seed, low):
        pick = random.Random(seed)
        for _ in range(self.w * low // 9000):
            r = pick.choice([2, 2, 3, 4])
            self.oval(pick.randrange(self.w), pick.randrange(low), r, r, 235)

    def sea(self, top, shades=(95, 70, 45, 25)):
        for i, shade in enumerate(shades):
            y = top + i * (self.h - top) / len(shades)
            wave = [(x, y + 11 * math.sin(x / (38 + 9 * i) + 2 * i)) for x in range(0, self.w + 9, 8)]
            self.shape(wave + [(self.w, self.h), (0, self.h)], shade)
            self.stroke(wave, 3, 190)

    def tower(self, x, foot, size, lit):
        def at(dx, dy):
            return x + dx * size, foot - dy * size
        self.shape([(x - 230 * size, foot + 40), at(-130, 26), at(-40, 44), at(90, 34), (x + 210 * size, foot + 40)], 40)
        self.shape([at(-52, 30), at(-34, 330), at(34, 330), at(52, 30)], 240, 4)
        for low, high in ((95, 160), (225, 285)):
            a, b = 52 - 18 * (low - 30) / 300, 52 - 18 * (high - 30) / 300
            self.shape([at(-a, low), at(-b, high), at(b, high), at(a, low)], 70, 4)
        self.shape([at(-46, 330), at(-46, 342), at(46, 342), at(46, 330)], INK)
        self.shape([at(-26, 342), at(-26, 392), at(26, 392), at(26, 342)], 255 if lit else 60, 4)
        self.shape([at(-38, 392), at(0, 432), at(38, 392)], INK)

    def beam(self, x, y, to, spread, fill=245):
        self.shape([(x, y - 9), (to, y - spread), (to, y + spread * 1.4), (x, y + 9)], fill)

    def boat(self, x, y, size, sail=225):
        def at(dx, dy):
            return x + dx * size, y + dy * size
        self.shape([at(-120, 0), at(-80, 48), at(85, 48), at(125, -6)], 235, 5)
        self.shape([at(-104, 20), at(-92, 34), at(98, 34), at(112, 14)], 90)
        self.stroke([at(0, 0), at(0, -190)], 7 * size)
        self.shape([at(12, -180), at(12, -22), at(100, -30)], sail, 4)
        self.shape([at(-12, -150), at(-12, -22), at(-78, -26)], sail, 4)

    def cat(self, x, y, size, awake=True, look=0):
        """Sitting, from the front; (x, y) is between its paws."""
        def at(dx, dy):
            return x + dx * size, y + dy * size
        self.curve(at(70, -20), at(190, -10), at(150, -130), 26 * size)
        self.shape([at(-78, 0), at(-84, -90), at(-50, -190), at(50, -190), at(84, -90), at(78, 0)], INK)
        self.oval(*at(0, -40), 92 * size, 52 * size, INK)
        self.oval(*at(0, -100), 40 * size, 62 * size, 225)
        for side in (-1, 1):
            self.shape([at(side * 78, -235), at(side * 84, -335), at(side * 22, -290)], INK)
            self.shape([at(side * 66, -262), at(side * 72, -312), at(side * 40, -286)], 150)
            self.oval(*at(side * 34, -8), 30 * size, 17 * size, 225, 3)
        self.oval(*at(0, -232), 88 * size, 72 * size, INK)
        for side in (-1, 1):
            ex, ey = at(side * 34, -240)
            if awake:
                self.oval(ex, ey, 21 * size, 25 * size, 250)
                self.oval(ex + look * 8 * size, ey, 8 * size, 19 * size, INK)
            else:
                self.curve((ex - 20 * size, ey), (ex, ey + 22 * size), (ex + 20 * size, ey), 5 * size, 240)
            for dy in (-6, 6):
                self.stroke([at(side * 40, -204 + dy / 2), at(side * 122, -210 + 3 * dy)], 3 * size, 170)
        self.shape([at(-10, -214), at(10, -214), at(0, -202)], 190)

    def sleeper(self, x, y, size):
        """Curled up."""
        self.oval(x, y - 62 * size, 150 * size, 66 * size, INK)
        hx, hy = x - 105 * size, y - 62 * size
        for dx in (-52, 6):
            self.shape([(hx + dx * size, hy - 34 * size), (hx + (dx + 16) * size, hy - 98 * size), (hx + (dx + 52) * size, hy - 46 * size)], INK)
        self.oval(hx, hy, 70 * size, 56 * size, INK)
        for dx in (-28, 24):
            self.curve((hx + (dx - 15) * size, hy), (hx + dx * size, hy + 18 * size), (hx + (dx + 15) * size, hy), 5 * size, 240)
        self.curve((x + 130 * size, y - 40 * size), (x + 60 * size, y + 30 * size), (x - 60 * size, y - 8 * size), 30 * size, 60)

    def fish(self, x, y, size, turn=1):
        self.shape([(x + turn * 60 * size, y), (x + turn * 112 * size, y - 40 * size), (x + turn * 112 * size, y + 40 * size)], 200, 5)
        self.oval(x, y, 74 * size, 36 * size, 215, 5)
        self.oval(x - turn * 44 * size, y - 8 * size, 7 * size, 7 * size, INK)
        for k in (-1, 0, 1):
            self.curve((x + k * 22 * size, y - 20 * size), (x + (k * 22 + 12 * turn) * size, y), (x + k * 22 * size, y + 20 * size), 4 * size)


def first():
    a = Panel(1100, 640, 60)
    a.stars(1, 420), a.oval(960, 130, 64, 64, 245), a.oval(988, 112, 54, 54, 60)
    a.beam(770, 253, 0, 90, 150), a.beam(770, 253, 1100, 60, 150)
    a.sea(520), a.tower(770, 560, 0.84, True)
    a.caption(28, 28, "Every night the lamp turns,\nand every night the cat sleeps.")
    b = Panel(533, 500, 150)
    b.box(70, 60, 390, 300, 50, 8)
    for x, y in ((150, 120), (240, 180), (390, 110), (330, 260), (120, 290)):
        b.oval(x, y, 4, 4, 240)
    b.stroke([(265, 64), (265, 356)], 9), b.box(0, 400, 533, 100, 215, 6)
    b.sleeper(280, 412, 1.05), b.text(120, 210, "Z", 40, 240), b.text(165, 150, "Z", 60, 240)
    c = Panel(533, 500, 25)
    for side in (-1, 1):
        c.oval(266 + side * 118, 250, 92, 100, 250), c.oval(266 + side * 118, 250, 30, 82, INK)
        for dy in (0, 40):
            c.stroke([(266 + side * 60, 410 + dy / 2), (266 + side * 250, 390 + dy)], 5, 150)
    c.shape([(240, 372), (292, 372), (266, 402)], 190), c.text(266, 70, "?", 84, 245)
    d = Panel(1100, 492, 30)
    d.stars(3, 250), d.sea(400, (55, 40, 25)), d.tower(300, 430, 0.86, False)
    d.caption(560, 60, "The lamp is out!", 50)
    return [(a, 0, 0), (b, 0, 674), (c, 567, 674), (d, 0, 1208)]


def second():
    a = Panel(480, 760, 175)
    for k in range(9):
        a.box(k * 60 - 20, 690 - k * 72, 560, 900, 235 - k * 13, 5)
    a.cat(265, 400, 0.62, look=1)
    for k in range(3):
        a.stroke([(40 + k * 14, 250 + k * 50), (140 + k * 10, 250 + k * 50)], 7)
    a.text(150, 140, "TAP TAP\nTAP", 56)
    b = Panel(586, 760, 45)
    b.stars(8, 400), b.sea(500, (70, 50, 35, 22)), b.boat(300, 560, 1.15, 120)
    b.says(300, 150, "Where is\nthe light?", 46, to=(270, 330))
    c = Panel(533, 440, 110)
    c.box(300, 40, 200, 360, 80, 6), c.oval(400, 160, 74, 100, 45, 6), c.box(360, 262, 80, 60, INK)
    c.box(120, 180, 100, 160, 235, 6), c.box(152, 206, 36, 60, INK)
    c.stroke([(0, 430), (130, 290)], 74), c.oval(142, 272, 48, 42, INK)
    for k in range(3):
        c.oval(118 + 26 * k, 244 + 4 * abs(k - 1), 10, 12, 190)
    d = Panel(533, 440, 250)
    for k in range(24):
        t = k * math.tau / 24
        d.shape([(266 + 120 * math.cos(t - 0.05), 220 + 120 * math.sin(t - 0.05)), (266 + 520 * math.cos(t), 220 + 520 * math.sin(t)), (266 + 120 * math.cos(t + 0.05), 220 + 120 * math.sin(t + 0.05))], INK)
    d.text(266, 220, "CLICK!", 76)
    e = Panel(1100, 432, 50)
    e.stars(4, 220), e.beam(250, 104, 1100, 150), e.sea(340, (80, 55, 35)), e.tower(250, 380, 0.75, True), e.boat(850, 330, 0.8, 255)
    return [(a, 0, 0), (b, 514, 0), (c, 0, 794), (d, 567, 794), (e, 0, 1268)]


def third():
    a = Panel(1100, 560, 215)
    a.shape([(0, 0), (1100, 60), (1100, 420), (0, 160)], 250)
    a.sea(430, (150, 110, 70)), a.boat(690, 440, 1.6, 255)
    a.oval(520, 330, 34, 36, 240, 5), a.box(488, 288, 64, 18, INK), a.box(498, 262, 44, 28, INK)
    a.shape([(488, 366), (552, 366), (566, 440), (474, 440)], 70, 5), a.stroke([(492, 380), (430, 290)], 18)
    a.oval(510, 328, 4, 5, INK), a.oval(532, 328, 4, 5, INK), a.curve((508, 344), (521, 356), (534, 344), 4)
    a.says(230, 130, "Thank you,\nwhoever you are!", 42, to=(470, 300))
    b = Panel(533, 560, 245)
    b.fish(280, 220, 1.7, -1), b.curve((20, 520), (60, 260), (150, 190), 6, 120), b.curve((60, 540), (110, 320), (190, 270), 6, 120)
    b.text(300, 440, "FLOP", 90)
    c = Panel(533, 560, 185)
    c.box(0, 470, 533, 90, 120, 6), c.cat(250, 500, 1.1, look=-1), c.fish(110, 500, 0.8)
    c.says(420, 90, "!", 60)
    d = Panel(1100, 512, 55)
    d.stars(6, 300), d.oval(930, 120, 60, 60, 245), d.box(0, 400, 1100, 112, 200, 6), d.sleeper(520, 412, 1.25)
    d.stroke([(790, 392), (930, 392)], 7, 240)
    for k in range(4):
        d.stroke([(810 + 28 * k, 372), (810 + 28 * k, 412)], 6, 240)
    d.shape([(930, 392), (965, 366), (985, 392), (965, 416)], 240, 4), d.shape([(790, 392), (760, 370), (760, 414)], 240, 4)
    d.text(250, 250, "Z", 50, 240), d.text(310, 170, "Z", 76, 240)
    d.caption(560, 40, "The end.", 42)
    return [(a, 0, 0), (b, 0, 594), (c, 567, 594), (d, 0, 1188)]


def main(target):
    with zipfile.ZipFile(target, "w") as book:
        for number, panels in enumerate((first(), second(), third()), 1):
            page = Image.new("L", (W, H), PAPER)
            for panel, x, y in panels:
                x, y = x + EDGE, y + EDGE
                page.paste(INK, (x - 6, y - 6, x + panel.w + 6, y + panel.h + 6))
                page.paste(panel.image.resize((panel.w, panel.h), Image.LANCZOS), (x, y))
            data = io.BytesIO()
            page.save(data, "PNG")
            book.writestr(f"{number:03}.png", data.getvalue())


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
