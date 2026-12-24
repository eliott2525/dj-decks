"""Makes a test of the first beat of the bar from GTZAN: 30 seconds each of real music of ten styles.

    python -I first_beats.py WORK beat_this.onnx [FROM TO]

The sound of GTZAN is not public, but pictures of it are, in the form that the model reads. So the model listens to
the real music, and the sound file is made up: one kick on each beat that people marked, and also halfway when they
are slower than 90 a minute, because the finder answers from 90 to 180. The finder then gets an easy grid and must
find the first beat of the bar from what the model heard. This tests the count, and nothing else.

Only pieces with a steady tempo and four beats in each bar are used. FROM and TO are numbers of pieces, to do the work
in parts.
"""

import io
import sys
import zipfile
from pathlib import Path

import numpy as np
import onnxruntime
import soundfile

sys.dont_write_bytecode = True  # A cache would hold the paths of this computer.
sys.path.insert(0, str(Path(__file__).resolve().parent))  # `-I` leaves this folder out.
import fetch  # noqa: E402

RECORD = "https://zenodo.org/api/records/13922116/files/{}/content"
RATE = 44_100
PER_SECOND = 50
# As in bar-finder: pieces of 15 seconds, without the first and last columns.
PIECE, EDGE = 750, 6


def steady(text):
    """The gap, the first beat and the times of the first beats of bars, or None. People tap a few hundredths of a
    second beside a beat, so the line through all of them is the grid."""
    rows = [line.split() for line in text.splitlines() if line.strip()]
    if len(rows) < 24 or any(len(r) < 2 for r in rows):
        return None
    times, counts = np.array([float(r[0]) for r in rows]), [int(r[1]) for r in rows]
    if any(b != a % 4 + 1 for a, b in zip(counts, counts[1:])):
        return None
    numbers = np.arange(len(times))
    gap, first = np.polyfit(numbers, times, 1)
    if np.abs(times - first - gap * numbers).max() > 0.045:
        return None
    return gap, first, counts.index(1)


def listen(session, picture):
    """The two numbers of the model for each column: a beat, and the first beat of a bar."""
    heard = np.full((2, len(picture)), -10.0, np.float32)
    for start in range(0, len(picture), PIECE - 2 * EDGE):
        piece = np.zeros((PIECE, picture.shape[1]), np.float32)
        begin = max(0, start - EDGE)
        part = picture[begin : start - EDGE + PIECE]
        piece[begin - start + EDGE :][: len(part)] = part
        out = session.run(None, {session.get_inputs()[0].name: piece[None]})
        good = min(PIECE - 2 * EDGE, len(picture) - start)
        for to, list_ in zip(heard, out):
            to[start : start + good] = list_.reshape(-1)[EDGE : EDGE + good]
    return heard


def kicks(gap, first, seconds):
    sound = np.zeros(int(seconds * RATE), np.float32)
    t = np.arange(int(0.15 * RATE)) / RATE
    kick = 0.7 * np.sin(2 * np.pi * (50 * t + 3 * (1 - np.exp(-t / 0.03)))) * np.exp(-t / 0.06) * np.minimum(1, t / 0.001)
    gap = gap / 2 if gap > 60 / 90 else gap
    for n in range(int((seconds - first) / gap) + 1):
        at = int(round((first + n * gap) * RATE))
        if at >= 0:
            part = sound[at : at + len(kick)]
            part += kick[: len(part)]
    return sound


def main():
    work, model = Path(sys.argv[1]), sys.argv[2]
    store = fetch.Store(work, "gtzan")
    labels, music = (zipfile.ZipFile(store.get(RECORD.format(name), name)) for name in ("beat_this_annotations.zip", "gtzan.zip"))
    pictures = np.load(io.BytesIO(music.read("gtzan.npz")), allow_pickle=False)
    names = sorted(n for n in labels.namelist() if "/gtzan/" in n and n.endswith(".beats"))
    chosen = [(n, grid) for n in names if (grid := steady(labels.read(n).decode()))]
    # The number at the end of a name says which side a piece is on, so every style is on both.
    part = slice(int(sys.argv[3]), int(sys.argv[4])) if len(sys.argv) > 4 else slice(None)
    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 4
    session = onnxruntime.InferenceSession(model, options, providers=["CPUExecutionProvider"])
    print(f"{len(names)} pieces, {len(chosen)} with a steady tempo and four beats in a bar")
    for name, (gap, first, one) in chosen[part]:
        name = Path(name).stem
        side = "tuning" if int(name.split("_")[-1]) % 2 == 0 else "held"
        folder, heard = work / f"gtzan-{side}", work / f"gtzan-{side}-heard"
        folder.mkdir(exist_ok=True)
        heard.mkdir(exist_ok=True)
        picture = pictures[f"{name}/track"].astype(np.float32)
        seconds = len(picture) / PER_SECOND
        sound = folder / f"{name}.wav"
        listen(session, picture).astype("<f4").tofile(heard / f"{sound.name}.heard")
        soundfile.write(sound, kicks(gap, first, seconds), RATE)
        beats = np.arange(first % gap, seconds, gap)
        shift = int(round((first % gap - first) / gap))
        lines = [f"steady {60 / gap:.6f}", "exact 0"] + [f"beat {t:.6f}" for t in beats]
        lines += [f"bar {t:.6f}" for n, t in enumerate(beats) if (n + shift - one) % 4 == 0]
        (folder / f"{sound.name}.truth.txt").write_text("\n".join(lines) + "\n")


main()
