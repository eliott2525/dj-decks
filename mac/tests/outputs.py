"""The mixer of the new window with the real program behind it: python tests/outputs.py

It measures each channel of the program's pretend sound cards while a hand is on the window. What the window does with a
pretend program is in tests/page/mixer.py. DECKS_CHROME is the path of a Chrome to use in place of WebKit.
"""
import asyncio
import os
from pathlib import Path
import tempfile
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
    async def open(self):
        self.waiting.clear()
        await self.page.goto((APP / 'window/index.html').as_uri())
        await until(self.page, 'app.ready && app.state')


async def outputs(browser, root):
    folder = Path(root) / 'source'
    folder.mkdir()
    mix.sound(folder / 'Alpha.wav', 90, 120, 110.25, .8)
    mix.sound(folder / 'Beta.wav', 90, 125, 441, .4)
    s = await Session().start(browser, root)
    page = s.page
    await s.ask('choose')
    ids = {track['title']: track['id'] for track in (await s.ask('list'))['tracks']}
    for title, bpm in [('Alpha', 120), ('Beta', 125)]:
        await s.ask('edit', id=ids[title], field='grid', value={'first': 0, 'bpm': bpm, 'bar': True})
    await s.open()

    async def play(deck, on=True):
        state = await page.evaluate('deck => app.ask().then(app.ask).then(() => app.decks[deck].state)', deck)
        if (state == 'playing') != on:
            await page.evaluate("deck => app.press(deck, 'play')", deck)

    async def picture(name):
        if to := os.getenv('DECKS_PICTURES'):
            await page.screenshot(path=str(Path(to) / f'mixer-{name}.png'))

    goes, sheet, sure = page.locator('.goes'), page.locator('.sheet.out'), page.locator('.sure')
    place = lambda name: page.locator('.places button', has_text=name)
    plays = lambda to: page.locator(f'.plays [data-to={to}]')
    yes = sure.get_by_text('Yes, only my headphones')

    await page.evaluate('ids => app.load(0, ids.Alpha).then(() => app.load(1, ids.Beta))', ids)
    await expect(goes).to_contain_text('Test headphones')
    await expect(goes).to_contain_text('Room')
    near(await s.heard(), 0, 0, 0, 0)
    await play(0)
    room = await s.heard()
    near(room, .39, .39, 0, 0)

    # The next song in the headphones. In the room, nobody hears it.
    await play(1)
    await named(page, 'Headphones, deck B').click()
    await expect(sheet).to_be_visible()
    cued = await s.heard()
    assert max(abs(a - b) for a, b in zip(room, cued)) < 1e-4, (room, cued)
    # A double-click asks the question and doesn't answer it.
    await plays('phones').dblclick()
    await expect(sure).to_contain_text('If a speaker plays Test headphones too, everyone hears your next song.')
    near(await s.heard(), .39, .39, 0, 0)
    await picture('question')
    await sure.get_by_text('No, keep the room').click()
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
    await yes.click()
    await expect(goes).to_contain_text('Phones, no room')
    near(await s.heard(), .127, .127, 0, 0)
    await picture('headphones')
    await plays('split').click()
    await expect(sure).to_be_hidden()
    near(await s.heard(), .127, .39, 0, 0)
    for view in ['music', 'one', 'two']:
        await page.evaluate('view => app.show(view)', view)
        near(await s.heard(), .127, .39, 0, 0)
    await goes.click()
    await expect(sheet).to_be_visible()
    await plays('room').click()
    near(await s.heard(), .39, .39, 0, 0)
    print('Headphones mix, Split, all three screens, and Room: each output channel has what the window says')

    # The transition: B comes in, its bass is swapped, A goes.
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
    await expect(named(page, 'Filter, deck A')).to_have_count(0)

    # Four channels: the headphones have a way of their own.
    await goes.click()
    await place('Test interface').click()
    await expect(goes).to_contain_text('Test interface')
    for to in ['phones', 'split']:
        await expect(plays(to)).to_be_disabled()
    await plays('separate').click()
    await expect(goes).to_contain_text('Room and phones')
    near(await s.heard(), .2, .2, .127, .127)
    await page.keyboard.press('Escape')
    await named(page, 'Volume, deck B').press('Home')
    near(await s.heard(), 0, 0, .127, .127)
    await picture('separate')

    # From here on, B is only in the headphones. Whatever happens to the card, the room must not get it.
    async def lost(name, **change):
        await s.ask('mixTest', **change)
        await expect(sheet).to_be_visible()
        await expect(goes).to_contain_text('No sound')
        await expect(page.locator('.news')).to_have_text(f'{name} was disconnected or changed. Both decks are paused. Choose where the sound goes.')
        await expect(page.locator('.plays')).to_be_hidden()
        near(await s.heard(1.2), 0, 0, 0, 0)

    async def chosen(name):
        await place(name).click()
        await expect(goes).to_contain_text(name)
        await expect(goes).to_contain_text('Room')
        await play(1)
        near(await s.heard(), 0, 0, 0, 0)

    await lost('Test interface', device='interface', channels=2)
    await picture('lost')
    await chosen('Test interface')
    await expect(sheet).to_be_visible()
    await plays('phones').click()
    near(await s.heard(), 0, 0, 0, 0)
    # The cable is pulled while the question is open.
    await s.ask('mixTest', device='interface', plugged=False)
    await expect(sure).to_be_hidden()
    await expect(goes).to_contain_text('No sound')
    await s.ask('mixTest', device='interface', plugged=True)
    await expect(place('Test interface')).to_be_visible()
    near(await s.heard(1.2), 0, 0, 0, 0)
    await chosen('Test speakers')
    await goes.click()
    await expect(plays('phones')).to_be_disabled()
    await expect(plays('phones')).to_contain_text('is a loudspeaker')
    await picture('speakers')
    print('Fewer channels, a pulled cable, and the cable back: silent each time, until an output is chosen. Then the room')

    # Another rate: the headphones mix ends, the deck plays on, and the window keeps saying so.
    await place('Test headphones').click()
    await plays('phones').click()
    await yes.click()
    near(await s.heard(), .127, .127, 0, 0)
    await page.keyboard.press('Escape')
    await s.ask('mixTest', device='ears', rate=48000)
    await expect(goes).to_have_class('goes unread')
    near(await s.heard(), 0, 0, 0, 0)
    await goes.click()
    await expect(page.locator('.news')).to_contain_text('You hear the room again, without Cue.')
    await place('Test headset in a call').click()
    await expect(page.locator('.news')).to_contain_text('16 kHz')
    await expect(page.locator('.news')).to_contain_text('The sound still goes to Test headphones.')
    await picture('refused')

    for device in ['speakers', 'interface', 'call', 'ears']:
        await s.ask('mixTest', device=device, plugged=False)
    await expect(page.locator('.places')).to_have_text('No output is connected. Connect one, and it appears here.')
    await s.ask('mixTest', device='ears', plugged=True)
    near(await s.heard(1.2), 0, 0, 0, 0)
    await place('Test headphones').click()
    await named(page, 'Volume, deck B').press('End')
    near(await s.heard(), 0, 0, 0, 0)
    await play(1)
    near(await s.heard(), .2, .2, 0, 0)
    print('A refused headset, no output at all, and one that comes back: the window says it, and nothing starts by itself')

    # WebKit starts its page again. The controls stand where the program has them.
    await s.open()
    assert await value(page, 'Volume, deck A') == 0 and await value(page, 'Volume, deck B') == 1
    await expect(named(page, 'Low, deck A')).to_have_attribute('aria-valuetext', 'Off')
    await expect(named(page, 'Headphones, deck B')).to_have_attribute('aria-pressed', 'true')
    near(await s.heard(), .2, .2, 0, 0)
    await s.quit()
    print('A new page finds every control where it was')


async def run():
    chrome = os.getenv('DECKS_CHROME')
    async with async_playwright() as pw:
        browser = await (pw.chromium.launch(executable_path=chrome) if chrome else pw.webkit.launch())
        with tempfile.TemporaryDirectory() as root:
            await outputs(browser, root)
        await browser.close()


if __name__ == '__main__':
    asyncio.run(run())
