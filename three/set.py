#!/usr/bin/env python3
"""A set of a plan in real time: two players and the mixer, each one as a program of its own, while things fail.

  python3 three/set.py seed=7 minutes=120 trouble=random:6

It ends with 0 when all was as it should be, with 1 when something wasn't, with 3 when something couldn't be judged, for example
because the computer stood still at that moment, and with 4 when that is so for most of the set.

## What it writes into its folder

`plan.json` is the plan, as `sets plan ... json` has printed it. `mixer-1`, `mixer-2` and so on hold what each life of the
mixer has kept with `--save`: `mixer/program/src/tape.rs` says how. `logs/a-1.json` is what the first life of player A says
about itself, when it came to its end, and `logs/a-1.txt` is what it wrote. With `--mount`, `kept` has a copy of both. `samples.jsonl` has the memory of each program for each second.

`events.jsonl` says what really happened, one JSON object in each line, in the order in which it was written. It is written
while the set runs, and each line is whole as soon as it is there. `what` says what it is, and `at` is always the moment, in
seconds since the set began. The first line gives that moment on the clock of the computer (CLOCK_MONOTONIC, which is
`Instant` in Rust). A program that nobody planned to end, and a set that was stopped early, are in there too.

| `what` | When | What else is in it |
|---|---|---|
| `set` | The first line, at 0 | `zero`: this moment on the clock of the computer, in seconds. `seed`, `seconds`: from the plan. `rate`, `block`, `piece`, `late`, `drift`: how each mixer is started. `mount`: whether the logs are on a small disk of their own |
| `starts` | Just before a program is started | `who`: `A`, `B` or `mixer`. `life`: 1 for its first one, then 2. `folder` for the mixer: `mixer-1`. `planned` for a player: when the deck should begin to run. It really begins about 0.1 s after `at` |
| `clock` | Soon after a mixer has started | `life`, and `start`: when the clock of this mixer was at 0, in seconds of the set. So a moment of its tapes is `start` + nanoseconds / 1e9. `within`: it is at most so many seconds wrong |
| `ends` | When a program has ended | `who`, `life`. `how`: `crash` when somebody planned it, `end` at the end of the set, `alone` when nobody did. `code`: its exit code, or minus the signal |
| `turn` | Just before a control is moved | `control`, such as `Slider(A)`, and `value`. `sent`: false when nobody could hear it, because the mixer or the connection was gone. The mixer gets it later then, with `told` |
| `told` | Just before a question of the mixer is answered | `number` of the question. All controls that were ever moved are told, where they are at this moment |
| `fails` | Just before something fails | `failure`: its place in the `failures` of the plan, from 0. `kind` and `who`: as in the plan. `planned`: when it should have failed. `lasts`: how long it should last |
| `failed` | As soon as it has surely happened | `failure`, and `proof`: true when it was seen from outside, false when it didn't happen, null when nobody could see it |
| `mends` | Just before it is repaired | `failure` |
| `mended` | As soon as it surely is | `failure`. A program that is started again needs some more time after that. `used` for `busy`: how many seconds of all processors the other programs got |
| `seen` | When the mixer has answered `look`: when something has changed, once a second, and just after each failure and repair | `life`, and its whole answer in `look`: `mixer/program/src/hands.rs`, `json` |
| `stands` | When a processor of the computer did nothing for a program that wanted to run | `late`: for how many seconds. `at` is when it went on. `cpu` when a small process of our own had to wait there, and null when it was a thread of the mixer |
| `waits` | When a thread of a player had to wait for a processor since somebody last looked, up to 0.02 s before. It excuses nobody else | `who`, `late` |
| `wrong` | When this program sees that something can't go on | `why`, in words. The set ends early then |
| `end` | The last line | `whole`: false when the set was stopped early |

A crash has no `mends`: the next `starts` of this player says when it is back, and for the mixer too. A failure really happened
at some moment between `fails` and `failed`, and it was over between `mends` and `mended`.
"""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import threading
import time

