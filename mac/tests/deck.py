"""The decks of the new window, under hands as a DJ has them, with the pretend program: no sound, no files.

  deck.py [chromium|webkit]     CHROME is the path of an installed Chrome, SHOTS a folder for pictures
"""
import asyncio
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from playwright.async_api import async_playwright, expect

HERE = Path(__file__).resolve().parent


class Window:
    """The page, and what it asked the program."""

    def __init__(self, page):
        self.page, self.errors = page, []
        page.set_default_timeout(4000)
        page.on('pageerror', lambda error: self.errors.append(str(error)))
        page.on('console', lambda line: self.errors.append(line.text) if line.type == 'error' else None)

    async def open(self, where):
        await self.page.goto(where)
        await self.page.wait_for_function('app.ready && app.state')
        # The program gives beats, tempo and places that are easy to count with.
        await self.page.evaluate("""() => {
            const set = (n, bpm, more) => Object.assign(pretend.tracks[n], { seconds: 300, issues: [], review: null, waiting: null,
                available: true, gridEdited: false, grid: bpm && { first: .5, bpm, bar: true }, ...more })
            set(20, 120); set(21, 125); set(22, 87); set(23, 174); set(24, 90); set(25, null)
            set(26, null, { waiting: 'analysis' }); set(27, 120, { available: false })
        }""")
        await self.page.evaluate('app.refresh()')
        return self

    def on(self, deck, what):
        """A button of a deck by its name in the page."""
        return self.page.locator(f'.{"ab"[deck]} [data-do="{what}"]')

    async def deck(self, deck):
        return await self.page.evaluate('deck => pretend.answers.mixState().decks[deck]', deck)

    async def load(self, deck, song):
        await self.page.evaluate('([deck, id]) => app.load(deck, String(id))', [deck, song])
        await self.page.wait_for_function('([deck, id]) => app.decks[deck]?.id === String(id)', arg=[deck, song])
        await self.rest()

    async def rest(self, wait=230):
        """Until the answers are newer than the hand."""
        await self.page.wait_for_timeout(wait)

    async def asked(self, op='mixPress', clear=True):
        """What was asked since the last time."""
        return await self.page.evaluate("""([op, clear]) => {
            const found = pretend.asks.filter(one => one[0] === op).map(one => one[1])
            if (clear) pretend.asks.length = 0
            return found
        }""", [op, clear])

    async def presses(self):
        return [(p['deck'], p['press'], p.get('value')) for p in await self.asked()]

    async def middle(self, target):
        box = await target.bounding_box()
        return box['x'] + box['width'] / 2, box['y'] + box['height'] / 2

    def line(self, deck):
        """The line under the title: the artist, or what the deck has to say."""
        return self.page.locator('.name.' + 'ab'[deck] + ' > span')

    async def picture(self, name):
        if folder := os.getenv('SHOTS'):
            await self.page.screenshot(path=str(Path(folder) / f'deck-{name}.png'))


def near(a, b, by=1e-6):
    assert abs(a - b) <= by, (a, b)


