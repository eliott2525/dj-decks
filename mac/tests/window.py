"""A real Rust session behind the local UI. Only the Mac picker and delivery are replaced."""
import asyncio
import json
import os
from pathlib import Path
import tempfile
import wave
from playwright.async_api import async_playwright, expect

APP = Path(__file__).resolve().parents[1]
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port}}})
"""


async def session(browser, root, reopen):
    args = [APP / 'target/debug/decks-prep', '--test-fixture', root]
    if reopen:
        args.append(os.environ['DECKS_MODEL'])
    child = await asyncio.create_subprocess_exec(*args, stdin=asyncio.subprocess.PIPE,
                                                 stdout=asyncio.subprocess.PIPE, limit=8 << 20)
    page = await browser.new_page()
    page.set_default_timeout(10000)
    errors, events = [], []
    page.on('pageerror', lambda error: errors.append(str(error)))

    async def send(message):
        child.stdin.write((message + '\n').encode())
        await child.stdin.drain()

    async def receive():
        while line := await child.stdout.readline():
            reply = json.loads(line)
            if 'progress' in reply:
                events.append(reply['progress']['stage'])
            await page.evaluate('message => window.decks.receive(message)', reply)

    await page.expose_function('postToLibrary', send)
    await page.add_init_script(TRANSPORT)
    await page.goto((APP / 'ui/index.html').as_uri())
    receiver = asyncio.create_task(receive())
    loc = page.locator
    try:
        if not reopen:
            await expect(loc('#emptyAction')).to_be_visible()
            await loc('#choose').click()
        await expect(loc('#progress')).to_be_hidden(timeout=120000)
        await expect(loc('#total')).to_have_text('2')
        await expect(loc('#playlists')).to_contain_text('Set')
        await loc('#review' if not reopen else '#all').click()
        await loc('#search').fill('quiet')
        await loc('#search').press('Enter')
        await page.keyboard.press('Enter')
        await expect(loc('#title')).to_contain_text('Quiet')
        if reopen:
            await expect(loc('#locate')).to_have_text('0:00.501')
            await expect(loc('#key')).to_have_value('Am')
            await expect(loc('#tempo')).to_have_value('120')
            await loc('#back').click()
            await loc('#resume').click()
            await expect(loc('#progress')).to_be_hidden(timeout=120000)
            await expect(loc('#notice')).to_be_hidden()
            assert 'Analysing' in events
            await loc('.row[aria-selected=true] canvas').click()
            await expect(loc('#locate')).to_have_text('0:00.501')
            await expect(loc('#key')).to_have_value('Am')
            await expect(loc('#tempo')).to_have_value('120')
            await expect(loc('#model')).to_be_hidden()
        else:
            assert 'Scanning' in events and 'Analysing' in events
            await expect(loc('#waveInfo')).to_be_empty()
            await loc('#tempo').fill('120')
            await loc('#tempo').press('Enter')
            await expect(loc('#gridState')).to_have_text('Edited')
            await page.keyboard.press('ArrowRight')
            await expect(loc('#locate')).to_have_text('0:00.500')
            await page.keyboard.press('Alt+ArrowRight')
            await expect(loc('#locate')).to_have_text('0:00.501')
            await loc('#key').select_option('Am')
            await expect(loc('#wheel')).to_have_text('8A')
            await expect(loc('#keyState')).to_have_text('Edited')
            await loc('#half').click()
            await expect(loc('#tempo')).to_have_value('60')
            await loc('#undoFocus').click()
            await expect(loc('#tempo')).to_have_value('120')
            # Real decoder, silent frames, real AudioContext and playhead.
            await loc('#loop').click()
            await expect(loc('#position')).not_to_have_text('0:00.501')
            await loc('#play').click()
            await expect(loc('#play')).to_have_text('Play')
            await loc('#overview').click(position={'x': 120, 'y': 10})
            await page.keyboard.press('Escape')
            await expect(loc('#search')).to_have_value('quiet')
            await expect(loc('.row[aria-selected=true]')).to_contain_text('Quiet')
            await loc('#warnings').click()
            await expect(loc('#results')).to_contain_text('Invalid.wav')
            await loc('#close').click()
            await expect(loc('#notice')).to_be_hidden()
        assert await page.evaluate('window.decksBeforeQuit()')
        assert not errors, errors
    finally:
        child.stdin.close()
        await receiver
        assert await child.wait() == 0
        await page.close()


async def run():
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / 'source/Set'
        folder.mkdir(parents=True)
        for seconds, name in [(4, 'Quiet'), (3, 'Still')]:
            with wave.open(str(folder / (name + '.wav')), 'wb') as out:
                out.setparams((1, 2, 44100, 0, 'NONE', ''))
                out.writeframes(bytes(seconds * 44100 * 2))
        (folder / 'Invalid.wav').write_bytes(b'broken header')
        before = {p: p.read_bytes() for p in folder.iterdir()}
        async with async_playwright() as pw:
            browser = await pw.chromium.launch()
            await session(browser, root, False)
            await session(browser, root, True)
            await browser.close()
        assert before == {p: p.read_bytes() for p in folder.iterdir()}
        print('Library, focus, silent playback, edits, undo, restart and analysis with model passed')


asyncio.run(run())
