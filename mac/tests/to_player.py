"""Two playlists, from the window of Decks to the screen of the player. The real page, the real Rust program, a folder in
the place of a stick, and the real `deck-screen` with a robot for the hands.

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
import signal
import struct
import subprocess
import tempfile
import time
import zlib
from export import Window, correct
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


class Player:
    """The real player. It gets orders for its buttons and its screen, and says what it shows."""

    def __init__(self, stick, root):
        self.shot, self.preview = root / 'player.png', False
        self.child = subprocess.Popen([os.environ['DECK_SCREEN'], '--robot', '--scale', '0.5', '--stick', stick],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def __enter__(self):
        self.until(lambda seen: seen['source']['is'] == 'ready', 'the player never read the export')
        return self

    def __exit__(self, *_):
        self.child.stdin.close()
        self.child.wait(20)

    def say(self, *orders):
        for order in orders:
            self.child.stdin.write(order + '\n')
            self.child.stdin.flush()
            answer = json.loads(self.child.stdout.readline())
            assert answer['ok'], (order, answer)
        return answer

    def state(self):
        seen = self.say('state')
        assert seen['panics'] == 0
        return seen

    def until(self, true, failure):
        """The stick is read in real time, beside the screen."""
        end = time.monotonic() + 20
        while not true(seen := self.say('wait 20', 'state')):
            assert time.monotonic() < end, (failure, seen)
            time.sleep(.01)
        return seen

    def touch(self, text, where):
        """Touches this word on the screen. `where` says which one, by its place."""
        words = [w['at'] for w in self.state()['said'] if w['text'] == text and where(*w['at'][:2])]
        assert words, (text, [w['text'] for w in self.state()['said']])
        x, y, wide, high = words[0]
        self.say(f'finger {x + wide / 2} {y + high / 2}', 'wait 100')

    def playlists(self):
        """The names of all playlists, from the top."""
        if self.state()['screen'] != 'browse':
            self.say('tap browse')
        self.say('wait 400')
        self.touch('Playlist', lambda x, y: x < 90)
        seen = self.state()
        assert seen['list']['naming'] and seen['list']['many'] < 10, seen['list']
        names = [w for w in seen['said'] if abs(w['at'][0] - 130) < 2 and 140 < w['at'][1] < 630]
        return [w['text'] for w in sorted(names, key=lambda w: w['at'][1])]

    def songs(self, number):
        """Opens the playlist with this number. Its titles and artists in their order, and the colour of each cover."""
        self.playlists()
        self.say('turn -20', 'wait 300', f'turn {number}', 'wait 300', 'tap knob', 'wait 400')
        if not self.preview:
            # Now each row has its cover, and not only the chosen one.
            self.touch('Preview', lambda x, y: y < 90)
            self.preview = True
        many, found = self.state()['list']['many'], []
        self.say('turn -20', 'wait 300')
        for at in range(many):
            seen = self.state()['list']
            assert seen['chosen'] == at and not seen['naming'], seen
            found.append((seen['song']['title'], seen['song']['artist']))
            self.say('turn 1', 'wait 100')
        self.covers([SONGS[title][1] for title, _ in found])
        return found

    def covers(self, colours):
        """Each row shows its cover, and no other one."""
        end = time.monotonic() + 20
        while True:
            self.say('wait 50', f'picture {self.shot}')
            rows, step = pixels(self.shot.read_bytes())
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
                if folder := os.environ.get('SHOTS'):
                    self.say(f'picture {Path(folder) / "covers.png"}')
                raise AssertionError('the covers are others', shown, colours)

    def search(self, text):
        """Types this on the screen. What is typed then, how many songs come, and the first of them."""
        if self.state()['screen'] != 'search':
            self.say('tap search', 'wait 200')
        while self.state()['list']['typed']:
            self.touch('Delete', lambda x, y: True)
        for letter in text.upper():
            self.touch(letter, lambda x, y: 415 < y < 620)
        seen = self.state()['list']
        return seen['typed'].lower(), seen['many'], seen['song'] and seen['song']['title']


def check(root, export, order, first, absent):
    """Everything that a DJ does with a new stick. `order` has the names of the playlists as the Mac shows them."""
    before = everything(export)
    with Player(export, root) as player:
        assert player.playlists() == order, player.playlists()
        for number, name in enumerate(order):
            wanted = [(title, SONGS[title][0]) for title in LISTS[name]]
            found = player.songs(number)
            assert found == wanted, (name, found)
        for title in absent:
            # A letter that leads to no track can't be typed. So the name of a track that isn't there never gets complete.
            typed = player.search(title)[0]
            assert title.lower() != typed, title
        assert player.search('Numb') == ('numb', 1, 'Numbered')
        player.say('tap knob')
        seen = player.until(lambda seen: seen['deck']['track'] and seen['deck']['has_cover'], 'no track came')
        deck = seen['deck']
        assert deck['track']['title'] == 'Numbered' and deck['track']['bpm'] == 120 and deck['has_beats'], deck
        assert abs(bar_at(player) - first) < .0005, (deck, first)
        player.say('tap play', 'wait 1000')
        deck = player.state()
        assert deck['deck']['state'] == 'playing' and deck['sound']['missing_frames'] == 0, deck
        if folder := os.environ.get('SHOTS'):
            player.say(f'picture {Path(folder) / f"player-{first}.png"}')
    assert before == everything(export), 'the player only reads'


def bar_at(player):
    """Where the first bar begins, in seconds. The player counts the beats from the begin of the file, and `first` is the
    number of the one that begins a bar."""
    seen = player.state()['deck']
    return seen['place'] + (seen['first'] - seen['beat']) * 60 / 120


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
        return [name for name in await boxes.locator('label').all_inner_texts() if name.strip() in names]

    async def begin_update(self, export):
        order = await self.tick('Peak', 'Later')
        await self.choose(export, f'Updates “{export.name}”: 3 tracks to copy, ')
        says = f' · 3 stay · 2 will be removed. It is in {export.parent}'
        await expect(self.at('#exportFolder')).to_contain_text(says)
        going = self.at('#exportGoing li')
        await expect(going).to_have_count(2)
        assert sorted(await going.all_inner_texts()) == ['Ada · Alpha', 'Ben · Bravo']
        await expect(self.at('#exportStart')).to_have_text('Update')
        return order


async def make_playlists(browser, root, source):
    """The owner's own playlists where Decks has them already, and M3U files where it doesn't."""
    async with Decks(browser, root) as w:
        try:
            await w.ask('playlists')
        except Exception:
            for name, titles in LISTS.items():
                (source / f'{name}.m3u8').write_text(''.join(f'{title}.wav\n' for title in titles))
        await w.at('#choose').click()
        await w.idle()
        await expect(w.at('#total')).to_have_text(str(len(SONGS)))
        if any(source.glob('*.m3u8')):
            return print('The playlists are M3U files')
        ids = {track['title']: track['id'] for track in (await w.ask('list'))['tracks']}
        for name, titles in LISTS.items():
            made = await w.ask('playlistMake', name=name)
            await w.ask('playlistAdd', id=made['made'], ids=[ids[title] for title in titles], twice=True)
        print('The playlists were made in Decks')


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
        await make_playlists(browser, root, source)
        music |= {name: hash for name, hash in everything(source).items() if name.endswith('.m3u8')}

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
            await w.begin_update(export)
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
            await w.begin_update(export)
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
            two = await w.begin_update(export)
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
