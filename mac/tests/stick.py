"""From the new window to a stick, and from there to the player: the real page, the real Rust program, a real file system
and the real `deck-screen` and `deck-play`. `tests/page/music_out.py` has the window alone, with a pretend program.

    python tests/stick.py folder       a folder plays the stick. It needs nothing special
    python tests/stick.py FAT32        a pretend USB stick of the kernel with this format, or with exFAT. As root, and only
                                       on GitHub's own machines, because it makes and mounts disks. DECKS_RENTED=yes says
                                       that this is another machine that nobody keeps

What the owner does:
  1. The stick appears by itself. Two playlists go to it, while a deck plays and a playlist gets another name.
  2. An eject. The player finds both playlists in their order, with covers, the search and the corrected beat.
  3. Other playlists, and a cancel in the middle: the stick is as it was before.
  4. The same again, and the stick is pulled out in the middle. The player finds all of what it found before.
  5. It is put in again, and the copy goes on. The player finds the new playlists.
  6. A stick that is too full for the old and the new songs at once, one that is too full for the new ones, and one that
     can only be read.

DECK_SCREEN and DECK_PLAY say where the built programs are. SHOTS=FOLDER keeps pictures. DECKS_CHROMIUM=PROGRAM takes that
browser in place of WebKit. The sound is silence and noise."""
import asyncio
from contextlib import asynccontextmanager
import faulthandler
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import time
import traceback
import to_player
from export import APP, TRANSPORT, Window
from sounds import everything, play
from to_player import LISTS, SONGS, check, song
from playwright.async_api import async_playwright, expect

HOLIDAY = b'a picture of the owner' * 1000
LISTS['Big'] = ['India', 'Juliet', 'Kilo']
SONGS |= {'India': ('Ida', (30, 90, 40), 11), 'Juliet': ('Ida', (120, 30, 80), 12), 'Kilo': ('Kaj', (70, 70, 200), 13)}
to_player.LARGE += LISTS['Big']


def run(*words):
    done = subprocess.run(list(map(str, words)), capture_output=True, text=True, timeout=60)
    assert done.returncode == 0, (words, done.stdout, done.stderr)
    return done.stdout.strip()


class Folder:
    """A folder that plays a stick. Nobody can repair or eject it, and to pull it out is to rename it."""
    def __init__(self, root, _):
        self.top, self.away, self.sticks = root / 'MY STICK', root / 'in a pocket', root / 'sticks'
        self.top.mkdir()
        self.owner()

    def owner(self):
        (self.top / 'holiday.jpg').write_bytes(HOLIDAY)

    def say(self, **more):
        line = json.dumps({'path': str(self.top), 'format': 'exFAT', **more})
        self.sticks.write_text(line + '\n')

    def plug(self, read_only=False):
        if self.away.exists():
            self.away.rename(self.top)
        self.say(locked=read_only)

    def pull(self):
        self.top.rename(self.away)

    def ejected(self):
        assert not self.top.exists()
        self.top.with_suffix('.ejected').rename(self.away)

    def leave_free(self, size):
        self.say(free=size)

    def end(self):
        pass


