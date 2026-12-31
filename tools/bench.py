#!/usr/bin/env python3
"""Counts what the app asks of the reader, on a made-up card of 2,100 manga files and
300 EPUBs: calls to the firmware, bytes from and to the card, screen refreshes and the
app's own instructions. `after` is how many of the calls came once the screen was drawn, and
`M after` the instructions: the firmware drops every tap until those are done. Times on a computer say little about a reader, so none are given.

    make dist/bookteink/app.bin && python3 tools/bench.py [--check] [app.bin]
"""
import collections
import importlib.util
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUILD = ROOT / "target/bench"
RUNNER = BUILD / "build/dessen"
sys.dont_write_bytecode = True


def build():
    """dessen's runner, saying what each call to the card moved."""
    if RUNNER.exists() and RUNNER.stat().st_mtime > pathlib.Path(__file__).stat().st_mtime:
        return
    shutil.rmtree(BUILD, ignore_errors=True)
    shutil.copytree(ROOT / "vendor/dessen", BUILD, ignore=shutil.ignore_patterns("build", ".git"))
    file = BUILD / "freeink/DessenFreeInk.cpp"
    code = file.read_text()
    note = '''namespace {
int note(const char* what, const char* path, int result, int bytes) {
  fprintf(stderr, "@ %s %d %s\\n", what, bytes < 0 ? 0 : bytes, path);
  return result;
}
}  // namespace
'''
    code = code.replace("using namespace freeink::ui;", "#include <cstdio>\n" + note + "using namespace freeink::ui;", 1)
    for call, what in (("fsRead(pbuf, out, outLen)", "read"), ("fsReadAt(pbuf, offset, out, outLen)", "read"),
                       ("fsList(pbuf, reinterpret_cast<char*>(out), outLen)", "list"), ("fsDelete(pbuf)", "delete"),
                       ("bookProgress(pbuf)", "progress"), ("bookCover(pbuf, height, pixels, cap)", "cover")):
        assert code.count(f"return s->{call};") == 1, call
        code = code.replace(f"return s->{call};", f'{{ const int n = s->{call}; return note("{what}", pbuf, n, n); }}')
    code = code.replace('const int n = s->bookProgress(pbuf);', 'int n = s->bookProgress(pbuf); if (n < 0 && strstr(pbuf, "/Series 1")) n = 100;')
    # A folder's files are each opened to be listed; a dithered picture is drawn run by run.
    code = code.replace('return note("list", pbuf, n, n);', 'for (int i = 0, k = 0; i <= n; i++) if (i == n) fprintf(stderr, "@ files %d -\\n", k); else k += out[i] == 10; return note("list", pbuf, n, n);')
    drawn = "  BitmapRef ref;\n"
    assert code.count(drawn) == 1 and '"@ files' in code
    code = code.replace(drawn, """  int runs = 0;
  for (uint32_t row = 0; row < bh; row++)
    for (uint32_t col = 0, last = 0; col < bw; col++) {
      const uint32_t ink = data[row * ((bw + 7) / 8) + col / 8] >> (7 - col % 8) & 1;
      runs += ink && !last;
      last = ink;
    }
  fprintf(stderr, "@ runs %d -\\n", runs);
""" + drawn)
    write = "return s->fsWrite(pbuf, out, outLen);"
    assert code.count(write) == 1
    code = code.replace(write, '{ const int n = s->fsWrite(pbuf, out, outLen); return note("write", pbuf, n, outLen); }')
    file.write_text(code)
    file = BUILD / "host/Session.cpp"
    code = file.read_text().replace("mem_(1u << 20, 0)", "mem_(4u << 20, 0)")
    end = "int Session::status() const {\n"
    assert code.count(end) == 1
    code = code.replace(end, end + '  fprintf(stderr, "@ cpu %llu -\\n", (unsigned long long)host_.vm().icount);\n')
    shown = 'emit("refresh");\n        if (snapshot_)'
    assert code.count(shown) == 1
    idle = "if (state == State::Waiting) waiting_ = true;"
    assert code.count(idle) == 1
    code = code.replace(idle, 'if (state == State::Waiting) { waiting_ = true; fprintf(stderr, "@ wait %llu -\\n", (unsigned long long)host_.vm().icount); }')
    code = code.replace(shown, 'fprintf(stderr, "@ refresh %llu -\\n", (unsigned long long)host_.vm().icount);\n        ' + shown)
    file.write_text(code)
    file = BUILD / "host/DesktopServices.cpp"
    code = file.read_text()
    start = "int DesktopServices::recents(char* out, uint32_t cap) {\n"
    assert code.count(start) == 1
    count = '  int lines = 0;\n  for (char c : recentsFixture) lines += c == 10;\n  fprintf(stderr, "@ recents %d -\\n", lines);\n'
    file.write_text(code.replace(start, start + count))
    subprocess.run(["make", "-C", BUILD, "RUST=no", f"FREEINK_SDK={ROOT}/vendor/freeink-sdk", "build/dessen"], check=True, stdout=subprocess.DEVNULL)


