"""How each set is made. Each function gets the raw files, checks them, and writes the two folders."""

import csv
import io
import json
import math
import tarfile
import zipfile
from collections import defaultdict

import mido
import numpy as np
import soundfile
import yaml

import measure
from fetch import Remote
from output import RATE, Track, dice

SECONDS = 75
ZENODO = "https://zenodo.org/api/records/{}/files/{}/content"


def read(path):
    return soundfile.read(path, always_2d=True)


def limit(checked):
    """How exact a label is: the worst middle distance that we measured, rounded up."""
    return float(math.ceil(max(abs(checked["middle"]), abs(checked["worst"]))))


def bad(checked, far=25, heard=0.3):
    """Why the beats don't fit the sound, or None."""
    if checked["heard"] < heard:
        return f"something begins on only {checked['heard']:.0%} of the beats"
    if not abs(checked["worst"]) <= far:
        return f"the beats are {checked['worst']:.0f} ms off in a part of the track"
    if not abs(checked["drift"]) <= 10:
        return f"the beats move by {checked['drift']:.0f} ms on the way"
    if checked["against"] < 0.6:
        return f"another place between the beats is much louder ({checked['against']:.2f})"
    return None


def window(name, length, seconds=SECONDS):
    """Where to cut. Not on a bar, so that no program can guess the first beat from the start of the file."""
    return dice("window", name).uniform(0, max(0.0, length - seconds)) if length > seconds else 0.0


# ---------------------------------------------------------------- Groove MIDI Dataset


def groove(store, out):
    url = "https://storage.googleapis.com/magentadata/datasets/groove/groove-v1.0.0.zip"
    info = store.from_zip(url, {"groove/info.csv": "info.csv"})["groove/info.csv"]
    # Drummers are on one side only. The number is how many tracks we want from each.
    want = {
        "tuning": {"drummer1": 8, "drummer3": 2, "drummer10": 1},
        "held": {"drummer5": 4, "drummer7": 4, "drummer8": 3, "drummer6": 1, "drummer9": 1},
    }
    lists = defaultdict(list)
    for row in csv.DictReader(open(info)):
        long = float(row["duration"]) >= 60 and row["beat_type"] == "beat" and row["audio_filename"]
        if long and row["time_signature"] == "4-4" and int(row["bpm"]) <= 180:
            lists[row["drummer"]].append(row)
    for side, drummers in want.items():
        for drummer, count in drummers.items():
            rows = sorted(lists[drummer], key=lambda row: row["midi_filename"])
            dice("groove", drummer).shuffle(rows)
            styles, order = set(), []
            for row in rows:  # Each style once, as far as there are enough.
                order.append((row["style"] in styles, row))
                styles.add(row["style"])
            order = [row for _, row in sorted(order, key=lambda pair: pair[0])][: count + 3]
            names = {f"groove/{row[key]}": row[key].replace("/", "_") for row in order for key in ("midi_filename", "audio_filename")}
            files, good = store.from_zip(url, names), 0
            for row in order:
                if good == count:
                    break
                sound, rate = read(files[f"groove/{row['audio_filename']}"])
                midi = mido.MidiFile(files[f"groove/{row['midi_filename']}"])
                name = row["midi_filename"].replace("/", "_")[:-4]
                tempos = {m.tempo for t in midi.tracks for m in t if m.type == "set_tempo"}
                if len(tempos) != 1:
                    out.drop(name, "more than one tempo in the MIDI file")
                    continue
                gap = tempos.pop() / 1e6
                beats = np.arange(int(len(sound) / rate / gap)) * gap
                track = Track(name, sound, rate, 60 / gap, beats, beats[::4])
                track.cut(window(name, len(sound) / rate), SECONDS)
                checked = track.check()
                # Good drummers often play 10 to 30 ms before the click. That is no fault of the label.
                why = bad(checked, far=35)
                if why:
                    out.drop(name, why)
                    continue
                track.exact, track.about = limit(checked), f"{row['style']}, {row['bpm']} BPM"
                out.add(side, track, drummer, checked)
                good += 1


# ---------------------------------------------------------------- BabySlakh


