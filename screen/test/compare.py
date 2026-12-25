"""Puts the real program in every state of reference.py. OUT/index.html shows both pictures, the prototype on top.

    python3 screen/test/compare.py PROGRAM STICK REFERENCE OUT

PROGRAM is `deck-screen`, STICK what the example `make_stick` wrote, and REFERENCE the folder that reference.py made. A
person has to look at them: letters stand up to 4 steps lower than in the browser, so no number can say it."""
import json, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


class Robot:
    def __init__(self, program, *more):
        self.p = subprocess.Popen([program, '--robot', *more], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def say(self, *orders):
        for order in orders:
            self.p.stdin.write(order + '\n'); self.p.stdin.flush()
            answer = json.loads(self.p.stdout.readline())
            assert answer['ok'], (order, answer)
        return answer

    def state(self): return self.say('state')

    def end(self): self.say('quit'); self.p.wait(10)


def song(r, number):
    """Loads a song from the list of all tracks."""
    r.say('tap browse', 'wait 300', 'touch down 45 125', 'touch up 45 125', 'wait 100')
    many = r.state()['list']['many']
    for _ in range(many):
        if r.state()['list']['song']['id'] == number: break
        r.say('turn 1')
    r.say('wait 500', 'tap knob', 'wait 700')
    assert r.state()['deck']['track']['id'] == number


def to_beat(r, beat):
    for _ in range(12):
        gone = beat - r.state()['deck']['beat']
        if abs(gone) < .02: return
        r.say(f'jump {max(-64, min(64, round(gone * 32) / 32 or 1 / 32))}', 'wait 150')
    raise RuntimeError(f"beat {beat} was not reached: {r.state()['deck']}")


def touch(r, text):
    """A finger on a word that is on the screen."""
    x, y, w, h = next(said['at'] for said in r.state()['said'] if said['text'] == text)
    r.say(f'finger {x + w / 2} {y + h / 2}', 'wait 50')


def main(program, stick, reference, out):
    out.mkdir(parents=True, exist_ok=True)

    def start():
        r = Robot(program, '--stick', stick); r.say('wait 500'); song(r, 17); to_beat(r, 126); return r

    def photo(r, name): r.say('wait 700', f'picture {out / (name + ".png")}'); names.append(name)

    def wave():
        r = start(); photo(r, 'wave')
        r.say('turn -5'); photo(r, 'wave-far')
        r.say('turn 9'); photo(r, 'wave-near')
        r.say('turn -5', 'tap slip', 'tap key-lock', 'tempo 1.1'); photo(r, 'wave-switches')
        r.say('tap slip', 'tap key-lock', 'tempo 0')
        touch(r, 'jump'); photo(r, 'jumps'); touch(r, 'jump')
        r.say('down knob', 'wait 700', 'up knob', 'turn 1'); photo(r, 'grid')
        touch(r, 'Reset'); r.say('finger 300 30', 'wait 50'); photo(r, 'details'); r.say('finger 300 30', 'wait 50')
        touch(r, 'loop'); r.say('tap loop-in', 'wait 300'); photo(r, 'loop-in')
        r.say('tap play', 'wait 300', 'tap play', 'wait 200'); to_beat(r, 128)
        r.say('tap four', 'wait 300'); photo(r, 'loop'); r.end()

    def lists():
        r = start(); r.say('tap browse'); photo(r, 'browse')
        r.say('turn 4 3'); photo(r, 'browse-moved')
        touch(r, 'Preview'); photo(r, 'browse-preview')
        touch(r, 'Info'); photo(r, 'browse-preview-wide')
        touch(r, 'Preview'); photo(r, 'browse-wide')
        touch(r, 'Info')
        for kind in ['Artist', 'BPM', 'Key', 'Playlist', 'Matching', 'History', 'Added']:
            x, y, w, h = next(said['at'] for said in r.state()['said'] if said['text'] == kind and said['at'][0] < 90)
            r.say(f'finger {x + w / 2} {y + h / 2}'); photo(r, f'list-{kind.lower()}')
        r.say('finger 45 407', 'wait 100', 'turn 1', 'wait 400', 'tap knob'); photo(r, 'list-playlist-open')
        r.say('tap search'); photo(r, 'search-empty')
        for c in 'LATE':
            x, y, w, h = next(said['at'] for said in r.state()['said'] if said['text'] == c)
            r.say(f'finger {x + w / 2} {y + h / 2}')
        photo(r, 'search')
        r.say('tap browse', 'finger 45 125', 'turn 1', 'tap waveform', 'tap play', 'tap browse', 'wait 200', 'down knob', 'wait 500', 'up knob')
        photo(r, 'question'); r.end()

    def two():
        r = start(); r.say('other 2 30 138 12B paused', 'tap play', 'wait 1500', 'tap play', 'wait 300'); photo(r, 'two-master'); r.end()

    names = []
    with ThreadPoolExecutor(3) as pool:
        for one in [pool.submit(part) for part in (wave, lists, two)]: one.result()
    page = ['<!doctype html><meta charset="utf-8"><title>The prototype and the program</title><style>body{background:#444;color:#fff;font:16px sans-serif}img{width:100%;display:block;margin:4px 0 24px}</style>']
    for name in sorted(names):
        old, new = reference / f'{name}.png', out / f'{name}.png'
        page.append(f'<h2>{name}</h2>the prototype<img src="{old.resolve().as_uri()}">the program<img src="{new.name}">')
    print(f'{len(names)} states: {out}/index.html')
    (out / 'index.html').write_text('\n'.join(page))


if __name__ == '__main__': main(sys.argv[1], sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4]))