async def fingers(w):
    """Cue and Play act when the finger goes down, and Cue ends in every way in which a finger can go away."""
    page, mouse = w.page, w.page.mouse
    await w.load(0, 20)
    await w.asked()
    await mouse.move(*await w.middle(w.on(0, 'play')))
    await mouse.down()
    assert await w.presses() == [(0, 'play', None)], 'Play waited for the finger to go up'
    await mouse.up()
    await w.rest()
    await expect(w.on(0, 'play')).to_have_attribute('aria-pressed', 'true')
    assert await w.presses() == []
    # The finger was faster than the page: the program hears how long ago it was.
    await page.evaluate("""() => {
        const button = document.querySelector('.a [data-do=play]'), event = new PointerEvent('pointerdown', { button: 0, bubbles: true })
        const until = performance.now() + 40
        while (performance.now() < until);
        button.dispatchEvent(event)
    }""")
    [press] = await w.asked()
    assert press['press'] == 'play' and 39 < press['age'] <= 100, press
    await w.rest()

    async def cueing(end, name):
        await mouse.move(*await w.middle(w.on(0, 'cue')))
        await mouse.down()
        await w.rest(60)
        assert (await w.deck(0))['state'] == 'cueing', name
        await end()
        await w.rest(60)
        assert (await w.deck(0))['state'] == 'paused', name
        await mouse.up()
        presses = await w.presses()
        assert presses == [(0, 'cueDown', None), (0, 'cueUp', None)], (name, presses)

    async def outside():
        # It goes on while the finger is down, wherever it is.
        await mouse.move(700, 500, steps=4)
        await w.rest(60)
        assert (await w.deck(0))['state'] == 'cueing', 'Cue ended when the finger left the button'
        await mouse.up()

    await w.asked()
    await cueing(mouse.up, 'finger up')
    await cueing(outside, 'finger up outside')
    await cueing(lambda: page.evaluate("dispatchEvent(new Event('blur'))"), 'the window lost the focus')
    await cueing(lambda: page.evaluate("app.show('music')"), 'another screen')
    await page.evaluate("app.show('two')")
    # The right button and Control with a click open menus on a Mac. Their end never comes.
    await w.on(0, 'cue').click(button='right')
    await w.on(0, 'cue').click(modifiers=['Control'])
    assert await w.presses() == []
    # Holding Cue on one deck while the other one starts: letting go doesn't take the keys back.
    await w.load(1, 21)
    await mouse.move(*await w.middle(w.on(0, 'cue')))
    await mouse.down()
    await page.evaluate("app.press(1, 'play')")
    await mouse.up()
    assert await page.evaluate('app.active') == 1
    await page.evaluate("app.press(1, 'play')")
    await w.rest()
    print('Play and Cue act when the finger goes down. Cue ends with it, and also without it')


async def hurry(w):
    """Hands that are faster than the answers of the program."""
    page = w.page
    await w.load(0, 20)
    await page.evaluate('pretend.slow = 120')
    await w.asked()
    await w.on(0, 'loop').click()
    await expect(w.on(0, 'loop')).to_have_attribute('aria-pressed', 'true', timeout=60)
    await w.on(0, 'loop').click()
    await expect(w.on(0, 'loop')).to_have_attribute('aria-pressed', 'false', timeout=60)
    assert await w.presses() == [(0, 'loop', 4), (0, 'loopExit', None)]
    # Half the loop works at once, before anybody has answered that there is a loop.
    await w.on(0, 'loop').click()
    await w.on(0, 'halve').click()
    await w.on(0, 'halve').click()
    assert await w.presses() == [(0, 'loop', 4), (0, 'loopHalve', None), (0, 'loopHalve', None)]
    # An old answer never moves the button back.
    seen = await page.evaluate("""async () => {
        const seen = new Set(), button = document.querySelector('.a [data-do=loop]'), until = performance.now() + 700
        while (performance.now() < until) {
            seen.add(button.getAttribute('aria-pressed'))
            await new Promise(requestAnimationFrame)
        }
        return [...seen]
    }""")
    assert seen == ['true'], seen
    await expect(w.on(0, 'loop')).to_have_text('Loop 1')
    # Key lock, twice in a hurry.
    for want in ['true', 'false']:
        await page.locator('.facts.a .key').click()
        await expect(page.locator('.facts.a .key')).to_have_attribute('aria-pressed', want, timeout=60)
    await page.evaluate('pretend.slow = 0')
    await w.rest(400)
    assert (await w.deck(0))['keyLock'] is False
    await w.on(0, 'loop').click()
    await w.rest()
    print('The buttons follow the hand at once, and an older answer never moves them back')


