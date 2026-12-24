"""The README's Mix recipe, literally, with the real program and real pointer events, and then attacks on what is held."""
import asyncio
import json
import os
from pathlib import Path
import tempfile
import time
import traceback
from playwright.async_api import async_playwright, expect

source = (Path(__file__).parent / 'mix.py').read_text().replace('\nasyncio.run(run())', '')
exec(source.replace("Path(__file__)", f"Path({str(Path(__file__).parent / 'mix.py')!r})"))
OUT = Path(os.getenv('DECKS_PICTURES', '/tmp'))


async def shot(s, name):
    await s.page.screenshot(path=str(OUT / f'recipe-{name}.png'))


async def drag(page, label, dx, dy, steps=10):
    b = await named(page, label).bounding_box()
    x, y = b['x'] + b['width'] / 2, b['y'] + min(14, b['height'] / 2)
    if label.startswith('Fader'):
        y = b['y'] + (b['height'] - 7 if dy < 0 else 7)
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x + dx, y + dy, steps=steps)
    await page.mouse.up()


async def phase(s):
    """How far deck B is behind the beat of deck A, in ms of real time."""
    st = await s.ask('mixState')
    a, b = st['decks']
    beat = 60 / (a['grid']['bpm'] * (1 + a['tempo']))
    at = [((d['position'] - d['grid']['first']) / (60 / d['grid']['bpm'])) % 1 for d in (a, b)]
    return round((((at[0] - at[1]) + .5) % 1 - .5) * beat * 1000, 1)


async def words(s):
    t = lambda q: s.page.locator(q).all_text_contents()
    return {'title': await t('.deckInfo strong'), 'num': await t('.deckInfo p'), 'say': await t('.say'), 'hearing': await t('#hearing'),
            'play': [await b.get_attribute('aria-label') for b in await s.page.locator('[data-key=play]').all()],
            'note': await t('#note:not([hidden]) span')}


async def recipe(s):
    p = s.page
    click = lambda label: named(p, label).click()
    await p.locator('#mixView').click()
    await p.wait_for_timeout(200)
    await shot(s, '1-mix')
    await click('Load Alpha on deck A'); await click('Load Beta on deck B')
    await p.wait_for_timeout(500)
    print('2', await words(s)); await shot(s, '2-loaded')
    await click('Play deck A'); await p.wait_for_timeout(1500)
    print('3 heard', await s.heard())
    await click('Match tempo of deck B'); await p.wait_for_timeout(300)
    print('4', await words(s))
    await click('Cue deck B in the headphones'); await p.wait_for_timeout(100)
    print('5 room', (await words(s))['hearing'], await s.heard()); await shot(s, '5-cue')
    await p.get_by_role('button', name='Headphones mix', exact=True).click()
    print('5 phones, B not started: heard', await s.heard(), (await words(s))['hearing'])
    await drag(p, 'Phones blend between cue and room', 0, -65)
    print('5 blend', await named(p, 'Phones blend between cue and room').get_attribute('aria-valuetext'), 'heard', await s.heard())
    await shot(s, '5-phones')
    # 6: start deck B on a beat of deck A, as well as a hand can: 60 ms late.
    while True:
        st = await s.ask('mixState'); a = st['decks'][0]
        if .10 < (a['position'] / .5) % 1 < .22: break
        await p.wait_for_timeout(5)
    await p.locator('[data-key=play]').last.click(); await p.wait_for_timeout(400)
    first = await phase(s); print('6 started, B is behind by', first, 'ms'); await shot(s, '6-started')
    label = 'Nudge deck B faster' if first > 0 else 'Nudge deck B slower'
    await named(p, label).hover(); await p.mouse.down(); t = time.monotonic()
    while abs(now := await phase(s)) > 4 and time.monotonic() - t < 20 and now * first > 0:
        await p.wait_for_timeout(5)
    await p.mouse.up(); held = time.monotonic() - t
    await p.wait_for_timeout(300)
    left = await phase(s); print(f'6 {label} held {held:.2f} s: {first} -> {left} ms, {abs(first - left) / held:.1f} ms per second'); await shot(s, '6-aligned')
    await p.wait_for_timeout(5000); print('6 five seconds later', await phase(s), 'ms')
    await p.get_by_role('button', name='Room', exact=True).click()
    print('6 room again', await s.heard(), (await words(s))['hearing'])
    await drag(p, 'Fader, deck B', 0, -200); await drag(p, 'Low, deck A', 0, 90)
    print('7 both', await named(p, 'Fader, deck B').get_attribute('aria-valuetext'), await named(p, 'Low, deck A').get_attribute('aria-valuetext'), await s.heard())
    await shot(s, '7-both')
    await drag(p, 'Fader, deck A', 0, 200)
    print('7 only B', await named(p, 'Fader, deck A').get_attribute('aria-valuetext'), await s.heard())
    await click('Pause deck A'); await click('Load Gamma on deck A'); await p.wait_for_timeout(500)
    await shot(s, '7-next')
    print('7 next', await words(s), 'low A', await named(p, 'Low, deck A').get_attribute('aria-valuetext'), 'tempo', await p.locator('.keys output').all_text_contents())
    # Going on for the next one, by the same recipe
    await click('Match tempo of deck A'); await click('Play deck A'); await drag(p, 'Fader, deck A', 0, -200); await drag(p, 'Fader, deck B', 0, 200)
    print('7 next transition by the same steps: only A heard', await s.heard(), '(full bass would be .3)')


