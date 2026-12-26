"""Music in with the real program: songs that are damaged, moved, renamed and deleted while Decks looks at them, and a
program that is killed in the middle. Then the same with the new window in front of it, in each browser.

Only the Mac's panel and Finder are replaced. The program reads what they would give from the files `chosen` and
`dropped`, with one path in each line. All sound is calculated here.

    python tests/music_in.py                 all of it
    python tests/music_in.py killed_anywhere only this one
"""
import asyncio
import json
import os
from pathlib import Path
import random
import re
import sys
import tempfile
import time
from passes import PROGRAM, Program, song

APP = Path(__file__).resolve().parents[1]
PICTURES = os.getenv('DECKS_PICTURES')
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port}}})
"""


def give(root, what, *paths):
    (root / what).write_text(''.join(f'{path}\n' for path in paths))


def waits(root):
    """What the program has written down to look at."""
    file = root / 'catalog/pending-folders.json'
    return json.loads(file.read_text()) if file.exists() else []


def places(program):
    return program.ask('music')


def changed_meanwhile(root):
    """While Decks looks and prepares, somebody tidies up the same folder."""
    folder, chance = root / 'source', random.Random(5)
    for n in range(24):
        song(folder, n, 6)
    p = Program(root, None)
    number = p.send('choose')
    p.until(lambda events: len(p.songs()) >= 3)
    ready = {event['song']['title'] for event in p.events if 'song' in event}
    others = [n for n in range(24) if f'{n:02}' not in ready]
    chance.shuffle(others)
    deleted, moved, cut, renamed = others[:3], others[3:6], others[6:9], others[9:12]
    (folder / 'Moved').mkdir()
    for n in deleted:
        (folder / f'{n:02}.wav').unlink()
    for n in moved:
        (folder / f'{n:02}.wav').rename(folder / 'Moved' / f'{n:02}.wav')
    for n in cut:
        file = folder / f'{n:02}.wav'
        # Long enough that each of them keeps a sound of its own.
        file.write_bytes(file.read_bytes()[:60000])
    for n in renamed:
        (folder / f'{n:02}.wav').rename(folder / f'New name {n:02}.wav')
    answer = p.answer(number)
    assert not answer['stopped'], answer
    told = answer['warnings']

    # The next look puts everything where it belongs.
    answer = p.ask('continue', look=True)
    assert not answer['stopped'] and not answer['warnings'], answer
    tracks = p.tracks()
    there = {title for title, track in tracks.items() if track['available']}
    # A song that was cut is another song now, with the same name. The old one has no file.
    lost = [track for track in p.ask('list')['tracks'] if not track['available']]
    assert len(lost) == len(deleted) + len(cut), lost
    whole = [track for track in p.ask('list')['tracks'] if track['available']]
    assert len(whole) == 24 - len(deleted) and not any(track['waiting'] for track in whole), whole
    assert {f'New name {n:02}' for n in renamed} <= there and {f'{n:02}' for n in moved} <= there, there
    missing = places(p)['missing']
    assert {one['id'] for one in missing} == {track['id'] for track in lost}
    # Where a song was cut, another one has its place now, so nobody knows where the old one was.
    known = [one['places'][0] for one in missing if one['places']]
    assert sorted(known) == sorted(str(folder.resolve() / f'{n:02}.wav') for n in deleted), missing
    assert not any(one['away'] for one in missing), missing
    p.quit()
    print(f'Of 24 songs, 3 were deleted, 3 moved, 3 cut and 3 renamed while Decks prepared them. It told of {len(told)}, '
          'and the next look found each of them')


def killed_anywhere(root):
    """The owner adds a folder and a song, and Decks is killed again and again. Nothing is forgotten or made twice."""
    source, bought = root / 'source', root / 'bought'
    for n in range(12):
        song(source, n, 5)
    for n in range(12, 15):
        song(bought, n, 5)
    p, kills = Program(root, None), 0
    # At once after the answer of the panel: the library doesn't exist yet.
    p.send('choose')
    until = time.monotonic() + 10
    while not waits(root):
        assert time.monotonic() < until, 'it was never written down'
    p.kill()
    assert waits(root) == [str(source.resolve())]
    # While it looks, while it prepares, and with new music that comes in between.
    for moment in [lambda e: any('progress' in one for one in e), lambda e: any('song' in one for one in e)]:
        p = Program(root, None)
        p.send('continue', look=True)
        p.until(moment)
        p.kill()
        kills += 1
    p = Program(root, None)
    p.send('continue', look=True)
    p.until(lambda events: any('progress' in one for one in events))
    give(root, 'dropped', bought / '12.wav', bought / '13.wav')
    p.send('testDrop')
    p.until(lambda events: any('dropped' in one for one in events))
    p.send('dropped')
    until = time.monotonic() + 10
    while not any('12.wav' in one for one in waits(root)):
        assert time.monotonic() < until, 'the dropped songs were never written down'
    p.kill()
    p = Program(root, None)
    assert not p.ask('continue', look=True)['stopped']
    tracks = p.tracks()
    assert sorted(tracks) == [f'{n:02}' for n in range(14)], sorted(tracks)
    assert not any(track['waiting'] for track in tracks.values()) and not waits(root)
    music = places(p)
    assert [one['place'] for one in music['folders']] == [str(source.resolve())]
    assert sorted(Path(one['place']).name for one in music['files']) == ['12.wav', '13.wav'], music
    # Nothing is new, so a start is silent. A file that was younger than 3 seconds at the last look is read once more.
    time.sleep(3.5)
    p.ask('continue', look=True)
    events = len(p.events)
    answer = p.ask('continue', look=True)
    assert answer['look']['new'] == 0 and not answer['look']['changed'], answer
    assert not any('song' in one for one in p.events[events:])
    p.quit()
    print(f'Killed {kills + 2} times: all 14 songs are there, and the third one beside the two dropped ones is not')


def new_music_goes_first(root):
    """300 songs are being prepared. One bought song is dropped on the window and doesn't wait for them."""
    big, bought = root / 'source', root / 'bought'
    for n in range(8):
        song(big, n, 4)
    # Copies with another sound at their end are other songs.
    for n in range(8, 300):
        data = (big / f'{n % 8:02}.wav').read_bytes()
        (big / f'{n:03}.wav').write_bytes(data[:-400] + random.Random(n).randbytes(400))
    song(bought, 99, 60)
    p = Program(root, None)
    number = p.send('choose')
    p.until(lambda _: len(p.songs()) >= 5)
    give(root, 'dropped', bought / '99.wav')
    start = time.monotonic()
    p.send('testDrop')
    second = p.send('dropped')
    p.until(lambda events: any(one.get('song', {}).get('title') == '99' for one in events))
    took = time.monotonic() - start
    before = len(p.songs())
    assert before < 300, 'it came last'
    first, both = p.answer(number), p.answer(second)
    assert first == both and not both['stopped'], (first, both)
    assert not any(track['waiting'] for track in p.tracks().values()) and len(p.tracks()) == 301
    p.quit()
    print(f'A dropped song was ready after {took:.1f} s, with {300 - before} of 300 others still to prepare')