def midi_beats(midi, end):
    """The beats of a MIDI file, from its tempo marks and its bars: times, tempo at each beat, first beats."""
    marks = []
    for track in midi.tracks:
        tick = 0
        for message in track:
            tick += message.time
            if message.type in ("set_tempo", "time_signature"):
                marks.append((tick, message))
    marks.sort(key=lambda mark: mark[0])
    tempo, bar, bar_from, time, at = 500000, 4, 0, 0.0, 0
    times, tempos, firsts, tick, step = [], [], [], 0, midi.ticks_per_beat
    while time < end:
        while marks and marks[0][0] <= tick:
            where, message = marks.pop(0)
            time += (where - at) * tempo / 1e6 / step
            at = where
            if message.type == "set_tempo":
                tempo = message.tempo
            else:
                bar, bar_from = message.numerator * 4 / message.denominator, where
        time += (tick - at) * tempo / 1e6 / step
        at = tick
        times.append(time)
        tempos.append(60e6 / tempo)
        if ((tick - bar_from) / step) % bar == 0:
            firsts.append(time)
        tick += step
    return np.array(times), np.array(tempos), np.array(firsts)


def bars_fit(files, beats, bars):
    """Do the notes agree with the first beats of the bars? Three votes: where the lowest notes change, where crash
    cymbals are, and where long notes begin. Each goes to one of the four beats, and the first must win most of them."""
    if len(bars) < 8:
        return False
    first = np.searchsorted(beats, np.asarray(bars) - 1e-4)
    place = np.full(len(beats), -1)
    for begin, end in zip(first, [*first[1:], len(beats)]):
        place[begin:end] = np.arange(end - begin)
    votes = np.zeros((3, 4))
    for midi in files:
        clock, low, sounding, last = 0.0, [], {}, None
        for message in midi:
            clock += message.time
            if message.type not in ("note_on", "note_off"):
                continue
            key = (message.channel, message.note)
            drum = message.channel == 9
            if key in sounding:
                begin, spot = sounding.pop(key)
                if spot is not None and not drum:
                    votes[2, spot] += min(clock - begin, 4)
            if message.type == "note_on" and message.velocity > 0:
                near = int(np.argmin(np.abs(beats - clock)))
                hit = abs(beats[near] - clock) < 0.05 and 0 <= place[near] < 4
                spot = int(place[near]) if hit else None
                sounding[key] = (clock, spot)
                if spot is not None and drum and message.note in (49, 57):
                    votes[1, spot] += 1
                if not drum and message.note < 52:
                    if spot is not None and message.note != last:
                        votes[0, spot] += 1
                    last = message.note
    votes = votes[votes.sum(axis=1) >= 6]
    wins = sum(vote[0] > 1.15 * vote[1:].max() for vote in votes)
    return len(votes) > 0 and wins * 2 > len(votes)


def tied(midi):
    """How well the notes lie on the beats of their own file: 1 is on every quarter or third of a beat, 0 is anywhere.
    Some people played freely into a MIDI file, and then its beats mean nothing."""
    places = []
    for part in midi.tracks:
        tick = 0
        for message in part:
            tick += message.time
            if message.type == "note_on" and message.velocity > 0:
                places.append(tick / midi.ticks_per_beat)
    return max(abs(np.exp(2j * np.pi * parts * np.array(places)).mean()) for parts in (3, 4))


def slakh(store, out):
    url = ZENODO.format(4603870, "babyslakh_16k.tar.gz")
    archive = store.get(url, "babyslakh_16k.tar.gz")
    sounds, texts = {}, defaultdict(dict)
    with tarfile.open(archive, "r|gz") as tar:
        for item in tar:
            parts = item.name.split("/")
            if item.isfile() and len(parts) == 3 and parts[2] in ("mix.wav", "all_src.mid", "metadata.yaml"):
                data = tar.extractfile(item).read()
                if parts[2] == "mix.wav":
                    sounds[parts[1]] = data
                else:
                    texts[parts[1]][parts[2]] = data
    for number, song in enumerate(sorted(sounds)):
        sound, rate = soundfile.read(io.BytesIO(sounds[song]), always_2d=True)
        midi = mido.MidiFile(file=io.BytesIO(texts[song]["all_src.mid"]))
        stems = yaml.safe_load(texts[song]["metadata.yaml"])["stems"].values()
        if not any(stem.get("is_drum") for stem in stems):
            out.drop(song, "no drums")
            continue
        if tied(midi) < 0.35:
            out.drop(song, f"the notes don't follow the beats of their own MIDI file ({tied(midi):.2f})")
            continue
        length = len(sound) / rate
        beats, tempos, bars = midi_beats(midi, length)
        first = window(song, length)
        inside = tempos[(beats >= first) & (beats < first + SECONDS)]
        if np.ptp(inside) > 0.01:
            out.drop(song, f"the tempo goes from {inside.min():.1f} to {inside.max():.1f} in the part that we use")
            continue
        marked = any(message.type == "time_signature" for part in midi.tracks for message in part)
        sure = marked and bars_fit([midi], beats, bars)
        track = Track(song, sound, rate, float(np.median(inside)), beats, bars if sure else []).cut(first, SECONDS)
        checked = track.check()
        why = bad(checked)
        if why:
            out.drop(song, why)
            continue
        track.exact, track.about = limit(checked), "16 kHz sound" + ("" if sure else ", first beats not known")
        out.add("held" if number % 9 % 2 == 0 else "tuning", track, song, checked)


