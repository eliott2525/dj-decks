"""The mixer of the new window with the real program behind it: python tests/outputs.py [part]

It measures each channel of the program's pretend sound cards while a hand is on the window. What the window does with a
pretend program is in tests/page/mixer.py. DECKS_CHROME is the path of a Chrome to use in place of WebKit.
"""
import asyncio
import os
from pathlib import Path
import sys
import tempfile
import traceback
from playwright.async_api import async_playwright, expect
import mix

APP = Path(__file__).resolve().parents[1]
near = mix.near


def named(page, label):
    return page.locator(f'[aria-label="{label}"]:visible')


async def value(page, label):
    return float(await named(page, label).get_attribute('aria-valuenow'))


async def middle(place):
    box = await place.bounding_box()
    return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2


async def drag(page, label, right, up, steps=8):
    x, y = await middle(named(page, label))
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x + right, y - up, steps=steps)
    await page.mouse.up()


async def until(page, expression, seconds=8):
    """Playwright's own way to wait needs `eval`, which the page forbids."""
    for _ in range(seconds * 50):
        if await page.evaluate(f'Boolean({expression})'):
            return
        await page.wait_for_timeout(20)
    raise AssertionError(f'After {seconds} seconds this still isn\'t true: {expression}')


class Session(mix.Session):
    """One program with its window. Deck A has a low, loud note, and deck B a high one that is half as loud."""

    async def begin(self, browser, root):
        folder = Path(root) / 'source'
        folder.mkdir()
        mix.sound(folder / 'Alpha.wav', 90, 120, 110.25, .8)
        mix.sound(folder / 'Beta.wav', 90, 125, 441, .4)
        await self.start(browser, root)
        page = self.page
        await self.ask('choose')
        ids = {track['title']: track['id'] for track in (await self.ask('list'))['tracks']}
        for title, bpm in [('Alpha', 120), ('Beta', 125)]:
            await self.ask('edit', id=ids[title], field='grid', value={'first': 0, 'bpm': bpm, 'bar': True})
        await self.open()
        self.goes, self.pop, self.sure = page.locator('#output'), page.locator('#sound .pop'), page.locator('.sure')
        self.news = page.locator('.news b')
        self.yes = self.sure.get_by_text('Only my headphones')
        await page.evaluate('ids => app.load(0, ids.Alpha).then(() => app.load(1, ids.Beta))', ids)
        await expect(self.goes).to_contain_text('Test headphones')
        await self.plays_room('Test headphones')
        near(await self.heard(), 0, 0, 0, 0)
        return self

    async def open(self):
        self.waiting.clear()
        await self.page.goto((APP / 'window/index.html').as_uri())
        await until(self.page, 'app.ready && app.state')

    async def plays_room(self, name):
        """What the button with the output says to a screen reader. For the eyes, only the name is there."""
        await expect(self.goes).to_have_attribute('aria-label', f'Sound output: {name}, Master only')

    def place(self, name):
        return self.page.locator('.places button', has_text=name)

    def plays(self, to):
        return self.page.locator(f'.plays [data-to={to}]')

    async def play(self, deck):
        """Only if it doesn't play already."""
        if await self.page.evaluate('deck => app.ask().then(app.ask).then(() => app.decks[deck].state)', deck) != 'playing':
            await self.page.evaluate("deck => app.press(deck, 'play')", deck)

    async def cue_b(self):
        """The next song plays, and only in the headphones. Its volume is closed. The window offers a way for them."""
        await self.play(1)
        await named(self.page, 'Headphones, deck B').click()
        await expect(self.pop).to_be_visible()

    async def chosen(self, name):
        """A click on an output, and Play. Whatever was there before, the room hears nothing of B."""
        await self.place(name).click()
        await self.plays_room(name)
        await self.play(1)
        near(await self.heard(), 0, 0, 0, 0)

    async def picture(self, name):
        if to := os.getenv('DECKS_PICTURES'):
            await self.page.screenshot(path=str(Path(to) / f'mixer-{name}.png'))


