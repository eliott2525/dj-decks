"""From a correction in the window to the sound of the player: the real page, the real Rust program, a new folder and the
real `deck-play`. Only the Mac's own folder panel is replaced, by a file that says what was picked.

DECK_PLAY says where the built `deck-play` is. SHOTS=FOLDER keeps pictures of the dialog. All sound is calculated here."""
import array
import asyncio
import hashlib
import json
import os
from pathlib import Path
import signal
import struct
import subprocess
import tempfile
from playwright.async_api import async_playwright, expect

APP = Path(__file__).resolve().parents[1]
RATE = 48000
SECONDS = 12
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port, exportTo:port}}})
"""


def chunk(name, content):
    return name + struct.pack('<I', len(content)) + content


def wav(title, frames, extra=b''):
    """32-bit floats, so that every frame arrives bit for bit."""
    info = b'INFO' + chunk(b'INAM', title.encode().ljust(16))
    parts = [chunk(b'fmt ', struct.pack('<HHIIHH', 3, 2, RATE, RATE * 8, 8, 32)), chunk(b'LIST', info)]
    if extra:
        parts.append(chunk(b'junk', extra))
    return chunk(b'RIFF', b'WAVE' + b''.join(parts) + chunk(b'data', frames.tobytes()))


def numbered():
    """Each frame says which one it is."""
    out = array.array('f')
    for n in range(SECONDS * RATE):
        out.extend(((n & 0xfff) / 8192 + 1 / 16, -(n >> 12) / 8192 - 1 / 16))
    return out


def number(left, right):
    low, high = (left - 1 / 16) * 8192, (-right - 1 / 16) * 8192
    whole = low.is_integer() and high.is_integer() and 0 <= low < 4096 and 0 <= high < 4096
    return int(high) << 12 | int(low) if whole else None


def everything(folder):
    return {str(p.relative_to(folder)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(folder.rglob('*')) if p.is_file()}


class Window:
    """One run of the program, with its page."""

    def __init__(self, browser, root):
        self.browser, self.root = browser, root
        # What happens to the program at its first progress of a stage: the stage and a signal.
        self.trap, self.trapped = None, asyncio.Event()
        self.stages, self.errors = [], []

    async def __aenter__(self):
        self.child = await asyncio.create_subprocess_exec(
            APP / 'target/debug/decks-prep', '--test-fixture', self.root,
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
        if self.child.returncode is None:
            self.child.send_signal(signal.SIGCONT)
            self.child.stdin.close()
        await self.receiver
        code = await self.child.wait()
        await self.page.close()
        if kind is None:
            assert not self.errors, self.errors
            assert code == (-signal.SIGKILL if self.trap else 0), code

    async def send(self, message):
        self.child.stdin.write((message + '\n').encode())
        await self.child.stdin.drain()

    async def receive(self):
        while line := await self.child.stdout.readline():
            reply = json.loads(line)
            if 'progress' in reply:
                stage = reply['progress']['stage']
                self.stages.append(stage)
                if self.trap and self.trap[0] == stage and not self.trapped.is_set():
                    self.child.send_signal(self.trap[1])
                    self.trapped.set()
            await self.page.evaluate('message => window.decks.receive(message)', reply)

    async def idle(self):
        await expect(self.at('#progress')).to_be_hidden(timeout=120000)

    async def shot(self, name):
        if folder := os.environ.get('SHOTS'):
            await self.page.screenshot(path=Path(folder) / f'{name}.png')

    async def open(self):
        await self.at('#copy').click()
        await expect(self.at('#exportScope')).to_contain_text('track')

    async def choose(self, picked, says):
        (self.root / 'picked').write_text(str(picked))
        await self.at('#exportPlace').click()
        await expect(self.at('#exportFolder')).to_contain_text(says)

    async def export(self, picked, name, tracks):
        await self.open()
        await self.choose(picked, f'Creates “{name}” in {picked}')
        await self.at('#exportStart').click()
        await expect(self.at('#export')).to_be_hidden()
        await expect(self.at('#message')).to_contain_text(f'{tracks} exported to {picked / name}', timeout=120000)
        await self.idle()


def deck_play(*words, codes=(0,)):
    done = subprocess.run([os.environ['DECK_PLAY'], *map(str, words)], capture_output=True, text=True, timeout=120)
    assert done.returncode in codes, (words, done.returncode, done.stdout, done.stderr)
    return done.stdout + done.stderr


def play(folder, root):
    """Finds and plays the corrected track, with a loop of 4 beats. Its beginning has to be on the owner's grid."""
    listed = deck_play('find', folder, 'numbered')
    assert 'Numbered' in listed and '120.00' in listed and 'Quiet' not in listed, listed
    script, sound, report = root / 'script.txt', root / 'sound.wav', root / 'report.json'
    script.write_text('0 key-lock off\n0.1 play\n1.62 loop 4\n6 end\n')
    # 1 only says that a block was late, and that says something about this computer.
    text = deck_play('run', '--runs', 1, '--script', script, '--save', sound, '--json', report,
                     '--stick', folder, 'numbered', codes=(0, 1))
    told = json.loads(report.read_text())
    assert told['track']['grid'] == {'bpm': 120, 'first': .501, 'bar': True, 'from': 'owner', 'doubts': []}, told['track']
    assert told['stick']['file'] == 'whole' and told['missing_frames'] == 0 and 'your correction' in text, text
    data = sound.read_bytes()
    frames = array.array('f', data[data.index(b'data') + 8:])
    heard = [n for n in map(number, frames[::2], frames[1::2]) if n is not None]
    # Where two places are blended, a number can come out by accident. A real one has its next one behind it.
    heard = [a for a, b in zip(heard, heard[1:]) if b == a + 1]
    back = [(a, b) for a, b in zip(heard, heard[1:]) if b < a]
    assert back, 'the loop never went back'
    for _, to in back:
        assert (to - round(.501 * RATE)) % (RATE // 2) == 0, back
    print(f'deck-play looped from frame {back[0][0]} back to frame {back[0][1]}, on the corrected grid')


async def correct(w):
    """The owner says 120 BPM with the first beat at 0.501 s, whatever the program found."""
    at, keys = w.at, w.page.keyboard
    await at('#search').fill('numbered')
    await at('#search').press('Enter')
    await keys.press('Enter')
    await expect(at('#title')).to_contain_text('Numbered')
    await at('#overview').focus()
    for _ in range(SECONDS + 1):
        await keys.press('ArrowLeft')
    await expect(at('#position')).to_have_text('0:00.000')
    if await at('#set').is_visible():
        await at('#set').click()
        await expect(at('#locate')).to_have_text('0:00.000')
    await at('#tempo').fill('120')
    await at('#tempo').press('Enter')
    await expect(at('#gridState')).to_have_text('Edited')
    await at('#later').click()
    await expect(at('#locate')).to_have_text('0:00.500')
    await at('#plus').click()
    await expect(at('#locate')).to_have_text('0:00.501')
    await at('#back').click()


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
        # A refused place also takes back the one before.
        await w.choose(source, 'is a music folder of your library')
        await expect(at('#exportStart')).to_be_disabled()
        await w.shot('refused')
        await w.choose(root / 'catalog', 'Decks keeps its own files')
        await w.choose(root / 'nowhere', 'can\'t be used')
        # Shortcuts of the list do nothing behind the dialog, and Escape leaves it.
        await w.page.keyboard.press('Escape')
        await expect(at('#export')).to_be_hidden()
        assert not any(out.iterdir()) and not left.exists()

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
        await w.shot('copying')
        assert left.exists() and not any(out.iterdir())
        await at('#cancel').click()
        w.child.send_signal(signal.SIGCONT)
        w.trap = None
        await expect(at('#message')).to_have_text('Export cancelled. Nothing was created.', timeout=60000)
        await w.idle()
        assert not any(out.iterdir()) and not left.exists()

        await w.export(out, 'Decks test', '3 tracks')
        await w.shot('done')
        assert 'Checking' in w.stages and not left.exists()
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
        silence = array.array('f', bytes(4 * RATE * 8))
        (source / 'numbered.wav').write_bytes(wav('Numbered', numbered()))
        (source / 'quiet.wav').write_bytes(wav('Quiet', silence))
        (source / 'gone.wav').write_bytes(wav('Gone', silence[:3 * RATE * 2]))
        # Large enough that a copy of it can be interrupted.
        (source / 'large.wav').write_bytes(wav('Large', silence[:2 * RATE * 2], bytes(200 << 20)))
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


asyncio.run(run())