# ---------------------------------------------------------------- mshoxxDB


def mshoxx(store, out):
    url = ZENODO.format(19599752, "mshoxxDB_v1.2.zip")
    meta = list(csv.DictReader(open(store.from_zip(url, {"metadata.csv": "metadata.csv"})["metadata.csv"])))
    with zipfile.ZipFile(io.BufferedReader(Remote(url), 1 << 18)) as archive:
        inside = archive.namelist()
    names, parts = {}, {}
    for row in meta:
        folder = f"{row['title']}_v{row['version']}"
        names[f"{folder}/{folder}.flac"] = f"{folder}.flac"
        # Each part has its own MIDI file. All of them have the same marks of tempo and bars.
        parts[folder] = [name for name in inside if name.startswith(folder + "/") and name.endswith(".mid")]
        names.update({name: name.split("/")[-1] for name in parts[folder]})
    files = store.from_zip(url, names)
    for number, row in enumerate(meta):
        name = f"{row['title']}_v{row['version']}"
        sound, rate = read(store.path(f"{name}.flac"))
        length = len(sound) / rate
        beats, tempos, bars = midi_beats(mido.MidiFile(files[parts[name][0]]), length)
        first = window(name, length)
        steady = np.ptp(tempos) < 0.01
        if steady and abs(tempos[0] / 2 - float(row["bpm_min"])) < 1:
            # The MIDI file counts twice as fast as the author does. We take the count of the author.
            beats, tempos = beats[::2], tempos[::2] / 2
            bars = beats[::4]
        side = "tuning" if number % 5 in (1, 3) else "held"
        if not bars_fit([mido.MidiFile(files[part]) for part in parts[name]], beats, bars):
            bars, row["genres"] = [], row["genres"] + ", first beats not known"
        if not steady:
            # Two minutes with a change of tempo somewhere in the middle, because that is what makes it interesting.
            change = beats[1 + np.flatnonzero(np.abs(np.diff(tempos)) > 1)[0]]
            first = min(max(0.0, change - dice("change", name).uniform(35, 85)), max(0.0, length - 120))
            track = Track(store.path(name).name, sound, rate, None, beats, bars, about=f"{row['genres']}, {tempos.min():.0f} to {tempos.max():.0f} BPM").cut(first, 120)
            checked = track.check()
            why = bad(checked, far=30)
            if why:
                out.drop(name, why)
                continue
            track.exact = limit(checked)
            out.add(side, track, name, checked)
            continue
        track = Track(store.path(name).name, sound, rate, float(tempos[0]), beats, bars, about=row["genres"]).cut(first, SECONDS)
        checked = track.check()
        why = bad(checked)
        if ";" in row["time_signature"]:
            why = "the bars change between 4/4 and 6/8"
        if why:
            out.drop(name, why)
            continue
        track.exact = limit(checked)
        out.add(side, track, name, checked)


# ---------------------------------------------------------------- RWC Music Database


def line(times):
    """The straight line through beats: gap, first, and the distance of each beat from the line in ms."""
    count = np.arange(len(times))
    gap, first = np.polyfit(count, times, 1)
    return gap, first, (times - (first + gap * count)) * 1000


def on_the_sound(track):
    """Puts the beats of a steady track where the sound gets louder: the straight line through the hits that we
    measured near the labelled beats. Returns how far the first and the last beat moved, in ms."""
    far = measure.distances(measure.rises(track.sound, RATE), track.beats)
    near = np.abs(far - np.nanmedian(far)) <= 8
    count = np.arange(len(track.beats))
    gap, first = np.polyfit(count[near], track.beats[near] + far[near] / 1000, 1)
    moved = first + gap * count - track.beats
    bars = np.isin(track.beats, track.bars)
    track.beats, track.steady = first + gap * count, 60 / gap
    track.bars = track.beats[bars]
    return moved[0] * 1000, moved[-1] * 1000