def times(lines):
    lines.sort()
    return [round(lines[int(len(lines) * q)], 1) for q in (.5, .95)] + [round(lines[-1], 1)]


async def held_restart(s):
    p = s.page
    for d in 'AB':
        if await named(p, f'Pause deck {d}').count():
            await named(p, f'Pause deck {d}').click()
    await named(p, 'Load Alpha on deck A').click(); await p.wait_for_timeout(400)
    await named(p, 'Fader, deck A').press('End')
    await named(p, 'Cue, deck A').hover(); await p.mouse.down(); await p.wait_for_timeout(300)
    print('Cue held:', (await s.ask('mixState'))['decks'][0]['state'])
    await s.open(); await p.mouse.up(); await p.wait_for_timeout(1500)
    st = (await s.ask('mixState'))['decks'][0]
    print('page restarted by its own menu (Reload), hand off, 1.5 s later:', st['state'], 'heard', await s.heard(), await words(s)); await shot(s, 'stuck-cue')
    await named(p, 'Cue, deck A').click(); await p.wait_for_timeout(300)
    print('one Cue later:', (await s.ask('mixState'))['decks'][0]['state'])
    await p.locator('[data-key=play]').first.click(); await p.wait_for_timeout(300)
    await named(p, 'Nudge deck A faster').hover(); await p.mouse.down(); await p.wait_for_timeout(200)
    await s.open(); await p.mouse.up(); await p.wait_for_timeout(1000)
    d = (await s.ask('mixState'))['decks'][0]
    print('nudge held over a restart: speed', d['speed'], 'tempo', d['tempo'], await words(s))
    for _ in range(3):
        await named(p, 'Nudge deck A slower').click()
    await p.wait_for_timeout(200)
    print('after nudging: speed', (await s.ask('mixState'))['decks'][0]['speed'])


