# Manga Shelf

A manga library for [CrossPoint](https://github.com/crosspoint-reader/crosspoint-reader)
e-readers: one cover per series, its chapters with what you have read, and the reader's own
page view for the reading itself. Made for the Xteink X4 Pro; other touch and button boards
with external RAM should work.

- Series are the folders that hold `.xtc` or `.xtch` files, anywhere on the card.
- Tap a cover for its chapters; it opens where you left off.
- The top line goes on with the last book you opened, manga or not.
- Swipe, or press the side keys, to turn pages. The bottom bar leads to CrossPoint's own
  screens; Refresh looks for new manga.
- Back (also a right swipe from the left edge) goes back a page of covers, then leaves.

It only reads your manga. It writes three small files, all in its own folder.

## What it needs

A CrossPoint version that runs **dessen apps**. Release 2.1.0 does not; the `develop` branch
does. Built and tested against `develop` at `82bb8a3c` (27 December 2026).

## Install

1. `make covers COVERS=<mangaproc's X4 output>`, or just `make` without covers.
2. Copy `dist/manga-shelf` to the card as `/plugins/manga-shelf`.
3. On the reader: Settings → Connectivity → Plugins → Enabled, then Home → Plugins → Manga Shelf.
4. To start with it: Settings → Display → Home Launcher → Manga Shelf. Only then does closing a
   chapter lead back to the shelf. CrossPoint's own home stays one long press on the top left
   corner (or a one second Back) away.

To remove it, set Home Launcher back and delete `/plugins/manga-shelf`.

## Covers

The app shows `.cover.x4` from the series folder, else `covers/<series>.x4` from its own
folder, else a tile with the title. `mangaproc --device x4` writes the first;
`make covers` collects them for the second, for a card that already has its manga.

The format is `MSC1`, width and height (16 bits each, little-endian), then 1-bit rows, most
significant bit first, 1 = black. 116 × 160 fits the grid; covers are never scaled.

## Working on it

    git submodule update --init vendor/dessen vendor/freeink-sdk
    rustup target add riscv32im-unknown-none-elf
    make test

`src/lib.rs` holds everything that needs no screen and has unit tests; `src/main.rs` draws and
handles touch and keys. `tests/screens.py` runs the built app on dessen's desktop runner with
made-up cards. CrossPoint's fonts are wider than the runner's, so check layouts in
[its simulator](https://github.com/crosspoint-reader/crosspoint-simulator) too
(`simulator_x4_pro`, built with `-DCROSSPOINT_DESSEN_APPS=1`). `tools/mirror_card.py` makes a stand-in card from a real library, with empty
chapter files; keep those in `local/`, which git ignores.

## Limits

- What you read is learnt from CrossPoint's recent books at each start, and from every file
  the first time a series is opened. If a chapter is missing, Refresh and open the series again.
- Files directly in the card's root show up as "Loose Files".
- Two series folders with the same name share the cover kept in the app's folder.

## Licence

MIT, see `LICENSE`. `vendor/` holds submodules, not copies: [dessen](https://github.com/Free-Ink/dessen)
(its Rust kit, linked into the app, is declared MIT in its `Cargo.toml`) and
[freeink-sdk](https://github.com/Free-Ink/freeink-sdk) (its own `LICENSE` and `NOTICE`; only
the desktop runner uses it). Covers belong to their publishers and are not in this repository.
