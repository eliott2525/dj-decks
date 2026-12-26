"""From a correction in the window to the sound of the player: the real page, the real Rust program, a new folder and
the real `deck-play`. Only the Mac's own folder panel is replaced, by a file that says what was picked.

DECK_PLAY says where the built `deck-play` is. SHOTS=FOLDER keeps pictures of the dialog. All sound is calculated."""
import asyncio
import json
import os
from pathlib import Path
import signal
import tempfile
import time
from sounds import everything, make, play
from playwright.async_api import async_playwright, expect

APP = Path(__file__).resolve().parents[1]
# WebKit says this once when the list gets another height in the middle of a frame, and draws it with the next one.
# `Window.still` proves that it ends there. Every other error of the page fails the test.
LATE = 'ResizeObserver loop completed with undelivered notifications.'
# Whether every part keeps its place and size for 30 frames, after two frames to get there.
STILL = """() => new Promise(done => {
  const parts = Array.from(document.querySelectorAll('dialog, dialog *, #notice, #progress, #browser, #columns, #list'))
  const sizes = () => JSON.stringify(parts.map(part => {
    const { x, y, width, height } = part.getBoundingClientRect()
    return [x, y, width, height]
  }))
  requestAnimationFrame(() => requestAnimationFrame(() => {
    const first = sizes()
    let frames = 0
    const next = () => {
      if (sizes() !== first) done(false)
      else if (++frames === 30) done(true)
      else requestAnimationFrame(next)
    }
    next()
  }))
})"""
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port, exportTo:port}}})
"""


class Window:
    """One run of the program, with its page."""
    # The file of the AI model, for a run with it.
    model = []

    def hear(self, reply):
        """Everything that the program says comes through here before the page gets it."""

    def __init__(self, browser, root):
        self.browser, self.root = browser, root
        # What happens to the program at its first progress of a stage: the stage and a signal.
        self.trap, self.trapped = None, asyncio.Event()
        self.stages, self.errors, self.slowest = [], [], 0
        # The test has closed the way to the program.
        self.over = False

    async def __aenter__(self):
        self.child = await asyncio.create_subprocess_exec(
            APP / 'target/debug/decks-prep', '--test-fixture', self.root, *self.model,
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, limit=8 << 20)
        self.page = await self.browser.new_page(viewport={'width': 960, 'height': 560})
        self.page.set_default_timeout(10000)
        self.page.on('pageerror', lambda error: self.errors.append(str(error)))
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        await self.page.goto((APP / 'ui/index.html').as_uri())
        self.receiver = asyncio.create_task(self.receive())
        self.at = self.page.locator
        return self

    async def __aexit__(self, kind, *_):
        # A trap that never went off has killed nobody. The program then still waits for its input to end.
        killed = self.trapped.is_set() and self.trap is not None and self.trap[1] == signal.SIGKILL
        # os.kill, because asyncio would first ask whether the program has ended, and then lose how it ended.
        if not killed and self.child.returncode is None:
            os.kill(self.child.pid, signal.SIGCONT)
        self.over = True
        self.child.stdin.close()
        await self.receiver
        code = await self.child.wait()
        await self.page.close()
        if kind is None:
            assert not [error for error in self.errors if error != LATE], self.errors
            assert code == (-signal.SIGKILL if killed else 0), code

    async def send(self, message):
        # The page doesn't know that the test is over, and still asks where the decks are.
        if self.over:
            return
        self.child.stdin.write((message + '\n').encode())
        await self.child.stdin.drain()

    async def receive(self):
        while line := await self.child.stdout.readline():
            reply = json.loads(line)
            self.hear(reply)
            if 'progress' in reply:
                stage = reply['progress']['stage']
                self.stages.append(stage)
                if self.trap and self.trap[0] == stage and not self.trapped.is_set():
                    os.kill(self.child.pid, self.trap[1])
                    self.trapped.set()
            await self.page.evaluate('message => window.decks.receive(message)', reply)

    async def idle(self):
        await expect(self.at('#progress')).to_be_hidden(timeout=120000)

    async def still(self):
        """The layout has settled: nothing moves any more, and no notice of a late size keeps coming."""
        assert await self.page.evaluate(STILL), 'the layout keeps moving'
        before = len(self.errors)
        assert await self.page.evaluate(STILL), 'the layout keeps moving'
        assert len(self.errors) == before, self.errors[before:]

    async def shot(self, name):
        if folder := os.environ.get('SHOTS'):
            await self.page.screenshot(path=Path(folder) / f'{name}.png')

    async def open(self):
        await self.at('#copy').click()
        await expect(self.at('#exportScope')).to_contain_text('track')

    async def choose(self, picked, says):
        (self.root / 'picked').write_text(str(picked))
        start = time.monotonic()
        await self.at('#exportPlace').click()
        await expect(self.at('#exportFolder')).to_contain_text(says)
        self.slowest = max(self.slowest, time.monotonic() - start)

    async def export(self, picked, name, tracks):
        await self.open()
        await self.choose(picked, f'Creates “{name}” in {picked}')
        await self.at('#exportStart').click()
        await expect(self.at('#export')).to_be_hidden()
        await expect(self.at('#message')).to_contain_text(f'{tracks} exported to {picked / name}', timeout=120000)
        await self.idle()


async def correct(w):
    """The owner says 120 BPM with the first beat at 0.501 s, where the program found no beats."""
    at, keys = w.at, w.page.keyboard
    await at('#search').fill('numbered')
    await at('#search').press('Enter')
    await keys.press('Enter')
    await expect(at('#title')).to_contain_text('Numbered')
    # The sound is noise, and the check on a Mac also counts on this.
    await expect(at('#apply')).to_have_text('Create grid at playhead')
    await expect(at('#position')).to_have_text('0:00.000')
    await at('#tempo').fill('120')
    await at('#tempo').press('Enter')
    await expect(at('#gridState')).to_have_text('Edited')
    await at('#later').click()
    await expect(at('#locate')).to_have_text('0:00.500')
    await at('#plus').click()
    await expect(at('#locate')).to_have_text('0:00.501')
    await at('#back').click()


async def held(w, out):
    """The mouse is already down on the button when the count arrives. The button stays there, and the click counts."""
    at, mouse = w.at, w.page.mouse
    (w.root / 'picked').write_text(str(out))
    # The program stands still, so that the count can't come before.
    os.kill(w.child.pid, signal.SIGSTOP)
    try:
        await at('#copy').click()
        await expect(at('#exportScope')).to_have_text('Counting tracks…')
        box = await at('#exportPlace').bounding_box()
        await mouse.move(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2)
        await mouse.down()
    finally:
        os.kill(w.child.pid, signal.SIGCONT)
    await expect(at('#exportMissing')).to_contain_text('Gone')
    assert await at('#exportPlace').bounding_box() == box, 'the button moved away under the mouse'
    await mouse.up()
    await expect(at('#exportFolder')).to_contain_text('Creates “Decks test”')
    await w.page.keyboard.press('Escape')
    await expect(at('#export')).to_be_hidden()


async def first(browser, root, out):
    """A correction, every refusal, a cancel and two exports."""
    source, left = root / 'source/Set', root / 'catalog/unfinished-export'
    async with Window(browser, root) as w:
        at = w.at
        await expect(at('#emptyAction')).to_be_visible()
        await at('#choose').click()
        await w.idle()
        await expect(at('#total')).to_have_text('4')
        await correct(w)
        (source / 'gone.wav').unlink()

        # The scope is there before anything can start, and so is what stays out.
        await w.open()
        await expect(at('#exportScope')).to_contain_text('3 tracks, ')
        await expect(at('#exportMissing')).to_contain_text('Gone')
        await expect(at('#exportStart')).to_be_disabled()
        await at('#exportPlace').click()
        await expect(at('#exportPlace')).to_be_enabled()
        await expect(at('#exportFolder')).to_be_empty()
        await expect(at('#exportStart')).to_be_disabled()
        await w.choose(out, 'Creates “Decks test”')
        await expect(at('#exportStart')).to_be_enabled()
        box = await at('#export').bounding_box()
        assert box['x'] >= 0 and box['y'] >= 0 and box['y'] + box['height'] <= 560, box
        assert await at('#export .body').evaluate('e => e.scrollWidth <= e.clientWidth')
        await w.shot('dialog')
        # The window gets larger and smaller around the open dialog. Each time it settles, and its buttons still work.
        for width, height in [(1400, 900), (960, 560), (1100, 640), (960, 560)]:
            await w.page.set_viewport_size({'width': width, 'height': height})
            await w.still()
            box = await at('#export').bounding_box()
            assert box['y'] >= 0 and box['y'] + box['height'] <= height and box['x'] + box['width'] <= width, box
            chosen, other = ('Set', 'All music') if width > 960 else ('All music', 'Set')
            boxes = at('#exportTracks')
            await boxes.get_by_label(chosen, exact=True).check()
            await expect(boxes.get_by_label(other, exact=True)).not_to_be_checked()
            await expect(at('#exportScope')).to_contain_text('3 tracks, ')
            await w.choose(out, 'Creates “Decks test”')
            await expect(at('#exportStart')).to_be_enabled()
            await w.still()
        # Without any track, nothing can start. The button for the place doesn't move.
        box = await at('#exportPlace').bounding_box()
        await at('#exportTracks').get_by_label('All music', exact=True).uncheck()
        await expect(at('#exportScope')).to_have_text('Choose all music, or one playlist or more.')
        await expect(at('#exportStart')).to_be_disabled()
        assert await at('#exportPlace').bounding_box() == box
        await at('#exportTracks').get_by_label('All music', exact=True).check()
        await expect(at('#exportStart')).to_be_enabled()
        # A refused place also takes back the one before.
        await w.choose(source, 'is a music folder of your library')
        await expect(at('#exportStart')).to_be_disabled()
        await w.still()
        await w.shot('refused')
        await w.choose(root / 'catalog', 'Decks keeps its own files')
        await w.choose(root / 'nowhere', 'can\'t be used')
        # Shortcuts of the list do nothing behind the dialog, and Escape leaves it.
        await w.page.keyboard.press('Escape')
        await expect(at('#export')).to_be_hidden()
        assert not any(out.iterdir()) and not left.exists()
        await held(w, out)

        # Cancel in the middle of the copying. The program stands still, so the window must not wait for it.
        await w.open()
        await w.choose(out, 'Creates “Decks test”')
        w.trap = ('Copying', signal.SIGSTOP)
        await at('#exportStart').click()
        await asyncio.wait_for(w.trapped.wait(), 30)
        await expect(at('#stage')).to_contain_text('Copying')
        await expect(at('#copy')).to_be_disabled()
        await expect(at('#choose')).to_be_disabled()
        await at('#search').fill('quiet')
        await expect(at('#quantity')).to_have_text('1 track')
        await w.still()
        await w.shot('copying')
        assert left.exists() and not any(out.iterdir())
        await at('#cancel').click()
        os.kill(w.child.pid, signal.SIGCONT)
        w.trap = None
        await expect(at('#message')).to_have_text('Export cancelled. Nothing was created.', timeout=60000)
        await w.idle()
        assert not any(out.iterdir()) and not left.exists()

        await w.export(out, 'Decks test', '3 tracks')
        await w.still()
        await w.shot('done')
        await at('#dismiss').click()
        await w.still()
        late = w.errors.count(LATE)
        print(f'The layout settled after every change. WebKit told of a late size {late} times in all')
        print(f'Each chosen folder was checked within {w.slowest:.2f} s')
        assert {'Checking', 'Comparing'} <= set(w.stages) and not left.exists()
        before = everything(out)
        assert [p.name for p in out.iterdir()] == ['Decks test'] and any('LIBRARY' in name for name in before), before
        play(out / 'Decks test', root)
        assert before == everything(out), 'the player only reads'

        # The next one is a new folder too, here with one playlist.
        await at('#playlists button').click()
        await w.export(out, 'Decks test 2', '3 tracks')
        after = everything(out)
        assert before.items() <= after.items(), 'the first export was changed'
        assert await w.page.evaluate('window.decksBeforeQuit()')


async def killed(browser, root, out):
    """The program dies in the middle of the copying, as in a power cut."""
    before = everything(out)
    async with Window(browser, root) as w:
        await expect(w.at('#total')).to_have_text('4')
        await w.open()
        await w.choose(out, 'Creates “Decks test 3”')
        w.trap = ('Copying', signal.SIGKILL)
        await w.at('#exportStart').click()
        await asyncio.wait_for(w.trapped.wait(), 30)
    assert before == everything(out) and len(list(out.iterdir())) == 2
    assert (root / 'catalog/unfinished-export').exists(), 'it was killed too late to say anything'


async def again(browser, root, out):
    """The next start clears what is left, and everything still works."""
    left = root / 'catalog/unfinished-export'
    async with Window(browser, root) as w:
        await expect(w.at('#total')).to_have_text('4')
        for _ in range(100):
            if not left.exists():
                break
            await asyncio.sleep(.1)
        assert not left.exists()
        await w.export(out, 'Decks test 3', '3 tracks')
        play(out / 'Decks test 3', root)
        # No export is ever found as new music.
        await w.at('#resume').click()
        await w.idle()
        await expect(w.at('#total')).to_have_text('4')
        assert await w.page.evaluate('window.decksBeforeQuit()')


async def run():
    with tempfile.TemporaryDirectory() as root:
        root = Path(root).resolve()
        source, out = root / 'source/Set', root / 'My exports'
        source.mkdir(parents=True)
        out.mkdir()
        make(source, large=200 << 20)
        kept = {name: hash for name, hash in everything(source).items() if name != 'gone.wav'}
        async with async_playwright() as pw:
            # The Mac app shows its page with WebKit.
            browser = await pw.webkit.launch()
            await first(browser, root, out)
            await killed(browser, root, out)
            await again(browser, root, out)
            await browser.close()
        assert kept == everything(source), 'the original files were changed'
    print('Test export: scope, refusals, cancel, kill, three new folders, search and playback passed')


if __name__ == '__main__':
    asyncio.run(run())
