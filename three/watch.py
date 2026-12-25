"""Watches the programs and the computer from outside, through the small files of Linux in /proc.

As a program of its own, `watch.py CPU` finds out when a processor of this computer had no time: it asks to be woken up every
millisecond and says when that came late. A sound that stops at such a moment proves nothing about the programs."""

import json
import os
import statistics
import sys
import time

# A block of the card lasts 2.7 ms, and making it takes some of that. What comes less late than this has cost no block. In an
# hour on GitHub 27 blocks were lost. Each time the mixer itself had waited for at least 2.5 ms, or one of these processes for
# 2.9 ms. So much is seen at one moment in ten or in four by chance, and 1.6 ms nearly always.
LATE = 0.0024


def _file(path):
    with open(path) as file:
        return file.read()


def look(number):
    """What a program uses now, or None when it has ended. Memory in bytes, time of the processor in seconds."""
    try:
        lines = dict(line.split(":", 1) for line in _file(f"/proc/{number}/status").splitlines() if ":" in line)
        after_name = _file(f"/proc/{number}/stat").rsplit(")", 1)[1].split()
        files = len(os.listdir(f"/proc/{number}/fd"))
        size = lambda name: int(lines[name].split()[0]) * 1024
        return {
            "resident": size("VmRSS"),
            # Without the files that it has mapped and what it shares with others.
            "private": size("RssAnon"),
            "threads": int(lines["Threads"]),
            "files": files,
            "cpu": (int(after_name[11]) + int(after_name[12])) / os.sysconf("SC_CLK_TCK"),
        }
    except (OSError, KeyError, IndexError):
        return None


class Waits:
    """How long the threads of a program had to wait for a processor, although they wanted to run. Linux counts it itself."""

    def __init__(self, number):
        self.number, self.before = number, {}

    def longest(self):
        """The longest wait of one thread since the last question, in seconds."""
        now = {}
        try:
            for one in os.listdir(f"/proc/{self.number}/task"):
                now[one] = int(_file(f"/proc/{self.number}/task/{one}/schedstat").split()[1])
        except (OSError, IndexError):
            # It has ended, or this Linux doesn't count.
            pass
        before, self.before = self.before, now
        return max((wait - before.get(one, wait) for one, wait in now.items()), default=0) / 1e9


def is_frozen(number):
    """Whether every thread of a program stands still."""
    try:
        threads = os.listdir(f"/proc/{number}/task")
        states = [_file(f"/proc/{number}/task/{one}/stat").rsplit(")", 1)[1].split()[0] for one in threads]
    except OSError:
        return False
    return all(state in "Tt" for state in states)


# What may be more in the last quarter of a life than in its second one. The first quarter doesn't count, because a program
# still reserves then what it needs once. Two hours at 100 bytes a second would be 0.36 MB between the two.
MORE = {"private": 300_000, "threads": 0, "files": 0}


def grows(samples, songs=0):
    """What a program needs more of in the last quarter of these samples than in the second one: name, before, after. `songs` is
    how many bytes its songs can change by themselves. They are the values in the middle, so a short peak changes nothing. A slow growth moves all of them.
    A cable that is pulled takes some files away, and they come again with it. So files and threads are more only when there are
    more than ever before for a twentieth of the first half."""
    quarter = len(samples) // 4
    found = []
    for name, more in MORE.items():
        before, after = (statistics.median(one[name] for one in part) for part in (samples[quarter : 2 * quarter], samples[-quarter:]))
        if name != "private":
            before = sorted(one[name] for one in samples[: 2 * quarter])[-1 - quarter // 10]
        if after - before > more + (songs if name == "private" else 0):
            found.append((name, before, after))
    return found


def main():
    os.sched_setaffinity(0, {int(sys.argv[1])})
    before = time.monotonic()
    while True:
        time.sleep(0.001)
        now = time.monotonic()
        late = now - before - 0.001
        if late > LATE:
            print(json.dumps({"cpu": int(sys.argv[1]), "at": now, "late": round(late, 5)}), flush=True)
        before = time.monotonic()


if __name__ == "__main__":
    main()
