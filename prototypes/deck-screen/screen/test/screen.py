"""Does the screen do what a CDJ does? Drives the real page with the real engine.   uv run --with playwright python screen/test/screen.py"""
import asyncio, sys
sys.dont_write_bytecode = True
from common import DECKS, all_there, browser, open_page, serve, to_beat

done = []


def check(name, good, more=''):
    done.append(bool(good)); print('ok  ' if good else 'FAIL', name, '' if good else more, flush=True)


# The red marks at the upper edge of the waveform: how wide each is, and whether it is filled.
RED = '''() => { const c = document.querySelector('.wave canvas'), g = c.getContext('2d'), k = c.width / 1280, out = []
  const row = g.getImageData(0, Math.round(8 * k), c.width, 1).data; let run = 0
  for (let x = 0; x <= c.width; x++) { const red = x < c.width && row[4 * x] > 200 && row[4 * x + 1] < 110; if (red) run++; else if (run) { out.push(Math.round(run / k)); run = 0 } }
  const middle = g.getImageData(0, Math.round((c.height - 34 * k) * .3), c.width, 1).data; let inside = 0
  for (let x = 0; x < c.width; x++) if (middle[4 * x] > 200 && middle[4 * x + 1] < 110 && middle[4 * x + 2] < 110) inside++
  return { wide: [...new Set(out)].sort(), many: out.length, inside } }'''


async def marks(b, url):
    page = await open_page(b, f'{url}/screen/?panel=9&scale=large', view=(1512, 1000)); await all_there(page)
    ask, key, wait = page.evaluate, page.keyboard.press, page.wait_for_timeout
    seen = lambda what: ask(f'(() => {{ const s = deck.faces[0].seen; return {what} }})()')
    text = lambda where: page.locator(where).first.inner_text()
    # Red marks: the same on a sure track, on one that says it isn't sure, and on one that is wrong
    marks, words = [], []
    for track in (17, 131, 88):
        await ask(f'deck.players[0].load({track})'); await all_there(page); await to_beat(page, 64); await wait(200)
        marks.append(await ask(RED)); words.append(await page.locator('.screen').first.inner_text())
    check('red marks look the same on every track', marks[0]['wide'] == marks[1]['wide'] == marks[2]['wide'] and all(m['many'] > 10 for m in marks), marks)
    check('no red goes through the waveform', all(m['inside'] == 0 for m in marks), marks)
    check('the screen never talks about them', not any(w in t.lower() for t in words for w in ('red line', 'first beat', 'sure', 'wrong', 'hold the')), words)
    check('no error in marks', not page.errors, page.errors); await page.close()


async def lists(b, url):
    page = await open_page(b, f'{url}/screen/?panel=9&scale=large', view=(1512, 1000)); await all_there(page)
    ask, key, wait = page.evaluate, page.keyboard.press, page.wait_for_timeout
    seen = lambda what: ask(f'(() => {{ const s = deck.faces[0].seen; return {what} }})()')
    text = lambda where: page.locator(where).first.inner_text()
    # Browse
    await ask('deck.players[0].load(17)'); await all_there(page); await key('b'); await wait(150)
    check('B opens the lists, without the moving waveform', await seen('s.on') == 'browse' and not await page.locator('.wave').is_visible() and await page.locator('.browser').is_visible())
    check('ten rows', await seen('s.list.visible') >= 10, await seen('s.list.visible'))
    same = True
    for _ in range(6):
        await key('ArrowDown'); await wait(320)
        title = await text('.row.on .title'); same &= title == await text('.pane .title') and await text('.row.on .bpm') == await text('.pane .number .value') and await text('.row.on .artist') == await text('.pane .artist')
    check('the right side follows the knob', same)
    first = await seen('s.list.id')
    await key('Enter'); await wait(500)
    check('a push loads when nothing plays, and shows the waveform', await ask('deck.players[0].track.id') == first and await seen('s.on') == 'wave')
    await all_there(page); await key('Space'); await wait(300); await key('b'); await wait(100); await key('ArrowDown'); await wait(100)
    await key('Enter'); await wait(900)
    check('a push does not replace a track that plays', await ask('deck.players[0].track.id') == first and await seen('s.on') == 'browse')
    async def hold(ms=450): await page.keyboard.down('Enter'); await wait(ms); await page.keyboard.up('Enter'); await wait(60)
    asks = lambda: page.locator('.question').is_visible(); track = lambda: ask('deck.players[0].track.id'); plays = lambda: ask('deck.players[0].view().playing')
    await hold(); check('a short hold asks, and the music goes on', await asks() and await track() == first and await plays(), await text('.ask-now'))
    title = await text('.row.on .title'); check('the question names the player and the new track', 'Player 1' in await text('.ask-now') and await text('.ask-next') == title)
    await key('Enter'); check('a push right after the hold is no answer', await asks() and await track() == first)
    await wait(350); await key('ArrowUp'); await key('Enter'); await wait(100); check('Cancel leaves everything as it was', not await asks() and await track() == first and await plays() and await seen('s.on') == 'browse')
    await hold(); await wait(350); await page.locator('.question').click(position={'x': 8, 'y': 8}); check('a touch beside the question cancels', not await asks() and await track() == first)
    await hold(); await wait(350); await key('b'); check('B cancels too', not await page.locator('.question').is_visible() and await track() == first); await key('b'); await wait(100)
    check('the question does not come back', not await asks())
    await hold(); await wait(350); await key('Space'); await wait(200); check('it goes away when the track is paused', not await asks() and await track() == first); await key('Space'); await wait(200)
    big = await page.locator('.pane .load').bounding_box(); await page.mouse.move(big['x'] + 40, big['y'] + 20); await page.mouse.down(); await wait(450); await page.mouse.up(); await wait(60)
    check('a finger that holds the key gets the question too', await asks() and await track() == first)
    await wait(350); await key('Enter'); await wait(150)
    check('a push on Load replaces the track', await track() != first and await seen('s.on') == 'wave')
    await key('b'); await wait(100); await page.locator('.row').nth(3).click(); chosen = await seen('s.list.id')
    await page.locator('.pane .load').click(); await wait(200)
    check('a finger loads with the key on the right', await ask('deck.players[0].track.id') == chosen and await seen('s.on') == 'wave')
    await key('b'); await key('b'); await wait(80); back = await seen('s.on')
    await key('b'); await wait(80); await page.locator('.strip').click(); await wait(80)
    check('B again, or a touch at the bottom, goes back', back == 'wave' and await seen('s.on') == 'wave')
    check('no error in lists', not page.errors, page.errors); await page.close()