class Usb:
    """The pretend USB stick of the kernel: a disk in the memory of the computer, on which nobody else has anything."""
    def __init__(self, root, kind):
        github = os.getenv('GITHUB_ACTIONS') == 'true' and os.getenv('RUNNER_ENVIRONMENT') == 'github-hosted'
        assert (github or os.getenv('DECKS_RENTED') == 'yes') and os.getuid() == 0
        self.kind, self.top, self.sticks = kind, root / 'media/MY STICK', root / 'sticks'
        self.top.mkdir(parents=True)
        self.gone()
        run('modprobe', '-a', 'vfat', 'exfat', 'sd_mod')
        run('modprobe', 'scsi_debug', 'removable=1', 'dev_size_mb=900', 'num_parts=1')
        device = self.device()
        if kind == 'FAT32':
            run('mkfs.vfat', '-F', '32', '-n', 'MY STICK', device)
        else:
            run('mkfs.exfat', '-L', 'MY STICK', device)
        run('udevadm', 'settle')
        self.mount()
        self.owner()
        run('sync')

    owner = Folder.owner

    def disk(self):
        """The model is always the same, so it can't be a real disk."""
        for _ in range(100):
            for disk in Path('/sys/block').iterdir():
                model = disk / 'device/model'
                if model.exists() and model.read_text().strip() == 'scsi_debug' and Path(f'/dev/{disk.name}1').exists():
                    return disk
            time.sleep(.1)
        raise AssertionError('the pretend stick doesn\'t come')

    @staticmethod
    def gone():
        """Takes the pretend stick out of the kernel, also one that a test left behind when it was broken off."""
        for _ in range(100):
            if not Path('/sys/module/scsi_debug').exists():
                return
            for line in Path('/proc/mounts').read_text().splitlines():
                model = Path('/sys/block') / Path(line.split()[0]).name[:3] / 'device/model'
                if line.startswith('/dev/sd') and model.exists() and model.read_text().strip() == 'scsi_debug':
                    run('umount', '-l', line.split()[0])
            left = subprocess.run(['modprobe', '-r', 'scsi_debug'], capture_output=True, text=True, timeout=60)
            time.sleep(.1)
        raise AssertionError(f'a pretend stick is still in use: {left.stderr}')

    def device(self):
        return f'/dev/{self.disk().name}1'

    def mount(self, how='rw'):
        # Without `utf8`, FAT32 spoils all names with accents (rule S12 of `library/SPEC.md`).
        kind, names = {'FAT32': ('vfat', ',utf8=1,shortname=mixed'), 'exFAT': ('exfat', '')}[self.kind]
        run('mount', '-t', kind, '-o', how + names, self.device(), self.top)

    @staticmethod
    def put_in():
        for host in Path('/sys/class/scsi_host').iterdir():
            if (host / 'proc_name').read_text().strip() == 'scsi_debug':
                (host / 'scan').write_text('- - -')

    def plug(self, read_only=False):
        if not os.path.ismount(self.top):
            self.put_in()
            self.mount('ro' if read_only else 'rw')
        self.sticks.write_text(f'{self.top}\n')

    def pull(self):
        # A Mac takes the folder away at once. Then the disk itself goes.
        disk = self.disk()
        run('umount', '-l', self.top)
        (disk / 'device/delete').write_text('1')

    def ejected(self):
        assert not os.path.ismount(self.top)
        # The file system is a clean one.
        run('fsck.fat' if self.kind == 'FAT32' else 'fsck.exfat', '-n', self.device())

    def leave_free(self, size):
        room = os.statvfs(self.top)
        more = room.f_bavail * room.f_frsize - size
        # In pieces, as the program copies. Linux takes many minutes for one write of 600 MB on FAT32.
        with open(self.top / 'film.mov', 'wb') as film:
            for _ in range(more >> 20):
                film.write(bytes(1 << 20))
            os.fsync(film.fileno())

    def end(self):
        # Also after a failure, when something may still have a file open there.
        if os.path.ismount(self.top):
            run('umount', '-l', self.top)
        self.gone()