async def moves(w):
    """Jump, loop, a little slower and faster, and match."""
    page, mouse = w.page, w.page.mouse
    await w.load(0, 20)
    await w.load(1, 21)
    await page.evaluate("app.press(0, 'seek', 40.5)")
    await w.on(0, 'on').click()
    near((await w.deck(0))['position'], 42.5)
    await w.on(0, 'back').click()
    await w.on(0, 'back').click()
    near((await w.deck(0))['position'], 38.5)
    await w.on(0, 'loop').click()
    await w.on(0, 'double').click()
    await w.rest()
    await expect(w.on(0, 'loop')).to_have_text('Loop 8')
    for _ in range(5):
        await w.on(0, 'halve').click()
    await w.rest()
    await expect(w.on(0, 'loop')).to_have_text('Loop 1/4')
    await w.on(0, 'loop').click()
    await w.rest()
    assert (await w.deck(0))['loop'] is None
    await expect(w.on(0, 'loop')).to_have_text('Loop 4')
    await w.on(0, 'halve').click()
    await expect(w.line(0)).to_have_text('Start a loop first.')
    # A little faster while the finger is down, and exactly as before afterwards. With both, the last one counts.
    await w.on(0, 'play').click()
    await w.asked()
    await mouse.move(*await w.middle(w.on(0, 'faster')))
    await mouse.down()
    near((await w.deck(0))['speed'], 1.04)
    await page.keyboard.down('-')
    near((await w.deck(0))['speed'], .96)
    await page.keyboard.up('-')
    near((await w.deck(0))['speed'], 1.04)
    await mouse.move(600, 600)
    await mouse.up()
    near((await w.deck(0))['speed'], 1)
    await w.on(0, 'play').click()
    # Match, also between 87 and 174, and with a tempo on the other deck.
    await w.on(1, 'match').click()
    near((await w.deck(1))['tempo'], 120 / 125 - 1)
    await w.rest()
    await expect(page.locator('.facts.b .bpm b')).to_have_text('120.0')
    await expect(page.locator('.facts.b .bpm small')).to_have_text('−4.00%')
    await page.evaluate("app.press(0, 'tempo', .05)")
    await w.rest()
    await w.on(1, 'match').click()
    near((await w.deck(1))['tempo'], 120 * 1.05 / 125 - 1)
    await page.evaluate("app.press(0, 'tempo', 0)")
    await w.load(0, 22)
    await w.load(1, 23)
    await page.evaluate("app.press(0, 'tempo', .02)")
    await w.rest()
    await w.on(1, 'match').click()
    near((await w.deck(1))['tempo'], .02)
    await w.load(0, 20)
    await w.load(1, 24)
    await page.evaluate("for (const deck of [0, 1]) app.press(deck, 'tempo', 0)")
    await w.rest()
    await w.asked()
    await w.on(1, 'match').click()
    await expect(w.line(1)).to_have_text('90 and 120 BPM are too far apart to match.')
    assert await w.presses() == []
    print('Jump, loop, half, double, bend and match do what they say, and 90 against 120 BPM says why not')


async def pace(w):
    """The slider of the tempo."""
    page, mouse = w.page, w.page.mouse
    await w.load(0, 20)
    bpm, panel = page.locator('.facts.a .bpm'), page.get_by_role('dialog', name='Tempo of deck A')
    await bpm.click()
    slide = panel.get_by_role('slider')
    await expect(slide).to_be_focused()
    for key, want in [('ArrowRight', .001), ('ArrowUp', .002), ('Alt+ArrowRight', .0021), ('ArrowRight', .003), ('PageUp', .01),
                      ('ArrowLeft', .009), ('Home', -.1), ('End', .1)]:
        await page.keyboard.press(key)
        await w.rest(40)
        near((await w.deck(0))['tempo'], want)
    await expect(bpm.locator('b')).to_have_text('132.0')
    await slide.dblclick()
    await w.rest(40)
    near((await w.deck(0))['tempo'], 0)
    # A click alone moves nothing. A drag goes in steps of 0.1%, and one message at most leaves for each picture.
    x, y = await w.middle(slide)
    await w.asked()
    await mouse.click(x + 60, y)
    await w.rest(60)
    assert await w.presses() == []
    await mouse.move(x, y)
    await mouse.down()
    await mouse.move(x + 41, y, steps=30)
    # Older answers come meanwhile and don't pull the slider back.
    held = await slide.get_attribute('aria-valuenow')
    await w.rest(300)
    assert held == await slide.get_attribute('aria-valuenow') != '0'
    await mouse.up()
    sent = [value for _, _, value in await w.presses()]
    assert 1 <= len(sent) <= 30 and all(abs(v * 1000 - round(v * 1000)) < 1e-6 for v in sent), sent
    near((await w.deck(0))['tempo'], float(held) / 100)
    # Space plays while the slider has the focus.
    await page.keyboard.press(' ')
    assert (await w.deck(0))['state'] == 'playing'
    await page.keyboard.press(' ')
    await w.picture('tempo')
    await panel.get_by_role('button', name='Back to 0').click()
    await panel.get_by_role('button', name='0.1% slower').click()
    await panel.get_by_role('button', name='Quantize').click()
    await w.rest()
    deck = await w.deck(0)
    near(deck['tempo'], -.001)
    assert deck['quantize'] is False
    await panel.get_by_role('button', name='Quantize').click()
    await page.keyboard.press('Escape')
    await expect(panel).to_be_hidden()
    # A press outside the decks closes it, one on a deck doesn't.
    await bpm.click()
    await w.on(0, 'on').click()
    await expect(panel).to_be_visible()
    await page.locator('#music h1').click()
    await expect(panel).to_be_hidden()
    # In all three screens it stays inside the window.
    for view in ['one', 'music', 'two']:
        await page.evaluate('view => app.show(view)', view)
        await bpm.click()
        box, size = await panel.bounding_box(), page.viewport_size
        assert box['x'] >= 0 and box['x'] + box['width'] <= size['width'] and box['y'] + box['height'] <= size['height'], (view, box)
        await bpm.click()
    print('The tempo goes in exact steps, by hand and by keys, and back to 0')