import verdict
import watch
from guard import Guard
from hands import Hands
from programs import Program, now

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
PLAYER = os.path.join(ROOT, "engine/target/release/deck-play")
MIXER = os.path.join(ROOT, "mixer/target/release/deck-mixer")
SETS = os.path.join(HERE, "sets/target/release/sets")
RATE, BLOCK, PIECE, LATE = 48_000, 128, 256, 480
# So long before its deck begins to run, a player program is started.
LEAD = 0.1
# So long before the set begins, the mixer is started.
BEFORE = 2.0
# A program that doesn't answer or send for so long, although nothing is wrong with it, is stuck.
STUCK = 5.0
# So long after it was chosen, a song is surely read, and the one before is forgotten.
SETTLED = 15.0
# Everything above 64 kB goes back to the system as soon as it is free. A song is read in pieces of 256 kB, and otherwise the
# library of C keeps some of them for later, up to 150 MB after a few songs. Then nobody could see from outside whether a
# program needs more and more.
MEMORY = {"MALLOC_MMAP_THRESHOLD_": "65536"}
# `deck-play` ends by itself when it finds after a longer standstill that its card hasn't asked for 5 s, unless the card asks
# again just before it looks (`STALLED` in engine/play/src/play.rs). Until that is repaired, no player freezes for longer.
FROZEN = 4.5
# With less room than this on the disk of the computer the set ends early, before the tapes of the mixer have filled it.
ROOM = 1 << 30
# How often it looks for how long the programs had to wait.
LOOKS = 0.02
# A hand on the wheel has 1 ms to spare. So a player that waits for longer than this can read it too late.
WAITED = 0.0008
# How often it says that it still plays.
SAYS = 600
# How much room there is for logs, on a disk that is easily filled.
LOGS = 4 << 20


class Log:
    """`events.jsonl`. All threads write into it."""

    def __init__(self, path, zero):
        self.file = open(path, "w", buffering=1)
        self.zero = zero
        self.lock = threading.Lock()
        self.events = []

    def now(self):
        return now() - self.zero

    def __call__(self, what, at=None, **more):
        with self.lock:
            event = {"at": round(self.now() if at is None else at, 6), "what": what, **more}
            self.events.append(event)
            self.file.write(json.dumps(event) + "\n")
        return event


class Logs:
    """The disk for the logs and the reports. When we may, it is a small one of its own, which can be filled. Otherwise a
    program that lives while the disk should be full writes to /dev/full all its life, where nothing ever fits."""

    def __init__(self, folder, mount, plan):
        self.folder = os.path.join(folder, "logs")
        self.mounted = mount
        self.fails = [(one["at"], one["at"] + one["lasts"]) for one in plan["failures"] if one["what"] == "disk"]
        os.mkdir(self.folder)
        if mount:
            root = [] if os.getuid() == 0 else ["sudo", "-n"]
            options = f"size={LOGS},mode=700,uid={os.getuid()},gid={os.getgid()}"
            subprocess.run([*root, "mount", "-t", "tmpfs", "-o", options, "three-logs", self.folder], check=True)

    def path(self, name, since, until):
        """Where a program that lives from `since` to `until` writes."""
        if not self.mounted and any(start < until and since < end for start, end in self.fails):
            return "/dev/full"
        return os.path.join(self.folder, name)

    def fill(self):
        """Gives True when nothing fits any more."""
        if not self.mounted:
            # Each program that lives now has been writing to a full disk all its life.
            return True
        page = os.sysconf("SC_PAGE_SIZE")
        for name in os.listdir(self.folder):
            if name.endswith(".txt"):
                # Memory is given in pages. A few more lines would still fit into the last page of a log.
                with open(os.path.join(self.folder, name), "ab", buffering=0) as file:
                    file.write(b"\n" * (-os.fstat(file.fileno()).st_size % page))
        with open(os.path.join(self.folder, "full"), "ab", buffering=0) as file:
            for size in (1 << 16, 1):
                try:
                    while file.write(bytes(size)):
                        pass
                except OSError:
                    pass
        return self.is_full()

    def is_full(self):
        try:
            with open(os.path.join(self.folder, "one more"), "wb", buffering=0) as file:
                return not file.write(bytes(4096))
        except OSError:
            return True

    def empty(self):
        if self.mounted:
            for name in ("full", "one more"):
                path = os.path.join(self.folder, name)
                if os.path.exists(path):
                    os.remove(path)