class Decks(Window):
    """The same program with the new page."""
    middle, changes = False, None

    async def __aenter__(self):
        self.child = await asyncio.create_subprocess_exec(
            APP / 'target/debug/decks-prep', '--test-fixture', self.root,
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, limit=8 << 20)
        self.page = await self.browser.new_page(viewport={'width': 1440, 'height': 900})
        self.page.set_default_timeout(10000)
        self.page.on('pageerror', lambda error: self.errors.append(str(error)))
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        await self.page.goto((APP / 'window/index.html').as_uri())
        self.receiver = asyncio.create_task(self.receive())
        self.at = self.page.locator
        # The place at the bottom of the sidebar, the dialog with the choice, and the dialog whatever it shows.
        self.side = self.at('#out')
        self.panel = self.page.get_by_role('dialog', name='Copy to a stick')
        self.sheet = self.at('#send')
        self.said = self.at('#say')
        await self.until('app.ready')
        return self

    async def __aexit__(self, kind, error, trace):
        if error:
            # At once. A program that hangs would keep the reason for itself.
            traceback.print_exception(error)
            await self.shot('stick-went-wrong')
        try:
            await asyncio.wait_for(super().__aexit__(kind, error, trace), 30)
        except TimeoutError:
            at = Path(f'/proc/{self.child.pid}')
            print('The program doesn\'t end:', *[f'{task.name} {(task / "wchan").read_text()}' for task in (at / 'task').iterdir()], sep='\n  ')
            self.child.kill()
            raise

    def hear(self, reply):
        for answer in reply.values():
            if isinstance(answer, dict) and 'listsGoing' in answer:
                self.changes = answer
        now = reply.get('copying')
        if self.middle and now and now['stage'] == 'Copying' and now['done'] >= 1:
            os.kill(self.child.pid, signal.SIGSTOP)
            self.middle = False
            self.stands.set()

    async def until(self, expression, seconds=20):
        end = time.monotonic() + seconds
        while not await self.page.evaluate(expression):
            assert time.monotonic() < end, f'After {seconds} seconds this still isn\'t true: {expression}'
            await asyncio.sleep(.02)

    async def ask(self, op, **args):
        return await self.page.evaluate('([op, args]) => app.change(op, args)', [op, args])

    async def look(self, *names):
        """Opens the choice for the stick, with exactly these playlists. Their names as the window has them."""
        await self.side.get_by_role('button', name='Copy to a stick').click()
        await self.choose(*names)
        order = await self.page.evaluate('app.playlists.map(one => one.name)')
        return [name for name in order if name in names]

    async def choose(self, *names):
        await expect(self.panel.get_by_role('radio', name='MY STICK')).to_be_checked()
        await self.looked()
        boxes = self.sheet.locator('.ticks')
        for name in names:
            await boxes.get_by_role('checkbox', name=name).check()
        for label in await boxes.locator('label').all():
            if await label.locator('span').text_content() not in names:
                await label.locator('input').uncheck()

    async def looked(self):
        await expect(self.sheet.locator('footer p')).not_to_have_text('Looking…')

    async def copy(self):
        """Begins it, and closes the dialog: the hands need the window. A small copy can be ready already, and then the
        dialog has other buttons."""
        await self.panel.get_by_role('button', name=re.compile('^(Copy .* songs?|Update)$')).click()
        await expect(self.panel).to_be_hidden()
        await self.page.keyboard.press('Escape')
        await expect(self.sheet).to_be_hidden()

    async def press(self, name):
        await self.sheet.get_by_role('button', name=name, exact=True).click()

    @asynccontextmanager
    async def in_the_middle(self):
        """Begins the copy. The program stands still while its second song is being copied, and goes on afterwards."""
        self.middle, self.stands = True, asyncio.Event()
        await self.copy()
        await asyncio.wait_for(self.stands.wait(), 60)
        yield
        os.kill(self.child.pid, signal.SIGCONT)

    async def ready(self):
        await expect(self.side).to_contain_text('Stick is ready', timeout=120000, use_inner_text=True)
        await self.side.get_by_role('button', name='Stick is ready').click()
        await expect(self.page.get_by_role('dialog', name='MY STICK is ready')).to_contain_text('Eject it before you pull it out.')


async def prepare(w):
    await w.page.get_by_role('button', name='Add music').click()
    await w.until(f'app.songs.size === {len(SONGS)} && [...app.songs.values()].every(song => song.waiting !== "analysis")', 120)
    ids = await w.page.evaluate('Object.fromEntries([...app.songs.values()].map(song => [song.title, song.id]))')
    for name, titles in LISTS.items():
        made = await w.ask('playlistMake', name=name)
        await w.ask('playlistAdd', id=made['made'], ids=[ids[title] for title in titles], twice=True)
    await w.ask('edit', id=ids['Numbered'], field='grid', value={'first': to_player.FIRST, 'bpm': 120, 'bar': True})
    return ids