def rwc(store, out):
    # The version of the labels that we used, so that a later change doesn't change our truth.
    commit = "0a1a6c31dbe73a7f5d44f7caef8cd0999402a4c2"
    labels = "https://raw.githubusercontent.com/rwc-music/rwc-annotations/{}/{}"
    meta = store.get(labels.format(commit, "metadata.csv"), "metadata.csv")
    chosen = []
    for row in csv.DictReader(open(meta), delimiter=";"):
        name = row["RWCID"]
        dance = row["CollID"] == "G" and (row["GenreMain"] == "Dance" or row["GenreSub"] in ("Samba", "Reggae", "Fusion"))
        pop = row["CollID"] == "P" and row["DrumInformation"] in ("Drum sequences", "Drum loops", "Live drums")
        if dance or (pop and dice("rwc", name).random() < 0.6):
            chosen.append((name, row))
    good = []
    for name, row in chosen:
        path = f"01_annotations_preprocessed/beats/RWC-{name[4]}/{name}.csv"
        text = store.get(labels.format(commit, path), f"{name}.csv").read_text().split("\n")[1:]
        marks = [entry.split(";") for entry in text if entry.strip()]
        times, count = np.array([float(m[0]) for m in marks]), np.array([int(m[1]) for m in marks])
        first = window(name, times[-1])
        inside = (times >= first) & (times < first + SECONDS)
        gap, begin, far = line(times[inside])
        if np.abs(far).max() > 35 or np.percentile(np.abs(far), 95) > 20:
            out.drop(name, f"the labelled beats are up to {np.abs(far).max():.0f} ms from a steady tempo")
            continue
        good.append((name, row, first, begin + gap * np.arange(inside.sum()), count[inside], 60 / gap))
    # Dance music first, then pop.
    good.sort(key=lambda item: (item[0][4] != "G", item[0]))
    good = good[:28]
    for kind in "GP":
        url = ZENODO.format(18656623, f"RWC-{kind}.zip")
        store.from_zip(url, {f"RWC-{kind}/{item[0]}.wav": f"{item[0]}.wav" for item in good if item[0][4] == kind})
    for number, (name, row, first, beats, count, bpm) in enumerate(good):
        sound, rate = read(store.path(f"{name}.wav"))
        track = Track(name, sound, rate, bpm, beats, beats[count == 1]).cut(first, SECONDS)
        checked = track.check()
        why = bad(checked)
        if why:
            out.drop(name, why)
            continue
        # The labels are written in steps of 10 ms, and most of them lie 10 to 20 ms after the sound. So we take the
        # count and the first beats from the label, and the place from the sound.
        moved = on_the_sound(track)
        checked = track.check()
        if checked["spread"] > 6 or abs(checked["worst"]) > 6:
            out.drop(name, f"the hits are too far apart: {checked['spread']:.0f} and {checked['worst']:.0f} ms")
            continue
        track.exact = max(3.0, limit(checked))
        track.about = f"{row['GenreSub']}, label moved by {moved[0]:.0f} to {moved[1]:.0f} ms"
        out.add("held" if number % 9 % 2 == 0 else "tuning", track, name, checked)


# ---------------------------------------------------------------- Candombe


def candombe(store, out):
    labels = store.get(ZENODO.format(6533068, "candombe_annotations.zip"), "candombe_annotations.zip")
    # One group of players is on one side only.
    want = {
        "tuning": ["csic.1995_ansina1_01", "csic.1995_ansina1_04", "csic.1995_ansina2_01", "csic.1995_ansina2_04"],
        "held": ["csic.1995_cuareim_01", "csic.1995_cuareim_04", "proyecto.1992_lobo_01", "proyecto.1992_pelado_05", "zavala.muniz.2014_49", "zavala.muniz.2014_52"],
    }  # fmt: skip
    names = [name for side in want.values() for name in side]
    files = store.from_zip(ZENODO.format(6533068, "candombe_audio.zip"), {f"candombe_audio/{n}.flac": f"{n}.flac" for n in names})
    archive = zipfile.ZipFile(labels)
    texts = {item.split("/")[-1][:-4]: item for item in archive.namelist() if item.endswith(".csv")}
    for side, group in want.items():
        for name in group:
            rows = [r.split(",") for r in archive.read(texts[name]).decode().split("\n") if r.strip()]
            beats = np.array([float(r[0]) for r in rows])
            bars = np.array([float(r[0]) for r in rows if r[1].strip().endswith(".1")])
            sound, rate = read(files[f"candombe_audio/{name}.flac"])
            track = Track(name, sound, rate, None, beats, bars, about="drums, players without a click")
            track.cut(window(name, beats[-1]), SECONDS)
            _, _, far = line(track.beats)
            if np.median(np.abs(far)) < 15:
                out.drop(name, "too steady to say that there is no steady tempo")
                continue
            checked = track.check()
            why = bad(checked, far=40)
            if why:
                out.drop(name, why)
                continue
            track.exact = limit(checked)
            track.about += f", up to {np.abs(far).max():.0f} ms from the best steady tempo"
            out.add(side, track, name.rsplit("_", 1)[0], checked)