async def cues(s):
    p = s.page
    state = lambda: s.ask('mixState')
    if await named(p, 'Pause deck A').count():
        await named(p, 'Pause deck A').click()
    await named(p, 'Load Gamma on deck A').click(); await p.wait_for_timeout(400)
    # A CDJ: Cue held, then Play, then Cue let go: it plays on.
    cue, play = named(p, 'Cue, deck A'), p.locator('[data-key=play]').first
    await cue.focus(); await p.keyboard.down(' '); await p.wait_for_timeout(200); await play.click(); await p.wait_for_timeout(200)
    await p.keyboard.up(' '); await p.wait_for_timeout(200)
    print('Cue held by key, Play by hand, Cue let go:', (await state())['decks'][0]['state'])
    await cue.click(); await p.wait_for_timeout(200); d = (await state())['decks'][0]
    print('Cue while playing:', d['state'], d['position'], 'cue', d['cue'])
    for _ in range(15):
        await play.click()
    await p.wait_for_timeout(300); d = (await state())['decks'][0]
    print('15 quick presses of Play:', d['state'], await play.get_attribute('aria-label'))
    whole = named(p, 'Deck A, place in the track'); b = await whole.bounding_box()
    await p.mouse.click(b['x'] + b['width'] * .97, b['y'] + 8); await p.wait_for_timeout(2500)
    d = (await state())['decks'][0]; print('at the end:', d['state'], d['position'], d['seconds'], await words(s)); await shot(s, 'end')
    await play.click(); await p.wait_for_timeout(400); d = (await state())['decks'][0]
    print('Play at the end:', d['state'], d['position'], await play.get_attribute('aria-label'), (await words(s))['say'])
    await play.click(); await p.wait_for_timeout(300)
    # Loop, then leave, seek inside a loop
    if (await state())['decks'][0]['state'] == 'playing': await play.click()
    await cue.click(); await play.click(); await p.wait_for_timeout(600)
    await named(p, 'Loop 4 beats, deck A').click(); await p.wait_for_timeout(200)
    for _ in range(9):
        await named(p, 'Halve the loop, deck A').click()
    await p.wait_for_timeout(200); print('loop halved 9 times:', (await state())['decks'][0]['loop'], await p.locator('[data-key=loop]').first.text_content())
    for _ in range(14):
        await named(p, 'Double the loop, deck A').click()
    await p.wait_for_timeout(200); print('doubled 14 times (12 s track):', (await state())['decks'][0]['loop'], await p.locator('[data-key=loop]').first.text_content())
    await p.locator('[data-key=loop]').first.click(); await p.wait_for_timeout(100); print('left:', (await state())['decks'][0]['loop'])


async def busy(s, folder):
    """The analysis and a search while both decks play, and a load at the same time."""
    p = s.page
    for i in range(30):
        sound(folder / f'New {i:02}.wav', 60, 100 + i, 100 + 7 * i, .5)
    for d in 'AB':
        if await named(p, f'Pause deck {d}').count():
            await named(p, f'Pause deck {d}').click()
    await named(p, 'Load Alpha on deck A').click(); await named(p, 'Load Beta on deck B').click(); await p.wait_for_timeout(500)
    await named(p, 'Play deck A').click(); await p.wait_for_timeout(300)
    before = await s.ask('mixState')
    await p.evaluate("""() => { window.lags = []; window.gaps = []; let last = performance.now()
        const tick = () => { const n = performance.now(); gaps.push(n - last); last = n; requestAnimationFrame(tick) }; requestAnimationFrame(tick)
        window.probe = setInterval(async () => { const a = performance.now(); await decks.call('mixState'); lags.push(performance.now() - a) }, 100) }""")
    await p.locator('#resume').click()
    loads = []
    for i in range(6):
        await p.locator('#search').fill('ga' if i % 2 else 'be'); t = time.monotonic()
        name = 'Gamma' if i % 2 else 'Beta'
        await named(p, f'Load {name} on deck B').click()
        try:
            await expect(p.locator('.deckInfo strong').last).to_have_text(name, timeout=30000)
        except AssertionError:
            print('   not loaded:', await words(s))
        loads.append(round((time.monotonic() - t) * 1000)); await p.wait_for_timeout(300)
    print('loads during the analysis, ms:', loads, 'still running:', await p.locator('#progress').is_visible(), await p.locator('#progress').inner_text())
    await shot(s, 'analysing')
    await p.wait_for_timeout(3000)
    await p.locator('#prepareView').click(); await p.locator('#search').fill(''); await p.wait_for_timeout(300)
    row = p.locator('.row', has_text='Beta'); await row.locator('canvas').click(); await p.wait_for_timeout(200)
    t = time.monotonic(); await p.locator('#double').click() if await p.locator('#double').count() else await p.locator('#half').click()
    await expect(p.locator('#saved')).not_to_have_text('Saving…', timeout=30000); print('an edit during the analysis, ms:', round((time.monotonic() - t) * 1000), await p.locator('#saved').text_content(), await p.locator('#message').text_content())
    await p.keyboard.press('Escape')
    lags, gaps = await p.evaluate('() => { clearInterval(probe); return [lags, gaps] }')
    st = await s.ask('mixState')
    print('mixState ms [50%, 95%, worst]', times(lags), 'frames ms', times(gaps), 'late', before['late'], '->', st['late'], 'missing', [d and d['missing'] for d in st['decks']], 'slowest', st['slowest'])
    await p.locator('#mixView').click(); await p.wait_for_timeout(300)
    t = time.monotonic(); yes = await p.evaluate('window.decksBeforeQuit()'); print('quit in the middle of the analysis:', yes, round(time.monotonic() - t, 2), 's')