async def coming(w):
    """What a deck says while a song comes, and when none does."""
    page = w.page
    await w.load(0, 20)
    await page.evaluate("""() => {
        window.realLoad ??= pretend.answers.mixLoad
        pretend.answers.mixLoad = async args => { await new Promise(done => setTimeout(done, 400)); return realLoad(args) }
    }""")
    await w.asked()
    await page.evaluate("void app.load(0, '21')")
    await expect(w.line(0)).to_have_text('Loading…', timeout=100)
    name = await page.evaluate('pretend.tracks[21].title')
    await expect(page.locator('.name.a b')).to_have_text(name, timeout=100)
    # Play would start the old song now.
    await w.on(0, 'play').click()
    assert await w.presses() == []
    await page.wait_for_function("app.decks[0].id === '21'")
    await expect(w.line(0)).not_to_have_text('Loading…')
    # The second wish wins, and the first one says nothing.
    await page.evaluate("void app.load(0, '27'); void app.load(0, '20')")
    await page.wait_for_function("app.decks[0].id === '20'")
    await w.rest(500)
    await expect(page.locator('.name.a b')).to_have_text(await page.evaluate('pretend.tracks[20].title'))
    await expect(w.line(0)).not_to_contain_text('missing')
    await page.evaluate('pretend.answers.mixLoad = realLoad')
    # A file that is gone: the deck keeps its song, and says it.
    await page.evaluate("app.load(0, '27')")
    await expect(w.line(0)).to_contain_text('The file of this track is missing.')
    assert (await w.deck(0))['id'] == '20'
    # A playing deck refuses, and its song goes on.
    await w.on(0, 'play').click()
    await page.evaluate("app.load(0, '21')")
    await expect(w.line(0)).to_contain_text('Pause it')
    deck = await w.deck(0)
    assert deck['id'] == '20' and deck['state'] == 'playing'

    # Songs that the hand brings from the list, onto the deck and onto its big waveform.
    async def drop(place):
        x, y = await w.middle(page.locator('#list .row').nth(2))
        await page.mouse.move(x, y)
        await page.mouse.down()
        await page.mouse.move(x, y - 20)
        await page.mouse.move(*await w.middle(page.locator(place)), steps=3)
        over = 'over' in (await page.locator('.back.' + place[-1]).get_attribute('class')).split()
        await w.picture('drop' + place)
        await page.mouse.up()
        await w.rest()
        return over
    assert not await drop('.back.a')
    await expect(w.line(0)).to_have_text('Deck A is playing. Pause it to load a song.')
    assert (await w.deck(0))['id'] == '20'
    await w.on(0, 'play').click()
    await w.rest()
    for place in ['.back.a', '.big.b']:
        assert await drop(place), place
        assert (await w.deck('ab'.index(place[-1])))['id'] == '2', place
    await w.rest()
    await expect(page.locator('.back.over')).to_have_count(0)
    print('A deck says at once that a song comes, and what went wrong when none does')


