"""The mixer of the new window, with real hands on it: python tests/mixer.py [hands] [outputs]

`hands` works with the pretend program. `outputs` has the real program behind the page, and measures each channel of its
pretend sound cards. DECKS_CHROME is the path of a Chrome to use in place of WebKit.
"""
import asyncio
import json
import os
from pathlib import Path
import subprocess
import sys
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


async def asked(page, *ops):
    """What the window sent to the program since the last question."""
    await page.wait_for_timeout(60)
    return await page.evaluate('ops => pretend.asks.splice(0).filter(([op]) => op.startsWith("mix") && (!ops.length || ops.includes(op)))', list(ops))


def turns(asks):
    return [args for op, args in asks if op == 'mixTurn']


async def hands(page, folder):
    problems = []
    page.on('pageerror', lambda error: problems.append(str(error)))
    page.on('console', lambda message: problems.append(message.text) if message.type == 'error' else None)
    subprocess.run(['bash', APP / 'tests/try.sh', folder], check=True, stdout=subprocess.DEVNULL)
    await page.goto((Path(folder) / 'index.html').as_uri())
    await page.wait_for_function('app.state?.open && app.songs.size')
    await page.evaluate("app.load(0, '11').then(() => app.load(1, '22'))")
    await expect(named(page, 'Volume, deck A')).to_have_attribute('aria-valuenow', '1')
    await asked(page)

    # One hand on each kind of control.
    for label, control in [('Gain', 'gain'), ('High', 'high'), ('Mid', 'mid'), ('Low', 'low'), ('Filter', 'filter')]:
        for deck in [0, 1]:
            name = f'{label}, deck {"AB"[deck]}'
            await drag(page, name, 0, -30)
            sent = turns(await asked(page))
            assert sent and {(one['control'], one['deck']) for one in sent} == {(control, deck)}, sent
            assert abs(sent[-1]['value'] + 60 / 130) < 1e-6 and sent[-1]['value'] == min(one['value'] for one in sent), sent
            at = await page.evaluate('([name, deck]) => pretend.desk.controls[name][deck]', [control, deck])
            assert abs(at - await value(page, name)) < 1e-3
            await named(page, name).dblclick()
            assert await value(page, name) == 0
            assert turns(await asked(page))[-1]['value'] == 0
    print('Gain, High, Mid, Low and filter of both decks: a drag turns the right one, and a double-click brings it back')

    # A click beside its aim must never change a volume.
    for label in ['Volume, deck A', 'Volume, deck B', 'Main volume', 'Headphones volume']:
        place = named(page, label)
        box = await place.bounding_box()
        for part in [.1, .5, .95]:
            await page.mouse.click(box['x'] + box['width'] / 2, box['y'] + box['height'] * part)
        await place.dblclick()
    assert not turns(await asked(page)), 'A click moved a volume'
    box = await named(page, 'Volume, deck A').bounding_box()
    await drag(page, 'Volume, deck A', 0, -(box['height'] - 16) / 2)
    assert abs(await value(page, 'Volume, deck A') - .5) < .02
    await drag(page, 'Volume, deck A', 0, -900)
    assert await value(page, 'Volume, deck A') == 0
    await drag(page, 'Volume, deck A', 0, 900)
    assert await value(page, 'Volume, deck A') == 1
    print('A click alone moves no volume. The volume follows the hand one to one, and stops at both ends')

    # The wheel, the keys, and small steps.
    low = named(page, 'Low, deck A')
    await page.mouse.move(*await middle(low))
    for _ in range(6):
        await page.mouse.wheel(0, 20)
    assert await value(page, 'Low, deck A') < -.2
    await low.dblclick()
    # A slow finger gets out of the middle too.
    for _ in range(12):
        await page.mouse.wheel(0, -3)
    assert await value(page, 'Low, deck A') > .04
    await low.dblclick()
    await low.focus()
    await page.keyboard.press('ArrowUp')
    big = await value(page, 'Low, deck A')
    await page.keyboard.press('Shift+ArrowUp')
    assert abs(big - .04) < 1e-9 and abs(await value(page, 'Low, deck A') - .044) < 1e-9
    await page.keyboard.press('ArrowDown')
    await page.keyboard.press('ArrowDown')
    assert await value(page, 'Low, deck A') == 0, 'The keys went past the middle'
    await page.keyboard.press('End')
    assert await value(page, 'Low, deck A') == 1
    await page.keyboard.press('Home')
    await expect(low).to_have_attribute('aria-valuetext', 'Off')
    await page.keyboard.press('Enter')
    assert await value(page, 'Low, deck A') == 0
    x, y = await middle(low)
    await page.keyboard.down('Shift')
    await drag(page, 'Low, deck A', 0, -65)
    await page.keyboard.up('Shift')
    assert abs(await value(page, 'Low, deck A') + .1) < 1e-3
    await low.dblclick()
    print('Wheel, arrows, Home, End, Enter, and ten times finer with Shift')

    # An answer that is late never moves what the hand moved, and at most one message leaves for each picture.
    await asked(page)
    await page.evaluate("""() => {
        pretend.slow = 400
        window.seen = []
        window.pictures = 0
        const fader = document.querySelector('.chan.b .fader')
        const look = () => { seen.push(+fader.getAttribute('aria-valuenow')); pictures++; window.looking = requestAnimationFrame(look) }
        look()
    }""")
    x, y = await middle(named(page, 'Volume, deck B'))
    await page.mouse.move(x, y)
    await page.mouse.down()
    for n in range(60):
        await page.mouse.move(x, y - n * 1.2)
    await page.mouse.up()
    await page.wait_for_timeout(1300)
    seen, pictures = await page.evaluate('() => { cancelAnimationFrame(looking); pretend.slow = 0; return [seen, pictures] }')
    assert seen == sorted(seen) and seen[-1] > .5, seen
    sent = turns(await asked(page))
    assert len(sent) <= pictures and sent[-1]['value'] == await value(page, 'Volume, deck B')
    print(f'With answers that are 400 ms late, the volume never went back in {pictures} pictures. {len(sent)} messages for 60 moves')

    # The keys after a click still belong to the songs and the deck.
    await page.evaluate('app.active = 0')
    hear = named(page, 'Headphones, deck B')
    await hear.click()
    await expect(hear).to_have_attribute('aria-pressed', 'true')
    assert turns(await asked(page)) == [{'control': 'cue', 'deck': 1, 'value': 1}]
    await expect(page.locator('.sheet.out')).to_be_visible()
    await expect(page.locator('.rule')).to_have_text('Deck B is on for the headphones, but this output plays only the room.')
    await page.keyboard.press('Escape')
    await expect(page.locator('.sheet.out')).to_be_hidden()
    await page.keyboard.press('Space')
    assert ('mixPress', 'play') in [(op, args.get('press')) for op, args in await asked(page)]
    await page.keyboard.press('Space')
    await hear.focus()
    await page.keyboard.press('Space')
    await expect(hear).to_have_attribute('aria-pressed', 'false')
    assert not [1 for op, _ in await asked(page) if op == 'mixPress' and _['press'] == 'play'][1:]
    await hear.click()
    await expect(page.locator('.sheet.out')).to_be_hidden()
    print('The headphones button says once that this output plays only the room. Space goes to the deck, unless a button has the keys')

    # Effects.
    await asked(page)
    await named(page, 'Echo, deck A').click()
    assert turns(await asked(page)) == [{'control': 'echo', 'deck': 0, 'value': 1}, {'control': 'echoAmount', 'value': .5}]
    await named(page, 'Echo amount').press('Home')
    await named(page, 'Echo, deck A').click()
    await named(page, 'Echo, deck A').click()
    assert await page.evaluate('pretend.desk.controls.echoAmount') == 0, 'A hand had turned the echo down'
    await drag(page, 'Echo amount', 40, 25)
    assert .45 < await value(page, 'Echo amount') < .55
    await page.locator('.effects .time').first.click()
    await named(page, 'An echo each 3/4 beat').click()
    await drag(page, 'Length of the reverb', 60, 0)
    controls = await page.evaluate('pretend.desk.controls')
    assert controls['echoBeats'] == .75 and controls['reverbLength'] > .6 and controls['reverb'] == [0, 0], controls
    await page.keyboard.press('Escape')
    print('Echo and reverb: the first press is heard, and a hand that turned the amount down is left alone')

    # An output that is opened again while its question is on the screen. The old question must not count for it.
    await page.locator('.goes').click()
    await page.locator('.plays [data-to=split]').click()
    await expect(page.locator('.sure')).to_be_visible()
    await page.evaluate('pretend.desk.output.opened += 1')
    await expect(page.locator('.sure')).to_be_hidden()
    await expect(page.locator('.news')).to_have_text('The output has changed. Choose again what it plays.')
    assert not await asked(page, 'mixListen')
    # The same sheet closes with its own button, and with a press anywhere else. That press still counts.
    await page.locator('.goes').click()
    await expect(page.locator('.sheet.out')).to_be_hidden()
    await page.locator('.goes').click()
    await named(page, 'Headphones, deck A').click()
    await expect(page.locator('.sheet.out')).to_be_visible()
    assert await page.evaluate('pretend.desk.controls.cue') == [1, 1]
    await page.keyboard.press('Escape')
    await named(page, 'Headphones, deck A').click()
    print('A question that belongs to an output from before goes away, and nothing is sent')

    # In every window that is allowed, nothing in the top bar lies on something else.
    await page.evaluate('pretend.desk.late = 1234')
    for view in ['one', 'music', 'two']:
        await page.evaluate('view => app.show(view)', view)
        for width in range(960, 1800, 60):
            await page.set_viewport_size({'width': width, 'height': 560})
            await page.wait_for_timeout(40)
            over = await page.evaluate("""() => {
                const box = element => element.getBoundingClientRect()
                const parts = [...document.querySelector('.sound').children, document.getElementById('screens')].filter(one => box(one).width)
                return Math.max(...parts.slice(1).map((one, n) => box(parts[n]).right - box(one).left))
            }""")
            assert over <= 0, (view, width, over)
            if view != 'music':
                assert (await named(page, 'Volume, deck A').bounding_box())['height'] >= 80, (view, width)
    await page.set_viewport_size({'width': 1440, 'height': 900})
    await page.evaluate('pretend.desk.late = 0')
    await asked(page)
    print('From 960 to 1,780 pixels, in all three screens, the top bar has room for everything')

    # Another screen changes nothing of what goes out, also with a hand on a control.
    await drag(page, 'Main volume', 0, -30)
    before = await page.evaluate('JSON.stringify(pretend.desk.controls) + pretend.desk.listen')
    await asked(page)
    for view in ['one', 'music', 'two', 'music', 'one', 'two']:
        await page.evaluate('view => app.show(view)', view)
    assert not await asked(page), 'Switching the screen sent something'
    x, y = await middle(named(page, 'Volume, deck B'))
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.evaluate("app.show('music')")
    await page.mouse.move(x, y + 200, steps=5)
    await page.mouse.up()
    assert not await asked(page) and before == await page.evaluate('JSON.stringify(pretend.desk.controls) + pretend.desk.listen')
    await expect(named(page, 'Headphones, deck B')).to_have_attribute('aria-pressed', 'true')
    await page.evaluate("app.show('two')")
    print('Six changes of the screen, and one with a hand on a volume, send nothing')

    # What the program doesn't have isn't shown.
    await page.evaluate("for (const name of ['filter', 'echo', 'reverb', 'echoAmount', 'echoBeats', 'reverbAmount', 'reverbLength']) delete pretend.desk.controls[name]")
    await expect(named(page, 'Filter, deck A')).to_have_count(0)
    await expect(page.locator('.effects')).to_be_hidden()
    print('Without filter and effects in the program, they are not in the window')

    # Late blocks and the limiter.
    await page.evaluate('pretend.desk.late = 3')
    await expect(page.locator('#late')).to_have_text('3 late')
    await page.evaluate('pretend.desk.meters.roomHeld = .6')
    await expect(page.locator('.room small')).to_have_text('Limiter')
    await page.evaluate('pretend.desk.meters.roomHeld = 1')
    await expect(page.locator('.room small')).to_have_text('Main')

    # A program that doesn't answer.
    await page.evaluate('() => { window.kept = pretend.answers.mixState; pretend.answers.mixState = () => new Promise(() => {}) }')
    await expect(page.locator('.goes')).to_contain_text('No answer', timeout=5000)
    await page.evaluate('pretend.answers.mixState = kept')
    print('Late blocks, the limiter, and a program that is silent are shown')
    assert not problems, problems


