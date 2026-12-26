"""The songs of the new window with the real program: real files with covers, that are made here. In `mac`:

    cargo build && python tests/songs.py [webkit|chromium]

It looks at the list and at the wall, sorts and searches, makes playlists with the mouse and the keyboard, kills the
program, and changes the cover inside a music file. DECKS_SHOTS is a folder for pictures.
"""
import asyncio
import os
from pathlib import Path
import sys
import tempfile
import time
from playwright.async_api import async_playwright, expect
import playlists
from playlists import APP, PROGRAM, TITLES, TRANSPORT, colour, song


class Window(playlists.Window):
    async def open(self, browser, root):
        self.child = await asyncio.create_subprocess_exec(str(PROGRAM), '--test-fixture', root, stdin=asyncio.subprocess.PIPE,
                                                          stdout=asyncio.subprocess.PIPE, limit=16 << 20)
        self.page = await browser.new_page(viewport={'width': 1440, 'height': 900})
        self.page.set_default_timeout(8000)
        self.errors, self.heard = [], []
        # WebKit says this when the first rows appear while the list is measured.
        self.page.on('pageerror', lambda error: 'ResizeObserver loop' in str(error) or self.errors.append(str(error)))
        self.page.on('console', lambda said: said.type == 'error' and self.errors.append(said.text))
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        await self.page.goto((APP / 'window/index.html').as_uri())
        self.receiver = asyncio.create_task(self.receive())
        self.loc = self.page.locator
        return self

    async def until(self, expression, seconds=10):
        end = time.monotonic() + seconds
        while not await self.page.evaluate(expression):
            assert time.monotonic() < end, f'{expression}, and the page shows {await self.titles()}'
            await asyncio.sleep(.02)

    async def titles(self):
        return await self.page.evaluate("""() => [...document.querySelectorAll('#sheet > [role=option]:not([hidden])')]
            .sort((a, b) => a.cell.n - b.cell.n).map(one => one.querySelector('b').textContent)""")

    def row(self, title):
        return self.loc('#sheet > [role=option]:visible', has=self.page.locator('b', has_text=title)).first

    async def covers(self, side, songs=TITLES):
        """The size and the colour of the cover in each row, as the page shows it, are those in its music file."""
        right = {t: [side, *colour(n)] for n, t in enumerate(songs) if n < len(songs) - 1}
        for _ in range(200):
            found = await self.page.evaluate("""() => Object.fromEntries([...document.querySelectorAll('#sheet > [role=option]:not([hidden])')].flatMap(row => {
                const image = row.querySelector('img'), canvas = document.createElement('canvas')
                if (!image.src || !image.complete || !image.naturalWidth) return []
                canvas.width = canvas.height = 1
                const context = canvas.getContext('2d')
                context.drawImage(image, 0, 0, 1, 1)
                return [[row.querySelector('b').textContent, [image.naturalWidth, ...context.getImageData(0, 0, 1, 1).data.slice(0, 3)]]]
            }))""")
            if found == right:
                return
            await asyncio.sleep(.05)
        raise AssertionError(f'{found} instead of {right}')

    async def order(self, name):
        await self.loc('#listSort').click()
        await self.loc('#listMenu button', has_text=name).click()

    async def carry(self, what, to, at=.1):
        a, b = await what.bounding_box(), await to.bounding_box()
        mouse = self.page.mouse
        await mouse.move(a['x'] + 90, a['y'] + a['height'] / 2)
        await mouse.down()
        await mouse.move(b['x'] + 90, b['y'] + b['height'] * at, steps=8)
        await mouse.up()

    async def shot(self, name):
        if folder := os.getenv('DECKS_SHOTS'):
            await self.page.screenshot(path=str(Path(folder) / f'real-{name}-{self.page.context.browser.browser_type.name}.png'))


