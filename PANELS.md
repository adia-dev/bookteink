# Reading panel by panel

> [!NOTE]
> **Experimental and optional.** This is only on the `panels` branch: no release has it, so you
> [build it yourself](README.md#build-and-test). Without `Panels` folders the app is the same as
> on `main`.

![Three screens: a list of chapters with a Panels switch at the bottom left, a whole comic page, and one panel of that page filling the width of the screen](docs/panels.png)

<img src="docs/panels.gif" width="300" alt="Recording: a chapter is opened from the list; each page shows whole and then panel by panel; the Home key goes back to the list">

*"The Lighthouse Cat" was drawn for this page by `tools/demo_comic.py`. Recorded in CrossPoint's
simulator, which does not show the flash and delay of an e-ink screen.*

## How it works

Put a second version of a chapter in a folder named `Panels` inside its series, under the same
file name:

```
/Mangas/Clockwork Orchard/Clockwork Orchard 001.xtch
                          Panels/Clockwork Orchard 001.xtch
```

It is an ordinary XTC or XTCH file: each page whole, and after it that page's panels, enlarged,
one to a screen. CrossPoint's own reader shows it, and turning the page goes to the next panel.

- Both versions are one chapter: one line in the list, one progress, one title in your stats.
- A small frame marks the chapters that open as panels. The others open as whole pages.
- The switch at the bottom left changes the series between **Panels** and **Pages**, and stays
  that way. The button beside it follows it.
- Hold a chapter to open the other version once. Each version keeps its own page in CrossPoint.

New `Panels` folders are found when you open the series, or with Refresh in the menu.

You can go back to the app from `main` and return at any time: both keep the same progress,
marks and settings. That one shows a `Panels` folder as a series of its own after a Refresh.

## What it does not do

- **It does not find panels, or make these files.** The converter that made the example is not
  part of this repository, so for now you need files of your own.
- Finding panels is not exact. In the recording, four panels of the second page stay together on
  one screen.
