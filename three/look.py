"""Looks at what a mixer kept with --save: every piece that came in, and every block that went out."""

import os
import struct
from array import array
from collections import namedtuple
from operator import mul

from tracks import FRAME, RATE

HEAD = 32
OUTS = 4
ROOM, PHONES = 0, 2
# How long a sound needs through the mixer: its reserve for pieces of 256 and blocks of 128, and its limiter. In frames.
DELAY = 256 + 128 + 24 + 96 + 480 + 72

# `at` is the moment when its last frame arrived, in seconds. All mixers and players share one clock here.
Piece = namedtuple("Piece", "connection number count at sound")
# `at` is the moment when the card asked for it. `open` is false when the mixer was silent on purpose.
# `begun` is the moment when the mixer began to make it.
Block = namedtuple("Block", "number at count open sound begun")


def _entries(path, width):
    """Four whole numbers and a sound, again and again. The third number is the count of the frames."""
    with open(path, "rb") as file:
        data = memoryview(file.read())
    at = 0
    while at + HEAD <= len(data):
        head = struct.unpack_from("<4Q", data, at)
        end = at + HEAD + head[2] * width
        if end > len(data):
            # A crash cut this one.
            return
        yield head, data[at + HEAD : end]
        at = end


def pieces(path, start):
    """What came in from one player. `start` is when the clock of this mixer was at 0."""
    # Without a sound it only says that a connection began or ended.
    return [Piece(a, b, c, start + d / 1e9, sound) for (a, b, c, d), sound in _entries(path, FRAME) if c]


def blocks(folder, start):
    """What went out. When each block was begun is in another file, and a crash can have cut one of the two sooner."""
    begun = {head[0]: start + head[1] / 1e9 for head, _ in _entries(os.path.join(folder, "desk"), 8)}
    found = _entries(os.path.join(folder, "out"), OUTS * 4)
    return [Block(a, start + b / 1e9, c, bool(d), sound, begun.get(a, start + b / 1e9)) for (a, b, c, d), sound in found]


def during(things, since, until):
    return [one for one in things if since <= one.at < until]


def is_silent(block):
    """Every number is exactly 0."""
    return not any(array("f", bytes(block.sound)))


def loud(blocks, since, until):
    """How many blocks hold anything but 0, of how many, from when the mixer woke up at `since`. The third number is a block
    that was ready before it stood still, and that the card got afterwards. Between its last look at the clock and the card, no
    program can know that it stood still. A freeze hits that moment less than once in a thousand times, and then this block
    can't be judged."""
    woken = during(blocks, since, until)
    late = [one for one in woken if one.begun < since and not is_silent(one)]
    return sum(not is_silent(one) for one in woken) - len(late), len(woken), len(late)


def in_a_row(came, track):
    """Checks that these pieces are one stretch of the track: no frame is missing, twice, or changed, and none of the pieces
    was lost on the way. Gives what is wrong, or None, and from where to where the stretch goes."""
    if not came:
        return "nothing came in", None
    first = expected = None
    for one in came:
        place = track.piece(one.sound)
        if place is None:
            return f"the piece at {one.at:.3f} s isn't an unchanged part of {track.name}", None
        if expected is not None and (one.connection, one.number, place) != expected:
            return f"at {one.at:.3f} s it goes on at frame {place} of {track.name}, and not at {expected[2]}", None
        first = place if first is None else first
        expected = (one.connection, one.number + one.count, place + one.count)
    return None, (first, expected[2])


def went_on(before, after, track):
    """Checks two pieces between which nobody listened: whether the deck played exactly as many frames as it made. Gives what
    is wrong, or None, and how many frames that were."""
    places = track.piece(before.sound), track.piece(after.sound)
    if None in places:
        return f"one of the two pieces isn't an unchanged part of {track.name}", 0
    made, played = after.number - before.number, places[1] - places[0]
    if made != played:
        return f"it made {made} frames and is {played} further in {track.name}", made
    return None, made


def pace(came):
    """How much later the last piece came than its number says, in seconds. It is above 0 when a player stood still."""
    first, last = came[0], came[-1]
    return (last.at - first.at) - (last.number + last.count - first.number - first.count) / RATE


def _side(sound, width, side):
    return array("f", bytes(sound))[side::width]


def heard(out, came, track, output, since, length=4096, around=240):
    """How much of a track is in an output at this moment: 1 when there is nothing else, and about 0 when it isn't there. Also
    how many frames it needed to get there. Two answers, for the left side and the right one. It lays the numbers of the
    track over those of the output, at every place where they could fit: up to 5 ms too early or too late."""
    window = []
    for block in during(out, since, since + 0.4):
        # Only blocks without a hole between them. The pretend card leaves one out when the computer is too busy.
        window = [*window, block] if window and block.number == window[-1].number + 1 else [block]
        if sum(one.count for one in window) >= length:
            break
    else:
        raise ValueError(f"there is no stretch of {length} frames without a hole at {since:.3f} s")
    # The card asks for its blocks in a steady row. So the one that was made the least late says best when that row began.
    begin = min(one.at - (one.number - window[0].number) * one.count / RATE for one in window)
    # Where the player was at this moment. The piece that came the least late says it best.
    known = [(one, track.piece(one.sound)) for one in came if abs(one.at - begin) < 0.3]
    ends = [one.at - (place + one.count) / RATE for one, place in known if place is not None]
    if not ends:
        raise ValueError(f"nothing of {track.name} came in at {since:.3f} s")
    now = round((begin - min(ends)) * RATE)
    first = max(0, now - DELAY - around)
    whole = b"".join(block.sound for block in window)
    answers = []
    for side in (0, 1):
        sound = _side(whole, OUTS, output + side)[:length]
        other = _side(track.sound()[first * FRAME : (first + 2 * around + length) * FRAME], 2, side)
        energy = sum(x * x for x in sound)
        best, at = 0.0, None
        for shift in range(len(other) - length if energy else 0):
            likeness = sum(map(mul, sound, other[shift : shift + length]))
            if likeness > best:
                best, at = likeness, shift
        if at is None:
            answers.append((0.0, None))
            continue
        power = sum(x * x for x in other[at : at + length])
        answers.append((best / (energy * power) ** 0.5, now - (first + at)))
    return answers


def quietest(out, output):
    """The quietest block of an output, compared with the middle one. A gap or a fade makes it small. The worse side counts."""
    worst = 1.0
    for side in (0, 1):
        peaks = [max(map(abs, _side(block.sound, OUTS, output + side)), default=0.0) for block in out]
        middle = sorted(peaks)[len(peaks) // 2] if peaks else 0.0
        worst = min(worst, min(peaks) / middle if middle else 0.0)
    return worst


def left_out(blocks):
    """The moments at which the pretend card left out blocks, and how many."""
    pairs = zip(blocks, blocks[1:])
    return [(before.at, after.number - before.number - 1) for before, after in pairs if after.number != before.number + 1]


def own(told):
    """How many blocks weren't ready although the computer had woken up the thread of the card in time. `told` is what the mixer
    says about itself. Older recordings don't have the last number, so it may be every one of them."""
    return told["left_out"] + told["late"] - told.get("overslept", 0)


def overslept(blocks, told, since, until):
    """How many blocks the card left out in this time only because the computer woke up its thread too late. `told` holds moments,
    and what the mixer said then. When the mixer itself can be the reason for a single block between the two moments around
    this time, the answer is 0."""
    before = [own(said) for at, said in told if at <= since]
    after = [own(said) for at, said in told if at >= until]
    if not before or not after or after[0] > before[-1]:
        return 0
    return sum(count for at, count in left_out(blocks) if since <= at < until)
