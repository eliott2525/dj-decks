"""Our own measurements of a sound, to check labels that others wrote. Knows nothing about the beat finder."""

import numpy as np
from scipy.signal import butter, sosfilt

# The sound is cut into low, middle and high, so that a quiet hi-hat counts next to a loud bass.
BANDS = [(None, 180), (180, 2000), (2000, 7000)]


def mono(sound):
    return sound.mean(axis=1) if sound.ndim == 2 else sound


def rises(sound, rate, bands=BANDS):
    """How much louder it gets in each millisecond: one number per ms. A hit is a peak at the middle of its attack."""
    sound = mono(sound)
    size = len(sound) * 1000 // rate
    if size < 20:
        return np.zeros(size)
    edges = np.arange(size + 1) * rate // 1000
    total = np.zeros(size)
    for low, high in bands:
        cut = [f for f in (low, high) if f]
        kind = "lowpass" if low is None else "bandpass"
        part = sosfilt(butter(2, cut if low else high, kind, fs=rate, output="sos"), sound)
        energy = np.add.reduceat(part * part, edges[:-1])[:size] / np.diff(edges)
        # Over 5 ms, so that one wave of a bass doesn't count as many hits.
        energy = np.convolve(energy, np.ones(5) / 5, "same")
        loud = np.percentile(energy, 98)
        if loud <= 0:
            continue
        level = np.log10(energy + loud * 1e-3)
        step = np.zeros(size)
        step[4:-4] = level[8:] - level[:-8]
        total += np.maximum(step, 0)
    return total


def fit(strength, times, shift_ms=0.0, near_ms=12):
    """How much the sound rises at these times (seconds), moved by some ms. The highest rise within `near_ms` counts."""
    at = np.round(np.asarray(times) * 1000 + shift_ms).astype(int)
    at = at[(at >= near_ms) & (at < len(strength) - near_ms)]
    if len(at) == 0:
        return 0.0
    around = at[:, None] + np.arange(-near_ms, near_ms + 1)
    return float(strength[around].max(axis=1).mean())


def distances(strength, times, reach_ms=50):
    """For each time, how far the strongest rise near it is, in ms. Later than the time is more than 0. `nan` when
    nothing rises there."""
    enough = 0.35 * np.percentile(strength, 99)
    found = np.full(len(times), np.nan)
    for i, time in enumerate(times):
        at = int(round(time * 1000))
        start, end = at - reach_ms, at + reach_ms + 1
        if start < 0 or end > len(strength):
            continue
        piece = strength[start:end]
        # A small preference for the middle, so that a hit 50 ms away doesn't win against an equal one at 5 ms.
        best = int(np.argmax(piece * (1 - 0.3 * np.abs(np.arange(-reach_ms, reach_ms + 1)) / reach_ms)))
        if piece[best] >= enough:
            found[i] = best - reach_ms
    return found


def check(sound, rate, beats):
    """Compares the beats of a label with the sound. Returns a dictionary:

    heard: the part of the beats where something begins; middle: the middle distance in ms; spread: half of the
    distances are within this many ms of the middle; worst: the middle distance of the worst of 8 parts of the track;
    against: the rise at the beats, divided by the rise at the best other place between two beats (by quarters);
    drift: how much the middle distance moves from the first quarter of the track to the last."""
    strength = rises(sound, rate)
    beats = np.asarray(beats)
    gap = float(np.median(np.diff(beats)) * 1000)
    far = distances(strength, beats, int(min(50, gap / 6)))
    known = far[~np.isnan(far)]
    if len(known) < 8:
        return dict(heard=len(known) / max(1, len(beats)), middle=np.nan, spread=np.nan, worst=np.nan, against=0.0, drift=np.nan)
    middle = float(np.median(known))
    parts = [p[~np.isnan(p)] for p in np.array_split(far, 8)]
    parts = [float(np.median(p)) for p in parts if len(p) >= 3]
    quarter = max(4, len(known) // 4)
    here = fit(strength, beats, middle)
    others = [fit(strength, beats, middle + gap * part) for part in (0.25, 0.5, 0.75)]
    return dict(
        heard=len(known) / len(beats),
        middle=middle,
        spread=float(np.median(np.abs(known - middle))),
        worst=max(parts, key=abs) if parts else np.nan,
        against=here / max(1e-9, max(others)),
        drift=float(np.median(known[-quarter:]) - np.median(known[:quarter])),
    )


def start(sound, rate, time, before_ms=30, after_ms=30):
    """The very start of a hit near `time`, in seconds: where the sound first gets louder than 3% of the loudest wave
    of the hit. `None` when it isn't quiet before the hit, because then nobody can see where it starts."""
    sound = np.abs(mono(sound))
    at = int(time * rate)
    first, last = max(0, at - before_ms * rate // 1000), at + after_ms * rate // 1000
    piece = sound[first:last]
    if len(piece) == 0 or piece.max() <= 0:
        return None
    limit = 0.03 * piece.max()
    begin = int(np.argmax(piece > limit))
    if begin == 0 and first > 0:
        return None
    return (first + begin) / rate


def same_hits(sound, rate, first, times, reach_ms=15):
    """Compares the low part of the hit at `first` with the sound at other times. Returns for each time how alike they
    are (1 is the same) and how far the copy is from that time, in ms. A drum machine plays the same kick each time, so
    this finds its place far more exactly than the loudness does."""
    low = sosfilt(butter(2, 200, "lowpass", fs=rate, output="sos"), mono(sound))
    begin, size, reach = int(round(first * rate)) - rate // 200, rate * 70 // 1000, rate * reach_ms // 1000
    if begin < 0:
        low, begin, extra = np.concatenate([np.zeros(-begin), low]), 0, -begin
    else:
        extra = 0
    model = low[begin : begin + size]
    alike, moved = np.zeros(len(times)), np.full(len(times), np.nan)
    if len(model) < size or not model.any():
        return alike, moved
    for i, time in enumerate(times):
        at = extra + int(round(time * rate)) - rate // 200 - reach
        piece = low[max(at, 0) : at + size + 2 * reach]
        if at < 0 or len(piece) < size + 2 * reach:
            continue
        match = np.correlate(piece, model, "valid")
        power = np.convolve(piece * piece, np.ones(size), "valid")
        match = match / np.sqrt(np.maximum(power, 1e-12) * (model @ model))
        best = int(np.argmax(match))
        alike[i], moved[i] = match[best], (best - reach) * 1000 / rate
    return alike, moved


def tempo_near(sound, rate, bpm, part=0.03):
    """The tempo within `part` of `bpm` that fits the rises best, and how clear it is: the strength of that tempo, or
    of its double or half, divided by the middle strength of all tempos from 60 to 200."""
    strength = rises(sound, rate)
    size = 1 << 21
    wide = np.abs(np.fft.rfft(strength - strength.mean(), size))

    def wave(tempos):
        # Two and four waves for a beat count too, because hats between the beats are often louder than the beats.
        return sum(wide[np.round(tempos * k / 60 * size / 1000).astype(int)] for k in (1, 2, 4))

    near = np.arange(bpm * (1 - part), bpm * (1 + part), 0.1)
    far = np.arange(60, 200, 0.7)
    strong = wave(near)
    return float(near[np.argmax(strong)]), float(strong.max() / np.median(wave(far)))
