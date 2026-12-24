"""Prepare, Mix, the test export and the player in one run of the real program: a corrected track loops on a deck while
all tracks are exported, the player finds and plays the copy with the same beats, and Decks quits in the middle of
another export, and in the middle of saving a correction, while the deck plays. When that correction can't be saved,
it doesn't quit.

DECK_PLAY says where the built `deck-play` is. KEEP=FOLDER keeps the export, so that another computer can play it too.
All sound is calculated, and the sound card is a pretend one."""
import asyncio
import os
from pathlib import Path
import shutil
import sqlite3
import tempfile
import time
from export import Window, correct
from mix import named
from sounds import everything, make, play
from playwright.async_api import async_playwright, expect

GRID = {'first': .501, 'bpm': 120, 'bar': True}


class Decks(Window):
    def ask(self, op, **args):
        return self.page.evaluate('([op, args]) => decks.call(op, args)', [op, args])

    async def loudest(self):
        """In the room, since the last question."""
        return (await self.ask('mixTest'))[0]


async def until(true, failure, seconds=30):
    """Asks again and again. It gives up with a reason, so that nothing here waits for ever."""
    end = time.monotonic() + seconds
    while not await true():
        assert time.monotonic() < end, failure
        await asyncio.sleep(.01)


async def cursors(w):
    """Going through a track in the editor moves the two playheads there, and never the one of Mix."""
    left = 'e => parseFloat(e.style.left)'
    await w.at('.row canvas').first.click()
    wide = await w.at('#overview').evaluate('e => e.clientWidth')
    for x in [300, 120]:
        await w.at('#overview').click(position={'x': x, 'y': 10})
        overview, detail = [await w.at('#editor .cursor').nth(n).evaluate(left) for n in range(2)]
        assert abs(overview - 100 * x / wide) < .5, ('the overview shows another place', overview, x, wide)
        # The place that was clicked stands where the first beat did.
        assert abs(detail - 37.5) < .5, ('the waveform shows another place', detail)
    assert not await w.at('#playhead .cursor').evaluate('e => e.style.left'), 'the playhead of Mix was moved'
    # The editor marks its waveform while a track has no beats. That is where one looks for the first beat, so the
    # rule that dims what is off in Mix must not reach it.
    dimmed = "e => { e.setAttribute('aria-disabled', 'true'); return getComputedStyle(e).opacity }"
    assert await w.at('#wave').evaluate(dimmed) == '1', 'a waveform without beats is dimmed'
    await w.at('#wave').evaluate("e => e.setAttribute('aria-disabled', 'false')")
    await w.at('#back').click()


async def looping(w):
    """The deck plays its loop, on the owner's beats, and never waited for its track."""
    state = await w.ask('mixState')
    deck = state['decks'][0]
    loop = deck['loop']
    assert deck['state'] == 'playing' and deck['missing'] == 0 and deck['grid'] == GRID, deck
    assert loop and loop['start'] - .05 <= deck['position'] <= loop['end'] + .05, deck
    # A whole number of beats after the first one.
    beats = (loop['start'] - GRID['first']) * GRID['bpm'] / 60
    assert abs(beats - round(beats)) < .001 and abs(loop['end'] - loop['start'] - 2) < .001, loop
    return state


async def whole(browser, root, out):
    async with Decks(browser, root) as w:
        at, page = w.at, w.page
        await at('#choose').click()
        await w.idle()
        await expect(at('#total')).to_have_text('4')
        await correct(w)
        await cursors(w)
        await at('#all').click()

        await page.set_viewport_size({'width': 1200, 'height': 740})
        await at('#mixView').click()
        await named(page, 'Load Numbered on deck A').click()
        await expect(at('.deckInfo p b').first).to_have_text('120.00 BPM')
        await named(page, 'Load Large on deck B').click()
        await expect(at('.deckInfo strong').last).to_have_text('Large')
        await named(page, 'Play deck A').click()
        await expect(named(page, 'Pause deck A')).to_be_visible()
        await named(page, 'Loop 4 beats, deck A').click()
        await expect(named(page, 'Loop 4 beats, deck A')).to_have_attribute('aria-pressed', 'true')

        async def entered():
            # The nearest beat can still be ahead. The deck then plays into its loop.
            deck = (await w.ask('mixState'))['decks'][0]
            return deck['loop'] and deck['position'] >= deck['loop']['start']
        await until(entered, 'the deck never reached its loop')
        await looping(w)
        print('A correction from Prepare is on the deck, and its loop begins on that beat')

        # The export copies, checks and compares everything, also the file on the other deck.
        await at('#prepareView').click()
        await expect(at('#playingDecks')).to_contain_text('Decks are playing')
        await w.loudest()
        before, start = await looping(w), time.monotonic()
        await w.export(out, 'Decks test', '4 tracks')
        after, seconds = await looping(w), time.monotonic() - start
        assert {'Copying', 'Checking', 'Comparing'} <= set(w.stages), w.stages
        assert await w.loudest() > .05
        output = after['output']
        blocks, due = after['blocks'] - before['blocks'], seconds * output['rate'] / output['block']
        print(f'The deck played on through an export of {seconds:.1f} s: {blocks} blocks of {due:.0f}, '
              f'{after["late"] - before["late"]} late, none missing')
        # The clock of the pretend card may lose a little on a busy machine. A hole would lose more.
        assert blocks > .9 * due, 'the sound stood still'
        await expect(at('#playingDecks')).to_contain_text('Decks are playing')
        await at('#dismiss').click()
        await w.shot('together')
        files = everything(out)
        play(out / 'Decks test', root)

        # Quit in the middle of the next one, with the deck still playing.
        await w.open()
        await w.choose(out, 'Creates “Decks test 2”')
        w.stages.clear()
        await at('#exportStart').click()

        async def copying():
            assert w.child.returncode is None, 'the program ended'
            return 'Copying' in w.stages
        await until(copying, 'the second export never began to copy')
        await looping(w)
        assert await page.evaluate('window.decksBeforeQuit()')
        assert files == everything(out) and [p.name for p in out.iterdir()] == ['Decks test']
        assert not (root / 'catalog/unfinished-export').exists()
    print('Decks quit while it exported and played. The first export is whole, and nothing else is left')


