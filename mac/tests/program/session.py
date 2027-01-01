"""What the tests of the new window with the real program share. The page runs in WebKit and in Chromium, pipes stand in
for the bridge of the Mac window, and pretend sound cards measure what comes out.

Every file beside this one is a test of its own, and GitHub runs all of them. Each function in it that begins with `test_`
gets a fresh program with a library of three songs: Alpha (120 BPM, low and loud), Beta (125 BPM, high and half as loud)
and Gamma (120 BPM, 12 seconds). Their beats are saved already.

    python tests/program/mix.py            both browsers
    BROWSERS=webkit python tests/program/mix.py transition

DECKS_PROGRAM is the program, when it isn't the one in target/debug. DECKS_PICTURES is a folder for pictures.
"""
import array
import asyncio
import json
import math
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time
import traceback
import wave
from playwright.async_api import async_playwright, expect

MAC = Path(__file__).resolve().parents[2]
PROGRAM = os.getenv('DECKS_PROGRAM', MAC / 'target/debug/decks-prep')
PICTURES = os.getenv('DECKS_PICTURES')
RATE = 44100
TRANSPORT = """
const port = { postMessage: raw => window.postToLibrary(raw) }
Object.defineProperty(window, 'webkit', { value: { messageHandlers: { library: port, choose: port, exportTo: port } } })
"""


def sound(path, seconds, bpm, tone, loud):
    """A note that starts again on each beat, the same on both sides."""
    frames = round(RATE * 60 / bpm)
    beat = array.array('h')
    for i in range(frames):
        t = i / RATE
        n = round(32767 * loud * (.3 + .7 * math.exp(-9 * t)) * math.sin(2 * math.pi * tone * t))
        beat.extend((n, n))
    data = beat.tobytes() * math.ceil(seconds * RATE / frames)
    with wave.open(str(path), 'wb') as out:
        out.setparams((2, 2, RATE, 0, 'NONE', ''))
        out.writeframes(data)


class Program:
    """The program alone. `receive` gets each message that it sends."""

    async def start(self, root):
        self.root = Path(root)
        self.child = await asyncio.create_subprocess_exec(PROGRAM, '--test-fixture', root, stdin=asyncio.subprocess.PIPE,
                                                          stdout=asyncio.subprocess.PIPE, limit=64 << 20)
        self.answers, self.number = {}, 0
        self.reader = asyncio.create_task(self.read())
        return self

    async def read(self):
        while line := await self.child.stdout.readline():
            await self.receive(json.loads(line))

    async def receive(self, message):
        if waiting := self.answers.pop(message.get('number'), None):
            waiting.set_result(message)

    async def write(self, line):
        self.child.stdin.write((line + '\n').encode())
        await self.child.stdin.drain()

    async def call(self, op, **args):
        self.number += 1
        self.answers[self.number] = answer = asyncio.get_running_loop().create_future()
        await self.write(json.dumps({'session': 1, 'number': self.number, 'op': op, 'args': args}))
        message = await asyncio.wait_for(answer, 120)
        assert 'error' not in message, (op, message)
        return message['result']

    async def end(self):
        self.child.stdin.close()
        await asyncio.wait_for(self.reader, 20)
        code = await self.child.wait()
        assert code == 0, f'The program ended with {code}'


