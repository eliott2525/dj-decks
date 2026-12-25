#!/usr/bin/env python3
"""Starts two players and the mixer, each one as a program of its own, breaks them one after the other, and checks what the
others noticed. Nothing is played: the sticks hold numbers, and the sound card is a pretend one.

  python3 three/run.py             builds the programs, and does the demonstration. About a minute
  python3 three/run.py --hands     starts the three programs and leaves the rest to you

  --build          only builds the programs
  --no-build       takes the programs that were built before
  --keep FOLDER    keeps the sticks, everything that went through the mixer, and the reports, in a new folder
  --json FILE      writes the results as JSON

It ends with 0 when every check passed, with 1 when one didn't, and with 3 when the computer was too busy to judge one.
"""

import argparse
import json
import os
import signal
import subprocess
import sys
import time

import look
from guard import Guard
from programs import Mixer, Player, now, until
from tracks import RATE, Track

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLAYER = os.path.join(ROOT, "engine/target/release/deck-play")
STICK = os.path.join(ROOT, "engine/target/release/examples/write_stick")
MIXER = os.path.join(ROOT, "mixer/target/release/deck-mixer")
# Long enough for the player that is never stopped.
SECONDS = 90
# A deck that is later than this, in seconds, stood still. The computer alone can make a piece some milliseconds late.
STOOD = 0.03
SONGS = {"A": ["Alpha one", "Alpha two"], "B": ["Bravo one", "Bravo two"]}


def build():
    cargo = ["cargo", "build", "--locked", "--release"]
    subprocess.run([*cargo, "-p", "deck-play", "--bins", "--example", "write_stick"], cwd=f"{ROOT}/engine", check=True)
    subprocess.run([*cargo, "-p", "mixer-program"], cwd=f"{ROOT}/mixer", check=True)


class Setup:
    """The two sticks, the two players and the mixer, in one folder."""

    def __init__(self, folder, save):
        self.folder = folder
        self.mixer = Mixer(MIXER, folder, save)
        self.players = {}
        self.tracks = {}
        for name, songs in SONGS.items():
            stick, files = os.path.join(folder, f"stick-{name}"), []
            for song in songs:
                self.tracks[song] = Track(song, SECONDS)
                files.append(os.path.join(folder, f"{song}.wav"))
                self.tracks[song].write_wav(files[-1])
            subprocess.run([STICK, stick, *files], check=True)
            for file in files:
                os.remove(file)
            socket = self.mixer.socket(name.lower())
            self.players[name] = Player(name, PLAYER, stick, songs[0], socket, folder)

    def songs(self, name):
        """What this player finds on its own stick."""
        found = subprocess.run([PLAYER, "find", self.players[name].command[5]], capture_output=True, text=True, check=True)
        return found.stdout


class Results:
    def __init__(self):
        self.begun = now()
        self.lines = []

    def step(self, text):
        print(f"{now() - self.begun:5.1f} s  {text}", flush=True)

    def check(self, what, right, measured=""):
        """`right` is None when nobody can say it, because the computer was too busy."""
        self.lines.append({"what": what, "right": right if right is None else bool(right), "measured": measured})
        word = "?" if right is None else "yes" if right else "NO"
        print(f"{word:<4} {what}{': ' if measured else ''}{measured}", flush=True)


def short_freezes(mixer, wanted=4, most=20):
    """Freezes the mixer until it stood still so many times for a moment, and both sliders went down meanwhile. Gives those
    freezes and the ones that lasted too long: when each one began and ended, and when a slider went up again.

    A moment is longer than the time after which the mixer asks for its controls again, 0.1 s, and shorter than the time after
    which it says that its card is gone, 0.2 s. Only the first of the two may keep the outputs closed here. On a busy computer
    a freeze can last longer than it should, and then it shows nothing."""
    short, too_long = [], []
    while len(short) < wanted and len(short) + len(too_long) < most:
        start = now()
        mixer.freeze()
        time.sleep(0.15)
        mixer.turn(a=0, b=0, cue_b=0)
        end = now()
        mixer.thaw()
        # The mixer may have begun its last block some milliseconds earlier.
        lasted = now() - start + 0.005
        time.sleep(0.3)
        (short if lasted < 0.2 else too_long).append((start, end, now()))
        mixer.turn(a=1, b=1, cue_b=1)
        time.sleep(0.4)
    return short, too_long