async def speed(page):
    """5,000 songs and both decks playing. What the mixer costs in each picture."""
    await page.reload()
    await page.wait_for_function('app.state?.open && app.songs.size')
    result = await page.evaluate("""async () => {
        await app.load(0, '11'); await app.load(1, '22')
        await app.press(0, 'play'); await app.press(1, 'play')
        const tell = app.tell, spent = []
        const real = app.on
        let frames = 0
        const wait = ms => new Promise(done => setTimeout(done, ms))
        const count = () => { frames++; window.counting = requestAnimationFrame(count) }
        app.tell = (what, detail) => { const from = performance.now(); tell(what, detail); if (what === 'state') spent.push(performance.now() - from) }
        await wait(500)
        const from = performance.now()
        spent.length = 0
        count()
        await wait(4000)
        cancelAnimationFrame(counting)
        app.tell = tell
        spent.sort((a, b) => a - b)
        return {pictures: frames / (performance.now() - from) * 1000, states: spent.length / 4,
            mean: spent.reduce((a, b) => a + b, 0) / spent.length, worst: spent.at(-1)}
    }""")
    print('Both decks play, 5,000 songs:', {name: round(n, 2) for name, n in result.items()})


class Session(mix.Session):
    async def open(self):
        self.waiting.clear()
        await self.page.goto((APP / 'window/index.html').as_uri())
        await self.page.wait_for_function('app.state')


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
    await expect(sure).to_contain_text('Do only your headphones play Test headphones?')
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
    await expect(goes).to_contain_text('Headphones, no room')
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
    await expect(goes).to_contain_text('Room 1–2, phones 3–4')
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


async def run(parts):
    chrome = os.getenv('DECKS_CHROME')
    async with async_playwright() as pw:
        browser = await (pw.chromium.launch(executable_path=chrome) if chrome else pw.webkit.launch())
        with tempfile.TemporaryDirectory() as root:
            if 'hands' in parts:
                page = await browser.new_page(viewport={'width': 1440, 'height': 900})
                page.set_default_timeout(8000)
                await hands(page, root)
                await speed(page)
                await page.close()
        with tempfile.TemporaryDirectory() as root:
            if 'outputs' in parts:
                await outputs(browser, root)
        await browser.close()


if __name__ == '__main__':
    asyncio.run(run(sys.argv[1:] or ['hands', 'outputs']))
