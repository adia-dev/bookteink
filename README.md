# Bookteink (formerly Manga Shelf): a manga library for the Xteink X4 Pro

[![Tests](https://github.com/adia-dev/bookteink/actions/workflows/test.yml/badge.svg)](https://github.com/adia-dev/bookteink/actions/workflows/test.yml)
[![Release](https://img.shields.io/github/v/release/adia-dev/bookteink?include_prereleases)](https://github.com/adia-dev/bookteink/releases)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

See your XTC and XTCH manga as a grid of covers, one per series, and pick up at the chapter
where you stopped. Bookteink, called Manga Shelf up to version 0.1.0, is a small app for
[CrossPoint Reader](https://github.com/crosspoint-reader/crosspoint-reader), the open-source
e-reader firmware.

![Two Manga Shelf screens: a grid of nine series covers with chapters read, and the chapter list of one series with chapter 13 at 45 percent](docs/hero.png)

*Screenshots from CrossPoint's simulator, with invented series and generated covers.*

> [!IMPORTANT]
> **Early version.** 0.1.0 is confirmed to work on a real X4 Pro. It needs a development build of
> CrossPoint: release 2.1.0 cannot run it. This is an unofficial community app, not made by,
> endorsed by or affiliated with Xteink or the CrossPoint project.

**Coming next:** a version for books as well as manga, under the new name. Until then the app
and its folder are still called Manga Shelf, as below.

## What it does

- Shows every folder that holds `.xtc` or `.xtch` files as one series, wherever it is on the card.
- Counts the chapters you have read: `12/73` on a cover, `Read` or a percentage in the list.
- Opens a series at the chapter you are on, and each chapter in CrossPoint's own reader.
- Reopens your last book from the top line, whether it is manga or not.
- Can replace CrossPoint's home screen, with Files, Library, Plugins and Settings one tap away.
- Only reads your manga. What it remembers goes into its own folder.

## What you need

- An Xteink X4 Pro. Other CrossPoint readers with external RAM (PSRAM) may work, but none has been tried.
- A CrossPoint build that runs dessen apps. That is the `develop` branch for now. Manga Shelf
  was tested against commit
  [`82bb8a3c`](https://github.com/crosspoint-reader/crosspoint-reader/commit/82bb8a3cb7d0d711afc2a3d360c9c61e00d95171)
  of 27 December 2026.
- Manga already converted to XTC or XTCH.

## Install

1. **Get a CrossPoint development build**, if you accept that it is less stable than a release.
   Signed in to GitHub, open the
   [CI runs of the `develop` branch](https://github.com/crosspoint-reader/crosspoint-reader/actions/workflows/ci.yml?query=branch%3Adevelop),
   choose a successful one, and download `firmware-x4pro.bin` under Artifacts. Install it as
   [CrossPoint's instructions](https://github.com/crosspoint-reader/crosspoint-reader#install-firmware)
   describe for a specific version.
2. **Download `manga-shelf-0.1.0.zip`** from the
   [releases](https://github.com/adia-dev/bookteink/releases) and unzip it.
3. **Copy the `manga-shelf` folder** into a folder named `plugins` at the top of the memory card.
4. On the reader, set **Settings → Connectivity → Plugins** to Enabled.
5. Open **Home → Plugins → Manga Shelf**.

### Make it your home screen

Choose Manga Shelf in **Settings → Display → Home Launcher**. Closing a chapter then brings you
back to its series. For CrossPoint's own home, hold the top left corner of the screen.

### Remove it

Set Home Launcher back to the default and delete `/plugins/manga-shelf` from the card.

## Folders on the card

```
/plugins/manga-shelf/app.bin
                     manifest.json
/Mangas/Clockwork Orchard/Clockwork Orchard 001.xtch
                          Clockwork Orchard 002.xtch
                          .cover.x4                    (optional)
```

The folder's name is the series' name. Files are listed in number order (2 before 10, 0.09
before 0.1), and `Clockwork Orchard 014 - Rain.xtch` shows as "Chapter 14 - Rain". A file that
holds several chapters, like `Clockwork Orchard 001-025.xtch`, shows as "Chapters 1-25".

## Covers

A series without a cover gets a plain tile with its title. To add covers, put a picture named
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
`/plugins/manga-shelf/app.bin`, and that your CrossPoint runs dessen apps (2.1.0 does not).

**New manga is missing.** Tap Refresh. The card is only searched the first time and when you ask.

**A chapter I finished is not marked Read.** CrossPoint tells apps about the last 10 books.
If you read more than that before returning to the shelf, tap Refresh and open the series again.

**Swiping right left the app.** CrossPoint reads a right swipe from the left edge as Back. On
the first page of covers, Back leaves. Start the swipe further in.

**Does it convert manga, or download it?** No. It shows files that are already on the card.

## Build and test

You need Rust, Python 3, make, a C++ compiler, and the zlib and OpenSSL headers.
On Linux, also LLVM, for `llvm-objcopy`.

```sh
git clone https://github.com/adia-dev/bookteink
cd bookteink
git submodule update --init
rustup target add riscv32im-unknown-none-elf
make          # the app, in dist/manga-shelf
make test     # unit tests, then the built app on dessen's desktop runner
```

`src/lib.rs` holds everything that needs no screen: finding series, sorting, progress.
`src/main.rs` draws and handles touch and keys. `tests/screens.py` runs the app against
made-up cards. CrossPoint's fonts are wider than the desktop runner's, so check layouts in
[CrossPoint's simulator](https://github.com/crosspoint-reader/crosspoint-simulator) as well.
`tools/demo_card.py` makes the card in the pictures above.

## Credits and licence

Built on [CrossPoint Reader](https://github.com/crosspoint-reader/crosspoint-reader) and
[dessen](https://github.com/Free-Ink/dessen), its app kit and sandbox.

Manga Shelf is under the [MIT licence](LICENSE). See [THIRD_PARTY.md](THIRD_PARTY.md) for the
software it includes.
