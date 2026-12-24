"""Writes a track and what is known about it, in the form that the exam reads."""

import csv
import hashlib
import math
import random
from pathlib import Path

import numpy as np
import soundfile
from scipy.signal import resample_poly

import measure

RATE = 44100


class Track:
    """One track of the test: a sound and its truth. Times are in seconds."""

    def __init__(self, name, sound, rate, steady, beats=(), bars=(), kicks=(), exact=0.0, about=""):
        if rate != RATE:
            part = math.gcd(rate, RATE)
            sound = resample_poly(sound, RATE // part, rate // part, axis=0)
        self.name, self.sound, self.steady, self.exact, self.about = name, sound, steady, exact, about
        self.beats, self.bars, self.kicks = (np.asarray(t, dtype=float) for t in (beats, bars, kicks))

    def cut(self, first, seconds):
        """Keeps only a part. The times move with it."""
        self.sound = self.sound[int(first * RATE) : int((first + seconds) * RATE)]
        first, end = int(first * RATE) / RATE, len(self.sound) / RATE
        for word in ("beats", "bars", "kicks"):
            times = getattr(self, word) - first
            setattr(self, word, times[(times >= 0) & (times < end - 0.05)])
        return self

    def check(self):
        return measure.check(self.sound, RATE, self.beats)

    def truth(self):
        lines = [f"steady {self.steady:.6f}"] if self.steady else []
        lines.append(f"exact {self.exact:g}")
        for word, times in (("beat", self.beats), ("kick", self.kicks), ("bar", self.bars)):
            lines += [f"{word} {time:.6f}" for time in times]
        return "\n".join(lines) + "\n"


def dice(*words):
    """Random numbers that are the same each time for the same words."""
    return random.Random(hashlib.sha256("/".join(map(str, words)).encode()).hexdigest())


class Output:
    """The two folders of a set, and the list of what was thrown out."""

    def __init__(self, work, name):
        self.work, self.name, self.out, self.rows = Path(work), name, [], []
        for side in ("tuning", "held"):
            folder = self.work / f"{name}-{side}"
            folder.mkdir(parents=True, exist_ok=True)
            # Only what an earlier run of this script wrote.
            for old in [*folder.glob("*.flac"), *folder.glob("*.flac.truth.txt")]:
                old.unlink()

    def drop(self, name, why):
        self.out.append((name, why))
        print(f"{self.name}: out: {name}: {why}", flush=True)

    def add(self, side, track, group, checked=None):
        sound = track.sound
        loudest = float(np.abs(sound).max())
        if loudest > 0.99:
            sound = sound * (0.99 / loudest)
        path = self.work / f"{self.name}-{side}" / f"{track.name}.flac"
        soundfile.write(path, sound, RATE, subtype="PCM_16")
        path.with_name(path.name + ".truth.txt").write_text(track.truth())
        checked = checked or {}
        self.rows.append(
            dict(
                side=side, name=track.name, group=group, seconds=round(len(sound) / RATE, 1),
                bpm=round(track.steady, 4) if track.steady else "none", exact=track.exact, beats=len(track.beats),
                bars=len(track.bars), kicks=len(track.kicks),
                **{key: round(float(value), 2) for key, value in checked.items()}, about=track.about,
            )
        )  # fmt: skip

    def finish(self, store):
        notes = self.work / "notes"
        notes.mkdir(exist_ok=True)
        keys = list(dict.fromkeys(key for row in self.rows for key in row))
        with open(notes / f"{self.name}.tsv", "w") as file:
            table = csv.DictWriter(file, keys, delimiter="\t", restval="")
            table.writeheader()
            table.writerows(self.rows)
        (notes / f"{self.name}.out.tsv").write_text("".join(f"{name}\t{why}\n" for name, why in self.out))
        lines = [f"{self.name}\t{name}\t{sha}\t{url}\t{store.credit.get(name, '')}\n" for name, (sha, url) in sorted(store.used.items())]
        (notes / f"{self.name}.sources.tsv").write_text("".join(lines))
        for side in ("tuning", "held"):
            rows = [row for row in self.rows if row["side"] == side]
            minutes = sum(row["seconds"] for row in rows) / 60
            groups = len({row["group"] for row in rows})
            print(f"{self.name}-{side}: {len(rows)} tracks from {groups} groups, {minutes:.1f} minutes")
        print(f"{self.name}: {len(self.out)} taken out")