async def headphones_and_room(s):
    page, sure, plays = s.page, s.sure, s.plays
    await s.play(0)
    room = await s.heard()
    near(room, .39, .39, 0, 0)
    await s.cue_b()
    cued = await s.heard()
    assert max(abs(a - b) for a, b in zip(room, cued)) < 1e-4, (room, cued)
    # A double-click asks the question and doesn't answer it.
    await plays('phones').dblclick()
    await expect(sure).to_contain_text('On speakers, everyone would hear your next song.')
    near(await s.heard(), .39, .39, 0, 0)
    await s.picture('question')
    await sure.get_by_text('Cancel').click()
    await expect(sure).to_be_hidden()
    near(await s.heard(), .39, .39, 0, 0)
    await plays('phones').focus()
    await page.keyboard.press('Enter')
    await expect(sure).to_be_visible()
    await page.keyboard.press('Enter')
    await expect(sure).to_be_hidden()
    near(await s.heard(), .39, .39, 0, 0)
    print('One question before the headphones mix. A double-click, No, and Enter twice leave the room as it is')

    await plays('phones').click()
    await s.yes.click()
    await expect(s.goes).to_contain_text('Headphones mix')
    near(await s.heard(), .127, .127, 0, 0)
    await s.picture('headphones')
    await plays('split').click()
    await expect(sure).to_be_hidden()
    near(await s.heard(), .127, .39, 0, 0)
    for view in ['music', 'one', 'two']:
        await page.evaluate('view => app.show(view)', view)
        near(await s.heard(), .127, .39, 0, 0)
    await plays('room').click()
    near(await s.heard(), .39, .39, 0, 0)
    print('Headphones mix, Split, all three screens, and Room: each output channel has what the window says')

    # The transition: B comes in, the bass of A goes, and then all of A.
    await page.keyboard.press('Escape')
    await named(page, 'Volume, deck B').press('End')
    both = await s.heard()
    assert both[0] > .41 and both[2] == 0, both
    await drag(page, 'Low, deck A', 0, -90)
    await expect(named(page, 'Low, deck A')).to_have_attribute('aria-valuetext', 'Off')
    swapped = await s.heard()
    assert swapped[0] < .3, swapped
    await drag(page, 'Volume, deck A', 0, -400)
    near(await s.heard(), .2, .2, 0, 0)
    print('A transition with the mouse:', [round(heard[0], 3) for heard in [room, both, swapped]], 'and then only B')
    there = await page.evaluate("'filter' in app.state.controls")
    await expect(named(page, 'Filter, deck A')).to_have_count(int(there))

    # WebKit starts its page again. The controls stand where the program has them.
    await s.open()
    assert await value(page, 'Volume, deck A') == 0 and await value(page, 'Volume, deck B') == 1
    await expect(named(page, 'Low, deck A')).to_have_attribute('aria-valuetext', 'Off')
    await expect(named(page, 'Headphones, deck B')).to_have_attribute('aria-pressed', 'true')
    near(await s.heard(), .2, .2, 0, 0)
    print('A new page finds every control where it was')