async def run(browser):
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / 'source/Set'
        folder.mkdir(parents=True)
        for n in range(len(TITLES)):
            (folder / f'{n:02}.wav').write_bytes(song(n))
        # Right after a change, a file gets no copy of its cover yet.
        for file in folder.iterdir():
            os.utime(file, (1.7e9, 1.7e9))
        await asyncio.sleep(3)

        w = await Window().open(browser, root)
        loc, keys, row = w.loc, w.page.keyboard, w.row
        await expect(loc('#listNone')).to_contain_text('when you add music')
        await loc('button', has_text='Add music').first.click()
        await expect(loc('#count')).to_have_text(f'{len(TITLES)} songs', timeout=60000)
        await loc('#screens button', has_text='Library').click()
        await w.until('() => [...app.songs.values()].every(song => song.waiting !== "analysis")', 60)
        await w.covers(192)
        # What Decks isn't sure about, or didn't find, is no task for the owner.
        await expect(row('Dots').locator('.note')).to_be_hidden()
        await w.shot('list')

        # The program and the page together, in each order and both ways.
        for name in ['Title', 'Artist', 'BPM', 'Key', 'Date added']:
            await w.order(name)
            await w.until(f'() => document.querySelector("#listSort").textContent.startsWith("{name}")')
            await asyncio.sleep(.2)
            one = await w.titles()
            await w.order('Other way round')
            await asyncio.sleep(.2)
            other = await w.titles()
            assert sorted(one) == sorted(other) == sorted(TITLES), name
            if name in ('Title', 'Artist'):
                assert other == one[::-1], (one, other)
        await w.order('Title')
        await w.until('() => document.querySelector("#song-0 b").textContent === "Ålesund"')

        # A new playlist with the + of a row, then three songs together with the mouse.
        await row('Fjord').hover()
        await row('Fjord').locator('[data-add]').click()
        await loc('#listMenu').get_by_text('New playlist…').click()
        await keys.type('Warm-up')
        await keys.press('Enter')
        warm = loc('#lists').get_by_text('Warm-up', exact=True)
        await expect(warm).to_be_visible()
        await row('Cœur').locator('b').click()
        await row('Kilo').locator('b').click(modifiers=['Meta'])
        await row('Lima').locator('b').click(modifiers=['Meta'])
        await w.carry(row('Kilo'), warm, .5)
        await w.until('() => app.playlists.find(one => one.name === "Warm-up").ids.length === 4')
        await warm.click()
        await w.shows('Fjord', 'Cœur', 'Kilo', 'Lima')
        # The order by hand: with the mouse, and with keys that are faster than the program.
        await w.carry(row('Lima'), row('Fjord'))
        await w.shows('Lima', 'Fjord', 'Cœur', 'Kilo')
        for _ in range(5):
            await keys.press('Alt+ArrowDown')
        await keys.press('Alt+ArrowUp')
        # The same order was there for a moment on the way, so wait until all moves are answered.
        await w.page.evaluate('() => app.change("playlists", () => null)')
        await w.shows('Fjord', 'Cœur', 'Lima', 'Kilo')
        await keys.press('Shift+ArrowUp')
        await w.carry(row('Cœur'), row('Kilo'), .9)
        await w.shows('Fjord', 'Kilo', 'Cœur', 'Lima')
        await row('Fjord').locator('b').click()
        await keys.press('Backspace')
        await w.shows('Kilo', 'Cœur', 'Lima')

        # The search inside a playlist, and in all music.
        await keys.press('Meta+f')
        await keys.type('coe')
        await w.shows('Cœur')
        await keys.press('Escape')
        await w.shows('Kilo', 'Cœur', 'Lima')
        await loc('#lists').get_by_text('All music', exact=True).click()
        await keys.press('Meta+f')
        await keys.type('strasse')
        await w.shows('Straße')
        # Return takes the song, and the second one loads it.
        await keys.press('Enter')
        await keys.press('Enter')
        await w.until('() => app.decks[0] && app.songs.get(app.decks[0].id).title === "Straße"')
        await keys.press('Meta+f')
        await keys.press('Escape')

        # A short listen. The program opens the file, and the page plays it.
        await row('Dots').hover()
        await row('Dots').locator('.listen').click()
        await w.until('() => app.hearing && app.songs.get(app.hearing.id).title === "Dots" && app.hearing.time > .2')
        await row('Dots').locator('.listen').click()
        await w.until('() => !app.hearing')

        # The wall has sharp covers. Then the program is killed.
        await w.page.get_by_role('button', name='Covers', exact=True).click()
        # The covers in these files have 300 pixels, and nothing makes them larger.
        await w.covers(300)
        await w.shot('covers')
        copies = [one for one in (Path(root) / 'catalog/covers').iterdir()]
        assert len(copies) >= 2 * (len(TITLES) - 1), copies
        await w.kill()

        # One cover changes inside its music file, and its time of change is set back, as some programs do.
        new = colour(9)
        old, playlists.colour = playlists.colour, lambda n: new if n == 3 else colour(n)
        (folder / '03.wav').write_bytes(song(3))
        playlists.colour = old
        os.utime(folder / '03.wav', (1.7e9, 1.7e9))
        begun = time.monotonic()
        w = await Window().open(browser, root)
        await w.until('() => app.ready')
        await w.loc('#screens button', has_text='Library').click()
        await w.until('''() => { const row = [...document.querySelectorAll('.row')].find(one => one.querySelector('b').textContent === 'Dots')
            const image = row?.querySelector('img')
            if (!image?.complete || !image.naturalWidth) return false
            const canvas = document.createElement('canvas'), context = canvas.getContext('2d')
            context.drawImage(image, 0, 0, 1, 1)
            return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)].join() === '%s' }''' % ','.join(map(str, new)))
        shown = time.monotonic() - begun
        await w.loc('#lists').get_by_text('Warm-up', exact=True).click()
        await w.shows('Kilo', 'Cœur', 'Lima')
        await w.quit()
        print(f'{browser.browser_type.name}: the list, the wall, five orders, a playlist by hand, the search, a listen, a kill, '
              f'and a new cover in its file, {shown:.1f} s after the start')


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