def demonstration(setup, results):
    """Breaks and repairs everything once. Gives the moments, for the checks."""
    step, mixer, a, b = results.step, setup.mixer, setup.players["A"], setup.players["B"]
    t, seen = {}, {"told": [[]]}

    def told():
        # What this mixer says about itself, and when.
        seen["told"][-1].append((now(), mixer.look()))

    def state(name):
        return mixer.look()["players"]["AB".index(name)]

    def plays(name):
        until(lambda: state(name)["state"] == "playing", 10, f"the mixer gets player {name}")

    def places(when):
        # What the players show on their own screens, as a person would see it.
        seen[when] = {name: player.status() for name, player in setup.players.items()}

    step("The mixer starts. Both sliders are up, and the headphones listen to B.")
    mixer.turn(a=1, b=1, cue_b=1, main=1, phones=1)
    mixer.start()
    told()
    step("Both players start, each one with its own stick.")
    a.start()
    b.start()
    plays("A")
    plays("B")
    b.play()
    time.sleep(0.5)
    a.play()
    time.sleep(2.5)
    t["both"] = now()

    t["a crashes"] = now()
    a.crash()
    step(f"Player A crashes while its slider is up. B is at {b.status()[1]:.1f} s of its track.")
    time.sleep(2)
    seen["says"] = mixer.look()["says"]
    step(f"The mixer says: {' '.join(seen['says'])}")
    mixer.turn(a=0)
    time.sleep(0.5)
    a.start()
    plays("A")
    step(f"A runs again, {now() - t['a crashes']:.1f} s after the crash, paused at {a.status()[1]:.1f} s. Its slider is down now.")
    t["a plays, closed"] = now()
    a.play()
    time.sleep(2)
    step(f"A plays, and its slider is still down. Levels of the four inputs: {mixer.look()['levels']}")
    t["a opens"] = now()
    mixer.turn(a=1)
    time.sleep(1.5)
    t["a is open"] = now()

    step("The cable of A is out for 1.5 s. A itself goes on.")
    socket = mixer.socket("a")
    t["cable out"] = now()
    os.rename(socket, socket + "-out")
    mixer.pull("A")
    time.sleep(1.5)
    os.rename(socket + "-out", socket)
    plays("A")
    time.sleep(1.5)
    t["cable in"] = now()
    mixer.turn(cue_a=1, cue_b=0)
    time.sleep(0.3)

    t["b crashes"] = now()
    b.crash()
    step(f"Now player B crashes. The headphones listen to A, which is at {a.status()[1]:.1f} s.")
    time.sleep(2)
    b.start()
    plays("B")
    b.play()
    step(f"B plays again from its beginning, {now() - t['b crashes']:.1f} s after the crash.")
    time.sleep(1.5)
    t["b is back"] = now()

    step("Both sliders are down and nothing is in the headphones. A crashes, starts again and plays.")
    mixer.turn(a=0, b=0, cue_a=0)
    time.sleep(0.5)
    t["all closed"] = now()
    a.crash()
    time.sleep(0.7)
    a.start()
    plays("A")
    a.play()
    time.sleep(1.5)
    seen["closed levels"] = mixer.look()["levels"]
    t["still closed"] = now()
    mixer.turn(a=1, b=1, cue_b=1)
    time.sleep(1)

    places("before the freeze")
    told()
    t["mixer freezes"] = now()
    mixer.freeze()
    step("The mixer freezes for 3 s. Meanwhile, somebody pulls both sliders down and lets go of Cue.")
    time.sleep(1.5)
    mixer.turn(a=0, b=0, cue_b=0)
    time.sleep(1.5)
    places("after the freeze")
    t["mixer thaws"] = now()
    mixer.thaw()
    plays("A")
    plays("B")
    told()
    time.sleep(0.7)
    t["thawed"] = now()
    mixer.turn(a=1, b=1, cue_b=1)
    time.sleep(1.5)

    step("The mixer freezes four times for 0.15 s, and each time both sliders are pulled down meanwhile.")
    t["short"], t["too long"] = short_freezes(mixer)

    places("before the mixer crashes")
    told()
    t["mixer crashes"] = now()
    mixer.crash()
    step("The mixer crashes. Somebody pulls both sliders down and lets go of Cue.")
    mixer.turn(a=0, b=0, cue_b=0)
    time.sleep(2)
    places("after the mixer crashed")
    mixer.start()
    t["mixer is back"] = now()
    seen["told"].append([])
    told()
    plays("A")
    plays("B")
    seen["after"] = now() - t["mixer is back"]
    step(f"The mixer runs again. {seen['after'] * 1000:.0f} ms later it gets both players.")
    time.sleep(0.7)
    t["opens again"] = now()
    step("Only the slider of B goes up. A plays on behind its closed slider.")
    mixer.turn(b=1, cue_b=1)
    time.sleep(2.5)
    t["end"] = now()
    told()
    seen["reports"] = {name: player.end() for name, player in setup.players.items()}
    mixer.end()
    step("The end. Now every number is checked.\n")
    return t, seen


