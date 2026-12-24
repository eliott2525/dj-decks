"""One whole transition with real clicks: the page in WebKit, the real program behind it, and pretend sound cards.

The sounds are made here. Deck A is low and loud, deck B is high and half as loud, so each output channel tells what it
gets.
"""
import array
import asyncio
import json
import math
import os
from pathlib import Path
import tempfile
import time
import wave
from playwright.async_api import async_playwright, expect

APP = Path(__file__).resolve().parents[1]
RATE = 44100
TRANSPORT = """
const port = {postMessage: raw => window.postToLibrary(raw)}
Object.defineProperty(window, 'webkit', {value:{messageHandlers:{library:port, choose:port}}})
// How long the page works for each frame.
const real = window.requestAnimationFrame.bind(window)
window.frameTimes = []
window.requestAnimationFrame = draw => real(time => {
    const start = performance.now()
    draw(time)
    window.frameTimes.push(performance.now() - start)
})
"""


def sound(path, seconds, bpm, tone, loud, part=1):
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
    if part < 1:
        os.truncate(path, int(path.stat().st_size * part))


def named(page, label):
    return page.locator(f'[aria-label="{label}"]')


class Session:
    """A program and its page. The pipes stand in for the bridge of the Mac window."""

    async def start(self, browser, root):
        self.child = await asyncio.create_subprocess_exec(
            APP / 'target/debug/decks-prep', '--test-fixture', root,
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, limit=32 << 20)
        self.page = await browser.new_page(viewport={'width': 1200, 'height': 740})
        self.page.set_default_timeout(10000)
        self.errors, self.states, self.waiting, self.most = [], 0, set(), 0
        self.page.on('pageerror', self.wrong)
        await self.page.expose_function('postToLibrary', self.send)
        await self.page.add_init_script(TRANSPORT)
        self.receiver = asyncio.create_task(self.receive())
        await self.open()
        return self

    def wrong(self, error):
        # WebKit says this when the first rows appear while the list is measured. It measures again in the next frame.
        if 'ResizeObserver loop' not in str(error):
            self.errors.append(str(error))

    async def open(self):
        self.waiting.clear()
        await self.page.goto((APP / 'ui/index.html').as_uri())

    async def send(self, message):
        request = json.loads(message)
        if request['op'] == 'mixState':
            self.states += 1
            self.waiting.add((request['session'], request['number']))
            self.most = max(self.most, len(self.waiting))
        self.child.stdin.write((message + '\n').encode())
        await self.child.stdin.drain()

    async def receive(self):
        while line := await self.child.stdout.readline():
            reply = json.loads(line)
            self.waiting.discard((reply.get('session'), reply.get('number')))
            try:
                await self.page.evaluate('message => window.decks?.receive(message)', reply)
            except Exception as error:
                # A page that is being replaced can't listen.
                if 'navigat' not in str(error) and 'destroyed' not in str(error):
                    raise

    def ask(self, op, **args):
        return self.page.evaluate('([op, args]) => decks.call(op, args)', [op, args])

    async def heard(self, seconds=.7):
        """The loudest number on each of four output channels. The sounds repeat within this time."""
        await self.page.wait_for_timeout(150)
        await self.ask('mixTest')
        await self.page.wait_for_timeout(int(seconds * 1000))
        return await self.ask('mixTest')

    async def picture(self, name):
        if folder := os.getenv('DECKS_PICTURES'):
            for width, height in [(960, 560), (1200, 740)]:
                await self.page.set_viewport_size({'width': width, 'height': height})
                await self.page.wait_for_timeout(120)
                await self.page.screenshot(path=str(Path(folder) / f'program-{name}-{width}.png'))

    async def quit(self):
        assert await self.page.evaluate('window.decksBeforeQuit()')
        assert not self.errors, self.errors
        self.child.stdin.close()
        await self.receiver
        assert await self.child.wait() == 0
        await self.page.close()


def near(got, *want):
    """Within a sixth of what is expected. Silence must be exactly nothing."""
    for one, two in zip(got, want):
        assert one == 0 if two == 0 else abs(one - two) < two / 6, (got, want)


async def prepare(s):
    """Scan the folder and set the beats of three tracks with the page's own requests."""
    loc = s.page.locator
    await loc('#emptyAction').click()
    await expect(loc('#progress')).to_be_hidden(timeout=120000)
    await expect(loc('#total')).to_have_text('5')
    ids = {t['title']: t['id'] for t in (await s.ask('list'))['tracks']}
    for title, bpm in [('Alpha', 120), ('Beta', 125), ('Gamma', 120)]:
        await s.ask('edit', id=ids[title], field='grid', value={'first': 0, 'bpm': bpm, 'bar': True})
    await s.open()
    await expect(loc('#total')).to_have_text('5')
    await expect(loc('#mix')).to_be_hidden()