async def beatless(w):
    """A song without beats, and one that gets them later."""
    page = w.page
    await w.load(0, 25)
    await expect(w.line(0)).to_have_text('No beats, so no jump, loop or match. Set them with Grid.')
    await w.asked()
    for what in ['back', 'on', 'loop', 'match']:
        await expect(w.on(0, what)).to_have_attribute('aria-disabled', 'true')
        await w.on(0, what).click()
        await expect(w.line(0)).to_have_text('This song has no beats. Set them with Grid.')
    assert await w.presses() == []
    await w.on(0, 'play').click()
    assert (await w.deck(0))['state'] == 'playing'
    await w.on(0, 'play').click()
    # Still being prepared. The beats come while it plays, and the place goes on without a jump.
    await w.load(0, 26)
    await expect(w.line(0)).to_have_text('Its beats are on the way. You can play it already.')
    await w.on(0, 'play').click()
    await page.wait_for_timeout(200)
    jump = await page.evaluate("""async () => {
        const song = pretend.tracks[26], from = app.place(0), at = performance.now()
        Object.assign(song, { grid: { first: 1, bpm: 120, bar: true }, waiting: null })
        pretend.desk.decks[0].grid = song.grid
        pretend.tell({ song: structuredClone(song) })
        await new Promise(done => setTimeout(done, 200))
        return app.place(0) - from - (performance.now() - at) / 1000
    }""")
    assert abs(jump) < .02, jump
    await expect(w.on(0, 'loop')).to_have_attribute('aria-disabled', 'false')
    await expect(page.locator('.facts.a .bpm b')).to_have_text('120.0')
    await w.on(0, 'play').click()
    print('A song without beats says why it has no jump, and gets them later without a jump of its place')


async def repair(w):
    """The beat lines, while the song plays and while it rests."""
    page = w.page
    grid = lambda n=20: page.evaluate('n => pretend.tracks[n].grid', n)
    await w.load(0, 20)
    await w.on(0, 'grid').click()
    await expect(w.on(0, 'loop')).to_be_hidden()
    await w.picture('grid')
    # A bar later in the song: the lines move to the line, and the song still begins where it did.
    await page.evaluate("app.press(0, 'seek', 100.8)")
    await w.rest()
    await w.on(0, 'here').click()
    await w.rest()
    near((await grid())['first'], .8)
    # By beats, and four of them are none.
    for want in [1.3, 1.8, .3, .8]:
        await w.on(0, 'beatOn').click()
        await w.rest(40)
        near((await grid())['first'], want)
    await w.on(0, 'beatBack').click()
    await w.rest(40)
    near((await grid())['first'], .3)
    # Quick presses all count.
    for what, times in [('ms1', 5), ('ms10', 2), ('ms-1', 3), ('ms-10', 1)]:
        for _ in range(times):
            await w.on(0, what).click()
    await w.rest(80)
    near((await grid())['first'], .312)
    await expect(w.line(0)).to_have_text('All lines are 10 ms earlier.')
    # Never before the song: the same lines, a bar later.
    await page.evaluate("""() => app.change('edit', { id: '20', field: 'grid', value: { first: .004, bpm: 120, bar: true } })""")
    await w.on(0, 'ms-10').click()
    await w.rest(40)
    near((await grid())['first'], 1.994)
    # Tempo.
    await w.on(0, 'bpmTwice').click()
    await w.rest(40)
    assert (await grid())['bpm'] == 240
    await w.on(0, 'bpmHalf').click()
    typed = page.locator('.repair:visible input')
    await typed.fill('127,98')
    await expect(w.line(0)).to_have_text('Enter saves it. Escape leaves it as it was.')
    # Space and the letters belong to the text while somebody types.
    await w.asked()
    await page.keyboard.press('c')
    await page.keyboard.press(' ')
    assert await w.presses() == []
    await typed.fill('127,98')
    await page.keyboard.press('Enter')
    await w.rest(60)
    assert (await grid())['bpm'] == 127.98
    await expect(typed).to_have_value('127.98')
    for words, bpm in [('0', 127.98), ('x', 127.98)]:
        await typed.fill(words)
        await page.keyboard.press('Enter')
        await expect(w.line(0)).to_have_text('Type a tempo from 1 to 1000 BPM.')
        assert (await grid())['bpm'] == bpm
    await page.keyboard.press('Escape')
    await expect(typed).to_have_value('127.98')
    # Undo one step, and everything.
    await w.on(0, 'undo').click()
    await w.rest(60)
    assert (await grid())['bpm'] == 120
    await w.on(0, 'reset').click()
    await w.rest(60)
    assert await grid() == {'first': .5, 'bpm': 120, 'bar': True}
    # A beat that isn't sure, confirmed.
    await page.evaluate("""() => {
        Object.assign(pretend.tracks[20], { grid: { first: .5, bpm: 120, bar: false }, issues: ['The first beat of the bar is unknown.'] })
        return app.refresh()
    }""")
    await w.on(0, 'right').click()
    await w.rest(60)
    assert (await grid())['bar'] is True and await page.evaluate('pretend.tracks[20].gridEdited')
    # While it plays: the place of the finger, and the music goes on.
    await w.on(0, 'play').click()
    await page.wait_for_timeout(300)
    place = await page.evaluate("""() => {
        const event = new PointerEvent('pointerdown', { button: 0, bubbles: true }), place = app.place(0, event.timeStamp)
        document.querySelector('.a [data-do=here]').dispatchEvent(event)
        return place
    }""")
    await w.rest(60)
    off = (place - (await grid())['first']) / 2
    near(off, round(off), 2e-5)
    assert (await w.deck(0))['state'] == 'playing'
    await w.on(0, 'play').click()
    # Undo is never one of a playlist.
    await page.evaluate("app.change('playlistMake', { name: 'Other' })")
    await w.asked()
    await w.on(0, 'undo').click()
    await expect(w.line(0)).to_have_text('There is no repair to undo.')
    assert await w.asked('undo') == []
    # A song without beats: mark the first one while it plays, then type.
    await w.load(0, 25)
    await w.on(0, 'grid').click()
    await page.evaluate("app.press(0, 'seek', 12.25)")
    await w.rest()
    await w.on(0, 'here').click()
    await expect(typed).to_be_focused()
    await page.evaluate("app.press(0, 'seek', 30)")
    await typed.fill('100')
    await page.keyboard.press('Enter')
    await w.rest()
    assert await grid(25) == {'first': 12.25, 'bpm': 100, 'bar': True}
    await expect(page.locator('.facts.a .bpm b')).to_have_text('100.0')
    await page.keyboard.press('Escape')
    await expect(w.on(0, 'loop')).to_have_attribute('aria-disabled', 'false')
    print('The beat lines move to the hand, by beats and by milliseconds, with every quick press, also while it plays')