def card(root):
    screens = load("tests/screens.py")
    made = screens.Card(root)
    for s in range(70):
        made.series(f"/Mangas/Series {s:02}", screens.chapters(f"Series {s:02}", 1, 30), cover=True)
    for b in range(300):
        name = f"/Books/{b % 12:02}/Book {b:03}.epub"
        made.book(name, f"The Book of {b:03}", f"Writer {b % 50}", f"Saga {b % 30}" if b % 3 else "", str(b // 30), "It goes on for a while. " * 12)
        with zipfile.ZipFile(made.root / name[1:], "a") as z:
            for part in range(40):
                z.writestr(f"text/part{part:03}.xhtml", bytes(8000))
    read = [(f"/Mangas/Series {s:02}/Series {s:02} {n:03}.xtch", 100) for s, n in ((3, 9), (3, 8), (40, 2), (7, 30), (7, 29))]
    made.opened(*read, *[(f"/Books/{b % 12:02}/Book {b:03}.epub", b % 100) for b in (5, 17, 100, 201, 299)])
    # The log CrossPoint keeps: 3,000 sessions of 5 minutes over two years.
    cache = made.root / ".crosspoint"
    cache.mkdir(exist_ok=True)
    for n in range(305):
        (cache / f"xtc_{n}").mkdir()
    with open(cache / "reading_sessions.jsonl", "w") as log:
        for n in range(3000):
            at = 10 + n // 30 % 10  # the 300 files that `build` says were read
            log.write(session(f"/Mangas/Series {at}/Series {at} {n % 30 + 1:03}.xtch", 1798500000 - (3000 - n) * 21000))
    return made


def session(path, start, secs=300):
    title = path.rsplit("/", 1)[1].rsplit(".", 1)[0]
    return f'{{"doc":"{"0" * 32}","start":{start},"secs":{secs},"tz":60,"from":0,"to":10000,"title":"{title}","path":"{path}","clk":1}}\n'


def load(path):
    spec = importlib.util.spec_from_file_location(pathlib.Path(path).stem, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run(root, app, keys):
    env = dict(os.environ, DESSEN_FS_ROOT=root, DESSEN_SCREEN="480x800", DESSEN_PSRAM="1", DESSEN_BOARD="touch", DESSEN_COVERS="1", DESSEN_NOW="1798500000")
    done = subprocess.run([RUNNER, app], input=keys.encode(), env=env, capture_output=True, timeout=60)
    err = done.stderr.decode()
    assert "panicked" not in err and "FAULT" not in err, err[-500:]
    count = collections.Counter()
    late = drawn = waits = 0
    for what, amount in re.findall(r"^@ (\w+) (\d+) ", err, re.M):
        if what == "cpu":
            count["cpu"] = int(amount)
            continue
        if what == "wait":
            waits = int(amount)
            continue
        if what in ("files", "runs", "recents"):
            count[what] += int(amount)
            continue
        count[what] += 1
        if what == "refresh":
            drawn, amount = int(amount), 0
        late = 0 if what == "refresh" else late + 1
        count["in" if what in ("read", "list", "cover") else "out" if what == "write" else "none"] += int(amount)
    count["late"], count["wait"] = late, waits - drawn
    return count


HOME, RECENT, SERIES, BOOKS, MANGA = (f"t{x},206;" for x in (49, 122, 196, 270, 343))
MENU = "t30,776;"


def phases(err):
    out, at, before, now = [], 0, [0, 0, 0], [0, 0, 0]
    for what, amount in re.findall(r"^@ (\w+) (\d+) ", err, re.M):
        amount = int(amount)
        if what in ("refresh", "wait"):
            now[2], at = now[2] + amount - at, amount
            if what == "refresh":
                before, now = [a + b for a, b in zip(before, now)], [0, 0, 0]
            else:
                out.append((before, now))
                before, now = [0, 0, 0], [0, 0, 0]
        elif what not in ("cpu", "files", "runs", "recents"):
            now[0], now[1] = now[0] + 1, now[1] + amount
    return out


def check(app):
    """The firmware drops every tap between a refresh and the app's next wait, so nothing
    may be done there."""
    build()
    bad = []
    with tempfile.TemporaryDirectory() as root:
        card(root)
        run(root, app, "")
        env = dict(os.environ, DESSEN_FS_ROOT=root, DESSEN_SCREEN="480x800", DESSEN_PSRAM="1", DESSEN_BOARD="touch", DESSEN_COVERS="1", DESSEN_NOW="1798500000")
        done = subprocess.run([RUNNER, app], input=("^^v" + BOOKS + "^" + SERIES + MANGA + "^").encode(), env=env, capture_output=True, timeout=60)
        for n, (_, after) in enumerate(phases(done.stderr.decode())):
            if after[0] or after[2] > 50000:
                bad.append(f"shelf, step {n}: {after} after the refresh")
    print("\n".join(bad) or "Nothing is done between a refresh and the wait for the next tap.")
    sys.exit(bool(bad))


def main(app):
    build()
    texts = load("tests/screens.py")
    texts.APP = app

    class Elsewhere(texts.Card):
        def __init__(self, folder):
            self.root = pathlib.Path(folder)
            self.now = texts.NOW

    print(f"{'':25}{'card and firmware calls':42}{'opens':>7}{'KB in':>7}{'KB out':>8}{'refresh':>9}{'k runs':>7}{'M instr':>9}{'after':>7}{'M after':>9}")
    with tempfile.TemporaryDirectory() as root:
        made = card(root)

        def refresh():
            with tempfile.TemporaryDirectory() as copy:
                shutil.copytree(root, copy, dirs_exist_ok=True)
                return MENU + texts.Card.run(Elsewhere(copy), MENU).at("Refresh")

        def show(name, count):
            calls = " ".join(f"{what} {count[what]}" for what in ("read", "write", "list", "delete", "progress", "cover", "recents") if count[what])
            # What the firmware opens for each: a book's progress is three files, and it
            # looks that up for each of the recent books when asked for their list.
            opens = sum(count[what] for what in ("read", "write", "delete", "list", "files", "cover")) + 3 * (count["progress"] + count["recents"])
            print(f"{name:25}{calls or '-':42}{opens:7}{count['in'] / 1024:7.0f}{count['out'] / 1024:8.1f}{count['refresh']:9}{count['runs'] / 1000:7.0f}{count['cpu'] / 1e6:9.2f}{max(count['late'], 0):7}{count['wait'] / 1e6:9.3f}")

        def step(name, before, keys):
            """What `keys` cost on top of `before`, each on its own copy of the card."""
            counts = []
            for k in (before, before + keys):
                with tempfile.TemporaryDirectory() as copy:
                    subprocess.run(["cp", "-Rc" if sys.platform == "darwin" else "-R", f"{root}/.", copy], check=True)
                    counts.append(run(copy, app, k))
            late = {k: counts[1][k] for k in ("late", "wait")}
            counts[1].subtract(counts[0])
            counts[1].update(late)
            show(name, counts[1])

        show("first start", run(root, app, ""))
        run(root, app, HOME + BOOKS + HOME)
        show("start", run(root, app, ""))
        step("next page", "", "^")
        run(root, app, "^" + SERIES + "^" + BOOKS + "^" + HOME)
        step("next page, shown before", "", "^")
        step("page back", "^", "v")
        step("tab: Books", "", BOOKS)
        step("tab: Series", "", SERIES)
        step("tab: Recent", "", RECENT)
        step("open a series", MANGA, "t80,300;")
        step("back from it", MANGA + "t80,300;", "b")
        step("menu", "", MENU)
        step("menu closed", MENU, "t440,100;")
        step("stats", MENU, "t100,430;")
        step("page of cards", "", "t440,776;")
        step("Books as a bookshelf", BOOKS + "t446,206;", "t330,354;")
        step("its next page", BOOKS + "t446,206;t330,354;", "^")
        step("Series as stacks", SERIES + "t446,206;", "t330,305;")
        step("search", "", "t402,206;saga\n")
        step("Refresh, no change", "", refresh())
        step("series after Refresh", refresh() + MANGA, "t80,300;")
        made.book("/Books/03/New.epub", "New", "Someone")
        step("Refresh, one new", "", refresh())
        made.opened(("/Mangas/Series 03/Series 03 010.xtch", 100), ("/Mangas/Series 03/Series 03 009.xtch", 100), ("/Books/05/Book 005.epub", 30))
        with open(made.root / ".crosspoint/reading_sessions.jsonl", "a") as log:
            log.write(session("/Mangas/Series 03/Series 03 010.xtch", 1798499000))
        show("start after reading", run(root, app, ""))
        # Opened from here, read to the end, and back in the app.
        run(root, app, MANGA + "t80,300;t100,75;")
        made.opened(("/Mangas/Series 00/Series 00 001.xtch", 100), ("/Mangas/Series 03/Series 03 010.xtch", 100))
        with open(made.root / ".crosspoint/reading_sessions.jsonl", "a") as log:
            log.write(session("/Mangas/Series 00/Series 00 001.xtch", 1798499500))
        show("back from a chapter", run(root, app, ""))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--check"]:
        check(sys.argv[2] if len(sys.argv) > 2 else ROOT / "dist/bookteink/app.bin")
    main(sys.argv[1] if len(sys.argv) > 1 else ROOT / "dist/bookteink/app.bin")