def judged(judge, moments, overslept):
    """What `judge` says about these moments together: whether they are right, and what was measured. `overslept` gives how many
    blocks the computer alone had cost the card just before a moment. When only such moments are wrong, nobody can say whether
    the programs are right, and that is None."""
    right, measured = judge(moments)
    lost = [] if right else list(map(overslept, moments))
    if not any(lost):
        return right, measured
    calm = [moment for moment, count in zip(moments, lost) if not count]
    if calm and not judge(calm)[0]:
        return judge(calm)
    return None, f"{measured}. {TOO_LATE.format(max(lost))}"


# When the computer wakes up the card's thread too late, a block is missing. The mixer then plays a player up to 1 part in 1,000
# faster, until its reserve is as full as before (rules 102 and 103). For so many seconds its sound doesn't lie exactly on the
# numbers of the track.
CATCHES_UP = 4
TOO_LATE = "The computer woke up the mixer too late for {} blocks"


def check_short(results, short, room, nothing):
    """What the short freezes show. When the computer was too busy for one, nobody can say it, and that is no fault."""
    before, after = "The room plays B before each time", "Not one number gets out after it wakes up"
    busy = "this computer is too busy for a freeze of 0.15 s"
    if short:
        room(before, [frozen - 0.15 for frozen, _, _ in short])
    else:
        results.check(before, None, busy)
    if len(short) == 4:
        nothing(after, [(thawed, end) for _, thawed, end in short])
    else:
        results.check(after, None, busy)


