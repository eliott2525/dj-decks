"""Sets that need another way of building: tracks that we put together from loops, and GiantSteps, where only the tempo
is known."""

import hashlib
import io
import json
import re
import tarfile
import zipfile
from collections import defaultdict

import numpy as np
import soundfile

import measure
from fetch import Remote
from output import RATE, Track, dice
from sets import ZENODO, bad, limit, read

# ---------------------------------------------------------------- GiantSteps tempo


def giantsteps(store, out, each=50, seconds=60):
    commit = "d51ab2422e76abacfaa86616a57054bc222ec9fd"
    archive = store.get(f"https://github.com/GiantSteps/giantsteps-tempo-dataset/archive/{commit}.zip", "labels.zip")
    labels, sums = defaultdict(dict), {}
    with zipfile.ZipFile(archive) as box:
        for item in box.namelist():
            found = re.search(r"/(annotations|annotations_v2)/(tempo|genre)/(\d+)\.LOFI\.\w+$", item)
            if found:
                labels[found[3]][f"{found[1]}/{found[2]}"] = box.read(item).decode().strip()
            found = re.search(r"/md5/(\d+)\.LOFI\.md5$", item)
            if found:
                sums[found[1]] = box.read(item).decode().split()[0]
    genres = defaultdict(list)
    for piece, label in labels.items():
        old, new = float(label.get("annotations/tempo", 0) or 0), float(label.get("annotations_v2/tempo", 0) or 0)
        if new > 0 and any(abs(new * times / old - 1) < 0.01 for times in (0.5, 1, 2)):
            genres[label.get("annotations/genre", "?")].append((piece, new))
        else:
            out.drop(piece, f"the two public labels don't agree: {old:g} and {new:g} BPM")
    # One genre after the other, so that house and techno don't fill the whole set. Neighbours in the shop's numbers can
    # be one release, so a block of 1000 numbers is on one side only.
    for genre, pieces in genres.items():
        dice("giantsteps", genre).shuffle(pieces)
    order = [pieces[i] + (genre,) for i in range(400) for genre, pieces in sorted(genres.items()) if i < len(pieces)]
    count = {"tuning": 0, "held": 0}
    for piece, bpm, genre in order:
        side = dice("giantsteps", int(piece) // 1000).choice(["tuning", "held"])
        if count[side] == each:
            continue
        path = store.get(f"https://www.cp.jku.at/datasets/giantsteps/backup/{piece}.LOFI.mp3")
        if hashlib.md5(path.read_bytes()).hexdigest() != sums[piece]:
            out.drop(piece, "not the file that the labels were made for")
            continue
        sound, rate = read(path)
        length = len(sound) / rate
        track = Track(piece, sound, rate, bpm, about=genre).cut(max(0, (length - seconds) / 2), seconds)
        found, clear = measure.tempo_near(track.sound, RATE, bpm)
        if clear < 3 or abs(found / bpm - 1) > 0.02:
            out.drop(piece, f"we don't hear {bpm:g} BPM: the best near it is {found:.1f}, {clear:.1f} times the middle")
            continue
        track.exact = 0
        out.add(side, track, f"{int(piece) // 1000}", dict(tempo=found, clear=clear))
        count[side] += 1


# ---------------------------------------------------------------- putting loops together


class Loop:
    def __init__(self, name, sound, rate, bpm):
        self.track = Track(name, sound, rate, bpm)
        self.name, self.sound, self.bpm = name, self.track.sound, bpm
        self.gap = 60 / bpm
        self.beats = round(len(self.sound) / RATE / self.gap)

    def too_long_ms(self):
        return (len(self.sound) / RATE - self.beats * self.gap) * 1000

    def piece(self, beats):
        """The loop again and again, for this many beats. Each time it starts at its exact place, so nothing adds up."""
        out = np.zeros((int(round(beats * self.gap * RATE)), 2))
        own = self.sound if self.sound.shape[1] == 2 else np.repeat(self.sound[:, :1], 2, axis=1)
        for turn in range(-(-beats // self.beats)):
            first = int(round(turn * self.beats * self.gap * RATE))
            last = min(int(round((turn + 1) * self.beats * self.gap * RATE)), len(out))
            part = own[: last - first].copy()
            fade = min(88, len(part))  # 2 ms at the end, against a click.
            part[len(part) - fade :] *= np.linspace(1, 0, fade)[:, None]
            out[first : first + len(part)] += part
        return out


def level(sound, loud):
    power = np.sqrt((sound**2).mean())
    return sound * (loud / power) if power > 0 else sound


# ---------------------------------------------------------------- WaivOps: drum machines


def machines(store, out):
    sources = [
        ("techno", 17584890, "edm_tech_drm", 7),
        ("trap", 15734094, "hh_trp", 5),
    ]
    for kind, record, name, count in sources:
        # The archives are 12 and 22 GB, in a random order. The first 1.2 GB are enough.
        archive = store.get(ZENODO.format(record, f"{name}_wav.tar.gz"), f"{name}.part.tgz", 0, 1199999999)
        labels = store.get(ZENODO.format(record, f"{name}_json.tar.gz"), f"{name}_json.tar.gz")
        pitches = {}
        with tarfile.open(labels, "r|gz") as tar:
            for item in tar:
                if item.name.endswith(".json"):
                    pitches.update(json.load(tar.extractfile(item)))
        tempos = defaultdict(list)
        with tarfile.open(archive, "r|gz") as tar:
            try:
                for item in tar:
                    word = item.name.split("/")[-1][:-4]
                    if item.name.endswith(".wav") and word in pitches:
                        tempos[pitches[word]["tempo"]].append((word, tar.extractfile(item).read()))
            except tarfile.ReadError:
                pass  # The end of our part of the archive.
        # Every second tempo is held out. So no loop is on both sides.
        many = sorted(bpm for bpm, list_ in tempos.items() if len(list_) >= 8)
        for side, some in (("held", many[::2]), ("tuning", many[1::2])):
            dice("machines", kind, side).shuffle(some)
            made = 0
            for bpm in some:
                if made == count + 2 * (side == "held"):
                    break
                track = machine(kind, bpm, sorted(tempos[bpm]), pitches, out)
                if track is None:
                    continue
                checked = track.check()
                why = bad(checked, far=12, heard=0.2) if kind == "techno" else None
                if why:
                    out.drop(track.name, why)
                    continue
                out.add(side, track, f"{kind}-{bpm}", checked)
                made += 1


def machine(kind, bpm, files, pitches, out):
    """One track from six or more loops of the same tempo, one at a time: with the kick, without it, with it again."""
    random, name = dice("machine", kind, bpm), f"{kind}-{bpm}"
    random.shuffle(files)
    kicks, others = [], []
    for word, data in files:
        if len(kicks) >= 5 and others:
            break
        sound, rate = soundfile.read(io.BytesIO(data), always_2d=True)
        loop = Loop(word, sound, rate, bpm)
        if not -1 < loop.too_long_ms() < 15 or loop.beats % 16:
            out.drop(word, f"{loop.too_long_ms():.1f} ms longer than whole bars")
            continue
        begin = measure.start(loop.sound, RATE, 0)
        # A sound within 8 ms of the start of the file is the kick on the first beat.
        if 36 in pitches[word]["pitch"] and begin is not None and begin < 0.008:
            alike, moved = measure.same_hits(loop.sound, RATE, begin, begin + np.arange(loop.beats) * loop.gap)
            same = np.flatnonzero(alike > 0.95)
            if len(same) >= 4:
                # The same kick is up to a few ms early or late each time. We know its place to about 0.1 ms, and put
                # the middle one on the beat. A kick that is more than 2 ms from its beat is not in the truth.
                middle = float(np.median(moved[same]))
                far = moved[same] - middle
                near = np.abs(far) <= 2
                if near.mean() < 0.85:
                    out.drop(word, f"only {near.mean():.0%} of the kicks are within 2 ms of their beats")
                    continue
                same, far = same[near], far[near]
                loop.begin = begin + middle / 1000
                loop.kicks = [(int(i), float(ms) / 1000) for i, ms in zip(same, far)]
                kicks.append(loop)
                continue
        others.append(loop)
    if len(kicks) < 2 or not others:
        out.drop(name, "not enough good loops at this tempo")
        return None
    gap, lead = 60 / bpm, random.uniform(0.2, 1.5)
    pieces, hits, at = [], [], 0
    for loop in [kicks[0], kicks[1], others[0], *kicks[2:], *others[1:2], *kicks, *kicks, *kicks]:
        if at * gap > 72:
            break
        begin = loop.begin if loop in kicks else 0.002  # Most files start 2 ms after their beat.
        pieces.append((at * gap - begin, level(loop.piece(loop.beats), 0.12)))
        if loop in kicks:
            hits += [lead + (at + i) * gap + off for i, off in loop.kicks]
        at += loop.beats
    sound = np.zeros((int((lead + at * gap + 1) * RATE), 2))
    for first, piece in pieces:
        start = int(round((lead + first) * RATE))
        sound[start : start + len(piece)] += piece
    beats = lead + np.arange(at) * gap
    about = f"{kind} drum machine, {len(pieces)} loops"
    return Track(name, sound, RATE, float(bpm), beats, beats[::4], sorted(hits), 0, about)


# ---------------------------------------------------------------- Freesound loops


def freesound(store, out):
    url = ZENODO.format(3967852, "FSL10K.zip")
    marks = store.get(ZENODO.format(3967852, "annotations.zip"), "annotations.zip")
    meta = json.loads(store.from_zip(url, {"metadata.json": "metadata.json"})["metadata.json"].read_text())
    said = defaultdict(list)
    with zipfile.ZipFile(marks) as box:
        for item in box.namelist():
            if item.endswith(".json"):
                said[item.split("sound-")[1][:-5]].append(json.loads(box.read(item)))
    plan = {120: 3, 140: 2, 130: 2, 100: 1, 90: 1, 125: 1, 110: 1, 160: 1, 170: 1, 175: 1, 180: 1}
    with zipfile.ZipFile(io.BufferedReader(Remote(url), 1 << 18)) as archive:
        inside = {i.filename.split("/")[-1].split("_")[0]: i for i in archive.infolist() if i.filename.startswith("audio/wav/")}
    groups = defaultdict(lambda: defaultdict(list))
    for piece, words in sorted(said.items()):
        fine = all(w.get("well_cut") and w.get("defined_tempo") and w.get("signature") == "4/4" and not w["discard"] for w in words)
        tempos = {str(w["bpm"]) for w in words}
        licence = meta.get(piece, {}).get("license", "")
        if not fine or len(tempos) != 1 or piece not in inside or not re.search(r"/zero/|/by/", licence):
            continue
        bpm, has = float(tempos.pop()), {k for w in words for k, yes in w["instrumentation"].items() if yes}
        tune = has & {"bass", "chords", "melody", "vocal"}
        part = "drums" if "percussion" in has else "bass" if "bass" in has else "tune" if tune else None
        if part is None or bpm not in plan or inside[piece].file_size > 6e6:
            continue
        # An author is on one side only.
        side = dice("freesound", meta[piece]["username"]).choice(["tuning", "held"])
        groups[side, bpm][part].append(piece)
    wish = {}
    for (side, bpm), parts in groups.items():
        for part, pieces in parts.items():
            dice("freesound", side, bpm, part).shuffle(pieces)
            wish.update({p: (side, bpm, part) for p in pieces[: plan[bpm] * (6 if part == "drums" else 3)]})
    files = store.from_zip(url, {inside[piece].filename: f"{piece}.wav" for piece in wish})
    for piece in wish:
        licence = "CC0" if "/zero/" in meta[piece]["license"] else "CC BY 3.0"
        store.credit[f"{piece}.wav"] = f"by {meta[piece]['username']}, freesound.org/s/{piece}, {licence}"
    good = defaultdict(lambda: defaultdict(list))
    for piece, (side, bpm, part) in wish.items():
        sound, rate = read(files[inside[piece].filename])
        loop = Loop(piece, sound, rate, bpm)
        why = wrong(loop, part)
        if why:
            out.drop(piece, f"{part}: {why}")
            continue
        loop.author = meta[piece]["username"]
        good[side, bpm][part].append(loop)
    for (side, bpm), parts in sorted(good.items()):
        for number in range(plan[bpm]):
            track = layers(f"loops-{bpm:g}-{side}-{number}", bpm, parts, out)
            if track is None:
                break
            checked = track.check()
            why = bad(checked, far=15, heard=0.2)
            if why:
                out.drop(track.name, why)
                continue
            track.exact = limit(checked)
            out.add(side, track, f"{bpm:g}", checked)


def wrong(loop, part):
    """Why a loop from Freesound can't be used, or None. A loop is only used when it is whole bars long and begins with
    a hit. A drum loop must begin with a low hit, because then its start is very likely the first beat of a bar."""
    if loop.beats < 4 or loop.beats % 4 or not -5 < loop.too_long_ms() < 5:
        return f"{loop.beats} beats and {loop.too_long_ms():.0f} ms"
    begin = measure.start(loop.sound, RATE, 0)
    if begin is None or begin > 0.012:
        return "it doesn't begin with a sound"
    # Heard as a loop: from its first hit on, and round again. With a little silence before it.
    loop.sound = np.roll(loop.sound, -int(begin * RATE), axis=0)
    if part != "drums":
        return None
    quiet = np.concatenate([np.zeros((RATE // 10, loop.sound.shape[1])), loop.sound])
    low = measure.rises(quiet, RATE, [(None, 180)])
    if low[90:125].max() < 0.5 * low.max():
        return "no low hit on the first beat"
    far = measure.distances(measure.rises(quiet, RATE), 0.1 + np.arange(loop.beats) * loop.gap, 40)
    near = np.abs(far[~np.isnan(far)])
    if len(near) < 0.4 * loop.beats or np.median(near) > 8:
        return f"hits on {len(near)} of {loop.beats} beats, {np.median(near) if len(near) else 0:.0f} ms off"
    return None


def layers(name, bpm, parts, out):
    """A track of 75 seconds from loops: a start with only a part of the sounds, drums, a break without drums, and drums
    again. Each loop is used in one track only."""
    random = dice(name)
    drums, bass, tune = parts["drums"], parts["bass"], parts["tune"]
    if not drums:
        out.drop(name, "no drum loop left at this tempo")
        return None
    main = drums.pop()
    second = drums.pop() if drums else main
    low, high = (bass.pop() if bass else None), (tune.pop() if tune else None)
    size = int(75 / (60 / bpm)) // 16 * 16
    first, last = 16, size - 32
    gap, lead = 60 / bpm, random.uniform(0.1, 1.5)
    middle = first + (last - first) // 32 * 16
    melodic = [x for x in (low, high) if x]
    begin = random.choice([[second], melodic or [second]])
    plan = [(0, first, begin), (first, middle, [main, *melodic]), (middle, middle + 16, melodic or [second])]
    plan.append((middle + 16, size, random.choice([[main, second, low], [second, low], [main, low, high]])))
    sound = np.zeros((int((lead + size * gap + 0.5) * RATE), 2))
    for start, end, some in plan:
        for loop in {id(x): x for x in some if x}.values():
            loud = 0.12 if loop in (main, second) else 0.08 if loop is low else 0.06
            piece, at = level(loop.piece(end - start), loud), int(round((lead + start * gap) * RATE))
            sound[at : at + len(piece)] += piece
    beats = lead + np.arange(size) * gap
    used = {x.name: x.author for x in (main, second, low, high) if x}
    about = "Freesound " + ", ".join(f"{piece} by {author}" for piece, author in used.items())
    return Track(name, sound, RATE, bpm, beats, beats[::4], (), 0, about)