async def transition(s):
    page, loc = s.page, s.page.locator
    titles, hearing = loc('.deckInfo strong'), loc('#hearing')
    listen = lambda name: page.get_by_role('button', name=name, exact=True)
    await page.get_by_role('button', name='Mix', exact=True).click()
    await expect(loc('#output')).to_have_value('')
    await expect(loc('#output option').first).to_have_text('System output (Test headphones)')
    await named(page, 'Load Alpha on deck A').click()
    await expect(titles.first).to_have_text('Alpha')
    await loc('.row', has_text='Beta').locator('strong').click()
    await page.keyboard.press('Shift+ArrowRight')
    await expect(titles.last).to_have_text('Beta')
    near(await s.heard(), 0, 0, 0, 0)

    await named(page, 'Play deck A').click()
    await expect(named(page, 'Pause deck A')).to_be_visible()
    room = await s.heard()
    near(room, .39, .39, 0, 0)
    await named(page, 'Cue deck B in the headphones').click()
    await named(page, 'Play deck B').click()
    await expect(hearing).to_contain_text('can’t be heard')
    cued = await s.heard()
    assert max(abs(a - b) for a, b in zip(room, cued)) < 1e-4, ('Cue changed the room', room, cued)
    print('Deck A plays in the room. Deck B with Cue changes nothing there:', [round(n, 4) for n in cued[:2]])

    await named(page, 'Match tempo of deck B').click()
    await expect(loc('.deckInfo p b').last).to_have_text('120.00 BPM')
    await expect(loc('.keys output').last).to_have_text('−4.00%')
    await listen('Headphones mix').click()
    await expect(loc('#sure')).to_contain_text('everyone hears your next track')
    near(await s.heard(), .39, .39, 0, 0)
    await s.picture('only-headphones')
    await listen('Only my headphones').click()
    await expect(hearing).to_have_text('Everyone on this output hears the headphones mix. Choose Room before you unplug anything.')
    phones = await s.heard()
    near(phones, .127, .127, 0, 0)
    await s.picture('headphones-mix')
    await listen('Split').click()
    near(await s.heard(), .127, .39, 0, 0)
    await listen('Room').click()
    near(await s.heard(), .39, .39, 0, 0)
    print('Tempo matched. The headphones mix has only deck B:', round(phones[0], 4), 'and Room brings deck A back')

    # Both play. What does drawing them cost?
    await named(page, 'Fader, deck B').press('End')
    await page.wait_for_timeout(300)
    s.states, start = 0, time.monotonic()
    await page.evaluate("""() => {
        window.frameTimes = []
        window.places = []
        const look = () => {
            const [a, b] = Array.from(document.querySelectorAll('.tape canvas'), c => new DOMMatrix(c.style.transform).m41)
            window.places.push([performance.now(), a, b])
            window.looking = setTimeout(look, 16)
        }
        look()
    }""")
    await page.wait_for_timeout(4000)
    rate = s.states / (time.monotonic() - start)
    frames, places = await page.evaluate('() => { clearTimeout(window.looking); return [frameTimes, places] }')
    frames.sort()
    mean, late, worst = sum(frames) / len(frames), frames[int(len(frames) * .99)], frames[-1]
    print(f'Both decks: {len(frames) / 4:.0f} frames per second, {mean:.2f} ms each, 99% within {late:.2f} ms, '
          f'worst {worst:.2f} ms. {rate:.1f} states per second, at most {s.most} at once')
    assert mean < 4 and 15 < rate < 34 and s.most == 1
    for deck in [1, 2]:
        steps = [(b[0] - a[0], a[deck] - b[deck]) for a, b in zip(places, places[1:])]
        steps = [(t, way) for t, way in steps if abs(way) < 100]
        pace = 1000 * sum(way for _, way in steps) / sum(t for t, _ in steps)
        back = -min(way for _, way in steps)
        print(f'Wave {"AB"[deck - 1]}: {pace:.1f} pixels per second and never more than {max(0, back):.1f} back')
        assert 95 < pace < 105 and back < 3
    await s.picture('both-playing')

    both = await s.heard()
    assert both[0] > room[0] + .02 and both[2] == 0, both
    low = named(page, 'Low, deck A')
    box = await low.bounding_box()
    await page.mouse.move(box['x'] + 20, box['y'] + 14)
    await page.mouse.down()
    await page.mouse.move(box['x'] + 20, box['y'] + 100, steps=12)
    await page.mouse.up()
    await expect(low).to_have_attribute('aria-valuetext', 'Off')
    swapped = await s.heard()
    assert swapped[0] < .3, swapped
    await named(page, 'Fader, deck A').press('Home')
    alone = await s.heard()
    near(alone, .2, .2, 0, 0)
    levels = [round(heard[0], 3) for heard in [both, swapped, alone]]
    print('Both in the room, then without the bass of A, then only B:', levels)

    await named(page, 'Load Gamma on deck A').click()
    await expect(loc('.say').first).to_have_text('Deck A is playing. Pause it before loading another track.')
    await named(page, 'Pause deck A').click()
    await expect(named(page, 'Play deck A')).to_be_visible()
    await named(page, 'Load Gamma on deck A').click()
    await expect(titles.first).to_have_text('Gamma')
    near(await s.heard(), .2, .2, 0, 0)
    print('A playing deck refuses a track. Paused, deck A takes the third one while deck B plays on')


