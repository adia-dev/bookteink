#!/usr/bin/env python3
"""A stand-in card for the desktop runner: the same folders, names and covers as a real
mangaproc output, with empty chapter files.

    mirror_card.py <output folder> <new folder> [read chapters per series, e.g. "Berserk=12"]...
"""
import pathlib
import shutil
import sys

source, target = map(pathlib.Path, sys.argv[1:3])
read = dict(arg.rsplit("=", 1) for arg in sys.argv[3:])
rows = []
for folder in sorted(p for p in (source / "mangas").iterdir() if p.is_dir()):
    out = target / "Mangas" / folder.name
    out.mkdir(parents=True)
    names = sorted(p.name for p in folder.iterdir() if p.suffix in (".xtc", ".xtch"))
    for name in names:
        (out / name).touch()
    if (folder / ".cover.x4").exists():
        shutil.copyfile(folder / ".cover.x4", out / ".cover.x4")
    done = int(read.get(folder.name, 0))
    percent = [100] * done + ([45] if done else [])
    rows += [f"/Mangas/{folder.name}/{n}\t{n.rsplit('.', 1)[0]}\t\t{p}" for n, p in zip(names, percent)][::-1]
(target / ".dessen").mkdir()
(target / ".dessen/shelf.tsv").write_text("\n".join(rows) + "\n")