class Set:
    """One set, from its plan to `events.jsonl`."""

    def __init__(self, plan, folder, sticks, mount=False, save=True):
        self.plan, self.folder, self.save = plan, folder, save
        self.at = os.path.join(folder, "at")
        self.sticks = {who: os.path.join(sticks, f"stick-{who}") for who in "AB"}
        # The cable of a player is a link to the place where the mixer listens. So a new mixer finds it as it is.
        self.cables = {who: os.path.join(folder, "cables", who.lower()) for who in "AB"}
        for name in ("at", "cables", "scripts"):
            os.mkdir(os.path.join(folder, name), 0o700)
        for who in "AB":
            self.over_cable(who)
        self.sizes = self._sizes()
        self.logs = Logs(folder, mount, plan)
        self.programs = {who: Program(who) for who in ("mixer", "A", "B")}
        self.lives = dict.fromkeys(self.programs, 0)
        self.waits = {}
        # The programs that somebody has started and that haven't ended.
        self.running = set()
        self.frozen = set()
        # The failures that go on now, by their place in the plan.
        self.active = {}
        # When something was last repaired or started. Until some time after that, nobody can expect anything.
        self.repaired = 0.0
        self.busy = []
        self.full = None
        self.why = None

    def _sizes(self):
        """How much memory each song needs on a deck: its file has two bytes for each number, and the deck has four."""
        sizes = {}
        for who, stick in self.sticks.items():
            songs = [song["name"] for song in self.plan["songs"] if song["on"] == who]
            music = os.path.join(stick, "DECKS/MUSIC")
            sizes.update(zip(songs, (2 * os.path.getsize(os.path.join(music, file)) for file in sorted(os.listdir(music)))))
        return sizes

    def _songs(self, who, at):
        """How much memory the songs of this player need, or None while one is read. `deck-play` keeps the first song of a run
        for its report, so a second one comes on top of it, also when it is the same one again. Before the second one nobody
        needs to know it: that one brings 6 MB more, once."""
        life = max((life for life in self.plan["lives"][who] if life["at"] - LEAD <= at), key=lambda life: life["at"], default=None)
        if life is None:
            return None
        gone = [(one["at"], one["at"] + one["lasts"]) for one in self.plan["failures"] if (one["what"], one["who"]) == ("stick", who)]
        needs, since = None, life["at"]
        for line in life["script"].splitlines():
            when, _, action = line.strip().partition(" ")
            if action.startswith("load ") and life["at"] + float(when) <= at:
                since = life["at"] + float(when)
                # Without its stick a player keeps what it has, and nobody here knows what that is.
                there = not any(out <= since <= back for out, back in gone)
                needs = self.sizes[life["first"]] + self.sizes[action[5:].strip()] if there else None
        return needs if at - since > SETTLED else None

    # Programs.

    def _start(self, who, command, log, **more):
        self.lives[who] += 1
        out = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
        # The mixer ends when its input ends. A player reads none.
        given = subprocess.PIPE if who == "mixer" else subprocess.DEVNULL
        self.log("starts", who=who, life=self.lives[who], **more)
        self.programs[who].process = subprocess.Popen(list(map(str, command)), stdin=given, stdout=out, stderr=out, env={**os.environ, **MEMORY})
        os.close(out)
        self.running.add(who)
        self.waits[who] = watch.Waits(self.programs[who].process.pid)
        self.repaired = self.log.now()

    def start_mixer(self):
        name = f"mixer-{self.lives['mixer'] + 1}"
        keep, since = os.path.join(self.folder, name), self.log.now()
        os.mkdir(keep)
        ends = [one["at"] for one in self.plan["failures"] if (one["what"], one["who"]) == ("crash", "mixer")]
        until = min([at for at in ends if at > since], default=self.plan["seconds"])
        command = [MIXER, "--at", self.at, "--rate", RATE, "--block", BLOCK, "--piece", PIECE, "--late", LATE]
        command += [*(["--drift", self.drift] if self.drift else []), *(["--save", keep] if self.save else [])]
        self._start("mixer", command, self.logs.path(f"{name}.txt", since, until), folder=name)
        self.hands.mixer_starts(self.lives["mixer"])

    def start_player(self, who, life):
        name = f"{who.lower()}-{self.lives[who] + 1}"
        script, text = os.path.join(self.folder, "scripts", f"{name}.txt"), life["script"]
        if any(one["what"] == "crash" and one["who"] == who and abs(one["at"] - life["until"]) < 1 for one in self.plan["failures"]):
            # Otherwise it could come to its own end just before it crashes.
            *lines, last = text.strip().split("\n")
            text = "\n".join([*lines, f"{float(last.split()[0]) + 60} end\n"])
        with open(script, "w") as file:
            file.write(text)
        path = lambda end: self.logs.path(name + end, life["at"], life["until"])
        command = [PLAYER, "run", "--to", "clock", "--rate", RATE, "--block", PIECE, "--stick", self.sticks[who]]
        command += ["--script", script, "--mixer", self.cables[who], "--json", path(".json"), life["first"]]
        self._start(who, command, path(".txt"), planned=life["at"])

    def ended(self, who, how):
        if self.programs[who].process.stdin:
            self.programs[who].process.stdin.close()
        self.running.discard(who)
        self.frozen.discard(who)
        self.log("ends", who=who, life=self.lives[who], how=how, code=self.programs[who].process.returncode)

    # What can fail, and how it is repaired. Each failure looks from outside whether it happened: True, False, or None when
    # only the mixer can say it. `who` is A, B, the mixer or nobody.

    def fail_crash(self, who):
        if who not in self.running:
            return False
        self.programs[who].crash()
        self.ended(who, "crash")
        return self.programs[who].process.returncode == -signal.SIGKILL

    def over_crash(self, who):
        # A player starts with its next life in the plan.
        if who == "mixer" and self.log.now() < self.plan["seconds"] - 0.1:
            self.start_mixer()

    def fail_freeze(self, who):
        if who not in self.running:
            return False
        self.frozen.add(who)
        self.programs[who].freeze()
        end = now() + 1
        while not watch.is_frozen(self.programs[who].process.pid):
            if now() > end:
                return False
        return True

    def over_freeze(self, who):
        if who in self.frozen:
            self.frozen.discard(who)
            self.programs[who].thaw()

    def fail_cable(self, who):
        os.remove(self.cables[who])
        self.hands.order(f"pull {who}")

    def over_cable(self, who):
        os.symlink(os.path.join(self.at, who.lower()), self.cables[who])

    def fail_card(self, _):
        kinds = {one["what"] for one in self.active.values()}
        self.hands.put_card("out" if "card" in kinds else "stalls" if "card_stalls" in kinds else "in")

    fail_card_stalls = over_card = over_card_stalls = fail_card

    def fail_hands(self, _):
        self.hands.let_go()

    def over_hands(self, _):
        self.hands.take()

    def fail_stick(self, who):
        os.rename(self.sticks[who], self.sticks[who] + "-out")
        return not os.path.exists(self.sticks[who])

    def over_stick(self, who):
        os.rename(self.sticks[who] + "-out", self.sticks[who])

    def fail_disk(self, _):
        return self.logs.fill()

    def over_disk(self, _):
        self.logs.empty()

    def fail_busy(self, _):
        # Two for each processor, at the same priority as everybody else.
        work = [sys.executable, "-c", "while True: pass"]
        self.busy = [subprocess.Popen(work) for _ in range(2 * len(os.sched_getaffinity(0)))]

    def over_busy(self, _):
        used = sum((watch.look(one.pid) or {"cpu": 0})["cpu"] for one in self.busy)
        for one in self.busy:
            one.kill()
            one.wait()
        self.busy = []
        return {"used": round(used, 2)}

    def fail(self, number):
        one = self.plan["failures"][number]
        kind, who = one["what"], one["who"]
        self.log("fails", failure=number, kind=kind, who=who, planned=one["at"], lasts=one["lasts"])
        again = self._same(kind, who)
        self.active[number] = one
        self.log("failed", failure=number, proof=False if again else getattr(self, f"fail_{kind}")(who))
        self.hands.something_happened()

    def mend(self, number):
        one = self.plan["failures"][number]
        kind, who = one["what"], one["who"]
        if kind != "crash":
            self.log("mends", failure=number)
        del self.active[number]
        more = {} if self._same(kind, who) else getattr(self, f"over_{kind}")(who) or {}
        if kind != "crash":
            self.log("mended", failure=number, **more)
        self.hands.something_happened()
        self.repaired = self.log.now()

    def _same(self, kind, who):
        """Whether the same thing has failed already. It can't fail twice at a time."""
        return any((one["what"], one["who"]) == (kind, who) for one in self.active.values())

    # What nobody has planned.

    def look(self):
        """Gives why the set can't go on, or None."""
        for who in list(self.running):
            code = self.programs[who].process.poll()
            if code is not None:
                early = self.log.now() < self.plan["seconds"] - 0.5
                self.ended(who, "alone" if early or who == "mixer" else "end")
                if early or who == "mixer":
                    return f"{self.name(who)} ended with {code}, and nobody had planned it"
        if problem := self.hands.problem or self.full:
            return problem
        # What fails now. A player that is away for an hour excuses nobody else.
        failing = {one["who"] or one["what"] for one in self.active.values() if one["what"] not in ("stick", "disk")}
        view, at = self.hands.view, self.hands.view_at
        if view is not None:
            # Also while something fails. Else a player that is away for one moment after a long failure counts as gone.
            if view["blocks"] != self.moved[0]:
                self.moved = view["blocks"], self.log.now()
            for who, player in zip("AB", view["players"]):
                if player["state"] == "playing" or who not in self.running or who in failing:
                    self.heard[who] = self.log.now()
        if self.log.now() - self.repaired < STUCK or failing - {"A", "B"}:
            return None
        if view is None or self.log.now() - at > STUCK:
            return "The mixer doesn't answer any more"
        if self.log.now() - max(self.moved[1], self.repaired) > STUCK:
            return "The mixer makes no sound any more"
        for who in "AB":
            # A mixer that has stopped answering says nothing about the players.
            if self.log.now() - max(self.heard[who], self.repaired) > STUCK and self.log.now() - at < 1:
                return f"Nothing comes from player {who} any more"
        return None

    @staticmethod
    def name(who):
        return "The mixer" if who == "mixer" else f"Player {who}"

    # The whole evening.

    def timeline(self):
        """What to do when, in the order of time."""
        end = self.plan["seconds"]
        # At the end there is nothing to do but to be there: the last failure can be an hour before it.
        moments = [(-BEFORE, self.start_mixer, ()), (end, lambda: None, ())]
        for who, lives in self.plan["lives"].items():
            moments += [(life["at"] - LEAD, self.start_player, (who, life)) for life in lives]
        for number, one in enumerate(self.plan["failures"]):
            if one["at"] < end:
                moments.append((one["at"], self.fail, (number,)))
                lasts = min(one["lasts"], FROZEN) if one["what"] == "freeze" and one["who"] in ("A", "B") else one["lasts"]
                moments.append((min(one["at"] + lasts, end), self.mend, (number,)))
        return sorted(moments, key=lambda one: one[0])

    def play(self, zero=None):
        """Plays the set. Gives True when it came to its planned end."""
        plan = self.plan
        self.drift = round((plan.get("drifts") or {}).get("card", [[0, 0]])[0][1])
        self.log = Log(os.path.join(self.folder, "events.jsonl"), zero or now() + BEFORE + 0.5)
        self.log("set", at=0, zero=self.log.zero, seed=plan["seed"], seconds=plan["seconds"], rate=RATE, block=BLOCK,
                 piece=PIECE, late=LATE, drift=self.drift, mount=self.logs.mounted)
        self.hands = Hands(os.path.join(self.at, "hands"), plan["turns"], self.log)
        self.moved, self.heard = (None, 0.0), {"A": 0.0, "B": 0.0}
        self.over = threading.Event()
        threads = [threading.Thread(target=one, daemon=True) for one in (self._samples, self._waiting, self._computer)]
        for one in [self.hands, *threads]:
            one.start()
        try:
            for at, what, more in self.timeline():
                while (left := at - self.log.now()) > 0:
                    self.why = self.look()
                    if self.why:
                        return False
                    time.sleep(min(left, 0.05))
                what(*more)
            self.why = self._finish()
            return self.why is None
        except OSError as problem:
            # For example a program that isn't there.
            self.why = f"The set can't go on: {problem}"
            return False
        finally:
            if self.why:
                self.log("wrong", why=self.why)
            self.over.set()
            self.hands.stop()
            for one in threads:
                one.join(5)
            self.log("end", whole=self.why is None)
            self.log.file.close()

    def _finish(self):
        """The scripts of both players are over, so they write their reports and end. Then the mixer ends."""
        end = self.log.now() + 20
        while self.running - {"mixer"}:
            if self.log.now() > end:
                return f"{' and '.join(map(self.name, sorted(self.running - {'mixer'})))} didn't end"
            if why := self.look():
                return why
            time.sleep(0.01)
        mixer = self.programs["mixer"].process
        if "mixer" in self.running:
            mixer.stdin.close()
            try:
                mixer.wait(10)
            except subprocess.TimeoutExpired:
                return "The mixer didn't end"
            self.ended("mixer", "end")
        return None

    # Threads that only look.

    def _samples(self):
        try:
            self._sample()
        except Exception as problem:  # noqa: BLE001 - it also looks whether the disk gets full, so the set can't go on without it
            self.full = f"Nobody looks at the programs any more: {problem!r}"

    def _sample(self):
        with open(os.path.join(self.folder, "samples.jsonl"), "w", buffering=1) as file:
            says = SAYS
            while not self.over.wait(1):
                free = shutil.disk_usage(self.folder).free
                if free < ROOM:
                    self.full = f"Only {free / 1e9:.1f} GB are free on the disk"
                if self.log.now() >= says:
                    print(f"{verdict.clock(says)} are played. {free / 1e9:.1f} GB are free on the disk.", flush=True)
                    says += SAYS
                for who in list(self.running):
                    seen, at = watch.look(self.programs[who].process.pid), self.log.now()
                    if not seen:
                        continue
                    more = {"at": round(at, 3), "who": who, "life": self.lives[who]}
                    if who != "mixer":
                        more["songs"] = self._songs(who, at)
                    file.write(json.dumps({**more, **seen}) + "\n")

    def _waiting(self):
        """How long the programs had to wait for a processor. It asks all the time, also when nobody has the hands: Linux only
        counts all waits together, so after ten seconds many small ones would look like a long one."""
        while not self.over.wait(LOOKS):
            for who, waits in list(self.waits.items()):
                late = waits.longest()
                if who == "mixer" and late > watch.LATE:
                    self.log("stands", cpu=None, late=round(late, 5))
                elif who != "mixer" and late > WAITED:
                    self.log("waits", who=who, late=round(late, 5))

    def _computer(self):
        out, into = os.pipe()
        command = [sys.executable, os.path.join(HERE, "watch.py")]
        pulses = [subprocess.Popen([*command, str(cpu)], stdout=into) for cpu in os.sched_getaffinity(0)]
        os.close(into)

        def stop():
            self.over.wait()
            for one in pulses:
                one.kill()
                one.wait()

        threading.Thread(target=stop, daemon=True).start()
        with open(out) as lines:
            for line in lines:
                one = json.loads(line)
                self.log("stands", at=one["at"] - self.log.zero, cpu=one["cpu"], late=one["late"])


