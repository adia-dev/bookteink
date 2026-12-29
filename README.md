# Bookteink: books and manga on the Xteink X4 Pro

[![Tests](https://github.com/adia-dev/bookteink/actions/workflows/test.yml/badge.svg)](https://github.com/adia-dev/bookteink/actions/workflows/test.yml)
[![Release](https://img.shields.io/github/v/release/adia-dev/bookteink?include_prereleases)](https://github.com/adia-dev/bookteink/releases)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

A home screen for people who read both: the book you are on, tabs, and covers for your ebooks
and your manga, with every series on one stack. Bookteink (formerly Manga Shelf) is a small app
for [CrossPoint Reader](https://github.com/crosspoint-reader/crosspoint-reader), the open-source
e-reader firmware. It is inspired by [Bookshelf](https://github.com/AndyHazz/bookshelf.koplugin)
for KOReader, but not affiliated with it.

![Three Bookteink screens: the home with the current book, tabs and covers; the list of recent books and chapters; and covers over the full screen](docs/hero.png)

*Screenshots from CrossPoint's simulator, with invented titles and generated covers.*

> [!IMPORTANT]
> **Early version**, in use on a real X4 Pro. It needs a development build of CrossPoint:
> release 2.1.0 cannot run it.
> This is an unofficial community app, not made by, endorsed by or affiliated with Xteink or the
> CrossPoint project.

## What it does

- Shows the book or chapter you opened last at the top, with its progress. Tap it to read on.
- **Home** mixes books and manga, last read first. **Recent** lists what you opened, and
  **Series**, **Books** and **Manga** narrow it down. Search finds titles, authors and series.
- Stacks a series under one cover: a manga folder, or ebooks that name the same series.
  `12/73` means 12 read, and a ribbon means all of it. It opens where you left off.
- Reads title, author, series and description from EPUB files. TXT and MD files show their name.
- Fills the screen with covers when you tap the squares at the bottom right.
- Shows your **reading stats**: today, this week, your streak, a calendar, weeks and months, and
  the titles you spent most time on.
- Can replace CrossPoint's home screen. Files, Library, Plugins, File Transfer and Settings are
  in the menu at the bottom left.
- Only reads your books. What it remembers goes into its own folder.

## What you need

- An Xteink X4 Pro. Other CrossPoint readers with external RAM (PSRAM) may work, but none has been tried.
- A CrossPoint build that runs dessen apps. That is the `develop` branch for now. Bookteink
  was tested against commit
  [`82bb8a3c`](https://github.com/crosspoint-reader/crosspoint-reader/commit/82bb8a3cb7d0d711afc2a3d360c9c61e00d95171)
  of 27 December 2026.
- EPUB, TXT or MD books, or manga already converted to XTC or XTCH.

## Install

1. **Get a CrossPoint development build**, if you accept that it is less stable than a release.
   Signed in to GitHub, open the
   [CI runs of the `develop` branch](https://github.com/crosspoint-reader/crosspoint-reader/actions/workflows/ci.yml?query=branch%3Adevelop),
   choose a successful one, and download `firmware-x4pro.bin` under Artifacts. Install it as
   [CrossPoint's instructions](https://github.com/crosspoint-reader/crosspoint-reader#install-firmware)
   describe for a specific version.
2. **Download `bookteink-0.3.0.zip`** from the
   [releases](https://github.com/adia-dev/bookteink/releases) and unzip it.
3. **Copy the `bookteink` folder** into a folder named `plugins` at the top of the memory card.
4. On the reader, set **Settings → Connectivity → Plugins** to Enabled.
5. Open **Home → Plugins → Bookteink**. The first start looks through the whole card.

To update, copy the new folder over the old one. Your progress stays.

### Coming from Manga Shelf

Copy the `bookteink` folder beside `/plugins/manga-shelf`, and leave the old folder there for now.
On its first start Bookteink copies the progress, series and view it finds in it, and never
changes it. If Manga Shelf was your home screen, choose Bookteink as Home Launcher:
CrossPoint keeps opening the old app until you do.

After that you can delete `/plugins/manga-shelf`. If you had put covers in its `covers` folder,
move that folder to `/plugins/bookteink` first.

### Make it your home screen

Choose Bookteink in **Settings → Display → Home Launcher**. Closing a chapter or volume then
brings you back to its series. For CrossPoint's own home, hold the top left corner of the screen.

### Remove it

Set Home Launcher back to the default and delete `/plugins/bookteink` from the card.

## Reading stats

![Three stats screens: a calendar with darker days for more reading, bars for weeks and months, and the titles read most](docs/stats.png)

Choose **Reading Stats** in the menu at the bottom left.

- **Calendar**: the longer you read, the darker the day. Tap a day for its books and manga.
  Swipe to change the month.
- **Trend**: the last 12 weeks and 12 months.
- **Titles**: what you spent most time on. The chapters of a manga count as one title.
- **Daily goal**: tap the line below the totals. Without a goal, dark means 45 minutes or more.

The times come from a log that CrossPoint keeps by itself, in release 2.1.0 and in development
builds, for EPUB, TXT, MD, XTC and XTCH. Bookteink only reads that log, so your stats go back
as far as it does. The log leaves out:

- pages you turn within 2 seconds, and sittings under 10 seconds;
- anything read while the reader's clock is not set, as after an empty battery.

A streak counts days with any reading, whatever the goal. A file that you rename or move counts
as a new title.

## Folders on the card

```
/plugins/bookteink/app.bin
                     manifest.json
/Mangas/Clockwork Orchard/Clockwork Orchard 001.xtch
                          Clockwork Orchard 002.xtch
                          .cover.x4                    (optional)
```

Books can be anywhere. Two or more EPUBs with the same series, as calibre writes it, become
one stack in the order of their numbers.

For manga, the folder's name is the series' name. Files are listed in number order (2 before 10, 0.09
before 0.1), and `Clockwork Orchard 014 - Rain.xtch` shows as "Chapter 14 - Rain". A file that
holds several chapters, like `Clockwork Orchard 001-025.xtch`, shows as "Chapters 1-25".

## Covers

CrossPoint makes the covers of EPUBs, so a page of new books takes a moment the first time.

A manga series without a cover gets a plain tile with its title. To add covers, put a picture named
`cover.jpg`, `cover.png` or `cover.webp` in each series folder, then run this on your computer
(Python 3 with [Pillow](https://pillow.readthedocs.io)):

```sh
python3 tools/make_covers.py /path/to/your/manga
```

It writes a hidden `.cover.x4` into each series folder. Copy those to the card with the manga.

To write them with your own converter: the bytes `MSC1`, the width and height as 16-bit
little-endian numbers, then 1-bit rows padded to whole bytes, most significant bit first,
1 = black. Use 116 × 160 pixels, since covers are not scaled. The app also looks for
`covers/<series name>.x4` in its own folder.

## Questions

**It is not in the Plugins list.** Check that Plugins is enabled, that the file is at
`/plugins/bookteink/app.bin`, and that your CrossPoint runs dessen apps (2.1.0 does not).

**New books are missing.** Choose Refresh in the menu. The card is only searched the first time and when you ask.

**Something I finished is not marked as read.** CrossPoint tells apps about the last 10 books,
and its log knows the rest, unless the clock was not set. For manga, choose Refresh and open
the series again. An EPUB counts as read once you go past its last page.

**Titles in Japanese show as boxes.** CrossPoint's own font for menus has no Japanese letters.

**Swiping right left the app.** CrossPoint reads a right swipe from the left edge as Back. On
the first page, Back leaves. Start the swipe further in.

**Does it convert manga, or download it?** No. It shows files that are already on the card.

## Build and test

You need Rust, Python 3, make, a C++ compiler, and the zlib and OpenSSL headers.
On Linux, also LLVM, for `llvm-objcopy`.

```sh
git clone https://github.com/adia-dev/bookteink
cd bookteink
git submodule update --init
rustup target add riscv32im-unknown-none-elf
make          # the app, in dist/bookteink
make test     # unit tests, then the built app on dessen's desktop runner
```

`src/lib.rs`, `src/library.rs`, `src/epub.rs` and `src/stats.rs` hold everything that needs no
screen: finding and sorting books, progress, reading EPUBs, adding up reading time.
`src/main.rs` and `src/stats_screen.rs` draw and handle touch and keys. `tests/screens.py` runs the app against
made-up cards. CrossPoint's fonts are wider than the desktop runner's, so check layouts in
[CrossPoint's simulator](https://github.com/crosspoint-reader/crosspoint-simulator) as well.
`tools/demo_card.py` makes the card in the pictures above, and `tools/bench.py` counts what each
action asks of the card.

## Credits and licence

Built on [CrossPoint Reader](https://github.com/crosspoint-reader/crosspoint-reader) and
[dessen](https://github.com/Free-Ink/dessen), its app kit and sandbox. The layout is inspired by
[Bookshelf](https://github.com/AndyHazz/bookshelf.koplugin) for KOReader. This project is not
affiliated with it, and no code or images come from it.

Bookteink is under the [MIT licence](LICENSE). See [THIRD_PARTY.md](THIRD_PARTY.md) for the
software it includes.