async def outputs(s):
    page, loc = s.page, s.page.locator
    hearing, note = loc('#hearing'), loc('#note')
    listen = lambda name: page.get_by_role('button', name=name, exact=True)
    choice = lambda name: loc('#places').get_by_role('button', name=name, exact=True)
    apart, play = listen('Separate outputs'), named(page, 'Play deck B')
    await expect(apart).to_be_disabled()
    await loc('#output').select_option('interface')
    await expect(apart).to_be_enabled()
    for name in ['Headphones mix', 'Split']:
        await expect(listen(name)).to_be_disabled()
    await apart.click()
    await expect(hearing).to_have_text('Room on 1–2, headphones on 3–4.')
    near(await s.heard(), .2, .2, .127, .127)
    await named(page, 'Fader, deck B').press('Home')
    near(await s.heard(), 0, 0, .127, .127)

    # Deck B is only in the headphones now. Whatever happens to the card, it must not come out in the room.
    async def lost(name, **change):
        await s.ask('mixTest', **change)
        await expect(note).to_contain_text(f'{name} was disconnected or changed. Both decks are paused. Choose where the sound goes.')
        await expect(play).to_be_visible()
        await expect(loc('#hear')).to_be_hidden()
        near(await s.heard(1.2), 0, 0, 0, 0)

    async def chosen(name):
        await choice(name).click()
        await expect(listen('Room')).to_have_attribute('aria-pressed', 'true')
        await expect(note).to_be_hidden()
        await expect(play).to_be_visible()
        await play.click()
        near(await s.heard(), 0, 0, 0, 0)

    await lost('Test interface', device='interface', channels=2)
    await s.picture('interface-changed')
    await chosen('Test interface')
    await listen('Headphones mix').click()
    near(await s.heard(), 0, 0, 0, 0)
    await listen('Only my headphones').click()
    near(await s.heard(), .127, .127, 0, 0)
    await lost('Test interface', device='interface', plugged=False)
    await s.picture('interface-pulled')
    await s.ask('mixTest', device='interface', plugged=True)
    await expect(choice('Test interface')).to_be_visible()
    near(await s.heard(1.2), 0, 0, 0, 0)
    await chosen('Test speakers')
    await expect(listen('Headphones mix')).to_be_disabled()
    print('Fewer channels, no cable, and the cable back: silent and paused each time, until an output is chosen. Then the room')

    # Another rate is no other output. The room plays on, and the headphones mix doesn't.
    await loc('#output').select_option('ears')
    await listen('Headphones mix').click()
    await listen('Only my headphones').click()
    near(await s.heard(), .127, .127, 0, 0)
    await s.ask('mixTest', device='ears', rate=48000)
    await expect(note).to_contain_text('Test headphones was opened again. You hear the room again, without Cue.')
    await expect(named(page, 'Pause deck B')).to_be_visible()
    near(await s.heard(), 0, 0, 0, 0)
    print('Another rate: the deck plays on, and only the headphones mix is gone')

    await named(page, 'Fader, deck B').press('End')
    await loc('#output').select_option('call')
    await expect(note).to_contain_text('16 kHz')
    await expect(note).to_contain_text('Sound still goes to Test headphones.')
    await expect(loc('#output')).to_have_value('ears')
    near(await s.heard(), .2, .2, 0, 0)
    await s.picture('headset-refused')
    print('A headset in a call is refused, and the output before plays on')

    for device in ['speakers', 'interface', 'call', 'ears']:
        await s.ask('mixTest', device=device, plugged=False)
    await expect(note).to_contain_text('Both decks are paused.')
    await expect(play).to_be_visible()
    await expect(loc('#places')).to_be_hidden()
    await s.picture('no-output')
    await play.click()
    await expect(loc('.say').last).to_contain_text('Test headphones was disconnected or changed.')
    await s.ask('mixTest', device='ears', plugged=True)
    await choice('Test headphones').click()
    await expect(hearing).to_contain_text('while you hear the room')
    near(await s.heard(), 0, 0, 0, 0)
    await play.click()
    near(await s.heard(), .2, .2, 0, 0)
    await named(page, 'Pause deck B').click()
    print('Without any output both decks pause, say so, and stay paused when one comes back')


