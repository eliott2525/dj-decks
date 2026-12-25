"""Takes the pictures of Strip 3 for people: webp, 1200 pixels wide, from the 9 inch panel.

  python pictures.py OUT [NAME...]     names: mix loop browse search doubt. Without one, all five

They are photos of the real page while the real engine plays. The picture is stopped for the photo, at the moment that shows the most.
"""
import asyncio, base64, sys
from pathlib import Path
# Python would put copies with the path of this computer in them next to the scripts, and the repo is public.
sys.dont_write_bytecode = True
from common import DECKS, HERE, all_there, browser, open_page, serve, to_beat
from loops import Test

WIDE = 1200
WEBP = '''async ([png, wide]) => {
    const i = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob()), c = document.createElement('canvas'); c.width = wide; c.height = Math.round(i.height * wide / i.width)
    const g = c.getContext('2d'); g.imageSmoothingQuality = 'high'; g.drawImage(i, 0, 0, c.width, c.height)
    const b = await new Promise((ok) => c.toBlob(ok, 'image/webp', .9)), r = new FileReader(); return new Promise((ok) => { r.onload = () => ok([b.type, c.height, r.result.split(',')[1]]); r.readAsDataURL(b) }) }'''


async def photo(t, out, name):
    """The first player's screen, exactly 1200 pixels wide, so nothing has to be made smaller."""
    page = t.page
    await page.mouse.move(2, 2)
    png = await page.locator('.screen').first.screenshot()
    kind, high, data = await page.evaluate(WEBP, [base64.b64encode(png).decode(), WIDE])
    if kind != 'image/webp': raise RuntimeError(f'this browser makes {kind}, no webp')
    file = out / f'strip3-{name}.webp'; file.write_bytes(base64.b64decode(data)); print(f'{file.name}: {WIDE} x {high}, {file.stat().st_size // 1024} KB', flush=True)


async def ready(b, url, out, two=False):
    page = await open_page(b, f'{url}/strip-3/?panel=9&scale=large{"&two" if two else ""}', HERE / 'judge.js', (2700 if two else 1512, 1000))
    await page.evaluate('''(wide) => { const s = document.querySelector('.screen'), mm = wide / 197.2; s.style.setProperty('--mm', `${mm}px`); s.style.width = `${wide}px`; s.style.height = `${Math.round(114.6 * mm)}px` }''', WIDE)
    t = Test(page, out); await t.ready(); return t


async def mix(b, url, out):
    t = await ready(b, url, out, True); page = t.page
    # The second player goes at the tempo of the first, and starts on the first beat of a bar, like a DJ does it.
    await page.evaluate('() => { const [a, b] = deck.players; b.press("tempo", Math.round((a.track.bpm / b.track.bpm - 1) * 1000) / 1000) }'); await t.wait(300)
    start = t.change[0] - 16; await to_beat(page, start, 0); await to_beat(page, t.change[1] - 8, 1)
    await page.evaluate('deck.players[0].press("play")'); await t.until(start + 3.85); await page.evaluate('deck.players[1].press("play")'); await t.wait(600)
    for _ in range(4):
        # Pushes the second one until its beats are nearly under the others.
        off = await page.evaluate('() => { const t = performance.now(), [a, b] = deck.players, x = a.view(t), y = b.view(t); let d = (x.n - y.n) % 1; d -= Math.round(d); b.nudge(d * b.beat); return d * b.beat * 1000 }'); await t.wait(500)
    print(f'mix: the last push was {off:.0f} ms'); await t.until(start + 12.5); await page.evaluate('judge.stop()'); return t


async def loop(b, url, out):
    t = await ready(b, url, out); await t.fresh(); await t.loop(); await t.wait(300); await t.page.evaluate('judge.freeze(0, .47, .53)'); return t


async def browse(b, url, out):
    t = await ready(b, url, out); await t.fresh(); await t.loop(); await t.key('b'); await t.wait(400)
    for _ in range(2): await t.key('ArrowDown'); await t.wait(400)
    await t.wait(300); await t.page.evaluate('judge.freeze(0, .47, .53)'); return t


async def search(b, url, out):
    t = await ready(b, url, out); await t.fresh(); await t.key('Space', 'f'); await t.wait(400)
    for c in ('L', 'A', 'T', 'Next word', 'L', 'I'): await t.page.locator('.strip .board').get_by_text(c, exact=True).click(); await t.wait(150)
    await t.wait(300); await t.page.evaluate('judge.stop()'); return t


async def doubt(b, url, out):
    t = await ready(b, url, out); page = t.page; await page.evaluate('deck.players[0].load(88)'); await t.wait(200); await all_there(page)
    # Where the track changes, you can see that the red lines stand on the wrong beat.
    n = (await page.evaluate('judge.where(deck.players[0])'))['n'] + await page.evaluate('deck.players[0].check.from')
    await to_beat(page, n - 5); await t.key('Space'); await t.until(n - 1.5); await page.evaluate('judge.stop()')
    print('doubt:', await page.evaluate('(() => { const v = deck.players[0].view(); return `${v.track.title}, ${v.grid}` })()')); return t


async def main():
    if len(sys.argv) < 2: sys.exit(__doc__)
    out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True); all_ = {f.__name__: f for f in (mix, loop, browse, search, doubt)}; bad = []
    with serve(DECKS) as url:
        async with browser() as b:
            for name in sys.argv[2:] or all_:
                t = await all_[name](b, url, out); await photo(t, out, name); bad += t.page.errors; await t.page.close()
    if bad: print('Errors of the page:', bad[:3]); sys.exit(1)

if __name__ == '__main__': asyncio.run(main())