async def session(browser, root, hand):
    """The new window with the real program. `hand` is what the owner does."""
    child = await asyncio.create_subprocess_exec(PROGRAM, '--test-fixture', root, stdin=asyncio.subprocess.PIPE,
                                                 stdout=asyncio.subprocess.PIPE, limit=8 << 20)
    page = await browser.new_page(viewport={'width': 1440, 'height': 900})
    page.set_default_timeout(15000)
    errors = []
    page.on('pageerror', lambda error: 'ResizeObserver loop' in str(error) or errors.append(str(error)))

    async def send(message):
        child.stdin.write((message + '\n').encode())
        await child.stdin.drain()

    async def receive():
        while line := await child.stdout.readline():
            await page.evaluate('message => window.decks.receive(message)', json.loads(line))

    await page.expose_function('postToLibrary', send)
    await page.add_init_script(TRANSPORT)
    await page.goto((APP / 'window/index.html').as_uri())
    receiver = asyncio.create_task(receive())
    try:
        await hand(page, send)
        assert await page.evaluate('window.decksBeforeQuit()')
        assert not errors, errors
    except BaseException:
        if PICTURES:
            await page.screenshot(path=str(Path(PICTURES) / f'music-in-failed-{browser.browser_type.name}.png'))
        raise
    finally:
        child.stdin.close()
        await receiver
        assert await child.wait() == 0
        await page.close()


