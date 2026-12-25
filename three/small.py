"""A small set by hand: two songs for each player, and whatever fails. For the tests of `set.py`, which need no real plan."""

import os
import subprocess

from tracks import Track

SONGS = {"A": ["Alpha one", "Alpha two"], "B": ["Bravo one", "Bravo two"]}


def sticks(folder, write_stick, seconds=60):
    """Two sticks with numbers in place of music."""
    for who, songs in SONGS.items():
        files = [os.path.join(folder, f"{song}.wav") for song in songs]
        for song, file in zip(songs, files):
            Track(song, seconds).write_wav(file)
        subprocess.run([write_stick, os.path.join(folder, f"stick-{who}"), *files], check=True)
        for file in files:
            os.remove(file)


def failure(at, what, who=None, lasts=1.0):
    return {"at": at, "lasts": lasts, "what": what, "who": who, "moment": ""}


def plan(seconds, *failures):
    """Both songs play and both sliders are up, with a slow hand on B. A player that crashes is started again."""
    lives = {}
    for who, (first, second) in SONGS.items():
        crashes = [(one["at"], one["at"] + one["lasts"]) for one in failures if (one["what"], one["who"]) == ("crash", who)]
        starts, ends = [0.0, *(back for _, back in crashes)], [*(at for at, _ in crashes), seconds]
        lives[who] = [{"at": at, "until": until, "first": first, "script": script(until - at, second)} for at, until in zip(starts, ends) if at < until]
    turns = [[-1.0, name, value] for name, value in [("Main", 1.0), ("Phones", 1.0), ("Slider(A)", 1.0), ("Cue(B)", 1.0)]]
    turns += [[1 + step / 100, "Slider(B)", step / 100] for step in range(101)]
    # Both hands do something all the time.
    turns += [[at / 4, "Low(A)", 0.5 + at % 3 / 10] for at in range(8, int(seconds * 4))]
    return {
        "seed": 0, "seconds": float(seconds), "songs": [{"name": song, "on": who} for who, songs in SONGS.items() for song in songs],
        "lives": lives, "turns": sorted(turns, key=lambda turn: turn[0]), "failures": sorted(failures, key=lambda one: one["at"]),
        "drifts": {"A": [[0, 0]], "B": [[0, 0]], "card": [[0, 30]]}, "diary": [],
    }


def script(lasts, second):
    lines = ["0.05 play"]
    if lasts > 6:
        lines += [f"{lasts / 2} load {second}", f"{lasts / 2 + 0.5} play"]
    return "\n".join([*lines, f"{lasts} end"]) + "\n"
