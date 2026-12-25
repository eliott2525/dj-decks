"""Two playlists of the owner, from the window of Decks to the screen of the player, and a copy that is stopped. The real
page, the real Rust program, a folder in the place of a stick, and the real `deck-screen` with a script for the hands.
`journey.py` goes the same way with one playlist while the AI model works.

  1. A track gets a corrected beat. Two of four playlists are chosen and exported.
  2. The player opens the export: names, order, artists, covers. It searches the corrected track and loads it.
  3. The next export goes to the same place, with a new playlist and a new correction. It is cancelled, and then killed.
     After each one, the player finds the first export, all of it.
  4. The same export again, to its end. The player finds the second one.

DECK_SCREEN says where the built `deck-screen` is. SHOTS=FOLDER keeps pictures. DECKS_CHROMIUM=PROGRAM takes that
browser in place of WebKit. The sound is silence and noise."""
import array
import asyncio
import json
import os
from pathlib import Path
import re
import signal
import struct
import subprocess
import tempfile
import time
import zlib
from export import Window, correct
from journey import Player as Hands, ready
from sounds import RATE, everything, numbered, wav
from playwright.async_api import async_playwright, expect

# Title: artist, colour of the cover, and seconds of silence. Each length makes another song.
SONGS = {
    'Alpha': ('Ada', (200, 40, 40), 3), 'Bravo': ('Ben', (40, 160, 60), 4), 'Charlie': ('Ada', (50, 80, 210), 5),
    'Delta': ('Dénes', (210, 170, 40), 6), 'Echo': ('Ben', (150, 60, 190), 7), 'Foxtrot': ('Eva', (40, 170, 180), 8),
    'Golf': ('Eva', (230, 120, 40), 9), 'Hotel': ('Ben', (110, 110, 60), 10), 'Numbered': ('Zoë', (230, 60, 150), 0),
}
LISTS = {
    'Warm-up': ['Bravo', 'Numbered', 'Alpha', 'Bravo'],
    'Peak': ['Numbered', 'Delta', 'Charlie'],
    'Later': ['Golf', 'Echo', 'Numbered', 'Foxtrot'],
    'Not tonight': ['Hotel'],
}
LARGE = ['Echo', 'Foxtrot', 'Golf']
FIRST, SECOND = .501, .751


def song(title):
    """A track with its title, its artist and a cover of one colour."""
    artist, colour, seconds = SONGS[title]

    def part(name, inside):
        return struct.pack('>I', len(inside)) + name + inside + struct.pack('>I', zlib.crc32(name + inside))

    def frame(name, inside):
        return name + struct.pack('>IH', len(inside), 0) + inside

    side = 300
    png = (b'\x89PNG\r\n\x1a\n' + part(b'IHDR', struct.pack('>IIBBBBB', side, side, 8, 2, 0, 0, 0))
           + part(b'IDAT', zlib.compress((b'\0' + bytes(colour) * side) * side)) + part(b'IEND', b''))
    inside = (frame(b'TIT2', b'\x03' + title.encode()) + frame(b'TPE1', b'\x03' + artist.encode())
              + frame(b'APIC', b'\0image/png\0\x03\0' + png))
    size = len(inside)
    tags = b'ID3\x03\0\0' + bytes(size >> by & 127 for by in (21, 14, 7, 0)) + inside
    tags += b'\0' * (len(tags) % 2)
    sound = numbered() if title == 'Numbered' else array.array('f', bytes(seconds * RATE * 8))
    # Large enough that a copy of it can be interrupted.
    file = wav(title, sound, bytes(64 << 20) if title in LARGE else b'') + b'id3 ' + struct.pack('<I', len(tags)) + tags
    return file[:4] + struct.pack('<I', len(file) - 8) + file[8:]