class Session(Program):
    """The program with the window in front of it."""

    async def open(self, browser, root):
        await self.start(root)
        self.asked, self.errors = [], []
        self.page = await browser.new_page(viewport={'width': 1440, 'height': 900})
        self.page.set_default_timeout(10000)
        self.page.on('pageerror', lambda error: 'ResizeObserver loop' in str(error) or self.errors.append(str(error)))
        self.page.on('console', lambda said: said.type == 'error' and self.errors.append(said.text))
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        await self.load_page()
        return self

    async def load_page(self):
        """Opens the page, or opens it again as WebKit does after a fault. The program goes on."""
        await self.page.goto((MAC / 'window/index.html').as_uri())
        await self.until('app.ready && app.state?.output')

    async def send(self, line):
        message = json.loads(line)
        self.asked.append((message['op'], message['args']))
        await self.write(line)

    async def receive(self, message):
        try:
            # During reload the HTML section named "decks" can appear on window before bridge.js.
            # A reply from the old session has no listener then. Still fail on a broken bridge.
            await self.page.evaluate("""message => {
                if (window.decks !== document.getElementById('decks')) window.decks?.receive(message)
            }""", message)
        except Exception as error:
            # A page that is being replaced can't listen.
            if not any(word in str(error) for word in ('navigat', 'destroyed', 'closed')):
                raise

    def ask(self, op, **args):
        return self.page.evaluate('([op, args]) => decks.call(op, args)', [op, args])

    async def until(self, expression, seconds=10):
        end = time.monotonic() + seconds
        while not await self.page.evaluate(expression):
            assert time.monotonic() < end, f'After {seconds} seconds this still isn\'t true: {expression}'
            await self.page.wait_for_timeout(20)

    async def load(self, deck, title):
        await self.page.evaluate("""([deck, title]) =>
            app.load(deck, [...app.songs.values()].find(song => song.title === title).id)""", [deck, title])
        await self.until(f'app.decks[{deck}]?.title === "{title}"')

    async def heard(self, seconds=.7):
        """The loudest number on each of four output channels. The sounds repeat within this time."""
        await self.page.wait_for_timeout(150)
        await self.ask('mixTest')
        await self.page.wait_for_timeout(int(seconds * 1000))
        return await self.ask('mixTest')

    async def picture(self, name):
        if PICTURES:
            await self.page.screenshot(path=str(Path(PICTURES) / f'program-{Path(sys.argv[0]).stem}-{name}.png'))

    async def quit(self):
        """As the Mac does it: the page saves what is left, and then the program ends."""
        assert await self.page.evaluate('decksBeforeQuit()'), await self.page.locator('#say').inner_text()
        assert not self.errors, self.errors
        await self.end()
        await self.page.close()


def near(got, *want):
    """Within a sixth of what is expected. Silence must be exactly nothing."""
    for one, two in zip(got, want):
        assert one == 0 if two == 0 else abs(one - two) < two / 6, (got, want)


async def library(root):
    """Three songs that are analysed, with their beats. Every test begins with a copy of it."""
    music = root / 'source'
    music.mkdir(parents=True)
    sound(music / 'Alpha.wav', 90, 120, 110.25, .8)
    sound(music / 'Beta.wav', 90, 125, 441, .4)
    sound(music / 'Gamma.wav', 12, 120, 220.5, .6)
    program = await Program().start(root)
    await program.call('choose')
    ids = {track['title']: track['id'] for track in (await program.call('list'))['tracks']}
    for title, bpm in [('Alpha', 120), ('Beta', 125), ('Gamma', 120)]:
        await program.call('edit', id=ids[title], field='grid', value={'first': 0, 'bpm': bpm, 'bar': True})
    await program.call('drain')
    await program.end()


async def everything(tests, names):
    chosen = [test for name, test in tests.items()
              if name.startswith('test_') and (not names or any(word in name for word in names))]
    if not chosen:
        sys.exit(f'No test has {names} in its name.')
    failed = []
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder).resolve()
        await library(folder / 'all')
        async with async_playwright() as playwright:
            for kind in os.getenv('BROWSERS', 'webkit,chromium').split(','):
                browser = await getattr(playwright, kind).launch()
                for test in chosen:
                    root, start, s = folder / f'{kind}-{test.__name__}', time.monotonic(), Session()
                    shutil.copytree(folder / 'all', root)
                    s.again = lambda: Session().open(browser, root)
                    try:
                        await asyncio.wait_for(s.open(browser, root), 40)
                        await asyncio.wait_for(test(s), 90)
                        print(f'ok      {kind:9}{test.__name__[5:]}, {time.monotonic() - start:.1f} s', flush=True)
                    except Exception:
                        failed.append(f'{kind} {test.__name__}')
                        print(f'FAILED  {kind:9}{test.__name__[5:]}\n{traceback.format_exc()}', flush=True)
                        if s.errors:
                            print('The page said:', *s.errors[:5], sep='\n  ', flush=True)
                        if PICTURES:
                            await s.page.screenshot(path=str(Path(PICTURES) / f'failed-{test.__name__}-{kind}.png'))
                        s.child.kill()
                await browser.close()
    if failed:
        sys.exit('Failed: ' + ', '.join(failed))
    print(f'Nothing failed in {len(chosen)} tests')


def run(tests):
    asyncio.run(everything(tests, sys.argv[1:]))
