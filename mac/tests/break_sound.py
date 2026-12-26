"""Attacks on the sound of the real program, over the pipes that the window uses, with pretend sound cards.

Each song has a loudness of its own, so an output tells which one it plays. The hands come from a seed: SEED=7 does other
things. Run `cargo build --locked` first.
"""
import array
import json
import math
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import wave

APP = Path(__file__).resolve().parents[1]
PROGRAM = os.getenv('DECKS_PROGRAM', APP / 'target/debug/decks-prep')
RATE = 44100
SEED = int(os.getenv('SEED', '1'))


def song(path, seconds, loud, bpm=120):
    """A note that starts again on each beat. Its loudest number is `loud`."""
    frames = round(RATE * 60 / bpm)
    beat = array.array('h')
    for i in range(frames):
        n = round(32767 * loud * min(1, i / 60) * math.exp(-6 * i / RATE) * math.cos(2 * math.pi * 110 * i / RATE))
        beat.extend((n, n))
    data = beat.tobytes()
    with wave.open(str(path), 'wb') as out:
        out.setparams((2, 2, RATE, 0, 'NONE', ''))
        for _ in range(math.ceil(seconds * RATE / frames)):
            out.writeframes(data)


# A disk that wakes up: while the file `asleep` holds a number, opening "slow.wav" takes so many milliseconds.
ASLEEP = r"""
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void wait_for(const char *path) {
    size_t n = strlen(path);
    if (n < 9 || strcmp(path + n - 9, "/slow.wav")) return;
    FILE *file = fopen(getenv("DECKS_ASLEEP"), "r");
    int ms = 0;
    if (!file) return;
    if (fscanf(file, "%d", &ms) != 1) ms = 0;
    fclose(file);
    usleep(ms * 1000);
}
#define OPEN(name) int name(const char *path, int flags, ...) { \
    static int (*real)(const char *, int, ...); \
    if (!real) real = dlsym(RTLD_NEXT, #name); \
    va_list more; va_start(more, flags); mode_t mode = va_arg(more, mode_t); va_end(more); \
    wait_for(path); return real(path, flags, mode); }
OPEN(open)
OPEN(open64)
"""


class Program:
    def __init__(self, root):
        self.replies, self.twice, self.number = {}, 0, 0
        self.news = threading.Condition()
        env = dict(os.environ)
        self.asleep = Path(root) / 'asleep'
        if sys.platform == 'linux' and shutil.which('cc'):
            (Path(root) / 'asleep.c').write_text(ASLEEP)
            shim = Path(root) / 'asleep.so'
            subprocess.run(['cc', '-shared', '-fPIC', '-o', shim, Path(root) / 'asleep.c'], check=True)
            env |= {'LD_PRELOAD': str(shim), 'DECKS_ASLEEP': str(self.asleep)}
        self.child = subprocess.Popen([PROGRAM, '--test-fixture', root], text=True, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, env=env)
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.child.stdout:
            message = json.loads(line)
            if 'number' not in message:
                continue
            with self.news:
                self.twice += message['number'] in self.replies
                self.replies[message['number']] = (time.monotonic(), message)
                self.news.notify_all()

    def send(self, op, **args):
        self.number += 1
        self.child.stdin.write(json.dumps({'session': 1, 'number': self.number, 'op': op, 'args': args}) + '\n')
        self.child.stdin.flush()
        return self.number

    def reply(self, number, timeout=60):
        with self.news:
            assert self.news.wait_for(lambda: number in self.replies, timeout), f'no answer to {number}'
            return self.replies[number]

    def ask(self, op, **args):
        answer = self.reply(self.send(op, **args))[1]
        if 'error' in answer:
            raise RuntimeError(answer['error'])
        return answer['result']

    def tries(self, op, **args):
        try:
            return self.ask(op, **args)
        except RuntimeError as why:
            return str(why)

    def deck(self, deck):
        return self.ask('mixState')['decks'][deck]

    def heard(self, seconds=.55, wait=.12):
        """The loudest number on each output. Each beat has the loudest one."""
        time.sleep(wait)
        self.ask('mixTest')
        time.sleep(seconds)
        return self.ask('mixTest')

    def memory(self):
        pages = int(Path(f'/proc/{self.child.pid}/statm').read_text().split()[1])
        return pages * os.sysconf('SC_PAGE_SIZE') / 1e6

    def close(self):
        self.ask('mixClose')
        self.child.stdin.close()
        assert self.child.wait(20) == 0
        self.reader.join()
        assert not self.twice, f'{self.twice} requests got two answers'


