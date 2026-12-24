#!/usr/bin/env python3
"""Shows what the button board says: which key, how far the slider, where the wheel. For the tests in the build manual.

    sudo python3 see-board.py            on the player's computer, with the board plugged in
    sudo python3 see-board.py --count    counts the presses of each key until Ctrl+C
    python3 see-board.py --tape FILE     reads a recording from board/recordings, without a board

It only reads. It is a tool for the workbench, and not the player: the rules in board/SPEC.md for lost messages are for the player's program.
"""
import argparse, glob, struct, sys

NAMES = ['Play', 'Cue', 'Loop in', 'Loop out', '4 beat', '8 beat', 'Browse push', 'Jump back', 'Jump ahead'] + [None] * 22 + ['hand']


class Board:
    def __init__(self, say=print):
        self.say, self.old, self.count, self.lost, self.tempo, self.place = say, None, {}, 0, None, 0

    def take(self, m):
        if len(m) != 64 or m[0] != 1: return self.say(f'a message that this tool does not know: version {m[0] if m else "none"}, {len(m)} bytes')
        flags, start, changes, down = m[1], *struct.unpack_from('<H', m, 2), *struct.unpack_from('<II', m, 12)
        t1, t2 = struct.unpack_from('<HH', m, 20); browse, = struct.unpack_from('<h', m, 24); wheel, = struct.unpack_from('<i', m, 28)
        old, self.old = self.old, dict(flags=flags, start=start, changes=changes, browse=browse, wheel=wheel)
        if not old or old['start'] != start:
            self.say('board there' + (', started again' if old else '') + (', SIMULATED hands' if flags & 1 else '')); self.say('wheel there' if flags & 2 else 'no wheel')
            for i, n in enumerate(NAMES):
                if n and down >> i & 1: self.say(f'{n} is down already')
            self.place = 0
        else:
            if (old['flags'] ^ flags) & 2: self.say('wheel there' if flags & 2 else 'no wheel')
            new = (changes - old['changes']) % 2 ** 32
            if new > 8: self.lost += new - 8; self.say(f'LOST: {new - 8} changes were not seen')
            for k in reversed(range(min(new, 8))):
                c, = struct.unpack_from('<I', m, 32 + 4 * k)
                if c == 0xffffffff: continue
                n, on = NAMES[c & 31] or f'key {c & 31}', bool(c & 128)
                self.say(f'{n} {"down" if on else "up"}'); self.count.setdefault(n, [0, 0])[0 if on else 1] += 1
            clicks = (browse - old['browse'] + 2 ** 15) % 2 ** 16 - 2 ** 15
            if clicks: self.say(f'Browse {clicks:+d}'); self.count.setdefault('Browse clicks', [0, 0])[0 if clicks > 0 else 1] += abs(clicks)
            self.place += (wheel - old['wheel'] + 2 ** 31) % 2 ** 32 - 2 ** 31
        at = (t1 + t2) / 2 / 65520 * 100
        if self.tempo is None or abs(at - self.tempo) >= 1:
            self.tempo = at; self.say(f'tempo {at:.0f} %' + ('' if abs(t1 - t2) <= 0.02 * 65520 else f'   THE TWO TRACKS DIFFER: {t1 / 655.2:.0f} and {t2 / 655.2:.0f} %'))
        if flags & 2 and abs(self.place - getattr(self, 'said', 0)) >= 455: self.said = self.place; self.say(f'wheel {self.place * 360 / 16384:.0f} degrees')

    def table(self):
        for n, (a, b) in self.count.items(): print(f'{n:14}' + (f'right {a}, left {b}' if n == 'Browse clicks' else f'down {a}, up {b}'))
        print(f'not seen: {self.lost}')


def find():
    for d in glob.glob('/sys/class/hidraw/hidraw*'):
        if '00001209:00000001' in open(f'{d}/device/uevent').read(): return '/dev/' + d.rsplit('/', 1)[1]
    sys.exit('No button board found. Is it plugged in? `lsusb` must show 1209:0001.')


if __name__ == '__main__':
    a = argparse.ArgumentParser(); a.add_argument('--count', action='store_true'); a.add_argument('--tape'); a = a.parse_args()
    board = Board((lambda *_: None) if a.count else lambda s: print(s, flush=True))
    try:
        if a.tape:
            for line in open(a.tape):
                w = line.split()
                if len(w) == 3 and w[1] == 'message': board.take(bytes.fromhex(w[2]))
        else:
            with open(find(), 'rb', buffering=0) as f:
                while m := f.read(64): board.take(m)
    except KeyboardInterrupt: pass
    except PermissionError: sys.exit('Linux does not let you read the board. Put `sudo` in front.')
    if a.count or a.tape: board.table()