def pixels(png):
    """The rows of a PNG with 8 bits a colour, and how many bytes a pixel has."""
    at, packed = 8, b''
    while at < len(png):
        size, name = struct.unpack('>I4s', png[at:at + 8])
        if name == b'IHDR':
            wide, high, bits, kind = struct.unpack('>IIBB', png[at + 8:at + 18])
        elif name == b'IDAT':
            packed += png[at + 8:at + 8 + size]
        at += size + 12
    step = {2: 3, 6: 4}[kind]
    assert bits == 8
    data, rows, above = zlib.decompress(packed), [], bytearray(wide * step)
    for y in range(high):
        start = y * (wide * step + 1)
        how, row = data[start], bytearray(data[start + 1:start + 1 + wide * step])
        for x in range(len(row)) if how else ():
            left, up = row[x - step] if x >= step else 0, above[x]
            corner = above[x - step] if x >= step else 0
            if how == 4:
                near = left + up - corner
                guess = min((left, up, corner), key=lambda one: abs(near - one))
            else:
                guess = (0, left, up, (left + up) // 2)[how]
            row[x] = row[x] + guess & 255
        rows.append(row)
        above = row
    return rows, step


class Player(Hands):
    """The player of `journey.py`, that also looks at the names, the covers and the search."""

    def __init__(self, export, root):
        self.picture, self.preview = root / 'player.png', False
        # A small picture, because this file reads each pixel of it.
        self.child = subprocess.Popen(
            [os.environ['DECK_SCREEN'], '--robot', '--scale', '0.5', '--stick', export],
            text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def playlists(self):
        """The names of all playlists, from the top."""
        self.lists()
        state = self.touch('Playlist', left=90)
        if not state['list']['naming']:
            state = self.say('tap back', 'wait 400')
        assert state['list']['naming'] and state['list']['many'] < 10, state['list']
        for _ in range(50):
            names = [one for one in state['said'] if abs(one['at'][0] - 130) < 2 and 140 < one['at'][1] < 630]
            if len(names) == state['list']['many']:
                return [one['text'] for one in sorted(names, key=lambda one: one['at'][1])]
            # A slow computer has not drawn all of them yet.
            state = self.say('wait 100')
        raise AssertionError(state['list'], names)

    def songs(self, playlist):
        """The titles of a playlist in their order. Each row has the cover of its song."""
        titles = self.open(playlist)
        if not self.preview:
            # Now each row shows its cover, and not only the chosen one.
            self.touch('Preview')
            self.preview = True
        self.covers([SONGS[title][1] for title in titles])
        return titles

    def covers(self, colours):
        """Each row shows its cover, and no other one."""
        end = time.monotonic() + 20
        while True:
            self.say('wait 50', f'picture {self.picture}')
            rows, step = pixels(self.picture.read_bytes())
            shown = []
            for number in range(len(colours)):
                middle = (163 + 48.8 * number) / 2
                # Beside the list is the large cover of the chosen song.
                row = rows[round(middle)][:430 * step]
                there = [tuple(row[at:at + 3]) for at in range(0, len(row), step)]
                shown.append([c for _, c, _ in SONGS.values()
                              if sum(max(abs(a - b) for a, b in zip(c, one)) < 4 for one in there) >= 12])
            if shown == [[colour] for colour in colours]:
                return
            if time.monotonic() > end:
                self.shot('covers')
                raise AssertionError('the covers are others', shown, colours)

    def search(self, text):
        """Types this on the screen. What is typed then, how many songs come, and the first of them."""
        if self.say()['screen'] != 'search':
            self.say('tap search', 'wait 200')
        while self.say()['list']['typed']:
            self.touch('Delete')
        for letter in text.upper():
            keys = [one['at'] for one in self.say()['said'] if one['text'] == letter and 415 < one['at'][1] < 620]
            x, y, wide, high = keys[0]
            self.say(f'finger {x + wide / 2} {y + high / 2}', 'wait 100')
        seen = self.say()['list']
        return seen['typed'].lower(), seen['many'], seen['song'] and seen['song']['title']


def check(root, export, order, first, absent):
    """What a DJ does with a new stick. `order` has the names of the playlists, as Decks shows them."""
    before = everything(export)
    with Player(export, root) as player:
        ready(player)
        assert (names := player.playlists()) == order, (names, order)
        for name in order:
            assert (titles := player.songs(name)) == LISTS[name], (name, titles)
        player.shot(f'playlist-{first}')
        for title in absent:
            # A letter that leads to no track can't be typed. So the name of a track that isn't there never gets complete.
            assert player.search(title)[0] != title.lower(), title
        assert player.search('Numb') == ('numb', 1, 'Numbered')
        deck = player.say('tap knob', 'wait 500')['deck']
        assert deck['track']['title'] == 'Numbered' and deck['track']['artist'] == 'Zoë' and deck['has_cover'], deck
        # The player counts beats from the begin of the file. `first` is the number of the one that begins a bar.
        bar = deck['place'] + (deck['first'] - deck['beat']) * 60 / 120
        assert deck['track']['bpm'] == 120 and abs(bar - first) < .0005, (deck, first)
        assert player.say('tap play', 'wait 1000')['deck']['state'] == 'playing'
        player.shot(f'player-{first}')
    assert before == everything(export), 'the player only reads'


class Decks(Window):
    def ask(self, op, **args):
        return self.page.evaluate('([op, args]) => decks.call(op, args)', [op, args])

    async def tick(self, *names):
        """Opens the export and chooses these playlists. Their names as the window has them, from the top."""
        await self.open()
        boxes = self.at('#exportTracks')
        for name in names:
            await boxes.get_by_label(name, exact=True).check()
        await expect(boxes.get_by_label('All music', exact=True)).not_to_be_checked()
        for box in await boxes.locator('input').all():
            if await box.get_attribute('value') not in names:
                await box.uncheck()
        await expect(self.at('#exportScope')).to_contain_text('2 playlists')
        # WebKit gives the line breaks around them too.
        shown = [name.strip() for name in await boxes.locator('label').all_inner_texts()]
        return [name for name in shown if name in names]

    async def begin_update(self, export, copy):
        order = await self.tick('Peak', 'Later')
        await self.choose(export, re.compile(f'Updates “{export.name}”: {copy}'))
        says = f' · 3 stay · 2 tracks and 1 playlist will be removed. It is in {export.parent}'
        await expect(self.at('#exportFolder')).to_contain_text(says)
        going = self.at('#exportGoing li')
        await expect(going).to_have_count(3)
        assert sorted(name.strip() for name in await going.all_inner_texts()) == ['Ada · Alpha', 'Ben · Bravo', 'Warm-up']
        await expect(self.at('#exportStart')).to_have_text('Update')
        return order


async def make_playlists(browser, root):
    """The owner's own playlists, in the owner's order."""
    async with Decks(browser, root) as w:
        await w.at('#choose').click()
        await w.idle()
        await expect(w.at('#total')).to_have_text(str(len(SONGS)))
        ids = {track['title']: track['id'] for track in (await w.ask('list'))['tracks']}
        for name, titles in LISTS.items():
            made = await w.ask('playlistMake', name=name)
            await w.ask('playlistAdd', id=made['made'], ids=[ids[title] for title in titles], twice=True)


async def run(root):
    source, out, export = root / 'source/Set', root / 'Exports', root / 'Exports/Decks test'
    source.mkdir(parents=True)
    out.mkdir()
    for title in SONGS:
        (source / f'{title}.wav').write_bytes(song(title))
    music = everything(source)
    copies = lambda: sum(path.is_file() for path in (export / 'DECKS/MUSIC').rglob('*'))
    async with async_playwright() as pw:
        # The Mac app shows its page with WebKit.
        chromium = os.environ.get('DECKS_CHROMIUM')
        browser = await (pw.chromium.launch(executable_path=chromium) if chromium else pw.webkit.launch())
        await make_playlists(browser, root)

        async with Decks(browser, root) as w:
            await expect(w.at('#total')).to_have_text(str(len(SONGS)))
            await correct(w)
            one = await w.tick('Warm-up', 'Peak')
            await w.shot('two-playlists')
            await w.choose(out, f'Creates “Decks test” in {out}')
            await w.at('#exportStart').click()
            await expect(w.at('#message')).to_have_text(f'5 tracks exported to {export}', timeout=60000)
            await w.idle()
            check(root, export, one, FIRST, ['Echo', 'Hotel'])
            print(f'1. The player has {" and ".join(one)}: order, covers, search, and the corrected beat')

            # Another correction, and another choice. This copy is cancelled.
            track = next(t for t in (await w.ask('list'))['tracks'] if t['title'] == 'Numbered')
            await w.ask('edit', id=track['id'], field='grid', value={'bpm': 120, 'first': SECOND, 'bar': True})
            await w.begin_update(export, '3 tracks to copy, ')
            await w.still()
            await w.shot('update')
            w.trap = ('Copying', signal.SIGSTOP)
            await w.at('#exportStart').click()
            await asyncio.wait_for(w.trapped.wait(), 30)
            await w.at('#cancel').click()
            os.kill(w.child.pid, signal.SIGCONT)
            w.trap = None
            kept = 'Export cancelled. “Decks test” still has what it had before.'
            await expect(w.at('#message')).to_have_text(kept, timeout=60000)
            await w.idle()
            await w.shot('kept')
            check(root, export, one, FIRST, ['Echo', 'Hotel'])
            print('2. The second export was cancelled. The player has the first one')

        async with Decks(browser, root) as w:
            await expect(w.at('#total')).to_have_text(str(len(SONGS)))
            await w.begin_update(export, '3 tracks to copy, ')
            there = copies()
            w.trap, before = ('Never', signal.SIGKILL), time.monotonic()
            await w.at('#exportStart').click()
            # Two of the three new tracks are there, as when a stick is pulled out near the end.
            while copies() < 5 + 2 and time.monotonic() < before + 30:
                await asyncio.sleep(.001)
            os.kill(w.child.pid, signal.SIGKILL)
            w.trapped.set()
        assert there < 7 <= copies(), (there, copies())
        check(root, export, one, FIRST, ['Echo', 'Hotel'])
        print('3. The program was killed with two of three new tracks there. The player has the first one')

        async with Decks(browser, root) as w:
            await expect(w.at('#total')).to_have_text(str(len(SONGS)))
            # What was finished before the kill counts. The second file can have been a half one.
            two = await w.begin_update(export, '[12] tracks? to copy, .* · [12] copied already')
            await w.at('#exportStart').click()
            done = f'{export} is up to date: 6 tracks, 3 new, 2 removed'
            await expect(w.at('#message')).to_have_text(done, timeout=60000)
            await w.idle()
            await w.shot('updated')
            assert await w.page.evaluate('window.decksBeforeQuit()')
        check(root, export, two, SECOND, ['Alpha', 'Bravo', 'Hotel'])
        # Files of removed tracks go once no older library on it names them (rule S10).
        assert 6 <= copies() <= 8 and [path.name for path in out.iterdir()] == ['Decks test']
        print(f'4. The third try ended well. The player has {" and ".join(two)}, and the new correction')
        await browser.close()
    assert music == everything(source), 'the original files were changed'


if __name__ == '__main__':
    start = time.monotonic()
    with tempfile.TemporaryDirectory() as folder:
        asyncio.run(run(Path(folder).resolve()))
    print(f'Two playlists from Decks to the player, and back after a stop: passed in {time.monotonic() - start:.0f} s')