async def edits_while_opening(s):
    """A correction that is saved while the file opens is on the deck, whichever of the two is ready first."""
    ids = {t['title']: t['id'] for t in (await s.ask('list'))['tracks']}
    results = await s.page.evaluate("""async ids => {
        const edit = first => decks.call('edit', {id: ids.Alpha, field: 'grid', value: {first, bpm: 120, bar: true}})
        const load = title => decks.call('mixLoad', {deck: 0, id: ids[title]})
        const results = []
        for (const first of [.25, .125, .375, .0625, .25, .125, .375, 0]) {
            // Three requests in one go: the wish, a correction, and in every second round another wish.
            const other = results.length % 2
            const asked = [load('Alpha'), edit(first), ...other ? [load('Gamma')] : []]
            await Promise.all(asked)
            await new Promise(done => setTimeout(done, 200))
            const deck = (await decks.call('mixState')).decks[0]
            results.push([deck.title, deck.grid.first, other ? 'Gamma' : 'Alpha', other ? 0 : first])
        }
        return results
    }""", ids)
    assert all(got == [wanted, saved] for *got, wanted, saved in results), results
    print('A correction saved while a file opens is on the deck at once, and never on a track that replaced it')


async def prepare_again(s, folder):
    page, loc = s.page, s.page.locator
    # The preview keeps quiet while a deck plays, and a correction reaches the deck.
    await named(page, 'Play deck B').click()
    near(await s.heard(), .2, .2, 0, 0)
    await page.get_by_role('button', name='Prepare', exact=True).click()
    await expect(loc('#playingDecks')).to_contain_text('Decks are playing')
    await loc('#listen').click()
    await expect(loc('#message')).to_have_text('A deck is playing. Pause it in Mix to listen here.')
    near(await s.heard(), .2, .2, 0, 0)
    await s.picture('prepare-while-playing')
    await loc('#dismiss').click()
    await loc('.row', has_text='Beta').locator('canvas').click()
    await loc('#half').click()
    await expect(loc('#tempo')).to_have_value('62.5')
    await loc('#backToMix').click()
    await expect(loc('.deckInfo p b').last).to_have_text('60.00 BPM')
    await page.get_by_role('button', name='Prepare', exact=True).click()
    await loc('#undo').click()
    await loc('#mixView').click()
    await expect(loc('.deckInfo p b').last).to_have_text('120.00 BPM')
    print('The preview is refused while a deck plays, and a new grid from Prepare reaches the loaded deck')

    # WebKit starts its page again. The music goes on.
    await s.open()
    await expect(loc('#mix')).to_be_visible()
    await expect(named(page, 'Pause deck B')).to_be_visible()
    near(await s.heard(), .2, .2, 0, 0)

    (folder / 'Gone.wav').unlink()
    await named(page, 'Load Gone on deck A').click()
    await expect(loc('.say').first).to_contain_text('Reconnect its disk and rescan')
    await s.picture('file-gone')
    await named(page, 'Load Cut on deck A').click()
    await expect(loc('.deckInfo strong').first).to_have_text('Cut')
    await expect(loc('.say').first).to_contain_text('Damaged parts')
    await expect(named(page, 'Loop 4 beats, deck A')).to_be_disabled()
    await named(page, 'Play deck A').click()
    await expect(named(page, 'Pause deck A')).to_be_visible()
    print('A new page finds the decks playing. A missing file and a damaged one say what to do')


async def run():
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / 'source'
        folder.mkdir()
        sound(folder / 'Alpha.wav', 90, 120, 110.25, .8)
        sound(folder / 'Beta.wav', 90, 125, 441, .4)
        sound(folder / 'Gamma.wav', 12, 120, 220.5, .6)
        sound(folder / 'Gone.wav', 8, 100, 330, .6)
        sound(folder / 'Cut.wav', 12, 110, 550, .6, part=.6)
        (folder / 'Broken.wav').write_bytes(b'broken header')
        async with async_playwright() as pw:
            browser = await pw.webkit.launch()
            s = await Session().start(browser, root)
            await prepare(s)
            await transition(s)
            await outputs(s)
            await edits_while_opening(s)
            await prepare_again(s, folder)
            await s.quit()
            again = await Session().start(browser, root)
            await expect(again.page.locator('#total')).to_have_text('5')
            await expect(again.page.locator('#mix')).to_be_hidden()
            await again.page.locator('#mixView').click()
            await named(again.page, 'Load Beta on deck A').click()
            await expect(again.page.locator('.deckInfo p b').first).to_have_text('125.00 BPM')
            await again.quit()
            await browser.close()
        print('Quit with both decks playing, opened again, and the corrections are still there')


if __name__ == '__main__':
    asyncio.run(run())