async def second(s):
    """The two Cues, a tempo that is touched after Match at 13%, and arrows after a click on a playing deck."""
    p = s.page
    ids = {t['title']: t['id'] for t in (await s.ask('list'))['tracks']}
    await s.ask('edit', id=ids['Alpha'], field='grid', value={'first': 0, 'bpm': 136, 'bar': True})
    await p.locator('#mixView').click(); await named(p, 'Load Alpha on deck A').click(); await named(p, 'Load Gamma on deck B').click(); await p.wait_for_timeout(400)
    await named(p, 'Play deck A').click(); await named(p, 'Match tempo of deck B').click(); await p.wait_for_timeout(200)
    print('Match:', await p.locator('.deckInfo p b').all_text_contents(), await p.locator('.keys output').last.text_content()); await shot(s, 'tempo13')
    t = named(p, 'Tempo of deck B'); b = await t.bounding_box(); x, y = b['x'] + b['width'] - 8, b['y'] + 14
    await p.mouse.move(x, y); await p.mouse.down(); await p.mouse.move(x + 1, y); await p.mouse.up(); await p.wait_for_timeout(300)
    print('tempo dragged one pixel towards faster:', await p.locator('.deckInfo p b').all_text_contents(), 'program', (await s.ask('mixState'))['decks'][1]['tempo'])
    b = await named(p, 'Deck A, place in the track').bounding_box()
    await p.mouse.click(b['x'] + b['width'] / 2, b['y'] + 8); await p.wait_for_timeout(300)
    was = (await s.ask('mixState'))['decks'][0]['position']; t0 = time.monotonic()
    for _ in range(4): await p.keyboard.press('ArrowDown')
    await p.wait_for_timeout(300); is_ = (await s.ask('mixState'))['decks'][0]['position']
    print('overview clicked, Down 4 times: deck A went from', round(was, 2), 'to', round(is_, 2), 'in', round(time.monotonic() - t0, 2), 's; row', await p.locator('.row[aria-selected=true]').get_attribute('id'))
    note = p.locator('#note span')
    await p.get_by_role('button', name='Headphones mix', exact=True).click(); await s.ask('mixTest', device='ears', plugged=False); await p.wait_for_timeout(900)
    print('unplugged:', await note.text_content()); await p.get_by_role('button', name='Headphones mix', exact=True).click(); await p.wait_for_timeout(1500)
    print('Headphones mix chosen again, note:', await p.locator('#note').is_visible(), await note.text_content(), '| listen', (await s.ask('mixState'))['listen'], await p.locator('#hearing').text_content()); await shot(s, 'stale')


async def main():
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / 'source'; folder.mkdir()
        sound(folder / 'Alpha.wav', 90, 120, 110.25, .8); sound(folder / 'Beta.wav', 90, 125, 441, .4)
        sound(folder / 'Gamma.wav', 12, 120, 110.25, .6); sound(folder / 'Gone.wav', 8, 100, 330, .6)
        sound(folder / 'Cut.wav', 12, 110, 550, .6, part=.6)
        async with async_playwright() as pw:
            browser = await pw.webkit.launch()
            s = await Session().start(browser, root)
            await prepare(s)
            for f in [second]:
                print('##', getattr(f, '__name__', 'busy'))
                try:
                    await f(s)
                except Exception:
                    print('   CRASH', traceback.format_exc()[-1200:]); await shot(s, 'crash-' + getattr(f, '__name__', 'busy').strip('<>'))
            print('page errors', s.errors, 'at most', s.most, 'states at once')
            s.child.kill(); await browser.close()

asyncio.run(main())
