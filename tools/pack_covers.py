#!/usr/bin/env python3
"""Copies every series' .cover.x4 from mangaproc's output into the app's covers folder,
for a card whose series folders were copied before they had one.

    pack_covers.py <output folder> <app folder>/covers
"""
import pathlib
import shutil
import sys


def pack(source, target):
    covers = sorted(pathlib.Path(source).rglob(".cover.x4"))
    target = pathlib.Path(target)
    target.mkdir(parents=True, exist_ok=True)
    for cover in covers:
        shutil.copyfile(cover, target / f"{cover.parent.name}.x4")
    return len(covers)


if __name__ == "__main__":
    if len(sys.argv) != 3 or not pathlib.Path(sys.argv[1]).is_dir():
        sys.exit(__doc__)
    count = pack(*sys.argv[1:])
    print(f"{count} covers in {sys.argv[2]}")
    sys.exit(0 if count else 1)