async def keys(w):
    """The keys of the active deck."""
    page = w.page
    await w.load(1, 21)
    await w.load(0, 20)
    await page.locator('#list').focus()
    await page.evaluate("app.press(0, 'seek', 40.5)")
    await w.asked()
    for key in [' ', ' ', 'b', 'n', 'l', 'h', 'd', 'l', 'm', 'k', 'q', 'k', 'q', 'x', ' ', ' ', 'x']:
        await page.keyboard.press(key)
    got = await w.presses()
    match = 125 / 120 - 1
    want = [(0, 'play', None), (0, 'play', None), (0, 'jump', -4), (0, 'jump', 4), (0, 'loop', 4), (0, 'loopHalve', None),
            (0, 'loopDouble', None), (0, 'loopExit', None), (0, 'keyLock', True), (0, 'quantize', False), (0, 'keyLock', False),
            (0, 'quantize', True), (1, 'play', None), (1, 'play', None)]
    # The tempo leaves with the next picture.
    tempo = [one for one in got if one[1] == 'tempo'] + [one for one in await w.presses() if one[1] == 'tempo']
    await w.rest(40)
    tempo += await w.presses()
    assert [one for one in got if one[1] != 'tempo'] == want, got
    assert len(tempo) == 1 and tempo[0][:2] == (0, 'tempo'), tempo
    near(tempo[0][2], match)
    # Cue as long as the key is down. The computer repeats a key that is held.
    await page.keyboard.down('c')
    await page.keyboard.down('c')
    assert (await w.deck(0))['state'] == 'cueing'
    await page.keyboard.up('c')
    assert await w.presses() == [(0, 'cueDown', None), (0, 'cueUp', None)]
    # A Mac doesn't tell that a key goes up while ⌘ is down.
    await page.keyboard.down('c')
    await page.keyboard.down('Meta')
    assert (await w.deck(0))['state'] == 'paused'
    await page.keyboard.up('Meta')
    await page.keyboard.up('c')
    await w.asked()
    # Somebody types, or wants something else.
    await page.locator('#search').focus()
    for key in [' ', 'c', 'l', 'm']:
        await page.keyboard.press(key)
    await page.locator('#search').fill('')
    await page.locator('#list').focus()
    for key in ['Meta+l', 'Control+b', 'Alt+n', 'Shift+L']:
        await page.keyboard.press(key)
    assert await w.presses() == []
    # After a press with the mouse on a deck, typing is over and the space bar plays.
    await page.locator('#search').focus()
    await w.on(0, 'on').click()
    await page.keyboard.press(' ')
    assert await w.presses() == [(0, 'jump', 4), (0, 'play', None)]
    await page.keyboard.press(' ')
    # The list keeps the focus, so its arrow keys go on working.
    await page.locator('#list').focus()
    await w.on(0, 'on').click()
    assert await page.evaluate('document.activeElement.id') == 'list'
    # With Tab, a button takes the space bar itself, once.
    await w.on(0, 'back').focus()
    await w.asked()
    await page.keyboard.press(' ')
    await page.keyboard.press('Enter')
    assert await w.presses() == [(0, 'jump', -4), (0, 'jump', -4)]
    await w.on(0, 'cue').focus()
    await page.keyboard.down(' ')
    assert (await w.deck(0))['cue'] == (await w.deck(0))['position']
    await page.keyboard.up(' ')
    assert [one[1] for one in await w.presses()] == ['cueDown', 'cueUp']
    # With one deck on the screen, the keys never work on the other one.
    await page.evaluate("app.active = 1; app.show('one')")
    for key in ['x', 'm', ' ', ' ']:
        await page.keyboard.press(key)
    assert await w.presses() == [(0, 'play', None), (0, 'play', None)]
    await page.evaluate("app.show('two')")
    print('The keys work on the active deck, never while somebody types, and a held one always ends')