def which(level, loud):
    """The song with this loudness. Half of it leaves the mixer, and the limiter and the rate change little."""
    if level < .004:
        return None
    return min(loud, key=lambda name: abs(math.log(loud[name] / 2 / level)))


def load_then_play(p, ids, loud):
    """A song is chosen and Play is pressed right after it, as somebody does who is late. Only that song may start.

    The library reads songs in full that were written just before it saw them. That is why they need so long here."""
    times = []
    for turn, (old, new) in enumerate([('one', 'five'), ('five', 'long'), ('two', 'long'), ('one', 'three')] * 3):
        p.ask('mixLoad', deck=0, id=ids[old])
        time.sleep(.1)
        p.ask('mixTest')
        # The last four choose a wrong row first (b7 in break_songs.rs).
        slip = 'two' if new == 'three' else 'three'
        wrong = p.send('mixLoad', deck=0, id=ids[slip]) if turn > 7 else None
        sent = time.monotonic()
        load = p.send('mixLoad', deck=0, id=ids[new])
        # The first ones at once, the others after 30 ms: the fastest hand on two keys.
        time.sleep(.03 * (3 < turn < 8))
        play = p.send('mixPress', deck=0, press='play')
        there, answer = p.reply(load)
        times.append((there - sent) * 1000)
        p.reply(play)
        assert answer.get('result') is True, f'turn {turn}: {answer}'
        assert wrong is None or p.reply(wrong)[1].get('result') is False, f'turn {turn}: the wrong row came too'
        name, on = which(p.heard()[0], loud), p.deck(0)
        assert (name, on['id'], on['state']) == (new, ids[new], 'playing'), f'turn {turn}: {old}, {new}, {name}, {on}'
        p.ask('mixPress', deck=0, press='play')
        time.sleep(.15)
    print(f'load, then Play: the file is open after {statistics.median(times):.0f} ms, {max(times):.0f} at most,',
          f'and {len(times)} of {len(times)} times the new song starts, 4 of them after a wrong row')