async def cables(s):
    """B is only in the headphones. Whatever happens to the sound card, the room must not get it."""
    page, plays = s.page, s.plays
    await s.cue_b()
    await s.place('Test interface').click()
    await expect(s.goes).to_contain_text('Test interface')
    for to in ['phones', 'split']:
        await expect(plays(to)).to_be_hidden()
    await plays('separate').click()
    await expect(s.goes).to_have_attribute('aria-label', 'Sound output: Test interface, Room and headphones apart')
    near(await s.heard(), 0, 0, .127, .127)
    await page.keyboard.press('Escape')
    await s.picture('separate')
    print('Four channels: the headphones have 3 and 4, and the room hears nothing of them')

    await s.ask('mixTest', device='interface', channels=2)
    await expect(s.pop).to_be_visible()
    await expect(s.goes).to_have_text('Choose an output')
    await expect(s.news).to_have_text('Test interface was disconnected or changed.')
    await expect(s.pop).to_contain_text('Both decks are paused at their place. Choose where the sound goes.')
    await expect(page.locator('.plays')).to_be_hidden()
    near(await s.heard(1.2), 0, 0, 0, 0)
    await s.picture('lost')
    await s.chosen('Test interface')
    # The headphones were in use, so the sheet stays and offers them.
    await expect(s.pop).to_be_visible()
    await expect(s.news).to_have_text('The room plays on Test interface. Press Play to go on.')
    await plays('phones').click()
    await expect(s.sure).to_be_visible()
    near(await s.heard(), 0, 0, 0, 0)
    # The cable is pulled while the question is open.
    await s.ask('mixTest', device='interface', plugged=False)
    await expect(s.sure).to_be_hidden()
    await expect(s.goes).to_have_text('Choose an output')
    await s.ask('mixTest', device='interface', plugged=True)
    await expect(s.place('Test interface')).to_be_visible()
    near(await s.heard(1.2), 0, 0, 0, 0)
    await s.chosen('Test speakers')
    await s.goes.click()
    for to in ['phones', 'split', 'separate']:
        await expect(plays(to)).to_be_hidden()
    await expect(page.locator('.never')).to_contain_text('is a loudspeaker')
    await s.picture('speakers')
    print('Fewer channels, a pulled cable, and the cable back: silent each time, until an output is chosen. Then the room')


async def changes(s):
    page, plays = s.page, s.plays
    await s.cue_b()
    # Another rate: the headphones mix ends, the deck plays on, and the window keeps saying so.
    await plays('phones').click()
    await s.yes.click()
    near(await s.heard(), .127, .127, 0, 0)
    await page.keyboard.press('Escape')
    await s.ask('mixTest', device='ears', rate=48000)
    await expect(s.goes).to_have_class('opens unread')
    near(await s.heard(), 0, 0, 0, 0)
    await s.goes.click()
    await expect(s.news).to_contain_text('You hear the room again, without Cue.')
    await s.place('Test headset in a call').click()
    await expect(s.news).to_contain_text('16 kHz')
    await expect(s.news).to_contain_text('The sound still goes to Test headphones.')
    await s.picture('refused')
    print('Another rate and a refused headset: the window says it, and the room gets nothing of the headphones')

    for device in ['speakers', 'interface', 'call', 'ears']:
        await s.ask('mixTest', device=device, plugged=False)
    await expect(page.locator('.places')).to_have_text('No output is connected. Connect one, and it appears here.')
    await s.ask('mixTest', device='ears', plugged=True)
    await expect(s.place('Test headphones')).to_be_visible()
    near(await s.heard(1.2), 0, 0, 0, 0)
    await s.place('Test headphones').click()
    await s.plays_room('Test headphones')
    await named(page, 'Volume, deck B').press('End')
    near(await s.heard(), 0, 0, 0, 0)
    await s.play(1)
    near(await s.heard(), .2, .2, 0, 0)
    print('No output at all, and one that comes back: nothing starts by itself')


async def run(names):
    """Each part has a program and a window of its own, so they run beside each other."""
    async def one(browser, part):
        with tempfile.TemporaryDirectory() as root:
            s = await Session().begin(browser, root)
            try:
                await part(s)
                await s.quit()
            except Exception:
                print(f'FAILED  {part.__name__}\n{traceback.format_exc()}', flush=True)
                await s.picture('failed-' + part.__name__)
                return part.__name__

    chrome = os.getenv('DECKS_CHROME')
    async with async_playwright() as pw:
        browser = await (pw.chromium.launch(executable_path=chrome) if chrome else pw.webkit.launch())
        parts = [part for part in [headphones_and_room, cables, changes] if not names or part.__name__ in names]
        failed = [name for name in await asyncio.gather(*(one(browser, part) for part in parts)) if name]
        await browser.close()
    if failed:
        sys.exit('Failed: ' + ', '.join(failed))
    print(f'Nothing failed in {len(parts)} parts')


if __name__ == '__main__':
    asyncio.run(run(sys.argv[1:]))