async def kinds(b, url):
    page = await open_page(b, f'{url}/screen/?panel=9&scale=large', view=(1512, 1000)); await all_there(page)
    ask, key, wait = page.evaluate, page.keyboard.press, page.wait_for_timeout
    seen = lambda what: ask(f'(() => {{ const s = deck.faces[0].seen; return {what} }})()')
    text = lambda where: page.locator(where).first.inner_text()
    # The kinds of lists, and the search
    await ask('deck.players[0].load(17)'); await all_there(page)
    await key('b')
    for kind, name in (('Artist', 'artist'), ('BPM', 'bpm'), ('Key', 'key'), ('Playlist', 'playlist')):
        await page.locator('.kind', has_text=kind).click(); await wait(80); names = await seen('s.list.naming'); want = await text('.row.on .title'); many = await text('.row.on .key-of')
        await key('Enter'); await wait(400); got = await seen('[s.list.name, s.list.ids.length, s.list.naming]')
        good = names and got == [want, int(many), False]
        if name in ('artist', 'bpm', 'key'): good &= await ask('([k, n]) => { const p = deck.faces[0].seen.list.ids; return import("../core/library.js").then((l) => p.every((id) => k === "bpm" ? Math.floor(l.tracks[id].bpm) == n : l.tracks[id][k] === n)) }', [name, want])
        await page.locator('.browser .back').click(); await wait(80)
        check(f'{kind}: names, then the right tracks, then back', good and await seen('s.list.naming') and await text('.row.on .title') == want, [want, many, got])
    await page.locator('.kind').first.click(); await page.locator('.titles .bpm').click(); await wait(80); up = await text('.row .bpm')
    await page.locator('.titles .bpm').click(); await wait(80); down = await text('.row .bpm')
    check('a touch on BPM sorts, a second one turns it round', float(up) < 119 and float(down) > 140, [up, down])

    # Search
    await key('f'); await wait(100)
    for c in '128': await page.locator('.type:not(.word)', has_text=c).first.click(); await wait(60)
    check('128 finds the tracks of 128 BPM', await ask('import("../core/library.js").then((l) => { const ids = deck.faces[0].seen.list.ids; return ids.length > 50 && ids.every((id) => Math.floor(l.tracks[id].bpm) === 128 || /128/.test(l.tracks[id].full)) })'))
    await key('w'); await wait(100)
    check('no error in kinds', not page.errors, page.errors); await page.close()