async def load(w):
    """How long the page works for each picture while both decks play."""
    page = w.page
    await w.load(0, 20)
    await w.load(1, 21)
    await w.on(0, 'play').click()
    await w.on(1, 'play').click()
    await w.on(0, 'grid').click()
    await page.locator('.facts.b .bpm').click()
    worst = await page.evaluate("""async () => {
        // Only the work of this part: its ears for `state` and `frame` are the ones that touch no canvas.
        const times = [], tell = app.tell
        app.tell = (what, detail) => {
            const from = performance.now()
            tell(what, detail)
            if (what === 'state') times.push(performance.now() - from)
        }
        await new Promise(done => setTimeout(done, 2500))
        app.tell = tell
        times.sort((a, b) => a - b)
        return { count: times.length, middle: times[times.length >> 1], most: times.at(-1) }
    }""")
    assert worst['count'] > 40 and worst['middle'] < 2, worst
    print('One answer of the program is shown in', round(worst['middle'], 2), 'ms, at most', round(worst['most'], 2), 'ms, with 5,000 songs')


async def run(engine, only):
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(['bash', HERE / 'try.sh', folder], check=True, stdout=subprocess.DEVNULL)
        async with async_playwright() as pw:
            options = {'executable_path': os.environ['CHROME']} if 'CHROME' in os.environ else {}
            browser = await getattr(pw, engine).launch(**options)
            stories = [fingers, hurry, moves, pace, coming, beatless, repair, keys, load]
            failed = []

            # Each story has a page of its own, so they can run at the same time.
            async def tell(story):
                page = await browser.new_page(viewport={'width': 1440, 'height': 900})
                w = await Window(page).open((Path(folder) / 'index.html').as_uri())
                try:
                    await story(w)
                    assert not w.errors, w.errors
                except Exception as error:
                    failed.append(story.__name__)
                    print(f'FAILED {story.__name__}:', type(error).__name__, error, flush=True)
                    trace = error.__traceback__
                    while trace:
                        if trace.tb_frame.f_code.co_filename == __file__:
                            print('  line', trace.tb_lineno)
                        trace = trace.tb_next
                await page.close()
            # The hands need quick answers, so not all of them at once.
            wanted = [story for story in stories if not only or story.__name__ in only]
            gate = asyncio.Semaphore(3)

            async def turn(story):
                async with gate:
                    await tell(story)
            await asyncio.gather(*(turn(story) for story in wanted if story is not load))
            if load in wanted:
                await tell(load)
            await browser.close()
            assert not failed, failed


begin = time.monotonic()
names = sys.argv[1:]
asyncio.run(run(names[0] if names else 'chromium', names[1:]))
print('Passed in', round(time.monotonic() - begin), 'seconds')