def checks(setup, results, t, seen):
    tracks = setup.tracks
    alpha, bravo = tracks[SONGS["A"][0]], tracks[SONGS["B"][0]]
    runs = []
    for keep, start in setup.mixer.runs:
        a, b = (look.pieces(os.path.join(keep, name), start) for name in "ab")
        runs.append((a, b, look.blocks(keep, start)))
    (a, b, out), (a2, b2, out2) = runs
    frozen = [(t["mixer freezes"], t["mixer thaws"]), *((start, end) for start, end, _ in t["short"] + t["too long"])]
    place = lambda frame: f"{frame / RATE:.2f} s"

    def check(what, find):
        """`find` gives whether it is right, and what was measured. When something is missing, it isn't right."""
        try:
            right, measured = find()
        except (IndexError, ValueError) as problem:
            right, measured = False, f"it can't be measured, because {problem}"
        results.check(what, right, measured)

    def row(what, came, track, since, until):
        def find():
            part = look.during(came, since, until)
            wrong, found = look.in_a_row(part, track)
            if wrong:
                return False, wrong
            length, stood = found[1] - found[0], look.pace(part)
            right = length > (until - since - 0.05) * RATE and stood < STOOD
            return right, f"{length:,} frames in a row, from {place(found[0])} to {place(found[1])}{late(stood)}"

        check(what, find)

    def late(stood):
        return f", but it stood still for {stood * 1000:.0f} ms" if stood >= STOOD else ""

    def went_on(what, before, after, track, least):
        """`before` and `after` are what came in on both sides of the time in which nobody listened."""

        def find():
            wrong, frames = look.went_on(before[-1], after[0], track)
            stood = look.pace([before[-1], after[0]])
            return wrong is None and frames > least * RATE and stood < STOOD, wrong or f"{frames / RATE:.2f} s{late(stood)}"

        check(what, find)

    def overslept(blocks, since, until):
        told = seen["told"][1 if blocks is out2 else 0]
        return look.overslept(blocks, told, max(since, told[0][0]), until)

    def sound(what, came, track, output, moments, blocks=out):
        """Whether an output plays this track at all of these moments, from the place where the player is, and always as late."""

        def judge(moments):
            try:
                found = [side for moment in moments for side in look.heard(blocks, came, track, output, moment)]
            except ValueError as problem:
                return False, f"it can't be measured, because {problem}"
            delays = [delay for _, delay in found if delay is not None]
            if min(part for part, _ in found) <= 0.3:
                return False, f"only {min(part for part, _ in found):.2f} of it is {track.name}"
            first, last = min(delays) / RATE * 1000, max(delays) / RATE * 1000
            return last - first <= 3, f"{first:.1f} to {last:.1f} ms after the player"

        def just_before(moment):
            # After a freeze every reserve is filled again, so nothing of the time before counts.
            since = max([moment - CATCHES_UP, *(end + 0.01 for _, end in frozen if end < moment)])
            return overslept(blocks, since, moment + 0.4)

        check(what, lambda: judged(judge, moments, just_before))

    def gapless(what, output, since, until):
        def find():
            part = look.during(out, since, until)
            least, holes = look.quietest(part, output), sum(count for _, count in look.left_out(part))
            measured = f"the quietest block has {least * 100:.0f}% of the usual level, and {holes} are missing"
            if least > 0.5 and 0 < holes == overslept(out, since, until):
                return None, f"{measured}. {TOO_LATE.format(holes)}"
            return least > 0.5 and holes == 0, measured

        check(what, find)

    def absent(what, came, track, output, moments, blocks=out):
        def find():
            most = max(part for moment in moments for part, _ in look.heard(blocks, came, track, output, moment))
            return most < 0.1, f"at most {most:.2f}, and 1 would be this track alone"

        check(what, find)

    def nothing(what, windows, blocks=out):
        def find():
            # Each one ends a little earlier, because then a slider goes up.
            parts = [look.loud(blocks, since, until - 0.02) for since, until in windows]
            loud, whole, late = map(sum, zip(*parts))
            measured = f"{loud} of {whole} blocks hold anything but 0"
            if late:
                measured += f". {late} more can't be judged, because the freeze came just when they were ready"
            return all(count for _, count, _ in parts) and loud == 0, measured

        check(what, find)

    lists = {name: setup.songs(name) for name in SONGS}
    results.check(
        "Each player has its own library",
        all((song in lists[name]) == (song in SONGS[name]) for name in SONGS for song in tracks),
        " and ".join(f"{name} finds {', '.join(songs)}" for name, songs in SONGS.items()),
    )

    print("\nPlayer A crashes and comes back:")
    row("B loses nothing on its way to the mixer", b, bravo, t["both"] - 1, t["a is open"])
    gapless("B has no gap in the headphones", look.PHONES, t["both"] - 1, t["a is open"])
    moments = [t["a crashes"] - 0.5, t["a crashes"] + 1, t["a plays, closed"] + 1.5, t["a opens"] + 1]
    sound("The headphones play B from where B is", b, bravo, look.PHONES, moments)
    sound("So does the room", b, bravo, look.ROOM, moments)
    gone = any("Player A sends nothing" in line for line in seen["says"])
    results.check("The mixer says who is gone", gone, " ".join(seen["says"]))
    row("A plays behind its closed slider", a, alpha, t["a plays, closed"] + 0.3, t["a opens"])
    absent("and nothing of A is in the room", a, alpha, look.ROOM, [t["a plays, closed"] + s for s in (0.5, 1, 1.5)])
    sound("With the slider up, A is in the room", a, alpha, look.ROOM, [t["a opens"] + 0.5, t["a opens"] + 1])

    print("\nThe cable of A comes out:")
    before, after = look.during(a, 0, t["cable out"]), look.during(a, t["cable out"] + 0.5, t["cable in"])
    went_on("The deck of A went on while nobody listened", before, after, alpha, 1.4)
    row("B loses nothing", b, bravo, t["cable out"] - 0.5, t["cable in"])

    print("\nPlayer B crashes and comes back:")
    row("A loses nothing on its way to the mixer", a, alpha, t["cable in"], t["b is back"])
    gapless("A has no gap in the headphones", look.PHONES, t["b crashes"] - 0.1, t["b is back"])
    moments = [t["b crashes"] - 0.1, t["b crashes"] + 1, t["b is back"] - 0.5]
    sound("The headphones play A from where A is", a, alpha, look.PHONES, moments)

    print("\nBoth sliders down, no Cue, and A crashes and comes back:")
    row("A plays again", a, alpha, t["still closed"] - 1, t["still closed"])
    nothing("The room and the headphones are exactly silent all the time", [(t["all closed"], t["still closed"])])

    print("\nThe mixer freezes, and both sliders go down meanwhile:")
    for name, came, track in [("A", a, alpha), ("B", b, bravo)]:
        before, after = look.during(came, 0, t["mixer freezes"]), look.during(came, t["mixer thaws"] + 0.2, t["thawed"])
        went_on(f"The deck of {name} went on", before, after, track, 2.9)
    nothing("Not one number gets out after the mixer wakes up", [(t["mixer thaws"], t["thawed"])])
    moments = [t["thawed"] + 0.7, t["thawed"] + 1.2]
    sound("With the sliders up, the room plays B from where B is by then", b, bravo, look.ROOM, moments)
    sound("and A from where A is", a, alpha, look.ROOM, moments)

    print("\nThe mixer freezes for a moment, four times, and both sliders go down each time:")
    room = lambda what, moments: sound(what, b, bravo, look.ROOM, moments)
    check_short(results, t["short"], room, nothing)
    lengths = ", ".join(f"{(thawed - frozen) * 1000:.0f}" for frozen, thawed, _ in t["short"])
    print(f"     It was frozen for {lengths} ms, and {len(t['too long'])} more times for too long to show anything")

    print("\nThe mixer crashes, and both sliders go down meanwhile:")
    for name, came, later, track in [("A", a, a2, alpha), ("B", b, b2, bravo)]:
        went_on(f"The deck of {name} went on", came, later, track, 1.9)
        row(f"and the new mixer gets all of {name} from there on", later, track, t["mixer is back"] + 0.5, t["end"])
    nothing("Not one number gets out of the new mixer before a slider goes up", [(0, t["opens again"])], out2)
    moments = [t["opens again"] + 0.7, t["opens again"] + 1.7]
    sound("With its slider up, the room plays B from where B is by then", b2, bravo, look.ROOM, moments, out2)
    absent("and nothing of A, which plays behind its closed slider", a2, alpha, look.ROOM, moments, out2)

    print("\nWhat the players say about themselves:")
    for name, report in seen["reports"].items():
        got, slow = report["mixer"], report["late"]
        results.check(
            f"Player {name} reserved no memory in its sound, and missed no frame of its stick",
            report["memory"]["allocations"] == 0 and report["missing_frames"] == 0,
            f"{slow['blocks']} late blocks of {report['time']['blocks']:,}, the slowest took {report['time']['max_us']:.0f} µs "
            f"of {report['time']['deadline_us']:.0f}",
        )
        print(
            f"     Its blocks since its last start: {got['sent']:,} went to the mixer, {got['full']:,} found the pipe full, "
            f"{got['away']:,} found no mixer, {got['no_room']:,} came too late to be sent"
        )
    lost = sum(told[-1][1]["not_saved"] for told in seen["told"])
    results.check("Everything was kept for these checks", lost == 0, f"{lost} pieces or blocks are missing")
    holes = [hole for _, _, blocks in runs for hole in look.left_out(blocks)]
    asleep = sum(count for at, count in holes if any(start - 0.1 < at < end + 0.1 for start, end in frozen))
    others = sum(count for _, count in holes) - asleep
    print(f"     The pretend card left out {asleep:,} blocks while the mixer was frozen, and {others} at other times")


