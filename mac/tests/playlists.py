"""Playlists, covers and the search: the real page and the real program, with silent songs that are made here.

It adds a folder, sorts songs into two playlists with the mouse and the keyboard, kills the program and opens it again.
With DECKS_MODEL, the AI model works at the same time. DECKS_SHOTS is a folder for pictures.
"""
import asyncio
import json
import os
from pathlib import Path
import sqlite3
import struct
import sys
import tempfile
import zlib
from playwright.async_api import async_playwright, expect

APP = Path(__file__).resolve().parents[1]
PROGRAM = os.getenv('DECKS_PROGRAM', APP / 'target/debug/decks-prep')
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port}}})
"""
TITLES = ['Ålesund', 'Böhm’s Garden', 'Cœur', 'Dots', 'Écho', 'Fjord', 'Straße', '夜の Drive', 'I', 'Jóga (Edit)', 'Kilo', 'Lima']
ARTISTS = ['Nørd', 'The Quiet Ones', 'Łódź 88']


def colour(n):
    return (20 * n + 10, 200 - 15 * n, (90 * n) % 256)


def tags(title, artist, cover=None):
    """ID3 tags with a cover of one colour."""
    def chunk(name, inside):
        return struct.pack('>I', len(inside)) + name + inside + struct.pack('>I', zlib.crc32(name + inside))

    def frame(name, inside):
        return name + struct.pack('>IH', len(inside), 0) + inside

    inside = frame(b'TIT2', b'\x03' + title.encode()) + frame(b'TPE1', b'\x03' + artist.encode())
    if cover:
        side = 300
        rows = (b'\0' + bytes(cover) * side) * side
        png = (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', side, side, 8, 2, 0, 0, 0))
               + chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b''))
        inside += frame(b'APIC', b'\0image/png\0\x03\0' + png)
    size = len(inside)
    inside = b'ID3\x03\0\0' + bytes(size >> by & 127 for by in (21, 14, 7, 0)) + inside
    return b'id3 ' + struct.pack('<I', len(inside)) + inside + b'\0' * (len(inside) % 2)


def song(n):
    """Silence with a title, an artist and a cover. The last song has no cover."""
    sound = bytes(2 * (44100 * 3 + 4410 * n))
    pieces = b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, 44100, 88200, 2, 16)
    pieces += b'data' + struct.pack('<I', len(sound)) + sound
    pieces += tags(TITLES[n], ARTISTS[n % 3], colour(n) if n < len(TITLES) - 1 else None)
    return b'RIFF' + struct.pack('<I', len(pieces)) + pieces


class Window:
    """One start of the program, with its page."""

    async def open(self, browser, root):
        args = [str(PROGRAM), '--test-fixture', root] + [p for p in [os.getenv('DECKS_MODEL')] if p]
        self.child = await asyncio.create_subprocess_exec(*args, stdin=asyncio.subprocess.PIPE,
                                                          stdout=asyncio.subprocess.PIPE, limit=16 << 20)
        self.page = await browser.new_page(viewport={'width': 1200, 'height': 720})
        self.page.set_default_timeout(8000)
        self.errors, self.heard = [], []
        self.page.on('pageerror', lambda error: self.errors.append(str(error)))
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        await self.page.goto((APP / 'ui/index.html').as_uri())
        self.receiver = asyncio.create_task(self.receive())
        self.loc = self.page.locator
        return self

    async def send(self, message):
        if self.child.returncode is None:
            self.child.stdin.write((message + '\n').encode())
            await self.child.stdin.drain()

    async def receive(self):
        while line := await self.child.stdout.readline():
            reply = json.loads(line)
            self.heard += [name for name in ('song', 'listening') if name in reply]
            await self.page.evaluate('message => window.decks.receive(message)', reply)

    async def ask(self, op, **args):
        return await self.page.evaluate('([op, args]) => decks.call(op, args)', [op, args])

    async def titles(self):
        return await self.loc('#rows .row').evaluate_all(
            'rows => rows.sort((a, b) => a.offsetTop - b.offsetTop).map(row => row.querySelector("strong").textContent)')

    async def shows(self, *titles):
        """The rows, from top to bottom. Every list here fits on the screen."""
        for _ in range(100):
            now = await self.titles()
            if now == list(titles):
                return
            await asyncio.sleep(.05)
        raise AssertionError(f'{now} instead of {list(titles)}')

    def row(self, title):
        return self.loc('.row', has=self.page.locator('strong', has_text=title).first)

    async def drag(self, what, to, below=False):
        a, b = await what.bounding_box(), await to.bounding_box()
        mouse = self.page.mouse
        await mouse.move(a['x'] + 70, a['y'] + a['height'] / 2)
        await mouse.down()
        await mouse.move(a['x'] + 90, a['y'] + a['height'] / 2 + 9, steps=3)
        await mouse.move(b['x'] + 90, b['y'] + b['height'] * (.9 if below else .1), steps=6)
        await expect(self.loc('#ghost')).to_be_visible()
        await self.shot('drag')
        await mouse.up()
        await expect(self.loc('#ghost')).to_have_count(0)

    async def covers(self):
        """The colour of the cover in each row, as the page shows it. None without a cover."""
        await expect(self.loc('.row img[data-id]')).to_have_count(await self.loc('.row').count())
        for _ in range(100):
            found = await self.loc('.row').evaluate_all("""rows => rows.sort((a, b) => a.offsetTop - b.offsetTop).map(row => {
                const image = row.querySelector('img'), canvas = document.createElement('canvas')
                if (!image.complete) return 'waiting'
                if (image.naturalWidth === 1) return null
                canvas.width = canvas.height = 1
                const context = canvas.getContext('2d')
                context.drawImage(image, 0, 0, 1, 1)
                return [image.naturalWidth, ...context.getImageData(0, 0, 1, 1).data.slice(0, 3)]
            })""")
            titles = await self.titles()
            right = [None if t == TITLES[-1] else [80, *colour(TITLES.index(t))] for t in titles]
            if found == right:
                return
            await asyncio.sleep(.05)
        raise AssertionError(f'{found} instead of {right}')

    async def shot(self, name):
        if folder := os.getenv('DECKS_SHOTS'):
            await self.page.screenshot(path=str(Path(folder) / f'{self.page.context.browser.browser_type.name}-{name}.png'))

    async def kill(self):
        self.child.kill()
        await self.child.wait()
        await self.receiver
        assert not self.errors, self.errors
        await self.page.close()

    async def quit(self):
        assert await self.page.evaluate('window.decksBeforeQuit()')
        self.child.stdin.close()
        await self.receiver
        assert await self.child.wait() == 0
        assert not self.errors, self.errors
        await self.page.close()


async def sort_them(w):
    """Everything that a hand does here, on the page."""
    loc, keys, row = w.loc, w.page.keyboard, w.row
    A, B, C, D, E, F = TITLES[:6]
    await loc('#choose').click()
    await expect(loc('#total')).to_have_text(str(len(TITLES)), timeout=60000)
    await w.covers()
    await w.shot('all')

    # The first playlist: a new one, its name, and songs that a hand drags onto it.
    await loc('#makeList').click()
    await expect(loc('#listName')).to_be_focused()
    await keys.type('Warm-up')
    await keys.press('Enter')
    warm, peak = loc('#ownLists button', has_text='Warm-up'), loc('#ownLists button', has_text='Peak')
    await expect(warm).to_have_attribute('aria-current', 'true')
    await expect(loc('#emptyTitle')).to_have_text('Empty playlist')
    await loc('#all').click()
    for n, title in enumerate([A, B, C, D]):
        await w.drag(row(title), warm)
        await expect(warm.locator('span').last).to_have_text(str(n + 1))
    # One that is there already stays where it is, and the page says so.
    await w.drag(row(B), warm)
    await expect(loc('#message')).to_contain_text('already in “Warm-up”')
    await loc('#dismiss').click()

    # The second one, without the mouse on the list.
    await row(E).locator('strong').click()
    await loc('#addTo').select_option(label='New playlist')
    await expect(loc('#listName')).to_be_focused()
    await keys.type('Peak')
    await keys.press('Enter')
    await expect(peak).to_have_attribute('aria-current', 'true')
    await loc('#all').click()
    for title in [F, B]:
        await row(title).locator('strong').click()
        await loc('#addTo').select_option(label='Peak')
    await expect(peak.locator('span').last).to_have_text('3')
    # A name that is taken is refused, and the old one is shown again.
    await peak.click()
    await loc('#listName').fill('warm-UP')
    await loc('#listName').press('Enter')
    await expect(loc('#message')).to_contain_text('already a playlist')
    await expect(loc('#listName')).to_have_value('Peak')
    await loc('#dismiss').click()

    # Another order: with the mouse, and with keys that are pressed faster than the program answers.
    await w.shows(E, F, B)
    await w.drag(row(B), row(E))
    await w.shows(B, E, F)
    await expect(row(B)).to_have_attribute('aria-selected', 'true')
    await warm.click()
    await w.shows(A, B, C, D)
    await w.drag(row(A), row(C), below=True)
    await w.shows(B, C, A, D)
    await row(D).locator('strong').click()
    for _ in range(5):
        await keys.press('Alt+ArrowUp')
    await w.shows(D, B, C, A)
    await expect(row(D)).to_have_attribute('aria-selected', 'true')
    await keys.press('Alt+ArrowDown')
    await w.shows(B, D, C, A)
    await w.shot('playlist')

    # One out, and back. Then the whole playlist.
    await keys.press('Backspace')
    await w.shows(B, C, A)
    await expect(row(C)).to_have_attribute('aria-selected', 'true')
    await keys.press('Control+z')
    await w.shows(B, D, C, A)
    await loc('#deleteList').click()
    await expect(warm).to_have_count(0)
    await expect(loc('#all')).to_have_attribute('aria-current', 'true')
    await loc('#bringBack').select_option(label='Warm-up (4)')
    await w.shows(B, D, C, A)
    await w.drag(peak, warm)
    await expect(loc('#ownLists button').first).to_contain_text('Peak')

    # A correction with the same Undo. The search inside a playlist keeps its order.
    await loc('#search').fill('quiet')
    await w.shows(B)
    await loc('#search').fill('')
    await w.shows(B, D, C, A)
    await w.covers()
    await row(D).locator('canvas').click()
    await loc('#tempo').fill('124')
    await loc('#tempo').press('Enter')
    await expect(loc('#gridState')).to_have_text('Edited')
    await loc('#back').click()
    await w.shows(B, D, C, A)


async def same_words(w):
    """The page and the program find the same songs."""
    await w.loc('#all').click()
    for text in ['', 'a', 'alesund', 'Å', 'bohms', 'coeur', 'COEUR quiet', 'strasse', 'STRASSE', 'jog edi', '夜', '夜の', 'drive 夜',
                 'nord', 'lodz', 'łódź 8', 'i', 'the i', 'ne', '88 3', '’', '(edit)', 'zzz']:
        found = (await w.ask('search', words=text))['ids']
        await w.loc('#search').fill(text)
        shown = await w.loc('.row:visible').evaluate_all('rows => rows.map(row => row.dataset.id)')
        assert sorted(shown) == sorted(found), text
    await w.loc('#search').fill('')


def saved(root):
    """The rows of the playlists, byte for byte."""
    db = sqlite3.connect(f'file:{root}/catalog/library.sqlite?mode=ro', uri=True)
    try:
        return db.execute('SELECT * FROM own_lists ORDER BY id').fetchall()
    finally:
        db.close()


async def run(browser):
    A, B, C, D, E, F = TITLES[:6]
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / 'source/Set'
        folder.mkdir(parents=True)
        for n in range(len(TITLES)):
            (folder / f'{n:02}.wav').write_bytes(song(n))
        before = {p: p.read_bytes() for p in folder.iterdir()}
        w = await Window().open(browser, root)
        await expect(w.loc('#emptyAction')).to_be_visible()
        await sort_them(w)
        lists, rows = (await w.ask('playlists'))['playlists'], saved(root)
        busy = w.heard.count('song')
        await w.kill()

        # Everything is there again after a crash. A look through the folders and a new analysis leave it alone.
        w = await Window().open(browser, root)
        peak, warm = w.loc('#ownLists button').nth(0), w.loc('#ownLists button').nth(1)
        await expect(peak).to_contain_text('Peak')
        await warm.click()
        await w.shows(B, D, C, A)
        await w.covers()
        await w.loc('#resume').click()
        await expect(w.loc('#progress')).to_be_hidden(timeout=60000)
        if os.getenv('DECKS_MODEL'):
            for _ in range(1200):
                if not any(t['waiting'] for t in (await w.ask('list'))['tracks']):
                    break
                await asyncio.sleep(.1)
            assert not any(t['waiting'] for t in (await w.ask('list'))['tracks'])
        await w.shows(B, D, C, A)
        tracks = {t['title']: t for t in (await w.ask('list'))['tracks']}
        assert tracks[D]['gridEdited'] and tracks[D]['grid']['bpm'] == 124
        assert (await w.ask('playlists'))['playlists'] == lists
        assert saved(root) == rows, 'the analysis has touched a playlist'
        await same_words(w)
        await peak.click()
        await w.shows(B, E, F)
        await w.covers()
        await w.shot('reopened')
        await w.quit()
        assert before == {p: p.read_bytes() for p in folder.iterdir()}, 'a music file has changed'
        print(browser.browser_type.name, f'two playlists sorted by hand, a kill, the same order and covers again; '
              f'{busy} news about songs during the sorting')


async def main():
    async with async_playwright() as pw:
        for engine in [pw.webkit, pw.chromium]:
            if len(sys.argv) > 1 and engine.name != sys.argv[1]:
                continue
            browser = await engine.launch(executable_path=os.getenv('DECKS_CHROMIUM') if engine == pw.chromium else None)
            await run(browser)
            await browser.close()


if __name__ == '__main__':
    asyncio.run(main())