def a_disk_that_sleeps(p, ids, loud):
    """One song is on a disk that has to wake up. Deck B plays all the time and must not notice it."""
    # The songs are some seconds old by now. The library trusts them after another look, and only the deck opens the file.
    p.ask('resume')
    before = p.ask('mixState')
    p.ask('mixListen', to='separate')
    for control, value in [('cue', 1), ('phones', 1), ('fader', 0)]:
        p.ask('mixTurn', control=control, deck=1, value=value)
    p.ask('mixLoad', deck=1, id=ids['two'])
    p.ask('mixPress', deck=1, press='play')
    late, told = p.ask('mixState')['late'], {}

    def case(name, wake, hands, expected):
        """Hands are (seconds after the one before, request, song). Gives what the room hears when all is answered."""
        p.ask('mixLoad', deck=0, id=ids['one'])
        p.asleep.write_text(str(wake))
        asked, waits = [], []
        for pause, op, song in hands:
            time.sleep(pause)
            args = {'id': ids[song]} if song else {'press': 'play'}
            asked.append(p.send(op, deck=0, **args))
            # A knob in between. It must not wait for the disk.
            start = time.monotonic()
            p.ask('mixTurn', control='low', deck=1, value=0)
            waits.append((time.monotonic() - start) * 1000)
        time.sleep(.15)
        soon = which(p.heard()[0], loud)
        for number in asked:
            p.reply(number)
        levels = p.heard()
        got = soon, which(levels[0], loud)
        assert which(levels[2], loud) == 'two', f'{name}: deck B has {levels}'
        assert max(waits) < 100, f'{name}: a knob waits {max(waits):.0f} ms'
        assert got == expected, f'{name}: {got} is heard, not {expected}'
        told[name] = 'right'
        if p.deck(0)['state'] == 'playing':
            p.ask('mixPress', deck=0, press='play')
        p.asleep.unlink()
        time.sleep(.1)

    # What the room hears in the second after the last hand, and when the disk is awake.
    case('Play, and the disk needs 0.6 s', 600, [(0, 'mixLoad', 'slow'), (.1, 'mixPress', None)], ('slow', 'slow'))
    case('Play again after 1.3 s (b8)', 1700,
         [(0, 'mixLoad', 'slow'), (.1, 'mixPress', None), (1.3, 'mixPress', None)], ('slow', 'slow'))
    case('a sleeping wrong row, then the right one and Play (b9)', 1500,
         [(0, 'mixLoad', 'slow'), (.2, 'mixLoad', 'five'), (.4, 'mixPress', None)], ('five', 'five'))
    print(f'a disk that sleeps: {told}. {p.ask("mixState")["late"] - late} late blocks')
    p.ask('mixPress', deck=1, press='play')
    p.ask('mixListen', to=before['listen'])
    for control in ['cue', 'fader']:
        p.ask('mixTurn', control=control, deck=1, value=float(before['controls'][control][1]))


def rows_from_a_sleeping_disk(p, ids, loud, dice, rounds=3):
    """Two or three rows in a row on both decks, some from a disk that wakes up, and Play once behind each of them."""
    p.ask('mixListen', to='separate')
    before = p.ask('mixState')['controls']
    for control, value in [('cue', 1), ('phones', 1), ('fader', 0)]:
        p.ask('mixTurn', control=control, deck=1, value=value)
    others = [name for name in loud if name not in ('slow', 'one', 'long')]
    # Both decks were paused just now, and their sound still falls.
    time.sleep(.1)
    told = {'starts': 0, 'too late to start': 0}
    for turn in range(rounds):
        for deck in range(2):
            p.ask('mixLoad', deck=deck, id=ids['one'])
        wake = dice.choice([300, 700, 1500])
        p.asleep.write_text(str(wake))
        p.ask('mixTest')
        # What each deck gets, and when: some rows, and then Play.
        hands = []
        for deck in range(2):
            rows = [dice.choice(['slow', *others]) for _ in range(dice.randrange(1, 3))] + [dice.choice(['slow', *others])]
            if turn % 2 == deck:
                rows[0] = 'slow'
            at = 0
            for row in rows:
                at += dice.choice([.002, .03, .1])
                hands.append((at, deck, row))
            hands.append((at + dice.choice([.002, .05, .1]), deck, None))
        loads, start, newest = [], time.monotonic(), {}
        for at, deck, row in sorted(hands):
            time.sleep(max(0, start + at - time.monotonic()))
            if row:
                loads.append(p.send('mixLoad', deck=deck, id=ids[row]))
                newest[deck] = row
            else:
                levels = p.ask('mixTest')
                assert not any(levels[2 * deck:2 * deck + 2]), \
                    f'turn {turn}, deck {deck}, the disk needs {wake} ms: {levels} before Play. {hands}'
                p.ask('mixPress', deck=deck, press='play')
        for number in loads:
            p.reply(number)
        levels = p.heard()
        for deck in range(2):
            starts = newest[deck] != 'slow' or wake < 1000
            told['starts' if starts else 'too late to start'] += 1
            name, on = which(levels[2 * deck], loud), p.deck(deck)
            assert name == (newest[deck] if starts else None) and on['id'] == ids[newest[deck]], \
                f'turn {turn}, deck {deck}, the disk needs {wake} ms: {name} is heard, {on["id"]} is there. {hands}'
            # A deck that waits takes a hand at once.
            p.ask('mixPress', deck=deck, press='play')
            now = which(p.heard(.3)[2 * deck], loud)
            assert now == (None if starts else newest[deck]), f'turn {turn}, deck {deck}, Play again: {now}. {hands}'
            if not starts:
                p.ask('mixPress', deck=deck, press='play')
        p.asleep.unlink()
        time.sleep(.1)
    for control in ['cue', 'fader']:
        p.ask('mixTurn', control=control, deck=1, value=float(before[control][1]))
    p.ask('mixListen', to='room')
    print(f'rows from a sleeping disk, on both decks: {rounds} rounds, {told}')