WORDS = """
  a play | b play                 press Play
  a cue, a loop, a exit           other buttons, the same for b
  slider a 0.5   cue a 1          the mixer. main and phones have one number
  crash a|b|mixer                 it ends at once, as after a fault
  freeze a|b|mixer   thaw ...     it stands still, and goes on
  start a|b|mixer                 starts it again
  look                            what everything does now
  quit
"""


def hands(setup):
    """The same three programs, for a person to break."""
    mixer = setup.mixer
    mixer.turn(a=1, b=1, cue_b=1, main=1, phones=1)
    mixer.start()
    for player in setup.players.values():
        player.start()
    print("Two players and a mixer run, and nothing is played aloud. Both sliders are up, and Cue is on for B." + WORDS)
    programs = {"a": setup.players["A"], "b": setup.players["B"], "mixer": mixer}
    keys = {"play": " ", "cue": "c", "loop": "l", "exit": "o"}

    def show():
        for name, player in setup.players.items():
            state, place = player.status() or ("starting", 0)
            print(f"  Player {name}: " + (f"{state} at {place:.1f} s" if player.is_running() else "gone"))
        if not mixer.is_running():
            print("  Mixer: gone")
            return
        seen = mixer.look()
        for name, one in zip("AB", seen["players"]):
            print(f"  Mixer, player {name}: {one['state']}")
        print(f"  Levels of the four inputs: {seen['levels']}")
        for line in seen["says"]:
            print(f"  {line}")

    while True:
        try:
            words = input("> ").lower().split()
        except (EOFError, KeyboardInterrupt):
            return
        try:
            match words:
                case []:
                    pass
                case ["quit"]:
                    return
                case ["look"]:
                    show()
                case ["a" | "b" as name, key] if key in keys:
                    programs[name].press(keys[key])
                case ["slider", "a" | "b" as name, value]:
                    mixer.turn(**{name: float(value)})
                case ["cue", "a" | "b" as name, value]:
                    mixer.turn(**{f"cue_{name}": float(value)})
                case ["main" | "phones" as name, value]:
                    mixer.turn(**{name: float(value)})
                case ["crash" | "freeze" | "thaw" as what, "a" | "b" | "mixer" as name] if programs[name].is_running():
                    getattr(programs[name], what)()
                case ["start", "a" | "b" | "mixer" as name] if not programs[name].is_running():
                    programs[name].start()
                case _:
                    print("That can't be done now." + WORDS)
        except (OSError, RuntimeError, ValueError) as problem:
            print(f"  {problem}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--hands", action="store_true")
    parser.add_argument("--build", action="store_true")
    parser.add_argument("--no-build", action="store_true")
    parser.add_argument("--keep")
    parser.add_argument("--json")
    options = parser.parse_args()
    if not options.no_build:
        build()
    if options.build:
        return 0
    if options.keep:
        os.makedirs(options.keep)
        os.chmod(options.keep, 0o700)
    # An end like any other. When something is quicker or harder than that, the guard cleans up all the same.
    for one in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(one, lambda number, _: sys.exit(128 + number))
    guard, results = Guard(options.keep), Results()
    try:
        results.step("Writes the two sticks. They hold numbers, and no music.")
        setup = Setup(guard.folder, save=not options.hands)
        if options.hands:
            hands(setup)
            return 0
        checks(setup, results, *demonstration(setup, results))
    finally:
        guard.end()
    wrong = sum(line["right"] is False for line in results.lines)
    open_ones = sum(line["right"] is None for line in results.lines)
    passed = len(results.lines) - wrong - open_ones
    unknown = f", and {open_ones} couldn't be judged. Try again" if open_ones else ""
    print(f"\n{passed} of {len(results.lines)} checks passed{unknown}. Nothing was played, and no real device was used.")
    if options.json:
        with open(options.json, "w") as file:
            json.dump({"checks": results.lines, "right": not wrong and not open_ones}, file, indent=1)
    return 1 if wrong else 3 if open_ones else 0


if __name__ == "__main__":
    sys.exit(main())