async def owner(browser, root):
    from playwright.async_api import expect
    source, bought = root / 'Records', root / 'bought'
    for n in range(4):
        song(source, n, 6)
    song(bought, 9, 6)
    (source / 'Broken.mp3').write_bytes(random.Random(1).randbytes(20000))
    (source / 'Old one.ogg').write_bytes(b'OggS')
    (source / '.In the cloud.mp3.icloud').write_bytes(b'bplist00')
    (source / 'Set.m3u8').write_text('01.wav\nGone.wav\n')
    kind = browser.browser_type.name

    async def first(page, send):
        async def songs(n):
            await expect(page.locator('#count')).to_contain_text(f'{n} song', timeout=60000)

        async def said(words):
            # An open dialog says it itself.
            await expect(page.locator('#say:visible, dialog[open] footer').filter(has_text=words).first).to_be_visible(timeout=60000)

        async def picture(name):
            if PICTURES:
                await page.screenshot(path=str(Path(PICTURES) / f'music-in-{name}-{kind}.png'))

        track = lambda title: page.evaluate('title => [...app.songs.values()].find(song => song.title === title) ?? null', title)
        await expect(page.locator('#first')).to_contain_text('Add your music')
        # The panel is dismissed first.
        give(root, 'chosen')
        await page.get_by_role('button', name='Choose a folder…').click()
        # The program answers that nothing was chosen. Until then a second click is half of a double-click.
        await page.wait_for_timeout(600)
        give(root, 'chosen', source)
        await page.get_by_role('button', name='Choose a folder…').click()
        await said('4 songs added. 3 files can’t be used.')
        await songs(4)
        await expect(page.locator('#first')).to_be_hidden()
        await page.locator('#folders').click()
        folders, lost, info = [page.locator(id) for id in ('#musicFolders', '#absentSongs', '#songInfo')]
        await folders.get_by_text('3 files can’t be used').click()
        for words in ['In iCloud, and not on this Mac', 'A kind of file that Decks can’t play', 'Damaged, or without music in it']:
            await expect(folders).to_contain_text(words)
        await folders.get_by_text('1 song of “Set.m3u8” can’t be found').click()
        await expect(folders).to_contain_text('Gone.wav')
        await picture('troubles')
        await page.keyboard.press('Escape')

        # A playlist and a correction, which have to outlive all that follows.
        one = await track('01')
        await page.evaluate("ids => app.change('playlistMake', { name: 'Tonight', ids }).then(() => {})", [one['id']])
        await page.evaluate('id => app.about(id)', one['id'])
        await info.get_by_label('Key of 01').select_option('3A')
        await expect(info).to_contain_text('Set by you')
        assert (await track('01'))['key'] == 'Bbm', await track('01')
        await page.keyboard.press('Escape')

        # One song from Finder.
        give(root, 'dropped', bought / '09.wav')
        await send(json.dumps({'session': 0, 'number': 0, 'op': 'testDrop', 'args': {}}))
        await said('1 song added.')
        await songs(5)

        # The folder gets another name in Finder. The dialog looks for new music by itself.
        renamed = source.rename(root / 'Records 2026')
        await page.locator('#folders').click()
        await expect(folders).to_contain_text('4 songs wait for it', timeout=30000)
        await picture('away')
        give(root, 'chosen', renamed)
        await folders.get_by_role('button', name='Find the folder Records').click()
        await said('“Records” is back.')
        await expect(folders).to_contain_text('Records 2026')
        await expect(folders).not_to_contain_text('Not connected')
        await expect(folders.get_by_text('3 files can’t be used')).to_have_count(1)
        await page.keyboard.press('Escape')
        one = await track('01')
        assert one['available'] and one['key'] == 'Bbm' and one['keyEdited'], one

        # One file is deleted, and one that looks like it has another sound.
        kept = root / 'kept.wav'
        (renamed / '01.wav').rename(kept)
        await page.locator('#folders').click()
        await expect(page.locator('#missing')).to_have_text('1 file missing', timeout=30000)
        await page.keyboard.press('Escape')
        await page.locator('#missing').click()
        await expect(lost).to_contain_text('Was in')
        give(root, 'chosen', renamed / '02.wav')
        await lost.get_by_role('button', name='Find 01', exact=True).click()
        await said('has another sound')
        await lost.get_by_role('button', name='Remove 01', exact=True).click()
        await said('“01” removed.')
        await songs(4)
        await lost.get_by_role('button', name='Undo').click()
        await songs(5)
        give(root, 'chosen', kept)
        await lost.get_by_role('button', name='Find 01', exact=True).click()
        await said('“01” is back.')
        await page.keyboard.press('Escape')
        # It has no title inside, so its new file gives it a new name.
        one = await track('kept')
        assert one['available'] and one['key'] == 'Bbm', one

        # The folder leaves, and comes again. The song that was found somewhere else stays, and so does the dropped one.
        await page.locator('#folders').click()
        await folders.get_by_role('button', name='Remove the folder Records 2026').click()
        await folders.get_by_role('button', name='Remove', exact=True).first.click()
        await said('“Records 2026” removed.')
        await songs(2)
        assert len(list(renamed.iterdir())) == 7, 'no file is touched'
        give(root, 'chosen', renamed)
        await folders.get_by_role('button', name='Add music…').click()
        await songs(5)
        lists = await page.evaluate("app.playlists.map(list => [list.name, list.ids.length])")
        assert ['Tonight', 1] in lists, lists
        await picture('end')

    async def again(page, send):
        # The five from before, and two that were bought since. Nobody presses anything for those.
        await expect(page.locator('#count')).to_contain_text('7 songs', timeout=60000)
        await expect(page.locator('#first')).to_be_hidden()
        # A song that is bought into a folder that Decks knows is there at the next start, without a press.
        await expect(page.locator('#music')).to_contain_text('77', timeout=60000)

        # Without the AI model, nobody knows where the bar begins. The window doesn't bother the owner with it.
        for _ in range(600):
            found = await page.evaluate("[...app.songs.values()].find(song => song.grid && !song.waiting && song.issues.length) ?? null")
            if found:
                break
            await page.wait_for_timeout(100)
        assert found, await page.evaluate("[...app.songs.values()].map(song => [song.title, song.waiting, song.grid, song.issues])")
        await expect(page.locator('body')).not_to_contain_text(re.compile('check|not sure|may be wrong', re.I))

    await session(browser, root, first)
    song(root / 'Records 2026', 77, 6)
    # Six seconds are too short for beat lines.
    song(root / 'Records 2026', 10, 20)
    await session(browser, root, again)
    print(f'The new window in {kind} with the real program: added, dropped, renamed, deleted, found, removed')


async def windows():
    from playwright.async_api import async_playwright
    async with async_playwright() as playwright:
        for kind in os.getenv('BROWSERS', 'chromium,webkit').split(','):
            browser = await getattr(playwright, kind).launch()
            with tempfile.TemporaryDirectory() as root:
                await owner(browser, Path(root).resolve())
            await browser.close()


if __name__ == '__main__':
    names = sys.argv[1:]
    for test in [changed_meanwhile, killed_anywhere, new_music_goes_first]:
        if names and test.__name__ not in names:
            continue
        with tempfile.TemporaryDirectory() as root:
            try:
                test(Path(root).resolve())
            finally:
                for child in Program.started:
                    child.kill()
    if not names or 'windows' in names:
        asyncio.run(windows())
