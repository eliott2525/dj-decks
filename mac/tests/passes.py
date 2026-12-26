"""The two passes of the analysis in the real program, with the real AI model and without a window.

It chooses folders in the middle of the AI pass, plays and corrects songs that wait for it, stops both passes, and kills
the program in both. DECKS_MODEL is the file of the model. The songs are made here.
"""
import array
from collections import Counter
import json
import math
import os
from pathlib import Path
import random
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import wave

APP = Path(__file__).resolve().parents[1]
PROGRAM = os.getenv('DECKS_PROGRAM', APP / 'target/debug/decks-prep')
MODEL = os.getenv('DECKS_MODEL')
RATE = 44100
LONG = 240


def song(folder, number, seconds=20):
    """Drums and a bass, at another tempo for each number."""
    bpm, chance = 118 + number * 1.5, random.Random(number)
    beat = round(RATE * 60 / bpm)
    kick = [.6 * math.exp(-i / 2500) * math.sin(350 * (1 - math.exp(-i / 900)) * .16) for i in range(6000)]
    snare = [.35 * math.exp(-i / 1800) * chance.uniform(-1, 1) for i in range(5000)]
    hat = [.15 * math.exp(-i / 400) * chance.uniform(-1, 1) for i in range(1500)]
    part = [0.0] * (16 * beat)
    for n in range(16):
        for sound, at in [(kick, 0), (hat, beat // 2)] + [(snare, 0)] * (n % 4 in (1, 3)) + [(snare, beat // 4)] * (n == 15):
            for i, value in enumerate(sound):
                if n * beat + at + i < len(part):
                    part[n * beat + at + i] += value
        note = 55 * 2 ** ([0, 0, 3, 5][n // 4] / 12) * (2 if n % 4 == 3 else 1)
        for i in range(0, beat - 200):
            part[n * beat + i] += .2 * math.sin(2 * math.pi * note * i / RATE)
    data = array.array('h', (round(max(-1, min(1, x)) * 30000) for x in part)).tobytes()
    size = round(seconds * RATE) * 2
    folder.mkdir(exist_ok=True)
    with wave.open(str(folder / f'{number:02}.wav'), 'wb') as out:
        out.setparams((1, 2, RATE, 0, 'NONE', ''))
        out.writeframes((data * math.ceil(size / len(data)))[:size])


class Program:
    started = []

    def __init__(self, root, model=MODEL):
        self.root, self.replies, self.events, self.number = root, {}, [], 0
        self.news = threading.Condition()
        self.child = subprocess.Popen([PROGRAM, '--test-fixture', root, *[model] * bool(model)], text=True,
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.started.append(self.child)
        self.reader = threading.Thread(target=self.read)
        self.reader.start()

    def read(self):
        for line in self.child.stdout:
            message = json.loads(line)
            with self.news:
                if 'number' in message:
                    self.replies[message['number']] = message
                else:
                    self.events.append(message)
                self.news.notify_all()

    def send(self, op, **args):
        self.number += 1
        self.child.stdin.write(json.dumps({'session': 1, 'number': self.number, 'op': op, 'args': args}) + '\n')
        self.child.stdin.flush()
        return self.number

    def answer(self, number, timeout=LONG):
        with self.news:
            assert self.news.wait_for(lambda: number in self.replies, timeout), f'no answer to request {number}'
            reply = self.replies.pop(number)
        assert 'error' not in reply, reply['error']
        return reply['result']

    def ask(self, op, **args):
        return self.answer(self.send(op, **args))

    def until(self, ready, timeout=LONG):
        """Waits until the events, all of them so far, satisfy this."""
        with self.news:
            assert self.news.wait_for(lambda: ready(self.events), timeout), self.events[-5:]

    def songs(self, start=0):
        return [event['song']['id'] for event in self.events[start:] if 'song' in event]

    def tracks(self):
        return {t['title']: t for t in self.ask('list')['tracks']}

    def heard(self):
        """The songs that the model has finished, in their order."""
        return [e['song']['id'] for e in self.events if 'song' in e and e['song']['waiting'] is None]

    def listens(self):
        said = [e['listening'] for e in self.events if 'listening' in e]
        assert not any(one['error'] or one['warnings'] for one in said), said
        return bool(said) and said[-1]['on']

    def rows(self, sql):
        with sqlite3.connect(f'file:{self.root}/catalog/library.sqlite?mode=ro', uri=True, timeout=10) as db:
            return db.execute(sql).fetchall()

    def quit(self):
        start = time.monotonic()
        self.ask('drain')
        self.child.stdin.close()
        assert self.child.wait(10) == 0
        self.reader.join()
        assert not self.rows('SELECT * FROM begun'), 'the next start would count a death'
        return time.monotonic() - start

    def kill(self):
        self.child.kill()
        self.child.wait()
        self.reader.join()


def check_ready(tracks):
    """Usable, and nothing to check for the owner because of the beats."""
    for t in tracks:
        assert t['grid'] and t['key'], t
        if t['waiting']:
            assert t['waiting'] == 'model' and not any('beat' in issue for issue in t['issues']), t


def in_between(root):
    """A folder, a deck and a correction in the middle of the AI pass."""
    source = root / 'source'
    for n in range(6):
        # The model needs time for the last one, so a deck can play it before.
        song(source, n, 120 if n == 5 else 20)
    p = Program(root)
    assert p.ask('list')['tracks'] == [] and p.ask('continue') == {'stopped': False, 'warnings': []}
    assert not p.events, p.events
    start, most = time.monotonic(), 0
    number = p.send('choose')
    while number not in p.replies:
        try:
            most = max(most, p.rows('SELECT count(*) FROM begun')[0][0])
        except sqlite3.OperationalError:
            pass  # The library is just being made.
        time.sleep(.005)
    answer = p.answer(number)
    look = answer.pop('look')
    assert answer == {'stopped': False, 'warnings': []} and (look['new'], look['troubles']) == (6, []), (answer, look)
    quick = time.monotonic() - start
    before = [e for e in p.events if 'listening' not in e]
    assert len(p.songs()) == 6 and all(e['song']['waiting'] == 'model' for e in before if 'song' in e)
    tracks = p.tracks()
    check_ready(tracks.values())
    assert all(p.ask('wave', id=t['id']) for t in tracks.values())
    assert most > 1, 'several songs at once'

    # The last one goes on a deck, plays and loops, while the model listens to the first.
    p.until(lambda _: p.listens())
    last, corrected = tracks['05'], tracks['04']
    p.ask('mixOpen')
    assert p.ask('mixLoad', deck=0, id=last['id']) is True
    grid = {'first': round(corrected['grid']['first'], 3), 'bpm': 99.5, 'bar': True}
    p.ask('edit', id=corrected['id'], field='grid', value=grid)
    p.ask('mixPress', deck=0, press='play', age=0)
    deck = lambda: p.ask('mixState')['decks'][0]
    while deck()['position'] < 1:
        time.sleep(.02)
    p.ask('mixPress', deck=0, press='loop', value=4, age=0)
    time.sleep(.2)
    old, places = deck(), []
    assert old['loop'] and old['grid'] == last['grid'], old
    while (now := deck())['grid'] == old['grid']:
        assert p.listens(), 'the beats of the model never reached the deck'
        places.append((time.monotonic(), now['position']))
        time.sleep(.01)
    for _ in range(30):
        places.append((time.monotonic(), deck()['position']))
        time.sleep(.01)
    for what in ['loop', 'cue', 'state', 'tempo', 'missing']:
        assert deck()[what] == old[what], (what, old, deck())
    length = old['loop']['end'] - old['loop']['start']
    off = [(b - a - (t - s) + length / 2) % length - length / 2 for (s, a), (t, b) in zip(places, places[1:])]
    assert max(map(abs, off)) < .05, max(map(abs, off))
    assert p.heard()[:2].count(last['id']) == 1, 'the song on a deck comes next'
    print(f'Six songs ready in {quick:.1f} s, up to {most} at once. The deck got better beats '
          f'({old["grid"]} to {now["grid"]}) in a loop, and its place was never more than {1000 * max(map(abs, off)):.0f} ms off')

    # A new folder. The deck still plays, so only two songs at once. They are long enough to see how many there are.
    for n in range(10, 16):
        song(source, n, 60)
    done, events, most = p.heard(), len(p.events), 0
    start = time.monotonic()
    number = p.send('choose')
    while number not in p.replies:
        most = max(most, p.rows('SELECT count(*) FROM begun')[0][0])
        time.sleep(.005)
    assert p.answer(number)['stopped'] is False
    quick = time.monotonic() - start
    assert most == 2, f'{most} songs at once beside the music'
    tracks = p.tracks()
    check_ready(tracks.values())
    waits = [t for t in tracks.values() if t['waiting']]
    assert len(tracks) == 12 and len(waits) >= 9, 'the new songs never waited for the model'
    p.until(lambda _: p.listens())
    p.ask('mixPress', deck=0, press='play', age=0)
    p.until(lambda _: not p.listens())
    assert Counter(p.heard()) == Counter(t['id'] for t in tracks.values()), 'each song once'
    assert p.heard()[:len(done)] == done
    tracks = p.tracks()
    assert not any(t['waiting'] for t in tracks.values())
    assert tracks['04']['grid'] == grid and tracks['04']['gridEdited']
    versions = p.rows("SELECT version, count(*) FROM answers WHERE name = 'beats' GROUP BY version")
    assert versions == [(1000001, 12)], versions
    p.ask('mixClose')
    p.quit()
    print(f'A folder in the middle: six new songs ready in {quick:.1f} s beside a playing deck, {most} at once. '
          'The model heard each song once, and the correction stayed')


def stops_and_kills(root):
    for n in range(20, 32):
        song(root / 'source', n)
    answers = 'SELECT id, name, version, bpm, first, bar, tonic FROM answers ORDER BY id, name'
    p = Program(root)
    number = p.send('choose')
    p.until(lambda _: len(p.songs()) >= 2)
    p.kill()
    saved = p.rows(answers)
    assert 2 * 3 <= len(saved) < 12 * 3 and {row[2] for row in saved} == {1}, saved

    # The next start goes on by itself, and is stopped in the first pass.
    p = Program(root)
    known = sum(t['waiting'] == 'model' for t in p.tracks().values())
    assert len(p.tracks()) == 12 and 2 <= known < 12
    number = p.send('continue')
    p.until(lambda _: len(p.songs()) >= 1)
    p.ask('cancel')
    assert p.answer(number)['stopped'] is True
    # The news about the last songs waits behind the library, and this answer doesn't. The list comes after all of it.
    p.tracks()
    count = len(p.events)
    time.sleep(.5)
    assert len(p.events) == count and not p.listens()
    assert set(saved) <= set(p.rows(answers)), 'nothing is made twice'
    assert p.ask('continue')['stopped'] is False
    check_ready(p.tracks().values())
    assert len(p.songs()) == 12 - known, 'only the ones that were missing'

    # Stopped in the AI pass, and killed there.
    p.until(lambda _: len(p.heard()) >= 1)
    # A cancel that was meant for an export comes too late or too early. It stops nothing.
    p.ask('cancel', export=True)
    count = len(p.heard())
    p.until(lambda _: len(p.heard()) > count)
    assert p.listens()
    start = time.monotonic()
    p.ask('cancel')
    p.until(lambda _: not p.listens())
    stopped = time.monotonic() - start
    count = len(p.events)
    time.sleep(.5)
    assert len(p.events) == count
    assert p.ask('continue')['stopped'] is False
    p.until(lambda _: p.listens() and len(p.heard()) >= 3)
    p.kill()
    model = 'SELECT id, bpm, first, bar FROM answers WHERE version > 1 ORDER BY id'
    heard = p.rows(model)
    assert 3 <= len(heard) <= 4
    p = Program(root)
    assert sum(t['waiting'] == 'model' for t in p.tracks().values()) == 12 - len(heard)
    assert p.ask('continue')['stopped'] is False
    p.until(lambda _: p.heard())
    quit_after = p.quit()
    p = Program(root)
    p.ask('continue')
    p.until(lambda events: events and 'listening' in events[-1] and not p.listens())
    assert len(p.rows(model)) == 12 and set(heard) <= set(p.rows(model))
    assert not any(t['waiting'] for t in p.tracks().values())
    p.quit()
    print(f'Killed and stopped in both passes. Nothing was lost or made twice. '
          f'A stop in the AI pass took {stopped:.1f} s and quitting {quit_after:.1f} s')


if __name__ == '__main__':
    assert MODEL, 'DECKS_MODEL is the file of the AI model'
    tests = {test.__name__: test for test in [in_between, stops_and_kills]}
    for name in sys.argv[1:] or tests:
        with tempfile.TemporaryDirectory() as root:
            try:
                tests[name](Path(root))
            finally:
                # A test that fails must say so, and not wait for a program that is still open.
                for child in Program.started:
                    child.kill()