class Replay:
    """`sets replay`, which plays everything again that the mixer has kept, and compares every number that the card got. It
    reads behind the programs while they run and gives the room on the disk back, or it begins when they have ended.
    With `keep` it reads behind them, and the sound stays."""

    def __init__(self, folder, follow, keep=False):
        self.command = [SETS, "replay", folder, "--json", *(["--keep"] if keep else [])]
        self.follow = follow
        self.program = self._start("--follow") if follow else None

    def _start(self, *more):
        # Everything else is more urgent.
        return subprocess.Popen(["nice", "-n", "19", *self.command, *more], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def checks(self, evening):
        """What it has found. `evening` knows when the computer stood still."""
        if not self.follow:
            self.program = self._start()
        said, _ = self.program.communicate()
        try:
            found = json.loads(said)
        except ValueError:
            return [verdict.Check("Everything could be played again", False, " ".join(said.split())[-500:] or f"it ended with {self.program.returncode}")]
        return verdict.replayed(found, evening)


def reports(one):
    """What each player said about itself at the end of a life: (player, life) and the report. None when there is none."""
    found = {}
    for event in one.log.events:
        if event["what"] != "ends" or event["how"] != "end" or event["who"] == "mixer":
            continue
        who, life = event["who"], event["life"]
        try:
            with open(os.path.join(one.logs.folder, f"{who.lower()}-{life}.json")) as file:
                found[who, life] = json.load(file)
        except (OSError, ValueError):
            found[who, life] = None
    return found


def tapes(folder, to):
    """Takes what every mixer got into a new folder. What the card got can be calculated again from it."""
    os.makedirs(to)
    for name in sorted(os.listdir(folder)):
        if os.path.exists(os.path.join(folder, name, "desk")):
            os.mkdir(os.path.join(to, name))
            for file in ("a", "b", "desk", "turns"):
                shutil.move(os.path.join(folder, name, file), os.path.join(to, name, file))


def last_words(one):
    """The end of what the programs wrote into their logs, for a set that was stopped early."""
    for name in sorted(os.listdir(one.logs.folder)):
        if name.endswith(".txt"):
            with open(os.path.join(one.logs.folder, name), errors="replace") as file:
                if lines := file.read().strip().splitlines()[-5:]:
                    print(f"\n{name[:-4]} wrote at last:\n  " + "\n  ".join(lines))


def build():
    cargo = ["cargo", "build", "--locked", "--release"]
    for command, folder in [([*cargo, "-p", "deck-play", "--bins"], f"{ROOT}/engine"), ([*cargo, "-p", "mixer-program"], f"{ROOT}/mixer"), (cargo, f"{HERE}/sets")]:
        subprocess.run(command, cwd=folder, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n## ")[0], formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("words", nargs="*", help="what `sets plan` understands: seed=7 minutes=120 trouble=random:6")
    parser.add_argument("--plan", help="takes a plan from a file. Then it needs --sticks too")
    parser.add_argument("--sticks", help="takes the sticks from a folder with stick-A and stick-B in it")
    parser.add_argument("--build", action="store_true", help="only builds the programs")
    parser.add_argument("--no-build", action="store_true", help="takes the programs that were built before")
    parser.add_argument("--mount", action="store_true", help="puts the logs on a small disk of their own that can be filled. Needs root or sudo")
    parser.add_argument("--no-save", action="store_true", help="the mixer keeps nothing of what goes in and out")
    parser.add_argument("--no-replay", action="store_true", help="doesn't play again what the mixer has kept")
    parser.add_argument("--keep", help="keeps everything in a new folder. That is 5.4 GB for each hour")
    parser.add_argument("--tapes", help="when something was wrong, the sound of the players goes into this new folder. Until then the set needs 5.4 GB for each hour")
    parser.add_argument("--json", help="writes the results as JSON")
    parser.add_argument("--events", help="copies plan.json, events.jsonl, samples.jsonl and reports.json into this new folder, also when something went wrong")
    options = parser.parse_args()
    if options.build:
        build()
        return 0
    if bool(options.plan) != bool(options.sticks) or bool(options.plan) == bool(options.words):
        parser.error("it needs either the words of a plan, or --plan and --sticks")
    if options.tapes and os.path.exists(options.tapes):
        parser.error(f"'{options.tapes}' is there already")
    if not options.no_build:
        build()
    if options.keep:
        os.makedirs(options.keep, 0o700)
    for one in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(one, lambda number, _: sys.exit(128 + number))
    if options.events:
        # Now, and not after two hours, it says when this folder is there already.
        os.makedirs(options.events)
    if options.json:
        with open(options.json, "w"):
            pass
    guard = Guard(options.keep)
    try:
        folder, sticks = guard.folder, options.sticks or guard.folder
        if options.plan:
            with open(options.plan) as file:
                plan = json.load(file)
        else:
            print("Makes the plan and writes the songs onto two sticks. They are calculated, and no music that anybody made.", flush=True)
            plan = json.loads(subprocess.run([SETS, "plan", *options.words, "json"], check=True, capture_output=True).stdout)
            subprocess.run([SETS, "stick", *options.words, *(f"{folder}/stick-{who}" for who in "AB")], check=True)
        with open(os.path.join(folder, "plan.json"), "w") as file:
            json.dump(plan, file)
        one = Set(plan, folder, sticks, options.mount, not options.no_save)
        print(f"The set begins. It lasts {verdict.clock(plan['seconds'])}, and {len(plan['failures'])} things fail in it.", flush=True)
        replay = None if options.no_save or options.no_replay else Replay(folder, follow=not options.keep, keep=bool(options.tapes))
        whole = one.play()
        if not whole:
            last_words(one)
        with open(os.path.join(folder, "samples.jsonl")) as file:
            samples = list(map(json.loads, file))
        if options.mount and options.keep:
            shutil.copytree(one.logs.folder, os.path.join(folder, "kept"))
        said = reports(one)
        with open(os.path.join(folder, "reports.json"), "w") as file:
            json.dump([[who, life, report] for (who, life), report in said.items()], file)
        failures, checks = verdict.judge(plan, one.log.events, samples, said)
        if replay:
            print("Now everything is played again.", flush=True)
            checks += replay.checks(verdict.Evening(plan, one.log.events))
        if options.tapes and verdict.code(checks) == 1:
            tapes(folder, options.tapes)
        print("\n" + verdict.table(failures) + "\n")
        for check in checks:
            word = "?" if check.right is None else "yes" if check.right else "NO"
            print(f"{word:<4} {check.what}: {check.measured}")
        if options.json:
            with open(options.json, "w") as file:
                json.dump({"checks": [check._asdict() for check in checks], "table": verdict.table(failures).splitlines()}, file, indent=1)
    finally:
        if options.events:
            for name in ("plan.json", "events.jsonl", "samples.jsonl", "reports.json"):
                if os.path.exists(path := os.path.join(guard.folder, name)):
                    shutil.copy(path, options.events)
        guard.end()
    print("\nNothing was played, and no real device was used.")
    return verdict.code(checks)


if __name__ == "__main__":
    sys.exit(main())