async def loops(b, url):
    page = await open_page(b, f'{url}/screen/?panel=9&scale=large', view=(1512, 1000)); await all_there(page)
    ask, key, wait = page.evaluate, page.keyboard.press, page.wait_for_timeout
    seen = lambda what: ask(f'(() => {{ const s = deck.faces[0].seen; return {what} }})()')
    text = lambda where: page.locator(where).first.inner_text()
    # Loops, jumps, grid
    await ask('deck.players[0].load(17)'); await all_there(page); await to_beat(page, 64); await key('Space'); await wait(300)
    size = page.locator('.loops .key'); beats = lambda: ask('deck.players[0].view().loop?.beats ?? null')
    await page.locator('.opens').first.click(); got = []
    for i in (4, 5, 3, 3): await size.nth(i).click(); await wait(350); got.append(await beats())
    check('Beat loop: 4, then 8, then 2, and 2 again leaves', got == [4, 8, 2, None], got)
    got = []
    for k in ('4', '4', '4', '8', '8', '8', 'o', '8', 'o'): await key(k); await wait(350); got.append(await beats())
    check('the two loop buttons: 4 starts, then half and double, O leaves, 8 starts', got == [4, 2, 1, 2, 4, 8, None, 8, None], got)
    await key('4'); await wait(200)
    for _ in range(9): await key('4'); await wait(60)
    least = await beats()
    for _ in range(14): await key('8'); await wait(60)
    check('no shorter than 1/32 and no longer than 64 beats', [least, await beats()] == [1 / 32, 64], [least, await beats()]); await key('o'); await wait(200)
    check('no loop size stands under the waveform without a loop', not await page.locator('.loop-mark').is_visible())
    await page.locator('.opens').nth(1).click(); at = await ask('deck.players[0].view().n'); await page.locator('.pair').nth(2).locator('.go').nth(1).click(); await wait(200); far = await ask('deck.players[0].view().n') - at
    check('Beat jump: 16 ahead, and the box keeps 16', 15.9 < far < 17.5 and await text('.little.jump .v') == '16', far)
    shift = lambda: ask('deck.players[0].barShift')
    async def hold(): await page.keyboard.down('Enter'); await wait(750); await page.keyboard.up('Enter'); await wait(80)
    was = await shift(); await key('ArrowDown'); quiet = await shift(); await hold(); grid = await seen('s.open'); await key('ArrowDown'); moved = await shift()
    await page.locator('.grids .key').nth(2).click(); reset = await shift(); await hold()
    check('Grid as on a CDJ: a hold opens it, turning moves the marks, Reset puts them back', [quiet, grid, moved, reset, await seen('s.open')] == [was, 'grid', (was + 1) % 4, was, ''], [was, quiet, grid, moved, reset])
    check('no error in loops', not page.errors, page.errors); await page.close()


async def pair(b, url):
    # Two players
    page = await open_page(b, f'{url}/screen/?panel=9&scale=large&two', view=(2700, 1000)); await all_there(page)
    who = lambda: page.evaluate('[...document.querySelectorAll(".deck")].map((d) => d.classList.contains("master"))')
    await page.evaluate('deck.players[1].press("play")'); await page.wait_for_timeout(300); a = await who()
    await page.evaluate('deck.players[0].press("play")'); await page.wait_for_timeout(300); c = await who()
    await page.evaluate('deck.players[1].press("play")'); await page.wait_for_timeout(300); d = await who()
    check('the master is the one that has played the longest', [a, c, d] == [[False, True], [False, True], [True, False]], [a, c, d])
    check('no error with two players', not page.errors, page.errors); await page.close()


async def fit(b, url):
    # Words that don't fit, on both panels
    async def one(panel):
        page = await open_page(b, f'{url}/screen/?panel={panel}&scale=large', view=(1512, 1000)); await all_there(page); bad = []
        cut = '''() => { const s = document.querySelector('.screen').getBoundingClientRect(); return [...document.querySelectorAll('.deck span')].filter((e) => e.offsetParent && e.textContent && !e.closest('.title, .artist, .words')).filter((e) => { const r = e.getBoundingClientRect(); return r.right > s.right + 1 || r.bottom > s.bottom + 1 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflow === 'hidden' }).map((e) => e.className + ' ' + e.textContent) }'''
        for step in ('', 'b', 'f'):
            if step: await page.keyboard.press(step)
            await page.wait_for_timeout(200); bad += await page.evaluate(cut)
        check(f'every word fits on the {panel} inch panel', not bad, bad[:8]); await page.close()
    await asyncio.gather(one(9), one(7))


async def main():
    # Each part has a page of its own, so they run at the same time. Name one to run it alone.
    parts = [f for f in (marks, lists, kinds, loops, pair, fit) if not sys.argv[1:] or f.__name__ in sys.argv[1:]]
    with serve(DECKS) as url:
        async with browser() as b: await asyncio.gather(*(f(b, url) for f in parts))
    print(f'{sum(done)} of {len(done)}'); sys.exit(not all(done))

asyncio.run(main())