async def journey(browser, root, stick, kind):
    async with Decks(browser, root) as w:
        ids = await prepare(w)

        # 1. In, and by itself.
        await expect(w.side).not_to_contain_text('MY STICK', use_inner_text=True)
        stick.plug()
        await expect(w.side).to_contain_text('MY STICK ·', timeout=5000, use_inner_text=True)
        order = await w.look('Warm-up', 'Peak')
        await expect(w.panel).to_contain_text(re.compile(r'5\s*songs are new'))
        await expect(w.panel).to_contain_text('FAT32, files up to 4 GB' if kind == 'FAT32' else 'exFAT, holds large files')
        await w.shot(f'stick-{kind}-1-plan')
        await w.page.evaluate('id => app.load(0, id)', ids['Golf'])
        await w.until('app.decks[0]')
        await w.page.evaluate('app.press(0, "play")')
        await w.until('app.moving(0)')
        await w.copy()
        await w.page.evaluate('() => { window.from = app.place(0) }')
        await w.ask('playlistName', id=await w.page.evaluate('app.playlists.find(one => one.name === "Not tonight").key'), name='Some day')
        await w.ready()
        assert await w.page.evaluate('app.place(0) > from'), 'the deck waited for the copy'
        await w.page.evaluate('app.decks[0].busy && app.press(0, "play")')
        await expect(w.sheet).to_contain_text(re.compile(r'5\s*songs in 2 playlists\s*5\s*of them are new'))
        await w.shot(f'stick-{kind}-2-ready')

        # 2. Out, and to the player.
        await w.press('Eject')
        await expect(w.sheet).to_contain_text('You can pull MY STICK out now', timeout=30000)
        await expect(w.side).not_to_contain_text('MY STICK', use_inner_text=True)
        stick.ejected()
        await w.press('Done')
        stick.plug()
        await expect(w.side).to_contain_text('MY STICK ·', timeout=5000, use_inner_text=True)
        play(stick.top, root)
        check(root, stick.top, order, to_player.FIRST, ['Echo', 'Hotel'])
        before = everything(stick.top)
        print(f'1. and 2. {kind}: the player has {" and ".join(order)}, with the corrected beat')

        # 3. A cancel in the middle.
        async def again():
            order = await w.look('Peak', 'Later')
            await expect(w.panel).to_contain_text(re.compile(r'songs? (is|are) new'))
            await expect(w.panel).to_contain_text(re.compile(r'2\s*songs go away from the stick[\s\S]*1\s*playlist goes away from the stick'))
            return order
        await again()
        async with w.in_the_middle():
            await w.side.get_by_role('button', name='Stop').click()
        await expect(w.said).to_contain_text('Stopped. MY STICK is as it was before.', timeout=60000)
        await expect(w.side).to_contain_text('MY STICK ·', use_inner_text=True)
        assert everything(stick.top) == before, 'the cancel left something'
        print(f'3. {kind}: after a cancel in the middle, each file is as it was before')

        # 4. Pulled out in the middle.
        await again()
        async with w.in_the_middle():
            stick.pull()
        await expect(w.side).to_contain_text('Not finished', timeout=60000, use_inner_text=True)
        await w.side.get_by_role('button', name='Show').click()
        await expect(w.sheet).to_contain_text(re.compile(r'was pulled out\s*\d+ of \d+ songs? (was|were) copied\. A player still finds on it what was there before\.'))
        go = w.sheet.get_by_role('button', name='Go on')
        await expect(go).to_be_disabled()
        await w.shot(f'stick-{kind}-3-pulled')
        assert not stick.top.exists() or not any(stick.top.iterdir()), 'it was written on the computer instead'
        stick.plug()
        await expect(go).to_be_enabled(timeout=5000)
        check(root, stick.top, order, to_player.FIRST, ['Echo', 'Hotel'])
        now = everything(stick.top)
        assert all(now.get(name) == was for name, was in before.items()), 'something of before is other now'
        print(f'4. {kind}: pulled out in the middle, the player still has {" and ".join(order)}')

        # 5. It goes on by itself, because nothing else would go than what the owner has seen.
        await go.click()
        await expect(w.page.get_by_role('dialog', name='MY STICK is ready')).to_be_visible(timeout=120000)
        # A real stick can lose what was only just written.
        assert w.changes['waiting'] or kind != 'folder', 'nothing was left of the copy that was broken off'
        await w.shot(f'stick-{kind}-4-went-on')
        order = await w.page.evaluate('app.playlists.map(one => one.name).filter(name => ["Peak", "Later"].includes(name))')
        check(root, stick.top, order, to_player.FIRST, ['Alpha', 'Bravo', 'Hotel'])
        print(f'5. {kind}: the copy went on ({w.changes["waiting"]} songs were there already, {w.changes["copy"]} came), and the player has {" and ".join(order)}')
        await w.press('Done')

        # 6. Too full. The three songs of `Big` take 200 MB, and so do those of `Later` that go.
        stick.leave_free(100_000_000)
        if kind == 'folder':
            await expect(w.side).to_contain_text('100 MB free', use_inner_text=True)
        await w.look('Big')
        await expect(w.panel).to_contain_text('The old and the new songs don’t fit at once', timeout=20000)
        await w.shot(f'stick-{kind}-5-in-parts')
        await w.panel.get_by_role('button', name='Take the old songs off first').click()
        await expect(w.page.get_by_role('dialog', name='MY STICK is ready')).to_be_visible(timeout=120000)
        await w.press('Done')
        if kind != 'folder':
            assert (stick.top / 'film.mov').exists()
            await w.look('Big', 'Peak', 'Later')
            await expect(w.panel).to_contain_text(re.compile(r'MY STICK is too full\s*\d.* must be free'), timeout=20000)
            await expect(w.panel.get_by_role('button', name=re.compile('^Copy'))).to_be_disabled()
            await w.page.keyboard.press('Escape')
            check_big(root, stick.top)
        before = everything(stick.top)
        stick.pull()
        await expect(w.side).not_to_contain_text('MY STICK', use_inner_text=True)
        stick.plug(read_only=True)
        await expect(w.side).to_contain_text('MY STICK can’t be used', timeout=5000, use_inner_text=True)
        await w.at('#copy').click()
        await expect(w.panel).to_contain_text('It can only be read now', timeout=5000)
        await expect(w.panel.get_by_role('radio', name='MY STICK')).to_be_disabled()
        assert everything(stick.top) == before
        assert (stick.top / 'holiday.jpg').read_bytes() == HOLIDAY
        print(f'6. {kind}: too full and read only are said before')
        assert await w.page.evaluate('decksBeforeQuit()')


def check_big(root, top):
    with to_player.Player(top, root) as player:
        to_player.ready(player)
        assert player.songs('Big') == LISTS['Big']


async def main(kind):
    with tempfile.TemporaryDirectory(prefix='decks-stick-') as folder:
        root = Path(folder).resolve()
        source = root / 'source/Set'
        source.mkdir(parents=True)
        for title in SONGS:
            (source / f'{title}.wav').write_bytes(song(title))
        music = everything(source)
        stick = (Folder if kind == 'folder' else Usb)(root, kind)
        try:
            async with async_playwright() as pw:
                chromium = os.environ.get('DECKS_CHROMIUM')
                browser = await (pw.chromium.launch(executable_path=chromium) if chromium else pw.webkit.launch())
                await journey(browser, root, stick, kind)
                await browser.close()
            assert everything(source) == music, 'the music of the owner has changed'
        finally:
            stick.end()


if __name__ == '__main__':
    # Where it stands, when it stands still.
    faulthandler.dump_traceback_later(420, exit=True)
    asyncio.run(main(sys.argv[1]))
