"""Do the older pages (strip, hold, column) look and work as before core/ was changed?

  python same.py OLD_DIR [OUT] [PAGE...]     OLD_DIR is a copy of the folder deck-screen from before. OUT gets the pictures that differ.
                                             PAGE is strip, hold or column (each about 50 seconds). Without it, all three.
                                             With `itself`, the old folder is compared with itself: that shows how much the browser alone changes

Brings the page of the old folder and the one of this folder into the same state, and counts the pixels that differ. Then it plays the
same presses on both, and compares what the player says. Exit code 1 when something differs.
"""
import asyncio, base64, sys, time
from pathlib import Path
# Python would put copies with the path of this computer in them next to the scripts, and the repo is public.
sys.dont_write_bytecode = True
from common import DECKS, all_there, browser, open_page, serve

# The keys that open what each page has besides the waveform.
OPEN = {'strip': {'browse': ['b'], 'search': ['f']}, 'hold': {'find': ['f', 'f']}, 'column': {'find': ['f']}}
# Moving things would be at another point in each picture. This stops them at their end.
STILL = '*, *::before, *::after { transition: none !important; animation: none !important; caret-color: transparent !important }'
# The browser itself paints a few pixels a little differently from one time to the next. Compare the old folder with itself to see it.
FEW, FAINT = 60, 12
COUNT = '''async ([a, b]) => {
    const read = async (d) => { const i = await createImageBitmap(await (await fetch('data:image/png;base64,' + d)).blob()), c = new OffscreenCanvas(i.width, i.height), g = c.getContext('2d'); g.drawImage(i, 0, 0); return g.getImageData(0, 0, i.width, i.height) }
    const x = await read(a), y = await read(b); if (x.width !== y.width || x.height !== y.height) return [-1, 255, x.width * x.height]
    let n = 0, most = 0; for (let k = 0; k < x.data.length; k += 4) { const d = Math.max(Math.abs(x.data[k] - y.data[k]), Math.abs(x.data[k + 1] - y.data[k + 1]), Math.abs(x.data[k + 2] - y.data[k + 2])); if (d) n++; if (d > most) most = d }
    return [n, most, x.data.length / 4] }'''


async def take(b, url, name, panel, two):
    """All states of one page: name and picture. Then what the player says after the same presses."""
    page = await open_page(b, f'{url}/{name}/?panel={panel}&scale=large{two}'); shots, said = {}, []
    await page.add_style_tag(content=STILL); await page.keyboard.press('Shift'); await all_there(page)
    async def shot(state):
        # Something may still fade or glide. Wait until two pictures in a row are the same.
        last = None
        for _ in range(12):
            await page.wait_for_timeout(200); now = await page.screenshot()
            if now == last: break
            last = now
        else: said.append((state, 'the picture never stood still'))
        shots[state] = base64.b64encode(now).decode()
    async def say(what): said.append((what, await page.evaluate('deck.players.map((p) => { const v = p.view(); return JSON.stringify([v.place.toFixed(6), v.loop && [v.loop.start.toFixed(3), v.loop.length.toFixed(3), v.loop.beats], v.tempo, v.slip, v.quantize, v.keyLock, v.state, v.track.id, p.barShift, p.loopSize]) }).join()')))
    many = 2 if two else 1
    await shot('at the start'); await say('at the start')
    # A loop on a paused player, and the line inside it. (The knob makes the loop from the nearest beat, so stand on 188.4.)
    for i in range(many): 
        # Always the same jumps: each one is rounded to a frame of sound, so another way would end a hair further.
        for beats in (64, 64, 60.375): await page.evaluate('([i, n]) => deck.players[i].press("jump", n)', [i, beats]); await page.wait_for_timeout(150)
        await page.evaluate('(i) => deck.players[i].press("loopBeats", 4)', i)
    await page.wait_for_timeout(200)
    await shot('paused in a loop'); await say('paused in a loop')
    for state, keys in OPEN[name].items():
        for k in keys: await page.keyboard.press(k)
        await shot(f'{state}, with a loop on')
        
        # Slowly: after a fast turn the list goes further, and how far depends on the milliseconds.
        for _ in range(2): await page.wait_for_timeout(400); await page.keyboard.press('ArrowDown')
        await shot(f'{state}, two steps down'); await say(state)
        await page.keyboard.press('f' if name == 'hold' else 'w'); await page.wait_for_timeout(100)
    # The keys of the small buttons: stage.js was changed there. And the loop, by hand on the keys that all pages have.
    for k in ('k', 'q', 's', '=', '=', 'ArrowRight'): await page.keyboard.press(k); await page.wait_for_timeout(120); await say(f'key {k}')
    await shot('after the small keys, a new tempo and a jump')
    await page.evaluate('for (const p of deck.players) p.press("loopExit")'); await page.wait_for_timeout(200); await say('left the loop'); await shot('left the loop')
    errors = page.errors; await page.close()
    return shots, said, errors


async def main():
    if len(sys.argv) < 2: sys.exit(__doc__)
    old, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]) if len(sys.argv) > 2 else None
    if not (old / 'core').is_dir(): sys.exit(f'{old} has no core folder')
    if out: out.mkdir(parents=True, exist_ok=True)
    itself = 'itself' in sys.argv; pages = [a for a in sys.argv[3:] if a != 'itself'] or OPEN
    good, states, total, exact = True, 0, 0, 0
    with serve(old) as before, serve(old if itself else DECKS) as now:
        async with browser() as b:
            for name in pages:
                for panel in ('9', '7'):
                    for two in ('', '&two'):
                        began = time.time(); a, sa, ea = await take(b, before, name, panel, two); c, sc, ec = await take(b, now, name, panel, two)
                        page = await b.new_page(); differ, faint = [], []
                        for state in a:
                            n, most, of = await page.evaluate(COUNT, [a[state], c[state]]); states += 1; total += abs(n); exact += not n
                            if 0 < n <= FEW and most <= FAINT: faint.append(f'{state}: {n} pixels, at most {most} of 255'); continue
                            if n: differ.append(f'{state}: {n} of {of} pixels, at most {most} of 255')
                            if n and out:
                                for which, d in (('old', a), ('new', c)): (out / f'{name}-{panel}{"-two" if two else ""}-{state.replace(" ", "-").replace(",", "")}-{which}.png').write_bytes(base64.b64decode(d[state]))
                        await page.close()
                        differ += [f'{x[0]}: the player says {y[1]}, before {x[1]}' for x, y in zip(sa, sc) if x != y] + [f'error before: {e}' for e in ea[:2]] + [f'error now: {e}' for e in ec[:2]]
                        good &= not differ
                        print(f'{name:<8}{panel} inch  {"two players" if two else "one player "}  {len(a)} pictures, {len(sa)} answers  {"DIFFERENT" if differ else "THE SAME" + (" but for noise" if faint else "")}  {time.time() - began:.0f} s', flush=True)
                        for d in differ + faint: print('     ', d)
    print(f'{states} pictures compared, {exact} are the same in every pixel. In the others {total} pixels differ in all'); sys.exit(0 if good else 1)

if __name__ == '__main__': asyncio.run(main())
