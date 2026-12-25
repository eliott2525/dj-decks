"""Listening to a song of the list in the headphones, in the real program, over the pipes that the window uses.

The sound cards are pretend ones, which measure each output. The song on deck A is quiet and every song of the list is
loud, so a loud number on outputs 1 or 2 is a song of the list in the room. Run `cargo build --locked` first. SEED=7 gives
other hands. It takes half a minute.
"""
import array
import json
import math
import os
from pathlib import Path
import random
import shutil
import subprocess
import tempfile
import threading
import time
import wave

APP = Path(__file__).resolve().parents[1]
PROGRAM = os.getenv('DECKS_PROGRAM', APP / 'target/debug/decks-prep')
RATE = 44100
SEED = int(os.getenv('SEED', '1'))
LOUD = {'deck': .06, 'a': .3, 'b': .45, 'c': .68, 'd': .95}
# Half of a song's loudness leaves the program at most, and a limiter or another rate changes little.
ROOM = .045


def song(path, seconds, loud):
    """The same note with a new beginning every tenth of a second."""
    piece = array.array('h')
    for i in range(RATE // 10):
        n = round(32767 * loud * min(1, i / 60, (RATE // 10 - i) / 60) * math.sin(2 * math.pi * 220 * i / RATE))
        piece.extend((n, n))
    with wave.open(str(path), 'wb') as out:
        out.setparams((2, 2, RATE, 0, 'NONE', ''))
        out.writeframes(piece.tobytes() * round(seconds * 10))


class Program:
    def __init__(self, root):
        self.replies, self.twice, self.number = {}, [], 0
        self.news = threading.Condition()
        self.child = subprocess.Popen([PROGRAM, '--test-fixture', root], text=True, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE)
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.child.stdout:
            message = json.loads(line)
            if 'number' not in message:
                continue
            with self.news:
                if message['number'] in self.replies:
                    self.twice.append(message['number'])
                self.replies[message['number']] = (time.monotonic(), message)
                self.news.notify_all()

    def send(self, op, **args):
        self.number += 1
        self.child.stdin.write(json.dumps({'session': 1, 'number': self.number, 'op': op, 'args': args}) + '\n')
        self.child.stdin.flush()
        return self.number

    def reply(self, number):
        """The answer, or the reason of a refusal as {'error': ...}."""
        with self.news:
            assert self.news.wait_for(lambda: number in self.replies, 30), f'no answer to {number}'
            answer = self.replies[number][1]
        return answer['result'] if 'error' not in answer else {'error': answer['error']}

    def ask(self, op, **args):
        answer = self.reply(self.send(op, **args))
        assert not (isinstance(answer, dict) and 'error' in answer), (op, args, answer)
        return answer

    def refused(self, op, **args):
        answer = self.reply(self.send(op, **args))
        assert isinstance(answer, dict) and 'error' in answer, (op, args, answer)
        return answer['error']

    def heard(self, wait=.06):
        """The loudest number on each output in a quarter of a second."""
        time.sleep(wait)
        self.ask('mixTest')
        time.sleep(.25)
        return self.ask('mixTest')


def which(level):
    return None if level < .004 else min(LOUD, key=lambda name: abs(math.log(LOUD[name] / 2 / level)))


def beside_the_mix(p, ids):
    assert 'Separate' in p.refused('mixHear', id=ids['c']) or '3 and 4' in p.refused('mixHear', id=ids['c'])
    p.ask('mixListen', to='separate')
    for name in 'abcd':
        assert p.ask('mixHear', id=ids[name], start=5) is True
        room, _, phones, _ = p.heard()
        assert (which(room), which(phones)) == ('deck', name), (name, room, phones)
        hear = p.ask('mixState')['hear']
        assert hear['id'] == ids[name] and 5.2 < hear['position'] < 6.5, hear
    # Any place. Outside of the song, or no number at all, it still answers.
    for start in [None, 0, 59.9, 1e9, -5, 'x', [], True]:
        number = p.send('mixHear', id=ids['b'], start=start)
        p.reply(number)
        assert which(p.heard(0)[0]) == 'deck', start
    for id in [None, '', 'nothing', 7, '0' * 64]:
        p.refused('mixHear', id=id)
    p.ask('mixHush')
    assert p.heard()[2] == 0


def only_the_newest(p, ids):
    numbers = [p.send('mixHear', id=ids['abcd'[n % 4]], start=3) for n in range(23)]
    answers = [p.reply(number) for number in numbers]
    assert answers[-1] is True and set(answers) <= {True, False}, answers
    assert which(p.heard()[2]) == 'c'
    # Hush right after a wish: that song never comes.
    numbers = [p.send('mixHear', id=ids['d']), p.send('mixHush')]
    [p.reply(number) for number in numbers]
    assert p.heard()[2] == 0 and p.ask('mixState')['hear'] is None


def files_that_change(p, source, ids):
    """The answer is a refusal, and the headphones never have another song than the one that was chosen."""
    victim, spare, said = source / 'c.wav', source.parent / 'spare.wav', {}
    shutil.copy2(victim, spare)
    for how in ['missing', 'another song', 'written over']:
        p.ask('mixHear', id=ids['a'], start=1)
        if how == 'missing':
            victim.unlink()
        elif how == 'another song':
            song(source.parent / 'other.wav', 60, LOUD['d'])
            (source.parent / 'other.wav').rename(victim)
        else:
            with open(victim, 'r+b') as file:
                file.seek(5000)
                file.write(b'\1\2' * 50000)
        said[how] = p.refused('mixHear', id=ids['c'], start=1)
        assert which(p.heard()[2]) in (None, 'a'), how
        shutil.copy2(spare, victim)
    p.ask('resume')
    assert p.ask('mixHear', id=ids['c'], start=1) is True and which(p.heard()[2]) == 'c'
    print('a file that changed:', said)
    # Correct its beats while it opens, and while it is heard.
    for _ in range(5):
        hear = p.send('mixHear', id=ids['b'], start=2)
        edit = p.send('edit', id=ids['b'], field='grid', value={'bpm': 121.5, 'first': .25, 'bar': False})
        assert p.reply(hear) is True and 'error' not in p.reply(edit), p.reply(edit)
        assert which(p.heard()[2]) == 'b'


def a_load_right_after_it(p, ids):
    """How long a deck waits for its song, alone and right behind five listens."""
    def load(name):
        sent = time.monotonic()
        number = p.send('mixLoad', deck=1, id=ids[name])
        assert p.reply(number) is True
        return (p.replies[number][0] - sent) * 1000

    alone = sorted(load('abcd'[n % 4]) for n in range(12))
    behind = []
    for n in range(12):
        numbers = [p.send('mixHear', id=ids['abcd'[(n + k) % 4]]) for k in range(5)]
        behind.append(load('abcd'[(n + 1) % 4]))
        [p.reply(number) for number in numbers]
    behind.sort()
    print(f'a load takes {alone[6]:.0f} ms alone and {behind[6]:.0f} ms right behind five listens,',
          f'at most {alone[-1]:.0f} and {behind[-1]:.0f}')
    # The library looks at no file that a newer listen has replaced.
    assert behind[6] < 3 * alone[6] + 60, (alone, behind)


def hands(p, ids, dice):
    """Listens, loads, cables and choices, faster than anybody. The room never has a song of the list."""
    numbers, most, heard = [], 0, 0
    for turn in range(400):
        what = dice.randrange(12)
        if what < 5:
            numbers.append(p.send('mixHear', id=ids[dice.choice('abcd')], start=dice.random() * 60))
        elif what == 5:
            numbers.append(p.send('mixHush'))
        elif what < 8:
            numbers.append(p.send('mixListen', to=dice.choice(['separate', 'separate', 'separate', 'room'])))
        elif what == 8:
            # Mostly back to the one with four outputs, and then a hand soon listens again.
            numbers.append(p.send('mixOutput', id=dice.choice(['interface'] * 5 + ['ears', 'speakers', 'call'])))
            numbers.append(p.send('mixListen', to='separate'))
        elif what == 9:
            if dice.random() < .3:
                p.ask('mixTest', device='interface', plugged=False)
                time.sleep(dice.random() * .6)
                p.ask('mixTest', device='interface', plugged=True)
        elif what == 10:
            numbers.append(p.send('mixLoad', deck=1, id=ids[dice.choice('abcd')]))
        else:
            numbers.append(p.send('mixTurn', control='phones', value=dice.random()))
        if p.ask('mixState')['decks'][0]['state'] != 'playing':
            numbers.append(p.send('mixPress', deck=0, press='play'))
        time.sleep(dice.random() * .05)
        levels = p.ask('mixTest')
        most, heard = max(most, *levels[:2]), heard + (levels[2] > .06)
        assert most < ROOM, f'turn {turn}: a song of the list is in the room: {levels}'
    [p.reply(number) for number in numbers]
    print(f'{len(numbers)} requests of fast hands. At most {most:.3f} in the room, and {heard} of 400 times a song in the',
          'headphones')
    assert heard > 15


def main():
    start = time.monotonic()
    with tempfile.TemporaryDirectory() as root:
        source = Path(root) / 'source'
        source.mkdir()
        for name, loud in LOUD.items():
            song(source / f'{name}.wav', 600 if name == 'deck' else 60, loud)
        p = Program(root)
        try:
            p.ask('choose')
            ids = {track['title']: track['id'] for track in p.ask('list')['tracks']}
            p.ask('mixOpen')
            p.ask('mixOutput', id='interface')
            p.ask('mixTurn', control='phones', value=1)
            p.ask('mixLoad', deck=0, id=ids['deck'])
            p.ask('mixPress', deck=0, press='play')
            beside_the_mix(p, ids)
            only_the_newest(p, ids)
            files_that_change(p, source, ids)
            a_load_right_after_it(p, ids)
            hands(p, ids, random.Random(SEED))
            p.ask('mixClose')
            p.child.stdin.close()
            assert p.child.wait(20) == 0
            p.reader.join()
            assert not p.twice and len(p.replies) == p.number, (p.twice, len(p.replies), p.number)
        finally:
            p.child.kill()
    print(f'Fine, after {time.monotonic() - start:.0f} s.')


if __name__ == '__main__':
    main()