def files_that_change(p, source, ids, loud):
    """Deleted, renamed, replaced and written over, before and while a deck opens them."""
    p.ask('mixLoad', deck=0, id=ids['one'])
    spare = source.parent / 'spare.wav'
    victim = source / 'four.wav'
    shutil.copy(victim, spare)
    said = {}
    for how in ['deleted', 'another song', 'written over']:
        if how == 'deleted':
            victim.unlink()
        elif how == 'another song':
            other = source.parent / 'other.wav'
            song(other, 30, .7)
            other.rename(victim)
        else:
            with open(victim, 'r+b') as file:
                file.seek(5000)
                file.write(b'\1\2' * 50000)
        said[how] = p.tries('mixLoad', deck=0, id=ids['four'])
        assert isinstance(said[how], str), f'{how}: the deck took it'
        assert p.deck(0)['id'] == ids['one'], how
        victim.unlink(missing_ok=True)
        shutil.copy(spare, victim)
    p.ask('resume')
    # While it is read: the end of a long one is gone, and the deck must say so.
    path = source / 'long.wav'
    whole = path.stat().st_size
    p.ask('mixLoad', deck=0, id=ids['long'])
    os.truncate(path, whole // 2)
    time.sleep(.8)
    on = p.deck(0)
    print(f'files that change: {said}. Cut while it loads: {on["decoded"]:.0f} of {on["seconds"]:.0f} s,',
          f'damaged {on["damaged"]}')
    p.ask('mixPress', deck=0, press='play')
    assert which(p.heard()[0], loud) == 'long'
    p.ask('mixPress', deck=0, press='play')
    time.sleep(.1)
    path.unlink()
    song(path, 600, loud['long'])
    p.ask('resume')


def cables(p, ids, dice):
    """Deck B is loud and cued, and its fader is closed. Deck A stands still. Plugs come and go at the pace of a hand."""
    p.ask('mixLoad', deck=0, id=ids['one'])
    p.ask('mixLoad', deck=1, id=ids['five'])
    p.ask('mixTurn', control='cue', deck=1, value=1)
    p.ask('mixTurn', control='phones', value=1)
    # The room has heard deck A until now. From here on, only what comes next counts.
    p.ask('mixTest')
    looks = heard = 0
    for step in range(70):
        what = dice.randrange(8)
        if dice.random() < .3:
            p.tries('mixHear', id=ids['long'])
        if what < 2:
            p.ask('mixTest', device=dice.choice(['ears', 'speakers', 'interface']), plugged=dice.random() < .6)
        elif what == 2:
            p.ask('mixTest', device='ears', rate=dice.choice([44100, 48000]))
        elif what < 5:
            p.tries('mixOutput', id=dice.choice(['', 'ears', 'speakers', 'interface', 'call']))
        elif what == 5:
            p.tries('mixListen', to=dice.choice(['separate', 'room', 'phones']))
        elif what == 6:
            p.tries('mixOutput', id='interface')
            p.tries('mixListen', to='separate')
        state = p.ask('mixState')
        if state['output'] and state['decks'][1]['state'] != 'playing':
            p.tries('mixPress', deck=1, press='play')
        # Nobody has said yes, so outputs 1 and 2 have nothing at all.
        assert state['listen'] in ('room', 'separate')
        time.sleep(dice.random() * .1)
        levels = p.ask('mixTest')
        assert levels[:2] == [0, 0], f'step {step}: the cued deck is on outputs 1 and 2: {levels}'
        looks += 1
        heard += levels[2] > .1
    for device in ['ears', 'speakers', 'interface']:
        p.ask('mixTest', device=device, plugged=True)
    p.ask('mixTest', device='ears', rate=44100)
    p.ask('mixOutput', id='interface')
    p.ask('mixListen', to='separate')
    p.tries('mixPress', deck=1, press='play')
    levels = p.heard()
    if levels[2] < .1:
        p.ask('mixPress', deck=1, press='play')
        levels = p.heard()
    assert levels[:2] == [0, 0] and levels[2] > .1, levels
    print(f'cables: {looks} looks at 1 and 2 and never a number, {heard} of them with the headphones mix on 3 and 4')


def down_the_list(p, ids, loud, dice):
    """Deck A plays into the room, and somebody holds the arrow key: 30 songs of the list in a second."""
    quiet(p)
    p.ask('mixOutput', id='interface')
    p.ask('mixListen', to='separate')
    p.ask('mixTurn', control='phones', value=1)
    p.ask('mixLoad', deck=0, id=ids['one'])
    p.ask('mixPress', deck=0, press='play')
    late = p.ask('mixState')['late']
    names, waits, sizes = list(loud), [], []
    for turn in range(6):
        asked = []
        for _ in range(20):
            name = dice.choice(names)
            asked.append((time.monotonic(), p.send('mixHear', id=ids[name], start=dice.choice([None, 0, 20.5]))))
            time.sleep(.03)
        sent, number = asked[-1]
        there, answer = p.reply(number)
        assert answer.get('result') is True, answer
        waits.append((there - sent) * 1000)
        for _, number in asked:
            p.reply(number)
        levels = p.heard()
        assert which(levels[0], loud) == 'one', f'turn {turn}: the room has {levels}'
        assert which(levels[2], loud) == name, f'turn {turn}: the headphones have {levels}, and not {name}'
        assert p.ask('mixState')['hear']['id'] == ids[name]
        sizes.append(round(p.memory()))
        if turn % 2:
            p.ask('mixHush')
            levels = p.heard()
            assert which(levels[0], loud) == 'one' and levels[2] == 0, f'turn {turn}, after the end: {levels}'
    print(f'down the list: 120 songs, the last one opened after {statistics.median(waits):.0f} ms, {max(waits):.0f} at most.',
          f'{p.ask("mixState")["late"] - late} late blocks. Memory {sizes} MB')
    p.ask('mixHush')


def beside_two_decks(p, ids, loud, dice, rounds=10):
    """Both decks play, a loud song of the list is in the headphones, and echo, reverb and filter go on and off while the
    next song comes onto a deck. With both faders closed, and then with the main volume at 0, outputs 1 and 2 have not one
    number. With all of it open, the songs of the decks are far quieter than the one in the headphones."""
    both = {'echo': 0, 'reverb': 0, 'filter': 0, 'cue': 1}
    ends = {'main': 1, 'phones': 1, 'echoAmount': .5, 'reverbAmount': .5, 'reverbLength': .5, 'echoBeats': .5}

    def turn(control, value, deck=0):
        p.ask('mixTurn', control=control, deck=deck, value=value)

    def fresh(faders, main):
        """A new card, so that nothing rings from before, and both decks play."""
        quiet(p)
        for control, value in [*both.items(), ('fader', faders)]:
            turn(control, value, 0)
            turn(control, value, 1)
        for control, value in {**ends, 'main': main}.items():
            turn(control, value)
        p.ask('mixOutput', id='speakers')
        p.ask('mixOutput', id='interface')
        p.ask('mixListen', to='separate')
        for deck, name in enumerate(['one', 'two']):
            p.ask('mixLoad', deck=deck, id=ids[name])
            p.ask('mixPress', deck=deck, press='play')
        assert p.ask('mixHear', id=ids['long'], start=5) is True
        time.sleep(.2)
        p.ask('mixTest')

    told, turns = {}, 0
    for phase, faders, main in [('faders closed', 0, 1), ('main at 0', 1, 0), ('all open', 1, 1)]:
        fresh(faders, main)
        most, least = 0, 1
        for number in range(rounds):
            deck, name = number % 2, dice.choice(['one', 'two'])
            p.ask('mixPress', deck=deck, press='play')
            time.sleep(.05)
            hands = ['load'] + dice.choices([*ends][2:] + ['echo', 'reverb', 'filter'], k=9)
            dice.shuffle(hands)
            hands.insert(dice.randrange(hands.index('load') + 1, len(hands) + 1), 'play')
            if number % 3 == 2:
                hands.insert(dice.randrange(len(hands)), 'hear')
            asked = []
            for what in hands:
                value = dice.random()
                if what == 'load':
                    asked.append(p.send('mixLoad', deck=deck, id=ids[name]))
                elif what == 'play':
                    p.send('mixPress', deck=deck, press='play')
                elif what == 'hear':
                    asked.append(p.send('mixHear', id=ids['long'], start=value * 300))
                else:
                    value = {'echo': round(value), 'reverb': round(value), 'filter': value * 2 - 1}.get(what, value)
                    p.send('mixTurn', control=what, deck=dice.randrange(2), value=value)
                    turns += 1
                time.sleep(dice.choice([0, .002, .02]))
            where = f'{phase}, round {number}, {hands}'
            for answer in [p.reply(number)[1] for number in asked]:
                assert answer.get('result') is True, f'{where}: {answer}'
            # First what was heard under the hands, and then a whole beat after them.
            under = p.ask('mixTest')
            if phase == 'all open':
                # An effect can take the whole note away. Without them the room must have the two decks.
                for control in ['echo', 'reverb', 'filter']:
                    turn(control, 0, 0)
                    turn(control, 0, 1)
            levels = p.heard(wait=.1)
            state = p.ask('mixState')
            on = state['decks'][deck]
            assert (on['id'], on['state']) == (ids[name], 'playing'), f'{where}: {on}'
            assert state['decks'][1 - deck]['state'] == 'playing' and state['hear']['id'] == ids['long'], where
            if phase == 'all open':
                assert levels[0] > .01, f'{where}: the room is silent: {levels}'
            else:
                assert under[:2] == levels[:2] == [0, 0], f'{where}: the headphones are on 1 and 2: {under}, {levels}'
            most = max(most, *under[:2])
            most, least = max(most, *levels[:2]), min(least, *levels[2:])
        told[phase] = round(most, 3), round(least, 3)
    # The loudest that the decks were with their echoes, and the song in the headphones all the time.
    assert told['all open'][0] < .3 < min(least for _, least in told.values()), told

    # Two outputs are shared with the room. No song of the list gets in, and with the word of the owner this sees the cue.
    fresh(0, 1)
    p.ask('mixOutput', id='ears')
    why = p.tries('mixHear', id=ids['long'])
    assert isinstance(why, str) and '3 and 4' in why, why
    for deck in range(2):
        if p.deck(deck)['state'] != 'playing':
            p.ask('mixPress', deck=deck, press='play')
    p.ask('mixTest')
    levels = p.heard()
    assert not any(levels), f'the headphones are on the output of the room: {levels}'
    p.ask('mixListen', to='phones', alone=p.ask('mixState')['output']['opened'])
    seen = p.heard()[:2]
    assert min(seen) > .01, f'this would not see the headphones on 1 and 2: {seen}'
    p.ask('mixListen', to='room')
    p.ask('mixOutput', id='interface')
    for control, value in {**both, 'cue': 0}.items():
        turn(control, value, 0)
        turn(control, value, 1)
    for control, value in ends.items():
        turn(control, value)
    turn('fader', 1, 0)
    turn('fader', 0, 1)
    print(f'a song in the headphones beside two decks: {3 * rounds} loads, {turns} turns of the effects. The most on 1 and 2,',
          f'and the least on 3 and 4: {told}')


def hurry(p, ids, dice):
    """As fast as the pipe takes it, also things that no window sends."""
    odd = [None, 'x', -1, 7, 1e300, [], {}, True, .5]
    songs = list(ids.values()) + ['', 'nothing', '0' * 64]
    controls = ['low', 'mid', 'high', 'gain', 'cue', 'blend', 'filter', 'echo', 'reverb', 'x']
    first = p.number + 1
    for place in range(2000):
        deck = dice.choice([0, 0, 0, 1, 1, 1, dice.choice(odd)])
        what = dice.randrange(12)
        if what < 5:
            press = dice.choice(['play', 'cueDown', 'cueUp', 'bend', 'tempo', 'keyLock', 'quantize', 'loop', 'loopHalve',
                                 'loopDouble', 'loopExit', 'jump', 'seek', 'nothing'])
            value = dice.choice([dice.random(), 4, -1, dice.choice(odd)])
            p.send('mixPress', deck=deck, press=press, value=value, age=dice.choice([0, 5, 1e9, -3, 'x']))
        elif what < 8:
            p.send('mixTurn', control=dice.choice(controls), deck=deck, value=dice.choice([dice.random(), dice.choice(odd)]))
        elif what == 8 and place % 2:
            p.send(dice.choice(['mixHear', 'mixHear', 'mixHush']), id=dice.choice(songs), start=dice.choice(odd))
        elif what == 8:
            p.send('mixLoad', deck=deck, id=dice.choice(songs))
        elif what == 9:
            p.send(dice.choice(['mixState', 'mixOutputs', 'mixOpen', 'mixRest', 'mixNothing', 'mix']))
        elif what == 10:
            p.send('mixListen', to=dice.choice(['room', 'phones', 'separate', 'x', 3]), alone=dice.choice(odd))
        else:
            p.send('mixOutput', id=dice.choice(['', 'ears', 'interface', 'nobody', 5]))
    start = time.monotonic()
    for number in range(first, p.number + 1):
        p.reply(number)
    p.ask('mixOpen')
    state = p.ask('mixState')
    print(f'hurry: {p.number + 1 - first} requests, and the last answer {time.monotonic() - start:.1f} s after the last',
          f'one. {state["late"]} late blocks of {state["blocks"]}')


def quiet(p):
    """Both decks stand still, with nothing held."""
    p.ask('mixOpen')
    if not p.ask('mixState')['output']:
        p.ask('mixOutput', id='interface')
    for deck in range(2):
        for press, value in [('cueUp', None), ('bend', 0), ('loopExit', None)]:
            p.tries('mixPress', deck=deck, press=press, value=value)
        on = p.deck(deck)
        if on and on['busy']:
            p.tries('mixPress', deck=deck, press='play')
        time.sleep(.12)
        on = p.deck(deck)
        assert not on or on['state'] == 'paused', on


def nervous(p, ids, dice, job=None):
    """Hands on both decks while the program does something big. Gives how long it takes until a load has an answer, in ms.
    The decks play, so each load is refused, and it goes the same way as one that isn't."""
    loads, place, start = [], 0, time.monotonic()
    while time.monotonic() < start + 12 and (place < 100 or job is not None and job not in p.replies):
        if place % 25 == 5:
            loads.append((time.monotonic(), p.send('mixLoad', deck=0, id=ids['two'])))
        if place % 20 == 0:
            p.send('mixPress', deck=1, press=dice.choice(['jump', 'loop', 'loopExit']), value=1)
        p.send('mixPress', deck=0, press=dice.choice(['bend', 'tempo']), value=dice.random() * .05)
        p.send('mixTurn', control='low', deck=place % 2, value=dice.random() - .5)
        if place % 6 == 0:
            p.send('mixState')
        place += 1
        time.sleep(.01)
    return sorted((p.reply(number)[0] - sent) * 1000 for sent, number in loads)


def busy_machine(p, source, ids, dice):
    """Both decks play. New music comes in and is analysed, everything is exported, and somebody is nervous."""
    quiet(p)
    # A new card, so that the numbers begin here.
    p.ask('mixOutput', id='speakers')
    p.ask('mixOutput', id='interface')
    for deck, name in enumerate(['long', 'five']):
        p.ask('mixLoad', deck=deck, id=ids[name])
        p.ask('mixPress', deck=deck, press='tempo', value=.06)
        p.ask('mixPress', deck=deck, press='play')
    time.sleep(.3)
    before = p.ask('mixState')
    calm = nervous(p, ids, dice)
    for n in range(12):
        song(source / f'new {n}.wav', 90, .3, 100 + 3 * n)
    job = p.send('choose')
    during = {'calm': calm, 'new music': nervous(p, ids, dice, job)}
    p.reply(job)
    picked = source.parent / 'picked folder'
    picked.mkdir()
    (source.parent / 'picked').write_text(str(picked))
    job = p.send('exportStart', tracks=p.ask('exportTracks', playlists=None)['number'], place=p.ask('exportTo')['number'])
    during['an export'] = nervous(p, ids, dice, job)
    assert 'result' in p.reply(job)[1], p.reply(job)[1]
    after = p.ask('mixState')
    late, blocks = after['late'] - before['late'], after['blocks'] - before['blocks']
    print(f'a busy machine: {late} late blocks of {blocks}. A load is answered after, in ms (half of them, and the slowest):',
          {name: (round(statistics.median(took)), round(took[-1])) for name, took in during.items()})
    for deck in range(2):
        assert after['decks'][deck]['missing'] == 0, 'a hole in the sound'


def memory(p, ids):
    quiet(p)
    sizes = []
    for turn in range(40):
        p.ask('mixLoad', deck=turn % 2, id=ids[['long', 'five', 'one', 'long'][turn % 4]])
        time.sleep(.05)
        p.ask('mixState')
        if turn % 8 == 7:
            time.sleep(.3)
            sizes.append(p.memory())
    print(f'memory after 8, 16, ... loads: {[round(size) for size in sizes]} MB')
    assert max(sizes[2:]) < sizes[1] + 250, sizes


def main():
    start = time.monotonic()
    dice = random.Random(SEED)
    loud = {'one': .06, 'two': .1, 'three': .17, 'four': .3, 'five': .52, 'long': .9}
    with tempfile.TemporaryDirectory() as root:
        source = Path(root) / 'source'
        source.mkdir()
        for name, level in loud.items():
            song(source / f'{name}.wav', 600 if name == 'long' else 60, level)
        loud['slow'] = .029
        song(source / 'slow.wav', 60, loud['slow'])
        p = Program(root)
        try:
            p.ask('choose')
            ids = {track['title']: track['id'] for track in p.ask('list')['tracks']}
            assert set(loud) <= set(ids), ids
            p.ask('mixOpen')
            p.ask('mixOutput', id='interface')
            load_then_play(p, ids, loud)
            if p.asleep.with_suffix('.so').exists():
                a_disk_that_sleeps(p, ids, loud)
                rows_from_a_sleeping_disk(p, ids, loud, dice)
            files_that_change(p, source, ids, loud)
            cables(p, ids, dice)
            down_the_list(p, ids, loud, dice)
            beside_two_decks(p, ids, loud, dice)
            hurry(p, ids, dice)
            busy_machine(p, source, ids, dice)
            memory(p, ids)
            quiet(p)
            p.close()
        finally:
            p.child.kill()
    print(f'{time.monotonic() - start:.0f} s')


if __name__ == '__main__':
    main()