async def correct_and_quit(w, export=False):
    """In one go, so that nothing is saved yet when Decks is told to quit, and an export still waits for that. Says
    whether it may quit."""
    saving, may, asked = await w.page.evaluate("""export_ => {
        const call = decks.call, asked = []
        decks.call = (op, args) => { asked.push(op); return call.call(decks, op, args) }
        document.querySelector('#plus').click()
        const saving = document.querySelector('#saved').textContent
        if (export_) document.querySelector('#exportStart').click()
        return window.decksBeforeQuit().then(may => {
            decks.call = call
            return [saving, may, asked]
        })
    }""", export)
    assert saving == 'Saving…', ('there was nothing left to save', saving)
    assert 'edit' in asked and 'exportStart' not in asked, ('an export began while Decks quit', asked)
    return may


async def saving(browser, root, out):
    """Decks is told to quit right after a correction, while a deck plays. The last time an export waits too."""
    async def load(w):
        await expect(w.at('#total')).to_have_text('4')
        await w.page.set_viewport_size({'width': 1200, 'height': 740})
        await w.at('#mixView').click()
        await named(w.page, 'Load Numbered on deck A').click()
        await expect(w.at('.deckInfo p b').first).to_have_text('120.00 BPM')
        return (await w.ask('mixState'))['decks'][0]['grid']

    async with Decks(browser, root) as w:
        assert await load(w) == GRID
        await named(w.page, 'Play deck A').click()
        await expect(named(w.page, 'Pause deck A')).to_be_visible()
        # The track is short, and in a loop it never ends.
        await named(w.page, 'Loop 4 beats, deck A').click()
        await expect(named(w.page, 'Loop 4 beats, deck A')).to_have_attribute('aria-pressed', 'true')
        await w.at('#prepareView').click()
        await w.at('#search').fill('numbered')
        await w.at('#search').press('Enter')
        await w.page.keyboard.press('Enter')
        await expect(w.at('#title')).to_contain_text('Numbered')
        await expect(w.at('#plus')).to_be_enabled()

        # Another program holds the library, so the correction can't be saved. Decks waits 10 seconds for it.
        other = sqlite3.connect(root / 'catalog/library.sqlite', isolation_level=None)
        other.execute('BEGIN IMMEDIATE')
        try:
            assert not await correct_and_quit(w), 'Decks quits with a correction that was not saved'
        finally:
            other.execute('ROLLBACK')
            other.close()
        await expect(w.at('#message')).to_contain_text('Another program uses the library now')
        deck = (await w.ask('mixState'))['decks'][0]
        assert deck['state'] == 'playing' and deck['grid'] == GRID, deck
        print('With a correction that could not be saved, Decks stays open, says why, and the deck plays on')

        await expect(w.at('#plus')).to_be_enabled()
        files = everything(out)
        # The button is in the list, behind the editor.
        await w.at('#copy').evaluate('e => e.click()')
        await w.choose(out, 'Creates “Decks test 2”')
        await expect(w.at('#exportStart')).to_be_enabled()
        assert await correct_and_quit(w, export=True), 'Decks did not quit'
        await expect(w.at('#message')).to_have_text('Export cancelled. Nothing was created.')
        assert files == everything(out)
    async with Decks(browser, root) as w:
        grid = await load(w)
        assert abs(grid['first'] - GRID['first'] - .001) < 1e-6 and grid['bpm'] == GRID['bpm'], grid
    print('A correction made just before Decks quit is there at the next start, also on a deck')


async def run():
    with tempfile.TemporaryDirectory() as root:
        root = Path(root).resolve()
        source, out = root / 'source/Set', root / 'My exports'
        source.mkdir(parents=True)
        out.mkdir()
        make(source, large=400 << 20)
        kept = everything(source)
        async with async_playwright() as pw:
            browser = await pw.webkit.launch()
            await whole(browser, root, out)
            await saving(browser, root, out)
            await browser.close()
        assert kept == everything(source), 'the original files were changed'
        if keep := os.environ.get('KEEP'):
            shutil.copytree(out / 'Decks test', keep)


if __name__ == '__main__':
    asyncio.run(run())
